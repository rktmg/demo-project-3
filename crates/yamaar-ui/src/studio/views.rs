//! Builds what each panel draws from `StudioState`: arrangement rows, plugins page, device rack, mixer strips, editors and beat station.

use super::*;

/// Arrangement rows of the scrolling area, y relative to the top of the track list (scroll applied).
pub fn arrangement_rows(st: &StudioState) -> Vec<ArrRow> {
    let mut y = 0.0f32;
    let hidden = st.hidden_rows();
    st.tracks
        .iter()
        .enumerate()
        .map(|(i, tr)| {
            let (base, total) = if hidden[i] {
                (0.0, 0.0)
            } else {
                let total = st.shown_total_h(i);
                let base = if tr.lane.minimized || tr.kind == RowKind::Master {
                    tr.base_h()
                } else {
                    (tr.height * st.track_zoom).max(MIN_SHOWN_TRACK_H)
                };
                (base, total)
            };
            let r = ArrRow {
                y: y - st.nav.scroll_y,
                base_h: base,
                height: total,
                kind: tr.kind,
                colour: tr.header.colour,
                parent: tr.parent,
            };
            y += total;
            r
        })
        .collect()
}

/// What the Plugins tab shows for the selected track.
pub struct PluginsState {
    pub title: String,
    pub track: Option<usize>,
    pub cards: Vec<crate::plugins::ChainCard>,
    pub editor_header: Option<(String, String, String)>,
    /// (slot, tag, params, power, bypassed) of the selected effect.
    pub editor: Option<(usize, String, Vec<f32>, bool, bool)>,
}

/// The second line of a hosted plug-in's card: its format and maker, or why it does not process.
fn hosted_sub(h: &HostedView) -> String {
    let what = match (h.problem.as_str(), h.vendor.as_str()) {
        ("", "") => "plug-in",
        ("", vendor) => vendor,
        (problem, _) => problem,
    };
    format!("{} - {what}", h.format)
}

/// The end of a hosted plug-in's header line: its latency, or why it does not process.
fn hosted_state(h: &HostedView) -> String {
    if h.problem.is_empty() {
        format!(
            ".  {}.  Right-click its insert in the Mixer: Open plug-in editor.",
            h.latency_text()
        )
    } else {
        format!(".  NOT PROCESSING: {}", h.problem)
    }
}

/// The Plugins tab for the chain of Mixer Insert `n`.
fn insert_plugins_state(st: &StudioState, n: i64) -> PluginsState {
    let u = st.inserts.record(n);
    let len = u.effect_tags.len();
    let sel = st.plugin_sel.min(len.saturating_sub(1));
    let cards = (0..len)
        .map(|i| crate::plugins::ChainCard {
            name: st.inserts.effect_name(n, &u.effect_tags[i]),
            sub: match st.inserts.plugin_of(n, &u.effect_tags[i]) {
                Some(h) => hosted_sub(h),
                None => crate::fxeditor::kind_type(&u.effect_tags[i]).to_string(),
            },
            tag: u.effect_tags[i].clone(),
            power: !u.effect_disabled.get(i).copied().unwrap_or(false),
            bypassed: u.effect_off.get(i).copied().unwrap_or(false) || u.chain_bypass,
            processing: st.header.playing,
            selected: i == sel,
        })
        .collect::<Vec<_>>();
    let editor = cards.get(sel).map(|c| {
        (
            sel,
            c.tag.clone(),
            u.params_of(sel),
            c.power,
            u.effect_off.get(sel).copied().unwrap_or(false),
        )
    });
    PluginsState {
        title: format!("Insert {n}"),
        track: None,
        editor_header: cards.get(sel).map(|c| {
            (
                c.name.clone(),
                match st.inserts.plugin_of(n, &c.tag) {
                    Some(h) => format!(
                        "{} effect  -  Insert {n}, {} of {len}, before the fader{}",
                        h.format,
                        sel + 1,
                        hosted_state(h)
                    ),
                    None => format!(
                        "{}  -  built-in effect, Insert {n}, {} of {len}, before the fader",
                        c.sub,
                        sel + 1
                    ),
                },
                c.tag.clone(),
            )
        }),
        cards,
        editor,
    }
}

/// The engine's strip id of the channel the Plugins tab shows.
fn shown_strip_id(st: &StudioState) -> Option<i64> {
    match st.fx_insert() {
        Some(n) => Some(st.inserts.virtual_base + n),
        None => st.tracks.iter().find(|t| t.header.selected).map(|t| t.id),
    }
}

