use serde_json::Value;

use super::{
    UsageGroup, UsageHeadline, UsageHistory, UsageOverview, UsageWindow, pick_headline,
};

fn assert_overview_round_trip(raw_json: &str) -> UsageOverview {
    let original: Value = serde_json::from_str(raw_json).expect("valid fixture json");
    let dto: UsageOverview = serde_json::from_value(original.clone()).expect("deserialize UsageOverview");
    let round_tripped = serde_json::to_value(&dto).expect("serialize UsageOverview");
    assert_eq!(round_tripped, original);
    dto
}

#[test]
fn round_trips_all_overview_fixtures() {
    let all_ok = assert_overview_round_trip(include_str!(
        "../../../frontend/src/test/fixtures/usage/all-ok.json"
    ));
    assert_eq!(all_ok.providers.len(), 4);
    for provider in &all_ok.providers {
        assert_eq!(pick_headline(&provider.groups), provider.headline);
    }

    let stale = assert_overview_round_trip(include_str!(
        "../../../frontend/src/test/fixtures/usage/stale.json"
    ));
    for provider in &stale.providers {
        assert_eq!(pick_headline(&provider.groups), provider.headline);
    }

    let failed = assert_overview_round_trip(include_str!(
        "../../../frontend/src/test/fixtures/usage/refresh-failed.json"
    ));
    for provider in &failed.providers {
        assert_eq!(pick_headline(&provider.groups), provider.headline);
    }

    let sign_in = assert_overview_round_trip(include_str!(
        "../../../frontend/src/test/fixtures/usage/sign-in-required.json"
    ));
    for provider in &sign_in.providers {
        assert_eq!(pick_headline(&provider.groups), provider.headline);
    }

    let grouped = assert_overview_round_trip(include_str!(
        "../../../frontend/src/test/fixtures/usage/grouped-antigravity.json"
    ));
    for provider in &grouped.providers {
        assert_eq!(pick_headline(&provider.groups), provider.headline);
    }
}

#[test]
fn round_trips_history_fixture() {
    let raw = include_str!("../../../frontend/src/test/fixtures/usage/history.json");
    let original: Value = serde_json::from_str(raw).expect("valid history json");
    let dto: UsageHistory = serde_json::from_value(original.clone()).expect("deserialize UsageHistory");
    let round_tripped = serde_json::to_value(&dto).expect("serialize UsageHistory");
    assert_eq!(round_tripped, original);
}

fn win(id: &str, used_fraction: f64) -> UsageWindow {
    UsageWindow {
        id: id.to_string(),
        label: id.to_string(),
        used_fraction,
        resets_at: None,
        multiplier: None,
    }
}

#[test]
fn pick_headline_returns_none_when_empty() {
    assert_eq!(pick_headline(&[]), None);
    let empty_group = vec![UsageGroup {
        label: "System default".to_string(),
        windows: vec![],
    }];
    assert_eq!(pick_headline(&empty_group), None);
}

#[test]
fn pick_headline_selects_highest_used_fraction() {
    let groups = vec![
        UsageGroup {
            label: "Claude/GPT".to_string(),
            windows: vec![win("5h", 0.3), win("weekly", 0.85)],
        },
        UsageGroup {
            label: "Gemini".to_string(),
            windows: vec![win("5h", 0.92), win("weekly", 0.1)],
        },
    ];
    assert_eq!(
        pick_headline(&groups),
        Some(UsageHeadline {
            group: "Gemini".to_string(),
            window_id: "5h".to_string(),
        })
    );
}

#[test]
fn pick_headline_breaks_ties_by_shortest_window() {
    let groups = vec![UsageGroup {
        label: "System default".to_string(),
        windows: vec![
            win("monthly", 0.5),
            win("weekly", 0.5),
            win("daily", 0.5),
            win("5h", 0.5),
        ],
    }];
    assert_eq!(
        pick_headline(&groups),
        Some(UsageHeadline {
            group: "System default".to_string(),
            window_id: "5h".to_string(),
        })
    );

    let unknown_vs_monthly = vec![UsageGroup {
        label: "System default".to_string(),
        windows: vec![win("custom", 0.7), win("monthly", 0.7)],
    }];
    assert_eq!(
        pick_headline(&unknown_vs_monthly),
        Some(UsageHeadline {
            group: "System default".to_string(),
            window_id: "monthly".to_string(),
        })
    );
}
