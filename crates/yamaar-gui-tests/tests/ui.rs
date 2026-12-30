//! Widget-tree tests driven by synthetic input events: states, focus, popups, tooltips, scrolling, splitters, themes.
use yamaar_gfx::{Canvas, Color, Insets, Point, Size};
use yamaar_ui::*;

const M: Modifiers = Modifiers::NONE;

fn mv(x: f32, y: f32) -> Event {
    Event::MouseMove {
        pos: Point::new(x, y),
    }
}
fn down(x: f32, y: f32) -> Event {
    Event::MouseDown {
        pos: Point::new(x, y),
        button: MouseButton::Left,
    }
}
fn up(x: f32, y: f32) -> Event {
    Event::MouseUp {
        pos: Point::new(x, y),
        button: MouseButton::Left,
    }
}
fn key(k: Key) -> Event {
    Event::KeyDown { key: k, mods: M }
}
fn click(ui: &mut Ui, p: Point) {
    ui.handle_event(&mv(p.x, p.y));
    ui.handle_event(&down(p.x, p.y));
    ui.handle_event(&up(p.x, p.y));
}
fn click_on(ui: &mut Ui, id: WidgetId) {
    let p = ui.rect(id).center();
    click(ui, p);
}
fn center(ui: &Ui, id: WidgetId) -> Point {
    ui.rect(id).center()
}
fn actions(ui: &mut Ui) -> Vec<Action> {
    let mut v = Vec::new();
    ui.take_actions(&mut v);
    v
}
fn new_ui(w: f32, h: f32) -> (Ui, WidgetId) {
    let mut ui = Ui::new(Theme::studio());
    ui.set_viewport(Size::new(w, h), 1.0);
    let root = ui.root();
    let col = ui.add(
        root,
        Panel::column().gap(6.0).padding(Insets::all(8.0)),
        LayoutSpec::fill(),
    );
    (ui, col)
}

#[test]
fn button_click_emits_action_and_hover_pressed_states_repaint() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let b = ui.add(col, Button::new("Go"), LayoutSpec::auto());
    ui.layout();
    ui.take_dirty();
    ui.handle_event(&mv(center(&ui, b).x, center(&ui, b).y));
    assert_eq!(ui.hovered(), Some(b));
    assert!(ui.has_dirty(), "hover must invalidate");
    ui.take_dirty();
    ui.handle_event(&down(center(&ui, b).x, center(&ui, b).y));
    assert!(
        actions(&mut ui).is_empty(),
        "no click on press, only on release"
    );
    ui.handle_event(&up(center(&ui, b).x, center(&ui, b).y));
    let a = actions(&mut ui);
    assert_eq!(
        a,
        vec![Action {
            widget: b,
            kind: ActionKind::Clicked
        }]
    );
}

#[test]
fn release_outside_cancels_the_click() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let b = ui.add(col, Button::new("Go"), LayoutSpec::auto());
    ui.layout();
    let c = center(&ui, b);
    ui.handle_event(&mv(c.x, c.y));
    ui.handle_event(&down(c.x, c.y));
    ui.handle_event(&mv(290.0, 190.0));
    ui.handle_event(&up(290.0, 190.0));
    assert!(actions(&mut ui).is_empty());
}

#[test]
fn disabled_widgets_ignore_input() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let b = ui.add(col, Button::new("Go"), LayoutSpec::auto());
    ui.layout();
    ui.set_enabled(b, false);
    assert!(!ui.is_enabled(b));
    click_on(&mut ui, b);
    assert!(actions(&mut ui).is_empty());
    ui.set_enabled(b, true);
    click_on(&mut ui, b);
    assert_eq!(actions(&mut ui).len(), 1);
}

