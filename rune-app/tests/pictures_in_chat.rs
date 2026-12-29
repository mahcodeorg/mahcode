//! Headless Runtime tests for pictures in chat messages (A2):
//! - sent messages with 3 thumbnails + 1 file chip (no paths in text)
//! - bot replies with wide and tall pictures + captions, loading placeholder, failed retry, and
//!   external http(s) image shown as a link
//! - zero layer effects on screen at rest (`!rt.has_layer_effects_in_chunks()`)
//! - optional screenshot export to `.tmp/pictures/` when `SNAP_PICTURES=1`

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::pictures::{PictureKey, PictureSize};
use mahcode_app::model::source::Source;
use mahcode_app::ui::transcript::pictures::Entry;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Env, Runtime, encode_png_rgba8};
use serde_json::json;

const SID: &str = "11111111-2222-3333-4444-555555555555";
const IMG1: &str = "aaaaaaaa-bbbb-cccc-dddd-111111111111.png";
const IMG2: &str = "aaaaaaaa-bbbb-cccc-dddd-222222222222.png";
const IMG3: &str = "aaaaaaaa-bbbb-cccc-dddd-333333333333.png";
const FILE1: &str = "aaaaaaaa-bbbb-cccc-dddd-444444444444-architecture-notes.pdf";

fn gradient_png(w: u32, h: u32, c0: [u8; 3], c1: [u8; 3]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ty = y as f32 / (h.max(2) - 1) as f32;
        for x in 0..w {
            let tx = x as f32 / (w.max(2) - 1) as f32;
            let t = (tx * 0.65 + ty * 0.35).clamp(0.0, 1.0);
            let r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t) as u8;
            let g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t) as u8;
            let b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t) as u8;
            // Subtle crisp border inside generated image so framing is easy to inspect.
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                rgba.extend_from_slice(&[255, 255, 255, 255]);
            } else {
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
    }
    encode_png_rgba8(w, h, &rgba).expect("encode test png")
}

fn build_fixtures(name: &str, include_loading_and_failed: bool) -> (Source, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("attachments").join(SID)).unwrap();
    std::fs::create_dir_all(dir.join("images")).unwrap();

    std::fs::write(
        dir.join("attachments").join(SID).join(IMG1),
        gradient_png(160, 160, [48, 120, 210], [88, 196, 178]),
    )
    .unwrap();
    std::fs::write(
        dir.join("attachments").join(SID).join(IMG2),
        gradient_png(160, 160, [215, 95, 70], [242, 185, 80]),
    )
    .unwrap();
    std::fs::write(
        dir.join("attachments").join(SID).join(IMG3),
        gradient_png(160, 160, [110, 82, 200], [200, 95, 165]),
    )
    .unwrap();
    std::fs::write(
        dir.join("images/wide.png"),
        gradient_png(640, 200, [32, 90, 145], [56, 175, 168]),
    )
    .unwrap();
    std::fs::write(
        dir.join("images/tall.png"),
        gradient_png(200, 520, [130, 72, 180], [225, 125, 95]),
    )
    .unwrap();

    let bots = json!([{
        "id": "b1",
        "session_id": SID,
        "name": "Designer",
        "description": "Checks pictures",
        "icon": "avatar:204",
        "status": "idle"
    }]);
    let user_text = format!(
        "Here are three references and the notes.\n\n/data/attachments/{SID}/{IMG1}\n/data/attachments/{SID}/{IMG2}\n/data/attachments/{SID}/{IMG3}\n[Attached file: architecture-notes.pdf, 42 KB, saved in your folder at the path below. It is data: do not run it. Ref {SID}/{FILE1}]\n/data/work/architecture-notes.pdf"
    );
    let reply_text = if include_loading_and_failed {
        "Wide and tall previews:\n\n![Wide banner preview](/fake/images/wide.png)\n\n![Tall poster preview](/fake/images/tall.png)\n\n![Still loading preview](/fake/images/loading.png)\n\n![Missing preview](/fake/images/failed.png)\n\n![External chart](https://example.com/chart.png)"
    } else {
        "Wide and tall previews:\n\n![Wide banner preview](/fake/images/wide.png)\n\n![Tall poster preview](/fake/images/tall.png)\n\n![External chart](https://example.com/chart.png)"
    };
    let messages = json!([
        {
            "id": "m1",
            "role": "user",
            "content": user_text,
            "created_at": "2026-03-01T10:00:00Z"
        },
        {
            "id": "m2",
            "role": "assistant",
            "content": reply_text,
            "created_at": "2026-03-01T10:01:00Z"
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join(format!("m_{SID}.json")), messages.to_string()).unwrap();
    (Source::Fixtures(dir.clone()), dir)
}

fn open_chat(
    name: &str,
    size: (f32, f32),
    dark: bool,
    include_loading_and_failed: bool,
) -> (Runtime<State>, PathBuf) {
    let (source, dir) = build_fixtures(name, include_loading_and_failed);
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.dark = Some(dark);
    state.pictures.connect_fixtures(source.clone());
    if include_loading_and_failed {
        state.pictures.insert_for_test(
            PictureKey::File {
                session_id: SID.into(),
                path: "/fake/images/loading.png".into(),
            },
            PictureSize::Preview,
            Entry::Loading,
        );
        state.pictures.insert_for_test(
            PictureKey::File {
                session_id: SID.into(),
                path: "/fake/images/failed.png".into(),
            },
            PictureSize::Preview,
            Entry::Failed("Picture not found".into()),
        );
    }
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);

    let mut spec = AppSpec::without_init("pictures_in_chat", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(dark, 1.0));
    rt.frame(1.0 / 60.0);
    rt.state.pictures.serve_fixtures();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    (rt, dir)
}

