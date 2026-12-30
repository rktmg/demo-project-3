//! The Audio Editor's wave area (original `AudioEditorView::WaveView`): ruler (seconds, bars when the clip has a tempo,
//! hover time read-out), beat grid, waveform or spectral view, selection, fade curves and handles, downbeat, warp
//! markers, cursor, arrangement playhead and preview position. `hit_test` is the original's `hitTest`.
//! Stereo files get a left and a right lane when the lanes are tall enough, otherwise one mixed lane (as the original does).

use crate::arrangement::AudioEdit;
use crate::audioeditor::{
    fade_shape, ruler_h, spectrum_colour, time_text, wave_inner, x_at, AudioEditorState, FileWave,
    Gesture, GestureKind, Spectrum, FADE_HANDLE, MARKER_H, SPECTRAL_MIN_HZ,
};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, Rect};

/// What the pointer is over (`hitTest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Select,
    FadeIn,
    FadeOut,
    Marker(usize),
}

/// Zone-local rectangle of the marker strip.
pub fn marker_strip(wave: Rect) -> Rect {
    Rect::new(wave.x, wave.y + wave.h - MARKER_H, wave.w, MARKER_H)
}

/// Fade lengths shown (a drag in progress wins).
fn fades(e: &AudioEdit, g: Option<Gesture>) -> (f64, f64) {
    let mut f = (e.fade_in, e.fade_out);
    match g {
        Some(Gesture {
            kind: GestureKind::FadeIn | GestureKind::Slider(crate::audiopages::Ctl::FadeInLen),
            value,
        }) => f.0 = value,
        Some(Gesture {
            kind: GestureKind::FadeOut | GestureKind::Slider(crate::audiopages::Ctl::FadeOutLen),
            value,
        }) => f.1 = value,
        _ => {}
    }
    f
}

/// Time (seconds of playing time) of marker `i` as shown (a drag in progress wins).
pub fn marker_time(e: &AudioEdit, bpm: f64, g: Option<Gesture>, i: usize) -> f64 {
    if let Some(Gesture {
        kind: GestureKind::Marker(j),
        value,
    }) = g
    {
        if j == i {
            return value;
        }
    }
    e.output_at(e.warp_markers[i].0, bpm)
}

/// `hitTest`: `(lx, ly)` zone-local, `wave` the wave area.
pub fn hit_test(wave: Rect, st: &AudioEditorState, lx: f32, ly: f32) -> Hit {
    let (Some(e), true) = (st.edit.as_ref(), st.wave.is_some()) else {
        return Hit::Select;
    };
    let inner = wave_inner(wave);
    let len = e.output_length(st.bpm);
    let py = ly - wave.y;
    if py < ruler_h(wave) + FADE_HANDLE + 4.0 {
        let xi = x_at(inner, st.view, e.fade_in);
        let xo = x_at(inner, st.view, len - e.fade_out);
        if (lx - xi).abs() <= FADE_HANDLE {
            return Hit::FadeIn;
        }
        if (lx - xo).abs() <= FADE_HANDLE {
            return Hit::FadeOut;
        }
    }
    if py > wave.h - MARKER_H {
        for i in 0..e.warp_markers.len() {
            let x = x_at(inner, st.view, e.output_at(e.warp_markers[i].0, st.bpm));
            if (lx - x).abs() <= 6.0 {
                return Hit::Marker(i);
            }
        }
    }
    Hit::Select
}

/// Beat spacing and origin of the beat grid / bars: project beats while the clip follows the tempo, otherwise the source
/// tempo from the downbeat. `None` without a tempo.
fn grid(e: &AudioEdit, bpm: f64) -> Option<(f64, f64, bool)> {
    let sync = e.warp_active();
    if !(sync || e.source_bpm > 0.0) {
        return None;
    }
    let beat = if sync {
        60.0 / bpm
    } else {
        60.0 / e.source_bpm
    };
    let origin = if sync {
        0.0
    } else {
        e.output_at(e.downbeat, bpm)
    };
    Some((beat, origin, sync))
}

