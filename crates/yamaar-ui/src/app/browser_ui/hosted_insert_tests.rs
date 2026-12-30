use super::super::{PluginRequest, StudioApp};
use crate::studio::{hosted_tag, HostedView};

fn view(name: &str) -> HostedView {
    HostedView {
        uid: "0".repeat(32),
        name: name.into(),
        vendor: "V".into(),
        format: "VST3".into(),
        ..HostedView::default()
    }
}

fn audio_row(a: &StudioApp) -> usize {
    a.studio
        .tracks
        .iter()
        .position(|t| t.kind == crate::arrangement::RowKind::Audio)
        .expect("the default studio has an audio track")
}

#[test]
fn hosted_inserts_take_free_slots_with_fresh_ids_and_stop_at_the_limit() {
    let mut a = StudioApp::new();
    let row = audio_row(&a);
    a.studio.tracks[row].lane.inserts.clear();
    a.studio.tracks[row].lane.hosted.clear();
    a.studio.tracks[row].lane.fx_id_floor = 4;
    assert_eq!(a.add_hosted_insert(row, view("A")), Ok(5));
    assert_eq!(a.add_hosted_insert(row, view("B")), Ok(6));
    assert_eq!(a.add_hosted_insert(row, view("C")), Ok(7));
    let l = &a.studio.tracks[row].lane;
    assert_eq!(l.inserts, vec![hosted_tag(5), hosted_tag(6), hosted_tag(7)]);
    assert_eq!(
        (l.insert_label(0), l.insert_label(2)),
        ("A".into(), "C".into())
    );
    assert_eq!(l.insert_off.len(), 3);
    // Campaign 9: no fixed chain length; past the old 32-slot limit a plug-in is still accepted
    for _ in 3..40 {
        a.add_builtin_insert(row, "eq").unwrap();
    }
    assert!(a.add_hosted_insert(row, view("D")).is_ok());
    assert_eq!(a.studio.tracks[row].lane.inserts.len(), 41);
    assert!(a.add_hosted_insert(999, view("E")).is_err());
    // undo takes the last one away again
    a.undo();
    assert_eq!(a.studio.tracks[row].lane.inserts.len(), 40);
}

#[test]
fn the_insert_menu_queues_open_editor_and_reactivate_for_hosted_inserts_only() {
    let mut a = StudioApp::new();
    let row = audio_row(&a);
    a.studio.tracks[row].lane.inserts.clear();
    a.studio.tracks[row].lane.hosted.clear();
    a.add_hosted_insert(row, view("Gain")).unwrap();
    let name = a.studio.tracks[row].header.name.clone();
    a.insert_menu_action(row, 0, 6);
    a.insert_menu_action(row, 0, 7);
    let id = a.studio.tracks[row].lane.hosted[0].effect_id;
    assert_eq!(
        a.take_plugin_requests(),
        vec![
            PluginRequest::OpenEditor {
                row,
                effect_id: id,
                title: format!("Gain - {name}")
            },
            PluginRequest::Reactivate { row, effect_id: id },
        ]
    );
    assert!(a.take_plugin_requests().is_empty());
    // a built-in effect has neither entry: the ids do nothing
    a.studio.tracks[row].lane.inserts.push("reverb".into());
    a.studio.tracks[row].lane.hosted.clear();
    let n = a.studio.tracks[row].lane.inserts.len() - 1;
    a.insert_menu_action(row, n, 6);
    assert!(a.take_plugin_requests().is_empty());
}

fn panel_app() -> (StudioApp, usize, i64, f32) {
    use crate::hostparams::HostedParam;
    let mut a = StudioApp::new();
    let row = audio_row(&a);
    for (k, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = k == row;
    }
    a.studio.tracks[row].lane.inserts.clear();
    a.studio.tracks[row].lane.hosted.clear();
    a.studio.open_page = 3;
    a.studio.plugin_sel = 0;
    let mut v = view("Gain");
    v.params = (0..40)
        .map(|i| HostedParam {
            id: 100 + i,
            name: format!("P{i}"),
            value: 0.25,
            default: 0.25,
            ..HostedParam::default()
        })
        .collect();
    let id = a.add_hosted_insert(row, v).unwrap();
    a.take_plugin_requests();
    let zone = crate::studio::lower_zone_rect();
    (a, row, id, zone.x)
}