#[test]
fn toggle_button_and_checkbox_toggle() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let t = ui.add(col, Button::new("T").toggle(false), LayoutSpec::auto());
    let c = ui.add(col, Checkbox::new("Check", false), LayoutSpec::auto());
    ui.layout();
    click_on(&mut ui, t);
    click_on(&mut ui, c);
    let a = actions(&mut ui);
    assert!(
        a.contains(&Action {
            widget: t,
            kind: ActionKind::Toggled(true)
        }),
        "{a:?}"
    );
    assert!(
        a.contains(&Action {
            widget: c,
            kind: ActionKind::Toggled(true)
        }),
        "{a:?}"
    );
    assert!(ui.get::<Button>(t).unwrap().is_on());
    assert!(ui.get::<Checkbox>(c).unwrap().is_checked());
    click_on(&mut ui, c);
    assert!(!ui.get::<Checkbox>(c).unwrap().is_checked());
}

#[test]
fn slider_drag_sets_value_within_range_and_emits() {
    let (mut ui, col) = new_ui(400.0, 200.0);
    let s = ui.add(
        col,
        Slider::horizontal(0.0, 100.0, 0.0),
        LayoutSpec::auto().h(20.0),
    );
    ui.layout();
    let r = ui.rect(s);
    ui.handle_event(&mv(r.x + 2.0, r.center().y));
    ui.handle_event(&down(r.x + r.w * 0.5, r.center().y));
    let mid = ui.get::<Slider>(s).unwrap().value();
    assert!((35.0..=65.0).contains(&mid), "mid={mid}");
    ui.handle_event(&mv(r.right() + 500.0, r.center().y));
    assert_eq!(
        ui.get::<Slider>(s).unwrap().value(),
        100.0,
        "clamped at max while dragging outside (mouse capture)"
    );
    ui.handle_event(&mv(r.x - 500.0, r.center().y));
    assert_eq!(ui.get::<Slider>(s).unwrap().value(), 0.0);
    ui.handle_event(&up(r.x, r.center().y));
    assert!(actions(&mut ui)
        .iter()
        .any(|a| matches!(a.kind, ActionKind::ValueChanged(_))));
}

#[test]
fn slider_keyboard_adjusts_when_focused() {
    let (mut ui, col) = new_ui(400.0, 200.0);
    let s = ui.add(
        col,
        Slider::horizontal(0.0, 10.0, 5.0).step(1.0),
        LayoutSpec::auto().h(20.0),
    );
    ui.layout();
    ui.focus(Some(s));
    ui.handle_event(&key(Key::Right));
    assert_eq!(ui.get::<Slider>(s).unwrap().value(), 6.0);
    ui.handle_event(&key(Key::Left));
    ui.handle_event(&key(Key::Left));
    assert_eq!(ui.get::<Slider>(s).unwrap().value(), 4.0);
}

#[test]
fn knob_vertical_drag_changes_value() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let k = ui.add(col, Knob::new(0.0, 1.0, 0.5), LayoutSpec::fixed(40.0, 40.0));
    ui.layout();
    let c = center(&ui, k);
    ui.handle_event(&mv(c.x, c.y));
    ui.handle_event(&down(c.x, c.y));
    ui.handle_event(&mv(c.x, c.y - 40.0));
    ui.handle_event(&up(c.x, c.y - 40.0));
    assert!(
        ui.get::<Knob>(k).unwrap().value() > 0.5,
        "dragging up increases the value"
    );
}

#[test]
fn tab_traversal_and_focus_ring() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let a = ui.add(col, Button::new("A"), LayoutSpec::auto());
    let b = ui.add(col, Button::new("B"), LayoutSpec::auto());
    let dis = ui.add(col, Button::new("Dis"), LayoutSpec::auto());
    ui.set_enabled(dis, false);
    ui.layout();
    assert_eq!(ui.focused(), None);
    ui.handle_event(&key(Key::Tab));
    assert_eq!(ui.focused(), Some(a));
    ui.handle_event(&key(Key::Tab));
    assert_eq!(ui.focused(), Some(b));
    ui.handle_event(&key(Key::Tab));
    assert_eq!(
        ui.focused(),
        Some(a),
        "disabled widgets are skipped and the order wraps"
    );
    ui.handle_event(&Event::KeyDown {
        key: Key::Tab,
        mods: Modifiers { shift: true, ..M },
    });
    assert_eq!(ui.focused(), Some(b), "Shift+Tab goes backwards");
    ui.handle_event(&key(Key::Space));
    assert!(
        actions(&mut ui)
            .iter()
            .any(|x| x.widget == b && x.kind == ActionKind::Clicked),
        "Space activates the focused button"
    );
}

