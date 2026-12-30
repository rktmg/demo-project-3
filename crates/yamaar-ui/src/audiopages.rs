//! The Audio Editor's inspector pages (original `AudioEditorView` pages: Selection, Processing, Fades, Tempo, Markers,
//! Info). One layout function serves both the painter and the input, so a control is always where it is drawn.
//! Values are changed with sliders / buttons or by typing a number into the field (`audio_edit.rs`, `audio_field_text`).

use crate::audioeditor::{
    time_text, AudioEditorState, Gesture, GestureKind, INSPECTOR_TABS_H, INSPECTOR_W, TOOLBAR_H,
};
use crate::controls::draw_text_button;
use crate::glyphs::point_hovers;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Point, Rect};

pub const PAGE_PAD: f32 = 8.0;
pub const ROW_H: f32 = 24.0;
pub const ROW_GAP: f32 = 6.0;
pub const NORMALIZE_TARGET_DB: f64 = -0.3;
pub const MIN_GAIN_DB: f64 = -60.0;
pub const MAX_GAIN_DB: f64 = 24.0;
pub const MIN_SOURCE_BPM: f64 = 20.0;
pub const MAX_SOURCE_BPM: f64 = 300.0;
const TRACK_X0: f32 = 62.0;
const TRACK_X1: f32 = 179.0;

/// The controls of the inspector pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctl {
    GainSlider,
    PitchSlider,
    Normalize,
    Reverse,
    /// ME-4 opt-in: anti-aliased pitch shifting for this clip.
    HqPitch,
    FadeInLen,
    FadeOutLen,
    FadeInCurve,
    FadeOutCurve,
    BpmMinus,
    BpmPlus,
    Detect,
    Sync,
    Downbeat,
    /// Move the clip so its downbeat is on the nearest bar line / Arrangement Snap line.
    AlignBar,
    AlignGrid,
    /// The source BPM value box (type a tempo).
    BpmField,
    MarkerPrev,
    MarkerNext,
    MarkerAdd,
    MarkerRemove,
    MarkerSnap,
}

impl Ctl {
    pub fn is_slider(self) -> bool {
        matches!(
            self,
            Ctl::GainSlider
                | Ctl::PitchSlider
                | Ctl::FadeInLen
                | Ctl::FadeOutLen
                | Ctl::FadeInCurve
                | Ctl::FadeOutCurve
        )
    }
}

fn row_y(i: usize) -> f32 {
    TOOLBAR_H + INSPECTOR_TABS_H + PAGE_PAD + i as f32 * (ROW_H + ROW_GAP)
}

fn halves(w: f32, i: usize) -> (Rect, Rect) {
    let ix = w - INSPECTOR_W;
    let half = ((INSPECTOR_W - 2.0 * PAGE_PAD) - ROW_GAP) / 2.0;
    (
        Rect::new(ix + PAGE_PAD, row_y(i), half, ROW_H),
        Rect::new(ix + PAGE_PAD + half + ROW_GAP, row_y(i), half, ROW_H),
    )
}

fn thirds(w: f32, i: usize) -> [Rect; 3] {
    let ix = w - INSPECTOR_W;
    let tw = ((INSPECTOR_W - 2.0 * PAGE_PAD) - 2.0 * ROW_GAP) / 3.0;
    let x = |k: f32| ix + PAGE_PAD + k * (tw + ROW_GAP);
    [
        Rect::new(x(0.0), row_y(i), tw, ROW_H),
        Rect::new(x(1.0), row_y(i), tw, ROW_H),
        Rect::new(x(2.0), row_y(i), tw, ROW_H),
    ]
}

/// The slider track of row `i` (zone-local).
fn track(w: f32, i: usize) -> Rect {
    let ix = w - INSPECTOR_W;
    Rect::new(ix + TRACK_X0, row_y(i), TRACK_X1 - TRACK_X0, ROW_H)
}