pub fn plugins_state(st: &StudioState) -> PluginsState {
    if let Some(n) = st.fx_insert() {
        return insert_plugins_state(st, n);
    }
    let Some(ti) = st.tracks.iter().position(|t| t.header.selected) else {
        return PluginsState {
            title: "no track".into(),
            track: None,
            cards: Vec::new(),
            editor_header: None,
            editor: None,
        };
    };
    let tr = &st.tracks[ti];
    let n = tr.lane.inserts.len();
    let sel = st.plugin_sel.min(n.saturating_sub(1));
    let cards: Vec<_> = (0..n)
        .map(|i| {
            let tag = tr.lane.inserts[i].as_str();
            crate::plugins::ChainCard {
                name: tr.lane.insert_label(i),
                sub: match tr.lane.hosted_at(i) {
                    Some(h) => hosted_sub(h),
                    None => crate::fxeditor::kind_type(tag).to_string(),
                },
                tag: tag.to_string(),
                power: !tr.lane.insert_disabled.get(i).copied().unwrap_or(false),
                bypassed: tr.lane.insert_off.get(i).copied().unwrap_or(false),
                processing: st.header.playing,
                selected: i == sel,
            }
        })
        .collect();
    let (editor_header, editor) = if n > 0 {
        let tag = tr.lane.inserts[sel].clone();
        let where_ = match tr.kind {
            RowKind::Master => "master insert",
            RowKind::Folder => "folder (group) insert",
            _ => "track insert",
        };
        let header = (
            tr.lane.insert_label(sel),
            match tr.lane.hosted_at(sel) {
                Some(h) => format!(
                    "{} {}  -  {where_} {} of {n}, before the fader{}",
                    h.format,
                    if h.instrument { "instrument" } else { "effect" },
                    sel + 1,
                    hosted_state(h)
                ),
                None => format!(
                    "{}  -  built-in effect, {where_} {} of {n}, before the fader",
                    crate::fxeditor::kind_type(&tag),
                    sel + 1
                ),
            },
            tag.clone(),
        );
        let power = !tr.lane.insert_disabled.get(sel).copied().unwrap_or(false);
        let byp = tr.lane.insert_off.get(sel).copied().unwrap_or(false);
        (
            Some(header),
            Some((sel, tag, tr.lane.params_of(sel), power, byp)),
        )
    } else {
        (None, None)
    };
    PluginsState {
        title: tr.header.name.clone(),
        track: Some(ti),
        cards,
        editor_header,
        editor,
    }
}

/// What the Device tab shows for the selected track.
pub struct DeviceState {
    pub title: String,
    pub type_text: String,
    pub output: String,
    pub rows: Vec<crate::device::DeviceRow>,
    pub track: Option<usize>,
}

