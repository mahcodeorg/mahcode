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

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn save(rt: &Runtime<State>, width: u32, height: u32, path: &Path) {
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
    rune::render::write_png(path, width, height, &pixels).unwrap();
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
