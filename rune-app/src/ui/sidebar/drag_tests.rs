use super::drag::{RowBox, move_to, target_slot};
use crate::model::sidebar::order::DropPlace;

/// Rows 70, 90, 70 and 70 tall, 2 apart, as with and without a role line.
fn rows() -> Vec<RowBox> {
    let mut top = 100.0;
    [("a", 70.0), ("b", 90.0), ("c", 70.0), ("d", 70.0)]
        .into_iter()
        .map(|(id, height)| {
            let row = RowBox {
                id: id.into(),
                top,
                height,
            };
            top += height + 2.0;
            row
        })
        .collect()
}

#[test]
fn a_neighbour_gives_way_once_the_leading_edge_passes_its_middle() {
    let rows = rows();
    // "a" is 70 tall; "b" spans 172..262, its middle at 217.
    assert_eq!(target_slot(&rows, 0, 100.0), 0);
    assert_eq!(target_slot(&rows, 0, 146.0), 0);
    assert_eq!(target_slot(&rows, 0, 148.0), 1);
    assert_eq!(target_slot(&rows, 0, 9_000.0), 3);
    // "d" spans 336..406; upwards its top edge has to pass the middle of "c" (299).
    assert_eq!(target_slot(&rows, 3, 300.0), 3);
    assert_eq!(target_slot(&rows, 3, 298.0), 2);
    assert_eq!(target_slot(&rows, 3, -9_000.0), 0);
}

#[test]
fn the_move_names_the_neighbour_and_the_side() {
    let rows = rows();
    assert_eq!(move_to(&rows, 1, 1), None);
    let down = move_to(&rows, 0, 2).unwrap();
    assert_eq!((down.id.as_str(), down.target_id.as_str()), ("a", "c"));
    assert_eq!(down.place, DropPlace::After);
    let up = move_to(&rows, 3, 1).unwrap();
    assert_eq!((up.id.as_str(), up.target_id.as_str()), ("d", "b"));
    assert_eq!(up.place, DropPlace::Before);
}
