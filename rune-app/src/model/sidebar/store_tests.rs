use super::api::{Data, Want};
use super::store::Store;
use super::types::Project;

#[test]
fn apply_tracks_changes_and_ignores_identical_updates() {
    let mut store = Store::default();
    let p = vec![Project {
        id: "p1".into(),
        name: "Alpha".into(),
        ..Default::default()
    }];
    assert!(store.apply(&Want::Projects, Ok(Data::Projects(p.clone()))));
    assert_eq!(store.revision, 1);
    assert!(store.projects_loaded);
    assert_eq!(store.projects, p);

    assert!(!store.apply(&Want::Projects, Ok(Data::Projects(p.clone()))));
    assert_eq!(store.revision, 1);

    assert!(store.apply(&Want::Projects, Err("offline".into())));
    assert_eq!(store.revision, 2);
    assert_eq!(store.error(), Some("offline"));
    // Keeps last good data on error.
    assert_eq!(store.projects, p);

    assert!(!store.apply(&Want::Projects, Err("offline".into())));
    assert_eq!(store.revision, 2);

    assert!(store.apply(&Want::Projects, Ok(Data::Projects(p))));
    assert_eq!(store.revision, 3);
    assert_eq!(store.error(), None);
}
