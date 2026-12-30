//! Building a `Renderer` from a project: tracks, clips, effects, sends, plug-in delay compensation and hosted plug-ins.

use super::*;

impl<'a> Renderer<'a> {
    pub fn new(
        project: &Project,
        sources: &'a dyn SourceProvider,
        settings: &RenderSettings,
    ) -> Renderer<'a> {
        Self::new_with(project, sources, settings, None)
    }

    /// [`Renderer::new`] with a provider for the project's `plugin` effects (see [`crate::hosted`]).
    pub fn new_with(
        project: &Project,
        sources: &'a dyn SourceProvider,
        settings: &RenderSettings,
        provider: Option<&dyn PluginProvider>,
    ) -> Renderer<'a> {
        Self::build(
            project,
            settings,
            provider,
            &|id| sources.audio(id).map(Src::Borrowed),
            &|_| None, // an export or offline render never streams: it reads the whole buffer
        )
    }

    pub(super) fn build(
        project: &Project,
        settings: &RenderSettings,
        provider: Option<&dyn PluginProvider>,
        get: &dyn Fn(&str) -> Option<Src<'a>>,
        stream_of: &dyn Fn(&str) -> Option<crate::disk_stream::StreamAsset>,
    ) -> Renderer<'a> {
        // a clip routed through a Mixer Insert is rendered on the strip of that Insert (see yamaar_model::inserts)
        let fingerprint = structure_fingerprint(project);
        let lane_fingerprint = lane_fingerprint(project);
        // what the automation clips play is written into the lanes of the controls they drive (see yamaar_model::autoclip)
        let automated = yamaar_model::autoclip::resolve(project);
        let project = automated.as_ref().unwrap_or(project);
        let mut routed = yamaar_model::inserts::route_inserts(project);
        let mut live_only = None;
        if let Some(c) = settings.live_channel {
            let copy = routed.get_or_insert_with(|| project.clone());
            live_only = yamaar_model::rack_instruments::add_live_strip(
                copy,
                yamaar_model::ids::ChannelId::new(c),
            );
        }
        // `song` counts in the beats of the arrangement. Where the tempo changes, `project` has every beat moved to where it
        // stands at the first tempo (see yamaar_model::tempo), so that one tempo is right for everything below.
        let song = routed.as_ref().unwrap_or(project);
        let clock = Clock::of(song);
        let flat = clock.flatten(song);
        let project = flat.as_ref().unwrap_or(song);
        let fs = settings.sample_rate as f64;
        let bpm = project.settings.bpm;
        let mut warnings = Vec::new();
        let ctx = ProcessContext { bpm };

        // mixer gains for every track, in project order
        let (gains, unit_gains) = mixer_gains(project);
        let auto_read = project.settings.automation_read;

        let idx_of = |id: i64| project.tracks.iter().position(|t| t.id == id);
        let mut src_list: Vec<Src<'a>> = Vec::new();
        let mut src_ids: Vec<String> = Vec::new();
        let mut streams: Vec<crate::disk_stream::StreamConsumer> = Vec::new();

        let mut strips: Vec<Strip> = Vec::new();
        for (ti, t) in project.tracks.iter().enumerate() {
            let mut fx = Vec::new();
            let mut declared_instr = false;
            let mut ui_index = 0usize;
            // a frozen track plays its rendered audio clip only: the inserts and the instrument are already in that audio
            let frozen = t.is_frozen();
            let own_effects: &[yamaar_model::Effect] = if frozen { &[] } else { &t.effects };
            for e in own_effects {
                let this_ui = ui_index;
                if e.kind != yamaar_model::EffectKind::Synth {
                    ui_index += 1;
                }
                let keeps_latency = e.kind == yamaar_model::EffectKind::Tune && e.enabled; // bypassed Tune still delays (A/B stays in time)
                                                                                           // a delay or reverb that is off stays, silent until it holds something: its tail goes on (see `trails.rs`)
                let trails = !e.active() && trails::family(&e.kind) != 0;
                if !e.active() && !keeps_latency && !trails {
                    continue;
                }
                if e.kind == yamaar_model::EffectKind::Plugin {
                    if let Some(prov) = provider {
                        let declared = e
                            .raw
                            .get("plugin")
                            .and_then(|v| v.as_obj())
                            .and_then(|o| o.get("instrument"))
                            .is_some_and(|v| v.bool_or(false));
                        declared_instr |= declared;
                        let req = HostedRequest {
                            track_id: t.id,
                            effect: e,
                            sample_rate: settings.sample_rate,
                            max_block: CHUNK_FRAMES,
                        };
                        let created = prov.create(&req);
                        warnings.extend(prov.take_warnings());
                        match created {
                            Ok(h) => {
                                let instrument = h.is_instrument();
                                let lat = h.latency_frames() as usize;
                                let stale = instrument && h.ran_before();
                                let mut hlanes: Vec<(u32, Curve)> = Vec::new();
                                if auto_read {
                                    if let Some(arr) = e.raw.get("automation").and_then(|v| v.as_arr()) {
                                        for lane in arr.iter().filter_map(|v| v.as_obj()) {
                                            let by_id = lane
                                                .get("paramId")
                                                .map(|v| v.f64_or(-1.0))
                                                .filter(|v| *v >= 0.0 && *v <= u32::MAX as f64)
                                                .map(|v| v as u32);
                                            let id = match by_id {
                                                Some(id) if h.has_param(id) => Some(id),
                                                Some(id) => {
                                                    warnings.push(format!("track {} effect {}: automation lane for unknown parameter id {} ignored", t.id, e.id, id));
                                                    None
                                                }
                                                None => {
                                                    let idx = lane.get("param").map_or(-1.0, |v| v.f64_or(-1.0));
                                                    if idx < 0.0 {
                                                        None
                                                    } else {
                                                        let id = h.param_id_at(idx as usize);
                                                        if id.is_none() {
                                                            warnings.push(format!("track {} effect {}: automation lane for parameter position {} ignored (no such parameter)", t.id, e.id, idx as usize));
                                                        }
                                                        id
                                                    }
                                                }
                                            };
                                            let Some(id) = id else { continue };
                                            let c = Curve::from_points(lane.get("points"), Param::Effect, bpm, fs);
                                            if !c.is_empty() {
                                                hlanes.retain(|(i, _)| *i != id);
                                                hlanes.push((id, c));
                                            }
                                        }
                                    }
                                }
                                let pts = Vec::with_capacity(hlanes.len() * (HOST_PARAM_MAX_POINTS + 1));
                                // a side chain on a hosted effect only counts when the plug-in has a key input; the key is
                                // then aligned like a compressor's (`align_sidechains`, from the plug-in's own latency)
                                let key_track = match (e.sidechain_source().filter(|id| *id != t.id), h.has_key_input()) {
                                    (Some(id), true) => Some(id),
                                    (Some(_), false) => {
                                        warnings.push(format!(
                                            "track {} effect {} (plugin): a sidechain is set but the plug-in has no active side-chain input; it is ignored",
                                            t.id, e.id
                                        ));
                                        None
                                    }
                                    _ => None,
                                };
                                fx.push(FxSlot {
                                    ui_index: this_ui,
                                    peak_in: 0.0,
                                    peak_out: 0.0,
                                    gain_reduction: 0.0,
                                    proc: Proc::Hosted(h),
                                    params: Vec::new(),
                                    lanes: Vec::new(),
                                    hlanes,
                                    lane_shift: 0,
                                    pts,
                                    events: Vec::with_capacity(if instrument { MAX_HOST_EVENTS } else { 0 }),
                                    bypassed: e.bypassed,
                                    instrument,
                                    dry: (e.bypassed && !instrument && lat > 0)
                                        .then(|| DelayLine::new(lat.min(crate::hosted::MAX_PDC_FRAMES as usize))),
                                    expect: i64::MIN,
                                    given: Given {
                                        unknown: stale,
                                        ..Default::default()
                                    },
                                    key_track,
                                    key: None,
                                    key_delay: None,
                                    key_buf: (Vec::new(), Vec::new()),
                                    effect_id: e.id,
                                    state_key: 0,
                                    memory: None,
                                    share: 0,
                                    target: Vec::new(),
                                    glides: Vec::new(),
                                    family: 0,
                                    trail: None,
                                    fade: Some(Fade::new(!e.bypassed, fs)),
                                });
                            }
                            Err(msg) => warnings.push(format!(
                                "track {} effect {} (plugin): {}; the effect is not applied and nothing is substituted for it",
                                t.id, e.id, msg
                            )),
                        }
                        continue;
                    }
                }
                match make_effect(e.kind.tag()) {
                    Some(mut f) => {
                        f.prepare(fs);
                        f.set_bypassed(e.bypassed);
                        let params = effect_params(e).unwrap_or_default();
                        if e.params.len() != params.len() {
                            warnings.push(format!("track {} effect {}: {} parameters stored, {} expected; missing ones use defaults", t.id, e.id, e.params.len(), params.len()));
                        }
                        let mut lanes: Vec<(usize, Curve)> = Vec::new();
                        if auto_read {
                            if let Some(arr) = e.raw.get("automation").and_then(|v| v.as_arr()) {
                                for lane in arr.iter().filter_map(|v| v.as_obj()) {
                                    let idx = lane.get("param").map_or(-1.0, |v| v.f64_or(-1.0));
                                    if idx < 0.0 || idx as usize >= params.len() {
                                        continue;
                                    }
                                    let c = Curve::from_points(
                                        lane.get("points"),
                                        Param::Effect,
                                        bpm,
                                        fs,
                                    );
                                    if !c.is_empty() {
                                        lanes.retain(|(i, _)| *i != idx as usize); // last lane for a parameter wins
                                        lanes.push((idx as usize, c));
                                    }
                                }
                            }
                        }
                        let key_track = (e.kind == yamaar_model::EffectKind::Compressor)
                            .then(|| e.raw.get("sidechain").and_then(|v| v.as_obj()))
                            .flatten()
                            .filter(|o| {
                                o.get("enabled").is_none_or(|v| v.as_bool().unwrap_or(true))
                            })
                            .and_then(|o| o.get("track").map(|v| v.f64_or(-1.0) as i64))
                            .filter(|id| *id >= 0 && *id != t.id);
                        let mut slot = FxSlot::builtin(e, f, params, this_ui);
                        slot.lanes = lanes;
                        slot.key_track = key_track;
                        if trails {
                            slot.trail = Some(trails::Trail::new());
                            slot.state_key = hash_of(&(e.kind.tag(), true));
                        }
                        fx.push(slot);
                    }
                    // the Synth card is the track's instrument: it plays the notes (below), it is no effect of the chain
                    None if e.kind == yamaar_model::EffectKind::Synth => {}
                    None => warnings.push(format!(
                        "track {} effect {} ({}): not implemented in this build, skipped",
                        t.id,
                        e.id,
                        e.kind.tag()
                    )),
                }
            }
            let mut clips = Vec::new();
            let mut notes: Vec<PlaybackNote> = Vec::new();
            let mut programs: Vec<ProgPoint> = Vec::new();
            let mut level_events: Vec<(i64, i64, i64)> = Vec::new();
            let mut synth_level: Vec<SynthLevelPoint> = Vec::new();
            let mut nebula: Option<NebulaTrack> = None;
            let kind = if frozen && t.kind == TrackKind::Midi {
                &TrackKind::Audio // the rendered clip of a frozen MIDI track is audio
            } else {
                &t.kind
            };
            match kind {
                TrackKind::Audio => {
                    let steady = Clock::constant(bpm);
                    let joints = |c: &yamaar_model::Clip| {
                        let (a, b) = yamaar_model::takes::joins(c, &steady);
                        ((a * fs).round() as i64, (b * fs).round() as i64)
                    };
                    for c in project.clips.iter().filter(|c| c.track_id == t.id) {
                        if c.kind != ClipKind::Audio
                            || yamaar_model::lanes::clip_silenced_by_lane(project, c)
                        {
                            continue;
                        }
                        // a clip of an older project: the plain `reversed` flag plays the whole file backwards
                        let edit = ClipEdit::from_clip_raw(&c.raw)
                            .or_else(|| c.reversed.then(ClipEdit::legacy_reverse));
                        match &edit {
                            Some(e) => {
                                for f in e.unsupported() {
                                    warnings.push(format!("clip {}: {} is not implemented; that part of the edit is ignored", c.id, f));
                                }
                            }
                            None if c.stretched => {
                                warnings.push(format!("clip {}: the legacy `stretched` flag has no stretch ratio, so it cannot be applied; clip played at its normal speed", c.id));
                            }
                            None => {}
                        }
                        // a long file on disk, played unedited at the engine rate, streams instead of being loaded
                        if edit.is_none() {
                            if let Some(asset) = stream_of(&c.asset_id) {
                                if asset.sample_rate() == settings.sample_rate {
                                    let offset = (c.source_offset_seconds * fs).round() as i64;
                                    match asset.open(offset.max(0) as usize) {
                                        Ok(consumer) => {
                                            streams.push(consumer);
                                            clips.push(ClipPlan {
                                                start_frame: (c.start * 60.0 / bpm * fs).round()
                                                    as i64,
                                                frames: (c.length * 60.0 / bpm * fs).round() as i64,
                                                source: 0,
                                                source_offset_frames: offset,
                                                stream: Some(streams.len() - 1),
                                                fades: joints(c),
                                            });
                                        }
                                        Err(e) => warnings.push(format!(
                                            "clip {}: cannot stream '{}': {e}; clip is silent",
                                            c.id, c.asset_id
                                        )),
                                    }
                                    continue;
                                }
                                warnings.push(format!(
                                    "clip {}: '{}' is {} Hz but the engine runs at {} Hz; the file is loaded into memory to convert it",
                                    c.id, c.asset_id, asset.sample_rate(), settings.sample_rate
                                ));
                            }
                        } else if stream_of(&c.asset_id).is_some() {
                            warnings.push(format!(
                                "clip {}: an audio edit needs the whole file; '{}' is loaded into memory",
                                c.id, c.asset_id
                            ));
                        }
                        let Some(found) = get(&c.asset_id) else {
                            warnings.push(format!(
                                "clip {}: audio for asset '{}' is not available; clip is silent",
                                c.id, c.asset_id
                            ));
                            continue;
                        };
                        let buf: &AudioBuffer = &found;
                        let needs_rate = buf.sample_rate != settings.sample_rate;
                        let si = if edit.is_none() && !needs_rate {
                            match src_ids.iter().position(|s| *s == c.asset_id) {
                                Some(i) => i,
                                None => {
                                    src_ids.push(c.asset_id.clone());
                                    src_list.push(found);
                                    src_list.len() - 1
                                }
                            }
                        } else {
                            // an edited / converted copy is kept between builds (an edit elsewhere rebuilds the renderer):
                            // the same source, edit, tempo and rate give the same audio
                            let own =
                                clock.changes() && edit.as_ref().is_some_and(ClipEdit::warp_active);
                            let own = own
                                .then(|| song.clips.iter().find(|s| s.id == c.id))
                                .flatten();
                            // the beat of the song at which the clip's first beat would sound if nothing were trimmed away
                            let zero = own.map(|s| s.start - s.source_offset_seconds * bpm / 60.0);
                            let key =
                                prepared_key(&c.asset_id, buf, &edit, bpm, settings.sample_rate)
                                    ^ zero.map_or(0, |z| timing_key(&clock, z));
                            if let Some(hit) = prepared_get(key) {
                                src_list.push(Src::Shared(hit));
                                src_list.len() - 1
                            } else {
                                let edited = match &edit {
                                    Some(e) => match match zero {
                                        Some(z) => {
                                            let t0 = clock.seconds(z);
                                            let seconds = |b: f64| clock.seconds(z + b) - t0;
                                            e.apply_timed(buf, &seconds, &|t| {
                                                clock.beat(t0 + t) - z
                                            })
                                        }
                                        None => e.apply(buf, bpm),
                                    } {
                                        Some(b) => b,
                                        None => {
                                            warnings.push(format!("clip {}: audio edit has no playable segment; clip is silent", c.id));
                                            continue;
                                        }
                                    },
                                    None => (*buf).clone(),
                                };
                                let ready = if needs_rate {
                                    // Offline render = export path: high-quality sinc conversion.
                                    AudioBuffer {
                                        sample_rate: settings.sample_rate,
                                        channels: edited
                                            .channels
                                            .iter()
                                            .map(|ch| {
                                                yamaar_dsp::resample::resample_hq(
                                                    ch,
                                                    edited.sample_rate as f64,
                                                    settings.sample_rate as f64,
                                                )
                                            })
                                            .collect(),
                                    }
                                } else {
                                    edited
                                };
                                let ready = std::sync::Arc::new(ready);
                                prepared_put(key, ready.clone());
                                src_list.push(Src::Shared(ready));
                                src_list.len() - 1
                            }
                        };
                        clips.push(ClipPlan {
                            start_frame: (c.start * 60.0 / bpm * fs).round() as i64,
                            frames: (c.length * 60.0 / bpm * fs).round() as i64,
                            source: si,
                            source_offset_frames: (c.source_offset_seconds * fs).round() as i64,
                            stream: None,
                            fades: joints(c),
                        });
                    }
                }
                TrackKind::Midi => {
                    // a Nebula Synth card (the first Synth effect) plays this track's notes; without one the built-in note
                    // renderer does, as before
                    let synth_card = t
                        .effects
                        .iter()
                        .find(|e| e.kind == yamaar_model::EffectKind::Synth);
                    let has_synth = synth_card.is_some();
                    let mut nebula_events: Vec<NebulaEvent> = Vec::new();
                    for c in project
                        .clips
                        .iter()
                        .filter(|c| c.track_id == t.id && c.kind == ClipKind::Midi)
                        .filter(|c| !yamaar_model::lanes::clip_silenced_by_lane(project, c))
                    {
                        if has_synth {
                            nebula_clip_events(c, bpm, fs, &mut nebula_events);
                            continue;
                        }
                        // hosted instruments get these notes as events (see render_live); the built-in renderer stays off
                        // the built-in synth holds notes under the sustain pedal and follows CC7 / CC11 / CC10; pitch bend and
                        // pressure are for hosted instruments only (as in the original)
                        programs.extend(clip_programs(c, bpm, fs));
                        let mut held = c.notes.clone();
                        apply_sustain(&mut held, &c.controls, c.length);
                        for e in &c.controls {
                            let level = e.kind == yamaar_model::control_kind::CC
                                && matches!(e.number, 7 | 10 | 11);
                            if level && e.beat.is_finite() && e.beat >= 0.0 && e.beat < c.length {
                                level_events.push((
                                    crate::recorder::session::beats_to_frames(
                                        c.start + e.beat,
                                        bpm,
                                        fs,
                                    ),
                                    e.number,
                                    e.value,
                                ));
                            }
                        }
                        for n in &held {
                            if let Some(pn) = make_playback_note(
                                c.start, c.length, n.start, n.length, n.pitch, n.velocity, bpm, fs,
                            ) {
                                notes.push(pn);
                            }
                        }
                    }
                    if let Some(card) = synth_card.filter(|e| e.active()) {
                        nebula = Some(NebulaTrack::new(
                            fs,
                            params_from_stored(&card.params),
                            nebula_events,
                        ));
                    }
                    notes.sort_by_key(|n| n.start_frame);
                    programs.sort_by_key(|p| p.frame); // stable: events of one frame keep their clip order
                    if !has_synth && !level_events.is_empty() {
                        synth_level = synth_level_points(&mut level_events);
                    }
                }
                TrackKind::Master | TrackKind::Return | TrackKind::Folder | TrackKind::Pattern => {}
                _ => {
                    if project.clips.iter().any(|c| c.track_id == t.id) {
                        warnings.push(format!(
                            "track {} ({}): this track type is not rendered by this build",
                            t.id,
                            t.kind.tag()
                        ));
                    }
                }
            }
            // plug-in delay compensation is planned for the whole routing graph after the strips exist (see crate::pdc)
            let latency: i64 = fx.iter().map(|s| s.proc.latency_frames() as i64).sum();
            let hosted_instr = declared_instr
                || fx
                    .iter()
                    .any(|s| s.instrument && matches!(s.proc, Proc::Hosted(_)));
            if nebula.is_some() && hosted_instr {
                warnings.push(format!(
                    "track {}: a hosted instrument is on this track, so its Nebula Synth is silent",
                    t.id
                ));
            }
            strips.push(Strip {
                id: t.id,
                live_only: Some(t.id) == live_only,
                peak: (0.0, 0.0),
                kind: t.kind.clone(),
                parent_strip: None,
                gains: gains[ti],
                latency,
                main_delay: None,
                hosted_instr,
                nebula,
                fx,
                clips,
                notes,
                programs,
                synth_level,
                rack: Vec::new(),
                samples: Vec::new(),
                sends: Vec::new(),
                walked: 0,
                finished: false,
                copies: false,
                warm: false,
                retiring: Vec::with_capacity(match provider {
                    Some(_) => retire::RETIRING_SLOTS,
                    None => 0,
                }),
                vol_curve: if auto_read {
                    Some(Curve::from_points(
                        t.raw.get("automation"),
                        Param::Volume,
                        bpm,
                        fs,
                    ))
                    .filter(|c| !c.is_empty())
                } else {
                    None
                },
                pan_curve: if auto_read {
                    Some(Curve::from_points(
                        t.raw.get("panAutomation"),
                        Param::Pan,
                        bpm,
                        fs,
                    ))
                    .filter(|c| !c.is_empty())
                } else {
                    None
                },
                factor: unit_gains[ti].left,
                static_volume: (t.volume as f32).clamp(0.0, 2.0),
                static_pan: t.pan as f32,
                last_gain: (gains[ti].left, gains[ti].right),
                ramp_from: None,
                l: vec![0.0; CHUNK_FRAMES],
                r: vec![0.0; CHUNK_FRAMES],
                tl: vec![0.0; CHUNK_FRAMES],
                tr: vec![0.0; CHUNK_FRAMES],
                monitor: None,
            });
        }

        // routing: folder membership and sends
        let master = project
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Master);
        for ti in 0..strips.len() {
            let t = &project.tracks[ti];
            if t.parent_id >= 0 && !matches!(t.kind, TrackKind::Master | TrackKind::Return) {
                match idx_of(t.parent_id) {
                    Some(p)
                        if project.tracks[p].kind == TrackKind::Folder
                            || yamaar_model::rack_instruments::is_instrument_strip(t.id) =>
                    {
                        strips[ti].parent_strip = Some(p)
                    }
                    _ => warnings.push(format!(
                        "track {}: parent {} is not a folder; routed to master",
                        t.id, t.parent_id
                    )),
                }
            }
            // Return routing: a track whose output goes to a Return track (its insert) feeds that bus instead of the Master. A folder child
            // follows its folder, a route to something that is not a Return track is ignored (the Master).
            if t.out_insert >= 0
                && t.parent_id < 0
                && matches!(t.kind, TrackKind::Audio | TrackKind::Midi)
                && strips[ti].parent_strip.is_none()
            {
                match idx_of(t.out_insert) {
                    Some(r) if project.tracks[r].kind == TrackKind::Return => {
                        strips[ti].parent_strip = Some(r)
                    }
                    _ => warnings.push(format!(
                        "track {}: output insert {} is not a Return track; routed to master",
                        t.id, t.out_insert
                    )),
                }
            }
            for s in &t.sends {
                match idx_of(s.return_id) {
                    Some(r)
                        if project.tracks[r].kind == TrackKind::Return
                            && t.kind != TrackKind::Master
                            && t.kind != TrackKind::Return =>
                    {
                        let factor = send_factor(s, &gains[ti]);
                        let curve = if auto_read {
                            Some(Curve::from_points(
                                s.raw.get("automation"),
                                Param::Send,
                                bpm,
                                fs,
                            ))
                            .filter(|c| !c.is_empty())
                        } else {
                            None
                        };
                        strips[ti].sends.push(SendPlan {
                            send_id: s.id,
                            target: r,
                            level: factor * s.level as f32,
                            factor,
                            pre: s.pre_fader,
                            curve,
                            delay: None,
                            last: factor * s.level as f32,
                            ramp_from: None,
                        });
                    }
                    _ => warnings.push(format!(
                        "track {} send {}: target {} is not a usable return; ignored",
                        t.id, s.id, s.return_id
                    )),
                }
            }
        }
        // folder cycles would never terminate the depth walk; detect them
        let depth = |mut i: usize, strips: &Vec<Strip>| -> Option<usize> {
            let mut d = 0;
            while let Some(p) = strips[i].parent_strip {
                i = p;
                d += 1;
                if d > strips.len() {
                    return None;
                }
            }
            Some(d)
        };
        for i in 0..strips.len() {
            if depth(i, &strips).is_none() {
                warnings.push(format!(
                    "track {}: folder cycle; routed to master",
                    project.tracks[i].id
                ));
                strips[i].parent_strip = None;
            }
        }
        // graph-aware delay compensation (see crate::pdc)
        {
            let own: Vec<i64> = strips.iter().map(|s| s.latency).collect();
            let main: Vec<Option<usize>> = (0..strips.len())
                .map(|i| {
                    if Some(i) == master {
                        None
                    } else {
                        strips[i].parent_strip.or(master)
                    }
                })
                .collect();
            let send_targets: Vec<Vec<usize>> = strips
                .iter()
                .map(|s| {
                    s.sends
                        .iter()
                        .filter(|p| p.factor > 0.0 || p.curve.is_some())
                        .map(|p| p.target)
                        .collect()
                })
                .collect();
            let ids: Vec<i64> = strips.iter().map(|s| s.id).collect();
            let plan = pdc::plan(&own, &main, &send_targets, &ids);
            warnings.extend(plan.warnings.iter().cloned());
            for i in 0..strips.len() {
                let shift = plan.lout[i];
                let strip = &mut strips[i];
                strip.latency = shift;
                let mut before = 0i64; // delay of the effects ahead of the one in hand
                for slot in strip.fx.iter_mut() {
                    slot.lane_shift = (shift - before).max(0);
                    before += slot.proc.latency_frames() as i64;
                }
                if shift > 0 {
                    for c in strip.clips.iter_mut() {
                        c.start_frame -= shift;
                        if c.start_frame < 0 {
                            c.source_offset_frames -= c.start_frame;
                            c.frames += c.start_frame;
                            c.start_frame = 0;
                        }
                    }
                    for n in strip.notes.iter_mut() {
                        n.start_frame -= shift;
                        n.end_frame -= shift;
                    }
                    for p in strip.programs.iter_mut() {
                        p.frame -= shift;
                    }
                    for p in strip.synth_level.iter_mut().skip(1) {
                        p.frame -= shift;
                    }
                }
                if plan.main_delay[i] > 0 {
                    strip.main_delay = Some(DelayLine::new(plan.main_delay[i] as usize));
                }
                let mut k = 0usize;
                for sp in strip.sends.iter_mut() {
                    if sp.factor > 0.0 || sp.curve.is_some() {
                        let d = plan.send_delay[i][k];
                        if d > 0 {
                            sp.delay = Some(DelayLine::new(d as usize));
                        }
                        k += 1;
                    }
                }
            }
        }
        // sidechain sources: only plain tracks (audio / MIDI / pattern) can be a key; loops are refused
        let mut key_edges: Vec<(usize, usize)> = Vec::new(); // (source strip, listening strip)
        for i in 0..strips.len() {
            for k in 0..strips[i].fx.len() {
                let Some(id) = strips[i].fx[k].key_track else {
                    continue;
                };
                match idx_of(id) {
                    Some(src)
                        if matches!(
                            strips[src].kind,
                            TrackKind::Audio | TrackKind::Midi | TrackKind::Pattern
                        ) =>
                    {
                        let loops = key_edges.iter().any(|(a, _)| *a == i) && {
                            // would src be (transitively) listening to i?
                            let mut seen = vec![src];
                            let mut todo = vec![src];
                            let mut found = false;
                            while let Some(x) = todo.pop() {
                                for (a, _b) in key_edges.iter().filter(|(_, b)| *b == x) {
                                    if *a == i {
                                        found = true;
                                    }
                                    if !seen.contains(a) {
                                        seen.push(*a);
                                        todo.push(*a);
                                    }
                                }
                            }
                            found
                        };
                        if loops {
                            warnings.push(format!(
                                "track {}: sidechain from track {} would form a loop; ignored",
                                project.tracks[i].id, id
                            ));
                        } else {
                            strips[i].fx[k].key = Some(src);
                            key_edges.push((src, i));
                        }
                    }
                    _ => warnings.push(format!(
                        "track {}: sidechain source {} is not a plain audio / MIDI track; ignored",
                        project.tracks[i].id, id
                    )),
                }
            }
        }
        align_sidechains(&mut strips, &key_edges);
        // order: leaves (and folders) deepest first, then returns, then master
        let mut order: Vec<usize> = (0..strips.len())
            .filter(|&i| !matches!(strips[i].kind, TrackKind::Master | TrackKind::Return))
            .collect();
        let depths: Vec<usize> = (0..strips.len())
            .map(|i| depth(i, &strips).unwrap_or(0))
            .collect();
        order.sort_by(|a, b| {
            let (fa, fb) = (
                (strips[*a].kind == TrackKind::Folder) as u8,
                (strips[*b].kind == TrackKind::Folder) as u8,
            );
            // plain strips first, then folders from the deepest to the shallowest
            fa.cmp(&fb).then(depths[*b].cmp(&depths[*a])).then(a.cmp(b))
        });
        // a key source is processed before the strips that listen to it (stable topological order of the edges)
        if !key_edges.is_empty() {
            let mut out: Vec<usize> = Vec::with_capacity(order.len());
            let mut rest = order.clone();
            while !rest.is_empty() {
                let pick = rest
                    .iter()
                    .position(|x| {
                        key_edges
                            .iter()
                            .filter(|(_, b)| b == x)
                            .all(|(a, _)| out.contains(a) || !rest.contains(a))
                    })
                    .unwrap_or(0);
                out.push(rest.remove(pick));
            }
            order = out;
        }
        order.extend((0..strips.len()).filter(|&i| strips[i].kind == TrackKind::Return));
        if let Some(m) = master {
            order.push(m);
        }
        if master.is_none() {
            warnings.push("project has no master track: strips are summed at unity".into());
        }

        // render range
        let start_frame = clock.frames(settings.start_beat, fs);
        let end_beat = settings.end_beat.unwrap_or_else(|| {
            song.clips
                .iter()
                .map(|c| c.start + c.length)
                .fold(0.0, f64::max)
        });
        let end_hard = clock.frames(end_beat, fs);
        let end_frame = end_hard + (settings.tail_seconds * fs).round() as i64;
        let rack = crate::rack::plan_timed(song, &clock, fs);
        warnings.extend(rack.warnings);
        let drums: Vec<Vec<f32>> = if rack.hits.is_empty() {
            Vec::new()
        } else {
            yamaar_dsp::drums::ALL
                .iter()
                .map(|d| yamaar_dsp::drums::render(*d, fs))
                .collect()
        };
        for (dest, hit) in rack.hits {
            if let Some(i) = dest.or(master) {
                if i < strips.len() {
                    let mut hit = hit;
                    hit.frame -= strips[i].latency;
                    strips[i].rack.push(hit);
                }
            }
        }
        // Rack Channel sample voices (ADR-0016): resolve each distinct asset a sample hit plays to decoded audio
        // through the same `get` the clips above use (decode already happened wherever the caller populated the
        // `SourceProvider`; nothing here touches a filesystem). An off-rate asset is sample-rate converted exactly
        // like an off-rate clip, through the same prepared cache. `start`/`length` are the asset's own native-rate
        // frames (ADR-0016 §2), so they are rescaled by the same ratio once the asset's native rate is known. A
        // missing or unreadable asset warns once and its hits are simply dropped: the channel stays silent
        // (ADR-0016 §3), never fails or corrupts the render.
        let mut sample_voices: Vec<AudioBuffer> = Vec::new();
        // one voice for each sample and playback speed: a pitched voice is resampled here, never on the audio thread
        let mut sample_voice_index: std::collections::HashMap<(String, u64), (usize, f64)> =
            std::collections::HashMap::new();
        let mut missing_samples: Vec<String> = Vec::new();
        for (dest, hit) in rack.sample_hits {
            let voice = (hit.asset.clone(), hit.ratio.to_bits());
            let resolved = if let Some(&r) = sample_voice_index.get(&voice) {
                Some(r)
            } else if let Some(found) = get(&hit.asset) {
                let buf: &AudioBuffer = &found;
                let native_rate = buf.sample_rate as f64 * hit.ratio;
                let scale = settings.sample_rate as f64 / native_rate;
                let ready = if native_rate != settings.sample_rate as f64 {
                    let key = prepared_key(&hit.asset, buf, &None, bpm, settings.sample_rate)
                        ^ (hit.ratio - 1.0).to_bits().rotate_left(17);
                    match prepared_get(key) {
                        Some(cached) => (*cached).clone(),
                        None => {
                            let converted = AudioBuffer {
                                sample_rate: settings.sample_rate,
                                channels: buf
                                    .channels
                                    .iter()
                                    .map(|ch| {
                                        yamaar_dsp::resample::resample_hq(
                                            ch,
                                            native_rate,
                                            settings.sample_rate as f64,
                                        )
                                    })
                                    .collect(),
                            };
                            prepared_put(key, std::sync::Arc::new(converted.clone()));
                            converted
                        }
                    }
                } else {
                    (*buf).clone()
                };
                let idx = sample_voices.len();
                sample_voices.push(ready);
                sample_voice_index.insert(voice, (idx, scale));
                Some((idx, scale))
            } else {
                None
            };
            let Some((idx, scale)) = resolved else {
                if !missing_samples.contains(&hit.asset) {
                    missing_samples.push(hit.asset.clone());
                    warnings.push(format!(
                        "rack channel sample '{}': asset not found; channel is silent",
                        hit.asset
                    ));
                }
                continue;
            };
            if let Some(i) = dest.or(master) {
                if i < strips.len() {
                    let frame = hit.frame - strips[i].latency;
                    strips[i].samples.push(crate::rack::ResolvedSampleHit {
                        frame,
                        idx,
                        start: (hit.start as f64 * scale).round() as i64,
                        length: (hit.length as f64 * scale).round() as i64,
                        gl: hit.gl,
                        gr: hit.gr,
                    });
                }
            }
        }
        let mut keys: Vec<(Vec<f32>, Vec<f32>)> = vec![(Vec::new(), Vec::new()); strips.len()];
        for (src, _) in &key_edges {
            keys[*src] = (vec![0.0; CHUNK_FRAMES], vec![0.0; CHUNK_FRAMES]);
        }
        // a Beat Station channel chosen for the keyboard is played instead of any track
        let channel = settings.live_channel;
        let of_channel = channel.and_then(|c| {
            let id = yamaar_model::rack_instruments::strip_id(yamaar_model::ids::ChannelId::new(c));
            let i = strips.iter().position(|s| s.id == id)?;
            let hosted = |x: &FxSlot| x.instrument && matches!(x.proc, Proc::Hosted(_));
            Some((c, i, strips[i].fx.iter().position(hosted)))
        });
        let hosted = Plays::hosted;
        let synth = |stored: &[f64]| {
            Plays::Synth(Box::new(crate::nebula::NebulaSynth::new(
                fs,
                params_from_stored(stored),
            )))
        };
        let live: Vec<LiveSlot> = match (of_channel, channel) {
            (Some((id, strip, Some(k))), _) => vec![LiveSlot::new(id, strip, hosted(k))],
            // the notes of the pattern have a synth of their own: a key held here does not end them
            (Some((id, strip, None)), _) if strips[strip].nebula.is_some() => {
                vec![LiveSlot::new(id, strip, synth(&[]))]
            }
            (None, Some(c)) => crate::rack::live_sound(project, c)
                .and_then(|s| {
                    let audio = match (&s.sample, s.drum) {
                        (Some(asset), _) => {
                            let buf = get(asset)?;
                            let buf: &AudioBuffer = &buf;
                            let own = f64::from(buf.sample_rate);
                            let convert =
                                |c: &Vec<f32>| yamaar_dsp::resample::resample_hq(c, own, fs);
                            match buf.sample_rate == settings.sample_rate {
                                true => buf.clone(),
                                false => AudioBuffer {
                                    sample_rate: settings.sample_rate,
                                    channels: buf.channels.iter().map(convert).collect(),
                                },
                            }
                        }
                        (None, Some(d)) => AudioBuffer {
                            sample_rate: settings.sample_rate,
                            channels: vec![yamaar_dsp::drums::render(d, fs)],
                        },
                        _ => return None,
                    };
                    let scale = match &s.sample {
                        Some(a) => get(a).map_or(1.0, |b| fs / f64::from(b.sample_rate.max(1))),
                        None => 1.0,
                    };
                    let at = |frames: i64| (frames as f64 * scale).round() as i64;
                    let range = (at(s.range.0), at(s.range.1));
                    let hits = live_voice::Hits::new(audio, range, s.root, s.gains);
                    Some(LiveSlot::new(
                        c,
                        s.dest.or(master)?,
                        Plays::Hits(Box::new(hits)),
                    ))
                })
                .into_iter()
                .collect(),
            (_, Some(_)) => Vec::new(),
            // every MIDI track that listens plays its own instrument, as its clips do (ADR-0031)
            (_, None) => project
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Midi && (t.armed || t.monitor_input))
                .filter_map(|t| {
                    let strip = strips.iter().position(|s| s.id == t.id)?;
                    let of = &strips[strip];
                    let k = of
                        .fx
                        .iter()
                        .position(|x| x.instrument && matches!(x.proc, Proc::Hosted(_)));
                    let mut cards = t.effects.iter();
                    let card = cards.find(|e| e.kind == yamaar_model::EffectKind::Synth);
                    let plays = match (k, card) {
                        (Some(k), _) => hosted(k),
                        _ if of.hosted_instr => Plays::Nothing,
                        (_, Some(c)) if c.active() => synth(&c.params),
                        (_, Some(_)) => Plays::Nothing,
                        _ => Plays::Keys(Box::new(crate::live_keys::LiveKeys::new(fs))),
                    };
                    Some(LiveSlot::new(t.id, strip, plays))
                })
                .collect(),
        };
        // notes without an address go to the chosen channel, or to the hosted instrument of the first track that listens to every input
        // (the track the computer keyboard plays)
        let keyboard = match channel {
            Some(_) => (!live.is_empty()).then_some(0),
            None => project
                .tracks
                .iter()
                .find(|t| {
                    t.kind == TrackKind::Midi
                        && (t.armed || t.monitor_input)
                        && t.midi_input == "all"
                })
                .and_then(|t| {
                    let hosted = |s: &LiveSlot| matches!(s.plays, Plays::Hosted { .. });
                    live.iter().position(|s| s.id == t.id && hosted(s))
                }),
        };
        Renderer {
            keys,
            key_fade: (vec![0.0; CHUNK_FRAMES], vec![0.0; CHUNK_FRAMES]),
            fade_key: false,
            metronome: None,
            clock,
            strips,
            order,
            master,
            sources: src_list,
            streams,
            loop_range: None,
            ctx,
            warnings,
            start_frame,
            total_frames: (end_frame - start_frame).max(0),
            rate: fs,
            hard_stop: end_hard,
            midi_out: Vec::new(),
            out_events: Vec::new(),
            out_scratch: Vec::new(),
            out_dropped: 0,
            live,
            keyboard,
            live_now: 0,
            ring_out: 0,
            project_key: hash_of(&project.id),
            live_dropped: 0,
            host_dropped: 0,
            drums,
            samples: sample_voices,
            out_l: vec![0.0; CHUNK_FRAMES],
            out_r: vec![0.0; CHUNK_FRAMES],
            gl: vec![0.0; CHUNK_FRAMES],
            gr: vec![0.0; CHUNK_FRAMES],
            fingerprint,
            lane_fingerprint,
        }
    }
}

