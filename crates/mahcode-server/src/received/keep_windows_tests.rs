use super::*;

#[test]
fn a_file_that_cannot_be_kept_says_why() {
    let folder = tempfile::tempdir().unwrap();
    let why = keep(folder.path(), "Files", "bill.pdf", b"%PDF").err();
    let why = why.expect("saving into a bot's folder is not supported here");
    assert!(why.contains("cannot save into a bot's folder"), "{why}");
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}
