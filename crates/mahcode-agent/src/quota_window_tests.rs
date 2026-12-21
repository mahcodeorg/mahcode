use super::*;

const LONG: &str = "Provider usage limit reached (5-hour, resets in 1h 14m)";

#[test]
fn parses_compound_and_single_units() {
    assert_eq!(parse_reset_duration(LONG), Some(Duration::from_secs(4440)));
    assert_eq!(
        parse_reset_duration("resets in 14m"),
        Some(Duration::from_secs(840))
    );
    assert_eq!(
        parse_reset_duration("Resets in 45s"),
        Some(Duration::from_secs(45))
    );
    assert_eq!(
        parse_reset_duration("Please try again in 2 hours."),
        Some(Duration::from_secs(7200))
    );
    assert_eq!(
        parse_reset_duration("retry after 30 seconds"),
        Some(Duration::from_secs(30))
    );
}

#[test]
fn unparseable_reset_is_none() {
    assert_eq!(parse_reset_duration("resets in a while"), None);
    assert_eq!(parse_reset_duration("too many requests"), None);
}

#[test]
fn long_window_is_detected() {
    let window = detect(LONG).unwrap();
    assert!(window.is_long());
    assert_eq!(window.reset_in, Some(Duration::from_secs(4440)));
}

#[test]
fn unknown_reset_quota_is_long() {
    let window = detect("Monthly quota exceeded").unwrap();
    assert_eq!(window.reset_in, None);
    assert!(window.is_long());
}

#[test]
fn short_reset_stays_retryable() {
    assert!(!detect("rate limited, try again in 5s").unwrap().is_long());
}

#[test]
fn generic_429_is_not_a_quota_window() {
    assert_eq!(detect("Too many requests"), None);
}

#[test]
fn short_hints_without_quota_wording_stay_retryable() {
    let tpm = "Rate limit reached for gpt-4o. Please try again in 6ms.";
    assert_eq!(parse_reset_duration(tpm), Some(Duration::from_millis(6)));
    assert!(!detect(tpm).unwrap().is_long());
    let decimal = "Please try again in 1.5s.";
    assert_eq!(
        parse_reset_duration(decimal),
        Some(Duration::from_millis(1500))
    );
    assert!(!detect(decimal).unwrap().is_long());
    assert!(!detect("please retry after a moment").unwrap().is_long());
    assert!(detect("You exceeded your current quota").unwrap().is_long());
}

#[test]
fn parses_decimal_hours() {
    assert_eq!(
        parse_reset_duration("try again in 2.5 hours"),
        Some(Duration::from_secs(9000))
    );
}

#[test]
fn message_has_no_double_period() {
    let text = actionable_message("Quota hit.", &detect("Quota hit.").unwrap());
    assert!(text.starts_with("Quota hit. Usage"), "{text}");
}

#[test]
fn message_keeps_provider_text_and_adds_guidance() {
    let text = actionable_message(LONG, &detect(LONG).unwrap());
    assert!(text.starts_with(LONG));
    assert!(text.contains("Usage limit reached; resets in 1h 14m."));
    assert!(text.contains("send a message"));
    let unknown = actionable_message("quota exceeded", &detect("quota exceeded").unwrap());
    assert!(!unknown.contains("resets in"));
}

#[test]
fn formats_durations() {
    assert_eq!(format_duration(Duration::from_secs(45)), "45s");
    assert_eq!(format_duration(Duration::from_secs(840)), "14m");
    assert_eq!(format_duration(Duration::from_secs(3600)), "1h");
}
