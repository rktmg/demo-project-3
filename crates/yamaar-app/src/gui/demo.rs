//! The demo UI: transport bar, browser, playlist surface, mixer, status bar - and the glue that reacts to widget actions.

use std::cell::RefCell;
use std::rc::Rc;

use yamaar_gfx::{Canvas, Color, HAlign, Insets, Point, Rect, Weight};
use yamaar_ui::*;

/// Demo data shared between the custom-drawn surfaces and the glue code.
pub struct DemoState {
    pub playing: bool,
    pub recording: bool,
    pub looping: bool,
    pub playhead_beats: f32,
    pub bpm: f32,
    pub zoom_px_per_beat: f32,
    pub selected_clip: Option<usize>,
    pub levels: [f32; CHANNELS],
    pub mode: usize,
}

pub const CHANNELS: usize = 12;
const LANES: usize = 6;
const LANE_H: f32 = 46.0;
const RULER_H: f32 = 26.0;
const LOOP_BEATS: f32 = 32.0;

/// `(lane, start beat, length in beats, name, colour index)`.
const CLIPS: [(usize, f32, f32, &str, usize); 11] = [
    (0, 0.0, 8.0, "Kick pattern", 0),
    (0, 8.0, 8.0, "Kick pattern", 0),
    (0, 16.0, 16.0, "Kick fill", 0),
    (1, 4.0, 12.0, "Snare + clap", 1),
    (1, 20.0, 8.0, "Snare roll", 1),
    (2, 0.0, 16.0, "Hi-hats", 2),
    (2, 16.0, 16.0, "Hi-hats 2", 2),
    (3, 8.0, 24.0, "Bass line", 3),
    (4, 0.0, 12.0, "Pad chords", 4),
    (4, 16.0, 14.0, "Pad chords", 4),
    (5, 12.0, 6.0, "Vocal chop", 5),
];
const CLIP_COLORS: [Color; 6] = [
    Color::rgb(46, 196, 182),
    Color::rgb(86, 150, 255),
    Color::rgb(176, 108, 255),
    Color::rgb(255, 176, 66),
    Color::rgb(255, 106, 140),
    Color::rgb(112, 214, 112),
];

/// Widget ids the glue code needs.
pub struct DemoIds {
    pub root_panel: WidgetId,
    pub play: WidgetId,
    pub stop: WidgetId,
    pub record: WidgetId,
    pub looping: WidgetId,
    pub time_label: WidgetId,
    pub bpm: WidgetId,
    pub snap: WidgetId,
    pub metronome: WidgetId,
    pub mode_tabs: WidgetId,
    pub master: WidgetId,
    pub search: WidgetId,
    pub browser_scroll: WidgetId,
    pub playlist: WidgetId,
    pub meters: Vec<WidgetId>,
    pub volume: Vec<WidgetId>,
    pub pan: Vec<WidgetId>,
    pub mute: Vec<WidgetId>,
    pub solo: Vec<WidgetId>,
    pub status: WidgetId,
    pub size_label: WidgetId,
    pub theme_label: WidgetId,
    pub main_split: WidgetId,
    pub mixer_split: WidgetId,
    pub browser_items: Vec<WidgetId>,
    pub mixer_scroll: WidgetId,
}

pub struct Demo {
    pub ids: DemoIds,
    pub state: Rc<RefCell<DemoState>>,
    status_text: String,
    last_time_text: String,
}

fn fmt_time(beats: f32, bpm: f32) -> String {
    let secs = beats * 60.0 / bpm.max(1.0);
    let bar = (beats / 4.0).floor() as i32 + 1;
    let beat = (beats % 4.0).floor() as i32 + 1;
    let tick = ((beats.fract()) * 960.0) as i32;
    format!(
        "{:03}:{}:{:03}   {:02}:{:02}.{:03}",
        bar,
        beat,
        tick,
        (secs / 60.0) as i32,
        (secs % 60.0) as i32,
        ((secs.fract()) * 1000.0) as i32
    )
}

/// Format `n` into `buf` without allocating (used on the paint path).
fn small_int(buf: &mut [u8; 12], mut n: u32) -> &str {
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("?")
}

