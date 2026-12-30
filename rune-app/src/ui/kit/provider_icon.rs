//! Shared brand icons for external engine providers (Claude Code, Antigravity, Codex).

use std::sync::OnceLock;

use rune::{Color, El, Pixels, SurfaceFit, el};

use super::icons;
use super::theme::Theme;

/// Canonical external engine key for a provider key or model id, matching
/// `frontend/src/components/ui/EngineIcon.tsx`.
pub fn engine_key(id_or_model: &str) -> Option<&'static str> {
    let lower = id_or_model.trim().to_ascii_lowercase();
    let head = lower.split_once('/').map_or(lower.as_str(), |(h, _)| h);
    match head {
        "claude" | "claude-code" | "claude-cli" => Some("claude-code"),
        "antigravity" | "agy" => Some("antigravity"),
        "codex" | "codex-cli" => Some("codex"),
        _ => None,
    }
}

/// Cached RGBA raster of the Antigravity brand mark.
pub fn antigravity_pixels() -> Option<&'static Pixels> {
    static PIXELS: OnceLock<Option<Pixels>> = OnceLock::new();
    PIXELS
        .get_or_init(|| {
            let bytes = include_bytes!("../../../assets/google-antigravity-icon.png");
            let (w, h, rgba) = rune::image::raster_rgba_contain(
                bytes,
                64,
                64,
                rune::image::ImageLimits::default(),
            )
            .ok()?;
            Some(Pixels::from_rgba(w, h, rgba))
        })
        .as_ref()
}

/// Brand icon for an external engine (`claude-code`, `antigravity`, `codex`), or `None` for
/// native models and other providers.
pub fn provider_icon(theme: &Theme, id_or_model: &str, icon_size: f32) -> Option<El> {
    match engine_key(id_or_model)? {
        "claude-code" => Some(
            icons::view(
                &icons::PROVIDER_CLAUDE,
                icon_size,
                Color::srgb_u8(217, 119, 87),
            )
            .role("img")
            .label("Claude Code"),
        ),
        "codex" => Some(
            icons::view(&icons::PROVIDER_CODEX, icon_size, theme.fg)
                .role("img")
                .label("Codex"),
        ),
        "antigravity" => antigravity_pixels().map(|pixels| {
            el().size(icon_size, icon_size)
                .pixels_fit(pixels, SurfaceFit::Fit)
                .role("img")
                .label("Antigravity")
        }),
        _ => None,
    }
}
