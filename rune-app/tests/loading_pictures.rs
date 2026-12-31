//! Opt-in PNG captures of the actual loading surfaces and one shimmer period.

mod frame_support;

use std::path::Path;
use std::sync::mpsc;

use frame_support::Harness;
use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::relay::PairingLink;
use mahcode_app::ui::{self, PairStep, State, kit};
use rune::render::cpu_boot::{self, Scene, Target};
use rune::{App, AppSpec, Cx, El, Env, Runtime, col};

fn tick<S: 'static>(rt: &mut Runtime<S>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1.0 / 60.0);
    }
}

fn pixels<S: 'static>(rt: &Runtime<S>, (w, h): (u32, u32)) -> Vec<u8> {
    let mut px = vec![0; (w * h * 4) as usize];
    let scene = Scene::new(
        rt.instances(),
        &rt.text.atlas,
        &rt.images,
        (w, h),
        rt.clear_color(),
    )
    .srgb_blend(rt.srgb_blend())
    .spatial_nodes(rt.spatial_nodes());
    cpu_boot::paint(&scene, &mut Target::new(&mut px, w, h), 1).unwrap();
    for bgra in px.as_chunks_mut::<4>().0 {
        bgra.swap(0, 2);
    }
    px
}

fn write<S: 'static>(rt: &Runtime<S>, size: (u32, u32), path: &Path) {
    rune::render::write_png(path, size.0, size.1, &pixels(rt, size)).unwrap();
}

fn placeholders(_: &(), cx: &mut Cx<()>) -> El {
    let theme = kit::Theme::new(cx.env().system_dark);
    col()
        .w_full()
        .h_full()
        .center()
        .padding(24.0)
        .fill(theme.canvas)
        .child(
            col()
                .w_full()
                .max_w(340.0)
                .gap(16.0)
                .padding(20.0)
                .radius(kit::radius::L)
                .fill(theme.panel)
                .child(
                    rune::text("Managed sessions")
                        .font(theme.text(14.0, 600.0))
                        .color(theme.fg),
                )
                .child(kit::skeleton(&theme, 5, true)),
        )
}

fn frame_strip(dir: &Path) {
    const WIDTH: u32 = 200;
    const HEIGHT: u32 = 92;
    const FRAMES: u32 = 12;
    let size = (WIDTH as f32, HEIGHT as f32);
    let mut rt = App::new(AppSpec::without_init("Loading sequence", size, |_, cx| {
        let theme = kit::Theme::new(true);
        col()
            .w_full()
            .h_full()
            .fill(theme.panel)
            .child(kit::loading_pane(
                &theme,
                "proof",
                "Loading…",
                cx.is_reduced_motion(),
            ))
    }))
    .init(|| ())
    .headless_runtime(size, Env::new(true, 1.0));
    tick(&mut rt, 42);
    let strip_width = WIDTH * FRAMES;
    let mut strip = vec![0; (strip_width * HEIGHT * 4) as usize];
    for frame in 0..FRAMES {
        let image = pixels(&rt, (WIDTH, HEIGHT));
        for (y, line) in image
            .as_chunks::<{ (WIDTH * 4) as usize }>()
            .0
            .iter()
            .enumerate()
        {
            let at = (y * strip_width as usize + (frame * WIDTH) as usize) * 4;
            strip[at..at + line.len()].copy_from_slice(line);
        }
        rt.frame(kit::SHIMMER_SECS / f64::from(FRAMES));
    }
    rune::render::write_png(
        &dir.join("loading-frame-strip.png"),
        strip_width,
        HEIGHT,
        &strip,
    )
    .unwrap();
}

#[test]
fn export_loading_pictures() {
    let Some(dir) = std::env::var_os("RUNE_LOADING_PICTURES") else {
        return;
    };
    let dir = Path::new(&dir);
    for (layout, size) in [("wide", (1120, 760)), ("phone", (390, 844))] {
        let logical_size = (size.0 as f32, size.1 as f32);
        for (mode, dark) in [("dark", true), ("light", false)] {
            let name = format!("loading-{layout}-{mode}");
            let path = |surface: &str| dir.join(format!("{surface}-{layout}-{mode}.png"));
            let (send, _requests) = mpsc::channel();
            let init = move || {
                let mut state = State::new("Invented server".into(), send);
                state.dark = Some(dark);
                state
            };
            let mut connect = App::new(AppSpec::without_init("Connecting", logical_size, ui::view))
                .init(init)
                .headless_runtime(logical_size, Env::new(dark, 1.0));
            connect.set_system_reduced_motion(true);
            tick(&mut connect, 42);
            assert!(connect.presented("app-connecting").is_some());
            write(&connect, size, &path("connect"));
            connect.update(|state, _| {
                state.open_pairing(None);
                state
                    .pairing
                    .as_mut()
                    .unwrap()
                    .set_step_for_test(PairStep::Connecting(PairingLink {
                        relay_url: "https://relay.example".into(),
                        machine_id: "garden-server".into(),
                        name: "Greenhouse computer".into(),
                        daemon_key: String::new(),
                        code: String::new(),
                        expires_at: i64::MAX,
                    }));
            });
            tick(&mut connect, 42);
            assert!(connect.presented("pair-connecting").is_some());
            write(&connect, size, &path("pairing"));

            let mut chat = Harness::build(&name, logical_size, "icon:coffee", ui::view);
            chat.rt.set_system_reduced_motion(true);
            chat.rt.update(move |state, _| {
                state.dark = Some(dark);
                state.online = true;
                state.chats.remove("s1");
                state.select("b1");
            });
            tick(&mut chat.rt, 42);
            assert!(chat.rt.presented("chat-loading-s1").is_some());
            write(&chat.rt, size, &path("chat"));
            chat.serve();
            chat.rt
                .update(|state, _| state.open_app_settings(Some(SettingsSection::Models)));
            tick(&mut chat.rt, 42);
            assert!(chat.rt.presented("app-settings-models-loading").is_some());
            write(&chat.rt, size, &path("inline"));

            if layout == "phone" && !dark {
                chat.rt.set_system_text_scale(1.4);
                tick(&mut chat.rt, 42);
                write(&chat.rt, size, &dir.join("inline-phone-light-large.png"));
                connect.set_system_text_scale(1.4);
                tick(&mut connect, 42);
                write(&connect, size, &dir.join("pairing-phone-light-large.png"));
            }

            let mut skeleton = App::new(AppSpec::without_init(
                "Loading sessions",
                logical_size,
                placeholders,
            ))
            .init(|| ())
            .headless_runtime(logical_size, Env::new(dark, 1.0));
            tick(&mut skeleton, 42);
            write(&skeleton, size, &path("skeleton"));
        }
    }
    frame_strip(dir);
}
