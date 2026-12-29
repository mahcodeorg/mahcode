//! The Schedules page with real clicks and keys: floating menus, the calendar, what an edit
//! sends, the preview, and one request per schedule.

mod prefs_support;

use mahcode_app::model::overview::types::{Automation, Schedule};
use mahcode_app::model::settings::types::{Command, Reply, SchedulePreview};
use mahcode_app::model::settings::zoned;
use mahcode_app::ui::preferences::ScheduleEditor;
use prefs_support::*;
use rune::Key;
use serde_json::json;

fn schedules_page(name: &str, items: Vec<Automation>) -> (Harness, u64) {
    let mut h = Harness::new(name, WIDE, single_bot(false), "bot-b1");
    h.click("overview-settings");
    let opening = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.click("prefs-nav-0-3");
    h.deliver(
        opening,
        Reply::SchedulesLoaded {
            bot_id: "b1".into(),
            result: Ok(items),
        },
    );
    h.pref_cmds.clear();
    (h, opening)
}

fn editor(h: &Harness) -> &ScheduleEditor {
    let session = h.rt.state.preferences.session.as_ref().unwrap();
    session.schedules.editor.as_ref().unwrap()
}

fn bounded() -> Automation {
    Automation {
        id: "s1".into(),
        name: "Weekdays".into(),
        prompt: "Check the garden.".into(),
        enabled: true,
        schedule: Schedule {
            kind: "cron".into(),
            // Days written out: rebuilding would turn them into a range.
            expr: "0 9 * * 1,2,3,4,5".into(),
            timezone: "Europe/Helsinki".into(),
            active_until: Some("2027-03-01T22:00:00Z".into()),
            ..Schedule::default()
        },
        ..Automation::default()
    }
}

#[test]
fn a_new_schedule_takes_the_local_zone_and_a_time_to_come() {
    let (mut h, _) = schedules_page("sched_new", Vec::new());
    h.click("prefs-sched-add");
    assert_eq!(editor(&h).builder.timezone, zoned::local_zone());
    let tomorrow = chrono::Local::now().date_naive().succ_opt().unwrap();
    assert_eq!(editor(&h).once_date, tomorrow.to_string());
}

#[test]
fn menus_float_over_the_dialog_and_escape_closes_only_them() {
    let (mut h, _) = schedules_page("sched_menus", Vec::new());
    h.click("prefs-sched-add");
    let footer = h.rt.find("sched-ed-save").unwrap();
    h.click("sched-ed-tz-btn");
    assert!(h.rt.find("sched-ed-tz-menu").is_some());
    assert_eq!(h.rt.find("sched-ed-save").unwrap(), footer);
    h.key(Key::Escape);
    assert!(h.rt.find("sched-ed-tz-menu").is_none());
    assert!(h.rt.find("sched-ed-save").is_some(), "the editor stays");

    h.click("sched-ed-tz-btn");
    h.click("sched-ed-tz-search");
    h.rt.ime(rune::Ime::Commit("tokyo".into()));
    h.serve();
    h.click("sched-ed-tz-opt-Asia/Tokyo");
    assert_eq!(editor(&h).builder.timezone, "Asia/Tokyo");
}

#[test]
fn the_calendar_opens_and_picks_by_click_and_by_keys() {
    let (mut h, _) = schedules_page("sched_calendar", Vec::new());
    h.click("prefs-sched-add");
    h.click("sched-ed-mode-4");
    h.click("sched-ed-date-btn");
    let (_, top) = h.rt.find("sched-ed-cal").expect("the calendar is shown");
    assert!(top > 0.0 && top < WIDE.1);
    h.click("sched-ed-cal-next");
    h.click("sched-ed-cal-day-15");
    assert!(editor(&h).once_date.ends_with("-15"));
    assert!(h.rt.find("sched-ed-cal").is_none());

    // The focus is back on the date button: Return opens it, Tab reaches a day.
    h.key(Key::Enter);
    assert!(
        h.rt.find("sched-ed-cal").is_some(),
        "opens from the keyboard"
    );
    let before = editor(&h).once_date.clone();
    for _ in 0..3 {
        h.key(Key::Tab);
    }
    h.key(Key::Enter);
    assert!(h.rt.find("sched-ed-cal").is_none());
    assert_ne!(editor(&h).once_date, before);
}

#[test]
fn saving_an_untouched_schedule_leaves_its_times_alone() {
    let (mut h, _) = schedules_page("sched_untouched", vec![bounded()]);
    h.click("prefs-sched-edit-s1");
    h.click("sched-ed-save");
    h.click("sched-ed-save");
    let patches: Vec<_> = h
        .pref_cmds
        .iter()
        .filter_map(|c| match &c.command {
            Command::UpdateSchedule { patch, .. } => Some(serde_json::to_value(patch).unwrap()),
            _ => None,
        })
        .collect();
    assert_eq!(
        patches,
        [json!({"name": "Weekdays", "prompt": "Check the garden.", "enabled": true})]
    );
}

#[test]
fn the_preview_shows_and_a_refused_schedule_cannot_be_saved() {
    let (mut h, opening) = schedules_page("sched_preview", vec![bounded()]);
    h.click("prefs-sched-edit-s1");
    let seq = editor(&h).preview_seq;
    h.deliver(
        opening,
        Reply::SchedulePreviewed {
            seq,
            result: Ok(SchedulePreview {
                valid: true,
                description: Some("Weekdays at 09:00".into()),
                next_runs: vec!["2027-01-04T07:00:00Z".into()],
                ..SchedulePreview::default()
            }),
        },
    );
    assert!(h.rt.find("sched-ed-preview").is_some());
    h.deliver(
        opening,
        Reply::SchedulePreviewed {
            seq,
            result: Ok(SchedulePreview {
                valid: false,
                error: Some("It never runs.".into()),
                ..SchedulePreview::default()
            }),
        },
    );
    h.pref_cmds.clear();
    h.click("sched-ed-save");
    assert!(h.pref_cmds.is_empty());
}

#[test]
fn a_schedule_runs_once_per_press_and_is_deleted_only_after_the_question() {
    let mut other = bounded();
    other.id = "s2".into();
    let (mut h, _) = schedules_page("sched_run", vec![bounded(), other]);
    h.click("prefs-sched-run-s1");
    h.click("prefs-sched-run-s2");
    h.click("prefs-sched-run-s1");
    let runs = h
        .pref_cmds
        .iter()
        .filter(|c| matches!(c.command, Command::RunSchedule { .. }))
        .count();
    assert_eq!(runs, 2);

    let (mut h, _) = schedules_page("sched_delete", vec![bounded()]);
    h.click("prefs-sched-del-s1");
    h.key(Key::Enter);
    assert!(
        !h.pref_cmds
            .iter()
            .any(|c| matches!(c.command, Command::DeleteSchedule { .. })),
        "Return lands on Cancel"
    );
}
