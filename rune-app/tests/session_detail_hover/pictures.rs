use super::{FIRST, SECOND, fixture, many_sessions, open, rect, screen};
use mahcode_app::ui::State;
use rune::Runtime;

fn picture(rt: &Runtime<State>, size: (u32, u32), path: &std::path::Path) {
    use rune::render::cpu_boot::{self, Scene, Target};

    let (w, h) = size;
    let mut pixels = vec![0; (w * h * 4) as usize];
    let scene = Scene::new(
        rt.instances(),
        &rt.text.atlas,
        &rt.images,
        size,
        rt.clear_color(),
    )
    .srgb_blend(rt.srgb_blend())
    .spatial_nodes(rt.spatial_nodes());
    cpu_boot::paint(&scene, &mut Target::new(&mut pixels, w, h), 1).unwrap();
    for bgra in pixels.as_chunks_mut::<4>().0 {
        bgra.swap(0, 2);
    }
    rune::render::write_png(path, w, h, &pixels).unwrap();
}

#[test]
fn pictures() {
    let Some(path) = std::env::var_os("MAHCODE_DETAIL_PICTURES") else {
        return;
    };
    let path = std::path::Path::new(&path);
    std::fs::create_dir_all(path).unwrap();
    for (name, w, h, dark, key) in [
        ("running-dark", 1200, 800, true, FIRST),
        ("failed-light", 1200, 800, false, FIRST),
        ("minimal", 1200, 800, true, SECOND),
        ("large-text", 1200, 800, true, FIRST),
        ("shifted-up", 1200, 380, true, FIRST),
        ("phone", 390, 844, true, FIRST),
    ] {
        let mut sessions = fixture();
        if name == "failed-light" {
            sessions[0].status = "faulted".into();
        }
        if name == "large-text" {
            sessions[0].title = Some("Water the long row of seedlings in the northern greenhouse after the afternoon mist".into());
        }
        let mut rt = screen((w as f32, h as f32), dark, sessions);
        if name == "large-text" {
            use mahcode_app::model::app_prefs::FontSizePref;
            rt.update(|s, _| s.set_font_size_pref(FontSizePref::Large));
            rt.frame(0.0);
        }
        open(&mut rt, key);
        picture(&rt, (w, h), &path.join(format!("{name}.png")));
    }

    let mut rt = screen((1200.0, 600.0), true, many_sessions());
    let [_, list_top, _, list_h] = rect(&rt, "sidebar-scroll");
    let bottom = list_top + list_h;
    let (key, y) = (0..32)
        .map(|index| format!("sess-extra-{index}"))
        .filter_map(|key| {
            let [_, y, _, h] = rt.presented(&key)?.0;
            (y >= list_top && y + h <= bottom).then_some((key, y))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("visible row near the bottom");
    open(&mut rt, &key);
    assert!(rect(&rt, super::PANEL)[1] < y);
    picture(&rt, (1200, 600), &path.join("bottom-row.png"));
}
