use chrono::Utc;

use crate::db::{Database, ProjectRecord};

#[test]
fn a_project_folder_in_another_alphabet_is_shown_as_it_is_called() {
    let db = Database::open_in_memory().unwrap();
    let root = tempfile::tempdir().unwrap();
    for (id, folder) in [("a", "My Folder Проект ünï"), ("b", "plain app")] {
        let path = root.path().join(folder);
        std::fs::create_dir(&path).unwrap();
        db.insert_project(&ProjectRecord {
            id: id.into(),
            path: path.to_string_lossy().into_owned(),
            name: folder.into(),
            created_at: Utc::now(),
        })
        .unwrap();
    }
    let foreign = db.ensure_primary_workspace("a").unwrap();
    assert_eq!(foreign.display_name.as_deref(), Some("My Folder Проект ünï"));
    assert!(foreign.name.is_ascii());
    assert_eq!(db.ensure_primary_workspace("b").unwrap().display_name, None);
}
