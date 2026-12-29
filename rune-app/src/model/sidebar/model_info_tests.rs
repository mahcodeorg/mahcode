use super::model_info::{GaugeLevel, ModelFamily, context_gauge, model_family, short_model_name};
use super::time::{format_ago_ms, short_ago};

#[test]
fn short_model_name_strips_prefixes_and_efforts() {
    assert_eq!(
        short_model_name(Some("anthropic/claude-opus-4-5-high")).as_deref(),
        Some("opus 4.5")
    );
    assert_eq!(
        short_model_name(Some("claude-code/opus#medium")).as_deref(),
        Some("opus")
    );
    assert_eq!(
        short_model_name(Some("google/gemini-4-neon-20261201")).as_deref(),
        Some("gemini 4 neon")
    );
    assert_eq!(short_model_name(Some("")), None);
    assert_eq!(short_model_name(None), None);
}

#[test]
fn model_family_classification() {
    assert_eq!(
        model_family(Some("claude-code/opus#medium")),
        ModelFamily::Claude
    );
    assert_eq!(
        model_family(Some("google/gemini-2.5-pro")),
        ModelFamily::Gemini
    );
    assert_eq!(model_family(Some("openai/gpt-5")), ModelFamily::OpenAi);
    assert_eq!(model_family(Some("o3-mini")), ModelFamily::OpenAi);
    assert_eq!(model_family(Some("deepseek-r1")), ModelFamily::DeepSeek);
    assert_eq!(model_family(Some("qwen-3")), ModelFamily::Other);
    assert_eq!(model_family(None), ModelFamily::Neutral);
}

#[test]
fn context_gauge_levels() {
    let ok = context_gauge(Some(50_000), Some(200_000));
    assert_eq!(ok.percent, Some(25));
    assert_eq!(ok.percent_label, "25%");
    assert_eq!(ok.level, GaugeLevel::Ok);

    let warn = context_gauge(Some(150_000), Some(200_000));
    assert_eq!(warn.percent, Some(75));
    assert_eq!(warn.level, GaugeLevel::Warn);

    let danger = context_gauge(Some(190_000), Some(200_000));
    assert_eq!(danger.level, GaugeLevel::Danger);

    let over = context_gauge(Some(250_000), Some(200_000));
    assert_eq!(over.percent_label, ">100%");
    assert_eq!(over.level, GaugeLevel::Danger);

    let unknown_window = context_gauge(Some(42_000), None);
    assert_eq!(unknown_window.percent_label, "42k");
    assert_eq!(unknown_window.ratio, None);

    let empty = context_gauge(None, Some(200_000));
    assert_eq!(empty.percent_label, "—");
}

#[test]
fn relative_time_and_short_ago() {
    let now = 10_000_000_000;
    assert_eq!(format_ago_ms(now - 5_000, now), "just now");
    assert_eq!(short_ago("just now"), "now");
    assert_eq!(format_ago_ms(now - 5 * 60_000, now), "5m ago");
    assert_eq!(short_ago("5m ago"), "5m");
    assert_eq!(format_ago_ms(now - 2 * 3_600_000, now), "2h ago");
    assert_eq!(format_ago_ms(now - 86_400_000, now), "1 day ago");
    assert_eq!(short_ago("1 day ago"), "1d");
    assert_eq!(format_ago_ms(now - 3 * 86_400_000, now), "3 days ago");
    assert_eq!(short_ago("3 days ago"), "3d");
    assert_eq!(short_ago("2 months ago"), "2mo");
    assert_eq!(short_ago("1 year ago"), "1y");
}
