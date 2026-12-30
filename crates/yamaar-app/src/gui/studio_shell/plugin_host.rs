//! Plug-in manager window, hosted plug-in status and parameters, and plug-in requests from the UI.

use super::*;

impl StudioShell {
    /// The Plugin Manager page: opens the back end when the page is first shown, then carries out its actions.
    pub(super) fn drive_plugin_manager(&mut self) {
        // the Dashboard page, or Studio Settings > Plugin management: both operate the same manager
        let on_page = (self.app.screen == yamaar_ui::app::Screen::Dashboard
            && self.app.dashboard.page == yamaar_ui::pluginmgr::PAGE)
            || self.app.plugin_settings_open();
        if on_page {
            self.pm_add_state();
        }
        if !on_page {
            if let Some(h) = self.plugin_manager.as_mut() {
                if !h.scanning() {
                    h.left_page();
                    return;
                }
            } else {
                return;
            }
        }
        if self.plugin_manager.is_none() {
            let Some(dir) = self.config_dir.clone() else {
                let pm = &mut self.app.dashboard.plugins;
                pm.formats =
                    "Plugin management is not available: this session has no settings folder."
                        .into();
                pm.can_scan = false;
                if self.app.plugin_settings_open() {
                    self.app.sync_plugins_view();
                    self.dirty = true;
                }
                return;
            };
            self.plugin_manager = Some(crate::plugin_manager::PmHost::open(&dir));
        }
        let mut adds = Vec::new();
        if let Some(h) = self.plugin_manager.as_mut() {
            if h.drive(&mut self.app.dashboard.plugins) {
                self.dirty = true;
            }
            adds = h.take_adds();
            if h.take_gate_changed() && crate::plugins::existing().is_some() {
                if let (Some(engine), Some(m)) = (self.engine.as_mut(), self.app.manager.as_ref()) {
                    engine.update_project(m.project());
                }
            }
        }
        for view in adds {
            self.add_hosted_to_selected(view);
        }
        if self.app.plugin_settings_open() {
            self.app.sync_plugins_view();
            self.dirty = true;
        }
    }

    /// Tells the Plugin Manager page whether "Add to selected track" can be done now, and where it would go.
    pub(super) fn pm_add_state(&mut self) {
        use yamaar_ui::arrangement::RowKind;
        let sel = self
            .app
            .studio
            .tracks
            .iter()
            .position(|t| t.header.selected);
        let pm = &mut self.app.dashboard.plugins;
        pm.add_block = match sel.map(|i| &self.app.studio.tracks[i]) {
            None if self.app.manager.is_none() => Some("no project is open".into()),
            None => Some("no track is selected in the Studio".into()),
            Some(t) if t.kind == RowKind::Folder => Some("a folder has no inserts".into()),
            Some(_) if self.app.manager.is_none() => Some("no project is open".into()),
            Some(_) => None,
        };
        pm.add_target = sel
            .map(|i| self.app.studio.tracks[i].header.name.clone())
            .unwrap_or_default();
    }

    /// The mixer insert workflow for a hosted plug-in: gate check, then an insert on the selected track (the project effect
    /// is made by the next sync, the engine loads it by the update that follows).
    pub(super) fn add_hosted_to_selected(&mut self, view: yamaar_ui::studio::HostedView) {
        let note = match self
            .app
            .studio
            .tracks
            .iter()
            .position(|t| t.header.selected)
        {
            None => Err("no track is selected in the Studio".to_string()),
            Some(row) if crate::plugin_manager::builtin_tag(&view.uid).is_some() => {
                let tag = crate::plugin_manager::builtin_tag(&view.uid).unwrap_or("");
                self.app.add_builtin_insert(row, tag)
            }
            Some(row) => {
                let uid = view.uid.clone();
                self.app
                    .add_hosted_insert_with(row, view.clone(), |id| {
                        crate::plugins::ensure().new_effect(id, &uid)
                    })
                    .map(|_| ())
            }
        };
        let pm = &mut self.app.dashboard.plugins;
        pm.note = match note {
            Ok(()) => format!(
                "Added {} to '{}'.",
                view.name,
                self.app
                    .studio
                    .tracks
                    .iter()
                    .find(|t| t.header.selected)
                    .map_or("", |t| t.header.name.as_str())
            ),
            Err(e) => format!("Could not add {}: {e}", view.name),
        };
        self.dirty = true;
    }

