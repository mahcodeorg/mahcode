use std::os::unix::fs::{PermissionsExt as _, symlink};

use super::*;

const DIR: &str = "Telegram files";

fn keep_in(folder: &Path, name: &str, bytes: &[u8]) -> Result<Kept, String> {
    keep(folder, DIR, name, bytes)
}

fn dirs() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let (folder, outside) = (dir.path().join("bot"), dir.path().join("outside"));
    std::fs::create_dir(&folder).unwrap();
    std::fs::create_dir(&outside).unwrap();
    (dir, folder, outside)
}

fn entries(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn a_file_is_new_and_takes_another_name_when_one_is_there() {
    let (_dir, folder, outside) = dirs();
    let first = keep_in(&folder, "a.pdf", b"one").unwrap();
    assert_eq!(first.relative(), "Telegram files/a.pdf");
    assert_eq!(keep_in(&folder, "a.pdf", b"two").unwrap().name, "a-2.pdf");
    // A link planted under the next name is neither followed nor replaced.
    let target = outside.join("victim");
    std::fs::write(&target, "untouched").unwrap();
    symlink(&target, folder.join(DIR).join("a-3.pdf")).unwrap();
    symlink(outside.join("made"), folder.join(DIR).join("a-4.pdf")).unwrap();
    assert_eq!(keep_in(&folder, "a.pdf", b"three").unwrap().name, "a-5.pdf");
    assert_eq!(std::fs::read(folder.join(first.relative())).unwrap(), b"one");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "untouched");
    assert_eq!(entries(&outside), 1);
}

#[test]
fn a_planted_subfolder_or_folder_is_refused() {
    let (dir, folder, outside) = dirs();
    for target in [outside.clone(), outside.join("missing")] {
        symlink(&target, folder.join(DIR)).unwrap();
        let why = keep_in(&folder, "a.txt", b"x").err().unwrap();
        assert!(why.contains("not an ordinary folder"), "{why}");
        std::fs::remove_file(folder.join(DIR)).unwrap();
    }
    std::fs::write(folder.join(DIR), "a file").unwrap();
    assert!(keep_in(&folder, "a.txt", b"x").is_err());
    let link = dir.path().join("linked-bot");
    symlink(&outside, &link).unwrap();
    assert!(keep_in(&link, "a.txt", b"x").is_err());
    assert_eq!(entries(&outside), 0);
}

#[test]
fn a_name_is_only_a_name() {
    let (_dir, folder, _) = dirs();
    for name in ["", "..", ".", "../x", "a/b", "a\\b", ".hidden"] {
        assert!(keep_in(&folder, name, b"x").is_err(), "{name}");
    }
    let long = format!("{}.pdf", "ж".repeat(300));
    assert!(keep_in(&folder, &long, b"x").unwrap().name.ends_with("ж.pdf"));
}

#[test]
fn removal_stays_in_the_directory_that_was_written() {
    let (_dir, folder, outside) = dirs();
    let kept = keep_in(&folder, "a.txt", b"x").unwrap();
    std::fs::write(outside.join("a.txt"), "theirs").unwrap();
    std::fs::rename(folder.join(DIR), folder.join("moved")).unwrap();
    symlink(&outside, folder.join(DIR)).unwrap();
    remove(&kept);
    assert_eq!(std::fs::read_to_string(outside.join("a.txt")).unwrap(), "theirs");
    assert_eq!(entries(&folder.join("moved")), 0);
}

#[test]
fn a_folder_that_cannot_be_written_says_so_without_paths() {
    let (_dir, folder, _) = dirs();
    let mode = |m| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    let result = keep_in(&folder, "a.txt", b"x");
    mode(0o700);
    // Root writes anyway.
    if let Err(why) = result {
        assert!(!why.contains('/'), "{why}");
    }
}