pub fn device_state(st: &StudioState) -> DeviceState {
    let Some(ti) = st.tracks.iter().position(|t| t.header.selected) else {
        return DeviceState {
            title: "no channel selected".into(),
            type_text: "Select a track to see its instrument, effects and output.".into(),
            output: String::new(),
            rows: Vec::new(),
            track: None,
        };
    };
    let tr = &st.tracks[ti];
    let kind = match tr.kind {
        RowKind::Audio => "Audio track",
        RowKind::Midi => "MIDI track",
        RowKind::Folder => "Folder (bus)",
        RowKind::Master => "Master",
    };
    let output = if tr.kind == RowKind::Master {
        "Output: the audio device".to_string()
    } else if let Some(pa) = tr.parent {
        format!("Output: Folder '{}' > Master", st.tracks[pa].header.name)
    } else {
        "Output: Master".to_string()
    };
    let n = tr.lane.inserts.len();
    let inst_at = |i: usize| tr.lane.hosted_at(i).is_some_and(|h| h.instrument);
    let rows = tr
        .lane
        .inserts
        .iter()
        .enumerate()
        .map(|(i, tag)| {
            let off = tr.lane.insert_off.get(i).copied().unwrap_or(false);
            let dis = tr.lane.insert_disabled.get(i).copied().unwrap_or(false);
            crate::device::DeviceRow {
                name: tr.lane.insert_label(i),
                kind_text: match tag.as_str() {
                    t if hosted_id(t).is_some() => match tr.lane.hosted_at(i) {
                        Some(h) if h.instrument => format!("{} instrument", h.format),
                        Some(h) => h.format.clone(),
                        None => "Plug-in".into(),
                    },
                    "eq" => "EQ".into(),
                    "compressor" => "Dynamics".into(),
                    "reverb" => "Reverb".into(),
                    "delay" => "Delay".into(),
                    "tune" => "Pitch Correction".into(),
                    _ => "Effect".into(),
                },
                power: !dis,
                bypassed: off,
                // a hosted instrument is the source of the chain: it stays first
                can_up: i > 0 && !inst_at(i) && !inst_at(i - 1),
                can_down: i + 1 < n && !inst_at(i) && !inst_at(i + 1),
                expanded: st.device_expanded.get(i).copied().unwrap_or(false),
                detail: match tr.lane.hosted_at(i) {
                    Some(h) if !h.problem.is_empty() => format!("Position {} of {}.   NOT PROCESSING: {}", i + 1, n, h.problem),
                    Some(h) if h.instrument => format!("Position {} of {}.   {} instrument by {}: it plays this track's MIDI notes and the keyboard; the built-in Nebula Synth is off.   {}.", i + 1, n, h.format, h.vendor, capitalised(&h.latency_text())),
                    Some(h) => format!("Position {} of {}.   {} plug-in by {}.   {}.", i + 1, n, h.format, h.vendor, capitalised(&h.latency_text())),
                    None => format!("Processing position {} of {}.   Built-in effect; its knobs are in the Plugins tab (Edit).", i + 1, n),
                },
                processing: st.header.playing && !dis && !off,
            }
        })
        .collect();
    DeviceState {
        title: tr.header.name.clone(),
        type_text: match tr.lane.hosted.iter().find(|h| h.instrument) {
            Some(h) => format!(
                "{kind}  -  instrument: {}  -  {} {}",
                h.name,
                n.saturating_sub(1),
                if n == 2 { "effect" } else { "effects" }
            ),
            None => format!(
                "{kind}  -  {n} {}",
                if n == 1 { "effect" } else { "effects" }
            ),
        },
        output,
        rows,
        track: Some(ti),
    }
}
/// The strip of Mixer Insert `n`: the strip of the track that carries the number, or a stand-alone Insert.
pub fn insert_strip(st: &StudioState, n: i64) -> StripState {
    let m = &st.inserts;
    let mut s = StripState {
        name: format!("Insert {n}"),
        colour: Color::rgb(66, 142, 211),
        selected: m.selected == n && (st.all_inserts || st.fx_insert().is_some()),
        sends_text: Some("+ Sends".into()),
        fader: 1.0,
        insert: true,
        show_arm: true,
        arm_disabled: true,
        ..StripState::default()
    };
    let feeders = m.feeders.get(&n).cloned().unwrap_or_default();
    let rows = &st.tracks;
    let names: Vec<String>;
    let sends: usize;
    if let Some(tr) = m
        .mapped
        .get(&n)
        .and_then(|id| rows.iter().find(|t| t.id == *id))
    {
        let h = &tr.header;
        s.fader = h.volume;
        s.pan = h.pan;
        s.mute = h.mute;
        s.solo = h.solo;
        // a Studio track strip has no chain bypass of its own
        s.bypass_disabled = true;
        sends = tr.lane.sends.len();
        names = (0..tr.lane.inserts.len())
            .map(|i| {
                let bad = tr.lane.hosted_at(i).is_some_and(|h| !h.problem.is_empty());
                if tr.lane.insert_off.get(i).copied().unwrap_or(false)
                    || tr.lane.insert_disabled.get(i).copied().unwrap_or(false)
                    || bad
                {
                    format!("{} (off)", tr.lane.insert_label(i))
                } else {
                    tr.lane.insert_label(i)
                }
            })
            .collect();
    } else {
        let r = m.record(n);
        s.fader = r.volume;
        s.pan = r.pan;
        s.mute = r.mute;
        s.solo = r.solo;
        s.bypass_on = r.chain_bypass;
        s.fader_auto = !r.volume_auto.is_empty();
        s.pan_auto = !r.pan_auto.is_empty();
        // built from the editable chain (`effect_tags`/`effect_off`), not the project-derived `effects` display text,
        // which only refreshes on a full refill and would lag an edit made this frame
        sends = r.send_returns.len();
        names = r
            .effect_tags
            .iter()
            .zip(&r.effect_off)
            .map(|(tag, off)| {
                let name = m.effect_name(n, tag);
                let bad = m.plugin_of(n, tag).is_some_and(|h| !h.problem.is_empty());
                if *off || bad {
                    format!("{name} (off)")
                } else {
                    name
                }
            })
            .collect();
    }
    if sends > 0 {
        s.sends_text = Some(format!("Sends: {sends}"));
    }
    let first = st.insert_first(-n, names.len());
    s.insert_count = names.len();
    s.insert_first = first;
    s.inserts = [0, 1, 2].map(|i| names.get(first + i).cloned());
    // the strip's meter: the mapped track's, or the engine's render-only strip of a stand-alone Insert
    let meter_id = m.mapped.get(&n).copied().unwrap_or(m.virtual_base + n);
    let meter = st.track_meters.get(&meter_id).copied().unwrap_or_default();
    s.level = meter.level;
    s.hold = meter.hold;
    s.clip = meter.clip;
    // R arms the tracks that play into this Insert; with none it cannot be pressed
    s.arm_disabled = feeders.is_empty();
    s.armed = !feeders.is_empty()
        && feeders
            .iter()
            .all(|id| rows.iter().any(|t| t.id == *id && t.header.armed));
    s
}