fn first_track(a: &StudioApp, i: usize) -> yamaar_gfx::Rect {
    let zone = crate::studio::lower_zone_rect();
    let er = crate::plugins::editor_rect(zone.w, zone.h);
    let r = crate::hostparams::rows(er, a.studio.hosted_scroll, 40)[i];
    yamaar_gfx::Rect::new(zone.x + r.track.x, zone.y + r.track.y, r.track.w, r.track.h)
}

#[test]
fn a_click_and_drag_on_a_parameter_slider_queue_the_last_value_only() {
    let (mut a, row, id, _) = panel_app();
    let t = first_track(&a, 1);
    assert!(a.mouse_down(t.x + t.w * 0.5, t.y + 5.0));
    assert!(a.mouse_drag(t.x + t.w * 0.75, t.y + 5.0));
    assert!(a.mouse_drag(t.x + t.w * 0.9, t.y + 5.0));
    a.mouse_up();
    let q = a.take_plugin_requests();
    assert_eq!(q.len(), 1, "{q:?}");
    match &q[0] {
        PluginRequest::SetParam {
            row: r,
            effect_id,
            id: pid,
            value,
        } => {
            assert_eq!((*r, *effect_id, *pid), (row, id, 101));
            assert!((value - 0.9).abs() < 1e-3, "{value}");
        }
        o => panic!("{o:?}"),
    }
    assert!((a.studio.tracks[row].lane.hosted[0].params[1].value - 0.9).abs() < 1e-3);
    // the other parameters were not touched
    assert_eq!(a.studio.tracks[row].lane.hosted[0].params[0].value, 0.25);
}

#[test]
fn right_click_resets_to_default_and_the_wheel_scrolls_the_list() {
    let (mut a, row, _id, _) = panel_app();
    let t = first_track(&a, 0);
    a.mouse_down(t.x + t.w * 0.8, t.y + 5.0);
    a.mouse_up();
    a.take_plugin_requests();
    assert!(a.context_click(t.x + 10.0, t.y + 5.0));
    let q = a.take_plugin_requests();
    assert!(
        matches!(&q[..], [PluginRequest::SetParam { id: 100, value, .. }] if (*value - 0.25).abs() < 1e-6),
        "{q:?}"
    );
    assert_eq!(a.studio.tracks[row].lane.hosted[0].params[0].value, 0.25);
    // wheel: scrolls by rows, never past the end, never below 0
    let zone = crate::studio::lower_zone_rect();
    assert_eq!(a.studio.hosted_scroll, 0);
    assert!(a.wheel(zone.x + 300.0, zone.y + 100.0, 0.0, 1.0));
    assert_eq!(a.studio.hosted_scroll, 3);
    for _ in 0..40 {
        a.wheel(zone.x + 300.0, zone.y + 100.0, 0.0, 1.0);
    }
    let er = crate::plugins::editor_rect(zone.w, zone.h);
    assert_eq!(a.studio.hosted_scroll, crate::hostparams::max_first(er, 40));
    assert!(a.wheel(zone.x + 300.0, zone.y + 100.0, 0.0, -1.0));
    // after scrolling the first visible row is another parameter
    let t2 = first_track(&a, 0);
    a.mouse_down(t2.x + 1.0, t2.y + 5.0);
    a.mouse_up();
    let q = a.take_plugin_requests();
    let first = a.studio.hosted_scroll;
    assert!(
        matches!(&q[..], [PluginRequest::SetParam { id, .. }] if *id == 100 + first as u32),
        "{q:?}"
    );
}

