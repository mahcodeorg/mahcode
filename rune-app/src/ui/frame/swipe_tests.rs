use super::swipe::*;

fn touch(direction: Direction) -> Touch {
    Touch {
        direction,
        finger: true,
        start_x: 20.0,
        area_width: 400.0,
        text_selected: false,
        overlay_open: false,
    }
}

#[test]
fn a_sideways_swipe_in_the_right_direction_is_a_drag() {
    assert_eq!(intent(3.0, 2.0, Direction::Opening), Intent::Pending);
    assert_eq!(intent(30.0, 4.0, Direction::Opening), Intent::Drag);
    assert_eq!(intent(-30.0, 4.0, Direction::Closing), Intent::Drag);
}

#[test]
fn the_wrong_direction_or_a_mostly_vertical_swipe_is_left_alone() {
    assert_eq!(intent(-30.0, 2.0, Direction::Opening), Intent::Other);
    assert_eq!(intent(30.0, 2.0, Direction::Closing), Intent::Other);
    assert_eq!(intent(20.0, 30.0, Direction::Opening), Intent::Other);
    // Diagonal, but not clearly sideways: 1.2 times more across than down is needed.
    assert_eq!(intent(30.0, 26.0, Direction::Opening), Intent::Other);
    assert_eq!(intent(30.0, 24.0, Direction::Opening), Intent::Drag);
}

#[test]
fn a_slow_release_commits_after_forty_percent_of_the_width() {
    assert!(!commits(100.0, 0.0, 300.0));
    assert!(!commits(119.0, 0.0, 300.0));
    assert!(commits(120.0, 0.0, 300.0));
    assert!(commits(300.0, 0.0, 300.0));
}

#[test]
fn a_quick_flick_commits_at_any_distance_but_not_when_it_goes_back() {
    assert!(commits(20.0, 0.5, 300.0));
    assert!(commits(9.0, 0.4, 300.0));
    // A flick that has not left the slop yet is a tap.
    assert!(!commits(5.0, 0.9, 300.0));
    // Pulled past the threshold, then flicked back the other way: stays put.
    assert!(!commits(200.0, -0.5, 300.0));
    // Not quick enough to count as a flick.
    assert!(!commits(20.0, 0.39, 300.0));
}

#[test]
fn the_drawer_follows_the_finger_in_both_directions() {
    assert_eq!(fraction(0.0, Direction::Opening, 300.0), 0.0);
    assert_eq!(fraction(150.0, Direction::Opening, 300.0), 0.5);
    assert_eq!(fraction(900.0, Direction::Opening, 300.0), 1.0);
    assert_eq!(fraction(-50.0, Direction::Opening, 300.0), 0.0);
    assert_eq!(fraction(0.0, Direction::Closing, 300.0), 1.0);
    assert_eq!(fraction(-150.0, Direction::Closing, 300.0), 0.5);
    assert_eq!(fraction(80.0, Direction::Closing, 300.0), 1.0);
}

#[test]
fn the_drawer_is_ninety_two_percent_wide_and_at_most_480() {
    assert!((panel_width(390.0) - 358.8).abs() < 0.01);
    assert!((panel_width(360.0) - 331.2).abs() < 0.01);
    assert_eq!(panel_width(899.0), 480.0);
    assert_eq!(panel_width(500.0), 460.0);
}

#[test]
fn an_opening_swipe_must_start_in_the_left_half() {
    let mut t = touch(Direction::Opening);
    assert!(!guarded(t));
    t.start_x = 200.0;
    assert!(!guarded(t), "the middle is still inside the zone");
    t.start_x = 201.0;
    assert!(guarded(t));
}

#[test]
fn a_mouse_never_opens_or_closes_the_drawer() {
    for direction in [Direction::Opening, Direction::Closing] {
        let mut t = touch(direction);
        t.finger = false;
        assert!(guarded(t));
    }
}

#[test]
fn selected_text_and_overlays_keep_their_own_drags() {
    let mut t = touch(Direction::Opening);
    t.text_selected = true;
    assert!(guarded(t));
    // Closing does not mind a selection: the drawer itself is on top.
    let mut c = touch(Direction::Closing);
    c.text_selected = true;
    assert!(!guarded(c));
    for direction in [Direction::Opening, Direction::Closing] {
        let mut o = touch(direction);
        o.overlay_open = true;
        assert!(guarded(o));
    }
}

#[test]
fn a_closing_swipe_may_start_anywhere() {
    let mut t = touch(Direction::Closing);
    t.start_x = 390.0;
    assert!(!guarded(t));
}
