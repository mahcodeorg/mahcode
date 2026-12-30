use mahcode_app::model::cards::{Mailbox, WorkerReport};
use mahcode_app::model::mail::{Peer, SentState};
use mahcode_app::model::rail::{
    MAX_PREVIEW_CHARS, MAX_VISIBLE_TICKS, RailTurn, day_marks, format_preview, ratio_of_turn,
    ratio_of_view, ticks, turn_at_ratio, turns,
};
use mahcode_app::model::rows::{Gap, Row, RowKind};

fn row(key: &str, kind: RowKind) -> Row {
    Row {
        key: key.to_owned(),
        gap: Gap::Turn,
        kind,
    }
}

fn turn_at(row_idx: usize, key: &str, at: &str) -> RailTurn {
    RailTurn {
        row: row_idx,
        key: key.to_owned(),
        at: at.to_owned(),
        preview: String::new(),
    }
}

#[test]
fn turns_selects_expected_row_kinds_and_skips_sent_mail_and_replies() {
    let rows = vec![
        row("d1", RowKind::Day("2026-12-26T10:00:00Z".into())),
        row(
            "u1",
            RowKind::User {
                text: "  Hello   world  \n\n  friend ".into(),
                at: "2026-12-26T10:00:00Z".into(),
                telegram: false,
                delivery: None,
            },
        ),
        row(
            "r1",
            RowKind::Reply {
                text: "Hi".into(),
                streaming: false,
                duration_ms: None,
            },
        ),
        row(
            "w1",
            RowKind::Worker(
                WorkerReport {
                    title: "Build".into(),
                    session_id: "s1".into(),
                    short_id: "s1".into(),
                    workspace: None,
                    outcome: "completed".into(),
                    body: "Build passed cleanly".into(),
                },
                "2026-12-26T10:05:00Z".into(),
            ),
        ),
        row(
            "p1",
            RowKind::Ping {
                name: "Standup".into(),
                body: "Check status".into(),
                at: "2026-12-26T10:10:00Z".into(),
            },
        ),
        row(
            "mb1",
            RowKind::Mailbox(
                Mailbox {
                    file: "MAILBOX.md".into(),
                    branch: "main".into(),
                    entries: Vec::new(),
                    body: "Heads up from peer".into(),
                },
                "2026-12-26T10:15:00Z".into(),
            ),
        ),
        row(
            "m-in",
            RowKind::Mail {
                peer: Peer {
                    name: "Bot A".into(),
                    ..Peer::default()
                },
                body: "Incoming mail".into(),
                keep_breaks: false,
                at: "2026-12-26T10:20:00Z".into(),
                sent: None,
            },
        ),
        row(
            "m-out",
            RowKind::Mail {
                peer: Peer {
                    name: "Bot B".into(),
                    ..Peer::default()
                },
                body: "Outgoing mail".into(),
                keep_breaks: false,
                at: "2026-12-26T10:21:00Z".into(),
                sent: Some(SentState::Sent),
            },
        ),
        row(
            "o1",
            RowKind::Origin {
                badge: "AUTO",
                title: "Nightly".into(),
                session_id: None,
                task: true,
                body: "Run checks".into(),
                at: "2026-12-26T10:25:00Z".into(),
            },
        ),
    ];

    let got = turns(&rows);
    let keys: Vec<&str> = got.iter().map(|t| t.key.as_str()).collect();
    let row_idxs: Vec<usize> = got.iter().map(|t| t.row).collect();
    assert_eq!(keys, vec!["u1", "w1", "p1", "mb1", "m-in", "o1"]);
    assert_eq!(row_idxs, vec![1, 3, 4, 5, 6, 8]);
    assert_eq!(got[0].preview, "Hello world friend");
    assert_eq!(got[1].preview, "Build passed cleanly");
    assert_eq!(got[2].preview, "Check status");
    assert_eq!(got[3].preview, "Heads up from peer");
    assert_eq!(got[4].preview, "Incoming mail");
    assert_eq!(got[5].preview, "Run checks");
}

#[test]
fn format_preview_strips_attachments_collapses_and_truncates_on_chars() {
    let att = "11111111-1111-1111-1111-111111111111";
    let file = "22222222-2222-2222-2222-222222222222";
    let raw = format!("/home/u/.mahcode/attachments/{att}/{file}.png\n\n  Hello   there  ");
    assert_eq!(format_preview(&raw, MAX_PREVIEW_CHARS), "Hello there");

    let multi = "αβγδεζηθικλμνξοπρστυφχψωαβγδεζηθικλμνξοπρστυφχψω";
    let cut = format_preview(multi, MAX_PREVIEW_CHARS);
    assert_eq!(cut.chars().count(), MAX_PREVIEW_CHARS);
    assert!(cut.ends_with('…'));

    let exact: String = "a".repeat(MAX_PREVIEW_CHARS);
    assert_eq!(format_preview(&exact, MAX_PREVIEW_CHARS), exact);
    assert_eq!(format_preview("   \n\t  ", MAX_PREVIEW_CHARS), "");
}

