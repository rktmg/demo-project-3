//! A sample folder that has gone from the disk is an unavailable row in the Browser's Samples list. Clicking or
//! double-clicking it must do nothing: no import, no track, no drag. Driven through the real app's mouse input.
use yamaar_gfx::Rect;
use yamaar_ui::app::StudioApp;
use yamaar_ui::browser::{BrowserItem, BrowserLayout, BrowserSource, Listing};

/// Serves one sample folder that no longer exists, as `FsSource` does for a deleted root.
struct GoneRoot;

impl BrowserSource for GoneRoot {
    fn list(&self, section: usize, folder: Option<&str>) -> Option<Listing> {
        if section == 4 && folder.is_none() {
            return Some(Listing {
                items: vec![BrowserItem::new(
                    "missing",
                    "Gone",
                    "Missing folder - remove it in Browser Settings",
                    "/no/such/sample/folder",
                )],
                hint: String::new(),
            });
        }
        None
    }
}

#[test]
fn a_missing_sample_folder_does_nothing_on_click_or_double_click() {
    let mut a = StudioApp::new();
    a.set_browser_source(Box::new(GoneRoot));
    let tracks_before = a.studio.tracks.len();
    let status_before = a.studio.status_message.clone();

    // open the Samples category from its chip (the same geometry the other Browser tests use)
    let chips = BrowserLayout::new(Rect::new(0.0, 52.0, 320.0, 824.0), None);
    let (cx, cy) = (chips.chips[4].x + 40.0, chips.chips[4].y + 10.0);
    a.mouse_down(cx, cy);
    a.mouse_up();
    a.tick(0.1);
    let list = BrowserLayout::new(Rect::new(0.0, 52.0, 320.0, 824.0), Some(4))
        .list
        .expect("the Samples list is open");
    assert_eq!(
        a.studio.browser.rows.len(),
        1,
        "the missing folder is listed"
    );
    assert_eq!(a.studio.browser.rows[0].kind, "missing");

    // one click, then a double click on the same row
    let (rx, ry) = (list.x + 60.0, list.y + 19.0);
    a.mouse_down(rx, ry);
    a.mouse_up();
    a.tick(0.1);
    for _ in 0..2 {
        a.mouse_down(rx, ry);
        a.mouse_up();
        a.tick(0.1);
    }

    assert_eq!(a.studio.tracks.len(), tracks_before, "no track was added");
    assert_eq!(
        a.studio.status_message, status_before,
        "no import was attempted"
    );
    assert!(
        a.studio.browser.drag.is_none(),
        "the row is not a drag source"
    );
    assert_eq!(a.studio.browser.rows.len(), 1, "the list is unchanged");
}
