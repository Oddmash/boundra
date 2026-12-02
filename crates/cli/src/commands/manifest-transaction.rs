use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use boundra_core::{load_project_model, DomainManifest};
use boundra_rules::BoundaryContext;

use crate::commands::manifest_lock::ManifestWriteLock;

#[path = "manifest-access.rs"]
mod access;
use access::AccessControls;

pub(super) fn apply(
    root: &Path,
    manifest_file: &str,
    context: &BoundaryContext,
    denied: &BTreeMap<String, Vec<String>>,
    planned: &BTreeMap<String, DomainManifest>,
) -> io::Result<()> {
    let manifest = Path::new(manifest_file);
    if !matches!(
        manifest.components().collect::<Vec<_>>().as_slice(),
        [Component::Normal(_)]
    ) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid manifest filename",
        ));
    }
    let workspace = root.canonicalize()?;
    let _lock = ManifestWriteLock::acquire(&workspace)?;
    let current = load_project_model(&workspace)?;
    if current.domains != context.domains
        || current.domain_roots != context.domain_roots
        || current.path_aliases != context.path_aliases
        || current.config.domain.manifest_file != manifest_file
        || current.config.check_boundaries.deny_domain_dependencies != *denied
    {
        return Err(io::Error::other(
            "the project or dependency graph changed during reconciliation",
        ));
    }

    let mut edits = Vec::new();
    for (name, next) in planned {
        let previous = &context.domains[name].depends_on;
        if *previous == next.depends_on {
            continue;
        }
        let directory = workspace.join(&context.domain_roots[name]).canonicalize()?;
        if !directory.starts_with(&workspace) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a manifest directory is outside the workspace",
            ));
        }
        let path = directory.join(manifest);
        let metadata = path.symlink_metadata()?;
        if !metadata.file_type().is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a dependency manifest is not a regular file",
            ));
        }
        if metadata.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("dependency manifest is read-only: {}", path.display()),
            ));
        }
        let mut source = open_manifest(&path, true)?;
        let controls = AccessControls::capture(&source)?;
        let mut original = Vec::new();
        source.read_to_end(&mut original)?;
        let mut value: serde_json::Value = serde_json::from_slice(&original)?;
        let object = value.as_object_mut().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "a dependency manifest is not a JSON object",
            )
        })?;
        let existing = match object.get("dependsOn") {
            Some(value) => serde_json::from_value::<Vec<String>>(value.clone())?,
            None => Vec::new(),
        };
        if &existing != previous {
            return Err(changed(&path));
        }
        object.insert("dependsOn".into(), serde_json::to_value(&next.depends_on)?);
        let mut replacement = serde_json::to_vec_pretty(&value)?;
        replacement.push(b'\n');
        edits.push(Edit::prepare(path, original, replacement, controls)?);
    }
    // Establish equivalent access controls for every edit before staging any contents.
    for edit in &mut edits {
        edit.write_staged()?;
    }
    commit(&edits, |source, path| fs::rename(source, path))
}

struct Edit {
    path: PathBuf,
    original: Vec<u8>,
    replacement: Vec<u8>,
    controls: AccessControls,
    staged_original: StagedFile,
    staged_replacement: StagedFile,
}

impl Edit {
    fn prepare(
        path: PathBuf,
        original: Vec<u8>,
        replacement: Vec<u8>,
        controls: AccessControls,
    ) -> io::Result<Self> {
        let prepare = || {
            StagedFile::prepare(&path, &controls).map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", path.display()))
            })
        };
        let staged_original = prepare()?;
        let staged_replacement = prepare()?;
        Ok(Self {
            path,
            original,
            replacement,
            controls,
            staged_original,
            staged_replacement,
        })
    }

    fn write_staged(&mut self) -> io::Result<()> {
        self.staged_original.write(&self.original, &self.controls)?;
        self.staged_replacement
            .write(&self.replacement, &self.controls)
    }

    fn verify(&self, expected: &[u8]) -> io::Result<()> {
        let mut file = open_manifest(&self.path, false)?;
        self.controls.require_match(&file)?;
        let mut contents = Vec::new();
        file.read_to_end(&mut contents)?;
        if contents != expected {
            return Err(changed(&self.path));
        }
        Ok(())
    }
}