fn db_text(v: f32) -> String {
    if v <= 0.001 {
        "-inf dB".to_string()
    } else {
        format!("{:+.1} dB", 20.0 * v.log10())
    }
}

fn toolbar_spacer(ui: &mut Ui, parent: WidgetId, w: f32) {
    ui.add(
        parent,
        Separator::vertical(),
        LayoutSpec::auto()
            .h(22.0)
            .margin(Insets::xy(w, 0.0))
            .align(Align::Center),
    );
}

impl Demo {
    /// Build the whole demo UI into `ui` (which must be empty).
    pub fn build(ui: &mut Ui) -> Demo {
        let state = Rc::new(RefCell::new(DemoState {
            playing: false,
            recording: false,
            looping: true,
            playhead_beats: 6.5,
            bpm: 128.0,
            zoom_px_per_beat: 26.0,
            selected_clip: Some(3),
            levels: [0.0; CHANNELS],
            mode: 0,
        }));
        let th = ui.theme().clone();
        let m = th.metrics.clone();
        let root = ui.root();
        let app = ui.add(
            root,
            Panel::column().surface(Surface::Background),
            LayoutSpec::fill(),
        );

        // ---- top bar ----------------------------------------------------------------------------------------------
        let top = ui.add(
            app,
            Panel::row()
                .surface(Surface::Panel)
                .padding(Insets::xy(10.0, 7.0))
                .gap(8.0)
                .align(Align::Center),
            LayoutSpec::auto().h(46.0),
        );
        ui.add(
            top,
            Label::new("YamAarStudio")
                .role(TextRole::Title)
                .color(th.colors.accent),
            LayoutSpec::auto().margin(Insets::new(0.0, 0.0, 6.0, 0.0)),
        );
        let mode_tabs = ui.add(
            top,
            TabBar::new(&["Teal theme", "Violet theme"]),
            LayoutSpec::auto().h(32.0).align(Align::Center),
        );
        ui.set_tooltip(mode_tabs, "Switch between the two accent themes");
        toolbar_spacer(ui, top, 6.0);
        let play = ui.add(
            top,
            Button::icon(Icon::Play)
                .style(ButtonStyle::Primary)
                .toggle(false),
            LayoutSpec::auto().w(38.0),
        );
        ui.set_tooltip(play, "Play / pause (Space)");
        let stop = ui.add(top, Button::icon(Icon::Stop), LayoutSpec::auto().w(38.0));
        ui.set_tooltip(stop, "Stop and return to the start");
        let record = ui.add(
            top,
            Button::icon(Icon::Record)
                .icon_color(th.colors.danger)
                .toggle(false),
            LayoutSpec::auto().w(38.0),
        );
        ui.set_tooltip(record, "Record");
        let looping = ui.add(
            top,
            Button::icon(Icon::Loop).toggle(true),
            LayoutSpec::auto().w(38.0),
        );
        ui.set_tooltip(looping, "Loop playback");
        toolbar_spacer(ui, top, 6.0);
        let time_panel = ui.add(
            top,
            Panel::row()
                .surface(Surface::Inset)
                .bordered()
                .radius(m.radius_md)
                .padding(Insets::xy(12.0, 0.0))
                .align(Align::Center),
            LayoutSpec::auto().h(32.0),
        );
        let time_label = ui.add(
            time_panel,
            Label::new(&fmt_time(6.5, 128.0))
                .role(TextRole::Value)
                .color(th.colors.accent),
            LayoutSpec::auto(),
        );
        ui.set_tooltip(time_panel, "Position: bars:beats:ticks and minutes:seconds");
        ui.add(
            top,
            Label::new("BPM").role(TextRole::Label).dim(),
            LayoutSpec::auto(),
        );
        let bpm = ui.add(
            top,
            TextInput::new("128.00")
                .width(72.0)
                .filter(|c| c.is_ascii_digit() || c == '.')
                .max_len(7),
            LayoutSpec::auto().w(72.0),
        );
        ui.set_tooltip(bpm, "Tempo - type a number and press Enter");
        let snap = ui.add(
            top,
            Dropdown::new(
                &[
                    "Snap: Bar",
                    "Snap: 1/2",
                    "Snap: 1/4",
                    "Snap: 1/8",
                    "Snap: 1/16",
                    "Snap: Off",
                ],
                0,
            ),
            LayoutSpec::auto().w(112.0),
        );
        ui.set_tooltip(snap, "Grid snap");
        let metronome = ui.add(top, Checkbox::new("Metronome", false), LayoutSpec::auto());
        ui.add(top, Panel::row(), LayoutSpec::auto().fill_w(1.0).h(1.0));
        ui.add(
            top,
            icon_label(Icon::Speaker),
            LayoutSpec::auto().w(16.0).h(16.0),
        );
        let master = ui.add(
            top,
            Knob::new(0.0, 1.25, 1.0).size(34.0).default_value(1.0),
            LayoutSpec::auto(),
        );
        ui.set_tooltip(master, "Master volume (double-click resets)");
        ui.add(
            top,
            Button::icon(Icon::Settings).style(ButtonStyle::Ghost),
            LayoutSpec::auto().w(32.0),
        );

        // ---- main area ---------------------------------------------------------------------------------------------
        let main_split = ui.add(
            app,
            Splitter::horizontal(SplitMode::FixedFirst(250.0)).min_sizes(160.0, 400.0),
            LayoutSpec::fill().margin(Insets::new(0.0, 1.0, 0.0, 0.0)),
        );

        // Left: browser.
        let browser = ui.add(
            main_split,
            Panel::column()
                .surface(Surface::Panel)
                .padding(Insets::all(8.0))
                .gap(6.0),
            LayoutSpec::fill(),
        );
        let bh = ui.add(
            browser,
            Panel::row().gap(6.0).align(Align::Center),
            LayoutSpec::auto().h(22.0),
        );
        ui.add(
            bh,
            icon_label(Icon::Folder),
            LayoutSpec::auto().w(16.0).h(16.0),
        );
        ui.add(
            bh,
            Label::new("Browser").role(TextRole::Title),
            LayoutSpec::auto(),
        );
        let search = ui.add(
            browser,
            TextInput::new("")
                .placeholder("Search sounds...")
                .width(200.0),
            LayoutSpec::auto().fill_w(1.0),
        );
        let browser_scroll = ui.add(browser, ScrollView::vertical(), LayoutSpec::fill());
        let list = ui.add(browser_scroll, Panel::column().gap(1.0), LayoutSpec::auto());
        let names = [
            "Kick 808",
            "Kick Punch",
            "Kick Deep",
            "Snare Tight",
            "Snare Room",
            "Clap Wide",
            "Hat Closed",
            "Hat Open",
            "Perc Shaker",
            "Perc Rim",
            "Bass Sub",
            "Bass Growl",
            "Lead Pluck",
            "Lead Saw",
            "Pad Warm",
            "Pad Glass",
            "Vox Chop 1",
            "Vox Chop 2",
            "FX Riser",
            "FX Impact",
            "FX Sweep",
            "Loop Drums 120",
            "Loop Drums 140",
            "Loop Keys",
        ];
        let mut browser_items = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let icon = if i % 4 == 3 { Icon::Folder } else { Icon::Note };
            browser_items.push(
                ui.add(
                    list,
                    Button::new(n)
                        .with_icon(icon)
                        .style(ButtonStyle::Ghost)
                        .left(),
                    LayoutSpec::auto().fill_w(1.0).h(24.0),
                ),
            );
        }

