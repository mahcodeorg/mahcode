//! Living avatar motion and status rings ported from `BotAvatar.css`, `BotAvatar.tsx`,
//! `useBotIdlePose.ts`, and `frontend/src/index.css`.

use rune::{
    Beat, Color, Easing, El, LoopSpec, Sequence, Shadow, ShadowBeat, ShadowSequence, StepPosition,
    el,
};

use super::{Mood, Theme, pixels};

/// Background colour of every 6-frame strip (`#12141a`), matching `.bot-avatar-animated`.
pub fn sprite_bg() -> Color {
    Color::srgb_u8(0x12, 0x14, 0x1a)
}

const CANONICAL: f32 = 100.0;
const STAGGER_SECS: f64 = 0.47;
const STEP_END: Easing = Easing::Steps(1, StepPosition::End);
const EASE_IN_OUT: Easing = Easing::EASE_IN_OUT;
const MOTION_FPS: f32 = 15.0;
const BLINK_FPS: f32 = 12.0;
const GLANCE_FPS: f32 = 4.0;

const IDLE_BREATHE_SECS: f64 = 3.2;
const IDLE_BLINK_SECS: f64 = 10.0;
const IDLE_GLANCE_SECS: f64 = 36.0;
const THINKING_SWAY_SECS: f64 = 2.1;
const THINKING_BLINK_SECS: f64 = 6.5;
const ASKING_HOP_SECS: f64 = 4.5;
const HAPPY_BOUNCE_SECS: f64 = 4.5;
const SLEEPY_DRIFT_SECS: f64 = 3.8;
const SLEEPY_BLINK_SECS: f64 = 7.0;

const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

const IDLE_BREATHE: &[Beat] = &[
    Beat::new(0.0).translate(0.0, 0.0).scale(1.0),
    Beat::new(1.6)
        .translate(0.0, -2.5)
        .scale(1.005)
        .easing(EASE_IN_OUT),
    Beat::new(IDLE_BREATHE_SECS)
        .translate(0.0, 0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
];

const IDLE_BLINK: &[Beat] = &[
    Beat::new(0.00).opacity(0.0),
    Beat::new(4.80).opacity(1.0).easing(STEP_END),
    Beat::new(4.93).opacity(0.0).easing(STEP_END),
    Beat::new(8.80).opacity(1.0).easing(STEP_END),
    Beat::new(8.93).opacity(0.0).easing(STEP_END),
    Beat::new(9.10).opacity(1.0).easing(STEP_END),
    Beat::new(9.23).opacity(0.0).easing(STEP_END),
    Beat::new(IDLE_BLINK_SECS).opacity(0.0).easing(STEP_END),
];

const GLANCE_THINKING: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(8.0).opacity(1.0).easing(STEP_END),
    Beat::new(9.6).opacity(0.0).easing(STEP_END),
    Beat::new(IDLE_GLANCE_SECS).opacity(0.0).easing(STEP_END),
];

const GLANCE_HAPPY: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(17.0).opacity(1.0).easing(STEP_END),
    Beat::new(18.8).opacity(0.0).easing(STEP_END),
    Beat::new(IDLE_GLANCE_SECS).opacity(0.0).easing(STEP_END),
];

const GLANCE_ASKING: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(26.0).opacity(1.0).easing(STEP_END),
    Beat::new(27.5).opacity(0.0).easing(STEP_END),
    Beat::new(IDLE_GLANCE_SECS).opacity(0.0).easing(STEP_END),
];

const GLANCE_SLEEPY: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(33.5).opacity(1.0).easing(STEP_END),
    Beat::new(34.9).opacity(0.0).easing(STEP_END),
    Beat::new(IDLE_GLANCE_SECS).opacity(0.0).easing(STEP_END),
];

const THINKING_SWAY: &[Beat] = &[
    Beat::new(0.000)
        .translate(0.0, 0.0)
        .rotate(-3.8 * DEG_TO_RAD),
    Beat::new(0.525)
        .translate(0.0, -2.5)
        .rotate(0.0)
        .easing(EASE_IN_OUT),
    Beat::new(1.050)
        .translate(0.0, 0.0)
        .rotate(3.8 * DEG_TO_RAD)
        .easing(EASE_IN_OUT),
    Beat::new(1.575)
        .translate(0.0, -2.5)
        .rotate(0.0)
        .easing(EASE_IN_OUT),
    Beat::new(THINKING_SWAY_SECS)
        .translate(0.0, 0.0)
        .rotate(-3.8 * DEG_TO_RAD)
        .easing(EASE_IN_OUT),
];

