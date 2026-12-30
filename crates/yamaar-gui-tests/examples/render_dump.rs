//! Renders the Render page into DIR. These are OUR renders; no capture of the original's Render page exists, so nothing
//! here is a visual comparison. `cargo run -p yamaar-gui-tests --example render_dump -- DIR`
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::render_page::RangeKind;

fn shot(sh: &mut StudioShell, path: &str) {
    sh.render();
    sh.save_png(path).expect("write png");
}

fn main() {
    let dir = std::env::args().nth(1).expect("output dir");
    std::fs::create_dir_all(&dir).unwrap();
    let work = std::env::temp_dir().join(format!("yamaar-render-dump-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let path = work.join("song.json");
    let p = yamaar_app::project_view::sample_project();
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let Some(mut sh) = StudioShell::headless_scaled(1480, 900, 1.0) else {
        eprintln!("no system font");
        return;
    };
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.app.show_render_page();
    shot(&mut sh, &format!("{dir}/render-default.png"));

    let st = &mut sh.app.studio.render;
    st.range = RangeKind::Custom;
    st.set_format(1);
    st.set_depth(0);
    st.toggle_dither();
    st.focus = Some(yamaar_ui::render_page::Field::Start);
    st.scroll = 0.0;
    shot(&mut sh, &format!("{dir}/render-aiff-custom-focus.png"));

    let st = &mut sh.app.studio.render;
    st.focus = None;
    st.filename.set("a/b");
    st.press_render(&yamaar_ui::render_page::RenderContext {
        sig_num: 4,
        loop_start: 0.0,
        loop_end: 0.0,
        selected: None,
    });
    st.scroll = 400.0;
    shot(&mut sh, &format!("{dir}/render-error-scrolled.png"));

    let st = &mut sh.app.studio.render;
    st.filename.set("Neon Skyline - mix");
    st.destination.set(&work.join("out").display().to_string());
    st.range = RangeKind::Entire;
    st.begin();
    st.set_progress(0.46, "Rendering");
    st.scroll = 400.0;
    shot(&mut sh, &format!("{dir}/render-running.png"));

    let st = &mut sh.app.studio.render;
    st.finish("", "");
    // a real export for the "done" picture
    sh.app.studio.render.requests.clear();
    let ctx = sh.app.render_context();
    sh.app.studio.render.press_render(&ctx);
    sh.pump_render();
    while sh.app.studio.render.running || sh.app.studio.render.state_text == "Starting..." {
        sh.pump_render();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    sh.pump_render();
    sh.app.studio.render.scroll = 400.0;
    shot(&mut sh, &format!("{dir}/render-done.png"));
    let _ = std::fs::remove_dir_all(&work);
}