/// Mixer strips derived from the track list (the original's `ChannelStrip` binds the same project data).
pub fn mixer_strips(st: &StudioState) -> (Vec<StripState>, StripState) {
    let mut strips = Vec::new();
    let mut master = StripState::default();
    for tr in &st.tracks {
        if tr.lane.is_pattern {
            continue;
        }
        let h = &tr.header;
        let is_master = matches!(tr.kind, RowKind::Master);
        let is_folder = matches!(tr.kind, RowKind::Folder);
        let track_meter = st.track_meters.get(&tr.id).copied().unwrap_or_default();
        let s = StripState {
            name: h.name.clone(),
            colour: h.colour,
            selected: h.selected,
            master: is_master,
            fader_auto: false,
            pan_auto: false,
            sends_text: if is_master || is_folder || (tr.lane.no_sends && !tr.lane.is_return) {
                None
            } else if tr.lane.is_return {
                let n = st
                    .tracks
                    .iter()
                    .flat_map(|t| &t.lane.sends)
                    .filter(|s| s.return_id == tr.id)
                    .count();
                Some(match n {
                    0 => "Return: no sends".into(),
                    1 => "Return: 1 send".into(),
                    n => format!("Return: {n} sends"),
                })
            } else if tr.lane.sends.is_empty() {
                Some("+ Sends".into())
            } else {
                Some(format!("Sends: {}", tr.lane.sends.len()))
            },
            insert_count: tr.lane.inserts.len(),
            insert_first: st.insert_first(tr.id, tr.lane.inserts.len()),
            inserts: [0, 1, 2].map(|i| {
                let i = st.insert_first(tr.id, tr.lane.inserts.len()) + i;
                tr.lane.inserts.get(i).map(|_| {
                    let bad = tr.lane.hosted_at(i).is_some_and(|h| !h.problem.is_empty());
                    if tr.lane.insert_off.get(i).copied().unwrap_or(false)
                        || tr.lane.insert_disabled.get(i).copied().unwrap_or(false)
                        || bad
                    {
                        format!("{} (off)", tr.lane.insert_label(i))
                    } else {
                        tr.lane.insert_label(i)
                    }
                })
            }),
            in_text: if is_master {
                "Tracks".into()
            } else if is_folder {
                "Group".into()
            } else if tr.lane.is_return {
                "Sends".into() // a Return is fed by the sends of other tracks, not by an input device
            } else if matches!(tr.kind, RowKind::Midi) {
                "All MIDI".into()
            } else if st.input_channels == 0 {
                "No device".into()
            } else if tr.lane.input.stereo {
                format!(
                    "In {}+{}",
                    tr.lane.input.channel + 1,
                    tr.lane.input.channel + 2
                )
            } else {
                format!("In {}", tr.lane.input.channel + 1)
            },
            out_text: if is_master {
                "Device".into()
            } else if tr.parent.is_some() {
                st.tracks[tr.parent.unwrap()].header.name.clone()
            } else {
                "Master".into()
            },
            pan: h.pan,
            fader: h.volume,
            show_arm: h.show_arm && !tr.lane.is_return,
            armed: h.armed && !tr.lane.is_return,
            mute: h.mute,
            solo: h.solo,
            level: if is_master {
                st.meter
            } else {
                track_meter.level
            },
            hold: if is_master {
                st.meter_hold
            } else {
                track_meter.hold
            },
            clip: if is_master {
                st.meter_clip
            } else {
                track_meter.clip
            },
            insert: false,
            arm_disabled: false,
            bypass_on: false,
            bypass_disabled: false,
        };
        if is_master {
            master = s;
        } else {
            strips.push(s);
        }
    }
    // every Mixer Insert, empty ones too: the Inserts in view instead of the track strips; the Master stays
    if st.all_inserts {
        let first = st.inserts.first.max(1);
        let vis = crate::insert_mixer::visible_count(vw() - side_w());
        let strips = (first..first + vis)
            .filter(|n| *n <= yamaar_model::inserts::MAX_INSERT)
            .map(|n| insert_strip(st, n))
            .collect();
        return (strips, master);
    }
    // the Inserts in use follow the tracks (ADR-0020)
    strips.extend(st.studio_inserts().into_iter().map(|n| insert_strip(st, n)));
    // the Mixer scrolls like the Inserts view (same strip width, same visible-count formula) once there are more
    // Studio tracks than fit left of the Master strip; `mixer_scroll_clamped` is this view's own scroll position
    // ("first Studio Mixer strip shown"), independent of `inserts.first` (ADR-0001/0004).
    let vis = crate::insert_mixer::visible_count(vw() - side_w()) as usize;
    let first = st.mixer_scroll_clamped(vis);
    strips = strips.into_iter().skip(first).take(vis).collect();
    (strips, master)
}

