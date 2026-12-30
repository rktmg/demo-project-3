//! Per-track writers used by the write-back: icon, automation points, assets, inserts, sends and effect lanes.

use super::*;

/// Writes a track's icon when the user changed it. `Some` glyph = its file key (or the key stays when the glyph is the type's
/// own, so a catalogue icon the app cannot draw is kept); `None` = Default (the key is removed). Returns true when changed.
pub(super) fn write_track_icon(t: &mut Track, ui: Option<Glyph>, kind: RowKind) -> bool {
    let shown = track_icon_glyph(t, kind);
    let own = match kind {
        RowKind::Folder => Glyph::Folder,
        RowKind::Midi => Glyph::Midi,
        RowKind::Master => Glyph::Master,
        RowKind::Audio => Glyph::Audio,
    };
    let want = ui.unwrap_or(own);
    if shown == want {
        return false;
    }
    // The type's own icon is the same as Default: the key is removed (an Undo of an icon change shows the type's icon again
    // and must give back a file without the key).
    if ui.is_none() || want == own {
        t.icon.clear();
    } else {
        t.icon = yamaar_ui::icon_keys::icon_key(want)
            .unwrap_or("")
            .to_string();
    }
    true
}

/// Writes the lane points into `raw[key]` (keeping each point's `curve` shape when its beat is unchanged); true if it changed.
pub(super) fn write_points(
    raw: &mut yamaar_core::Obj,
    key: &str,
    pts: &[yamaar_ui::studio::AutoPoint],
) -> bool {
    let old = read_points(raw.get(key));
    if old == pts {
        return false;
    }
    let shapes: Vec<(f64, String)> = raw
        .get(key)
        .and_then(yamaar_core::Value::as_arr)
        .map(|a| {
            a.iter()
                .filter_map(yamaar_core::Value::as_obj)
                .filter_map(|o| {
                    Some((
                        o.get("beat")?.f64_or(0.0),
                        o.get("curve")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if pts.is_empty() {
        raw.remove(key);
        return true;
    }
    let arr = pts
        .iter()
        .map(|p| {
            let mut o = yamaar_core::Obj::new();
            o.set("beat", yamaar_core::Value::Num(p.beat));
            o.set("value", yamaar_core::Value::Num(p.value as f64));
            let curve = shapes
                .iter()
                .find(|(b, _)| (b - p.beat).abs() < 1e-9)
                .map_or("linear", |s| s.1.as_str())
                .to_string();
            o.set("curve", yamaar_core::Value::Str(curve));
            yamaar_core::Value::Obj(o)
        })
        .collect();
    raw.set(key, yamaar_core::Value::Arr(arr));
    true
}

/// The project asset for an audio file (created when the project does not know it yet); returns its id.
pub(super) fn ensure_asset(p: &mut Project, path: &str) -> Result<String, String> {
    if let Some(a) = p.assets.iter().find(|a| a.path == path) {
        return Ok(a.id.clone());
    }
    let info = crate::assets::audio_info(std::path::Path::new(path))?;
    let frames = info.frames;
    let mut n = p.assets.len() + 1;
    while p.assets.iter().any(|a| a.id == format!("asset-{n}")) {
        n += 1;
    }
    let id = format!("asset-{n}");
    p.assets.push(yamaar_model::Asset {
        id: id.clone(),
        storage: "absolute".into(),
        path: path.to_string(),
        relative_path: String::new(),
        sample_rate: info.sample_rate as f64,
        duration_seconds: frames as f64 / info.sample_rate.max(1) as f64,
        channels: info.channels as i64,
        raw: yamaar_core::Obj::new(),
    });
    Ok(id)
}

/// Writes the Studio's state of stand-alone Insert `n` (fader, pan, Mute, Solo, chain bypass, effects, sends, automation) into the
/// project. Nothing happens when a track carries the number (that Insert is the track row, written with the tracks).
fn write_standalone(st: &StudioState, p: &mut Project, n: i64) {
    use yamaar_model::inserts as ins;
    if !ins::is_standalone(p, n) {
        return;
    }
    let u = st.inserts.record(n);
    // the Studio keeps f32: a value that is the project's value rounded to f32 is the project's value (nothing is rewritten)
    let cur = ins::insert_settings(p, n);
    let keep = |ui: f32, now: f64| if now as f32 == ui { now } else { f64::from(ui) };
    let s = ins::InsertSettings {
        volume: keep(u.volume, cur.volume),
        pan: keep(u.pan, cur.pan),
        mute: u.mute,
        solo: u.solo,
    };
    let _ = ins::set_insert_settings(p, n, s);
    let _ = ins::set_insert_chain_bypass(p, n, u.chain_bypass);
    // stand-alone Insert effects, sends and fader/pan automation
    let had_content = p
        .insert_channels
        .iter()
        .find(|c| c.id == n)
        .is_some_and(|c| !c.effects.is_empty() || !c.sends.is_empty() || ins::has_automation(c));
    if (!u.effect_tags.is_empty()
        || !u.send_returns.is_empty()
        || !u.volume_auto.is_empty()
        || !u.pan_auto.is_empty())
        && p.insert_channels.iter().all(|c| c.id != n)
    {
        let s = ins::insert_settings(p, n);
        let mut t = Track::new(n, &format!("Insert {n}"), TrackKind::Audio);
        t.volume = s.volume;
        t.pan = s.pan;
        t.mute = s.mute;
        t.solo = s.solo;
        p.insert_channels.push(t);
        p.insert_channels.sort_by_key(|c| c.id);
    }
    if let Some(c) = p.insert_channels.iter_mut().find(|c| c.id == n) {
        write_standalone_effects(c, &u.effect_tags, &u.effect_off);
        write_standalone_sends(c, &u.send_returns);
        write_points(&mut c.raw, "automation", &u.volume_auto);
        write_points(&mut c.raw, "panAutomation", &u.pan_auto);
    }
    // only drop the channel record when THIS pass is what emptied it (a legacy fader-only record that never had
    // effects, sends or automation is left exactly as it was, so an old file still round-trips unchanged)
    if had_content
        && u.effect_tags.is_empty()
        && u.send_returns.is_empty()
        && u.volume_auto.is_empty()
        && u.pan_auto.is_empty()
    {
        yamaar_model::strip::prune_insert(p, n);
    }
}

/// Writes the Mixer Insert state of the Studio into the project: the settings of the stand-alone Inserts (a mapped
/// Insert is the track row and was written with the tracks), their chain bypass, each clip's Insert, and each audio/MIDI track's
/// "Output to" Return track routing. A routing the model refuses is undone in the Studio and says why on the status line.
/// True when the project changed.
pub(super) fn apply_inserts(st: &mut StudioState, p: &mut Project) -> bool {
    use yamaar_model::inserts as ins;
    let before = (p.inserts.clone(), p.insert_channels.clone(), routes(p));
    let mut rerouted = false;
    // A stand-alone Insert the Studio has settings for is written first, so a clip routed to it (for instance by an undo that puts
    // the routing back) joins that Insert and never turns its own track into the strip and drops the Insert's settings.
    let known: Vec<i64> = st.inserts.records.keys().copied().collect();
    for n in known {
        write_standalone(st, p, n);
    }
    // clips first: a clip that makes a track the strip of an Insert changes which Inserts are stand-alone
    // (assigning an Insert changes a clip in place, so the places stay good for the whole loop)
    let want: Vec<(usize, i64, i64)> = p
        .clips
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == ClipKind::Audio)
        .map(|(i, c)| (i, c.id, st.inserts.clip_insert.get(&c.id).copied()))
        .map(|(i, id, n)| (i, id, n.unwrap_or(0)))
        .filter(|(i, _, n)| p.clips[*i].insert_index != *n)
        .collect();
    for (i, id, n) in want {
        if p.clips[i].insert_index == n {
            continue;
        }
        match ins::assign_clip_insert(p, id, n) {
            Ok(_) => rerouted = true,
            Err(msg) => {
                st.status_message = msg;
                let now = p.clips[i].insert_index;
                if now > 0 {
                    st.inserts.clip_insert.insert(id, now);
                } else {
                    st.inserts.clip_insert.remove(&id);
                }
            }
        }
    }
    // stand-alone Inserts: every number the project or the Studio knows about
    let mut numbers: std::collections::BTreeSet<i64> = st.inserts.records.keys().copied().collect();
    numbers.extend(p.inserts.iter().map(|r| r.index));
    numbers.extend(p.insert_channels.iter().map(|c| c.id));
    for n in numbers {
        write_standalone(st, p, n);
    }
    // Apply "Output to Insert N" (track_out_insert): each audio / MIDI track whose UI value differs from the project.
    let track_ids: Vec<i64> = p.tracks.iter().map(|t| t.id).collect();
    for &track_id in &track_ids {
        let ui_dest = st
            .inserts
            .track_out_insert
            .get(&track_id)
            .copied()
            .unwrap_or(-1);
        let proj_dest = p.track(track_id).map_or(-1, |t| t.out_insert);
        if ui_dest != proj_dest && !ins::set_track_out_insert(p, track_id, ui_dest) {
            // route refused: snap the UI back to what the project has
            let now = p.track(track_id).map_or(-1, |t| t.out_insert);
            if now < 0 {
                st.inserts.track_out_insert.remove(&track_id);
            } else {
                st.inserts.track_out_insert.insert(track_id, now);
            }
            st.status_message =
                "That routing is not allowed (the destination must be a Return track).".into();
        }
    }
    let now = routes(p);
    let changed =
        rerouted || before.0 != p.inserts || before.1 != p.insert_channels || before.2 != now;
    fill_inserts(st, p, false);
    changed
}

/// Which Insert each track carries and where its output goes, for change detection in [`apply_inserts`].
fn routes(p: &Project) -> Vec<(i64, i64, i64)> {
    let of = |t: &Track| (t.id, t.insert_number, t.out_insert);
    p.tracks.iter().map(of).collect()
}

/// Makes the track's insert effects match the UI chain (kept effects keep their settings; new ones start with the effect's default parameters).
/// Writes the UI's sends into the track (level, on / muted / pre, level automation; sends added or removed in the UI; a send
/// whose return is gone is dropped). True when the project changed.
pub(super) fn write_sends(
    t: &mut yamaar_model::Track,
    lane: &yamaar_ui::studio::TrackView,
    ids: &[i64],
) -> bool {
    if !matches!(t.kind, TrackKind::Audio | TrackKind::Midi) {
        return false;
    }
    let mut changed = false;
    let want: Vec<_> = lane
        .sends
        .iter()
        .filter(|s| ids.contains(&s.return_id))
        .collect();
    let before = t.sends.len();
    t.sends.retain(|s| want.iter().any(|w| w.id == s.id));
    changed |= t.sends.len() != before;
    for w in want {
        let level = w.level as f64;
        match t.sends.iter_mut().find(|s| s.id == w.id) {
            Some(s) => {
                if (s.level - level).abs() > 1e-6
                    || s.enabled != w.enabled
                    || s.muted != w.muted
                    || s.pre_fader != w.pre
                    || s.return_id != w.return_id
                {
                    s.level = level;
                    s.enabled = w.enabled;
                    s.muted = w.muted;
                    s.pre_fader = w.pre;
                    s.return_id = w.return_id;
                    changed = true;
                }
                changed |= write_points(&mut s.raw, "automation", &w.automation);
            }
            None => {
                let mut s = yamaar_model::Send::new(w.id, w.return_id, level, w.pre);
                s.enabled = w.enabled;
                s.muted = w.muted;
                write_points(&mut s.raw, "automation", &w.automation);
                t.sends.push(s);
                changed = true;
            }
        }
    }
    changed
}

/// Writes the shown lane (`showAutomation`, `automationLane`, `automationSendId`, `automationEffectId / Param`). A key the
/// file does not have is only added when it differs from the default. True when the project changed.
pub(super) fn write_lane_view(
    t: &mut yamaar_model::Track,
    lane: &yamaar_ui::studio::TrackView,
) -> bool {
    use yamaar_core::Value;
    use yamaar_ui::studio::AutoParam;
    let (name, send, effect, param): (&str, i64, i64, i64) = match lane.param {
        AutoParam::Volume => ("volume", -1, -1, 0),
        AutoParam::Pan => ("pan", -1, -1, 0),
        AutoParam::Send(id) => ("send", id, -1, 0),
        AutoParam::Effect { slot, param } => {
            let id = t
                .effects
                .iter()
                .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
                .nth(slot)
                .map_or(-1, |e| e.id);
            ("effect", -1, id, param as i64)
        }
    };
    let mut changed = false;
    let mut put = |raw: &mut yamaar_core::Obj, key: &str, v: Value, default: Value| {
        let now = raw.get(key).cloned().unwrap_or(default);
        if now != v {
            raw.set(key, v);
            changed = true;
        }
    };
    put(
        &mut t.raw,
        "showAutomation",
        Value::Bool(lane.show_automation),
        Value::Bool(false),
    );
    put(
        &mut t.raw,
        "automationLane",
        Value::Str(name.into()),
        Value::Str("volume".into()),
    );
    put(
        &mut t.raw,
        "automationSendId",
        Value::Num(send as f64),
        Value::Num(-1.0),
    );
    put(
        &mut t.raw,
        "automationEffectId",
        Value::Num(effect as f64),
        Value::Num(-1.0),
    );
    put(
        &mut t.raw,
        "automationEffectParam",
        Value::Num(param as f64),
        Value::Num(0.0),
    );
    changed
}

/// Writes the UI's effect lanes into each insert's `automation` (keeping each point's curve shape, other keys of a lane and
/// lanes of parameters the UI never saw cannot exist: the UI reads them all). True when the project changed.
pub(super) fn write_effect_lanes(
    t: &mut yamaar_model::Track,
    lane: &yamaar_ui::studio::TrackView,
) -> bool {
    let mut changed = false;
    for (slot, e) in t
        .effects
        .iter_mut()
        .filter(|e| e.kind != yamaar_model::EffectKind::Synth)
        .enumerate()
    {
        let mut want: Vec<&yamaar_ui::studio::EffectLane> = lane
            .effect_lanes
            .iter()
            .filter(|l| l.slot == slot && !l.points.is_empty())
            .collect();
        want.sort_by_key(|l| l.param);
        let key = if e.kind == yamaar_model::EffectKind::Plugin {
            "paramId"
        } else {
            "param"
        };
        let old: Vec<yamaar_core::Obj> = e
            .raw
            .get("automation")
            .and_then(yamaar_core::Value::as_arr)
            .into_iter()
            .flatten()
            .filter_map(yamaar_core::Value::as_obj)
            .cloned()
            .collect();
        let same = old.len() == want.len()
            && old.iter().zip(&want).all(|(o, w)| {
                o.get(key).map(|v| v.f64_or(-1.0)) == Some(w.param as f64)
                    && read_points(o.get("points")) == w.points
            });
        if same {
            continue;
        }
        if want.is_empty() {
            e.raw.remove("automation");
        } else {
            let arr = want
                .iter()
                .map(|w| {
                    let mut o = old
                        .iter()
                        .find(|o| o.get(key).map(|v| v.f64_or(-1.0)) == Some(w.param as f64))
                        .cloned()
                        .unwrap_or_default();
                    o.set(key, yamaar_core::Value::Num(w.param as f64));
                    write_points(&mut o, "points", &w.points);
                    yamaar_core::Value::Obj(o)
                })
                .collect();
            e.raw.set("automation", yamaar_core::Value::Arr(arr));
        }
        changed = true;
    }
    changed
}

/// The identity of an insert in the interface: the kind tag, or `plugin:<effect id>` for a hosted plug-in.
/// Writes stand-alone Insert channel `t`'s effect chain from `tags`/`off` (built-in effects only: "eq", "compressor",
/// "reverb", "delay", "tune"; an unknown tag is dropped). Matches the existing chain by position: the same kind at a
/// position keeps its id and parameters (so a drag reorder, done elsewhere, would not reset anything); a position whose
/// kind changed, or a new position, gets a fresh id and the effect's default parameters (the same ones a Studio track's
/// Device tab would start it with). Sidechain routing and hosted (VST3/AU) plug-ins are not offered on a stand-alone
/// Insert yet. True when the chain changed.
pub(super) fn write_standalone_effects(
    t: &mut yamaar_model::Track,
    tags: &[String],
    off: &[bool],
) -> bool {
    use yamaar_model::Effect;
    let have: Vec<String> = t.effects.iter().map(insert_tag).collect();
    let bypass_now: Vec<bool> = t.effects.iter().map(|e| e.bypassed).collect();
    let want_off: Vec<bool> = (0..tags.len())
        .map(|i| off.get(i).copied().unwrap_or(false))
        .collect();
    if have == *tags && bypass_now == want_off {
        return false;
    }
    let mut old: Vec<Effect> = std::mem::take(&mut t.effects);
    let mut next = old.iter().map(|e| e.id).max().unwrap_or(0) + 1;
    for tag in tags {
        let found = old.iter().position(|e| insert_tag(e) == *tag);
        if let Some(i) = found {
            t.effects.push(old.remove(i));
        } else if yamaar_model::EffectKind::from_tag(tag)
            != yamaar_model::EffectKind::Other(tag.clone())
        {
            let params = yamaar_dsp::params::default_params(tag)
                .unwrap_or_default()
                .into_iter()
                .map(f64::from)
                .collect();
            let mut e = Effect::new(next, yamaar_model::EffectKind::from_tag(tag), params);
            e.name = yamaar_ui::studio::insert_name(tag).to_string();
            next += 1;
            t.effects.push(e);
        }
    }
    for (i, e) in t.effects.iter_mut().enumerate() {
        e.bypassed = want_off.get(i).copied().unwrap_or(false);
    }
    true
}

/// Writes stand-alone Insert channel `t`'s sends from `returns` (Return track ids, in the order the UI lists them). A
/// new id keeps an existing send to that Return (its level, pre/post and automation); a Return no longer listed loses
/// its send. A new send starts at unity, post-fader, enabled (level, pre/post and send automation are not editable
/// on a stand-alone Insert yet, see `KNOWN_LIMITATIONS.md`). True when the sends changed.
pub(super) fn write_standalone_sends(t: &mut yamaar_model::Track, returns: &[i64]) -> bool {
    use yamaar_model::Send;
    let have: Vec<i64> = t.sends.iter().map(|s| s.return_id).collect();
    if have == *returns {
        return false;
    }
    let mut old = std::mem::take(&mut t.sends);
    let mut next = old.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    for ret in returns {
        if let Some(i) = old.iter().position(|s| s.return_id == *ret) {
            t.sends.push(old.remove(i));
        } else {
            t.sends.push(Send::new(next, *ret, 1.0, false));
            next += 1;
        }
    }
    true
}

pub(super) fn insert_tag(e: &yamaar_model::Effect) -> String {
    if e.kind == yamaar_model::EffectKind::Plugin {
        yamaar_ui::studio::hosted_tag(e.id)
    } else {
        e.kind.tag().to_string()
    }
}

pub(super) fn write_inserts(
    t: &mut yamaar_model::Track,
    lane: &yamaar_ui::studio::TrackView,
) -> bool {
    let (want, off, disabled) = (&lane.inserts, &lane.insert_off, &lane.insert_disabled);
    use yamaar_model::{Effect, EffectKind};
    let have: Vec<String> = t
        .effects
        .iter()
        .filter(|e| e.kind != EffectKind::Synth)
        .map(insert_tag)
        .collect();
    let bypass_now: Vec<bool> = t
        .effects
        .iter()
        .filter(|e| e.kind != EffectKind::Synth)
        .map(|e| e.bypassed)
        .collect();
    let want_off: Vec<bool> = (0..want.len())
        .map(|i| off.get(i).copied().unwrap_or(false))
        .collect();
    let want_dis: Vec<bool> = (0..want.len())
        .map(|i| disabled.get(i).copied().unwrap_or(false))
        .collect();
    let dis_now: Vec<bool> = t
        .effects
        .iter()
        .filter(|e| e.kind != EffectKind::Synth)
        .map(|e| !e.enabled)
        .collect();
    let want_params: Vec<Vec<f64>> = (0..want.len())
        .map(|i| lane.params_of(i).into_iter().map(f64::from).collect())
        .collect();
    let params_now: Vec<Vec<f64>> = t
        .effects
        .iter()
        .filter(|e| e.kind != EffectKind::Synth)
        .map(|e| e.params.clone())
        .collect();
    let params_same = have == *want
        && params_now
            .iter()
            .zip(&want_params)
            .all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6));
    let want_sc: Vec<(i64, bool)> = (0..want.len())
        .map(|i| {
            if want[i] == "compressor" {
                lane.sc_of(i)
            } else {
                (-1, true)
            }
        })
        .collect();
    let sc_now: Vec<(i64, bool)> = t
        .effects
        .iter()
        .filter(|e| e.kind != EffectKind::Synth)
        .map(sidechain_of)
        .collect();
    if have == *want
        && bypass_now == want_off
        && dis_now == want_dis
        && params_same
        && sc_now == want_sc
    {
        return false;
    }
    let mut old: Vec<Effect> = std::mem::take(&mut t.effects);
    let mut next = old
        .iter()
        .map(|e| e.id)
        .chain(lane.hosted.iter().map(|h| h.effect_id))
        .max()
        .unwrap_or(0)
        + 1;
    for e in old.iter().filter(|e| e.kind == EffectKind::Synth) {
        t.effects.push(e.clone());
    }
    let mut placed: Vec<usize> = Vec::new(); // which `want` position each non-synth effect came from
                                             // the record an insert keeps is the next one of its kind at or after the previous match, so removing one of several
                                             // equal effects removes that very record (ids and other data stay with their insert); a reorder falls back to the first
    let mut floor = 0usize; // original index (in `old` before removals) of the last match
    let orig: Vec<usize> = (0..old.len()).collect();
    let mut orig = orig;
    for (wi, tag) in want.iter().enumerate() {
        placed.push(wi);
        let found = old
            .iter()
            .enumerate()
            .position(|(i, e)| insert_tag(e) == *tag && orig[i] >= floor)
            .or_else(|| old.iter().position(|e| insert_tag(e) == *tag));
        if let Some(i) = found {
            floor = orig[i];
            orig.remove(i);
            t.effects.push(old.remove(i));
        } else if let Some(id) = yamaar_ui::studio::hosted_id(tag) {
            // a hosted plug-in added in the interface: its project effect is made now (the scan list gate applies)
            let made = lane
                .hosted
                .iter()
                .find(|h| h.effect_id == id)
                .ok_or_else(|| "the insert has no plug-in description".to_string())
                .and_then(|h| crate::plugins::ensure().new_effect(id, &h.uid));
            match made {
                Ok(e) => t.effects.push(e),
                Err(why) => {
                    placed.pop();
                    crate::plugins::ensure().warn(format!(
                        "could not add the plug-in to track {}: {why}",
                        t.id
                    ));
                }
            }
        } else {
            let params = yamaar_dsp::params::default_params(tag)
                .unwrap_or_default()
                .into_iter()
                .map(f64::from)
                .collect();
            let mut e = Effect::new(next, EffectKind::from_tag(tag), params);
            e.name = yamaar_ui::studio::insert_name(tag).to_string();
            next += 1;
            t.effects.push(e);
        }
    }
    for (i, e) in t
        .effects
        .iter_mut()
        .filter(|e| e.kind != EffectKind::Synth)
        .enumerate()
    {
        let i = placed[i];
        e.params = want_params[i].clone();
        e.bypassed = want_off[i];
        e.enabled = !want_dis[i];
        // a compressor and a hosted plug-in with a key input share the same record
        if matches!(e.kind, EffectKind::Compressor | EffectKind::Plugin) {
            let (id, on) = want_sc[i];
            if id >= 0 {
                let mut o = yamaar_core::Obj::new();
                o.set("track", yamaar_core::Value::Num(id as f64));
                o.set("enabled", yamaar_core::Value::Bool(on));
                e.raw.set("sidechain", yamaar_core::Value::Obj(o));
            } else {
                e.raw.remove("sidechain");
            }
        }
    }
    true
}
