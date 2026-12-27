use super::*;

fn expand(text: &str) -> String {
    text.replace("%LOCALAPPDATA%", "C:\\Users\\me\\AppData\\Local")
}

const DIR: &str = "C:\\Users\\me\\AppData\\Local\\Programs\\mahcode";

#[test]
fn appends_once_and_leaves_the_rest_as_written() {
    assert_eq!(add("", DIR, &expand).unwrap(), DIR);
    assert_eq!(add("%X%\\a;C:\\b;", DIR, &expand).unwrap(), format!("%X%\\a;C:\\b;{DIR}"));
    let written = "%LOCALAPPDATA%\\programs\\MAHCODE\\";
    assert_eq!(add(written, DIR, &expand), None);
    assert_eq!(add(&format!("\"{DIR}\""), DIR, &expand), None);
}

#[test]
fn a_full_path_is_not_extended() {
    assert_eq!(add(&"a".repeat(32760), DIR, &expand), None);
}

#[test]
fn removes_only_our_entries() {
    let value = format!("%X%\\a;{DIR};;C:\\b;%LOCALAPPDATA%\\Programs\\mahcode\\");
    assert_eq!(remove(&value, DIR, &expand).unwrap(), "%X%\\a;;C:\\b");
    assert_eq!(remove("C:\\a;C:\\b", DIR, &expand), None);
    assert_eq!(remove(DIR, DIR, &expand).unwrap(), "");
}