/// Piano-roll state of the selected clip (the demo's Bassline); velocities follow the original's demo pattern
/// (fitted to the capture: 108 on the first two hits of a bar, 94 on the rest).
/// Index of the clip the MIDI Editor shows: the selected MIDI clip, else the demo's Bass clip.
pub fn editor_clip_index(st: &StudioState) -> Option<usize> {
    let midi_row = |row: usize| {
        st.tracks
            .get(row)
            .is_some_and(|t| t.kind == crate::arrangement::RowKind::Midi)
    };
    st.clips
        .iter()
        .position(|c| c.selected && midi_row(c.row))
        .or_else(|| st.clips.iter().position(|c| c.row == 3 && midi_row(3)))
}

/// Index of the audio clip the Audio Editor edits: the first selected clip on an audio row.
pub fn audio_clip_index(st: &StudioState) -> Option<usize> {
    st.clips.iter().position(|c| {
        c.selected
            && c.pattern == 0
            && st
                .tracks
                .get(c.row)
                .is_some_and(|t| t.kind == crate::arrangement::RowKind::Audio)
    })
}

pub fn project_bpm(st: &StudioState) -> f64 {
    st.header.bpm.parse::<f64>().unwrap_or(120.0).max(1.0)
}

/// The pieces `clip` plays: its own edit, or (with the file's length known) the whole played part of the file.
pub fn effective_audio_edit(
    st: &StudioState,
    clip: &crate::arrangement::ArrClip,
) -> Option<crate::arrangement::AudioEdit> {
    if let Some(e) = &clip.audio_edit {
        return Some(e.clone());
    }
    let (id, fw) = st.audioed.wave.as_ref()?;
    if *id != clip.id {
        return None;
    }
    let bpm = project_bpm(st);
    let from = (clip.trim_beats * 60.0 / bpm).max(0.0);
    let played = st.content_between(clip, clip.start, clip.start + clip.length);
    let to = (from + played * 60.0 / bpm).min(fw.duration);
    Some(crate::arrangement::AudioEdit {
        segments: if to > from { vec![(from, to)] } else { vec![] },
        ..Default::default()
    })
}

pub fn audio_editor_state(st: &StudioState) -> AudioEditorState {
    let clip = audio_clip_index(st).and_then(|i| st.clips.get(i));
    let ed = &st.audioed;
    AudioEditorState {
        clip_name: clip.map(|c| c.name.clone()),
        inspector_tab: ed.inspector_tab,
        inspector_shown: ed.inspector_shown,
        edit: clip.and_then(|c| effective_audio_edit(st, c)),
        wave: clip.and_then(|c| {
            ed.wave
                .as_ref()
                .filter(|(id, _)| *id == c.id)
                .map(|(_, w)| w.clone())
        }),
        wave_note: clip
            .filter(|c| c.id == ed.note_clip)
            .map(|_| ed.wave_note.clone())
            .unwrap_or_default(),
        sel: ed.sel,
        view: ed.view,
        can_paste: !ed.clipboard.is_empty()
            && clip.is_some_and(|c| {
                ed.clipboard_file
                    .as_ref()
                    .zip(ed.wave.as_ref().filter(|(id, _)| *id == c.id))
                    .is_some_and(|(a, (_, w))| std::sync::Arc::ptr_eq(a, &w.peaks))
            }),
        can_undo: st.header.can_undo,
        can_redo: st.header.can_redo,
        bpm: project_bpm(st),
        sig: i64::from(st.view.sig_num.max(1)),
        spectral: ed.spectral,
        spectrum: clip.and_then(|c| {
            let e = effective_audio_edit(st, c)?;
            ed.spectrum
                .as_ref()
                .filter(|s| s.clip == c.id && s.edit == e && (s.bpm - project_bpm(st)).abs() < 1e-9)
                .map(|s| s.data.clone())
        }),
        spectrum_busy: ed.spectrum_busy,
        marker: ed.marker,
        hover: ed.hover,
        gesture: ed.gesture,
        detecting: ed.detecting,
        playing: ed.playing,
        looping: ed.looping,
        field: ed.field.clone(),
        pop: ed.pop,
        zone: {
            let z = audio_zone_rect(st);
            (z.w, z.h)
        },
        insert_slot: true,
        insert_value: clip.map_or(0, |c| {
            st.inserts.clip_insert.get(&c.id).copied().unwrap_or(0)
        }),
        insert_editing: match (&st.inserts.edit, clip) {
            (Some(e), Some(c)) if e.target == crate::insert_selector::Target::Clip(c.id) => {
                Some(e.text.clone())
            }
            _ => None,
        },
        arrange_playhead: clip.and_then(|c| {
            let b = st.view.playhead_beats;
            (b >= c.start && b <= c.start + c.length).then(|| {
                let played = st.content_between(c, c.start, b);
                (played * 60.0 / project_bpm(st), st.header.playing)
            })
        }),
    }
}

