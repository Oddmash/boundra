use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use boundra_core::DomainManifest;
use boundra_rules::BoundaryContext;

pub(super) fn apply(
    root: &Path,
    manifest_file: &str,
    context: &BoundaryContext,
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
            .and_then(|()| rename(&edit.staged_replacement.0, &edit.path))
        {
            let mut rollback_failures = Vec::new();
            for prior in edits[..index].iter().rev() {
                if let Err(rollback) = prior
                    .verify(&prior.replacement)
                    .and_then(|()| rename(&prior.staged_original.0, &prior.path))
                {
                    rollback_failures.push(format!("{} ({rollback})", prior.path.display()));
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

struct StagedFile(PathBuf);

impl StagedFile {
    fn new(directory: &Path, bytes: &[u8], mode: fs::Permissions) -> io::Result<Self> {
        static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
        loop {
            let nonce = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(
                ".boundra-dependency-{}-{nonce}.tmp",
                std::process::id()
            ));
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            let staged = Self(path);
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
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn restores_prior_bytes_if_a_later_rename_fails() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "boundra-manifest-rollback-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        {
            let edits: Vec<_> = ["first.json", "second.json"]
                .into_iter()
                .map(|name| {
                    let path = root.join(name);
                    fs::write(&path, "before").unwrap();
                    let permissions = path.metadata().unwrap().permissions();
                    Edit::stage(path, b"before".to_vec(), b"after".to_vec(), permissions).unwrap()
                })
                .collect();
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
        }
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }
}