/// Zone-local rectangles of the controls of inspector page `page` (zone `w` wide).
pub fn controls(page: usize, w: f32) -> Vec<(Ctl, Rect)> {
    match page {
        1 => {
            let (a, b) = halves(w, 2);
            vec![
                (Ctl::GainSlider, track(w, 0)),
                (Ctl::PitchSlider, track(w, 1)),
                (Ctl::Normalize, a),
                (Ctl::Reverse, b),
                (Ctl::HqPitch, halves(w, 3).0),
            ]
        }
        2 => vec![
            (Ctl::FadeInLen, track(w, 0)),
            (Ctl::FadeOutLen, track(w, 1)),
            (Ctl::FadeInCurve, track(w, 2)),
            (Ctl::FadeOutCurve, track(w, 3)),
        ],
        3 => {
            let ix = w - INSPECTOR_W;
            let (d, s) = halves(w, 1);
            let t3 = thirds(w, 2);
            vec![
                (
                    Ctl::BpmMinus,
                    Rect::new(ix + PAGE_PAD + 70.0, row_y(0), 28.0, ROW_H),
                ),
                (
                    Ctl::BpmPlus,
                    Rect::new(ix + INSPECTOR_W - PAGE_PAD - 28.0, row_y(0), 28.0, ROW_H),
                ),
                (Ctl::Detect, d),
                (Ctl::Sync, s),
                (Ctl::Downbeat, t3[0]),
                (Ctl::AlignBar, t3[1]),
                (Ctl::AlignGrid, t3[2]),
            ]
        }
        4 => {
            let ix = w - INSPECTOR_W;
            let t = thirds(w, 1);
            vec![
                (
                    Ctl::MarkerPrev,
                    Rect::new(ix + PAGE_PAD, row_y(0), 28.0, ROW_H),
                ),
                (
                    Ctl::MarkerNext,
                    Rect::new(ix + INSPECTOR_W - PAGE_PAD - 28.0, row_y(0), 28.0, ROW_H),
                ),
                (Ctl::MarkerAdd, t[0]),
                (Ctl::MarkerRemove, t[1]),
                (Ctl::MarkerSnap, t[2]),
            ]
        }
        _ => Vec::new(),
    }
}

/// The value box of a slider row or the BPM box (zone-local): click to type a value.
pub fn value_box(ctl: Ctl, w: f32) -> Option<Rect> {
    let ix = w - INSPECTOR_W;
    let row = |i: usize| row_y(i);
    let y = match ctl {
        Ctl::GainSlider | Ctl::FadeInLen => row(0),
        Ctl::PitchSlider | Ctl::FadeOutLen => row(1),
        Ctl::FadeInCurve => row(2),
        Ctl::FadeOutCurve => row(3),
        Ctl::BpmField => {
            return Some(Rect::new(
                ix + PAGE_PAD + 100.0,
                row(0),
                INSPECTOR_W - 2.0 * PAGE_PAD - 100.0 - 32.0,
                ROW_H,
            ));
        }
        _ => return None,
    };
    Some(Rect::new(
        ix + INSPECTOR_W - PAGE_PAD - 52.0,
        y + 2.0,
        52.0,
        20.0,
    ))
}

/// The slider control whose value box lies on page `page` (for hit tests).
pub fn field_ctls(page: usize) -> &'static [Ctl] {
    match page {
        1 => &[Ctl::GainSlider, Ctl::PitchSlider],
        2 => &[
            Ctl::FadeInLen,
            Ctl::FadeOutLen,
            Ctl::FadeInCurve,
            Ctl::FadeOutCurve,
        ],
        3 => &[Ctl::BpmField],
        _ => &[],
    }
}

/// Clamp a typed number to the control's range; `None` when the text is not a number.
pub fn parse_value(ctl: Ctl, text: &str, st: &AudioEditorState) -> Option<f64> {
    let t = text
        .trim()
        .trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
    let v: f64 = t.trim().parse().ok().filter(|v: &f64| v.is_finite())?;
    Some(match ctl {
        Ctl::BpmField => v.clamp(MIN_SOURCE_BPM, MAX_SOURCE_BPM),
        _ => {
            let (lo, hi) = slider_range(ctl, st);
            v.clamp(lo, hi)
        }
    })
}

