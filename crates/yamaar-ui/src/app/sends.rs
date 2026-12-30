//! Sends (`showSendsEditor`, `MockProject::addSend / removeSend / setSendLevel / setSendState / checkSendRoute /
//! createSendAutomation / clearSendAutomation`): the "Sends" row of a mixer strip opens the editor; its rows change the send
//! state, the level slider also records automation (see `automation_write.rs`).
//! NOT PORTED: drawing the send lane under the track.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::mixer::fader_db_text;
use crate::sends_editor::{self as ed, Content, Layout, RowInfo};
use crate::studio::SendView;

/// The open editor: the track row it belongs to and where it stands.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SendsPanel {
    pub row: usize,
    pub x: f32,
    pub y: f32,
}

fn lane_value(level: f32) -> f32 {
    (level / ed::LEVEL_MAX).clamp(0.0, 1.0)
}

impl StudioApp {
    /// `MockProject::sendsInto`: (sender row, send index) of everything that sends into return `id`.
    fn sends_into(&self, id: i64) -> Vec<(usize, usize)> {
        let mut v = Vec::new();
        for (r, t) in self.studio.tracks.iter().enumerate() {
            for (k, s) in t.lane.sends.iter().enumerate() {
                if s.return_id == id {
                    v.push((r, k));
                }
            }
        }
        v
    }

    fn track_name_of(&self, id: i64) -> String {
        self.studio
            .tracks
            .iter()
            .find(|t| t.id == id)
            .map_or_else(|| "return".to_string(), |t| t.header.name.clone())
    }

    /// What the editor of `row` shows now.
    fn sends_content(&self, row: usize) -> Option<Content> {
        let t = self.studio.tracks.get(row)?;
        let db = |l: f32| fader_db_text(l);
        if t.lane.is_return {
            let incoming = self
                .sends_into(t.id)
                .into_iter()
                .map(|(r, k)| {
                    let from = &self.studio.tracks[r];
                    let s = &from.lane.sends[k];
                    let mut rest =
                        format!("{}   {}", db(s.level), if s.pre { "pre" } else { "post" });
                    if !s.enabled {
                        rest += "   (off)";
                    } else if s.muted {
                        rest += "   (muted)";
                    }
                    if !s.automation.is_empty() {
                        rest += "   (automated)";
                    }
                    (from.header.name.clone(), from.header.colour, rest)
                })
                .collect();
            return Some(Content {
                title: format!("Return \"{}\"", t.header.name),
                is_return: true,
                rows: Vec::new(),
                incoming,
                can_add: false,
            });
        }
        Some(Content {
            title: format!("Sends of \"{}\"", t.header.name),
            is_return: false,
            rows: t
                .lane
                .sends
                .iter()
                .map(|s| RowInfo {
                    send: s.id,
                    name: self.track_name_of(s.return_id),
                    level: s.level,
                    enabled: s.enabled,
                    muted: s.muted,
                    pre: s.pre,
                    automated: !s.automation.is_empty(),
                })
                .collect(),
            incoming: Vec::new(),
            can_add: !t.lane.no_sends,
        })
    }

    pub(super) fn sends_layout(&self) -> Option<(Layout, Content)> {
        let p = self.sends_panel?;
        let c = self.sends_content(p.row)?;
        Some((ed::layout(p.x, p.y, &c), c))
    }

    /// A press on the "Sends" row of strip `row` (strip at `sx`, `sw` wide): opens the editor above it.
    pub(super) fn open_sends(&mut self, row: usize, sx: f32, sw: f32) {
        let Some(t) = self.studio.tracks.get(row) else {
            return;
        };
        if t.lane.no_sends && !t.lane.is_return {
            return;
        }
        let Some(c) = self.sends_content(row) else {
            return;
        };
        let h = ed::layout(0.0, 0.0, &c).panel.h;
        let x =
            (sx + sw * 0.5 - ed::W * 0.5).clamp(8.0, (crate::studio::vw() - ed::W - 8.0).max(8.0));
        let y = (crate::studio::mixer_y() - h - 6.0).max(8.0);
        self.sends_panel = Some(SendsPanel { row, x, y });
    }