const THINKING_BLINK: &[Beat] = &[
    Beat::new(0.00).opacity(0.0),
    Beat::new(5.46).opacity(1.0).easing(STEP_END),
    Beat::new(5.59).opacity(0.0).easing(STEP_END),
    Beat::new(THINKING_BLINK_SECS).opacity(0.0).easing(STEP_END),
];

const ASKING_HOP: &[Beat] = &[
    Beat::new(0.000).translate(0.0, 0.0).rotate(0.0).scale(1.0),
    Beat::new(0.225)
        .translate(0.0, -7.0)
        .rotate(-5.0 * DEG_TO_RAD)
        .scale(1.03)
        .easing(EASE_IN_OUT),
    Beat::new(0.450)
        .translate(0.0, 0.0)
        .rotate(-4.0 * DEG_TO_RAD)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(0.810)
        .translate(0.0, -1.5)
        .rotate(-4.0 * DEG_TO_RAD)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(1.170)
        .translate(0.0, 0.0)
        .rotate(0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(2.790)
        .translate(0.0, -1.5)
        .rotate(-DEG_TO_RAD)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(ASKING_HOP_SECS)
        .translate(0.0, 0.0)
        .rotate(0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
];

const HAPPY_BOUNCE: &[Beat] = &[
    Beat::new(0.000).translate(0.0, 0.0).rotate(0.0).scale(1.0),
    Beat::new(0.2025)
        .translate(0.0, -8.0)
        .rotate(-3.0 * DEG_TO_RAD)
        .scale(1.01)
        .easing(EASE_IN_OUT),
    Beat::new(0.405)
        .translate(0.0, 0.0)
        .rotate(0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(0.6075)
        .translate(0.0, -5.0)
        .rotate(3.0 * DEG_TO_RAD)
        .scale(1.01)
        .easing(EASE_IN_OUT),
    Beat::new(0.810)
        .translate(0.0, 0.0)
        .rotate(0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(1.080)
        .translate(0.0, 0.0)
        .rotate(0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(2.790)
        .translate(0.0, -1.5)
        .rotate(0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(HAPPY_BOUNCE_SECS)
        .translate(0.0, 0.0)
        .rotate(0.0)
        .scale(1.0)
        .easing(EASE_IN_OUT),
];

const SLEEPY_DRIFT: &[Beat] = &[
    Beat::new(0.0).translate(0.0, 2.0).rotate(0.0).scale(0.99),
    Beat::new(1.9)
        .translate(0.0, 5.5)
        .rotate(-3.5 * DEG_TO_RAD)
        .scale(0.99)
        .easing(EASE_IN_OUT),
    Beat::new(SLEEPY_DRIFT_SECS)
        .translate(0.0, 2.0)
        .rotate(0.0)
        .scale(0.99)
        .easing(EASE_IN_OUT),
];

const SLEEPY_BLINK: &[Beat] = &[
    Beat::new(0.00).opacity(0.0),
    Beat::new(5.04).opacity(1.0).easing(STEP_END),
    Beat::new(5.46).opacity(0.0).easing(STEP_END),
    Beat::new(SLEEPY_BLINK_SECS).opacity(0.0).easing(STEP_END),
];

/// Pulsing status rings (`bot-compacting-ring`, `bot-attention-ring`, `bot-unread-ring`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    Compacting,
    Attention,
    Unread,
}

const COMPACTING_RING_BEATS: &[ShadowBeat] = &[
    ShadowBeat::new(0.00).spread(0.0).alpha(1.0),
    ShadowBeat::new(0.75)
        .spread(4.0)
        .alpha(0.18 / 0.55)
        .easing(EASE_IN_OUT),
    ShadowBeat::new(1.50)
        .spread(0.0)
        .alpha(1.0)
        .easing(EASE_IN_OUT),
];

const ATTENTION_RING_BEATS: &[ShadowBeat] = &[
    ShadowBeat::new(0.00).spread(0.0).alpha(1.0),
    ShadowBeat::new(0.90)
        .spread(4.0)
        .alpha(0.16 / 0.55)
        .easing(EASE_IN_OUT),
    ShadowBeat::new(1.80)
        .spread(0.0)
        .alpha(1.0)
        .easing(EASE_IN_OUT),
];

const UNREAD_RING_BEATS: &[ShadowBeat] = &[
    ShadowBeat::new(0.00).spread(0.0).alpha(1.0),
    ShadowBeat::new(1.10)
        .spread(4.0)
        .alpha(0.14 / 0.50)
        .easing(EASE_IN_OUT),
    ShadowBeat::new(2.20)
        .spread(0.0)
        .alpha(1.0)
        .easing(EASE_IN_OUT),
];

/// Wraps `inner` with one of the three pulsing rings (or a calm hairline shadow when paused).
pub fn ring(theme: &Theme, kind: Ring, key: impl Into<String>, radius: f32, inner: El) -> El {
    let (color, beats) = match kind {
        Ring::Compacting => (theme.accent.alpha(0.55), COMPACTING_RING_BEATS),
        Ring::Attention => (theme.warn.alpha(0.55), ATTENTION_RING_BEATS),
        Ring::Unread => (theme.success.alpha(0.50), UNREAD_RING_BEATS),
    };
    let mut wrap = el()
        .key(key.into())
        .radius(radius)
        .box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 0.0,
            color,
            inset: false,
        })
        .child(inner);
    if theme.avatar_motion {
        wrap = wrap.looping(LoopSpec::shadow(
            ShadowSequence::new(beats).repeating().fps(MOTION_FPS),
        ));
    }
    wrap
}

fn stagger_delay(index: usize, period: f64) -> f64 {
    if period <= 0.0 {
        0.0
    } else {
        (index as f64 * STAGGER_SECS) % period
    }
}

fn frame_el(
    key: &'static str,
    slug: &'static str,
    bytes: &'static [u8],
    frame: usize,
) -> Option<El> {
    let px = pixels(slug, bytes, frame)?;
    Some(
        el().key(key)
            .absolute(0.0, 0.0)
            .size(CANONICAL, CANONICAL)
            .pixels(&px),
    )
}

fn looped_frame(
    key: &'static str,
    slug: &'static str,
    bytes: &'static [u8],
    frame: usize,
    beats: &'static [Beat],
    delay: f64,
    fps: f32,
) -> Option<El> {
    let seq = Sequence::new(beats).repeating().delay(delay).fps(fps);
    Some(frame_el(key, slug, bytes, frame)?.looping(LoopSpec::sequence(seq)))
}

fn sprite_stage(size: f32, radius: f32, children: Vec<El>) -> El {
    let scale = size / CANONICAL;
    let offset = (size - CANONICAL) * 0.5;
    el().size(size, size)
        .shrink_by(0.0)
        .radius(radius)
        .clip_rounded(radius)
        .fill(sprite_bg())
        .child(
            el().absolute(offset, offset)
                .size(CANONICAL, CANONICAL)
                .scale(scale)
                .children(children),
        )
}

fn motion_layer(
    key: &'static str,
    beats: &'static [Beat],
    delay: f64,
    fps: f32,
    children: Vec<El>,
) -> El {
    let seq = Sequence::new(beats).repeating().delay(delay).fps(fps);
    el().key(key)
        .absolute(0.0, 0.0)
        .size(CANONICAL, CANONICAL)
        .origin(0.5, 0.62)
        .looping(LoopSpec::sequence(seq))
        .children(children)
}

/// Renders an animated 6-frame robot strip with mood choreography, blink, glances, and hover-happy.
#[allow(clippy::too_many_arguments)]
pub fn living(
    slug: &'static str,
    bytes: &'static [u8],
    index: usize,
    mood: Mood,
    size: f32,
    radius: f32,
    theme: &Theme,
    animate: bool,
    hover_happy: bool,
) -> El {
    let active = animate && theme.avatar_motion;
    if !active {
        let children = frame_el("av-still", slug, bytes, mood as usize)
            .into_iter()
            .collect();
        return sprite_stage(size, radius, children);
    }

    let mut layers = Vec::new();
    match mood {
        Mood::Idle => {
            let mut idle_children = Vec::new();
            if let Some(base) = frame_el("av-base", slug, bytes, Mood::Idle as usize) {
                idle_children.push(base);
            }
            if let Some(blink) = looped_frame(
                "av-blink",
                slug,
                bytes,
                1,
                IDLE_BLINK,
                stagger_delay(index, IDLE_BLINK_SECS),
                BLINK_FPS,
            ) {
                idle_children.push(blink);
            }
            let glance_delay = stagger_delay(index, IDLE_GLANCE_SECS);
            for (key, frame, beats) in [
                ("av-glance-2", 2usize, GLANCE_THINKING),
                ("av-glance-3", 3usize, GLANCE_HAPPY),
                ("av-glance-4", 4usize, GLANCE_ASKING),
                ("av-glance-5", 5usize, GLANCE_SLEEPY),
            ] {
                if let Some(g) =
                    looped_frame(key, slug, bytes, frame, beats, glance_delay, GLANCE_FPS)
                {
                    idle_children.push(g);
                }
            }
            let mut idle_layer = motion_layer(
                "av-idle",
                IDLE_BREATHE,
                stagger_delay(index, IDLE_BREATHE_SECS),
                MOTION_FPS,
                idle_children,
            );
            if hover_happy {
                idle_layer = idle_layer.group_opacity(1.0, 0.0);
            }
            layers.push(idle_layer);

            if hover_happy
                && let Some(happy_face) =
                    frame_el("av-happy-face", slug, bytes, Mood::Happy as usize)
            {
                let happy_layer =
                    motion_layer("av-happy", HAPPY_BOUNCE, 0.0, MOTION_FPS, vec![happy_face])
                        .group_opacity(0.0, 1.0);
                layers.push(happy_layer);
            }
        }
        Mood::Thinking => {
            let mut children = Vec::new();
            if let Some(base) = frame_el("av-base", slug, bytes, Mood::Thinking as usize) {
                children.push(base);
            }
            if let Some(blink) = looped_frame(
                "av-blink",
                slug,
                bytes,
                1,
                THINKING_BLINK,
                stagger_delay(index, THINKING_BLINK_SECS),
                BLINK_FPS,
            ) {
                children.push(blink);
            }
            layers.push(motion_layer(
                "av-thinking",
                THINKING_SWAY,
                stagger_delay(index, THINKING_SWAY_SECS),
                MOTION_FPS,
                children,
            ));
        }
        Mood::Asking => {
            if let Some(base) = frame_el("av-base", slug, bytes, Mood::Asking as usize) {
                layers.push(motion_layer(
                    "av-asking",
                    ASKING_HOP,
                    stagger_delay(index, ASKING_HOP_SECS),
                    MOTION_FPS,
                    vec![base],
                ));
            }
        }
        Mood::Happy => {
            if let Some(base) = frame_el("av-base", slug, bytes, Mood::Happy as usize) {
                layers.push(motion_layer(
                    "av-happy",
                    HAPPY_BOUNCE,
                    stagger_delay(index, HAPPY_BOUNCE_SECS),
                    MOTION_FPS,
                    vec![base],
                ));
            }
        }
        Mood::Sleepy => {
            let mut children = Vec::new();
            if let Some(base) = frame_el("av-base", slug, bytes, Mood::Sleepy as usize) {
                children.push(base);
            }
            if let Some(blink) = looped_frame(
                "av-blink",
                slug,
                bytes,
                1,
                SLEEPY_BLINK,
                stagger_delay(index, SLEEPY_BLINK_SECS),
                BLINK_FPS,
            ) {
                children.push(blink);
            }
            layers.push(motion_layer(
                "av-sleepy",
                SLEEPY_DRIFT,
                stagger_delay(index, SLEEPY_DRIFT_SECS),
                MOTION_FPS,
                children,
            ));
        }
    }

    sprite_stage(size, radius, layers)
}

/// Picker tile view: moves only when `selected` or when its ancestor `hover_group` is hovered.
pub fn picker(
    slug: &'static str,
    bytes: &'static [u8],
    index: usize,
    size: f32,
    radius: f32,
    theme: &Theme,
    selected: bool,
) -> El {
    if selected {
        return living(
            slug,
            bytes,
            index,
            Mood::Idle,
            size,
            radius,
            theme,
            true,
            true,
        );
    }
    if !theme.avatar_motion {
        return living(
            slug,
            bytes,
            index,
            Mood::Idle,
            size,
            radius,
            theme,
            false,
            false,
        );
    }
    let mut layers = Vec::new();
    if let Some(still) = frame_el("av-still", slug, bytes, Mood::Idle as usize) {
        layers.push(still.group_opacity(1.0, 0.0));
    }
    if let Some(happy) = frame_el("av-happy-face", slug, bytes, Mood::Happy as usize) {
        layers.push(
            motion_layer("av-happy", HAPPY_BOUNCE, 0.0, MOTION_FPS, vec![happy])
                .group_opacity(0.0, 1.0),
        );
    }
    sprite_stage(size, radius, layers)
}