pub(super) fn hash_of<T: std::hash::Hash + ?Sized>(v: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl FxSlot {
    /// The slot of the built-in effect `e`, prepared as `f`.
    pub(super) fn builtin(
        e: &yamaar_model::Effect,
        f: Box<dyn yamaar_dsp::Effect>,
        params: Vec<f32>,
        ui_index: usize,
    ) -> FxSlot {
        let glides = (0..params.len())
            .map(|i| param_glides(e.kind.tag(), i))
            .collect();
        FxSlot {
            ui_index,
            peak_in: 0.0,
            peak_out: 0.0,
            gain_reduction: 0.0,
            proc: Proc::Builtin(f),
            target: params.clone(),
            params,
            lanes: Vec::new(),
            hlanes: Vec::new(),
            lane_shift: 0,
            pts: Vec::new(),
            events: Vec::new(),
            bypassed: false,
            instrument: false,
            dry: None,
            expect: i64::MIN,
            given: Given::default(),
            key_track: None,
            key: None,
            key_delay: None,
            key_buf: (Vec::new(), Vec::new()),
            effect_id: e.id,
            state_key: hash_of(&(e.kind.tag(), e.bypassed)),
            memory: None,
            share: 0,
            glides,
            family: trails::family(&e.kind),
            trail: None,
            fade: None,
        }
    }
}