fn draw_ruler(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    wave: Rect,
    st: &AudioEditorState,
    e: &AudioEdit,
) {
    let (inner, v, len) = (wave_inner(wave), st.view, e.output_length(st.bpm));
    let w = wave.w;
    c.fill_rect(Rect::new(wave.x, wave.y, w, ruler_h(wave)), p.panel);
    if let Some((a, b)) = st.sel.filter(|s| s.1 - s.0 > 1.0e-6) {
        let (x0, x1) = (x_at(inner, v, a), x_at(inner, v, b));
        c.fill_rect(
            Rect::new(x0, wave.y, x1 - x0, ruler_h(wave)),
            p.accent.with_alpha_f(0.28),
        );
    }
    if let Some((a, b, _)) = st.playing {
        let (x0, x1) = (x_at(inner, v, a), x_at(inner, v, b));
        c.fill_rect(
            Rect::new(x0, wave.y + ruler_h(wave) - 3.0, (x1 - x0).max(1.0), 3.0),
            if st.looping {
                p.warn
            } else {
                p.accent.with_alpha_f(0.8)
            },
        );
    }
    c.fill_rect(
        Rect::new(wave.x, wave.y + ruler_h(wave) - 1.0, w, 1.0),
        p.line(),
    );
    let grid = grid(e, st.bpm);
    let two_rows = grid.is_some();
    let band_h = if two_rows {
        ruler_h(wave) / 2.0
    } else {
        ruler_h(wave)
    }
    .floor();
    if let Some((beat_sec, origin, _)) = grid {
        let bar_sec = beat_sec * st.sig.max(1) as f64;
        let mut every = 1i64;
        while every < 4096 && (every as f64) * bar_sec * v.pps < 44.0 {
            every *= 2;
        }
        let first = ((((v.scroll - origin) / bar_sec).floor() as i64) / every * every).max(0);
        let mut k = first;
        loop {
            let t = origin + k as f64 * bar_sec;
            let x = x_at(inner, v, t);
            if x > wave.x + w || t > len + bar_sec {
                break;
            }
            if t >= 0.0 {
                c.fill_rect(Rect::new(x, wave.y, 1.0, band_h), p.accent);
                draw_text(
                    c,
                    &f.bold,
                    &format!("{}", k + 1),
                    Rect::new(x + 3.0, wave.y, 40.0, band_h),
                    9.5,
                    Justify::Left,
                    p.accent.brighter(0.5),
                );
            }
            k += every;
        }
    }
    let top = if two_rows { ruler_h(wave) / 2.0 } else { 0.0 };
    let h = ruler_h(wave) - top;
    let step = [
        0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0,
    ]
    .into_iter()
    .find(|s| s * v.pps >= 70.0)
    .unwrap_or(60.0);
    let prec = if step < 0.1 {
        2
    } else if step < 1.0 {
        1
    } else {
        0
    };
    let mut t = (v.scroll / step).floor() * step;
    while x_at(inner, v, t) < wave.x + w {
        if t >= 0.0 {
            let x = x_at(inner, v, t);
            c.fill_rect(
                Rect::new(x, wave.y + top + h * 0.45, 1.0, h * 0.55),
                p.text_dim,
            );
            draw_text(
                c,
                &f.regular,
                &format!("{t:.prec$}s"),
                Rect::new(x + 3.0, wave.y + top, 60.0, h - 1.0),
                9.5,
                Justify::Left,
                p.text_dim,
            );
        }
        t += step;
    }
    // the time under the mouse, at the right end of the ruler
    if let Some(hx) = st.hover {
        let t = (v.scroll + f64::from(hx - inner.x) / v.pps).clamp(0.0, len);
        let bx = Rect::new(
            wave.x + w - 74.0,
            wave.y + 1.0,
            70.0,
            (ruler_h(wave) - 2.0).min(14.0),
        );
        c.fill_rect(bx, p.panel_raised.with_alpha_f(0.9));
        draw_text(c, &f.bold, &time_text(t), bx, 9.5, Justify::Right, p.text);
    }
}

