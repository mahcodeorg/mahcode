use super::order::{
    DropPlace, OrderMove, PendingMove, apply_move, full_order, replay_moves, sort_by_order,
    step_move,
};

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|x| (*x).to_owned()).collect()
}

fn mv(id: &str, target_id: &str, place: DropPlace) -> OrderMove {
    OrderMove {
        id: id.to_owned(),
        target_id: target_id.to_owned(),
        place,
    }
}

#[test]
fn moves_an_id_beside_another_leaving_the_rest() {
    assert_eq!(
        apply_move(&s(&["a", "h", "b", "c"]), &mv("c", "a", DropPlace::Before)),
        s(&["c", "a", "h", "b"])
    );
    assert_eq!(
        apply_move(&s(&["a", "b", "c"]), &mv("a", "b", DropPlace::After)),
        s(&["b", "a", "c"])
    );
    assert_eq!(
        apply_move(&s(&["a", "b"]), &mv("a", "gone", DropPlace::After)),
        s(&["a", "b"])
    );
    assert_eq!(
        apply_move(&s(&["a", "b"]), &mv("a", "a", DropPlace::Before)),
        s(&["a", "b"])
    );
}

#[test]
fn steps_past_the_visible_neighbour_only() {
    assert_eq!(
        step_move(&s(&["a", "c"]), "c", -1),
        Some(mv("c", "a", DropPlace::Before))
    );
    assert_eq!(step_move(&s(&["a", "c"]), "c", 1), None);
    assert_eq!(step_move(&s(&["a", "c"]), "a", -1), None);
    assert_eq!(
        step_move(&s(&["a", "c"]), "a", 1),
        Some(mv("a", "c", DropPlace::After))
    );
    assert_eq!(step_move(&s(&["a", "c"]), "missing", 1), None);
}

#[test]
fn appends_unlisted_ids_and_keeps_unknown_ones_until_over_the_cap() {
    assert_eq!(
        full_order(&s(&["x", "b"]), &s(&["a", "b"]), 10),
        s(&["x", "b", "a"])
    );
    assert_eq!(
        full_order(&s(&["x", "b", "y"]), &s(&["a", "b"]), 3),
        s(&["b", "y", "a"])
    );
}

#[test]
fn sorts_listed_items_first_and_leaves_the_others_as_given() {
    assert_eq!(
        sort_by_order(&s(&["a", "b", "c", "d"]), &s(&["c", "a"]), |x| x.as_str()),
        s(&["c", "a", "b", "d"])
    );
}

#[test]
fn replays_pending_moves_in_order() {
    let known = s(&["a", "b", "c"]);
    let pending = vec![
        PendingMove {
            mv: mv("c", "a", DropPlace::Before),
            known: known.clone(),
        },
        PendingMove {
            mv: mv("b", "c", DropPlace::Before),
            known,
        },
    ];
    assert_eq!(replay_moves(&[], &pending), s(&["b", "c", "a"]));
}

#[test]
fn replays_move_onto_order_another_client_saved_first() {
    let known = s(&["a", "b", "c"]);
    let pending = vec![PendingMove {
        mv: mv("c", "b", DropPlace::Before),
        known,
    }];
    assert_eq!(
        replay_moves(&s(&["b", "a", "c"]), &pending),
        s(&["c", "b", "a"])
    );
}