/// Range and current value of a slider control.
pub fn slider_range(ctl: Ctl, st: &AudioEditorState) -> (f64, f64) {
    let len = st
        .edit
        .as_ref()
        .map_or(0.0, |e| e.output_length(st.bpm))
        .max(0.0);
    match ctl {
        Ctl::GainSlider => (MIN_GAIN_DB, MAX_GAIN_DB),
        Ctl::PitchSlider => (-24.0, 24.0),
        Ctl::FadeInLen | Ctl::FadeOutLen => (0.0, len),
        _ => (-1.0, 1.0),
    }
}

/// The stored value of a slider control.
pub fn slider_stored(ctl: Ctl, st: &AudioEditorState) -> f64 {
    let Some(e) = st.edit.as_ref() else {
        return 0.0;
    };
    match ctl {
        Ctl::GainSlider => e.gain_db,
        Ctl::PitchSlider => e.pitch,
        Ctl::FadeInLen => e.fade_in,
        Ctl::FadeOutLen => e.fade_out,
        Ctl::FadeInCurve => e.fade_in_curve,
        Ctl::FadeOutCurve => e.fade_out_curve,
        _ => 0.0,
    }
}

/// The value shown: the one being dragged, else the stored one.
pub fn slider_value(ctl: Ctl, st: &AudioEditorState) -> f64 {
    match st.gesture {
        Some(Gesture {
            kind: GestureKind::Slider(c),
            value,
        }) if c == ctl => value,
        Some(Gesture {
            kind: GestureKind::FadeIn,
            value,
        }) if ctl == Ctl::FadeInLen => value,
        Some(Gesture {
            kind: GestureKind::FadeOut,
            value,
        }) if ctl == Ctl::FadeOutLen => value,
        _ => slider_stored(ctl, st),
    }
}

/// Slider value for pointer x (zone-local) on the track `r`; steps of 0.1 (gain, pitch), 0.01 (curves), 1 ms (fades).
pub fn slider_from_x(ctl: Ctl, st: &AudioEditorState, r: Rect, x: f32) -> f64 {
    let (lo, hi) = slider_range(ctl, st);
    let f = f64::from(((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0));
    let step = match ctl {
        Ctl::GainSlider | Ctl::PitchSlider => 0.1,
        Ctl::FadeInLen | Ctl::FadeOutLen => 0.001,
        _ => 0.01,
    };
    let v = lo + (hi - lo) * f;
    ((v / step).round() * step).clamp(lo, hi)
}

fn value_text(ctl: Ctl, v: f64) -> String {
    match ctl {
        Ctl::GainSlider => format!("{v:.1} dB"),
        Ctl::PitchSlider => format!("{v:.1} st"),
        Ctl::FadeInLen | Ctl::FadeOutLen => format!("{v:.3} s"),
        _ => format!("{v:.2}"),
    }
}

fn caption(ctl: Ctl) -> &'static str {
    match ctl {
        Ctl::GainSlider => "Gain",
        Ctl::PitchSlider => "Pitch",
        Ctl::FadeInLen => "In",
        Ctl::FadeOutLen => "Out",
        Ctl::FadeInCurve => "In curve",
        Ctl::FadeOutCurve => "Out curve",
        _ => "",
    }
}

fn text_row(c: &mut Canvas, p: &Palette, f: &UiFonts, y: f32, w: f32, cap: &str, val: &str) {
    draw_text(
        c,
        &f.regular,
        cap,
        Rect::new(PAGE_PAD + 6.0, y, 70.0, ROW_H),
        12.0,
        Justify::Left,
        p.text_dim,
    );
    draw_text(
        c,
        &f.regular,
        val,
        Rect::new(PAGE_PAD + 80.0, y, w - PAGE_PAD * 2.0 - 80.0, ROW_H),
        12.0,
        Justify::Left,
        p.text,
    );
}