fn draw_grid(
    c: &mut Canvas,
    p: &Palette,
    inner: Rect,
    st: &AudioEditorState,
    e: &AudioEdit,
    len: f64,
    alpha: f32,
) {
    let Some((beat_sec, origin, _)) = grid(e, st.bpm) else {
        return;
    };
    let v = st.view;
    if beat_sec * v.pps < 4.0 {
        return;
    }
    let sig = st.sig.max(1);
    let mut k = ((v.scroll - origin) / beat_sec).floor() as i64;
    loop {
        let t = origin + k as f64 * beat_sec;
        let x = x_at(inner, v, t);
        if x > inner.x + inner.w || t > len {
            break;
        }
        if t >= 0.0 {
            let bar = k.rem_euclid(sig) == 0;
            let colr = if bar {
                p.accent.with_alpha_f(0.45)
            } else {
                p.border
            };
            c.fill_rect(
                Rect::new(x, inner.y, 1.0, inner.h),
                colr.with_alpha_f(f32::from(colr.a) / 255.0 * alpha),
            );
        }
        k += 1;
    }
}

fn draw_lane_wave(
    c: &mut Canvas,
    st: &AudioEditorState,
    inner: Rect,
    e: &AudioEdit,
    fw: &FileWave,
    peaks: &[(f32, f32)],
    colour: Color,
    len: f64,
) {
    let v = st.view;
    let mid = inner.y + inner.h * 0.5;
    let half = inner.h * 0.5 - 2.0;
    let n = peaks.len();
    let cols = inner.w.floor().max(1.0) as usize;
    let gain = 10f64.powf(e.gain_db.clamp(-60.0, 24.0) / 20.0);
    let (fin, fout) = fades(e, st.gesture);
    for i in 0..cols {
        let (t0, t1) = (
            v.scroll + i as f64 / v.pps,
            v.scroll + (i + 1) as f64 / v.pps,
        );
        if t0 >= len {
            break;
        }
        // time axis = playing time; the file pieces are in assembled time (tempo sync / warp markers change the mapping)
        let (a0, a1) = (
            e.assembled_at(t0, st.bpm),
            e.assembled_at(t1.min(len), st.bpm),
        );
        let (f0, f1) = (e.file_at(a0), e.file_at(a1));
        let (f0, f1) = (f0.min(f1), f0.max(f1));
        let s0 = ((f0 / fw.duration) * n as f64)
            .floor()
            .clamp(0.0, (n - 1) as f64) as usize;
        let s1 = ((f1 / fw.duration) * n as f64)
            .ceil()
            .clamp((s0 + 1) as f64, n as f64) as usize;
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for &(a, b) in &peaks[s0..s1] {
            lo = lo.min(a);
            hi = hi.max(b);
        }
        // gain and fades as the processed audio has them
        let tm = (t0 + t1) * 0.5;
        let mut m = gain;
        if fin > 0.0 && tm < fin {
            m *= f64::from(fade_shape(tm / fin, e.fade_in_curve));
        }
        if fout > 0.0 && tm > len - fout {
            m *= f64::from(fade_shape((len - tm) / fout, e.fade_out_curve));
        }
        let m = m as f32;
        let (top, bot) = (
            mid - (hi * m).clamp(-1.0, 1.0) * half,
            mid - (lo * m).clamp(-1.0, 1.0) * half,
        );
        c.fill_rect(
            Rect::new(
                inner.x + i as f32,
                top.min(bot),
                1.0,
                (bot - top).abs().max(1.0),
            ),
            colour,
        );
    }
}