#[test]
fn text_input_typing_editing_selection_and_clipboard() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let t = ui.add(col, TextInput::new("").width(160.0), LayoutSpec::auto());
    ui.layout();
    click_on(&mut ui, t);
    assert_eq!(ui.focused(), Some(t));
    for c in "hello".chars() {
        ui.handle_event(&Event::Text(c));
    }
    assert_eq!(ui.get::<TextInput>(t).unwrap().text(), "hello");
    ui.handle_event(&key(Key::Backspace));
    assert_eq!(ui.get::<TextInput>(t).unwrap().text(), "hell");
    ui.handle_event(&key(Key::Home));
    ui.handle_event(&Event::Text('X'));
    assert_eq!(ui.get::<TextInput>(t).unwrap().text(), "Xhell");
    // select all + copy + delete + paste
    let ctrl = Modifiers { ctrl: true, ..M };
    ui.handle_event(&Event::KeyDown {
        key: Key::Char('a'),
        mods: ctrl,
    });
    ui.handle_event(&Event::KeyDown {
        key: Key::Char('c'),
        mods: ctrl,
    });
    assert_eq!(ui.clipboard(), "Xhell");
    ui.handle_event(&key(Key::Delete));
    assert_eq!(ui.get::<TextInput>(t).unwrap().text(), "");
    ui.handle_event(&Event::KeyDown {
        key: Key::Char('v'),
        mods: ctrl,
    });
    assert_eq!(ui.get::<TextInput>(t).unwrap().text(), "Xhell");
    ui.handle_event(&key(Key::Enter));
    assert!(actions(&mut ui)
        .iter()
        .any(|a| a.kind == ActionKind::TextSubmitted));
}

#[test]
fn text_input_filter_and_max_len() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let t = ui.add(
        col,
        TextInput::new("").max_len(3).filter(|c| c.is_ascii_digit()),
        LayoutSpec::auto(),
    );
    ui.layout();
    ui.focus(Some(t));
    for c in "1a2b3c4".chars() {
        ui.handle_event(&Event::Text(c));
    }
    assert_eq!(ui.get::<TextInput>(t).unwrap().text(), "123");
}

#[test]
fn tab_bar_selects_by_click_and_arrows() {
    let (mut ui, col) = new_ui(400.0, 200.0);
    let tb = ui.add(
        col,
        TabBar::new(&["One", "Two", "Three"]),
        LayoutSpec::auto(),
    );
    ui.layout();
    let r = ui.rect(tb);
    // tabs are content-sized from the left edge: sweep along the bar and click until the last tab is hit
    let mut x = r.x + 4.0;
    while ui.get::<TabBar>(tb).unwrap().selected() != 2 && x < r.right() {
        click(&mut ui, Point::new(x, r.center().y));
        x += 6.0;
    }
    assert_eq!(ui.get::<TabBar>(tb).unwrap().selected(), 2);
    assert!(actions(&mut ui)
        .iter()
        .any(|a| a.kind == ActionKind::TabSelected(2)));
    ui.focus(Some(tb));
    ui.handle_event(&key(Key::Left));
    assert_eq!(ui.get::<TabBar>(tb).unwrap().selected(), 1);
}

#[test]
fn dropdown_opens_popup_selects_with_keyboard_and_closes_on_escape() {
    let (mut ui, col) = new_ui(400.0, 300.0);
    let d = ui.add(
        col,
        Dropdown::new(&["Off", "Beat", "Bar"], 0),
        LayoutSpec::auto().w(120.0),
    );
    ui.layout();
    click_on(&mut ui, d);
    assert!(ui.popup_open());
    ui.handle_event(&key(Key::Down));
    ui.handle_event(&key(Key::Down));
    ui.handle_event(&key(Key::Enter));
    assert!(!ui.popup_open());
    assert_eq!(ui.get::<Dropdown>(d).unwrap().selected(), 2);
    assert!(actions(&mut ui)
        .iter()
        .any(|a| a.widget == d && a.kind == ActionKind::Selected(2)));
    click_on(&mut ui, d);
    assert!(ui.popup_open());
    ui.handle_event(&key(Key::Escape));
    assert!(!ui.popup_open());
    assert_eq!(
        ui.get::<Dropdown>(d).unwrap().selected(),
        2,
        "Escape does not change the selection"
    );
}

