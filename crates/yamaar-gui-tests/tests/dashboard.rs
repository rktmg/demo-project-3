//! How the Dashboard is drawn. It has the look of the workspace: the same palette, tokens and controls, in every theme. It is
//! compared with approved frames of itself (the thumbnails of `golden.rs`: every 8x8 block as one colour), and with what
//! that look promises: surfaces in the palette's own colours, none of its own, and strong colour only in small places.
//!
//! After an intentional change: `YAMAAR_UPDATE_GOLDEN=1 cargo test -p yamaar-gui-tests --test dashboard`, then look at it.

use yamaar_gfx::{Canvas, Color, Point};
use yamaar_ui::dashboard::{self as dash, draw_dashboard, DashboardState, ProjectSummary};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

const W: u32 = 1480;
const H: u32 = 900;

fn draw(f: &UiFonts, theme: usize, st: &DashboardState) -> Canvas {
    let mut c = Canvas::new(W, H, 1.0);
    c.begin_frame(None);
    draw_dashboard(&mut c, &preset_palette(theme), f, st);
    c
}

/// A Dashboard with projects, read from the application's own templates.
fn state(page: usize) -> DashboardState {
    let previews: Vec<ProjectSummary> = dash::TEMPLATES
        .iter()
        .map(|t| ProjectSummary::from_project(&yamaar_app::templates::build(t.0, 120.0, 4)))
        .collect();
    let recent: Vec<(String, String)> = dash::TEMPLATES
        .iter()
        .map(|t| (t.0.to_string(), format!("/songs/{}", t.0)))
        .collect();
    DashboardState {
        page,
        summaries: recent
            .iter()
            .map(|r| r.1.clone())
            .zip(previews.iter().cloned())
            .collect(),
        pinned: recent[1..3].to_vec(),
        recent,
        template_previews: previews,
        ..DashboardState::default()
    }
}

