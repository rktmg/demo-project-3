//! Paints the whole Studio screen (`draw_studio`) and its footer.

use super::*;

/// Paints the whole Studio window into `c` (1480 x 900).
pub fn draw_studio(c: &mut Canvas, p: &Palette, t: &ThemeState, f: &UiFonts, st: &StudioState) {
    set_panel_state(st.panel);
    c.fill_rect(Rect::new(0.0, 0.0, vw(), vh()), p.bg);
    draw_header(c, p, f, vw(), &st.header, st.hover_pos);
    let side = Rect::new(0.0, 52.0, side_w() - 5.0, vh() - 52.0 - FOOTER_H);
    if side_collapsed() {
        let rail = Rect::new(side.x, side.y, 44.0, side.h);
        crate::sidebar::draw_rail_ex(
            c,
            p,
            rail,
            Some(crate::sidebar::shown_page(st.sidebar_page, st.browser.open)),
            st.hover_pos,
        );
    } else if st.sidebar_page == crate::sidebar::Page::Setting {
        crate::settings::draw::draw_settings_side(
            c,
            p,
            f,
            side,
            &st.settings,
            t.preset(),
            st.hover_pos,
        );
    } else {
        draw_side_browser_ex(c, p, t, f, side, &st.browser, st.hover_pos);
    }

    if side_collapsed() || st.sidebar_page != crate::sidebar::Page::Browser {
        crate::sidebar::draw_collapse_arrow(c, p, side.x, side.bottom(), side_collapsed());
    }
    // The side splitter's gutter: the 5 px strip between the sidebar and the track area. JUCE paints its
    // `Splitter` with the border colour across that strip, so the boundary stays visible. It is absent when the
    // sidebar is collapsed or the view is floating, where `side_w()` has no splitter.
    if !in_floating_view() && !side_collapsed() {
        c.fill_rect(
            Rect::new(side_w() - 5.0, side.y, 5.0, side.h),
            p.panel_sunken,
        );
    }
    let x0 = side_w();
    let w = vw() - x0;
    // Full: the editor takes the whole arrangement area, toolbar included (JUCE `MainComponent::resized()` hides the
    // entire `songEditor` on `dockedFull`, the toolbar row among it — it is not a separate top-level component — and
    // gives `lowerZone` the full remaining rect up to the header, not just the space below the track list).
    if st.panel.arrangement_visible() {
        let automation_on = st
            .tracks
            .iter()
            .find(|t| t.header.selected && t.kind != RowKind::Master && !t.lane.is_pattern)
            .is_some_and(|t| t.lane.show_automation);
        draw_toolbar_row(
            c,
            p,
            t,
            f,
            TOOLBAR_Y,
            x0,
            w,
            Some(st.selected_tool),
            st.panel.highlighted(st.open_page),
            st.hover_pos,
            st.action_press,
            automation_on,
            st.toolbar_press,
        );
        // EDITOR is lit while the editor panel is shown (JUCE `setEditorShown`: `editorHidden ? -1 : tab`)
        let mut bar = st.clip_bar.clone();
        bar.editor_shown = !st.panel.hidden;
        draw_clip_bar(c, p, f, Rect::new(x0, BAR_Y, w, 32.0), &bar);

        // the "TRACKS" corner and the ruler
        c.fill_rect(Rect::new(x0, RULER_Y, HEADER_W, 24.0), p.panel);
        draw_text(
            c,
            &f.bold,
            "TRACKS",
            Rect::new(x0 + 10.0, RULER_Y, 100.0, 24.0),
            10.5,
            Justify::Left,
            p.text_dim,
        );
        c.fill_rect(Rect::new(x0, RULER_Y + 23.0, HEADER_W, 1.0), p.line());
        let arr_x = x0 + HEADER_W;
        let arr_w = w - HEADER_W - NAV_BAR_H;
        draw_ruler(
            c,
            p,
            f,
            Rect::new(arr_x, RULER_Y, arr_w + NAV_BAR_H, 24.0),
            &RulerView {
                ppb: st.view.ppb,
                scroll_x: st.view.scroll_x,
                sig_num: st.view.sig_num,
                playhead_beats: st.view.playhead_beats,
                loop_on: st.view.loop_on,
                loop_start: st.view.loop_start,
                loop_end: st.view.loop_end,
            },
        );
        crate::timeline::draw_markers(
            c,
            p,
            f,
            Rect::new(arr_x, RULER_Y, arr_w + NAV_BAR_H, 24.0),
            &st.view,
            &st.markers,
        );
        crate::timeline::draw_tempo(
            c,
            p,
            f,
            Rect::new(arr_x, RULER_Y, arr_w + NAV_BAR_H, 24.0),
            &st.view,
            &st.markers,
            &st.tempo_changes(),
        );

        // rows: scrolling tracks above, Master pinned at the bottom of the list area
        let editor_bottom = tab_y() - 5.0;
        let list_bottom = editor_bottom - NAV_BAR_H;
        let has_master = matches!(st.tracks.last().map(|t| t.kind), Some(RowKind::Master));
        let master_h = if has_master { MASTER_H } else { 0.0 };
        let master_top = list_bottom - master_h;
        let rows = arrangement_rows(st);
        let master_idx = if has_master {
            st.tracks.len() - 1
        } else {
            st.tracks.len()
        };
        // scrolling part
        c.save();
        c.clip_rect(Rect::new(x0, LIST_Y, w, master_top - LIST_Y));
        let mut ty = LIST_Y - st.nav.scroll_y;
        for (i, tr) in st.tracks[..master_idx].iter().enumerate() {
            let total = rows[i].height;
            if total <= 0.0 {
                continue; // hidden by a collapsed folder
            }
            let lane_text = if total > rows[i].base_h {
                Some(lane_caption(&st.lane_title(i), &tr.lane))
            } else {
                None
            };
            draw_track_header_ex(
                c,
                p,
                f,
                x0,
                ty,
                rows[i].base_h,
                total,
                lane_text.as_deref(),
                &tr.header,
                st.hover_pos,
            );
            ty += total;
        }
        c.restore();
        let normal_rows: Vec<ArrRow> = rows[..master_idx].to_vec();
        c.save();
        c.clip_rect(Rect::new(arr_x, LIST_Y, arr_w, master_top - LIST_Y));
        draw_arrangement_with(
            c,
            p,
            f,
            Rect::new(arr_x, LIST_Y, arr_w, master_top - LIST_Y),
            &normal_rows,
            &st.clips,
            &st.rack,
            &st.view,
            &ClipWaves {
                clock: &st.clock(),
                curves: &st.song.auto_clips,
                clips: &st.clip_waves,
            },
        );
        if let Some(live) = &st.live_rec {
            crate::arrangement::draw_live_recording(
                c,
                p,
                f,
                Rect::new(arr_x, LIST_Y, arr_w, master_top - LIST_Y),
                &normal_rows,
                &st.view,
                live,
            );
        }
        for (i, tr) in st.tracks[..master_idx].iter().enumerate() {
            if rows[i].height > rows[i].base_h {
                let sel = st.selected_auto.filter(|(r, _)| *r == i).map(|(_, k)| k);
                crate::arrangement::draw_automation_lane(
                    c,
                    p,
                    f,
                    Rect::new(arr_x, LIST_Y, arr_w, master_top - LIST_Y),
                    &rows[i],
                    &tr.lane,
                    sel,
                    &st.view,
                );
            }
        }
        c.restore();
        if let Some(r) = st.strip_rects() {
            crate::strip::draw(c, p, f, st, &r);
        }
        // pinned master
        if has_master {
            let mut mrow = rows[master_idx].clone();
            mrow.y = 0.0;
            draw_track_header_ex(
                c,
                p,
                f,
                x0,
                master_top,
                MASTER_H,
                MASTER_H,
                None,
                &st.tracks[master_idx].header,
                st.hover_pos,
            );
            // 2 px lines above and below the pinned Master row, over the header and arrangement only (not the nav bars)
            c.fill_rect(
                Rect::new(x0, master_top - 1.0, w - NAV_BAR_H, 2.0),
                p.border,
            );
            c.fill_rect(
                Rect::new(x0, list_bottom - 1.0, w - NAV_BAR_H, 2.0),
                p.border,
            );
            draw_arrangement(
                c,
                p,
                f,
                Rect::new(arr_x, master_top, arr_w, MASTER_H),
                &[mrow],
                &[],
                &st.rack,
                &st.view,
            );
        }

        // navigation bars and zoom buttons
        let vx = vw() - NAV_BAR_H;
        let v_zoom_in = Rect::new(vx, list_bottom - ZOOM_BTN_W, NAV_BAR_H, ZOOM_BTN_W);
        let v_zoom_out = Rect::new(vx, v_zoom_in.y - 1.0 - ZOOM_BTN_W, NAV_BAR_H, ZOOM_BTN_W);
        let vbar = Rect::new(vx, LIST_Y, NAV_BAR_H, v_zoom_out.y - 2.0 - LIST_Y);
        c.fill_rect(
            Rect::new(vx, LIST_Y, NAV_BAR_H, editor_bottom - LIST_Y),
            p.panel,
        );
        let vscroll_max = st.max_scroll_y();
        let vthumb_y = if vscroll_max > 0.0 {
            st.nav.scroll_y / vscroll_max * (vbar.h - 2.0 - st.v_thumb_len()).max(0.0)
        } else {
            0.0
        };
        draw_nav_bar(c, p, vbar, true, vthumb_y, st.v_thumb_len(), 0);
        draw_zoom_button(c, p, f, v_zoom_out, "\u{2212}", st.v_zoom_enabled(false));
        draw_zoom_button(c, p, f, v_zoom_in, "+", st.v_zoom_enabled(true));
        let hy = list_bottom;
        c.fill_rect(Rect::new(x0, hy, w, NAV_BAR_H), p.panel);
        let h_zoom_in = Rect::new(vw() - ZOOM_BTN_W, hy, ZOOM_BTN_W, NAV_BAR_H);
        let h_zoom_out = Rect::new(h_zoom_in.x - 1.0 - ZOOM_BTN_W, hy, ZOOM_BTN_W, NAV_BAR_H);
        let hbar = Rect::new(arr_x, hy, h_zoom_out.x - 2.0 - arr_x, NAV_BAR_H);
        let hmax = st.max_scroll_x();
        let hthumb_x = if hmax > 0.0 {
            (st.view.scroll_x / hmax) as f32 * (hbar.w - 2.0 - st.h_thumb_len()).max(0.0)
        } else {
            0.0
        };
        draw_nav_bar(c, p, hbar, false, hthumb_x, st.h_thumb_len(), 0);
        draw_zoom_button(c, p, f, h_zoom_out, "\u{2212}", st.h_zoom_enabled(false));
        draw_zoom_button(c, p, f, h_zoom_in, "+", st.h_zoom_enabled(true));
    }

    if !st.panel.floating {
        draw_lower_panel(c, p, t, f, st, false);
    }

    // the parts of the window are panels with soft corners on the dark ground between them
    let gap = p.panel_sunken;
    if !side_collapsed() {
        let panel = Rect::new(side.x + 44.0, side.y, side.w - 44.0, side.h);
        crate::material::round_panel(c, p, panel, gap);
    }
    let bottom = vh() - FOOTER_H;
    let split = if st.panel.floating {
        bottom
    } else {
        tab_y() - 5.0
    };
    crate::material::round_panel(c, p, Rect::new(x0, side.y, w, split - side.y), gap);
    if !st.panel.floating {
        crate::material::round_panel(c, p, Rect::new(x0, tab_y(), w, bottom - tab_y()), gap);
    }

    draw_footer(c, p, f, st);
}

