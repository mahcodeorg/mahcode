use super::drag::{BotDragState, compute_target, drop_place_for, row_shift_y};
use crate::model::sidebar::order::DropPlace;

fn ids() -> Vec<String> {
    vec!["a".into(), "b".into(), "c".into(), "d".into()]
}

#[test]
fn computes_target_and_drop_place_for_down_and_up_drags() {
    let list = ids();
    assert_eq!(compute_target(1, &list, 10.0, 64.0), (1, None));

    let (idx, mv) = compute_target(0, &list, 132.0, 64.0);
    assert_eq!(idx, 2);
    let mv = mv.unwrap();
    assert_eq!(mv.id, "a");
    assert_eq!(mv.target_id, "c");
    assert_eq!(mv.place, DropPlace::After);

    let (idx, mv) = compute_target(3, &list, -140.0, 64.0);
    assert_eq!(idx, 1);
    let mv = mv.unwrap();
    assert_eq!(mv.id, "d");
    assert_eq!(mv.target_id, "b");
    assert_eq!(mv.place, DropPlace::Before);
}

#[test]
fn shifts_only_rows_in_same_section_and_respects_cross_section_isolation() {
    let list = ids();
    let (target_index, drop_move) = compute_target(0, &list, 128.0, 64.0);
    let drag = BotDragState {
        section_key: "bots:p1".into(),
        bot_id: "a".into(),
        start_ids: list,
        from_index: 0,
        row_height: 64.0,
        dy: 128.0,
        target_index,
        drop_move,
    };

    assert_eq!(row_shift_y(&drag, "bots:p1", "a"), 128.0);
    assert_eq!(row_shift_y(&drag, "bots:p1", "b"), -64.0);
    assert_eq!(row_shift_y(&drag, "bots:p1", "c"), -64.0);
    assert_eq!(row_shift_y(&drag, "bots:p1", "d"), 0.0);
    assert_eq!(
        drop_place_for(&drag, "bots:p1", "c"),
        Some(DropPlace::After)
    );

    // Other sections never shift or show a drop line.
    assert_eq!(row_shift_y(&drag, "section:personal", "b"), 0.0);
    assert_eq!(row_shift_y(&drag, "bots:p2", "b"), 0.0);
    assert_eq!(drop_place_for(&drag, "bots:p2", "c"), None);
}