/// `MockProject::lengthBeats`: `timelineBars` (1000) bars of the time signature.
pub fn timeline_beats(st: &StudioState) -> f64 {
    1000.0 * f64::from(st.view.sig_num.max(1))
}

/// What the MIDI Editor edits now: a MIDI clip, or the selected channel of the selected pattern.
pub fn editor_target(st: &StudioState) -> Option<crate::pianoroll::EditTarget> {
    use crate::pianoroll::EditTarget;
    let pattern = || {
        let pat = st.rack.pattern()?;
        let channel = st.rack.selected_channel;
        st.rack.channels.iter().find(|c| c.id == channel)?;
        Some(EditTarget::Pattern {
            id: pat.id,
            channel,
        })
    };
    // a selected MIDI clip wins; else a selected pattern clip, or a channel opened from the Beat Station
    let midi_selected = st.clips.iter().any(|c| {
        c.selected
            && st
                .tracks
                .get(c.row)
                .is_some_and(|t| t.kind == crate::arrangement::RowKind::Midi)
    });
    let wanted = st.piano_pattern || st.clips.iter().any(|c| c.selected && c.pattern != 0);
    if !midi_selected && wanted {
        if let Some(t) = pattern() {
            return Some(t);
        }
    }
    editor_clip_index(st).map(crate::pianoroll::EditTarget::Clip)
}

/// Start and length (beats) of the editor's target: a clip's place, or the whole pattern from its start.
pub fn editor_span(st: &StudioState, t: crate::pianoroll::EditTarget) -> (f64, f64) {
    use crate::pianoroll::EditTarget;
    match t {
        EditTarget::Clip(i) => st.clips.get(i).map_or((0.0, 16.0), |c| (c.start, c.length)),
        EditTarget::Pattern { id, .. } => {
            let steps = st
                .rack
                .patterns
                .iter()
                .find(|p| p.id == id)
                .map_or(16, |p| p.steps);
            (0.0, crate::rack::pattern_length_beats(steps))
        }
    }
}

/// The notes of the editor's target (empty when it has none yet).
pub fn editor_notes(
    st: &StudioState,
    t: crate::pianoroll::EditTarget,
) -> &[crate::arrangement::MidiNote] {
    use crate::pianoroll::EditTarget;
    match t {
        EditTarget::Clip(i) => st.clips.get(i).map_or(&[], |c| c.notes.as_slice()),
        EditTarget::Pattern { id, channel } => st
            .rack
            .patterns
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.notes_of(channel))
            .map_or(&[], |s| s.notes.as_slice()),
    }
}

/// A read-only clip standing for a pattern's notes, so the editor can draw them with the clip code path.
pub(super) fn pattern_view_clip(
    st: &StudioState,
    t: crate::pianoroll::EditTarget,
) -> Option<crate::arrangement::ArrClip> {
    let (start, length) = editor_span(st, t);
    Some(crate::arrangement::ArrClip {
        id: 0,
        origin: 0,
        trim_beats: 0.0,
        row: 0,
        start,
        length,
        name: String::new(),
        wave_seed: 0,
        selected: false,
        notes: editor_notes(st, t).to_vec(),
        source: None,
        pattern: 0,
        controls: Vec::new(),
        audio_edit: None,
    })
}