/// The bottom editor panel: the splitter, the tab strip with its controls, and the open editor. The docked panel and a
/// floating editor window both draw it, so they lay out and paint the same way. `floating` = the floating window's
/// layout is current (`FloatingView`): then there is no splitter, the window's own footer is drawn, and the editor's
/// Detach control reads Dock.
pub(super) fn draw_lower_panel(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    st: &StudioState,
    floating: bool,
) {
    let x0 = side_w();
    let w = vw() - x0;
    if !floating {
        // the 5 px splitter between the editor and the lower zone
        c.fill_rect(Rect::new(x0, tab_y() - 5.0, vw() - x0, 5.0), p.panel_sunken);
    }
    let off = tab_strip_offset_x();
    c.save();
    c.translate(-off, 0.0);
    c.clip_rect(Rect::new(x0 + off, tab_y(), w, 30.0));
    // the canvas is translated by `-off` above, so the hover test needs the same point in that local space
    let local_hover = st.hover_pos.map(|(x, y)| (x + off, y));
    crate::editorbar::draw_tab_bar_at(
        c,
        p,
        t,
        f,
        tab_y(),
        vw() + off,
        st.panel.highlighted(st.open_page),
        &st.lower_xs(),
        local_hover,
    );
    c.restore();
    draw_zone_controls_ex(
        c,
        p,
        f,
        tab_y(),
        vw(),
        !st.panel.hidden,
        st.panel.floating,
        st.hover_pos,
    );

    // Hidden: the tab strip is all that stays. A slide shows the body only once it is tall enough to hold an editor.
    let zone = Rect::new(x0, mixer_y(), w, vh() - FOOTER_H - mixer_y());
    if st.panel.hidden || zone.h < 24.0 {
        return;
    }
    c.save();
    c.clip_rect(zone);
    draw_editor_body(c, p, f, st, zone);
    c.restore();
}

