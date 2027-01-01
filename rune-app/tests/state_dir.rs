use std::path::PathBuf;

use mahcode_app::model::store::state_dir_for;

fn dir(os: &str, xdg: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    let path = |p: &str| PathBuf::from(p);
    state_dir_for(os, xdg.map(path), home.map(path), "mahcode-app")
}

#[test]
fn ios_keeps_state_where_an_app_may_create_folders() {
    assert_eq!(
        dir("ios", None, Some("/container")),
        Some(PathBuf::from(
            "/container/Library/Application Support/mahcode-app"
        ))
    );
}

#[test]
fn desktop_and_android_fallback_paths_stay_where_they_were() {
    for os in ["macos", "linux", "android"] {
        assert_eq!(
            dir(os, None, Some("/home/ada")),
            Some(PathBuf::from("/home/ada/.local/state/mahcode-app")),
            "{os}"
        );
    }
}

#[test]
fn an_absolute_xdg_state_home_comes_first() {
    for os in ["ios", "macos", "linux"] {
        assert_eq!(
            dir(os, Some("/state"), Some("/home/ada")),
            Some(PathBuf::from("/state/mahcode-app")),
            "{os}"
        );
        assert_eq!(
            dir(os, Some("/state"), None),
            Some(PathBuf::from("/state/mahcode-app")),
            "{os}"
        );
    }
    assert_eq!(
        dir("linux", Some("relative"), Some("/home/ada")),
        Some(PathBuf::from("/home/ada/.local/state/mahcode-app"))
    );
    assert_eq!(dir("linux", None, None), None);
}