fn rgb(v: u32) -> Color {
    Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn at(c: &Canvas, x: f32, y: f32) -> Color {
    rgb(c.pixmap().get(x as u32, y as u32))
}
/// The largest difference of a colour channel.
fn apart(a: Color, b: Color) -> u8 {
    a.r.abs_diff(b.r)
        .max(a.g.abs_diff(b.g))
        .max(a.b.abs_diff(b.b))
}

fn thumbnail(c: &Canvas) -> Vec<u8> {
    let mut out = Vec::new();
    for by in 0..H / 8 {
        for bx in 0..W / 8 {
            let mut sum = [0u32; 3];
            for i in 0..64 {
                let v = c.pixmap().get(bx * 8 + i % 8, by * 8 + i / 8);
                for (s, shift) in sum.iter_mut().zip([16, 8, 0]) {
                    *s += v >> shift & 255;
                }
            }
            out.extend(sum.map(|s| (s / 64) as u8));
        }
    }
    out
}

#[test]
fn the_dashboard_matches_its_approved_frames() {
    let Some(f) = UiFonts::load() else { return };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("golden");
    for (name, theme, page) in [
        ("dashboard-home", 0, 0),
        ("dashboard-home-light", 4, 0),
        ("dashboard-templates", 0, 1),
        ("dashboard-interface", 0, 8),
    ] {
        let now = thumbnail(&draw(&f, theme, &state(page)));
        let path = dir.join(format!("{name}.rgb"));
        if std::env::var_os("YAMAAR_UPDATE_GOLDEN").is_some() {
            std::fs::write(&path, &now).unwrap();
            continue;
        }
        let approved = std::fs::read(&path).expect("the approved frame");
        assert_eq!(approved.len(), now.len(), "{name}");
        let diffs = approved.iter().zip(&now).map(|(a, b)| a.abs_diff(*b));
        let mean = diffs.clone().map(f64::from).sum::<f64>() / now.len() as f64;
        let bad = diffs.filter(|d| *d > 50).count() as f64 / now.len() as f64;
        assert!(mean < 1.5 && bad < 0.01, "{name}: mean {mean}, bad {bad}");
    }
}

#[test]
fn the_dashboard_follows_every_theme() {
    let Some(f) = UiFonts::load() else { return };
    let mut seen: Vec<Color> = Vec::new();
    for theme in 0..5 {
        let p = preset_palette(theme);
        let c = draw(&f, theme, &state(0));
        // the ground at the foot of the page is the theme's own background, the navigation its sunken panel or lighter
        let ground = at(&c, 700.0, 892.0);
        assert!(apart(ground, p.bg) <= 14, "theme {theme}: {ground:?}");
        let nav = at(&c, 100.0, 760.0);
        assert_eq!(
            nav.brightness() > 0.5,
            p.bg.brightness() > 0.5,
            "theme {theme}"
        );
        assert!(!seen.contains(&ground), "theme {theme} has its own colours");
        seen.push(ground);
    }
}

/// The bar, the sidebar, the ground and the panels of every page are the palette's, to the bit, as in the workspace.
#[test]
fn the_surfaces_of_every_page_are_those_of_the_workspace() {
    let Some(f) = UiFonts::load() else { return };
    for theme in 0..5 {
        let p = preset_palette(theme);
        for page in 0..dash::NAV_ITEMS.len() {
            let c = draw(&f, theme, &state(page));
            let tag = format!("theme {theme} page {page}");
            assert_eq!(at(&c, 120.0, 3.0), p.panel, "{tag}: the header's left part");
            assert_eq!(at(&c, 700.0, 3.0), p.panel, "{tag}: the header");
            assert_eq!(at(&c, 120.0, 600.0), p.panel, "{tag}: the sidebar");
            assert_eq!(at(&c, 231.0, 600.0), p.border, "{tag}: its edge");
            assert_eq!(at(&c, 238.0, 600.0), p.bg, "{tag}: the ground");
        }
    }
}

/// Accents are for glyphs, the chosen row and the main button; pages are not washed in colour.
#[test]
fn strong_colour_is_used_in_small_places_only() {
    let Some(f) = UiFonts::load() else { return };
    for page in 0..dash::NAV_ITEMS.len() {
        let c = draw(&f, 0, &state(page));
        let mut strong = 0;
        for y in 0..H {
            for x in 0..W {
                let v = at(&c, x as f32, y as f32);
                let (hi, lo) = (v.r.max(v.g).max(v.b), v.r.min(v.g).min(v.b));
                strong += (hi - lo > 70) as u32;
            }
        }
        let part = strong as f32 / (W * H) as f32;
        assert!(part < 0.08, "page {page}: {:.1} % is colour", part * 100.0);
    }
}

/// One source for colours: the Dashboard's code names none, and draws no gradients or pictures of its own.
#[test]
fn the_dashboard_defines_no_colours() {
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-ui/src");
    let mut files: Vec<_> = std::fs::read_dir(ui.join("dashboard"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.push(ui.join("pluginmgr.rs"));
    files.push(ui.join("dashboard_pages.rs"));
    assert!(files.len() > 12);
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        for banned in ["Color::rgb(", "argb(0x", "ridge", "Shadow"] {
            assert!(!text.contains(banned), "{name} has {banned}");
        }
        // the colour picker is a gradient by nature
        if name != "interface.rs" {
            assert!(!text.contains("Gradient"), "{name} draws a gradient");
        }
    }
}

#[test]
fn a_projects_cover_shows_its_own_tracks_and_a_project_that_cannot_be_read_shows_none() {
    let Some(f) = UiFonts::load() else { return };
    let st = state(0);
    let i = 5; // MIDI Production: four tracks with one clip each
    let c = draw(&f, 0, &st);
    let r = dash::recent_row_rect(&st, i);
    let near = |c: &Canvas, colour: u32| {
        let want = rgb(colour);
        (0..(r.w * 100.0) as usize).any(|n| {
            let p = Point::new(
                r.x + (n % r.w as usize) as f32,
                r.y + (n / r.w as usize) as f32,
            );
            apart(at(c, p.x, p.y), want) <= 40
        })
    };
    let lanes = st.template_previews[i].lanes.clone();
    assert_eq!(lanes.len(), 4);
    for l in &lanes {
        assert!(near(&c, l.colour), "track colour {:08x} is shown", l.colour);
    }
    let mut unread = st.clone();
    unread.summaries.clear();
    let c = draw(&f, 0, &unread);
    let shown = lanes.iter().filter(|l| near(&c, l.colour)).count();
    assert!(shown < lanes.len(), "no tracks are made up");
}

#[test]
fn a_page_is_drawn_the_same_way_twice() {
    let Some(f) = UiFonts::load() else { return };
    for page in 0..dash::NAV_ITEMS.len() {
        let st = state(page);
        let (a, b) = (draw(&f, 0, &st), draw(&f, 0, &st));
        assert!(thumbnail(&a) == thumbnail(&b), "page {page}");
    }
}