fn commit(edits: &[Edit], rename: impl Fn(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
    for (index, edit) in edits.iter().enumerate() {
        if let Err(error) = edit
            .verify(&edit.original)
            .and_then(|()| edit.staged_replacement.install(&edit.path, &rename))
        {
            let mut rollback_failures = Vec::new();
            for prior in edits[..index].iter().rev() {
                if let Err(rollback) = prior
                    .verify(&prior.replacement)
                    .and_then(|()| prior.staged_original.install(&prior.path, &rename))
                {
                    prior.staged_original.keep.set(true);
                    rollback_failures.push(format!(
                        "{} ({rollback}); original bytes retained at {}",
                        prior.path.display(),
                        prior.staged_original.path.display(),
                    ));
                }
            }
            if rollback_failures.is_empty() {
                return Err(error);
            }
            return Err(io::Error::other(format!(
                "{error}. Manual recovery needed for: {}",
                rollback_failures.join(", ")
            )));
        }
    }
    Ok(())
}

fn changed(path: &Path) -> io::Error {
    io::Error::other(format!(
        "manifest changed during reconciliation: {}",
        path.display()
    ))
}

fn open_manifest(path: &Path, writable: bool) -> io::Result<File> {
    if !path.symlink_metadata()?.file_type().is_file() {
        return Err(changed(path));
    }
    let mut options = OpenOptions::new();
    options.read(true).write(writable);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(changed(path));
        }
    }
    if !metadata.is_file() {
        return Err(changed(path));
    }
    Ok(file)
}

struct StagedFile {
    path: PathBuf,
    private_directory: Option<PathBuf>,
    file: Option<File>,
    created: Cell<bool>,
    keep: Cell<bool>,
}

fn open_staged_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    options.open(path)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn create_private_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    fs::DirBuilder::new().mode(0o700).create(path)?;

    let checked = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)
        .and_then(|file| AccessControls::require_private_directory(&file));
    if checked.is_err() {
        let _ = fs::remove_dir(path);
    }
    checked
}

impl StagedFile {
    fn prepare(manifest: &Path, controls: &AccessControls) -> io::Result<Self> {
        let directory = manifest.parent().expect("manifest directory");
        static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
        loop {
            let nonce = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let temporary = directory.join(format!(
                ".boundra-dependency-{}-{nonce}.tmp",
                std::process::id()
            ));
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let (path, private_directory) = {
                match create_private_directory(&temporary) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error),
                }
                let basename = if manifest.file_name().is_some_and(|name| name == "manifest") {
                    "contents"
                } else {
                    "manifest"
                };
                (temporary.join(basename), Some(temporary))
            };
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            let (path, private_directory) = (temporary, None);

            let mut staged = Self {
                path,
                private_directory,
                file: None,
                created: Cell::new(false),
                keep: Cell::new(false),
            };
            match open_staged_file(&staged.path) {
                Ok(file) => {
                    staged.created.set(true);
                    staged.file = Some(file);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
            controls.prepare(staged.file.as_ref().expect("just opened"))?;
            return Ok(staged);
        }
    }

    fn write(&mut self, bytes: &[u8], controls: &AccessControls) -> io::Result<()> {
        let mut file = self.file.take().expect("prepared staging file");
        controls.require_match(&file)?;
        file.write_all(bytes)?;
        controls.require_match(&file)?;
        file.sync_all()
    }

