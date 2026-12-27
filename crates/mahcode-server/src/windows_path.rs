//! Fresh `PATH` resolution and Windows Registry lookup so newly installed
//! CLIs are discovered immediately on "Check again" without restarting mahcode.

use std::path::{Path, PathBuf};

/// Pure helper that expands `%VAR%` environment variable references using
/// `lookup`. Unknown variables are left untouched.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn expand_env_vars_with(input: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let var_name = &after_start[..end];
        if var_name.is_empty() {
            out.push_str("%%");
            rest = &after_start[end + 1..];
            continue;
        }
        if let Some(val) = lookup(var_name) {
            out.push_str(&val);
        } else {
            out.push('%');
            out.push_str(var_name);
            out.push('%');
        }
        rest = &after_start[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Pure helper that splits and merges semicolon-delimited Windows `PATH`
/// strings, trimming whitespace/quotes, skipping empty segments, and
/// deduplicating entries ASCII case-insensitively while preserving order.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn merge_windows_path_lists(lists: &[String]) -> Vec<PathBuf> {
    let mut merged: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for raw in lists {
        for segment in raw.split(';') {
            let trimmed = segment.trim().trim_matches('"').trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.trim_end_matches(['\\', '/']).to_ascii_lowercase();
            if key.is_empty() || seen.iter().any(|existing| existing == &key) {
                continue;
            }
            seen.push(key);
            merged.push(PathBuf::from(trimmed));
        }
    }
    merged
}

/// Returns the current search directories from `PATH`.
///
/// On Unix, returns the process `PATH` entries directly.
/// On Windows, merges the process `PATH` with the live User
/// (`HKCU\Environment\Path`) and Machine
/// (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment\Path`)
/// Registry values (with `%VAR%` expansion) so newly installed tools are found
/// without restarting mahcode.
pub(crate) fn fresh_path_dirs() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut lists = Vec::new();
        if let Ok(proc_path) = std::env::var("PATH") {
            lists.push(proc_path);
        }
        if let Some((user_path, is_expand)) =
            read_registry_path(windows_sys::Win32::System::Registry::HKEY_CURRENT_USER, "Environment")
        {
            lists.push(if is_expand { expand_windows_env(&user_path) } else { user_path });
        }
        if let Some((machine_path, is_expand)) = read_registry_path(
            windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ) {
            lists.push(if is_expand { expand_windows_env(&machine_path) } else { machine_path });
        }
        merge_windows_path_lists(&lists)
    }
    #[cfg(not(windows))]
    {
        let Some(path_var) = std::env::var_os("PATH") else {
            return Vec::new();
        };
        std::env::split_paths(&path_var)
            .filter(|d| !d.as_os_str().is_empty())
            .collect()
    }
}

/// Returns `true` when `bin`'s parent directory is present on the current
/// `fresh_path_dirs()`.
pub(crate) fn is_dir_on_fresh_path(bin: &Path) -> bool {
    let Some(parent) = bin.parent() else {
        return false;
    };
    let dirs = fresh_path_dirs();
    is_dir_in_list(parent, &dirs, cfg!(windows))
}

pub(crate) fn is_dir_in_list(parent: &Path, dirs: &[PathBuf], case_insensitive: bool) -> bool {
    if case_insensitive {
        let target = parent
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase();
        dirs.iter().any(|dir| {
            dir.to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase()
                == target
        })
    } else {
        dirs.iter().any(|dir| dir == parent)
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn read_registry_path(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
) -> Option<(String, bool)> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };

    let subkey_w = to_wide_null(subkey);
    let value_w = to_wide_null("Path");
    let mut hkey = std::ptr::null_mut();
    // SAFETY: `subkey_w` is null-terminated UTF-16 and `hkey` is initialized on success.
    let status = unsafe { RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != ERROR_SUCCESS || hkey.is_null() {
        return None;
    }

    let mut reg_type: u32 = 0;
    let mut byte_len: u32 = 0;
    // SAFETY: querying required buffer size first with null data pointer.
    let size_status = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if size_status != ERROR_SUCCESS || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) || byte_len == 0 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }

    let word_count = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; word_count];
    let mut actual_bytes = (word_count * 2) as u32;
    // SAFETY: `buf` is sized to hold `actual_bytes`.
    let read_status = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr().cast(),
            &mut actual_bytes,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if read_status != ERROR_SUCCESS {
        return None;
    }
    let words_read = (actual_bytes as usize) / 2;
    let slice = &buf[..words_read.min(buf.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    Some((String::from_utf16_lossy(&slice[..end]), reg_type == REG_EXPAND_SZ))
}

#[cfg(windows)]
fn expand_windows_env(raw: &str) -> String {
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;

    let src = to_wide_null(raw);
    // SAFETY: first call returns the required buffer length including null terminator.
    let needed = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), std::ptr::null_mut(), 0) };
    if needed == 0 {
        return raw.to_string();
    }
    let mut dst = vec![0u16; needed as usize];
    // SAFETY: `dst` has length `needed`.
    let written = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), dst.as_mut_ptr(), needed) };
    if written == 0 {
        return raw.to_string();
    }
    let len = (written as usize).min(dst.len());
    let slice = &dst[..len];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

#[cfg(test)]
#[path = "windows_path_tests.rs"]
mod tests;