fn draw_lane_spectral(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    st: &AudioEditorState,
    inner: Rect,
    len: f64,
    sp: Option<&Spectrum>,
) {
    let v = st.view;
    let start_x = inner.x.max(x_at(inner, v, 0.0));
    let end_x = (inner.x + inner.w).min(x_at(inner, v, len));
    if end_x <= start_x {
        return;
    }
    c.fill_rect(
        Rect::new(start_x, inner.y, end_x - start_x, inner.h),
        spectrum_colour(0.0),
    );
    let Some(sp) = sp.filter(|s| s.hop > 0 && s.columns > 0 && s.rows > 0) else {
        draw_text(
            c,
            &f.bold,
            if st.spectrum_busy || st.wave.is_some() {
                "Analysing the spectrum\u{2026}"
            } else {
                ""
            },
            Rect::new(inner.x + 8.0, inner.y + 4.0, inner.w - 16.0, inner.h - 8.0),
            11.0,
            Justify::Centre,
            p.text_dim,
        );
        return;
    };
    let col_per_sec = sp.sample_rate / f64::from(sp.hop);
    let lut: Vec<Color> = (0..256)
        .map(|i| spectrum_colour(i as f32 / 255.0))
        .collect();
    let rows_px = inner.h.floor().max(1.0) as usize;
    let (x0, x1) = (start_x.floor() as i64, end_x.ceil() as i64);
    for x in x0..x1 {
        let t = v.scroll + (f64::from(x as f32 + 0.5 - inner.x)) / v.pps;
        let cidx =
            ((t * col_per_sec + 0.5).floor() as i64).clamp(0, sp.columns as i64 - 1) as usize;
        let colm = &sp.levels[cidx * sp.rows..(cidx + 1) * sp.rows];
        let mut y = 0usize;
        while y < rows_px {
            let row = ((y * sp.rows) / rows_px).min(sp.rows - 1);
            let lv = colm[row];
            let mut y2 = y + 1;
            while y2 < rows_px && colm[((y2 * sp.rows) / rows_px).min(sp.rows - 1)] == lv {
                y2 += 1;
            }
            c.fill_rect(
                Rect::new(x as f32, inner.y + y as f32, 1.0, (y2 - y) as f32),
                lut[lv as usize],
            );
            y = y2;
        }
    }
    if inner.h >= 60.0 {
        let nyq = sp.sample_rate * 0.5;
        for hz in [100.0f64, 1000.0, 10000.0] {
            if hz >= nyq {
                continue;
            }
            let row01 = 1.0 - (hz / SPECTRAL_MIN_HZ).ln() / (nyq / SPECTRAL_MIN_HZ).ln();
            let y = (f64::from(inner.y) + row01 * f64::from(inner.h)) as f32;
            let right = inner.x + inner.w;
            c.fill_rect(
                Rect::new(right - 6.0, y, 6.0, 1.0),
                Color::WHITE.with_alpha_f(0.25),
            );
            let label = if hz >= 1000.0 {
                format!("{}k", (hz / 1000.0) as i64)
            } else {
                format!("{}", hz as i64)
            };
            draw_text(
                c,
                &f.regular,
                &label,
                Rect::new(right - 36.0, y - 6.0, 28.0, 12.0),
                9.0,
                Justify::Right,
                Color::WHITE.with_alpha_f(0.6),
            );
        }
    }
}

