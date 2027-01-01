use std::path::Path;

use mahcode_app::ui::{self, State};
use rune::render::cpu_boot::{self, Scene, Target};
use rune::{App, AppSpec, Env, Runtime};

pub fn screen(state: State, size: (f32, f32), dark: bool) -> Runtime<State> {
    let mut spec = AppSpec::without_init("Combine sessions", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(dark, 1.0));
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    rt
}

pub fn settle(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// The painted screen as RGBA.
pub fn pixels(rt: &Runtime<State>, width: u32, height: u32) -> Vec<u8> {
    let mut pixels = vec![0; (width * height * 4) as usize];
    let scene = Scene::new(
        rt.instances(),
        &rt.text.atlas,
        &rt.images,
        (width, height),
        rt.clear_color(),
    )
    .srgb_blend(rt.srgb_blend())
    .spatial_nodes(rt.spatial_nodes());
    cpu_boot::paint(&scene, &mut Target::new(&mut pixels, width, height), 1).unwrap();
    for bgra in pixels.as_chunks_mut::<4>().0 {
        bgra.swap(0, 2);
    }
    pixels
}

pub fn save(rt: &Runtime<State>, width: u32, height: u32, path: &Path) {
    rune::render::write_png(path, width, height, &pixels(rt, width, height)).unwrap();
}

#[test]
fn combine_pictures() {
    let Some(directory) = std::env::var_os("MAHCODE_COMBINE_PICTURES") else {
        return;
    };
    let directory = Path::new(&directory);
    std::fs::create_dir_all(directory).unwrap();
    for (name, width, height, dark) in [
        ("dark", 1200, 800, true),
        ("light", 1200, 800, false),
        ("phone", 390, 844, true),
        ("phone-large", 390, 844, true),
    ] {
        for surface in ["dialog", "progress", "failure", "sidebar"] {
            let (mut state, _requests) = super::setup();
            match surface {
                "dialog" => state.open_combine_dialog(),
                "failure" => {
                    let mut job = super::job("failed", 1);
                    job["error"] =
                        serde_json::json!("The summary model timed out. Resume to try again.");
                    super::updated(&mut state, job);
                }
                _ => super::updated(&mut state, super::job("summarizing", 1)),
            }
            let mut rt = screen(state, (width as f32, height as f32), dark);
            if name == "phone-large" {
                rt.set_system_text_scale(1.4);
                settle(&mut rt);
            }
            if name.starts_with("phone") && surface == "sidebar" {
                rt.update(|s, tx| s.open_drawer(tx));
                settle(&mut rt);
            }
            let key = match surface {
                "dialog" => "combine-dialog",
                "progress" => "combine-progress",
                "failure" => "combine-failure",
                _ => "combine-jobs",
            };
            assert!(rt.presented(key).is_some(), "{name} {surface} needs {key}");
            save(
                &rt,
                width,
                height,
                &directory.join(format!("{surface}-{name}.png")),
            );
        }
    }
}

#[test]
fn long_warning_keeps_open_visible_at_phone_width() {
    let directory = std::env::var_os("MAHCODE_COMBINE_PICTURES");
    for (name, scale) in [("phone", 1.0), ("phone-large", 1.4)] {
        let (mut state, _requests) = super::setup();
        state.active_page = mahcode_app::ui::ActivePage::Memories;
        let mut job = super::job("done", 2);
        job["target_session_id"] = serde_json::json!("result");
        job["error"] = serde_json::json!(
            "The source sessions were kept because another tool was still using their worktrees. Open the combined session to read the summary, then return to the source sessions when their work finishes."
        );
        super::updated(&mut state, job);
        let mut rt = screen(state, (390.0, 844.0), true);
        rt.set_system_text_scale(scale);
        settle(&mut rt);
        let (open, _) = rt.presented("combine-open-result").unwrap();
        let (message, _) = rt.presented("combine-result-message").unwrap();
        assert!(open[0] + open[2] <= 390.0 && open[0] >= message[0] + message[2]);
        // The words wrap inside the toast instead of running on under the button.
        let words = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("Combined 2 sessions. "))
            })
            .expect("the warning's words")
            .rect;
        assert!(words[0] + words[2] <= message[0] + message[2], "{words:?}");
        assert!(words[3] <= message[3], "{words:?} {message:?}");
        if let Some(directory) = &directory {
            let directory = Path::new(directory);
            std::fs::create_dir_all(directory).unwrap();
            save(
                &rt,
                390,
                844,
                &directory.join(format!("open-warning-{name}.png")),
            );
        }
    }
}