        // Right: playlist above, mixer below.
        let mixer_split = ui.add(
            main_split,
            Splitter::vertical(SplitMode::FixedSecond(250.0)).min_sizes(200.0, 150.0),
            LayoutSpec::fill(),
        );
        let center = ui.add(
            mixer_split,
            Panel::column().surface(Surface::Background),
            LayoutSpec::fill(),
        );
        let ph = ui.add(
            center,
            Panel::row()
                .surface(Surface::Panel)
                .padding(Insets::xy(10.0, 4.0))
                .gap(8.0)
                .align(Align::Center),
            LayoutSpec::auto().h(30.0),
        );
        ui.add(
            ph,
            Label::new("Playlist").role(TextRole::Title),
            LayoutSpec::auto(),
        );
        ui.add(
            ph,
            Label::new("right-click for the clip menu - drag the ruler to move the playhead")
                .role(TextRole::Caption)
                .dim(),
            LayoutSpec::auto(),
        );
        let playlist = Self::build_playlist(ui, center, &state);
        ui.set_context_menu(
            playlist,
            vec![
                MenuItem::new(1, "Add clip here").shortcut("Ctrl+B"),
                MenuItem::new(2, "Split at playhead").shortcut("Ctrl+K"),
                MenuItem::new(3, "Duplicate").shortcut("Ctrl+D"),
                MenuItem::separator(),
                MenuItem::new(4, "Mute clip").checked(false),
                MenuItem::new(5, "Delete").shortcut("Del"),
                MenuItem::separator(),
                MenuItem::new(6, "Zoom to fit").disabled(),
            ],
        );