#[test]
fn a_plugin_without_parameters_shows_an_empty_panel_and_ignores_clicks() {
    let (mut a, row, _id, _) = panel_app();
    a.studio.tracks[row].lane.hosted[0].params.clear();
    let zone = crate::studio::lower_zone_rect();
    a.mouse_down(zone.x + 500.0, zone.y + 100.0);
    a.mouse_up();
    assert!(a.take_plugin_requests().is_empty());
}

#[test]
fn clicking_a_parameter_name_makes_its_lane_keyed_by_the_parameter_id() {
    use crate::studio::AutoParam;
    let (mut a, row, _id, _) = panel_app();
    let zone = crate::studio::lower_zone_rect();
    let er = crate::plugins::editor_rect(zone.w, zone.h);
    let r = crate::hostparams::rows(er, 0, 40)[3];
    assert!(a.mouse_down(zone.x + r.label.x + 4.0, zone.y + r.label.y + 8.0));
    a.mouse_up();
    let l = &a.studio.tracks[row].lane;
    assert_eq!(
        l.param,
        AutoParam::Effect {
            slot: 0,
            param: 103
        }
    );
    assert!(l.show_automation);
    assert_eq!(l.effect_lanes.len(), 1);
    // the lane starts with one point at the parameter's value
    assert_eq!(l.effect_lanes[0].points.len(), 1);
    assert!((l.effect_lanes[0].points[0].value - 0.25).abs() < 1e-6);
    assert_eq!(a.studio.lane_title(row), "Gain - P3");
    // clicking the name changed no value and queued no parameter request
    assert!(a.take_plugin_requests().is_empty());
    // the track menu lists the lane and can clear it
    fn flat(m: &[super::super::arr::MenuItem], out: &mut Vec<String>) {
        for x in m {
            out.push(x.text.clone());
            flat(&x.sub, out);
        }
    }
    let mut names = Vec::new();
    flat(&a.lane_menu_items(row), &mut names);
    assert!(names.iter().any(|n| n == "P3  (automated)"), "{names:?}");
    a.lane_menu_action(row, super::super::lane_menu::HOST_CLEAR);
    assert!(a.studio.tracks[row].lane.effect_lanes.is_empty());
}

#[test]
fn automation_write_records_a_panel_slider_into_the_parameters_lane() {
    use crate::studio::AutoParam;
    let (mut a, row, _id, _) = panel_app();
    let t = first_track(&a, 2);
    a.studio.header.auto_write = true;
    a.studio.header.playing = true;
    a.studio.view.playhead_beats = 2.0;
    assert!(a.mouse_down(t.x + t.w * 0.5, t.y + 5.0));
    a.studio.view.playhead_beats = 3.0;
    a.mouse_drag(t.x + t.w * 0.75, t.y + 5.0);
    a.studio.view.playhead_beats = 4.0;
    a.mouse_drag(t.x + t.w * 1.0, t.y + 5.0);
    a.mouse_up();
    let l = &a.studio.tracks[row].lane;
    assert_eq!(
        l.param,
        AutoParam::Effect {
            slot: 0,
            param: 102
        }
    );
    let pts = &l
        .effect_lanes
        .iter()
        .find(|e| e.param == 102)
        .expect("a lane for id 102")
        .points;
    assert!(pts.len() >= 3, "{pts:?}");
    let at = |beat: f64| {
        pts.iter()
            .find(|p| (p.beat - beat).abs() < 1e-9)
            .map(|p| p.value)
    };
    assert!((at(2.0).unwrap() - 0.5).abs() < 0.02, "{pts:?}");
    assert!((at(3.0).unwrap() - 0.75).abs() < 0.02, "{pts:?}");
    assert!((at(4.0).unwrap() - 1.0).abs() < 0.02, "{pts:?}");
    // another parameter got no lane
    assert!(l.effect_lanes.iter().all(|e| e.param == 102));
    // with Automation Write off nothing is recorded
    let n = pts.len();
    a.studio.header.auto_write = false;
    a.mouse_down(t.x + t.w * 0.1, t.y + 5.0);
    a.mouse_up();
    assert_eq!(
        a.studio.tracks[row]
            .lane
            .effect_lanes
            .iter()
            .find(|e| e.param == 102)
            .unwrap()
            .points
            .len(),
        n
    );
}

