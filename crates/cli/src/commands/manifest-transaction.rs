use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use boundra_core::{load_project_model, DomainManifest};
use boundra_rules::BoundaryContext;

use crate::commands::manifest_lock::ManifestWriteLock;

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
        let original = fs::read(&path)?;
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
        edits.push(Edit::stage(
            path,
            original,
            replacement,
            metadata.permissions(),
        )?);
    }
    commit(&edits, |source, path| fs::rename(source, path))
}

struct Edit {
    path: PathBuf,
    original: Vec<u8>,
    replacement: Vec<u8>,
    staged_original: StagedFile,
    staged_replacement: StagedFile,
}

impl Edit {
    fn stage(
        path: PathBuf,
        original: Vec<u8>,
        replacement: Vec<u8>,
        mode: fs::Permissions,
    ) -> io::Result<Self> {
        let directory = path.parent().expect("manifest directory");
        let staged_original = StagedFile::new(directory, &original, mode.clone())?;
        let staged_replacement = StagedFile::new(directory, &replacement, mode)?;
        Ok(Self {
            path,
            original,
            replacement,
            staged_original,
            staged_replacement,
        })
    }

    fn verify(&self, expected: &[u8]) -> io::Result<()> {
        if !self.path.symlink_metadata()?.file_type().is_file() || fs::read(&self.path)? != expected
        {
            return Err(changed(&self.path));
        }
        Ok(())
    }
}

fn commit(edits: &[Edit], rename: impl Fn(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
    for (index, edit) in edits.iter().enumerate() {
        if let Err(error) = edit
            .verify(&edit.original)
            .and_then(|()| rename(&edit.staged_replacement.path, &edit.path))
        {
            let mut rollback_failures = Vec::new();
            for prior in edits[..index].iter().rev() {
                if let Err(rollback) = prior
                    .verify(&prior.replacement)
                    .and_then(|()| rename(&prior.staged_original.path, &prior.path))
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

struct StagedFile {
    path: PathBuf,
    keep: Cell<bool>,
}

fn open_staged_file(path: &Path) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

impl StagedFile {
    fn new(directory: &Path, bytes: &[u8], mode: fs::Permissions) -> io::Result<Self> {
        static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
        loop {
            let nonce = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(
                ".boundra-dependency-{}-{nonce}.tmp",
                std::process::id()
            ));
            let mut file = match open_staged_file(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            let staged = Self {
                path,
                keep: Cell::new(false),
            };
            let result = file
                .write_all(bytes)
                .and_then(|()| file.set_permissions(mode))
                .and_then(|()| file.sync_all());
            drop(file);
            result?;
            return Ok(staged);
        }
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.keep.get() {
            let _ = fs::remove_file(&self.path);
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
                    let permissions = path.metadata().unwrap().permissions();
                    Edit::stage(path, b"before".to_vec(), b"after".to_vec(), permissions).unwrap()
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
        assert!(edits
            .iter()
            .all(|edit| fs::read(&edit.path).unwrap() == b"before"));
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
        assert!(!workspace.0.join(".boundra-dependency.lock").exists());
    }
}