        // Mixer.
        let mixer = ui.add(
            mixer_split,
            Panel::column().surface(Surface::Panel),
            LayoutSpec::fill(),
        );
        let mh = ui.add(
            mixer,
            Panel::row()
                .padding(Insets::xy(10.0, 4.0))
                .gap(8.0)
                .align(Align::Center),
            LayoutSpec::auto().h(28.0),
        );
        ui.add(
            mh,
            icon_label(Icon::Mixer),
            LayoutSpec::auto().w(16.0).h(16.0),
        );
        ui.add(
            mh,
            Label::new("Mixer").role(TextRole::Title),
            LayoutSpec::auto(),
        );
        let mixer_scroll = ui.add(mixer, ScrollView::horizontal(), LayoutSpec::fill());
        let strips = ui.add(
            mixer_scroll,
            Panel::row().padding(Insets::xy(8.0, 4.0)).gap(6.0),
            LayoutSpec::auto(),
        );
        let mut meters = Vec::new();
        let mut volume = Vec::new();
        let mut pan = Vec::new();
        let mut mute = Vec::new();
        let mut solo = Vec::new();
        for ch in 0..CHANNELS {
            let strip = ui.add(
                strips,
                Panel::column()
                    .surface(Surface::Raised)
                    .bordered()
                    .radius(m.radius_md)
                    .padding(Insets::all(6.0))
                    .gap(5.0)
                    .align(Align::Center),
                LayoutSpec::auto().w(78.0),
            );
            let name = if ch == CHANNELS - 1 {
                "Master".to_string()
            } else {
                format!("Track {}", ch + 1)
            };
            ui.add(
                strip,
                Label::new(&name)
                    .role(TextRole::Label)
                    .align(HAlign::Center),
                LayoutSpec::auto().fill_w(1.0),
            );
            let p = ui.add(
                strip,
                Knob::new(-1.0, 1.0, 0.0)
                    .size(32.0)
                    .bipolar()
                    .default_value(0.0)
                    .color(CLIP_COLORS[ch % 6]),
                LayoutSpec::auto(),
            );
            ui.set_tooltip(p, "Pan");
            let faders = ui.add(
                strip,
                Panel::row().gap(6.0).justify(Justify::Center),
                LayoutSpec::fill(),
            );
            let v = ui.add(
                faders,
                Slider::vertical(0.0, 1.25, 0.8)
                    .default_value(0.8)
                    .color(CLIP_COLORS[ch % 6]),
                LayoutSpec::auto().w(24.0).fill_h(1.0),
            );
            let st = state.clone();
            let meter = ui.add(
                faders,
                DrawingSurface::new(move |c, r, th, _s, _t| {
                    let lvl = st.borrow().levels[ch];
                    paint_meter(c, r, th, lvl);
                }),
                LayoutSpec::auto()
                    .w(10.0)
                    .fill_h(1.0)
                    .margin(Insets::new(0.0, 6.0, 0.0, 6.0)),
            );
            let btns = ui.add(strip, Panel::row().gap(4.0), LayoutSpec::auto());
            let mb = ui.add(
                btns,
                Button::new("M").toggle(false),
                LayoutSpec::auto().w(28.0).h(22.0),
            );
            let sb = ui.add(
                btns,
                Button::new("S").toggle(false),
                LayoutSpec::auto().w(28.0).h(22.0),
            );
            ui.set_tooltip(mb, "Mute");
            ui.set_tooltip(sb, "Solo");
            ui.add(
                strip,
                Label::new(&db_text(0.8))
                    .role(TextRole::Caption)
                    .dim()
                    .align(HAlign::Center),
                LayoutSpec::auto().fill_w(1.0),
            );
            meters.push(meter);
            volume.push(v);
            pan.push(p);
            mute.push(mb);
            solo.push(sb);
        }