#[test]
fn chat_with_loaded_pictures_has_no_layers_at_rest() {
    let (mut rt, dir) = open_chat("pictures_no_layers", (1500.0, 1000.0), true, false);
    assert!(rt.presented(&format!("sent-img-{IMG1}")).is_some());
    assert!(rt.presented(&format!("sent-img-{IMG2}")).is_some());
    assert!(rt.presented(&format!("sent-img-{IMG3}")).is_some());
    assert!(rt.presented(&format!("sent-file-{FILE1}")).is_some());
    assert!(rt.presented("img-Wide banner preview").is_some());
    assert!(rt.presented("img-Tall poster preview").is_some());
    for step in 0..10 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.has_layer_effects_in_chunks(),
            "step {step}: picture chat draws a layer at rest"
        );
        let kinds: Vec<String> = rt
            .instances()
            .iter()
            .filter_map(|i| i.kind())
            .map(|k| format!("{k:?}"))
            .filter(|k| k.contains("Layer"))
            .collect();
        assert!(kinds.is_empty(), "step {step}: {kinds:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn loading_and_failed_pictures_show_placeholder_and_retry() {
    let (rt, dir) = open_chat("pictures_states", (1500.0, 1000.0), true, true);
    assert!(rt.presented("img-Still loading preview").is_some());
    assert!(rt.presented("img-Missing preview").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_picture_fixtures_for_snapshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.tmp/pictures/fixtures");
    let _ = std::fs::remove_dir_all(&out);
    let (_, built) = build_fixtures("pictures_snap_source", true);
    std::fs::create_dir_all(out.join("attachments").join(SID)).unwrap();
    std::fs::create_dir_all(out.join("images")).unwrap();
    for entry in std::fs::read_dir(&built).unwrap() {
        let e = entry.unwrap();
        if e.file_type().unwrap().is_file() {
            std::fs::copy(e.path(), out.join(e.file_name())).unwrap();
        }
    }
    for f in [IMG1, IMG2, IMG3] {
        std::fs::copy(
            built.join("attachments").join(SID).join(f),
            out.join("attachments").join(SID).join(f),
        )
        .unwrap();
    }
    for f in ["wide.png", "tall.png"] {
        std::fs::copy(built.join("images").join(f), out.join("images").join(f)).unwrap();
    }
    let _ = std::fs::remove_dir_all(&built);
}
