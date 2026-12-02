use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::output::{print_error, CliDiagnostic};

pub(super) struct ManifestWriteLock(PathBuf);

impl ManifestWriteLock {
    pub(super) fn acquire(root: &Path) -> io::Result<Self> {
        let path = root.join(".boundra-dependency.lock");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    io::Error::new(
                        error.kind(),
                        format!("another Boundra manifest write holds {}", path.display()),
                    )
                } else {
                    error
                }
            })?;
        Ok(Self(path))
    }

    pub(super) fn acquire_for_command(root: &Path) -> Result<Self, i32> {
        Self::acquire(root).map_err(|error| {
            print_error(&CliDiagnostic::new(
                "DEPENDENCY-005",
                format!("failed to start manifest write: {error}"),
                "wait for the other Boundra command or check workspace access, then retry",
            ));
            3
        })
    }
}

impl Drop for ManifestWriteLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