#[test]
fn dropdown_click_outside_closes_popup() {
    let (mut ui, col) = new_ui(400.0, 300.0);
    let d = ui.add(
        col,
        Dropdown::new(&["a", "b"], 0),
        LayoutSpec::auto().w(120.0),
    );
    ui.layout();
    click_on(&mut ui, d);
    assert!(ui.popup_open());
    click(&mut ui, Point::new(380.0, 280.0));
    assert!(!ui.popup_open());
}

#[test]
fn context_menu_opens_on_right_click_and_reports_item_id() {
    let (mut ui, col) = new_ui(400.0, 300.0);
    let p = ui.add(col, Panel::column(), LayoutSpec::fill());
    ui.set_context_menu(
        p,
        vec![MenuItem::new(7, "Rename"), MenuItem::new(9, "Delete")],
    );
    ui.layout();
    let c = Point::new(100.0, 100.0);
    ui.handle_event(&mv(c.x, c.y));
    ui.handle_event(&Event::MouseDown {
        pos: c,
        button: MouseButton::Right,
    });
    ui.handle_event(&Event::MouseUp {
        pos: c,
        button: MouseButton::Right,
    });
    assert!(ui.popup_open());
    ui.handle_event(&key(Key::Down));
    ui.handle_event(&key(Key::Down));
    ui.handle_event(&key(Key::Enter));
    let a = actions(&mut ui);
    assert!(
        a.iter().any(|x| x.kind == ActionKind::MenuItem(9))
            || a.iter().any(|x| x.kind == ActionKind::MenuItem(7)),
        "{a:?}"
    );
    assert!(!ui.popup_open());
}

#[test]
fn tooltip_appears_after_delay_and_hides_on_leave() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let b = ui.add(col, Button::new("Tip"), LayoutSpec::auto());
    ui.set_tooltip(b, "Helpful text");
    ui.layout();
    ui.tick(0.0);
    let c = center(&ui, b);
    ui.handle_event(&mv(c.x, c.y));
    ui.tick(100.0);
    assert!(!ui.tooltip_visible(), "not yet");
    ui.tick(700.0);
    assert!(ui.tooltip_visible());
    ui.handle_event(&Event::MouseLeave);
    ui.tick(800.0);
    assert!(!ui.tooltip_visible());
}

#[test]
fn scroll_view_wheel_scrolls_and_clamps() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let sv = ui.add(col, ScrollView::vertical(), LayoutSpec::fill());
    let inner = ui.add(sv, Panel::column(), LayoutSpec::auto());
    for i in 0..30 {
        ui.add(
            inner,
            Label::new(&format!("Row {i}")),
            LayoutSpec::auto().h(24.0),
        );
    }
    ui.layout();
    let c = center(&ui, sv);
    ui.handle_event(&mv(c.x, c.y));
    assert_eq!(ui.get::<ScrollView>(sv).unwrap().offset().y, 0.0);
    ui.handle_event(&Event::Wheel {
        pos: c,
        dx: 0.0,
        dy: 3.0,
    });
    let o1 = ui.get::<ScrollView>(sv).unwrap().offset().y;
    assert!(o1 > 0.0, "wheel scrolls down");
    ui.handle_event(&Event::Wheel {
        pos: c,
        dx: 0.0,
        dy: 10_000.0,
    });
    let max = ui.get::<ScrollView>(sv).unwrap().offset().y;
    let content = ui.get::<ScrollView>(sv).unwrap().content_size().h;
    let view = ui.get::<ScrollView>(sv).unwrap().viewport().h;
    assert!(
        (max - (content - view)).abs() < 1.0,
        "clamped to the end: {max} vs {}",
        content - view
    );
    ui.handle_event(&Event::Wheel {
        pos: c,
        dx: 0.0,
        dy: -10_000.0,
    });
    assert_eq!(ui.get::<ScrollView>(sv).unwrap().offset().y, 0.0);
}