        // ---- status bar --------------------------------------------------------------------------------------------
        let sbar = ui.add(
            app,
            Panel::row()
                .surface(Surface::Panel)
                .padding(Insets::xy(10.0, 0.0))
                .gap(12.0)
                .align(Align::Center),
            LayoutSpec::auto().h(24.0),
        );
        let status = ui.add(
            sbar,
            Label::new("Ready").role(TextRole::Label).dim(),
            LayoutSpec::auto().fill_w(1.0),
        );
        let theme_label = ui.add(
            sbar,
            Label::new("Theme: Studio").role(TextRole::Caption).dim(),
            LayoutSpec::auto(),
        );
        let size_label = ui.add(
            sbar,
            Label::new("").role(TextRole::Caption).dim(),
            LayoutSpec::auto(),
        );

        let ids = DemoIds {
            root_panel: app,
            play,
            stop,
            record,
            looping,
            time_label,
            bpm,
            snap,
            metronome,
            mode_tabs,
            master,
            search,
            browser_scroll,
            playlist,
            meters,
            volume,
            pan,
            mute,
            solo,
            status,
            size_label,
            theme_label,
            main_split,
            mixer_split,
            browser_items,
            mixer_scroll,
        };
        Demo {
            ids,
            state,
            status_text: "Ready".into(),
            last_time_text: String::new(),
        }
    }

    fn build_playlist(ui: &mut Ui, parent: WidgetId, state: &Rc<RefCell<DemoState>>) -> WidgetId {
        let st_paint = state.clone();
        let st_event = state.clone();
        let mut dragging = false;
        let surface = DrawingSurface::new(move |c, r, th, _s, _t| {
            paint_playlist(c, r, th, &st_paint.borrow())
        })
        .on_event(move |cx, e| {
            let r = cx.rect;
            let mut s = st_event.borrow_mut();
            match e {
                WidgetEvent::MouseDown {
                    pos,
                    button: yamaar_ui::MouseButton::Left,
                    ..
                } => {
                    if pos.y < r.y + RULER_H {
                        // Drag on the ruler moves the playhead.
                        dragging = true;
                        s.playhead_beats =
                            ((pos.x - r.x) / s.zoom_px_per_beat).clamp(0.0, LOOP_BEATS);
                        cx.capture_mouse();
                        cx.repaint();
                        return true;
                    }
                    let beat = (pos.x - r.x) / s.zoom_px_per_beat;
                    let lane = ((pos.y - r.y - RULER_H) / LANE_H).floor() as i64;
                    s.selected_clip = CLIPS
                        .iter()
                        .position(|c| c.0 as i64 == lane && beat >= c.1 && beat < c.1 + c.2);
                    cx.repaint();
                    true
                }
                WidgetEvent::MouseMove { pos } if dragging => {
                    s.playhead_beats = ((pos.x - r.x) / s.zoom_px_per_beat).clamp(0.0, LOOP_BEATS);
                    cx.repaint();
                    true
                }
                WidgetEvent::MouseUp { .. } if dragging => {
                    dragging = false;
                    cx.release_mouse();
                    true
                }
                WidgetEvent::KeyDown {
                    key: Key::Space, ..
                } => false,
                _ => false,
            }
        })
        .focusable(true);
        ui.add(parent, surface, LayoutSpec::fill())
    }

    // ---- behaviour ---------------------------------------------------------------------------------------------

    fn set_status(&mut self, ui: &mut Ui, text: String) {
        if self.status_text != text {
            ui.set_label_text(self.ids.status, &text);
            self.status_text = text;
        }
    }

    /// React to the actions the UI produced since the last call.
    pub fn process_actions(&mut self, ui: &mut Ui, actions: &[Action]) {
        for a in actions {
            let id = a.widget;
            match &a.kind {
                ActionKind::Toggled(on) if id == self.ids.play => {
                    self.state.borrow_mut().playing = *on;
                    let t = if *on { "Playing" } else { "Paused" };
                    self.set_status(ui, t.to_string());
                    if let Some(b) = ui.get_mut::<Button>(id) {
                        let _ = b;
                    }
                }
                ActionKind::Clicked if id == self.ids.stop => {
                    {
                        let mut s = self.state.borrow_mut();
                        s.playing = false;
                        s.playhead_beats = 0.0;
                    }
                    if let Some(b) = ui.get_mut::<Button>(self.ids.play) {
                        b.set_on(false);
                    }
                    self.set_status(ui, "Stopped".into());
                }
                ActionKind::Toggled(on) if id == self.ids.record => {
                    self.state.borrow_mut().recording = *on;
                    self.set_status(
                        ui,
                        if *on {
                            "Record armed".into()
                        } else {
                            "Record off".into()
                        },
                    );
                }
                ActionKind::Toggled(on) if id == self.ids.looping => {
                    self.state.borrow_mut().looping = *on;
                    self.set_status(
                        ui,
                        if *on {
                            "Loop on".into()
                        } else {
                            "Loop off".into()
                        },
                    );
                }
                ActionKind::Toggled(on) if id == self.ids.metronome => {
                    self.set_status(
                        ui,
                        if *on {
                            "Metronome on".into()
                        } else {
                            "Metronome off".into()
                        },
                    );
                }
                ActionKind::TabSelected(i) if id == self.ids.mode_tabs => {
                    self.state.borrow_mut().mode = *i;
                    let theme = if *i == 0 {
                        Theme::studio()
                    } else {
                        Theme::violet()
                    };
                    ui.set_label_text(self.ids.theme_label, &format!("Theme: {}", theme.name));
                    // Re-colour the accent-coloured labels created from the old theme.
                    let acc = theme.colors.accent;
                    ui.set_theme(theme);
                    if let Some(lab) = ui.get_mut::<Label>(self.ids.time_label) {
                        *lab = Label::new(lab.text()).role(TextRole::Value).color(acc);
                    }
                    self.set_status(
                        ui,
                        format!(
                            "Switched to {}",
                            if *i == 0 {
                                "Teal theme"
                            } else {
                                "Violet theme"
                            }
                        ),
                    );
                }
                ActionKind::TextSubmitted if id == self.ids.bpm => {
                    let txt = ui
                        .get::<TextInput>(id)
                        .map(|t| t.text().to_string())
                        .unwrap_or_default();
                    match txt.parse::<f32>() {
                        Ok(v) if (20.0..=999.0).contains(&v) => {
                            self.state.borrow_mut().bpm = v;
                            self.set_status(ui, format!("Tempo set to {v:.2} BPM"));
                        }
                        _ => {
                            let old = self.state.borrow().bpm;
                            if let Some(t) = ui.get_mut::<TextInput>(id) {
                                t.set_text(&format!("{old:.2}"));
                            }
                            self.set_status(ui, "Tempo must be 20-999".into());
                        }
                    }
                }
                ActionKind::Selected(i) if id == self.ids.snap => {
                    let name = ui
                        .get::<Dropdown>(id)
                        .map(|d| d.selected_text().to_string())
                        .unwrap_or_default();
                    self.set_status(ui, format!("{name} (item {})", i + 1));
                }
                ActionKind::MenuItem(item) if id == self.ids.playlist => {
                    let names = [
                        "",
                        "Add clip",
                        "Split at playhead",
                        "Duplicate",
                        "Mute clip",
                        "Delete",
                        "Zoom to fit",
                    ];
                    self.set_status(
                        ui,
                        format!(
                            "Playlist menu: {}",
                            names.get(*item as usize).copied().unwrap_or("?")
                        ),
                    );
                }
                ActionKind::ValueChanged(v) => {
                    if let Some(ch) = self.ids.volume.iter().position(|&w| w == id) {
                        self.set_status(ui, format!("Track {} volume {}", ch + 1, db_text(*v)));
                    } else if let Some(ch) = self.ids.pan.iter().position(|&w| w == id) {
                        self.set_status(ui, format!("Track {} pan {:+.0}%", ch + 1, v * 100.0));
                    } else if id == self.ids.master {
                        self.set_status(ui, format!("Master {}", db_text(*v)));
                    }
                }
                ActionKind::Toggled(on) => {
                    if let Some(ch) = self.ids.mute.iter().position(|&w| w == id) {
                        self.set_status(
                            ui,
                            format!("Track {} mute {}", ch + 1, if *on { "on" } else { "off" }),
                        );
                    } else if let Some(ch) = self.ids.solo.iter().position(|&w| w == id) {
                        self.set_status(
                            ui,
                            format!("Track {} solo {}", ch + 1, if *on { "on" } else { "off" }),
                        );
                    }
                }
                ActionKind::SplitChanged(_) => {}
                _ => {}
            }
        }
    }

    pub fn is_animating(&self) -> bool {
        self.state.borrow().playing
    }

    /// Advance the demo (`dt` seconds): playhead, meters, time read-out. Marks only the affected widgets for repaint.
    pub fn tick(&mut self, ui: &mut Ui, now_s: f32, dt: f32) {
        let (playing, bpm, ph) = {
            let s = self.state.borrow();
            (s.playing, s.bpm, s.playhead_beats)
        };
        if playing {
            let mut s = self.state.borrow_mut();
            s.playhead_beats += dt * bpm / 60.0;
            if s.playhead_beats >= LOOP_BEATS {
                s.playhead_beats = if s.looping { 0.0 } else { LOOP_BEATS };
            }
            for ch in 0..CHANNELS {
                let phase = now_s * (2.0 + ch as f32 * 0.37) + ch as f32;
                let target = (0.45
                    + 0.35 * phase.sin() * (now_s * 1.3 + ch as f32).cos().abs()
                    + 0.1 * (phase * 3.1).sin())
                .clamp(0.0, 1.0);
                // Fast attack, slow release.
                s.levels[ch] = if target > s.levels[ch] {
                    target
                } else {
                    s.levels[ch] * 0.9 + target * 0.1
                };
            }
            drop(s);
            ui.request_repaint(self.ids.playlist);
            for &m in &self.ids.meters {
                ui.request_repaint(m);
            }
        } else {
            let mut changed = false;
            {
                let mut s = self.state.borrow_mut();
                for l in s.levels.iter_mut() {
                    if *l > 0.002 {
                        *l *= 0.8;
                        changed = true;
                    } else if *l != 0.0 {
                        *l = 0.0;
                        changed = true;
                    }
                }
            }
            if changed {
                for &m in &self.ids.meters {
                    ui.request_repaint(m);
                }
            }
        }
        let text = fmt_time(self.state.borrow().playhead_beats, bpm);
        if text != self.last_time_text {
            ui.set_label_text(self.ids.time_label, &text);
            self.last_time_text = text;
        }
        let _ = ph;
    }

    /// Refresh the size read-out in the status bar.
    pub fn update_size_label(&mut self, ui: &mut Ui) {
        let sz = ui.size();
        let t = format!("{:.0} x {:.0} px @ {:.2}x", sz.w, sz.h, ui.scale());
        ui.set_label_text(self.ids.size_label, &t);
    }
}

