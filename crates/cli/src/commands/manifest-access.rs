use std::fs::File;
use std::io;

pub(super) fn mismatch() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "cannot preserve the manifest ownership and access controls with a staged replacement",
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{fchown, MetadataExt, PermissionsExt};

    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    pub(crate) struct AccessControls {
        uid: u32,
        gid: u32,
        mode: u32,
        attributes: Vec<(Vec<u8>, Vec<u8>)>,
    }

    impl AccessControls {
        pub(crate) fn capture(file: &File) -> io::Result<Self> {
            let metadata = file.metadata()?;
            Ok(Self {
                uid: metadata.uid(),
                gid: metadata.gid(),
                mode: metadata.mode() & 0o7777,
                attributes: access_attributes(file)?,
            })
        }

        pub(crate) fn prepare(&self, file: &File) -> io::Result<()> {
            let metadata = file.metadata()?;
            if self.mode & 0o7000 != 0 {
                return Err(mismatch());
            }
            if (metadata.uid(), metadata.gid()) != (self.uid, self.gid) {
                fchown(file, Some(self.uid), Some(self.gid))?;
            }
            file.set_permissions(std::fs::Permissions::from_mode(self.mode))?;
            self.require_match(file)
        }

        pub(crate) fn require_match(&self, file: &File) -> io::Result<()> {
            if Self::capture(file)? != *self {
                return Err(mismatch());
            }
            Ok(())
        }

        pub(crate) fn require_private_directory(file: &File) -> io::Result<()> {
            let controls = Self::capture(file)?;
            // SAFETY: geteuid does not take pointers and has no caller invariants.
            let owner = unsafe { libc::geteuid() };
            if !file.metadata()?.is_dir()
                || controls.uid != owner
                || controls.mode & 0o077 != 0
                || controls
                    .attributes
                    .iter()
                    .any(|(name, _)| !name.starts_with(b"security."))
            {
                return Err(mismatch());
            }
            Ok(())
        }
    }

    #[cfg(target_os = "linux")]
    fn access_attributes(file: &File) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
        use std::ffi::CString;

        let fd = file.as_raw_fd();
        // SAFETY: the null buffer with length zero queries the required size.
        let size = unsafe { libc::flistxattr(fd, std::ptr::null_mut(), 0) };
        let mut names = vec![0u8; nonnegative(size)?];
        if names.is_empty() {
            return Ok(Vec::new());
        }
        // SAFETY: names is writable for its full length and fd remains open.
        let read = unsafe { libc::flistxattr(fd, names.as_mut_ptr().cast(), names.len()) };
        names.truncate(nonnegative(read)?);

        let mut attributes = Vec::new();
        for name in names.split(|byte| *byte == 0) {
            if !name.starts_with(b"security.") && !name.starts_with(b"system.") {
                continue;
            }
            let key = CString::new(name)?;
            // SAFETY: key is a C string and a zero-sized buffer queries the size.
            let length = unsafe { libc::fgetxattr(fd, key.as_ptr(), std::ptr::null_mut(), 0) };
            let mut value = vec![0u8; nonnegative(length)?];
            // SAFETY: key and value are valid for the supplied lengths and fd remains open.
            let read = unsafe {
                libc::fgetxattr(fd, key.as_ptr(), value.as_mut_ptr().cast(), value.len())
            };
            value.truncate(nonnegative(read)?);
            attributes.push((name.to_vec(), value));
        }
        attributes.sort_unstable();
        Ok(attributes)
    }

    #[cfg(target_os = "linux")]
    fn nonnegative(value: isize) -> io::Result<usize> {
        usize::try_from(value).map_err(|_| io::Error::last_os_error())
    }

    #[cfg(target_os = "macos")]
    fn access_attributes(file: &File) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
        use std::ffi::{c_char, c_int, c_void};

        extern "C" {
            fn acl_get_fd_np(fd: c_int, acl_type: c_int) -> *mut c_void;
            fn acl_to_text(acl: *mut c_void, len: *mut isize) -> *mut c_char;
            fn acl_free(value: *mut c_void) -> c_int;
        }
        const ACL_TYPE_EXTENDED: c_int = 0x100;

        // SAFETY: the descriptor remains open for the duration of the call.
        let acl = unsafe { acl_get_fd_np(file.as_raw_fd(), ACL_TYPE_EXTENDED) };
        if acl.is_null() {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(libc::ENOENT) {
                Ok(Vec::new())
            } else {
                Err(error)
            };
        }
        let mut len = 0;
        // SAFETY: acl is a live ACL object returned by acl_get_fd_np.
        let text = unsafe { acl_to_text(acl, &mut len) };
        let result = if text.is_null() {
            Err(io::Error::last_os_error())
        } else {
            let attributes = usize::try_from(len).map(|len| {
                // SAFETY: acl_to_text returned len valid bytes before its terminator.
                let value = unsafe { std::slice::from_raw_parts(text.cast::<u8>(), len) };
                vec![(b"macos.acl".to_vec(), value.to_vec())]
            });
            // SAFETY: acl_to_text allocated the text and it has been copied.
            unsafe { acl_free(text.cast()) };
            attributes.map_err(io::Error::other)
        };
        // SAFETY: the ACL object is owned by this call and has no remaining users.
        unsafe { acl_free(acl) };
        result
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows_sys::Win32::Security::{
        GetKernelObjectSecurity, ATTRIBUTE_SECURITY_INFORMATION, DACL_SECURITY_INFORMATION,
        GROUP_SECURITY_INFORMATION, LABEL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        SCOPE_SECURITY_INFORMATION,
    };

    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    pub(crate) struct AccessControls(Vec<u32>);

    impl AccessControls {
        pub(crate) fn capture(file: &File) -> io::Result<Self> {
            let requested = OWNER_SECURITY_INFORMATION
                | GROUP_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | LABEL_SECURITY_INFORMATION
                | ATTRIBUTE_SECURITY_INFORMATION
                | SCOPE_SECURITY_INFORMATION;
            let handle = file.as_raw_handle();
            let mut needed = 0;
            // SAFETY: the null buffer with length zero queries the required size.
            let result = unsafe {
                GetKernelObjectSecurity(handle, requested, std::ptr::null_mut(), 0, &mut needed)
            };
            let error = io::Error::last_os_error();
            if result != 0
                || error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
                || needed == 0
            {
                return Err(error);
            }
            let mut words = vec![0u32; (needed as usize).div_ceil(std::mem::size_of::<u32>())];
            // SAFETY: words is aligned and large enough for the requested descriptor.
            let result = unsafe {
                GetKernelObjectSecurity(
                    handle,
                    requested,
                    words.as_mut_ptr().cast(),
                    needed,
                    &mut needed,
                )
            };
            if result == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(words))
        }

        pub(crate) fn prepare(&self, file: &File) -> io::Result<()> {
            self.require_match(file)
        }

        pub(crate) fn require_match(&self, file: &File) -> io::Result<()> {
            if Self::capture(file)? != *self {
                return Err(mismatch());
            }
            Ok(())
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) use unix::AccessControls;
#[cfg(windows)]
pub(super) use windows::AccessControls;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(super) struct AccessControls;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl AccessControls {
    pub(super) fn capture(_: &File) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "manifest access-control verification is unavailable on this platform",
        ))
    }

    pub(super) fn prepare(&self, _: &File) -> io::Result<()> {
        Err(mismatch())
    }

    pub(super) fn require_match(&self, _: &File) -> io::Result<()> {
        Err(mismatch())
    }
}