/// The whole wave area.
pub fn draw_wave_area(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    wave: Rect,
    st: &AudioEditorState,
    e: &AudioEdit,
    fw: &FileWave,
) {
    let inner = wave_inner(wave);
    let v = st.view;
    let len = e.output_length(st.bpm);
    if len <= 0.0 || fw.peaks.is_empty() || fw.duration <= 0.0 {
        return;
    }
    c.save();
    c.clip_rect(wave);
    draw_ruler(c, p, f, wave, st, e);
    if !st.spectral {
        draw_grid(c, p, inner, st, e, len, 1.0);
    }
    // lane
    let end_x = x_at(inner, v, len);
    if st.spectral {
        draw_lane_spectral(c, p, f, st, inner, len, st.spectrum.as_deref());
        draw_grid(c, p, inner, st, e, len, 0.6);
    } else {
        // left cyan, right violet; one mixed lane when there is no room for two
        let two = fw.lanes.len() == 2 && inner.h >= 80.0;
        let lanes: Vec<(Rect, &[(f32, f32)], Color, &str)> = if two {
            let h = inner.h * 0.5;
            vec![
                (
                    Rect::new(inner.x, inner.y, inner.w, h),
                    &fw.lanes[0][..],
                    p.accent,
                    "L",
                ),
                (
                    Rect::new(inner.x, inner.y + h, inner.w, h),
                    &fw.lanes[1][..],
                    p.accent,
                    "R",
                ),
            ]
        } else {
            let label = if fw.channels == 1 { "M" } else { "L+R" };
            vec![(inner, &fw.peaks[..], p.accent, label)]
        };
        for (i, (lane, pk, colr, label)) in lanes.into_iter().enumerate() {
            draw_lane_wave(c, st, lane, e, fw, pk, colr, len);
            c.fill_rect(
                Rect::new(lane.x, lane.y + lane.h * 0.5, lane.w, 1.0),
                p.line(),
            );
            if i > 0 {
                c.fill_rect(Rect::new(lane.x, lane.y, lane.w, 1.0), p.line());
            }
            if lane.h >= 18.0 {
                let pill = Rect::new(
                    lane.x + 14.0,
                    lane.y + 3.0,
                    label.len() as f32 * 7.0 + 8.0,
                    13.0,
                );
                c.fill_rounded_rect(
                    pill,
                    radius::for_rect(pill),
                    p.panel_sunken.with_alpha_f(0.8),
                );
                draw_text(c, &f.bold, label, pill, 9.5, Justify::Centre, colr);
            }
        }
    }
    if st.spectral && inner.h >= 18.0 {
        let label = if fw.channels == 1 { "M" } else { "L+R" };
        let pill = Rect::new(
            inner.x + 14.0,
            inner.y + 3.0,
            label.len() as f32 * 7.0 + 8.0,
            13.0,
        );
        c.fill_rounded_rect(
            pill,
            radius::for_rect(pill),
            p.panel_sunken.with_alpha_f(0.8),
        );
        draw_text(c, &f.bold, label, pill, 9.5, Justify::Centre, p.accent);
    }
    if end_x < wave.x + wave.w {
        c.fill_rect(
            Rect::new(
                end_x.max(wave.x),
                inner.y,
                wave.x + wave.w - end_x.max(wave.x),
                inner.h,
            ),
            p.panel,
        );
    }
    // selection
    if let Some((a, b)) = st.sel.filter(|s| s.1 - s.0 > 1.0e-6) {
        let (x0, x1) = (x_at(inner, v, a), x_at(inner, v, b));
        c.fill_rect(
            Rect::new(x0, inner.y, (x1 - x0).max(1.0), inner.h),
            p.accent.with_alpha_f(0.16),
        );
        c.fill_rect(Rect::new(x0, inner.y, 1.0, inner.h), p.accent);
        c.fill_rect(Rect::new(x1 - 1.0, inner.y, 1.0, inner.h), p.accent);
    }
    // fades: the gain curve (violet, the faded part shaded) and a handle at the top
    let (fin, fout) = fades(e, st.gesture);
    for (is_in, length, curve) in [
        (true, fin, e.fade_in_curve),
        (false, fout, e.fade_out_curve),
    ] {
        if length <= 0.0 {
            continue;
        }
        let n = 48;
        let mut pts = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let x01 = i as f64 / n as f64;
            let t = if is_in {
                x01 * length
            } else {
                len - length + x01 * length
            };
            let g = fade_shape(if is_in { x01 } else { 1.0 - x01 }, curve);
            pts.push((x_at(inner, v, t), inner.y + inner.h - g * inner.h));
        }
        let mut shade = vec![(pts[0].0, inner.y)];
        shade.extend(pts.iter().copied());
        shade.push((x_at(inner, v, if is_in { length } else { len }), inner.y));
        c.fill_polygon(&shade, Color::BLACK.with_alpha_f(0.22));
        for w2 in pts.windows(2) {
            c.draw_line(
                yamaar_gfx::Point::new(w2[0].0, w2[0].1),
                yamaar_gfx::Point::new(w2[1].0, w2[1].1),
                1.6,
                p.accent.brighter(0.3),
            );
        }
    }
    for x in [x_at(inner, v, fin), x_at(inner, v, len - fout)] {
        let r = Rect::new(
            x - FADE_HANDLE * 0.5,
            wave.y + ruler_h(wave) + 2.0,
            FADE_HANDLE,
            FADE_HANDLE,
        );
        c.fill_rounded_rect(r, radius::TINY, p.accent);
        c.stroke_rounded_rect(r, radius::TINY, 1.0, p.text.with_alpha_f(0.85));
    }
    // the marker strip, the downbeat (blue) and the warp markers (amber)
    let strip = marker_strip(wave);
    c.fill_rect(strip, p.panel);
    c.fill_rect(Rect::new(strip.x, strip.y, strip.w, 1.0), p.line());
    if e.source_bpm > 0.0 {
        let x = x_at(inner, v, e.output_at(e.downbeat, st.bpm));
        c.fill_rect(Rect::new(x, inner.y, 1.5, inner.h), p.accent);
        draw_text(
            c,
            &f.bold,
            "1",
            Rect::new(x + 3.0, inner.y + 2.0, 12.0, 12.0),
            10.0,
            Justify::Left,
            p.accent,
        );
    }
    let bottom = wave.y + wave.h;
    for i in 0..e.warp_markers.len() {
        let x = x_at(inner, v, marker_time(e, st.bpm, st.gesture, i));
        let sel = st.marker == Some(i);
        let amber = if sel {
            p.warn
        } else {
            p.warn.with_alpha_f(0.55)
        };
        c.fill_rect(
            Rect::new(x - 0.5, inner.y, if sel { 1.5 } else { 1.0 }, inner.h),
            amber,
        );
        let tri = [
            (x - 6.0, bottom - 1.0),
            (x + 6.0, bottom - 1.0),
            (x, bottom - MARKER_H + 1.0),
        ];
        c.fill_polygon(&tri, amber);
        if sel {
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                c.draw_line(
                    yamaar_gfx::Point::new(a.0, a.1),
                    yamaar_gfx::Point::new(b.0, b.1),
                    1.0,
                    Color::WHITE.with_alpha_f(0.9),
                );
            }
        }
    }
    // the mouse, the cursor, the arrangement playhead, the preview position
    if let (Some(hx), None) = (st.hover, st.gesture) {
        c.fill_rect(
            Rect::new(hx, inner.y, 1.0, inner.h),
            p.text.with_alpha_f(0.18),
        );
    }
    if let Some((a, _)) = st.sel {
        let x = x_at(inner, v, a);
        c.fill_rect(Rect::new(x, inner.y, 1.0, inner.h), p.text);
        c.fill_polygon(
            &[
                (x - 4.0, wave.y + ruler_h(wave) - 5.0),
                (x + 4.0, wave.y + ruler_h(wave) - 5.0),
                (x, wave.y + ruler_h(wave)),
            ],
            p.text,
        );
    }
    if let Some((t, running)) = st.arrange_playhead {
        let x = x_at(inner, v, t);
        c.fill_rect(
            Rect::new(x, inner.y, 1.0, inner.h),
            p.playhead.with_alpha_f(if running { 0.9 } else { 0.45 }),
        );
        c.fill_polygon(
            &[(x - 4.5, wave.y), (x + 4.5, wave.y), (x, wave.y + 6.0)],
            p.playhead,
        );
    }
    if let Some((_, _, pos)) = st.playing {
        c.fill_rect(
            Rect::new(x_at(inner, v, pos), wave.y, 1.5, wave.h),
            p.playhead,
        );
    }
    c.restore();
}
