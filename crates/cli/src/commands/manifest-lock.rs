use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

use crate::output::{print_error, CliDiagnostic};

pub(super) struct ManifestWriteLock {
    file: File,
}

impl ManifestWriteLock {
    pub(super) fn acquire(root: &Path) -> io::Result<Self> {
        let path = root.join(".boundra-dependency.lock");
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
            };
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
            // A live handle must keep this pathname bound to the same file.
            options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
        }
        let file = match options.open(&path) {
            Ok(file) => file,
            // Another writer may have created a read-only coordination file for this caller.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                options.write(false).create(false).open(&path)?
            }
            Err(error) => return Err(error),
        };
        let metadata = file.metadata()?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid workspace writer lock",
                ));
            }
        }
        if !metadata.is_file() || metadata.len() != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid workspace writer lock: {}", path.display()),
            ));
        }
        match file.try_lock() {
            Ok(()) => Ok(Self { file }),
            Err(TryLockError::WouldBlock) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                format!("another Boundra manifest write holds {}", path.display()),
            )),
            Err(TryLockError::Error(error)) => Err(error),
        }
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
        // Release on normal completion even if a concurrent spawn briefly inherited the handle.
        let _ = self.file.unlock();
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    const TEST_ROOT: &str = "BOUNDRA_MANIFEST_LOCK_TEST_ROOT";

    #[test]
    fn process_lock_holder() {
        let Some(root) = std::env::var_os(TEST_ROOT) else {
            return;
        };
        let _lock = ManifestWriteLock::acquire(Path::new(&root)).unwrap();
        println!("boundra-lock-acquired");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }

    struct Fixture {
        root: PathBuf,
        child: Child,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn process_exit_releases_the_workspace_lock() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("boundra-lock-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            drop(ManifestWriteLock::acquire(&root).unwrap());
            let lock = root.join(".boundra-dependency.lock");
            std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o444)).unwrap();
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "commands::manifest_lock::tests::process_lock_holder",
                "--nocapture",
            ])
            .env(TEST_ROOT, &root)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut fixture = Fixture { root, child };
        let stdout = BufReader::new(fixture.child.stdout.take().unwrap());
        assert!(stdout
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains("boundra-lock-acquired")));
        let error = ManifestWriteLock::acquire(&fixture.root).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        fixture.child.kill().unwrap();
        fixture.child.wait().unwrap();

        let lock = ManifestWriteLock::acquire(&fixture.root).unwrap();
        assert!(fixture.root.join(".boundra-dependency.lock").is_file());
        drop(lock);
        ManifestWriteLock::acquire(&fixture.root).unwrap();
    }
}
