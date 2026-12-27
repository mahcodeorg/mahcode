use super::{new_project_path, unquote};

fn refusal(raw: &str) -> String {
    new_project_path(raw).unwrap_err().to_string()
}

#[test]
fn one_pair_of_quotes_is_removed() {
    assert_eq!(unquote("  \"/a b\"  "), "/a b");
    assert_eq!(unquote("'/a'"), "/a");
    assert_eq!(unquote("\"\"/a\"\""), "\"/a\"");
    assert_eq!(unquote("\"/a"), "\"/a");
    assert_eq!(unquote("\""), "\"");
}

#[test]
fn only_an_existing_folder_with_a_full_path_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().to_string_lossy().into_owned();
    assert_eq!(new_project_path(&text).unwrap(), text);
    assert_eq!(new_project_path(&format!(" \"{text}\" ")).unwrap(), text);

    let file = dir.path().join("f.txt");
    std::fs::write(&file, "x").unwrap();
    assert!(refusal(&file.to_string_lossy()).contains("is a file"));
    assert!(refusal(&dir.path().join("missing").to_string_lossy()).contains("does not exist"));
    assert!(refusal("relative/folder").contains("not a full path"));
    assert!(refusal(".").contains("not a full path"));
    assert!(refusal("  ").contains("Enter the folder"));
}

#[cfg(windows)]
#[test]
fn windows_paths_are_stored_with_one_spelling() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().to_string_lossy().into_owned();
    let slashed = format!("{}/", text.replace('\\', "/"));
    assert_eq!(new_project_path(&slashed).unwrap(), text);
    assert!(refusal(r"\rooted-without-drive").contains("not a full path"));
}