fn icon_label(icon: Icon) -> IconView {
    IconView(icon)
}

/// A tiny non-interactive icon widget used by the demo.
pub struct IconView(Icon);
impl Widget for IconView {
    fn preferred_size(&self, _t: &Theme) -> yamaar_gfx::Size {
        yamaar_gfx::Size::new(16.0, 16.0)
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        self.0.draw(cx.canvas, r, cx.theme.colors.text_secondary);
    }
    yamaar_ui::widget_any!();
}

fn paint_meter(c: &mut Canvas, r: Rect, th: &Theme, level: f32) {
    c.fill_rounded_rect(r, 2.0, th.colors.inset);
    c.stroke_rounded_rect(r, 2.0, 1.0, th.colors.border);
    let inner = r.deflate(Insets::all(1.5));
    let h = inner.h * level.clamp(0.0, 1.0);
    if h > 0.5 {
        let bar = Rect::new(inner.x, inner.bottom() - h, inner.w, h);
        c.save();
        c.clip_rect(bar);
        // Green → amber → red from bottom to top.
        let g = Rect::new(inner.x, inner.y + inner.h * 0.4, inner.w, inner.h * 0.6);
        let y = Rect::new(inner.x, inner.y + inner.h * 0.15, inner.w, inner.h * 0.25);
        let rd = Rect::new(inner.x, inner.y, inner.w, inner.h * 0.15);
        c.fill_rect(g, th.colors.success);
        c.fill_rect(y, th.colors.warning);
        c.fill_rect(rd, th.colors.danger);
        c.restore();
    }
}