fn midi_row(a: &StudioApp) -> usize {
    a.studio
        .tracks
        .iter()
        .position(|t| t.kind == crate::arrangement::RowKind::Midi)
        .expect("the default studio has a MIDI track")
}

fn instrument(name: &str) -> HostedView {
    HostedView {
        instrument: true,
        ..view(name)
    }
}

#[test]
fn an_instrument_plugin_goes_only_on_a_midi_track_once_and_in_front_of_the_effects() {
    let mut a = StudioApp::new();
    let (audio, midi) = (audio_row(&a), midi_row(&a));
    a.studio.tracks[audio].lane.inserts.clear();
    a.studio.tracks[audio].lane.hosted.clear();
    let e = a.add_hosted_insert(audio, instrument("Synth")).unwrap_err();
    assert!(e.contains("MIDI track"), "{e}");
    assert!(a.studio.tracks[audio].lane.inserts.is_empty());
    // an effect plug-in goes on a MIDI track as well, and an instrument added later goes in front of it
    a.studio.tracks[midi].lane.inserts.clear();
    a.studio.tracks[midi].lane.hosted.clear();
    a.studio.tracks[midi].lane.fx_id_floor = 0;
    let fx = a.add_hosted_insert(midi, view("Reverb-ish")).unwrap();
    a.studio.tracks[midi]
        .lane
        .effect_lane_mut(0, 100)
        .push(crate::studio::AutoPoint {
            beat: 0.0,
            value: 0.5,
        });
    let inst = a.add_hosted_insert(midi, instrument("Synth")).unwrap();
    let l = &a.studio.tracks[midi].lane;
    assert_eq!(l.inserts, vec![hosted_tag(inst), hosted_tag(fx)]);
    assert_eq!(l.insert_off.len(), 2);
    assert_eq!(l.insert_params.len(), 2);
    // the effect's lane followed its effect to slot 1
    assert_eq!(l.effect_lanes[0].slot, 1);
    assert_eq!(a.studio.plugin_sel, 0);
    // a second instrument is refused
    let e = a.add_hosted_insert(midi, instrument("Other")).unwrap_err();
    assert!(e.contains("already has an instrument"), "{e}");
    // the instrument cannot be moved down, nor the effect up past it; effects among themselves still move
    a.insert_menu_action(midi, 0, 4);
    a.insert_menu_action(midi, 1, 3);
    assert_eq!(
        a.studio.tracks[midi].lane.inserts,
        vec![hosted_tag(inst), hosted_tag(fx)]
    );
    // the Device tab says so
    a.studio.tracks[midi].header.selected = true;
    let d = crate::studio::device_state(&a.studio);
    assert!(d.type_text.contains("instrument: Synth"), "{}", d.type_text);
    assert!(!d.rows[0].can_down && !d.rows[1].can_up);
    assert_eq!(d.rows[0].kind_text, "VST3 instrument");
    // removing the instrument frees the track for another one
    a.insert_menu_action(midi, 0, 2);
    a.studio.tracks[midi].lane.hosted.retain(|h| !h.instrument);
    assert!(a.add_hosted_insert(midi, instrument("Other")).is_ok());
    // undo puts the chain back as it was before the last add
    a.undo();
    assert_eq!(a.studio.tracks[midi].lane.inserts, vec![hosted_tag(fx)]);
}

fn pm_row(key: &str, name: &str, instrument: bool, usable: bool) -> crate::pluginmgr::PmRow {
    crate::pluginmgr::PmRow {
        key: key.into(),
        name: name.into(),
        vendor: "V".into(),
        category: String::new(),
        format: "VST3".into(),
        status: "ready".into(),
        usable,
        instrument,
        favorite: false,
        enabled: true,
    }
}

