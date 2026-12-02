use chrono::{FixedOffset, TimeZone, Utc};

use crate::db::Database;
use crate::memory_settings::{REFLECTION_SETTINGS_KEY, ReflectionSettings};

#[test]
fn defaults_and_corrupt_json_fallback() {
    let db = Database::open_in_memory().unwrap();
    let loaded = ReflectionSettings::load(&db);
    assert!(!loaded.enabled);
    assert_eq!(loaded.model, None);
    assert_eq!(loaded.run_at, "03:00");
    assert_eq!(loaded.min_idle_minutes, 60);
    assert_eq!(loaded.max_sessions_per_run, 50);
    assert!(loaded.expose_to_agents);

    db.set_preference(REFLECTION_SETTINGS_KEY, "{not-valid-json")
        .unwrap();
    assert_eq!(ReflectionSettings::load(&db), ReflectionSettings::default());
}

#[test]
fn save_and_load_roundtrip() {
    let db = Database::open_in_memory().unwrap();
    let settings = ReflectionSettings {
        enabled: true,
        model: Some("anthropic/claude-sonnet-4".into()),
        run_at: "04:30".into(),
        min_idle_minutes: 120,
        max_sessions_per_run: 25,
        expose_to_agents: false,
    };
    settings.save(&db).unwrap();
    assert_eq!(ReflectionSettings::load(&db), settings);
}

#[test]
fn validate_enforces_bounds_and_model_when_enabled() {
    let base = ReflectionSettings {
        enabled: true,
        model: Some("my-model".into()),
        ..Default::default()
    };
    assert!(base.validate().is_ok());

    // Disabled without model is valid
    assert!(ReflectionSettings::default().validate().is_ok());

    // Enabled without model or whitespace model fails
    for bad_model in [None, Some("".into()), Some("   ".into())] {
        let mut s = base.clone();
        s.model = bad_model;
        assert!(s.validate().is_err());
    }

    // Bad run_at formats
    for bad_time in ["3:00", "24:00", "12:60", "ab:cd", "03:00:00", ""] {
        let mut s = base.clone();
        s.run_at = bad_time.into();
        assert!(s.validate().is_err(), "expected error for {bad_time}");
    }

    // Bounds for min_idle_minutes and max_sessions_per_run
    for bad_idle in [0, 4, 10_081] {
        let mut s = base.clone();
        s.min_idle_minutes = bad_idle;
        assert!(s.validate().is_err());
    }
    for bad_max in [0, 501] {
        let mut s = base.clone();
        s.max_sessions_per_run = bad_max;
        assert!(s.validate().is_err());
    }
}

#[test]
fn next_run_after_is_deterministic_across_offsets() {
    let settings = ReflectionSettings {
        run_at: "03:00".into(),
        ..Default::default()
    };
    let plus2 = FixedOffset::east_opt(2 * 3600).unwrap();

    // 00:59:59 UTC == 02:59:59+02:00 -> runs today at 03:00+02:00 == 01:00:00 UTC
    let before = Utc.with_ymd_and_hms(2026, 12, 2, 0, 59, 59).unwrap();
    assert_eq!(
        settings.next_run_after(before, plus2).unwrap(),
        Utc.with_ymd_and_hms(2026, 12, 2, 1, 0, 0).unwrap()
    );

    // Exactly 01:00:00 UTC == 03:00:00+02:00 -> strictly after -> tomorrow 01:00:00 UTC
    let exact = Utc.with_ymd_and_hms(2026, 12, 2, 1, 0, 0).unwrap();
    assert_eq!(
        settings.next_run_after(exact, plus2).unwrap(),
        Utc.with_ymd_and_hms(2026, 12, 3, 1, 0, 0).unwrap()
    );

    // Negative offset (-05:00): 2026-12-02 07:30 UTC == 02:30-05:00 -> today 03:00-05:00 == 08:00 UTC
    let minus5 = FixedOffset::west_opt(5 * 3600).unwrap();
    let ny_before = Utc.with_ymd_and_hms(2026, 12, 2, 7, 30, 0).unwrap();
    assert_eq!(
        settings.next_run_after(ny_before, minus5).unwrap(),
        Utc.with_ymd_and_hms(2026, 12, 2, 8, 0, 0).unwrap()
    );
}
