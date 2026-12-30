//! Project -> Studio UI state: tracks, lanes, automation points, inserts and clip links.

use super::*;

/// Studio window state showing `p`: tracks, clips, tempo, loop, playhead and project name come from the project; the
/// remaining chrome (browser, mixer page ...) is still the demo's.
pub fn studio_from_project(p: &Project) -> StudioState {
    let mut st = demo_state();
    st.project_backed = true;
    st.lane_silence = yamaar_model::lanes::any_mute_or_solo(p);
    let mut index_of = std::collections::HashMap::new();
    let mut tracks: Vec<StudioTrack> = Vec::new();
    let mut master: Option<StudioTrack> = None;
    for t in &p.tracks {
        let kind = match t.kind {
            TrackKind::Audio | TrackKind::Pattern | TrackKind::Return => RowKind::Audio,
            TrackKind::Midi => RowKind::Midi,
            TrackKind::Folder => RowKind::Folder,
            TrackKind::Master => RowKind::Master,
            TrackKind::Other(_) => RowKind::Audio,
        };
        let colour = Color::argb(t.colour);
        let parent = index_of.get(&t.parent_id).copied();
        let icon = track_icon_glyph(t, kind);
        let header = TrackHeaderState {
            name: t.name.clone(),
            colour,
            parent_colour: parent.map(|i: usize| tracks[i].header.colour),
            selected: t.id == p.settings.selected_track_id,
            armed: t.armed,
            mute: t.mute,
            solo: t.solo,
            show_arm: matches!(t.kind, TrackKind::Audio | TrackKind::Midi),
            show_solo: t.kind != TrackKind::Pattern,
            volume: (t.volume as f32).clamp(0.0, 1.25),
            pan: (t.pan as f32).clamp(-1.0, 1.0),
            show_knobs: kind != RowKind::Folder && t.kind != TrackKind::Pattern,
            icon: Some(icon),
        };
        let lane = yamaar_ui::studio::TrackView {
            minimized: t.minimized && kind != RowKind::Master,
            collapsed: t.collapsed,
            show_automation: t
                .raw
                .get("showAutomation")
                .is_some_and(|v| v.bool_or(false))
                && kind != RowKind::Master,
            param: read_lane_param(t),
            volume: read_points(t.raw.get("automation")),
            pan: read_points(t.raw.get("panAutomation")),
            effect_lanes: read_effect_lanes(t),
            frozen: t.raw.get("freeze").cloned(),
            sends: t
                .sends
                .iter()
                .map(|s| yamaar_ui::studio::SendView {
                    id: s.id,
                    return_id: s.return_id,
                    level: (s.level as f32).clamp(0.0, 1.25),
                    enabled: s.enabled,
                    muted: s.muted,
                    pre: s.pre_fader,
                    automation: read_points(s.raw.get("automation")),
                })
                .collect(),
            is_return: t.kind == TrackKind::Return,
            is_pattern: t.kind == TrackKind::Pattern,
            no_sends: !matches!(t.kind, TrackKind::Audio | TrackKind::Midi),
            inserts: t
                .effects
                .iter()
                .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                .map(insert_tag)
                .collect(),
            hosted: hosted_views(t),
            fx_id_floor: t.effects.iter().map(|e| e.id).max().unwrap_or(0),
            insert_off: t
                .effects
                .iter()
                .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                .map(|e| e.bypassed)
                .collect(),
            insert_disabled: t
                .effects
                .iter()
                .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                .map(|e| !e.enabled)
                .collect(),
            insert_params: t
                .effects
                .iter()
                .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                .map(|e| e.params.iter().map(|v| *v as f32).collect())
                .collect(),
            insert_sc: t
                .effects
                .iter()
                .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                .map(sidechain_of)
                .collect(),
            input: yamaar_ui::studio::TrackInput {
                channel: t.input_channel,
                stereo: t.input_stereo,
                monitor: t.monitor_input,
            },
            midi: yamaar_ui::studio::MidiRouting {
                channel: t.midi_channel,
                input: t.midi_input.clone(),
                input_channel: t.midi_input_channel,
                output: t.midi_output.clone(),
            },
            ..Default::default()
        };
        let row = StudioTrack {
            id: t.id,
            origin: 0,
            studio_hidden: t.studio_hidden,
            header,
            kind,
            parent,
            height: if t.height >= 24.0 {
                t.height as f32
            } else {
                72.0
            },
            lane,
        };
        if kind == RowKind::Master {
            master = Some(row);
        } else {
            index_of.insert(t.id, tracks.len());
            tracks.push(row);
        }
    }
    let master = master.unwrap_or_else(|| {
        let mut m = demo_state()
            .tracks
            .pop()
            .expect("demo state ends with Master");
        m.id = -1;
        m
    });
    tracks.push(master);
    clear_dangling_sidechains(&mut tracks);
    let mut clips = Vec::new();
    // clips that belong to no track (Unassigned content, ADR-0004): carried in `parked_clips` with no Studio track row
    let mut orphans: Vec<ArrClip> = Vec::new();
    for c in &p.clips {
        let row = index_of.get(&c.track_id).copied().unwrap_or(usize::MAX);
        let target = if row == usize::MAX {
            let (file, missing) = match c.kind {
                ClipKind::Pattern | ClipKind::Automation | ClipKind::Midi => (None, false),
                _ => {
                    let asset = p.assets.iter().find(|a| a.id == c.asset_id);
                    // gone from the project, or a plain path that is not on disk (a relative path needs the project's folder, which
                    // the view does not know: it is not judged here)
                    let missing = match asset {
                        None => !c.asset_id.is_empty(),
                        Some(a) => {
                            !a.path.is_empty()
                                && a.relative_path.is_empty()
                                && !std::path::Path::new(&a.path).exists()
                        }
                    };
                    (asset.map(|a| a.path.clone()), missing)
                }
            };
            st.unassigned_meta
                .insert(c.id, yamaar_ui::studio::UnassignedMeta { file, missing });
            &mut orphans
        } else {
            &mut clips
        };
        target.push(ArrClip {
            id: c.id,
            origin: 0,
            trim_beats: if matches!(c.kind, ClipKind::Pattern | ClipKind::Automation) {
                pattern_offset(c)
            } else {
                c.source_offset_seconds * p.settings.bpm.max(1.0) / 60.0
            },
            row,
            start: c.start,
            length: c.length,
            name: if c.name.is_empty() {
                "Clip".into()
            } else {
                c.name.clone()
            },
            wave_seed: (c.id % 97) as i32,
            selected: false,
            notes: if c.kind == ClipKind::Midi {
                c.notes
                    .iter()
                    .map(|n| MidiNote {
                        pitch: n.pitch as i32,
                        start: n.start,
                        length: n.length,
                        velocity: n.velocity as f32,
                    })
                    .collect()
            } else {
                Vec::new()
            },
            source: None,
            pattern: if c.kind == ClipKind::Automation {
                yamaar_ui::song::AUTOMATION
            } else {
                pattern_of(c)
            },
            controls: controls_to_ui(c),
            audio_edit: audio_edit_to_ui(c),
        });
    }
    st.tracks = tracks;
    st.clips = clips;
    st.parked_clips = orphans;
    st.rack = crate::rack_io::read_rack(&p.raw);
    st.rack_scroll = 0;
    st.rack_scroll_y = 0.0;
    st.rack_chip_scroll = 0;
    st.markers = yamaar_model::markers::all(p);
    st.song = yamaar_ui::song::SongView::of(p);
    st.project_name = p.name.clone();
    st.status_message = format!("Workspace: \"{}\".", p.name);
    st.header.project_name = p.name.clone();
    st.header.bpm = format!("{:.2}", p.settings.bpm);
    st.header.signature = format!("{}/{}", p.settings.sig_num, p.settings.sig_den);
    st.header.loop_on = p.settings.loop_on;
    st.header.metronome_on = p.settings.metronome_on;
    st.header.count_in_bars = p.settings.count_in_bars;
    st.header.midi_replace = p.settings.midi_replace;
    super::key::key_to_ui(&p.settings, &mut st.piano);
    st.view.sig_num = p.settings.sig_num.max(1) as i32;
    st.view.loop_on = p.settings.loop_on;
    st.view.loop_start = p.settings.loop_start;
    st.view.loop_end = p.settings.loop_end;
    st.view.playhead_beats = p.settings.playhead_beats.max(0.0);
    st.track_zoom = p.settings.track_height_zoom as f32;
    // `MockProject::extentBeats`: at least 1000 bars, not just the last clip plus a few beats (that floor used to put
    // the "beyond the end" overlay right around bar 9 for an ordinary project, darkening every bar after it).
    st.view.extent_beats = yamaar_ui::arrangement::extent_beats(&st.clips, st.view.sig_num);
    st.selected_track_name = p
        .tracks
        .iter()
        .find(|t| t.id == p.settings.selected_track_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();
    fill_inserts(&mut st, p, true);
    st.refresh_position();
    st
}

/// The icon a track shows: the one the user chose when it is one of the icons the app draws, else the icon of its type
/// (JUCE's "Default"). A chosen icon the app cannot draw yet stays in the file and shows the type's icon.
pub(super) fn track_icon_glyph(t: &Track, kind: RowKind) -> Glyph {
    yamaar_ui::icon_keys::icon_from_key(&t.icon).unwrap_or(match kind {
        RowKind::Folder => Glyph::Folder,
        RowKind::Midi => Glyph::Midi,
        RowKind::Master => Glyph::Master,
        RowKind::Audio => Glyph::Audio,
    })
}

/// The live audio stream for one project.
/// Project point array (`[{beat, value, curve}]`) -> lane points.
pub(super) fn read_points(v: Option<&yamaar_core::Value>) -> Vec<yamaar_ui::studio::AutoPoint> {
    let mut out: Vec<_> = v
        .and_then(yamaar_core::Value::as_arr)
        .map(|a| {
            a.iter()
                .filter_map(yamaar_core::Value::as_obj)
                .map(|o| yamaar_ui::studio::AutoPoint {
                    beat: o.get("beat").map_or(0.0, |v| v.f64_or(0.0)).max(0.0),
                    value: (o.get("value").map_or(0.5, |v| v.f64_or(0.5)) as f32).clamp(0.0, 1.0),
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| {
        a.beat
            .partial_cmp(&b.beat)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// The hosted plug-ins of a strip; what only a running plug-in can tell (its problem, latency, parameters) is filled in later.
fn hosted_views(t: &Track) -> Vec<yamaar_ui::studio::HostedView> {
    t.effects
        .iter()
        .filter(|e| e.kind == yamaar_model::EffectKind::Plugin)
        .filter_map(|e| {
            let h = yamaar_plugin_engine::hosted_summary(e)?;
            Some(yamaar_ui::studio::HostedView {
                effect_id: e.id,
                uid: h.uid,
                name: h.name,
                vendor: h.vendor,
                instrument: h.instrument,
                format: h.format,
                problem: String::new(),
                latency_frames: None,
                latency_rate: 0,
                has_key: false,
                params: Vec::new(),
            })
        })
        .collect()
}

/// Fills the Mixer Insert state of the Studio from the project. `full`: also the user-editable part (the stand-alone
/// Insert settings and the clip routing); otherwise only what is derived from the project (which track carries which Insert,
/// which tracks play into an Insert, the highest number used), so edits the user has not applied yet are not lost.
pub fn fill_inserts(st: &mut StudioState, p: &Project, full: bool) {
    use yamaar_model::inserts as ins;
    let m = &mut st.inserts;
    m.mapped = p
        .tracks
        .iter()
        .filter(|t| t.insert_number > 0)
        .map(|t| (t.insert_number, t.id))
        .collect();
    m.used = ins::highest_used_insert(p);
    m.virtual_base = ins::virtual_base(p);
    m.feeders.clear();
    let recordable = |t: &Track| matches!(t.kind, TrackKind::Audio | TrackKind::Midi);
    for c in p.clips.iter().filter(|c| c.insert_index > 0) {
        if p.track(c.track_id).is_some_and(recordable) {
            let v = m.feeders.entry(c.insert_index).or_default();
            if !v.contains(&c.track_id) {
                v.push(c.track_id);
            }
        }
    }
    for t in p
        .tracks
        .iter()
        .filter(|t| t.out_insert > 0 && recordable(t))
    {
        if let Some(n) = p
            .track(t.out_insert)
            .map(|r| r.insert_number)
            .filter(|n| *n > 0)
        {
            let v = m.feeders.entry(n).or_default();
            if !v.contains(&t.id) {
                v.push(t.id);
            }
        }
    }
    // a plug-in that is still there keeps what was read from it
    let mut seen = std::mem::take(&mut m.hosted);
    for c in &p.insert_channels {
        let mut now = hosted_views(c);
        for h in &mut now {
            let old = seen.get_mut(&c.id).and_then(|v| {
                let at = v
                    .iter()
                    .position(|o| (o.effect_id, &o.uid) == (h.effect_id, &h.uid))?;
                Some(v.swap_remove(at))
            });
            if let Some(o) = old {
                *h = o;
            }
        }
        if !now.is_empty() {
            m.hosted.insert(c.id, now);
        }
    }
    // Always refresh track_out_insert from the project (derived from track.out_insert; not part of undo by itself).
    m.track_out_insert.clear();
    for t in p.tracks.iter().filter(|t| t.out_insert > 0) {
        m.track_out_insert.insert(t.id, t.out_insert);
    }
    if !full {
        return;
    }
    m.records.clear();
    fn chain(c: &Track) -> impl Iterator<Item = &yamaar_model::Effect> {
        c.effects
            .iter()
            .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
    }
    let ui_of = |s: ins::InsertSettings, c: Option<&Track>| yamaar_ui::insert_mixer::InsertUi {
        volume: s.volume as f32,
        pan: s.pan as f32,
        mute: s.mute,
        solo: s.solo,
        chain_bypass: c.is_some_and(|c| yamaar_model::raw::get_bool(&c.raw, "chainBypass", false)),
        effects: c
            .map(|c| {
                c.effects
                    .iter()
                    .map(|e| {
                        if e.bypassed || !e.enabled {
                            format!("{} (off)", e.name)
                        } else {
                            e.name.clone()
                        }
                    })
                    .collect()
            })
            .unwrap_or_default(),
        sends: c.map_or(0, |c| c.sends.len()),
        effect_tags: c
            .map(|c| {
                c.effects
                    .iter()
                    .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                    .map(insert_tag)
                    .collect()
            })
            .unwrap_or_default(),
        effect_off: c
            .map(|c| {
                c.effects
                    .iter()
                    .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                    .map(|e| e.bypassed)
                    .collect()
            })
            .unwrap_or_default(),
        effect_disabled: c
            .map(|c| chain(c).map(|e| !e.enabled).collect())
            .unwrap_or_default(),
        effect_params: c
            .map(|c| {
                chain(c)
                    .map(|e| e.params.iter().map(|v| *v as f32).collect())
                    .collect()
            })
            .unwrap_or_default(),
        effect_keys: c
            .map(|c| {
                chain(c)
                    .map(|e| e.sidechain_source().unwrap_or(-1))
                    .collect()
            })
            .unwrap_or_default(),
        send_returns: c
            .map(|c| c.sends.iter().map(|s| s.return_id).collect())
            .unwrap_or_default(),
        volume_auto: c
            .map(|c| read_points(c.raw.get("automation")))
            .unwrap_or_default(),
        pan_auto: c
            .map(|c| read_points(c.raw.get("panAutomation")))
            .unwrap_or_default(),
    };
    for r in &p.inserts {
        if ins::is_standalone(p, r.index) && p.insert_channels.iter().all(|c| c.id != r.index) {
            let u = ui_of(r.settings, None);
            if !u.is_default() {
                m.records.insert(r.index, u);
            }
        }
    }
    for c in &p.insert_channels {
        if ins::is_standalone(p, c.id) {
            let s = ins::insert_settings(p, c.id);
            let u = ui_of(s, Some(c));
            if !u.is_default() {
                m.records.insert(c.id, u);
            }
        }
    }
    m.clip_insert = p
        .clips
        .iter()
        .filter(|c| c.insert_index > 0 && c.kind == ClipKind::Audio)
        .map(|c| (c.id, c.insert_index))
        .collect();
}

/// The automation lanes of the insert effects (`effects[].automation` = `[{param, points: [...]}]`), slot = place among
/// the non-Synth effects.
/// Which lane the arrangement shows under the track (`automationLane` + the send / effect it names). A lane whose send or
/// effect parameter is gone shows the volume lane, as the original's loader does.
pub(super) fn read_lane_param(t: &yamaar_model::Track) -> yamaar_ui::studio::AutoParam {
    use yamaar_ui::studio::AutoParam;
    let key = t.raw.get("automationLane").and_then(|v| v.as_str());
    match key {
        Some("pan") => AutoParam::Pan,
        Some("send") => {
            let id = t.raw.get("automationSendId").map_or(-1, |v| v.i64_or(-1));
            if t.sends.iter().any(|s| s.id == id) {
                AutoParam::Send(id)
            } else {
                AutoParam::Volume
            }
        }
        Some("effect") => {
            let id = t.raw.get("automationEffectId").map_or(-1, |v| v.i64_or(-1));
            let param = t
                .raw
                .get("automationEffectParam")
                .map_or(0, |v| v.i64_or(0));
            let slot = t
                .effects
                .iter()
                .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                .position(|e| e.id == id);
            match slot {
                Some(slot) if param >= 0 => AutoParam::Effect {
                    slot,
                    param: param as usize,
                },
                _ => AutoParam::Volume,
            }
        }
        _ => AutoParam::Volume,
    }
}

pub(super) fn read_effect_lanes(t: &yamaar_model::Track) -> Vec<yamaar_ui::studio::EffectLane> {
    let mut out = Vec::new();
    for (slot, e) in t
        .effects
        .iter()
        .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
        .enumerate()
    {
        for lane in e
            .raw
            .get("automation")
            .and_then(yamaar_core::Value::as_arr)
            .into_iter()
            .flatten()
            .filter_map(yamaar_core::Value::as_obj)
        {
            // a hosted plug-in's lane is keyed by the plug-in's parameter id, a built-in effect's by its parameter index
            let key = if e.kind == yamaar_model::EffectKind::Plugin {
                "paramId"
            } else {
                "param"
            };
            let Some(param) = lane.get(key).map(|v| v.f64_or(-1.0)).filter(|p| *p >= 0.0) else {
                continue;
            };
            let points = read_points(lane.get("points"));
            if !points.is_empty() {
                out.push(yamaar_ui::studio::EffectLane {
                    slot,
                    param: param as usize,
                    points,
                });
            }
        }
    }
    out
}
