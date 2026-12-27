//! Every route of the daemon has to say what a private chat means for it.

use std::collections::BTreeSet;
use std::path::Path;

use super::gate::{Guard, ROUTES};

fn sources(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            // The relay server is another program, not the daemon's API.
            if !path.ends_with("relay") {
                sources(root, &path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs")
            && !path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .contains("test")
            && !path.ends_with("gate.rs")
        {
            out.push(std::fs::read_to_string(path).unwrap());
        }
    }
}

/// The paths given to `.route(` anywhere in this crate.
fn registered() -> BTreeSet<String> {
    let mut files = Vec::new();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    sources(&src, &src, &mut files);
    let mut routes = BTreeSet::new();
    for source in files {
        for after in source.split(".route(").skip(1) {
            let literal = after.trim_start().strip_prefix('"');
            if let Some(path) = literal.and_then(|rest| rest.split('"').next())
                && path.starts_with("/api/")
            {
                routes.insert(path.to_string());
            }
        }
    }
    routes
}

#[test]
fn every_route_is_classified_for_private_chats() {
    let listed: BTreeSet<String> = ROUTES.iter().map(|(path, _)| (*path).to_string()).collect();
    assert_eq!(listed.len(), ROUTES.len(), "a route is listed twice");
    let registered = registered();
    let missing: Vec<_> = registered.difference(&listed).collect();
    assert!(
        missing.is_empty(),
        "add these to privacy::gate::ROUTES, saying what a private chat means for them: {missing:?}"
    );
    let gone: Vec<_> = listed.difference(&registered).collect();
    assert!(gone.is_empty(), "no longer registered: {gone:?}");
}

#[test]
fn avatar_model_and_vrma_routes_are_open() {
    for route in ["/api/avatars-3d/{id}/model", "/api/avatars-3d/vrma/{clip}"] {
        let guard = ROUTES
            .iter()
            .find(|(path, _)| *path == route)
            .map(|(_, guard)| *guard);
        assert_eq!(guard, Some(Guard::Open), "{route} must be Guard::Open");
    }
}