fn device_menu(a: &mut StudioApp, row: usize) -> Vec<String> {
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == row;
    }
    a.studio.open_page = 1;
    let zone = crate::studio::lower_zone_rect();
    let b = crate::device::add_button(zone.w);
    a.popup = None;
    assert!(a.device_click(zone.x + b.x + 2.0, zone.y + b.y + 2.0));
    fn flat(m: &[super::super::arr::MenuItem], out: &mut Vec<String>) {
        for x in m {
            out.push(x.text.clone());
            flat(&x.sub, out);
        }
    }
    let mut names = Vec::new();
    flat(
        &a.popup.as_ref().expect("the menu opened").items,
        &mut names,
    );
    names
}

#[test]
fn the_add_effect_menu_lists_installed_plugins_and_choosing_one_asks_the_host_to_add_it() {
    let mut a = StudioApp::new();
    let (audio, midi) = (audio_row(&a), midi_row(&a));
    a.dashboard.plugins.rows = vec![
        pm_row("K1", "Fx One", false, true),
        pm_row("K2", "Synth One", true, true),
        pm_row("K3", "Broken", false, false),
    ];
    let names = device_menu(&mut a, audio);
    assert!(names.iter().any(|n| n.starts_with("Fx One")), "{names:?}");
    assert!(
        !names.iter().any(|n| n.starts_with("Synth One")),
        "an instrument is for MIDI tracks: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n.starts_with("Broken")),
        "unusable plug-ins are not offered: {names:?}"
    );
    let names = device_menu(&mut a, midi);
    assert!(
        names.iter().any(|n| n.starts_with("Synth One")),
        "{names:?}"
    );
    a.device_add_action(midi, super::DEVICE_PLUGIN_BASE + 1);
    assert_eq!(
        a.take_plugin_requests(),
        vec![PluginRequest::Add {
            row: midi,
            key: "K2".into(),
            name: "Synth One".into(),
            vendor: "V".into(),
            instrument: true
        }]
    );
    a.device_add_action(midi, super::DEVICE_PLUGIN_BASE + 99); // a stale id does nothing
    assert!(a.take_plugin_requests().is_empty());
}

#[test]
fn edit_on_a_hosted_row_opens_the_plugins_own_editor() {
    let mut a = StudioApp::new();
    let row = audio_row(&a);
    a.studio.tracks[row].lane.inserts.clear();
    a.studio.tracks[row].lane.hosted.clear();
    let id = a.add_hosted_insert(row, view("Gain")).unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == row;
    }
    a.studio.open_page = 1;
    let zone = crate::studio::lower_zone_rect();
    let g = &crate::device::row_rects(zone.w, &[false])[0];
    assert!(a.device_click(zone.x + g.edit.x + 2.0, zone.y + g.edit.y + 2.0));
    let name = a.studio.tracks[row].header.name.clone();
    assert_eq!(
        a.take_plugin_requests(),
        vec![PluginRequest::OpenEditor {
            row,
            effect_id: id,
            title: format!("Gain - {name}")
        }]
    );
    assert_eq!(a.studio.open_page, 3, "the Plugins tab opens as before");
}

#[test]
fn double_clicking_a_hosted_card_opens_its_editor_but_not_a_faulted_one_or_a_button() {
    let mut a = StudioApp::new();
    let row = audio_row(&a);
    a.studio.tracks[row].lane.inserts.clear();
    a.studio.tracks[row].lane.hosted.clear();
    let id = a.add_hosted_insert(row, view("Gain")).unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == row;
    }
    a.studio.open_page = 3;
    let zone = crate::studio::lower_zone_rect();
    let g = crate::plugins::card_rects(1)[0];
    // a point on the card that is none of its buttons
    let (x, y) = (zone.x + g.card.x + 6.0, zone.y + g.card.y + 6.0);
    assert!(a.double_click(x, y));
    let name = a.studio.tracks[row].header.name.clone();
    assert_eq!(
        a.take_plugin_requests(),
        vec![PluginRequest::OpenEditor {
            row,
            effect_id: id,
            title: format!("Gain - {name}")
        }]
    );
    // a double click on the bypass button is not an editor request
    assert!(!a.double_click(zone.x + g.bypass.x + 2.0, zone.y + g.bypass.y + 2.0));
    assert!(a.take_plugin_requests().is_empty());
    // a faulted plug-in is selected, nothing is asked of the host
    for h in &mut a.studio.tracks[row].lane.hosted {
        h.problem = "stopped after errors".into();
    }
    assert!(a.double_click(x, y));
    assert!(a.take_plugin_requests().is_empty());
    assert_eq!(a.studio.plugin_sel, 0);
}