#[test]
fn ratio_and_turn_mapping_handle_edge_cases() {
    assert_eq!(ratio_of_turn(0, 0), 0.0);
    assert_eq!(ratio_of_turn(0, 1), 0.0);
    assert_eq!(ratio_of_turn(0, 2), 0.0);
    assert_eq!(ratio_of_turn(1, 2), 1.0);
    assert!((ratio_of_turn(1, 5) - 0.25).abs() < 1e-6);
    assert_eq!(ratio_of_turn(99, 5), 1.0);

    assert_eq!(turn_at_ratio(0.5, 0), 0);
    assert_eq!(turn_at_ratio(0.5, 1), 0);
    assert_eq!(turn_at_ratio(0.0, 2), 0);
    assert_eq!(turn_at_ratio(0.49, 2), 0);
    assert_eq!(turn_at_ratio(0.5, 2), 1);
    assert_eq!(turn_at_ratio(1.0, 2), 1);
    assert_eq!(turn_at_ratio(f32::NAN, 10), 0);
    assert_eq!(turn_at_ratio(f32::INFINITY, 10), 0);
    assert_eq!(turn_at_ratio(-0.5, 10), 0);
}

#[test]
fn ratio_of_view_interpolates_between_turns_and_hits_ends() {
    assert_eq!(ratio_of_view(&[], 0, 0, 0), 0.0);
    assert_eq!(ratio_of_view(&[turn_at(2, "t0", "")], 10, 0, 5), 0.0);

    let ts = vec![
        turn_at(2, "t0", ""),
        turn_at(10, "t1", ""),
        turn_at(30, "t2", ""),
    ];
    // Top of chat gives row 0 (before first turn -> 0).
    assert_eq!(ratio_of_view(&ts, 40, 0, 10), 0.0);
    // Bottom of chat gives row 39 (after last turn -> 1).
    assert_eq!(ratio_of_view(&ts, 40, 30, 10), 1.0);
    // Middle between turn 0 (row 2) and turn 1 (row 10) -> p = 6 -> ratio = 0.25.
    let mid = ratio_of_view(&ts, 100, 6, 1);
    assert!((mid - 0.25).abs() < 1e-4, "expected 0.25, got {mid}");
    // Midpoint between turn 1 (row 10) and turn 2 (row 30) -> p = 20 -> ratio = 0.75.
    let mid2 = ratio_of_view(&ts, 100, 20, 1);
    assert!((mid2 - 0.75).abs() < 1e-4, "expected 0.75, got {mid2}");
    // Same-row turns never produce NaN.
    let same = vec![turn_at(5, "a", ""), turn_at(5, "b", "")];
    let r = ratio_of_view(&same, 10, 5, 1);
    assert!(r.is_finite());
}

#[test]
fn ticks_cover_small_threshold_and_large_counts() {
    assert!(ticks(0, MAX_VISIBLE_TICKS).is_empty());
    assert!(ticks(1, MAX_VISIBLE_TICKS).is_empty());
    assert!(ticks(5, 0).is_empty());

    let t2 = ticks(2, MAX_VISIBLE_TICKS);
    assert_eq!(t2, vec![(0, 0.0), (1, 1.0)]);

    let t40 = ticks(40, MAX_VISIBLE_TICKS);
    assert_eq!(t40.len(), 40);
    assert_eq!(t40[0], (0, 0.0));
    assert_eq!(t40[39], (39, 1.0));

    let t41 = ticks(41, MAX_VISIBLE_TICKS);
    assert_eq!(t41.len(), MAX_VISIBLE_TICKS);
    assert_eq!(t41.first().unwrap().0, 0);
    assert_eq!(t41.last().unwrap().0, 40);

    let t500 = ticks(500, MAX_VISIBLE_TICKS);
    assert_eq!(t500.len(), MAX_VISIBLE_TICKS);
    assert_eq!(t500.first().unwrap().0, 0);
    assert_eq!(t500.last().unwrap().0, 499);
    for w in t500.windows(2) {
        assert!(w[0].0 < w[1].0);
        assert!(w[0].1 < w[1].1);
    }

    assert_eq!(ticks(10, 1), vec![(0, 0.0)]);
}

#[test]
fn day_marks_keeps_newest_when_days_collide_and_skips_empty_keys() {
    let ts = vec![
        turn_at(0, "t0", ""),
        turn_at(1, "t1", "d1"),
        turn_at(2, "t2", "d1"),
        turn_at(3, "t3", "d2"),
        turn_at(4, "t4", "d3"),
        turn_at(5, "t5", "d4"),
        turn_at(6, "t6", "d4"),
        turn_at(7, "t7", "d4"),
        turn_at(8, "t8", "d4"),
        turn_at(9, "t9", "d4"),
    ];
    let day = |s: &str| s.to_owned();
    // track_h = 90 pt -> 10 pt per turn. min_gap = 14 pt.
    // Candidates: d1@1 (y=10), d2@3 (y=30), d3@4 (y=40), d4@5 (y=50).
    // From newest: keep d4 (50), drop d3 (40, gap 10), keep d2 (30, gap 20), keep d1 (10, gap 20).
    let marks = day_marks(&ts, day, 90.0, 14.0);
    let idxs: Vec<usize> = marks.iter().map(|&(i, _)| i).collect();
    assert_eq!(idxs, vec![1, 3, 5]);

    // Track height 0: all days collide at y=0, only the newest day survives.
    let collapsed = day_marks(&ts, day, 0.0, 14.0);
    assert_eq!(collapsed.len(), 1);
    assert_eq!(collapsed[0].0, 5);
}
