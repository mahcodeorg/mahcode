//! What Windows needs to refuse the files Unix refuses with `O_NOFOLLOW` and a
//! link count.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;

use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, GetFinalPathNameByHandleW,
};

/// `custom_flags` value that opens a link itself instead of its target. The
/// opened handle then does not report a regular file.
pub(crate) use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT as NO_FOLLOW;

/// How many names the opened file has.
pub(crate) fn hard_links(file: &impl AsRawHandle) -> io::Result<u32> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for as long as `file` is borrowed and `info`
    // is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info.nNumberOfLinks)
}

/// The resolved path of what was really opened, in the form `canonicalize`
/// returns.
pub(crate) fn opened_path(file: &impl AsRawHandle) -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: the handle is open and `buffer` has the length passed.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                0,
            )
        } as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        if length < buffer.len() {
            return Ok(OsString::from_wide(&buffer[..length]).into());
        }
        buffer.resize(length + 1, 0);
    }
}
