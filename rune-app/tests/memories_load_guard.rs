//! Nothing of the reflection form works until the server's settings are here: a failed load
//! must not let the defaults be saved over the real ones.

mod memories_support;

use memories_support::*;

fn puts(h: &Harness) -> usize {
    let st = h._server.state.lock().unwrap();
    st.requests.iter().filter(|(m, _)| m == "PUT").count()
}

fn real_settings() -> ServerState {
    let mut initial = sample_server_state();
    initial.settings.enabled = true;
    initial.settings.model = Some("anthropic/claude-sonnet-4-6".into());
    initial.settings.run_at = "05:30".into();
    initial
}

#[test]
fn a_failed_settings_load_cannot_be_saved_over_the_real_settings() {
    let mut initial = real_settings();
    initial.fail_settings_get = Some("settings unavailable".into());
    let mut h = Harness::new(initial, WIDE, true);
    assert!(!h.rt.state.memories.reflection_loaded);
    assert!(h.has("memories-reflection-error"));
    assert!(h.has("memories-reflection-retry"));
    assert!(
        !h.has("memories-reflection-card"),
        "the defaults must not look like the server's settings"
    );

    h.rt.update(|s, _| {
        s.set_reflection_enabled(false);
        s.clear_reflection_model();
        s.save_memory_settings();
        s.trigger_memory_reflection();
    });
    h.serve();
    assert_eq!(puts(&h), 0, "no PUT after a failed load");
    let st = h._server.state.lock().unwrap();
    assert!(st.settings.enabled);
    assert_eq!(st.settings.run_at, "05:30");
    assert!(st.settings.model.is_some());
    assert!(!st.requests.iter().any(|(_, p)| p.ends_with("/reflect")));
}

#[test]
fn trying_again_after_a_failed_load_brings_the_form_to_life() {
    let mut initial = real_settings();
    initial.fail_settings_get = Some("settings unavailable".into());
    let mut h = Harness::new(initial, WIDE, true);
    h._server.state.lock().unwrap().fail_settings_get = None;
    h.rt.click("memories-reflection-retry");
    h.serve();
    assert!(h.rt.state.memories.reflection_loaded);
    assert_eq!(h.rt.state.memories.draft.run_at, "05:30");
    assert!(!h.has("memories-reflection-retry"));
    assert!(h.has("memories-reflection-card"), "the real form is here");
    h.rt.update(|s, _| {
        s.set_reflection_enabled(false);
        s.save_memory_settings();
    });
    h.serve();
    assert_eq!(puts(&h), 1);
}

#[test]
fn settings_apply_when_only_the_runs_failed() {
    let mut initial = real_settings();
    initial.fail_runs_get = Some("runs unavailable".into());
    let h = Harness::new(initial, WIDE, true);
    assert!(h.rt.state.memories.reflection_loaded);
    assert_eq!(h.rt.state.memories.draft.run_at, "05:30");
    assert!(h.has("memories-reflection-error"));
}