fn slider_row(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    ctl: Ctl,
    r: Rect,
    st: &AudioEditorState,
    en: bool,
) {
    let (lo, hi) = slider_range(ctl, st);
    let v = slider_value(ctl, st);
    let ly = r.y - TOOLBAR_H; // row top, inspector-local
    draw_text(
        c,
        &f.regular,
        caption(ctl),
        Rect::new(PAGE_PAD + 6.0, ly, 54.0, ROW_H),
        11.5,
        Justify::Left,
        p.text_dim,
    );
    let cy = ly + ROW_H * 0.5;
    let (tx0, tx1) = (TRACK_X0, TRACK_X1);
    c.fill_rounded_rect(
        Rect::new(tx0, cy - 3.0, tx1 - tx0, 6.0),
        radius::SMALL,
        p.border,
    );
    let f01 = if hi > lo {
        ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    c.fill_circle(
        Point::new(tx0 + (tx1 - tx0) * f01, cy),
        6.0,
        if en { p.accent } else { p.text_dim },
    );
    let fb = Rect::new(INSPECTOR_W - PAGE_PAD - 52.0, ly + 2.0, 52.0, 20.0);
    c.fill_rect(fb, p.panel_sunken.brighter(0.02));
    for e in [
        Rect::new(fb.x, fb.y, fb.w, 1.0),
        Rect::new(fb.x, fb.y + fb.h - 1.0, fb.w, 1.0),
        Rect::new(fb.x, fb.y, 1.0, fb.h),
        Rect::new(fb.x + fb.w - 1.0, fb.y, 1.0, fb.h),
    ] {
        c.fill_rect(e, p.border);
    }
    draw_text(
        c,
        &f.regular,
        &value_text(ctl, v),
        fb,
        11.5,
        Justify::Centre,
        p.text_dim,
    );
}

/// The status line of the Tempo page.
pub fn tempo_status(st: &AudioEditorState) -> String {
    let Some(e) = st.edit.as_ref() else {
        return String::new();
    };
    if e.source_bpm <= 0.0 {
        "Detect or type the source tempo first.".into()
    } else if e.tempo_sync {
        format!(
            "Follows {:.2} BPM: speed x{:.3}, pitch kept",
            st.bpm,
            st.bpm / e.source_bpm
        )
    } else {
        format!("Plays at its own {:.2} BPM", e.source_bpm)
    }
}

/// "44.1 kHz  Stereo".
pub fn format_text(sample_rate: u32, channels: usize) -> String {
    let mut s = String::new();
    if sample_rate > 0 {
        s += &format!("{:.1} kHz  ", f64::from(sample_rate) / 1000.0);
    }
    s += &match channels {
        1 => "Mono".to_string(),
        2 => "Stereo".to_string(),
        0 => String::new(),
        n => format!("{n} ch"),
    };
    s
}

/// Page content for `page` (inspector-local coordinates: origin = the inspector's top-left below nothing; `w` = zone width).
/// `hover_pos` is in the same inspector-local space (see `audioeditor::draw_inspector`'s own conversion).
#[allow(clippy::too_many_arguments)]
pub fn draw_page(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    page: usize,
    st: &AudioEditorState,
    hover_pos: Option<(f32, f32)>,
) {
    let ix = w - INSPECTOR_W;
    let ready = st.edit.is_some() && st.wave.is_some();
    let e = st.edit.clone().unwrap_or_default();
    let top = INSPECTOR_TABS_H; // inspector-local y of the first row's slot, see row()
    let row = |i: usize| top + PAGE_PAD + i as f32 * (ROW_H + ROW_GAP);
    let (a, b) = (
        st.sel.map_or(0.0, |s| s.0.min(s.1)),
        st.sel.map_or(0.0, |s| s.0.max(s.1)),
    );
    match page {
        0 => {
            for (i, (cap, v)) in [
                ("Start", time_text(a)),
                ("End", time_text(b)),
                ("Length", time_text(b - a)),
            ]
            .iter()
            .enumerate()
            {
                text_row(
                    c,
                    p,
                    f,
                    row(i),
                    INSPECTOR_W,
                    cap,
                    if ready { v } else { "" },
                );
            }
        }
        1 | 2 => {
            for (ctl, r) in controls(page, w) {
                if ctl.is_slider() {
                    slider_row(c, p, f, ctl, r, st, ready);
                } else {
                    let on = match ctl {
                        Ctl::Reverse => e.reverse,
                        Ctl::HqPitch => e.hq_pitch,
                        _ => false,
                    };
                    let (_, l) = ctl_label(ctl, st);
                    let br = Rect::new(r.x - ix, r.y - TOOLBAR_H, r.w, ROW_H);
                    draw_text_button(
                        c,
                        p,
                        f,
                        br,
                        l,
                        on,
                        p.accent,
                        point_hovers(hover_pos, br, ready),
                        false,
                        ready,
                    );
                }
            }
        }
        3 => {
            draw_text(
                c,
                &f.regular,
                "Source BPM",
                Rect::new(PAGE_PAD + 6.0, row(0), 64.0, ROW_H),
                11.0,
                Justify::Left,
                p.text_dim,
            );
            let bpm = if e.source_bpm > 0.0 {
                format!("{:.2}", e.source_bpm)
            } else {
                "-".to_string()
            };
            let bpm_rect = Rect::new(
                PAGE_PAD + 100.0,
                row(0),
                INSPECTOR_W - 2.0 * PAGE_PAD - 100.0 - 32.0,
                ROW_H,
            );
            match st.field.as_ref().filter(|e| e.ctl == Ctl::BpmField) {
                Some(e) => {
                    c.stroke_rounded_rect(bpm_rect.inflate(-1.0), radius::TINY, 1.0, p.accent);
                    draw_text(
                        c,
                        &f.regular,
                        &format!("{}|", e.text),
                        bpm_rect,
                        12.5,
                        Justify::Centre,
                        p.text,
                    );
                }
                None => draw_text(c, &f.regular, &bpm, bpm_rect, 12.5, Justify::Centre, p.text),
            }
            for (ctl, r) in controls(3, w) {
                let (_, l) = ctl_label(ctl, st);
                let y = r.y - TOOLBAR_H;
                let on = (ctl == Ctl::Sync && e.tempo_sync) || (ctl == Ctl::Detect && st.detecting);
                let en = ready
                    && !(ctl == Ctl::Detect && st.detecting)
                    && !(matches!(ctl, Ctl::AlignBar | Ctl::AlignGrid) && e.source_bpm <= 0.0);
                let br = Rect::new(r.x - ix, y, r.w, ROW_H);
                draw_text_button(
                    c,
                    p,
                    f,
                    br,
                    l,
                    on,
                    p.accent,
                    point_hovers(hover_pos, br, en),
                    false,
                    en,
                );
            }
            draw_text(
                c,
                &f.regular,
                &tempo_status(st),
                Rect::new(
                    PAGE_PAD + 6.0,
                    row(3),
                    INSPECTOR_W - 2.0 * PAGE_PAD - 6.0,
                    ROW_H,
                ),
                11.0,
                Justify::Left,
                p.text_dim,
            );
        }
        4 => {
            let n = e.warp_markers.len();
            let sel = st.marker.filter(|&m| m < n);
            let count = if n == 0 {
                "No warp markers".to_string()
            } else if let Some(m) = sel {
                format!("Marker {} of {n}", m + 1)
            } else {
                format!("{n} {}", if n == 1 { "marker" } else { "markers" })
            };
            draw_text(
                c,
                &f.regular,
                &count,
                Rect::new(
                    PAGE_PAD + 30.0,
                    row(0),
                    INSPECTOR_W - 2.0 * PAGE_PAD - 60.0,
                    ROW_H,
                ),
                12.0,
                Justify::Centre,
                p.text,
            );
            for (ctl, r) in controls(4, w) {
                let (_, l) = ctl_label(ctl, st);
                let y = r.y - TOOLBAR_H;
                let en = ready
                    && match ctl {
                        Ctl::MarkerPrev | Ctl::MarkerNext => n > 0,
                        Ctl::MarkerRemove => sel.is_some(),
                        Ctl::MarkerSnap => n > 0,
                        _ => true,
                    };
                let br = Rect::new(r.x - ix, y, r.w, ROW_H);
                draw_text_button(
                    c,
                    p,
                    f,
                    br,
                    l,
                    false,
                    p.accent,
                    point_hovers(hover_pos, br, en),
                    false,
                    en,
                );
            }
            let detail = if let Some(m) = sel {
                let (s, bt) = e.warp_markers[m];
                format!(
                    "Beat {:.2}   {}",
                    bt + 1.0,
                    time_text(e.output_at(s, st.bpm))
                )
            } else if n > 0 {
                "Choose one with the arrows or its handle.".into()
            } else {
                "+ Marker adds one at the cursor.".into()
            };
            text_row(c, p, f, row(2), INSPECTOR_W, "", &detail);
            let hint = if e.warp_active() {
                "Drag a handle at the bottom to move its beat (Alt: free)."
            } else {
                "Markers move beats while Tempo Sync is on."
            };
            draw_text(
                c,
                &f.regular,
                hint,
                Rect::new(
                    PAGE_PAD + 6.0,
                    row(3),
                    INSPECTOR_W - 2.0 * PAGE_PAD - 6.0,
                    ROW_H,
                ),
                10.5,
                Justify::Left,
                p.text_dim,
            );
        }
        _ => {
            if let Some(fw) = st.wave.as_ref().filter(|_| ready) {
                let len = e.output_length(st.bpm);
                let bars = len * st.bpm / 60.0 / st.sig.max(1) as f64;
                let peak = if fw.peak > 1.0e-9 {
                    format!("{:.1} dBFS", 20.0 * f64::from(fw.peak).log10())
                } else {
                    "-inf dBFS".into()
                };
                for (i, (cap, v)) in [
                    ("File", fw.name.clone()),
                    ("Format", format_text(fw.sample_rate, fw.channels)),
                    ("Length", format!("{}  ({bars:.2} bars)", time_text(len))),
                    ("Peak", peak),
                ]
                .iter()
                .enumerate()
                {
                    text_row(c, p, f, row(i), INSPECTOR_W, cap, v);
                }
            }
        }
    }
}

/// (is-toggle, label) of a button control.
pub fn ctl_label(ctl: Ctl, st: &AudioEditorState) -> (bool, &'static str) {
    match ctl {
        Ctl::Normalize => (false, "Normalize"),
        Ctl::Reverse => (true, "Reverse"),
        Ctl::HqPitch => (true, "HQ Pitch"),
        Ctl::BpmMinus => (false, "\u{2212}"),
        Ctl::BpmPlus => (false, "+"),
        Ctl::Detect => (
            false,
            if st.detecting {
                "Detecting\u{2026}"
            } else {
                "Detect"
            },
        ),
        Ctl::Sync => (true, "Sync"),
        Ctl::Downbeat => (false, "Downbeat"),
        Ctl::AlignBar => (false, "Align Bar"),
        Ctl::AlignGrid => (false, "Align Grid"),
        Ctl::MarkerPrev => (false, "\u{2039}"),
        Ctl::MarkerNext => (false, "\u{203a}"),
        Ctl::MarkerAdd => (false, "+ Marker"),
        Ctl::MarkerRemove => (false, "Remove"),
        Ctl::MarkerSnap => (false, "Snap"),
        _ => (false, ""),
    }
}