#[test]
fn splitter_drag_resizes_panes_and_respects_minimums() {
    let (mut ui, col) = new_ui(600.0, 300.0);
    let sp = ui.add(
        col,
        Splitter::horizontal(SplitMode::FixedFirst(200.0)).min_sizes(100.0, 100.0),
        LayoutSpec::fill(),
    );
    let l = ui.add(sp, Panel::column(), LayoutSpec::fill());
    let r = ui.add(sp, Panel::column(), LayoutSpec::fill());
    ui.layout();
    let w0 = ui.rect(l).w;
    assert!((w0 - 200.0).abs() < 1.0, "{w0}");
    let y = ui.rect(sp).center().y;
    let gx = ui.rect(l).right() + 2.0;
    ui.handle_event(&mv(gx, y));
    assert_eq!(ui.current_cursor(), Cursor::ResizeH);
    ui.handle_event(&down(gx, y));
    ui.handle_event(&mv(gx + 80.0, y));
    ui.handle_event(&up(gx + 80.0, y));
    ui.layout();
    assert!((ui.rect(l).w - 280.0).abs() < 2.0, "{}", ui.rect(l).w);
    assert!(actions(&mut ui)
        .iter()
        .any(|a| matches!(a.kind, ActionKind::SplitChanged(_))));
    ui.handle_event(&mv(ui.rect(l).right() + 2.0, y));
    ui.handle_event(&down(ui.rect(l).right() + 2.0, y));
    ui.handle_event(&mv(5000.0, y));
    ui.handle_event(&up(5000.0, y));
    ui.layout();
    assert!(
        ui.rect(r).w >= 99.0,
        "second pane keeps its minimum: {}",
        ui.rect(r).w
    );
}

#[test]
fn resizing_the_viewport_relayouts_fill_children_and_invalidates() {
    let (mut ui, col) = new_ui(400.0, 300.0);
    let p = ui.add(col, Panel::column(), LayoutSpec::fill());
    ui.layout();
    let a = ui.rect(p);
    ui.take_dirty();
    ui.set_viewport(Size::new(700.0, 500.0), 1.0);
    ui.layout();
    let b = ui.rect(p);
    assert!(b.w > a.w + 250.0 && b.h > a.h + 150.0, "{a:?} -> {b:?}");
    assert!(ui.has_dirty());
}

#[test]
fn hit_testing_respects_visibility_and_clipping() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let b = ui.add(col, Button::new("Hide me"), LayoutSpec::auto());
    ui.layout();
    let c = center(&ui, b);
    assert_eq!(ui.hit_test(c), Some(b));
    ui.set_visible(b, false);
    ui.layout();
    assert_ne!(ui.hit_test(c), Some(b));
    assert!(!ui.is_visible(b));
}

#[test]
fn remove_widget_drops_it_from_the_tree() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    let b = ui.add(col, Button::new("x"), LayoutSpec::auto());
    ui.layout();
    assert!(ui.children(col).contains(&b));
    ui.remove(b);
    assert!(!ui.children(col).contains(&b));
    ui.layout();
}

#[test]
fn custom_drawing_surface_paints_and_receives_events() {
    use std::cell::Cell;
    use std::rc::Rc;
    let painted = Rc::new(Cell::new(0u32));
    let got = Rc::new(Cell::new(0u32));
    let (p2, g2) = (painted.clone(), got.clone());
    let (mut ui, col) = new_ui(300.0, 200.0);
    let s = ui.add(
        col,
        DrawingSurface::new(move |cv, r, _t, _s, _ms| {
            p2.set(p2.get() + 1);
            cv.fill_rect(r, Color::rgb(255, 0, 255));
        })
        .on_event(move |_cx, e| {
            if matches!(e, WidgetEvent::MouseDown { .. }) {
                g2.set(g2.get() + 1);
                return true;
            }
            false
        }),
        LayoutSpec::fill(),
    );
    ui.layout();
    let mut cv = Canvas::new(300, 200, 1.0);
    cv.begin_frame(None);
    ui.paint(&mut cv);
    assert!(painted.get() >= 1);
    let c = center(&ui, s);
    assert_eq!(cv.pixmap().get(c.x as u32, c.y as u32), 0xFFFF00FF);
    click(&mut ui, c);
    assert_eq!(got.get(), 1);
}