#[test]
fn a_built_in_effect_goes_on_a_track_by_tag_and_is_refused_on_a_full_track_or_a_folder() {
    let mut a = StudioApp::new();
    let row = audio_row(&a);
    a.studio.tracks[row].lane.inserts.clear();
    a.studio.tracks[row].lane.hosted.clear();
    assert!(a.add_builtin_insert(row, "bogus").is_err());
    a.add_builtin_insert(row, "compressor").unwrap();
    assert_eq!(
        a.studio.tracks[row].lane.inserts,
        vec!["compressor".to_string()]
    );
    a.add_builtin_insert(row, "eq").unwrap();
    a.add_builtin_insert(row, "delay").unwrap();
    for _ in 3..40 {
        a.add_builtin_insert(row, "reverb").unwrap();
    }
    assert!(
        a.add_builtin_insert(row, "reverb").is_ok(),
        "no fixed limit"
    );
    assert_eq!(a.studio.tracks[row].lane.inserts.len(), 41);
    if let Some(f) = a
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == crate::arrangement::RowKind::Folder)
    {
        assert!(a.add_builtin_insert(f, "eq").is_err());
    }
    assert!(a.add_builtin_insert(9999, "eq").is_err());
}

#[test]
fn the_reported_latency_shows_in_the_plugins_header_and_the_device_row_and_follows_changes() {
    let mut a = StudioApp::new();
    let row = audio_row(&a);
    a.studio.tracks[row].lane.inserts.clear();
    a.studio.tracks[row].lane.hosted.clear();
    a.add_hosted_insert(row, view("Lat")).unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == row;
    }
    let header = |a: &StudioApp| {
        crate::studio::plugins_state(&a.studio)
            .editor_header
            .unwrap()
            .1
    };
    let detail = |a: &StudioApp| {
        crate::studio::device_state(&a.studio).rows[0]
            .detail
            .clone()
    };
    // not loaded yet: nothing is invented
    assert!(
        header(&a).contains("latency not known yet"),
        "{}",
        header(&a)
    );
    assert!(
        detail(&a).contains("Latency not known yet"),
        "{}",
        detail(&a)
    );
    // the application fills in the plug-in's report
    for h in &mut a.studio.tracks[row].lane.hosted {
        h.latency_frames = Some(64);
        h.latency_rate = 48000;
    }
    assert!(
        header(&a).contains("latency 64 samples (1.33 ms at 48 kHz)"),
        "{}",
        header(&a)
    );
    assert!(detail(&a).contains("Latency 64 samples (1.33 ms at 48 kHz)"));
    // bypass keeps the figure: the mixer still delays the dry signal by it
    a.studio.tracks[row].lane.insert_off = vec![true];
    assert!(header(&a).contains("64 samples"));
    // the plug-in changes its latency: the text follows
    for h in &mut a.studio.tracks[row].lane.hosted {
        h.latency_frames = Some(128);
    }
    assert!(
        header(&a).contains("128 samples (2.67 ms"),
        "{}",
        header(&a)
    );
    // a stopped plug-in shows its problem, not a latency
    for h in &mut a.studio.tracks[row].lane.hosted {
        h.problem = "stopped after errors (reactivate it)".into();
    }
    assert!(header(&a).contains("NOT PROCESSING") && !header(&a).contains("samples"));
}