    /// The editor takes a press inside it (a press outside closes it and goes on to whatever is under it).
    pub(super) fn sends_panel_click(&mut self, x: f32, y: f32) -> Option<bool> {
        self.sends_panel?;
        let Some((l, c)) = self.sends_layout() else {
            self.sends_panel = None;
            return Some(true);
        };
        if !hit(l.panel, x, y) {
            self.sends_panel = None; // like a call-out box: it goes away and the press carries on to what is under it
            return None;
        }
        let row = self.sends_panel?.row;
        if l.add.is_some_and(|a| hit(a, x, y)) {
            self.open_send_add_menu(row, x, y);
            return Some(true);
        }
        for (info, g) in c.rows.iter().zip(&l.rows) {
            let send = info.send;
            if hit(g.on, x, y) || hit(g.pre, x, y) || hit(g.mute, x, y) {
                let (on, pre, mute) = (hit(g.on, x, y), hit(g.pre, x, y), hit(g.mute, x, y));
                self.edit(move |a| {
                    let Some(s) = a.studio.tracks[row]
                        .lane
                        .sends
                        .iter_mut()
                        .find(|s| s.id == send)
                    else {
                        return false;
                    };
                    if on {
                        s.enabled = !s.enabled;
                    } else if pre {
                        s.pre = !s.pre;
                    } else if mute {
                        s.muted = !s.muted;
                    }
                    true
                });
                return Some(true);
            }
            if hit(g.remove, x, y) {
                if !self.remove_send_typed(row, send) {
                    self.edit(move |a| {
                        a.studio.tracks[row].lane.sends.retain(|s| s.id != send);
                        true
                    });
                }
                return Some(true);
            }
            if hit(g.level, x, y) {
                self.gesture = Some((self.mix(), false));
                let double = self.sends_clicked.is_some_and(|(t, s, px)| {
                    s == send && self.clock - t < 0.4 && (px - x).abs() < 4.0
                });
                self.sends_clicked = if double {
                    None
                } else {
                    Some((self.clock, send, x))
                };
                let v = if double {
                    1.0
                } else {
                    ed::level_at(g.level, x)
                };
                self.set_send_level(row, send, v);
                if !double {
                    self.drag = Some(Drag::SendLevel(row, send, g.level));
                }
                self.commit_gesture();
                return Some(true);
            }
        }
        Some(true)
    }

    /// The slider is being dragged.
    pub(super) fn send_level_drag(&mut self, row: usize, send: i64, slider: Rect, x: f32) -> bool {
        self.set_send_level(row, send, ed::level_at(slider, x));
        true
    }

    /// `MockProject::setSendLevel`: records the value when Automation Write is on, then sets it.
    fn set_send_level(&mut self, row: usize, send: i64, level: f32) {
        let Some(s) = self
            .studio
            .tracks
            .get_mut(row)
            .and_then(|t| t.lane.sends.iter_mut().find(|s| s.id == send))
        else {
            return;
        };
        s.level = level.clamp(0.0, ed::LEVEL_MAX);
        let (auto, lv) = (!s.automation.is_empty(), lane_value(s.level));
        self.record_send(row, send, lv);
        if self.studio.header.auto_read && !self.studio.header.auto_write && auto {
            self.studio.status_message = "This send level follows its automation during playback (turn Automation Read off, or clear the automation, to use this control).".into();
        }
    }