/// The floating editor window's picture: the editor panel and the footer, laid out for the window (`FloatingView`).
pub fn draw_floating_panel(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    st: &StudioState,
) {
    draw_lower_panel(c, p, t, f, st, true);
    draw_footer(c, p, f, st);
}

/// The open editor, laid out in `zone`.
fn draw_editor_body(c: &mut Canvas, p: &Palette, f: &UiFonts, st: &StudioState, zone: Rect) {
    match st.open_page {
        2 => {
            crate::pianoroll::draw_piano_roll_ex(c, p, f, zone, &piano_roll_state(st), st.hover_pos)
        }
        5 => crate::beatstation::draw_beat_station_ex(
            c,
            p,
            f,
            zone,
            &beat_station_view(st),
            st.hover_pos,
        ),
        1 => {
            let d = device_state(st);
            crate::device::draw_device_full(
                c,
                p,
                f,
                zone,
                &d.title,
                &d.type_text,
                &d.output,
                st.hover_pos,
            );
            let flags: Vec<bool> = d.rows.iter().map(|r| r.expanded).collect();
            crate::device::draw_device_rows_ex(
                c,
                p,
                f,
                zone,
                &d.rows,
                st.device_scroll_for(zone.h, &flags),
                st.hover_pos,
            );
        }
        4 => {
            let z = Rect::new(
                zone.x,
                zone.y,
                st.audioed.zone_override.map_or(zone.w, |o| o.0.min(zone.w)),
                st.audioed.zone_override.map_or(zone.h, |o| o.1.min(zone.h)),
            );
            crate::audioeditor::draw_audio_editor_ex(
                c,
                p,
                f,
                z,
                &audio_editor_state(st),
                st.hover_pos,
            )
        }
        3 => {
            let d = plugins_state(st);
            crate::plugins::draw_plugins_page_ex(
                c,
                p,
                f,
                zone,
                &d.title,
                d.cards.len(),
                st.hover_pos,
            );
            crate::plugins::draw_plugins_chain_ex(
                c,
                p,
                f,
                zone,
                &d.cards,
                d.editor_header.as_ref(),
                st.chain_scroll_for(zone.h, d.cards.len()),
                st.hover_pos,
            );
            if let Some((sel_slot, tag, params, power, bypassed)) = &d.editor {
                let v = crate::fxeditor::EditorView {
                    tag,
                    params,
                    power: *power,
                    bypassed: *bypassed,
                    processing: st.header.playing,
                    sidechain: sidechain_label(st, *sel_slot),
                    meter: selected_fx_meter(st, *sel_slot),
                    spectrum: selected_fx_spectrum(st, *sel_slot),
                    band: st.eq_band,
                    bpm: st.header.bpm.trim().parse().unwrap_or(120.0),
                    sig_num: st.view.sig_num as i64,
                    beat: st.view.playhead_beats,
                    playing: st.header.playing,
                };
                let er = crate::plugins::editor_rect(zone.w, zone.h);
                let card = Rect::new(zone.x + er.x, zone.y + er.y, er.w, er.h);
                let track = st
                    .tracks
                    .iter()
                    .find(|t| t.header.selected && st.fx_insert().is_none());
                let hosted = match st.fx_insert() {
                    Some(n) => st.inserts.plugin_of(n, tag),
                    None => track.and_then(|t| t.lane.hosted_at(*sel_slot)),
                };
                match hosted {
                    Some(h) => crate::hostparams::draw(
                        c,
                        p,
                        f,
                        card,
                        &h.name,
                        &h.params,
                        st.hosted_scroll,
                        h.problem.is_empty() && v.power && !v.bypassed,
                        &track
                            .map(|t| {
                                t.lane
                                    .effect_lanes
                                    .iter()
                                    .filter(|l| l.slot == *sel_slot && !l.points.is_empty())
                                    .map(|l| l.param as u32)
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default(),
                        h.has_key.then(|| sidechain_label(st, *sel_slot)).as_deref(),
                    ),
                    None => crate::fxeditor::draw_effect_editor(c, p, f, card, &v),
                }
            }
        }
        _ => {
            let (strips, master) = mixer_strips(st);
            let vis = crate::insert_mixer::visible_count(zone.w) as usize;
            let track_w = zone.w - crate::mixer::MASTER_W - crate::mixer::MASTER_GAP - 2.0;
            if st.all_inserts {
                let thumb = st.inserts.thumb(track_w, vis as i64);
                draw_mixer_scroll(c, p, f, zone, &strips, &master, Some(thumb), st.hover_pos);
            } else if st.strip_count() > vis {
                // the same scroll bar the Inserts view use, same width/height/position, only its own scroll
                // position (`mixer_scroll`) and the dense/unpadded `mixer_thumb` extent behind it differ.
                let thumb = st.mixer_thumb(track_w, vis);
                draw_mixer_scroll(c, p, f, zone, &strips, &master, Some(thumb), st.hover_pos);
            } else {
                draw_mixer_scroll(c, p, f, zone, &strips, &master, None, st.hover_pos);
            }
        }
    }
}

/// The footer's Project cell: the name and "(modified)" while there are unsaved changes, otherwise "(saved)". JUCE
/// `FooterBar` writes the same two words from the same dirty flag as the header.
pub fn project_cell_text(name: &str, unsaved: bool) -> String {
    format!("{name} ({})", if unsaved { "modified" } else { "saved" })
}

/// [`crate::lcd::ellipsis`] at the footer's fixed 11.5 px type.
fn fit_ellipsis(font: &yamaar_gfx::SystemFont, text: &str, width: f32) -> String {
    crate::lcd::ellipsis(font, text, 11.5, width)
}

/// The footer bar. Its five cells (Snap / Track / Clip / Tool / Project) and the trailing status message are sized
/// for the docked Studio window (>= 1184 px, AGENTS.md's JUCE-parity floor) with room to spare; a detached editor
/// can be as narrow as 480 px, where the cells' combined natural width (850 px) alone exceeds the window. Previously
/// every cell was drawn at its full fixed width regardless of `vw()`, so at a narrow width the trailing status
/// message's right-justified rect went negative width - `draw_text`'s `Justify::Right` still places text at
/// `area.right() - text_width`, with no clipping to `area.w` - and the status text visibly bled backward over the
/// cells (the Step 5 small-window footer-overlap bug). Cells are now proportionally compacted to fit within the
/// available width, each value is ellipsis-truncated to its own (possibly compacted) slot, and the status message
/// is only drawn when there is real room for it - never squeezed into a negative or near-zero rect.
/// The footer's five cells' combined natural width from the 10 px left margin (`Snap` 110 + `Track` 190 + `Clip`
/// 200 + `Tool` 150 + `Project` 190 = 850), i.e. where `x` ends up after drawing all of them unscaled.
pub const FOOTER_CELLS_NATURAL_W: f32 = 850.0;

/// Below this many pixels of width, the trailing status message is not worth the squeeze: it would either overlap
/// the cells or show one or two characters and an ellipsis, neither of which "preserves important information".
pub const FOOTER_STATUS_MIN: f32 = 90.0;

/// The proportion `draw_footer` scales its five cells by for a footer `w` px wide: `1.0` once there is natural room
/// for both the cells and a minimally useful status message, otherwise compacted toward (never below) a 0.4 floor
/// that keeps even the narrowest cell's label legible. A pure function of `w` alone (not `vw()`) so a test can
/// assert its thresholds directly, independent of whatever window the test harness itself opens.
pub fn footer_cell_scale(w: f32) -> f32 {
    if w >= FOOTER_CELLS_NATURAL_W + FOOTER_STATUS_MIN {
        1.0
    } else {
        ((w - FOOTER_STATUS_MIN - 10.0).max(0.0) / (FOOTER_CELLS_NATURAL_W - 10.0)).clamp(0.4, 1.0)
    }
}

pub(super) fn draw_footer(c: &mut Canvas, p: &Palette, f: &UiFonts, st: &StudioState) {
    let y = vh() - FOOTER_H;
    let w = vw();
    c.fill_rect(Rect::new(0.0, y, w, FOOTER_H), p.panel_sunken);
    c.fill_rect(Rect::new(0.0, y, w, 1.0), p.line());
    let mut x = 10.0f32;
    let cells: [(f32, &str, String); 5] = [
        (110.0, "Snap", st.clip_bar.snap.clone()),
        (190.0, "Track", st.selected_track_name.clone()),
        (
            200.0,
            "Clip",
            st.clips
                .iter()
                .find(|c| c.selected)
                .map_or("none".to_string(), |c| c.name.clone()),
        ),
        (
            150.0,
            "Tool",
            TOOL_NAMES[st.selected_tool.min(5)].to_string(),
        ),
        (
            190.0,
            "Project",
            project_cell_text(&st.project_name, st.header.unsaved),
        ),
    ];
    let scale = footer_cell_scale(w);
    for (cw, label, value) in cells.iter() {
        if x >= w {
            break; // no visible room left even compacted: stop instead of drawing cells off the edge of the canvas
        }
        let cw = (cw * scale).min((w - x).max(0.0));
        let lw = (label.len() as f32 * 6.0 + 8.0).min(cw);
        draw_text(
            c,
            &f.regular,
            label,
            Rect::new(x, y, lw, FOOTER_H),
            11.5,
            Justify::Left,
            p.text_dim,
        );
        let value_w = (cw - lw).max(0.0);
        let shown = fit_ellipsis(&f.regular, value, value_w);
        draw_text(
            c,
            &f.regular,
            &shown,
            Rect::new(x + lw, y, value_w, FOOTER_H),
            11.5,
            Justify::Left,
            p.text,
        );
        x += cw;
        c.fill_rect(Rect::new(x - 1.0, y + 6.0, 1.0, FOOTER_H - 12.0), p.line());
    }
    let status_x = x + 8.0;
    let status_w = w - status_x - 26.0;
    if status_w >= FOOTER_STATUS_MIN * 0.5 {
        // while the pattern loops the footer says so on every editor tab: Play does not play the song then
        let mut message = std::borrow::Cow::Borrowed(st.status_message.as_str());
        if st.pattern_mode {
            message = format!("PAT loop | {message}").into();
        }
        // an older project's lane Mute / Solo still silences clips and no lane is shown: it is always said (ADR-0032)
        if st.lane_silence {
            message = format!("Lane Mute/Solo ON (Edit > Clear) | {message}").into();
        }
        let shown = fit_ellipsis(&f.regular, &message, status_w);
        draw_text(
            c,
            &f.regular,
            &shown,
            Rect::new(status_x, y, status_w, FOOTER_H),
            11.5,
            Justify::Right,
            p.text_dim,
        );
    }
}