    fn install(
        &self,
        destination: &Path,
        rename: &impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        rename(&self.path, destination)?;
        self.created.set(false);
        Ok(())
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.keep.get() {
            drop(self.file.take());
            if self.created.get() {
                let _ = fs::remove_file(&self.path);
            }
            if let Some(directory) = &self.private_directory {
                let _ = fs::remove_dir(directory);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    struct TestWorkspace(PathBuf);

    impl TestWorkspace {
        fn new() -> Self {
            static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
            let ordinal = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "boundra-manifest-{}-{nonce}-{ordinal}",
                std::process::id()
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }

        fn stage_edits(&self) -> Vec<Edit> {
            ["first.json", "second.json"]
                .into_iter()
                .map(|name| {
                    let path = self.0.join(name);
                    fs::write(&path, "before").unwrap();
                    let controls = AccessControls::capture(&File::open(&path).unwrap()).unwrap();
                    let mut edit =
                        Edit::prepare(path, b"before".to_vec(), b"after".to_vec(), controls)
                            .unwrap();
                    edit.write_staged().unwrap();
                    edit
                })
                .collect()
        }
    }

    impl Drop for TestWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn restores_prior_bytes_if_a_later_rename_fails() {
        let workspace = TestWorkspace::new();
        let edits = workspace.stage_edits();
        let error = commit(&edits, |source, destination| {
            if destination.ends_with("second.json") {
                Err(io::Error::other("simulated final rename failure"))
            } else {
                fs::rename(source, destination)
            }
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "simulated final rename failure");
        for edit in &edits {
            edit.verify(b"before").unwrap();
        }
        drop(edits);
        assert_eq!(fs::read_dir(&workspace.0).unwrap().count(), 2);
    }

    #[test]
    fn retains_original_when_rollback_fails() {
        let workspace = TestWorkspace::new();
        let edits = workspace.stage_edits();
        let recovery = edits[0].staged_original.path.clone();
        let error = commit(&edits, |source, destination| {
            if source == recovery || destination.ends_with("second.json") {
                Err(io::Error::other("simulated rename failure"))
            } else {
                fs::rename(source, destination)
            }
        })
        .unwrap_err();
        assert!(error.to_string().contains(&recovery.display().to_string()));
        drop(edits);
        assert_eq!(fs::read(&recovery).unwrap(), b"before");
    }

    #[cfg(unix)]
    #[test]
    fn creates_empty_staging_file_with_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let workspace = TestWorkspace::new();
        let file = open_staged_file(&workspace.0.join("staged")).unwrap();
        let metadata = file.metadata().unwrap();
        assert_eq!(metadata.len(), 0);
        assert_eq!(metadata.permissions().mode() & 0o077, 0);
    }

    #[test]
    fn prepares_empty_files_and_preserves_access_controls_on_success_and_rollback() {
        let workspace = TestWorkspace::new();
        let path = workspace.0.join("permissions.json");
        fs::write(&path, "before").unwrap();
        let controls = AccessControls::capture(&File::open(&path).unwrap()).unwrap();
        let mut edit = Edit::prepare(
            path.clone(),
            b"before".to_vec(),
            b"after".to_vec(),
            controls,
        )
        .unwrap();

        for staged in [&edit.staged_original, &edit.staged_replacement] {
            let file = staged.file.as_ref().unwrap();
            assert_eq!(file.metadata().unwrap().len(), 0);
            edit.controls.require_match(file).unwrap();
        }
        edit.write_staged().unwrap();
        edit.staged_replacement
            .install(&edit.path, &|source, destination| {
                fs::rename(source, destination)
            })
            .unwrap();
        edit.verify(b"after").unwrap();
        edit.staged_original
            .install(&edit.path, &|source, destination| {
                fs::rename(source, destination)
            })
            .unwrap();
        edit.verify(b"before").unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn keeps_a_nondefault_unix_group_and_mode() {
        use std::os::unix::fs::{fchown, MetadataExt, PermissionsExt};
        use std::process::Command;

        let workspace = TestWorkspace::new();
        let path = workspace.0.join("group.json");
        fs::write(&path, "before").unwrap();
        let file = File::open(&path).unwrap();
        let metadata = file.metadata().unwrap();
        let groups = Command::new("id").arg("-G").output().unwrap();
        assert!(groups.status.success());
        let groups = String::from_utf8(groups.stdout).unwrap();
        let Some(group) = groups
            .split_whitespace()
            .map(|group| group.parse::<u32>().unwrap())
            .find(|group| *group != metadata.gid())
        else {
            eprintln!("no secondary group available for the group-preservation fixture");
            return;
        };
        fchown(&file, None, Some(group)).unwrap();
        file.set_permissions(fs::Permissions::from_mode(0o640))
            .unwrap();
        let controls = AccessControls::capture(&file).unwrap();
        drop(file);
        let mut edit = Edit::prepare(
            path.clone(),
            b"before".to_vec(),
            b"after".to_vec(),
            controls,
        )
        .unwrap();
        edit.write_staged().unwrap();
        commit(&[edit], |source, destination| {
            fs::rename(source, destination)
        })
        .unwrap();
        let installed = path.metadata().unwrap();
        assert_eq!(installed.uid(), metadata.uid());
        assert_eq!(installed.gid(), group);
        assert_eq!(installed.mode() & 0o777, 0o640);
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn rejects_a_custom_acl_that_staging_cannot_preserve() {
        use std::process::Command;

        let workspace = TestWorkspace::new();
        let path = workspace.0.join("restricted.json");
        fs::write(&path, "before").unwrap();
        #[cfg(target_os = "macos")]
        {
            let status = Command::new("/bin/chmod")
                .args(["+a", "everyone deny write"])
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success());
        }
        #[cfg(windows)]
        {
            let username = Command::new("whoami").output().unwrap();
            assert!(username.status.success());
            let username = String::from_utf8_lossy(&username.stdout);
            let grant = format!("{}:F", username.trim());
            let output = Command::new("icacls")
                .arg(&path)
                .args(["/grant:r", &grant, "/inheritance:r"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
        let controls = AccessControls::capture(&File::open(&path).unwrap()).unwrap();
        let error = Edit::prepare(
            path.clone(),
            b"before".to_vec(),
            b"after".to_vec(),
            controls,
        )
        .err()
        .expect("a differently protected staging file must be rejected");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read(path).unwrap(), b"before");
        assert_eq!(fs::read_dir(&workspace.0).unwrap().count(), 1);
    }

    #[test]
    fn rejects_a_plan_when_another_manifest_has_changed() {
        let workspace = TestWorkspace::new();
        for name in ["order", "billing"] {
            let domain = workspace.0.join("domains").join(name);
            fs::create_dir_all(&domain).unwrap();
            fs::write(
                domain.join("domain.json"),
                serde_json::json!({
                    "name": name, "publicApi": { "client": [], "server": [], "shared": [] },
                    "dependsOn": [],
                })
                .to_string(),
            )
            .unwrap();
        }
        let snapshot = load_project_model(&workspace.0).unwrap();
        let context = BoundaryContext {
            apps_path: snapshot.config.paths.apps,
            domains_path: snapshot.config.paths.domains,
            packages_path: snapshot.config.paths.packages,
            domains: snapshot.domains,
            domain_roots: snapshot.domain_roots,
            path_aliases: snapshot.path_aliases,
        };
        let mut planned = context.domains.clone();
        planned
            .get_mut("billing")
            .unwrap()
            .depends_on
            .push("order".into());
        let target = workspace.0.join("domains/billing/domain.json");
        let original = fs::read(&target).unwrap();
        let other = workspace.0.join("domains/order/domain.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&other).unwrap()).unwrap();
        manifest["dependsOn"] = serde_json::json!(["billing"]);
        fs::write(&other, manifest.to_string()).unwrap();

        let error = apply(
            &workspace.0,
            "domain.json",
            &context,
            &BTreeMap::new(),
            &planned,
        )
        .unwrap_err();
        assert!(error.to_string().contains("dependency graph changed"));
        assert_eq!(fs::read(target).unwrap(), original);
        ManifestWriteLock::acquire(&workspace.0).unwrap();
    }
}
