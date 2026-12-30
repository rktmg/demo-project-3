//! The Dashboard's pages: their header, and which module holds the controls, the drawing and the length of each.

use crate::dashboard::kit::Kit;
use crate::dashboard::{
    about, interface, learn, options, quick_start, samples, settings_page, status, surface,
    templates, Ctl, CtlLook, DashAction, DashboardState, INTERFACE_PAGE, NAV_ITEMS,
    QUICK_DESCRIPTIONS, QUICK_LABELS,
};
use yamaar_gfx::Rect;

pub use crate::dashboard::max_scroll;

pub const TEMPLATES_PAGE: usize = 1;
pub const QUICK_START_PAGE: usize = 2;
pub const SAMPLES_PAGE: usize = 4;
pub const STATUS_PAGE: usize = 5;
pub const TUTORIALS_PAGE: usize = 6;
pub const DASH_SETTINGS_PAGE: usize = 7;
/// The "Settings" page: the application's settings panel (its index is the navigation entry's).
pub const SETTINGS_PAGE: usize = 9;
pub const ABOUT_PAGE: usize = 10;

/// One card of a page as text: heading and its lines.
pub struct PageCard {
    pub heading: &'static str,
    pub text: String,
}

/// The line under each page's title, in the order of `NAV_ITEMS` (Home has a console of its own).
const INTROS: [&str; 11] = [
    "",
    "Start from a project that is already set up. The pictures show the tracks, clips and beats each one makes.",
    "The fastest way into each kind of work.",
    "One plugin list for the whole application: the instruments, the effects, and how they are found.",
    "The sounds in your sample folders. Click one to hear it.",
    "What the open project, the audio side and this computer report right now.",
    "Short lessons you can start from here, the keys in use, tips and what changed.",
    "What Home shows, and what YamAarStudio starts with. Application settings are in Settings.",
    "The colours, the size and the language of the whole program. Every change is saved at once.",
    "Audio and MIDI devices, recording, shortcuts and more: the same settings as in the workspace.",
    "The version of this program, who made it, and what it is built with.",
];

/// Title, intro and cards of a page whose content is text; `None` for the others.
pub fn content(
    page: usize,
    st: &DashboardState,
) -> Option<(&'static str, &'static str, Vec<PageCard>)> {
    let cards = match page {
        QUICK_START_PAGE => vec![PageCard {
            heading: "Quick actions",
            text: QUICK_LABELS
                .iter()
                .zip(QUICK_DESCRIPTIONS)
                .map(|((label, _), what)| format!("{label}: {what}"))
                .collect::<Vec<_>>()
                .join("\n"),
        }],
        STATUS_PAGE => [
            ("Audio", &st.status_audio),
            ("MIDI", &st.status_midi),
            ("System", &st.status_system),
        ]
        .map(|(heading, text)| PageCard {
            heading,
            text: text.clone(),
        })
        .into(),
        _ => return None,
    };
    Some((NAV_ITEMS[page].0, INTROS[page], cards))
}

/// Every control of a page, in page coordinates (before scrolling). Where two overlap (a button on a card), the first one
/// takes the press.
pub fn controls(page: usize, st: &DashboardState) -> Vec<Ctl> {
    match page {
        0 => crate::dashboard::home_controls(st),
        TEMPLATES_PAGE => templates::controls(st),
        QUICK_START_PAGE => quick_start::controls(),
        SAMPLES_PAGE => samples::controls(st),
        TUTORIALS_PAGE => learn::controls(),
        DASH_SETTINGS_PAGE => options::controls(st),
        INTERFACE_PAGE => interface::controls(st),
        _ => Vec::new(),
    }
}

/// The controls of a page as label, action, place, lit.
pub fn page_buttons(page: usize, st: &DashboardState) -> Vec<(String, DashAction, Rect, bool)> {
    controls(page, st)
        .into_iter()
        .map(|c| (c.label, c.action, c.rect, c.on))
        .collect()
}

/// The lowest y (page coordinates, before scrolling) of anything the page places.
pub fn content_bottom(page: usize, st: &DashboardState) -> f32 {
    match page {
        0 => crate::dashboard::home_bottom(st),
        TEMPLATES_PAGE => templates::bottom(st),
        QUICK_START_PAGE => quick_start::bottom(),
        crate::pluginmgr::PAGE => crate::pluginmgr::bottom(&st.plugins),
        SAMPLES_PAGE => samples::bottom(),
        STATUS_PAGE => status::bottom(st),
        TUTORIALS_PAGE => learn::bottom(st),
        DASH_SETTINGS_PAGE => options::bottom(st),
        INTERFACE_PAGE => interface::bottom(st),
        ABOUT_PAGE => about::bottom(),
        // the settings panel under the header fills the window and scrolls by itself
        _ => surface::header().bottom(),
    }
}

/// Paints the page shown (the canvas is moved by its scroll position).
pub(crate) fn draw_page(k: &mut Kit, st: &DashboardState) {
    let page = st.page.min(NAV_ITEMS.len() - 1);
    if page != 0 {
        let (name, g) = NAV_ITEMS[page];
        let x = surface::column().0;
        k.header(surface::header(), x, g, name, INTROS[page]);
    }
    match page {
        0 => crate::dashboard::draw_home(k, st),
        TEMPLATES_PAGE => templates::draw(k, st),
        QUICK_START_PAGE => quick_start::draw(k),
        crate::pluginmgr::PAGE => crate::pluginmgr::draw(k, &st.plugins),
        SAMPLES_PAGE => samples::draw(k, st),
        STATUS_PAGE => status::draw(k, st),
        TUTORIALS_PAGE => learn::draw(k, st),
        DASH_SETTINGS_PAGE => options::draw(k, st),
        INTERFACE_PAGE => interface::draw(k, st),
        SETTINGS_PAGE => settings_page::draw(k),
        ABOUT_PAGE => about::draw(k),
        _ => {}
    }
    for c in controls(page, st) {
        if c.look != CtlLook::Own {
            c.draw(k);
        }
    }
}