    /// Marks hosted inserts that do not process (missing, disabled, faulted) so the strips and the Device tab say so.
    pub(super) fn refresh_hosted_status(&mut self) {
        let Some(reg) = crate::plugins::existing() else {
            return;
        };
        self.app.plugin_traits = reg.traits().into_iter().collect();
        let mut changed = false;
        let rate = self.engine.as_ref().map_or(0, |e| e.rate());
        let st = &mut self.app.studio;
        let base = st.inserts.virtual_base;
        let on_tracks = st.tracks.iter_mut().map(|t| (t.id, &mut t.lane.hosted));
        let on_inserts = st.inserts.hosted.iter_mut().map(|(n, v)| (base + n, v));
        for (strip, all) in on_tracks.chain(on_inserts) {
            for h in all.iter_mut() {
                let key = (strip, h.effect_id);
                let p = reg.problem(key, &h.uid);
                if p != h.problem {
                    h.problem = p;
                    changed = true;
                }
                let report = reg.report(key).filter(|r| r.installed && !r.faulted);
                // the plug-in's own reported latency (None until its instance exists, and again when it is lost)
                let lat = report.as_ref().map(|r| r.latency);
                if lat != h.latency_frames || rate != h.latency_rate {
                    h.latency_frames = lat;
                    h.latency_rate = rate;
                    changed = true;
                }
                // a side-chain input the plug-in offers (the panel then lets the user choose the key track)
                let has_key = report.is_some_and(|r| r.key_capable);
                if has_key != h.has_key {
                    h.has_key = has_key;
                    changed = true;
                }
            }
        }
        if changed {
            self.dirty = true;
        }
    }

    /// Tells the plug-ins' controllers the values the panel sent, once the slider is let go (see `param_sync`).
    pub(super) fn flush_param_sync(&mut self) {
        if self.param_sync.is_empty() || self.app.dragging() {
            return;
        }
        let Some(reg) = crate::plugins::existing() else {
            self.param_sync.clear();
            return;
        };
        for ((tid, eid, id), v) in std::mem::take(&mut self.param_sync) {
            if let Err(e) = reg.sync_parameter((tid, eid), id, v) {
                self.app.studio.status_message = format!("Cannot update the plug-in's editor: {e}");
                self.dirty = true;
            }
        }
    }

    /// The registry key (engine strip, effect id) of the hosted plug-in the Plugins tab shows: of the selected track, or of the
    /// selected Mixer Insert.
    fn shown_plugin(&self) -> Option<(i64, i64)> {
        use yamaar_ui::studio::hosted_id;
        let st = &self.app.studio;
        let chosen = |len: usize| st.plugin_sel.min(len.saturating_sub(1));
        if let Some(n) = st.fx_insert() {
            let tags = st.inserts.record(n).effect_tags;
            let id = hosted_id(tags.get(chosen(tags.len()))?)?;
            return Some((st.inserts.virtual_base + n, id));
        }
        if st.all_inserts {
            return None;
        }
        let t = st.tracks.iter().find(|t| t.header.selected)?;
        let tag = t.lane.inserts.get(chosen(t.lane.inserts.len()))?;
        Some((t.id, hosted_id(tag)?))
    }

    /// The Studio's record of the hosted plug-in with registry key (`strip`, `effect`).
    fn plugin_view(
        &mut self,
        strip: i64,
        effect: i64,
    ) -> Option<&mut yamaar_ui::studio::HostedView> {
        let st = &mut self.app.studio;
        let base = st.inserts.virtual_base;
        if strip > base {
            return st.inserts.plugin_mut(strip - base, effect);
        }
        let t = st.tracks.iter_mut().find(|t| t.id == strip)?;
        t.lane.hosted.iter_mut().find(|h| h.effect_id == effect)
    }

