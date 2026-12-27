use super::*;

#[test]
fn rotates_at_the_limit_and_keeps_one_old_file() {
    let dir = std::env::temp_dir().join(format!("mahcode-launcher-log-{}", std::process::id()));
    let path = dir.join("server.log");
    let mut log = RotatingLog::open(&path, 10).unwrap();
    for line in ["aaaaaaaa\n", "bbbbbbbb\n", "cccccccc\n"] {
        log.write(line.as_bytes()).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "cccccccc\n");
    assert_eq!(std::fs::read_to_string(dir.join("server.log.1")).unwrap(), "bbbbbbbb\n");
    drop(log);
    // Reopening continues the same file.
    let mut log = RotatingLog::open(&path, 100).unwrap();
    log.write(b"d\n").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "cccccccc\nd\n");
    std::fs::remove_dir_all(dir).unwrap();
}
