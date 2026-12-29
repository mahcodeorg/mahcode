use super::picker::{
    Action, Catalog, Effort, FAVORITES, Nav, Pane, Press, Row, chosen, context_label, deduplicate,
    efforts, press, with_effort,
};
use super::types::{Engine, Model};

fn model(id: &str, name: &str) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        provider: id.split('/').next().unwrap_or_default().into(),
        ..Model::default()
    }
}

fn models() -> Vec<Model> {
    let mut old = model("claude-code/opus-old", "Opus Old");
    old.secondary = true;
    let mut opus = model("claude-code/opus", "Opus");
    opus.reasoning_efforts = vec!["low".into(), "medium".into(), "max".into()];
    vec![
        model("zeta/glm-5.3", "GLM-5.3"),
        opus,
        old,
        model("codex/gpt", "GPT"),
        model("alpha/tiny#low", "Tiny (Low)"),
        model("alpha/tiny#high", "Tiny (High)"),
    ]
}

fn names(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            Row::Model { model, .. } => model.name.clone(),
            Row::Older { count, .. } => format!("older {count}"),
        })
        .collect()
}

#[test]
fn effort_variants_are_one_row_and_keep_the_chosen_effort() {
    let all = models();
    assert_eq!(deduplicate(&all).len(), 5);
    assert_eq!(efforts(&all, "alpha/tiny"), [Effort::Low, Effort::High]);
    assert_eq!(
        with_effort(&all, "alpha/tiny#low", Effort::High),
        "alpha/tiny#high"
    );
    // The provider's own word for the top step.
    assert_eq!(
        with_effort(&all, "claude-code/opus", Effort::Max),
        "claude-code/opus#max"
    );
    let kept = chosen(&all, "claude-code/opus", Some("codex/gpt#medium"));
    assert_eq!(kept, "claude-code/opus#medium");
    assert_eq!(chosen(&all, "codex/gpt", Some("x/y#low")), "codex/gpt");
}

#[test]
fn tools_lead_and_a_signed_out_one_lists_nothing() {
    let list = deduplicate(&models());
    let engines = [Engine {
        id: "codex".into(),
        status: "signed_out".into(),
    }];
    let pinned = vec!["alpha/tiny".to_owned(), "codex/gpt".to_owned()];
    let catalog = Catalog {
        models: &list,
        favorites: Some(&pinned),
        engines: &engines,
    };
    let providers = catalog.providers();
    let shown: Vec<(&str, usize)> = providers
        .iter()
        .map(|p| (p.key.as_str(), p.count))
        .collect();
    assert_eq!(
        shown,
        [
            (FAVORITES, 1),
            ("claude-code", 2),
            ("codex", 0),
            ("alpha", 1),
            ("zeta", 1)
        ]
    );
    assert!(catalog.rows("", "codex", false).is_empty());
    assert_eq!(catalog.initial_panel(Some("zeta/glm-5.3#high")), "zeta");
    assert_eq!(catalog.initial_panel(None), FAVORITES);
}

#[test]
fn older_versions_fold_and_search_ignores_separators() {
    let list = deduplicate(&models());
    let catalog = Catalog {
        models: &list,
        favorites: None,
        engines: &[],
    };
    assert_eq!(
        names(&catalog.rows("", "claude-code", false)),
        ["Opus", "older 1"]
    );
    assert_eq!(
        names(&catalog.rows("", "claude-code", true)),
        ["Opus", "older 1", "Opus Old"]
    );
    assert_eq!(
        names(&catalog.rows("glm53", "claude-code", false)),
        ["GLM-5.3"]
    );
    assert!(catalog.rows("nothing like it", "", false).is_empty());
}

#[test]
fn arrows_move_within_and_between_the_panes() {
    let list = deduplicate(&models());
    let catalog = Catalog {
        models: &list,
        favorites: None,
        engines: &[],
    };
    let providers = catalog.providers();
    let rows = catalog.rows("", "claude-code", false);
    let step = |nav, key| press(nav, key, false, &rows, &providers, "claude-code").unwrap();
    let start = Nav::default();
    assert_eq!(
        step(start, Press::Up).0.active,
        Some(1),
        "wraps to the last row"
    );
    let (nav, _) = step(start, Press::Left);
    assert_eq!(nav.pane, Pane::Providers);
    assert_eq!(
        step(nav, Press::Down).1,
        Some(Action::Panel("codex".into()))
    );
    let (nav, _) = step(nav, Press::Right);
    assert_eq!((nav.pane, nav.active), (Pane::Models, Some(0)));
    assert_eq!(
        step(nav, Press::Enter).1,
        Some(Action::Choose("claude-code/opus".into()))
    );
    assert_eq!(step(nav, Press::Escape).1, Some(Action::Close));
    // While searching, left and right stay with the text.
    assert!(press(nav, Press::Left, true, &rows, &providers, "").is_none());
}

#[test]
fn context_sizes_read_short() {
    let sizes: Vec<String> = [200_000, 1_000_000, 1_500_000, 262_144, 512]
        .into_iter()
        .map(context_label)
        .collect();
    assert_eq!(sizes, ["200k", "1M", "1.5M", "262k", "512"]);
}