    /// Fills and refreshes the generic parameter panel of the selected hosted insert (CP09j). Only the selected insert is
    /// looked at, and only while the Plugins tab is open. The parameter list is read once (and again if it is empty);
    /// the visible values are re-read about four times a second - not while a slider is being dragged - because a read
    /// holds the instance for a moment (one audio block may pass dry) and, out of process, is a round trip.
    pub(super) fn refresh_hosted_params(&mut self) {
        use yamaar_ui::hostparams::{rows, HostedParam};
        let Some(reg) = crate::plugins::existing() else {
            return;
        };
        if self.app.studio.open_page != 3 {
            return;
        }
        let Some((tid, eid)) = self.shown_plugin() else {
            return;
        };
        let first = self.app.studio.hosted_scroll;
        let Some(h) = self.plugin_view(tid, eid) else {
            return;
        };
        if h.params.is_empty() {
            let Some(list) = reg.parameters((tid, eid)) else {
                return;
            };
            h.params = list
                .iter()
                .filter(|p| !p.is_bypass() && !p.read_only())
                .map(|p| HostedParam {
                    id: p.id,
                    name: if p.title.is_empty() {
                        p.short_title.clone()
                    } else {
                        p.title.clone()
                    },
                    units: p.units.clone(),
                    value: p.default_normalized as f32,
                    default: p.default_normalized as f32,
                    steps: p.step_count,
                    program: p.is_program_change(),
                    text: String::new(),
                    // the plug-in's own name for each program (read once; "" where it gives none)
                    names: if p.is_program_change() && (1..=127).contains(&p.step_count) {
                        (0..=p.step_count)
                            .map(|i| {
                                reg.parameter_text((tid, eid), p.id, i as f64 / p.step_count as f64)
                                    .unwrap_or_default()
                            })
                            .collect()
                    } else {
                        Vec::new()
                    },
                })
                .collect();
            self.last_param_read = Instant::now() - Duration::from_secs(1);
            self.dirty = true;
        }
        if self.app.dragging() || self.last_param_read.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_param_read = Instant::now();
        let zone = yamaar_ui::studio::lower_zone_rect();
        let card = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
        let Some(h) = self.plugin_view(tid, eid) else {
            return;
        };
        let mut changed = false;
        for r in rows(card, first, h.params.len()) {
            let p = &mut h.params[r.index];
            if let Some(v) = reg.parameter_value((tid, eid), p.id) {
                let v = v.clamp(0.0, 1.0) as f32;
                if (v - p.value).abs() > 1e-6 {
                    p.value = v;
                    changed = true;
                }
                if p.is_selector() && p.names.is_empty() {
                    // no names listed: the plug-in's text for the current value (if it gives one) is what the selector shows
                    let t = reg
                        .parameter_text((tid, eid), p.id, v as f64)
                        .unwrap_or_default();
                    if t != p.text {
                        p.text = t;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.dirty = true;
        }
    }

    /// Carries out what the user asked of hosted inserts (open the editor window, reactivate, set a parameter).
    pub(super) fn handle_plugin_requests(&mut self) {
        use yamaar_ui::app::PluginRequest;
        for req in self.app.take_plugin_requests() {
            // a request about a plug-in of a Mixer Insert or a Beat Station channel is the same request on another strip
            let (mut insert, mut channel) = (None, None);
            let req = match req {
                PluginRequest::OnInsert { insert: n, request } => {
                    insert = Some(n);
                    *request
                }
                PluginRequest::OnChannel {
                    channel: c,
                    request,
                } => {
                    channel = Some(c);
                    *request
                }
                other => other,
            };
            if let PluginRequest::Add {
                row,
                key,
                name,
                vendor,
                instrument,
            } = req
            {
                let view = yamaar_ui::studio::HostedView {
                    effect_id: 0,
                    format: crate::plugins::ensure().format_name(&key).into(),
                    uid: key,
                    name: name.clone(),
                    vendor,
                    instrument,
                    problem: String::new(),
                    latency_frames: None,
                    latency_rate: 0,
                    has_key: false,
                    params: Vec::new(),
                };
                let res = if self.app.manager.is_none() {
                    Err("no project is open".to_string())
                } else if channel.is_some() {
                    let uid = view.uid.clone();
                    self.app
                        .add_plugin_channel(|id| crate::plugins::ensure().new_effect(id, &uid))
                        .map(|_| ())
                } else if let Some(n) = insert {
                    let uid = view.uid.clone();
                    self.app
                        .add_plugin_to_insert(n, |id| crate::plugins::ensure().new_effect(id, &uid))
                        .map(|_| ())
                } else {
                    let uid = view.uid.clone();
                    self.app
                        .add_hosted_insert_with(row, view, |id| {
                            crate::plugins::ensure().new_effect(id, &uid)
                        })
                        .map(|_| ())
                };
                self.app.studio.status_message = match res {
                    Ok(()) => format!("Added {name}."),
                    Err(e) => format!("Could not add {name}: {e}"),
                };
                self.dirty = true;
                continue;
            }
            let (row, eid) = match &req {
                PluginRequest::OpenEditor { row, effect_id, .. }
                | PluginRequest::Reactivate { row, effect_id }
                | PluginRequest::SetParam { row, effect_id, .. } => (*row, *effect_id),
                PluginRequest::Add { .. }
                | PluginRequest::OnInsert { .. }
                | PluginRequest::OnChannel { .. } => continue,
            };
            let strip = match (insert, channel) {
                (Some(n), _) => Some(self.app.studio.inserts.virtual_base + n),
                (_, Some(c)) => Some(yamaar_model::rack_instruments::strip_id(
                    yamaar_model::ids::ChannelId::new(c),
                )),
                _ => self.app.studio.tracks.get(row).map(|t| t.id),
            };
            let Some(tid) = strip else {
                continue;
            };
            let msg = match (crate::plugins::existing(), &req) {
                (None, _) => {
                    "No plug-in is loaded yet (start playback or open a project with the plug-in)."
                        .to_string()
                }
                (Some(reg), PluginRequest::OpenEditor { title, .. }) => {
                    match reg.open_editor((tid, eid), title) {
                        Ok(()) => format!("Opened the editor of {title}."),
                        Err(e) => format!("Cannot open the plug-in editor: {e}"),
                    }
                }
                (Some(reg), PluginRequest::SetParam { id, value, .. }) => {
                    // a slider drag makes many of these: only a refusal is worth a message
                    match reg.set_parameter((tid, eid), *id, *value) {
                        Ok(()) => {
                            self.param_sync.insert((tid, eid, *id), *value);
                        }
                        Err(e) => {
                            self.app.studio.status_message =
                                format!("Cannot set the parameter: {e}");
                            self.dirty = true;
                        }
                    }
                    continue;
                }
                (Some(reg), PluginRequest::Reactivate { .. }) => match reg.reactivate((tid, eid)) {
                    Ok(()) => "The plug-in is back in the signal path.".to_string(),
                    Err(e) => format!("Cannot reactivate the plug-in: {e}"),
                },
                (Some(_), _) => continue, // Add was carried out above
            };
            self.app.studio.status_message = msg;
            self.dirty = true;
        }
    }
}
