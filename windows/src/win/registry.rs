//! The user's `PATH` in the registry, read unexpanded and written back with its
//! own type. The installer tells Windows about the change (`ChangesEnvironment`).

use std::path::Path;

use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use winreg::enums::{HKEY_CURRENT_USER, REG_EXPAND_SZ, REG_SZ};
use winreg::{RegKey, RegValue};

use crate::pathvar;

fn expand(text: &str) -> String {
    let source: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let mut buffer = vec![0u16; 32768];
    // SAFETY: `source` is NUL-terminated and the size is that of `buffer`.
    let length = unsafe {
        ExpandEnvironmentStringsW(source.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32)
    } as usize;
    if length == 0 || length > buffer.len() {
        return text.to_string();
    }
    String::from_utf16_lossy(&buffer[..length - 1])
}

pub fn edit_path(dir: &Path, add: bool) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Cannot change your PATH: {e}");
    let dir = dir.to_string_lossy();
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey("Environment")
        .map_err(failed)?;
    let (value, vtype) = match key.get_raw_value("Path") {
        Ok(raw) if raw.vtype == REG_SZ || raw.vtype == REG_EXPAND_SZ => {
            let units: Vec<u16> = raw
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            let text = String::from_utf16(&units)
                .map_err(|_| "Your PATH is not valid text, so it was not changed.".to_string())?;
            (text.trim_end_matches('\0').to_string(), raw.vtype)
        }
        Ok(_) => return Err("Your PATH has an unexpected type, so it was not changed.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), REG_EXPAND_SZ),
        Err(e) => return Err(failed(e)),
    };
    let edit = if add { pathvar::add } else { pathvar::remove };
    let Some(new) = edit(&value, &dir, &expand) else {
        return Ok(());
    };
    let bytes = new
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    key.set_raw_value("Path", &RegValue { bytes, vtype })
        .map_err(failed)
}