pub fn piano_roll_state(st: &StudioState) -> PianoRollState {
    use crate::pianoroll::{EdGhost, EditTarget, PropsView};
    let target = editor_target(st);
    let idx = match target {
        Some(EditTarget::Clip(i)) => Some(i),
        _ => None,
    };
    let pattern_clip = target.and_then(|t| match t {
        EditTarget::Pattern { .. } => pattern_view_clip(st, t),
        EditTarget::Clip(_) => None,
    });
    let clip: Option<&crate::arrangement::ArrClip> = match target {
        Some(EditTarget::Clip(i)) => st.clips.get(i),
        Some(EditTarget::Pattern { .. }) => pattern_clip.as_ref(),
        None => None,
    };
    let pe = &st.piano;
    let sel: &[usize] = if pe.target == target {
        &pe.selected
    } else {
        &[]
    };
    let flats = pe.flat_names();
    let sig = st.view.sig_num.max(1);
    let notes: Vec<EdNote> = clip
        .map(|cl| {
            cl.notes
                .iter()
                .enumerate()
                .map(|(i, n)| EdNote {
                    pitch: n.pitch,
                    start: n.start,
                    length: n.length,
                    velocity: ((n.velocity * 127.0).round() as i32).clamp(1, 127),
                    selected: sel.contains(&i),
                })
                .collect()
        })
        .unwrap_or_default();
    // ghost notes: the other MIDI clips of the chosen tracks at their real place on the timeline
    let mut ghosts = Vec::new();
    if let (Some(cl), true) = (clip, pe.ghost_visible && idx.is_some()) {
        for &row in &pe.ghost_rows {
            if st.tracks.get(row).map(|t| t.kind) != Some(crate::arrangement::RowKind::Midi) {
                continue;
            }
            for (i, gc) in st.clips.iter().enumerate() {
                if gc.row != row || Some(i) == idx {
                    continue;
                }
                for n in &gc.notes {
                    if n.start >= gc.length {
                        continue;
                    }
                    ghosts.push(EdGhost {
                        start: gc.start - cl.start + n.start,
                        pitch: n.pitch,
                        length: n.length.min(gc.length - n.start),
                    });
                }
            }
        }
    }
    let ghost_on = pe.ghost_visible
        && pe
            .ghost_rows
            .iter()
            .any(|&r| st.tracks.get(r).map(|t| t.kind) == Some(crate::arrangement::RowKind::Midi));
    // properties row (`PianoRollView::refreshFields`)
    let mut props = PropsView {
        editing: pe.field.as_ref().map(|(i, t, _)| (*i, t.clone())),
        ..Default::default()
    };
    let chosen: Vec<&crate::arrangement::MidiNote> = clip
        .map(|cl| {
            let mut ix: Vec<usize> = sel
                .iter()
                .copied()
                .filter(|&i| i < cl.notes.len())
                .collect();
            ix.sort_unstable();
            ix.dedup();
            ix.into_iter().map(|i| &cl.notes[i]).collect()
        })
        .unwrap_or_default();
    let pname = |p: i32| yamaar_midi::names::note_name(p, flats);
    if let Some(n) = chosen.first() {
        props.editable = true;
        props.values = [
            fmt_time(n.start, sig, false),
            fmt_time(n.start + n.length, sig, false),
            fmt_time(n.length, sig, true),
            if chosen.len() == 1 {
                pname(n.pitch)
            } else {
                format!("{}+", pname(n.pitch))
            },
            ((n.velocity * 127.0).round() as i32)
                .clamp(1, 127)
                .to_string(),
        ];
        let lo = chosen.iter().map(|n| n.pitch).min().unwrap_or(0);
        let hi = chosen.iter().map(|n| n.pitch).max().unwrap_or(0);
        let vel =
            |n: &crate::arrangement::MidiNote| ((n.velocity * 127.0).round() as i32).clamp(1, 127);
        let (vlo, vhi) = (
            chosen.iter().map(|n| vel(n)).min().unwrap_or(1),
            chosen.iter().map(|n| vel(n)).max().unwrap_or(1),
        );
        let mut t = format!(
            "{} {}   {}{}",
            chosen.len(),
            if chosen.len() == 1 { "note" } else { "notes" },
            pname(lo),
            if hi != lo {
                format!(" \u{2013} {}", pname(hi))
            } else {
                String::new()
            }
        );
        if chosen.len() >= 2 {
            let chord =
                yamaar_midi::chords::chord_name(chosen.iter().map(|n| n.pitch).collect(), flats);
            t.push_str(&format!(
                "   Chord {}",
                if chord.is_empty() {
                    "\u{2014}".to_string()
                } else {
                    chord
                }
            ));
        }
        t.push_str(&format!(
            "   Velocity {vlo}{}",
            if vhi != vlo {
                format!(" \u{2013} {vhi}")
            } else {
                String::new()
            }
        ));
        props.status = t;
    } else {
        props.values = std::array::from_fn(|_| "-".to_string());
        if let Some(cl) = clip {
            let ctl = if cl.controls.is_empty() {
                String::new()
            } else {
                format!(", {} controller events", cl.controls.len())
            };
            props.status = format!(
                "{} notes{ctl}   Key {}",
                cl.notes.len(),
                yamaar_midi::scales::key_name(&pe.key(), flats)
            );
        }
    }
    PianoRollState {
        notes,
        key_name: yamaar_midi::scales::key_name(&pe.key(), flats),
        ppb: pe.ppb,
        top_pitch: pe.top_pitch(),
        playhead: clip.map_or(0.0, |c| st.view.playhead_beats - c.start),
        grid_label: crate::pianoroll::GRIDS[pe.grid_idx.min(13)].0.into(),
        insert_label: pe.insert_label(),
        clip_len: clip.map_or(16.0, |c| c.length),
        scroll_off: pe.scroll_off(),
        tool: pe.tool,
        marquee: if pe.target == target {
            pe.marquee
        } else {
            None
        },
        lane: crate::pianoroll_lane::LaneState {
            kind: st.piano_lane.0,
            number: st.piano_lane.1,
            custom: st.piano_custom,
            controls: clip
                .map(|cl| {
                    cl.controls
                        .iter()
                        .map(|e| crate::pianoroll_lane::EdControl {
                            kind: e.kind,
                            number: e.number,
                            beat: e.beat,
                            value: e.value,
                            selected: st.piano_ctl_sel == Some(e.id),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        },
        scroll_x: pe.scroll_x,
        content_beats: timeline_beats(st),
        key: pe.scale_active().then(|| pe.key()),
        key_root: pe.key_root,
        flats,
        scale_snap: pe.scale_snap,
        ghosts,
        ghost_alpha: pe.ghost_opacity,
        ghost_on,
        audition: pe.audition,
        follow: pe.follow,
        props,
        hover_pitch: pe.hover_pitch,
        lit_pitch: pe.aud_pitch,
        has_clip: clip.is_some(),
    }
}

pub(super) fn colour_u32(c: Color) -> u32 {
    ((c.a as u32) << 24) | ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32
}

/// What the Beat Station paints for the studio's rack.
pub fn beat_station_view(st: &StudioState) -> BeatStationState {
    let r = &st.rack;
    let pat = r.pattern();
    let steps = pat.map_or(16, |p| p.steps);
    let channels: Vec<RackChannel> = r
        .channels
        .iter()
        .map(|c| RackChannel {
            name: c.name.clone(),
            colour: Color::argb(c.colour),
            steps: (0..steps).map(|k| r.step(c.id, k)).collect(),
            volume: (c.volume / 1.25).clamp(0.0, 1.0),
            pan: c.pan,
            mute: c.mute,
            solo: c.solo,
            route: if c.insert > 0 {
                format!("Insert {}", c.insert)
            } else {
                st.tracks
                    .iter()
                    .find(|t| t.id == c.route_track && c.route_track > 0)
                    .map_or("Master".to_string(), |t| t.header.name.clone())
            },
            insert: c.insert,
            insert_editing: match &st.inserts.edit {
                Some(e) if e.target == crate::insert_selector::Target::Channel(c.id) => {
                    Some(e.text.clone())
                }
                _ => None,
            },
            notes: pat
                .and_then(|p| p.notes_of(c.id))
                .map(|s| {
                    s.notes
                        .iter()
                        .map(|n| (n.start, n.length, n.pitch, n.velocity))
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect();
    BeatStationState {
        pattern_name: pat.map_or(String::new(), |p| p.name.clone()),
        pattern_colour: pat.map_or(TRACK_COLOURS[0], |p| Color::argb(p.colour)),
        steps,
        channels,
        selected: r.channel_row().unwrap_or(0),
        patterns: r
            .patterns
            .iter()
            .map(|p| (p.name.clone(), Color::argb(p.colour)))
            .collect(),
        selected_pattern: r.pattern_index().unwrap_or(0),
        selected_step: r.selected_step,
        play_step: if st.header.playing {
            Some(((st.view.playhead_beats.max(0.0) * 4.0) as usize) % steps.max(1))
        } else {
            None
        },
        scroll_step: st.rack_scroll,
        insert_slot: true,
        loop_pattern: st.pattern_mode,
        scroll_y: st.rack_scroll_y,
        chip_scroll: st.rack_chip_scroll,
    }
}

/// Text of the compressor's sidechain button ("SC: Off", "SC: Kick", "SC: Kick (off)") for the selected insert.
/// Live meters of insert `slot` of the selected track (silent when the engine reports none).
pub(super) fn selected_fx_meter(st: &StudioState, slot: usize) -> FxMeterState {
    shown_strip_id(st)
        .and_then(|id| st.fx_meters.get(&(id, slot)))
        .copied()
        .unwrap_or_default()
}

/// Live spectrum of insert `slot` of the selected track (empty when the engine reports none).
pub(super) fn selected_fx_spectrum(st: &StudioState, slot: usize) -> Vec<f32> {
    shown_strip_id(st)
        .and_then(|id| st.fx_spectra.get(&(id, slot)))
        .cloned()
        .unwrap_or_default()
}

pub(super) fn sidechain_label(st: &StudioState, slot: usize) -> String {
    let (id, on) = match st.fx_insert() {
        Some(n) => {
            let keys = st.inserts.record(n).effect_keys;
            (keys.get(slot).copied().unwrap_or(-1), true)
        }
        None => match st.tracks.iter().find(|t| t.header.selected) {
            Some(tr) => tr.lane.sc_of(slot),
            None => return String::new(),
        },
    };
    if id < 0 {
        return "SC: Off".into();
    }
    let name = st
        .tracks
        .iter()
        .find(|t| t.id == id)
        .map_or("(missing)", |t| t.header.name.as_str());
    format!("SC: {}{}", name, if on { "" } else { " (off)" })
}

pub(super) fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}