    /// Right button on a send's level slider: "Create / Show / Clear send level automation".
    pub(super) fn sends_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some(row) = self.sends_panel.map(|p| p.row) else {
            return false;
        };
        let Some((l, c)) = self.sends_layout() else {
            return false;
        };
        for (info, g) in c.rows.iter().zip(&l.rows) {
            if hit(g.level, x, y) {
                let items = vec![
                    MenuItem::new(
                        1,
                        if info.automated {
                            "Show send level automation"
                        } else {
                            "Create send level automation"
                        },
                    ),
                    MenuItem::enabled(2, "Clear send level automation", info.automated),
                ];
                self.popup = Some(Popup::new(
                    PopupKind::SendAuto(row, info.send),
                    x,
                    y,
                    0.0,
                    items,
                    None,
                ));
                return true;
            }
        }
        hit(l.panel, x, y)
    }

    pub(super) fn send_auto_action(&mut self, row: usize, send: i64, id: u32) {
        if !self
            .studio
            .tracks
            .get(row)
            .is_some_and(|t| t.lane.sends.iter().any(|s| s.id == send))
        {
            return;
        }
        match id {
            1 => self.show_send_lane(row, send),
            2 => self.clear_send_lane(row, send),
            _ => {}
        }
    }

    /// `MockProject::checkSendRoute`: why `from` cannot send to return `ret` ("" = it can).
    pub(super) fn check_send_route(&self, from: usize, ret: i64) -> String {
        let (Some(f), Some(r)) = (
            self.studio.tracks.get(from),
            self.studio.tracks.iter().find(|t| t.id == ret),
        ) else {
            return "That track no longer exists.".into();
        };
        if f.id == ret {
            return "A track cannot send to itself.".into();
        }
        if !r.lane.is_return {
            return "Sends can only go to a return track.".into();
        }
        if f.lane.no_sends
            || f.lane.is_return
            || f.kind == RowKind::Folder
            || f.kind == RowKind::Master
        {
            return if f.lane.is_return {
                "A return track cannot send to another return (that could feed back).".into()
            } else {
                "Only audio and MIDI tracks have sends.".into()
            };
        }
        if f.lane.sends.iter().any(|s| s.return_id == ret) {
            return format!("'{}' already sends to '{}'.", f.header.name, r.header.name);
        }
        String::new()
    }

    /// Typed `AddSend` of the ProjectManager (validated, cycle-checked, one undo step). False when the row is not a project track.
    fn add_send_typed(&mut self, row: usize, ret: i64) -> bool {
        use yamaar_edit::manager::ProjectCommand as C;
        use yamaar_model::ids::TrackId;
        if !self.is_backed() {
            return false;
        }
        let from = self.studio.tracks[row].id;
        let ok = self
            .manager
            .as_ref()
            .is_some_and(|m| m.project().track(from).is_some() && m.project().track(ret).is_some());
        if !ok {
            return false;
        }
        let cmd = C::AddSend {
            channel: TrackId::new(from).into(),
            to: TrackId::new(ret),
        };
        if let Err(e) = self.apply_command(cmd) {
            self.studio.status_message = e.to_string();
        }
        true
    }

    /// Typed `RemoveSend` of the ProjectManager. False when the row is not a project track that has that send.
    fn remove_send_typed(&mut self, row: usize, send: i64) -> bool {
        use yamaar_edit::manager::ProjectCommand as C;
        use yamaar_model::ids::TrackId;
        if !self.is_backed() {
            return false;
        }
        let from = self.studio.tracks[row].id;
        let ok = self.manager.as_ref().is_some_and(|m| {
            m.project()
                .track(from)
                .is_some_and(|t| t.sends.iter().any(|s| s.id == send))
        });
        if !ok {
            return false;
        }
        if let Err(e) = self.apply_command(C::RemoveSend {
            channel: TrackId::new(from).into(),
            send,
        }) {
            self.studio.status_message = e.to_string();
        }
        true
    }

    fn open_send_add_menu(&mut self, row: usize, x: f32, y: f32) {
        let mut items = Vec::new();
        for (k, r) in self
            .studio
            .tracks
            .iter()
            .filter(|t| t.lane.is_return)
            .enumerate()
        {
            let problem = self.check_send_route(row, r.id);
            items.push(MenuItem::enabled(
                k as u32 + 1,
                &format!(
                    "Send to {}{}",
                    r.header.name,
                    if problem.is_empty() {
                        ""
                    } else {
                        "   (already sending)"
                    }
                ),
                problem.is_empty(),
            ));
        }
        if !items.is_empty() {
            items.push(MenuItem::separator());
        }
        items.push(MenuItem::new(1000, "New return track + send"));
        self.popup = Some(Popup::new(PopupKind::SendAdd(row), x, y, 0.0, items, None));
    }

    /// `MockProject::addSend` (level 1.0, post-fader).
    pub(super) fn send_add_action(&mut self, row: usize, id: u32) {
        if id == 1000 {
            self.new_return_and_send(row);
            return;
        }
        let Some(ret) = self
            .studio
            .tracks
            .iter()
            .filter(|t| t.lane.is_return)
            .nth((id as usize).wrapping_sub(1))
            .map(|t| t.id)
        else {
            return;
        };
        let problem = self.check_send_route(row, ret);
        if !problem.is_empty() {
            self.studio.status_message = problem;
            return;
        }
        let next = self
            .studio
            .tracks
            .iter()
            .flat_map(|t| &t.lane.sends)
            .map(|s| s.id)
            .max()
            .unwrap_or(0)
            + 1;
        if self.add_send_typed(row, ret) {
            self.studio.status_message = format!(
                "'{}' sends to '{}' (post-fader).",
                self.studio.tracks[row].header.name,
                self.track_name_of(ret)
            );
            return;
        }
        self.edit(move |a| {
            a.studio.tracks[row].lane.sends.push(SendView {
                id: next,
                return_id: ret,
                level: 1.0,
                enabled: true,
                muted: false,
                pre: false,
                automation: Vec::new(),
            });
            true
        });
        self.studio.status_message = format!(
            "'{}' sends to '{}' (post-fader).",
            self.studio.tracks[row].header.name,
            self.track_name_of(ret)
        );
    }

    pub(super) fn draw_sends_panel(
        &self,
        c: &mut yamaar_gfx::Canvas,
        p: &crate::palette::Palette,
        f: &crate::lcd::UiFonts,
    ) {
        if let Some((l, content)) = self.sends_layout() {
            ed::draw(c, p, f, &l, &content, self.studio.hover_pos);
        }
    }

    /// The panel's current geometry and content, for tests.
    pub fn sends_panel_view(&self) -> Option<(Layout, Content)> {
        self.sends_layout()
    }
}
