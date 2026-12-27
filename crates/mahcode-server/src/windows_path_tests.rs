use std::path::{Path, PathBuf};

use super::{expand_env_vars_with, is_dir_in_list, merge_windows_path_lists};

#[test]
fn expands_known_env_vars_and_preserves_unknown() {
    let lookup = |name: &str| match name.to_ascii_lowercase().as_str() {
        "userprofile" => Some(r"C:\Users\alice".to_string()),
        "appdata" => Some(r"C:\Users\alice\AppData\Roaming".to_string()),
        _ => None,
    };
    let expanded = expand_env_vars_with(
        r"%USERPROFILE%\.local\bin;%AppData%\npm;%UNKNOWN_VAR%\bin;%%literal%%",
        lookup,
    );
    assert_eq!(
        expanded,
        r"C:\Users\alice\.local\bin;C:\Users\alice\AppData\Roaming\npm;%UNKNOWN_VAR%\bin;%%literal%%"
    );
}

#[test]
fn merges_and_deduplicates_windows_paths_case_insensitively() {
    let merged = merge_windows_path_lists(&[
        r#" C:\Users\alice\.local\bin ; "C:\Program Files\nodejs\" ; ; "#.to_string(),
        r"c:\users\alice\.local\bin\;C:\Users\alice\AppData\Roaming\npm".to_string(),
        r"C:\Program Files\nodejs".to_string(),
    ]);
    assert_eq!(
        merged,
        vec![
            PathBuf::from(r"C:\Users\alice\.local\bin"),
            PathBuf::from(r"C:\Program Files\nodejs\"),
            PathBuf::from(r"C:\Users\alice\AppData\Roaming\npm"),
        ]
    );
}

#[test]
fn dir_membership_handles_windows_case_and_trailing_slash() {
    let dirs = vec![PathBuf::from(r"C:\Users\alice\.local\bin\")];
    assert!(is_dir_in_list(
        Path::new(r"c:\users\alice\.local\bin"),
        &dirs,
        true
    ));
    assert!(!is_dir_in_list(
        Path::new(r"c:\users\alice\other"),
        &dirs,
        true
    ));
    assert!(!is_dir_in_list(
        Path::new(r"c:\users\alice\.local\bin"),
        &dirs,
        false
    ));
}