#[test]
fn the_program_selector_steps_with_its_arrows_clamps_at_the_ends_and_ignores_the_label() {
    let (mut a, row, id, _) = panel_app();
    {
        let p = &mut a.studio.tracks[row].lane.hosted[0].params[0];
        p.steps = 4;
        p.program = true;
        p.value = 0.0;
        p.names = ["Init", "Warm", "Bright", "Bass", "Pad"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    let t = first_track(&a, 0);
    let (left, mid, right) = (t.x + 4.0, t.x + t.w * 0.5, t.x + t.w - 4.0);
    let y = t.y + 5.0;
    let set = |a: &mut StudioApp| -> Vec<(u32, f64)> {
        a.take_plugin_requests()
            .into_iter()
            .map(|r| match r {
                PluginRequest::SetParam { id, value, .. } => (id, value),
                o => panic!("{o:?}"),
            })
            .collect()
    };
    // previous at the first program: nothing
    a.mouse_down(left, y);
    a.mouse_up();
    assert!(set(&mut a).is_empty());
    // the label does nothing and starts no drag
    a.mouse_down(mid, y);
    assert!(!a.mouse_drag(mid + 30.0, y) || set(&mut a).is_empty());
    a.mouse_up();
    assert!(set(&mut a).is_empty());
    assert_eq!(a.studio.tracks[row].lane.hosted[0].params[0].value, 0.0);
    // next, next: programs 1 and 2 (values 0.25 and 0.5)
    a.mouse_down(right, y);
    a.mouse_up();
    assert_eq!(set(&mut a), vec![(100, 0.25)]);
    a.mouse_down(right, y);
    a.mouse_up();
    assert_eq!(set(&mut a), vec![(100, 0.5)]);
    assert_eq!(
        a.studio.tracks[row].lane.hosted[0].params[0].program_label(),
        "3: Bright"
    );
    // back to the start, and the end is a wall
    a.mouse_down(left, y);
    a.mouse_up();
    assert_eq!(set(&mut a), vec![(100, 0.25)]);
    a.studio.tracks[row].lane.hosted[0].params[0].value = 1.0;
    a.mouse_down(right, y);
    a.mouse_up();
    assert!(set(&mut a).is_empty());
    let _ = id;
}

#[test]
fn a_plugin_with_a_key_input_offers_the_sidechain_button_and_a_choice_is_kept() {
    use super::super::arr::PopupKind;
    let (mut a, row, _id, _) = panel_app();
    let zone = crate::studio::lower_zone_rect();
    let er = crate::plugins::editor_rect(zone.w, zone.h);
    let b = crate::hostparams::key_button(er);
    let (x, y) = (zone.x + b.x + 10.0, zone.y + b.y + 8.0);
    // negative control: no key input, no button
    a.mouse_down(x, y);
    a.mouse_up();
    assert!(
        a.popup.is_none(),
        "a plug-in without a key input has no button"
    );
    // with a key input the button opens the track menu
    a.studio.tracks[row].lane.hosted[0].has_key = true;
    a.mouse_down(x, y);
    a.mouse_up();
    assert!(
        matches!(a.popup.as_ref().map(|p| &p.kind), Some(PopupKind::Sidechain(r, 0)) if *r == row),
        "the menu opens"
    );
    // choosing another audio / MIDI track stores it for this insert (the default studio has one audio track: add a key)
    let mut key = a.studio.tracks[row].clone();
    key.id += 1000;
    key.header.name = "Key".into();
    key.header.selected = false;
    a.studio.tracks.push(key);
    let src = a
        .studio
        .tracks
        .iter()
        .position(|t| {
            t.id != a.studio.tracks[row].id
                && matches!(
                    t.kind,
                    crate::arrangement::RowKind::Audio | crate::arrangement::RowKind::Midi
                )
        })
        .expect("another track exists");
    let sid = a.studio.tracks[src].id;
    a.sidechain_menu_action(row, 0, 100 + src as u32);
    assert_eq!(a.studio.tracks[row].lane.sc_of(0), (sid, true));
    // and "None" takes it away again
    a.sidechain_menu_action(row, 0, 1);
    assert_eq!(a.studio.tracks[row].lane.sc_of(0), (-1, true));
}