fn paint_playlist(c: &mut Canvas, r: Rect, th: &Theme, s: &DemoState) {
    let col = &th.colors;
    c.fill_rect(r, col.inset);
    let ppb = s.zoom_px_per_beat;
    // Lanes.
    for lane in 0..LANES {
        let y = r.y + RULER_H + lane as f32 * LANE_H;
        c.fill_rect(
            Rect::new(r.x, y, r.w, LANE_H),
            if lane % 2 == 0 {
                col.panel.with_alpha(110)
            } else {
                col.panel.with_alpha(40)
            },
        );
        c.hline(r.x, r.right(), y + LANE_H - 1.0, col.border);
    }
    // Grid.
    let beats = (r.w / ppb).ceil() as i32 + 1;
    for b in 0..=beats {
        let x = r.x + b as f32 * ppb;
        let major = b % 4 == 0;
        c.vline(
            x,
            r.y + RULER_H,
            r.bottom(),
            if major {
                col.grid_major
            } else {
                col.grid_minor
            },
        );
    }
    // Clips.
    for (i, &(lane, start, len, name, ci)) in CLIPS.iter().enumerate() {
        let cr = Rect::new(
            r.x + start * ppb + 1.0,
            r.y + RULER_H + lane as f32 * LANE_H + 3.0,
            len * ppb - 2.0,
            LANE_H - 7.0,
        );
        if !c.is_visible(cr) {
            continue;
        }
        let base = CLIP_COLORS[ci];
        c.fill_rounded_rect_gradient(
            cr,
            4.0,
            base.with_alpha(235).lighten(0.05),
            base.with_alpha(235).darken(0.18),
        );
        let sel = s.selected_clip == Some(i);
        c.stroke_rounded_rect(
            cr,
            4.0,
            if sel { 2.0 } else { 1.0 },
            if sel { Color::WHITE } else { base.darken(0.4) },
        );
        c.draw_text_in(
            Rect::new(cr.x + 6.0, cr.y, cr.w - 8.0, 16.0),
            name,
            11.0,
            Weight::Bold,
            col.text_on_accent,
            HAlign::Left,
        );
        // Tiny pseudo-waveform.
        let mid = cr.y + cr.h * 0.62;
        let mut x = cr.x + 5.0;
        let mut k = (i * 7 + 3) as f32;
        while x < cr.right() - 5.0 {
            k = (k * 1.7 + 1.3).fract() * 9.0 + (x * 0.05).sin().abs();
            let amp = (2.0 + (k % 7.0) * 1.7).min(cr.h * 0.3);
            c.vline(x, mid - amp, mid + amp, col.text_on_accent.with_alpha(150));
            x += 3.0;
        }
    }
    // Ruler.
    c.fill_rect(Rect::new(r.x, r.y, r.w, RULER_H), col.raised);
    c.hline(r.x, r.right(), r.y + RULER_H - 1.0, col.border_strong);
    let bars = (beats / 4) + 1;
    for bar in 0..bars {
        let x = r.x + bar as f32 * 4.0 * ppb;
        c.vline(x, r.y + 6.0, r.y + RULER_H - 1.0, col.border_strong);
        let mut buf = [0u8; 12];
        c.draw_text(
            small_int(&mut buf, bar as u32 + 1),
            x + 4.0,
            r.y + 4.0,
            th.typography.label,
            Weight::Regular,
            col.text_secondary,
        );
    }
    // Loop region.
    if s.looping {
        let lr = Rect::new(r.x, r.y + RULER_H - 5.0, LOOP_BEATS * ppb, 4.0);
        c.fill_rect(lr, col.accent_dim);
    }
    // Playhead.
    let px = r.x + s.playhead_beats * ppb;
    c.vline(px, r.y + 2.0, r.bottom(), col.accent);
    c.fill_polygon(
        &[
            (px - 5.0, r.y + 2.0),
            (px + 6.0, r.y + 2.0),
            (px + 0.5, r.y + 12.0),
        ],
        col.accent,
    );
    let _ = Point::new(0.0, 0.0);
}