#[test]
fn full_paint_of_every_widget_kind_does_not_panic_at_odd_scales() {
    for scale in [1.0f32, 1.25, 1.5, 2.0, 3.0] {
        let mut ui = Ui::new(Theme::violet());
        ui.set_viewport(Size::new(500.0, 400.0), scale);
        let root = ui.root();
        let col = ui.add(
            root,
            Panel::column()
                .gap(4.0)
                .padding(Insets::all(6.0))
                .bordered()
                .shadowed(),
            LayoutSpec::fill(),
        );
        ui.add(col, Label::new("Label"), LayoutSpec::auto());
        ui.add(col, Button::new("Button"), LayoutSpec::auto());
        ui.add(col, Button::icon(Icon::Play), LayoutSpec::auto());
        ui.add(col, Checkbox::switch("Switch", true), LayoutSpec::auto());
        ui.add(
            col,
            Slider::horizontal(0.0, 1.0, 0.3),
            LayoutSpec::auto().h(20.0),
        );
        ui.add(col, Knob::new(0.0, 1.0, 0.3), LayoutSpec::fixed(40.0, 40.0));
        ui.add(col, TabBar::new(&["A", "B"]), LayoutSpec::auto());
        ui.add(
            col,
            TextInput::new("text").placeholder("p"),
            LayoutSpec::auto(),
        );
        ui.add(col, Dropdown::new(&["x", "y"], 1), LayoutSpec::auto());
        ui.add(col, Separator::horizontal(), LayoutSpec::auto());
        ui.layout();
        let (w, h) = (
            (500.0 * scale).round() as u32,
            (400.0 * scale).round() as u32,
        );
        let mut cv = Canvas::new(w, h, scale);
        cv.begin_frame(None);
        ui.paint(&mut cv);
        let lit = cv.pixels().iter().filter(|p| **p != cv.pixels()[0]).count();
        assert!(
            lit > 1000,
            "scale {scale}: something must be drawn, got {lit}"
        );
    }
}

#[test]
fn theme_variants_share_structure_but_differ_in_accent() {
    let s = Theme::studio();
    let b = Theme::violet();
    assert_ne!(s.name, b.name);
    assert_ne!(s.colors.accent, b.colors.accent);
    assert_eq!(
        s.metrics.control_height, b.metrics.control_height,
        "layout metrics are shared between themes"
    );
    assert!(
        s.typography.title > s.typography.body && s.typography.body > s.typography.caption,
        "text hierarchy"
    );
    // state colours differ
    let normal = WidgetState::default();
    let hot = WidgetState {
        hovered: true,
        ..normal
    };
    let press = WidgetState {
        hovered: true,
        pressed: true,
        ..normal
    };
    let dis = WidgetState {
        disabled: true,
        ..normal
    };
    assert_ne!(s.control_fill(&normal), s.control_fill(&hot));
    assert_ne!(s.control_fill(&hot), s.control_fill(&press));
    assert_ne!(s.text_color(&normal), s.text_color(&dis));
    assert_ne!(s.accent_fill(&normal), s.accent_fill(&hot));
    assert_eq!(normal.kind(), StateKind::Normal);
    assert_eq!(dis.kind(), StateKind::Disabled);
    assert_eq!(press.kind(), StateKind::Pressed);
}

#[test]
fn set_theme_invalidates_everything() {
    let (mut ui, col) = new_ui(300.0, 200.0);
    ui.add(col, Button::new("a"), LayoutSpec::auto());
    ui.layout();
    ui.take_dirty();
    ui.set_theme(Theme::violet());
    assert!(ui.has_dirty());
    assert_eq!(ui.theme().name, Theme::violet().name);
}
