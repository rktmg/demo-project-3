//! The Mixer Graph overlay (View > Mixer Graph): the routing of the open project as nodes and connections. Drag from a track to
//! another to connect them in the chosen mode (Send, Output or Side-chain); click a connection and press Delete (or the Remove
//! button) to take it away. Every change is a typed project command applied by the ProjectManager (one undo step, all or
//! nothing); a connection the project refuses (a loop, a send to something that is not a Return) shows the project's own reason
//! and changes nothing. While you drag, the track under the pointer is tinted by a dry run of the very same command.

use super::*;
use crate::mixer_graph::{self as mg, EdgeKind, Graph};
use crate::palette::radius;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_gfx::Point;
use yamaar_model::ids::TrackId;
use yamaar_model::{EffectKind, TrackKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GMode {
    Send,
    Output,
    Sidechain,
    /// Drag a track onto a folder to put it inside; the connection can be removed to take it out.
    Folder,
    /// Drag a track to a new place; the place is saved with the project.
    Move,
}

#[derive(Clone, Debug)]
pub(super) struct GraphUi {
    mode: GMode,
    /// Dragging from this track: (id, pointer x, y).
    drag: Option<(i64, f32, f32)>,
    sel: Option<mg::Edge>,
    msg: String,
}

fn panel() -> Rect {
    let (w, h) = (crate::studio::vw(), crate::studio::vh());
    Rect::new(40.0, 56.0, (w - 80.0).max(200.0), (h - 120.0).max(160.0))
}

/// The area the nodes are laid out in.
fn area() -> Rect {
    let p = panel();
    Rect::new(p.x, p.y + 76.0, p.w, p.h - 76.0 - 34.0)
}

fn mode_btn(k: usize) -> Rect {
    let p = panel();
    Rect::new(p.x + 20.0 + k as f32 * 96.0, p.y + 44.0, 88.0, 24.0)
}
fn remove_btn() -> Rect {
    let p = panel();
    Rect::new(p.x + 20.0 + 5.0 * 96.0 + 12.0, p.y + 44.0, 160.0, 24.0)
}
fn close_btn() -> Rect {
    let p = panel();
    Rect::new(p.x + p.w - 34.0, p.y + 10.0, 24.0, 24.0)
}

const MODES: [(GMode, &str); 5] = [
    (GMode::Send, "Send"),
    (GMode::Output, "Output"),
    (GMode::Sidechain, "Side-chain"),
    (GMode::Folder, "Folder"),
    (GMode::Move, "Move"),
];

impl StudioApp {
    pub fn open_mixer_graph(&mut self) {
        if !self.is_backed() {
            self.studio.status_message = "Open a project to see its routing.".into();
            return;
        }
        self.mixer_graph = Some(GraphUi {
            mode: GMode::Send,
            drag: None,
            sel: None,
            msg: "Drag from a track to another to connect them.".into(),
        });
    }

    pub fn mixer_graph_open(&self) -> bool {
        self.mixer_graph.is_some()
    }

    /// The graph as it is laid out now (what the overlay shows); None when the overlay is closed.
    pub fn mixer_graph_layout(&self) -> Option<Graph> {
        self.mixer_graph.as_ref()?;
        Some(mg::build(self.manager.as_ref()?.project(), area()))
    }

    /// Chooses the connection mode by name ("Send", "Output", "Side-chain"): what a click on its button does.
    pub fn mixer_graph_mode(&mut self, name: &str) {
        if let (Some(g), Some((m, _))) = (
            self.mixer_graph.as_mut(),
            MODES.iter().find(|(_, n)| *n == name),
        ) {
            g.mode = *m;
        }
    }

    pub fn mixer_graph_message(&self) -> Option<&str> {
        self.mixer_graph.as_ref().map(|g| g.msg.as_str())
    }

    /// The command that connects `from` to `to` in `mode`, or why it cannot be made.
    fn graph_command(&self, mode: GMode, from: i64, to: i64) -> Result<C, String> {
        let p = self.manager.as_ref().ok_or("no project is open")?.project();
        if from == to {
            return Err("A track cannot be connected to itself.".into());
        }
        let (tf, tt) = (TrackId::new(from), TrackId::new(to));
        match mode {
            GMode::Move => Err("Drop the track where it should be placed.".into()),
            GMode::Folder => Ok(C::SetTrackParent {
                track: tf,
                parent: Some(tt),
            }),
            GMode::Send => {
                if p.track(from)
                    .is_some_and(|t| t.sends.iter().any(|s| s.return_id == to))
                {
                    return Err("That send already exists.".into());
                }
                Ok(C::AddSend {
                    channel: tf.into(),
                    to: tt,
                })
            }
            GMode::Output => Ok(C::SetTrackOutput {
                track: tf,
                to: Some(tt),
            }),
            GMode::Sidechain => {
                let t = p.track(to).ok_or("no such track")?;
                if p.track(from).is_some_and(|s| s.kind == TrackKind::Master) {
                    return Err("The Master cannot be a side-chain source.".into());
                }
                let e = t
                    .effects
                    .iter()
                    .find(|e| e.kind == EffectKind::Compressor && e.sidechain_source().is_none())
                    .or_else(|| t.effects.iter().find(|e| e.kind == EffectKind::Compressor))
                    .ok_or_else(|| format!("{} has no compressor to key.", t.name))?;
                Ok(C::SetSidechain {
                    channel: tt.into(),
                    effect: e.id,
                    source: Some(tf),
                })
            }
        }
    }

    /// A dry run on a copy: the project's own reason when `cmd` would be refused.
    fn graph_dry_run(&self, cmd: &C) -> Result<(), String> {
        let p = self.manager.as_ref().ok_or("no project is open")?.project();
        ProjectManager::new(p.clone())
            .apply(cmd.clone())
            .map_err(|e| e.to_string())
    }

    /// The Mixer Graph overlay: close, the mode buttons, Remove, the track nodes and the connections (the rectangles of
    /// `mixer_graph_click`). Window coordinates throughout: the overlay is not zone-local.
    pub(super) fn mixer_graph_tip(&self, x: f32, y: f32) -> Option<crate::tooltip::TipTarget> {
        use crate::tips::mixer_graph as t;
        use crate::tooltip::TipTarget;
        let g = self.mixer_graph.as_ref()?;
        if !hit(panel(), x, y) {
            return None;
        }
        if hit(close_btn(), x, y) {
            return Some(TipTarget::new("graph.close", close_btn(), t::CLOSE));
        }
        for (k, _) in MODES.iter().enumerate() {
            let r = mode_btn(k);
            if hit(r, x, y) {
                return Some(TipTarget::indexed("graph.mode", k, r, t::MODES[k]));
            }
        }
        if g.sel.is_some() && hit(remove_btn(), x, y) {
            return Some(TipTarget::new("graph.remove", remove_btn(), t::REMOVE));
        }
        let graph = self.mixer_graph_layout()?;
        if let Some(n) = graph.node_at(x, y) {
            return Some(TipTarget::indexed(
                "graph.node",
                n.id as usize,
                n.rect,
                t::node(&n.name),
            ));
        }
        if let Some(e) = graph.edge_at(x, y, 6.0) {
            let from = graph.node(e.from).map_or("?", |n| n.name.as_str());
            let to = graph.node(e.to).map_or("?", |n| n.name.as_str());
            let text = t::edge(from, to, t::edge_kind(&e.kind));
            let (fr, tr) = (graph.node(e.from)?.rect, graph.node(e.to)?.rect);
            let r = Rect::new(
                fr.x.min(tr.x),
                fr.y.min(tr.y),
                (fr.x - tr.x).abs().max(fr.w).max(tr.w),
                (fr.y - tr.y).abs().max(fr.h).max(tr.h),
            );
            return Some(TipTarget::new("graph.edge", r, text));
        }
        None
    }

    /// A press while the overlay is open. Some(handled): it is modal, so every press is handled.
    pub(super) fn mixer_graph_click(&mut self, x: f32, y: f32) -> Option<bool> {
        let g = self.mixer_graph.as_ref()?;
        let _ = g;
        if hit(close_btn(), x, y) || !hit(panel(), x, y) {
            self.mixer_graph = None;
            return Some(true);
        }
        for (k, (m, _)) in MODES.iter().enumerate() {
            if hit(mode_btn(k), x, y) {
                if let Some(g) = self.mixer_graph.as_mut() {
                    g.mode = *m;
                }
                return Some(true);
            }
        }
        let sel = self.mixer_graph.as_ref().and_then(|g| g.sel);
        if sel.is_some() && hit(remove_btn(), x, y) {
            self.mixer_graph_remove();
            return Some(true);
        }
        let graph = self.mixer_graph_layout()?;
        if let Some(n) = graph.node_at(x, y) {
            let id = n.id;
            if let Some(g) = self.mixer_graph.as_mut() {
                g.drag = Some((id, x, y));
                g.sel = None;
                g.msg = if g.mode == GMode::Move {
                    format!("Drag {} to where it should be.", n.name)
                } else {
                    format!("Drag {} onto the track it should feed.", n.name)
                };
            }
            self.drag = Some(Drag::Graph);
        } else if let Some(e) = graph.edge_at(x, y, 6.0) {
            if let Some(g) = self.mixer_graph.as_mut() {
                g.sel = Some(e);
                g.msg = "Connection selected: press Delete to remove it.".into();
            }
        } else if let Some(g) = self.mixer_graph.as_mut() {
            g.sel = None;
        }
        Some(true)
    }

    pub(super) fn mixer_graph_move(&mut self, x: f32, y: f32) -> bool {
        let over = self
            .mixer_graph_layout()
            .and_then(|g| g.node_at(x, y).map(|n| (n.id, n.name.clone())));
        let from = self.mixer_graph.as_ref().and_then(|g| g.drag).map(|d| d.0);
        let mode = self.mixer_graph.as_ref().map(|g| g.mode);
        let msg = match (from, over, mode) {
            (Some(f), Some((t, name)), Some(m)) if f != t => Some(
                match self
                    .graph_command(m, f, t)
                    .and_then(|c| self.graph_dry_run(&c))
                {
                    Ok(()) => format!("Release to connect to {name}."),
                    Err(e) => e,
                },
            ),
            _ => None,
        };
        if let Some(g) = self.mixer_graph.as_mut() {
            if let Some(d) = g.drag.as_mut() {
                d.1 = x;
                d.2 = y;
            }
            if let Some(m) = msg {
                g.msg = m;
            }
        }
        true
    }

    pub(super) fn mixer_graph_release(&mut self, at: Option<(f32, f32)>) {
        let Some(g) = self.mixer_graph.as_mut() else {
            return;
        };
        let Some((from, ..)) = g.drag.take() else {
            return;
        };
        let mode = g.mode;
        let (Some((x, y)), Some(graph)) = (at, self.mixer_graph_layout()) else {
            return;
        };
        if mode == GMode::Move {
            self.mixer_graph_place(from, x, y, &graph);
            return;
        }
        let Some(to) = graph.node_at(x, y).map(|n| n.id) else {
            return;
        };
        if to == from {
            return;
        }
        let msg = match self.graph_command(mode, from, to) {
            Ok(c) => match self.apply_command(c) {
                Ok(()) => "Connected.".to_string(),
                Err(e) => e.to_string(),
            },
            Err(e) => e,
        };
        if let Some(g) = self.mixer_graph.as_mut() {
            g.msg = msg;
        }
    }

    /// Saves the new place of node `id` (the pointer is at `(x, y)`) as the typed `SetGraphLayout`: ONE undo step. The places of
    /// the nodes saved before are kept; the others stay laid out by the signal flow.
    fn mixer_graph_place(&mut self, id: i64, x: f32, y: f32, graph: &Graph) {
        let a = area();
        let nx = (x - a.x - mg::NODE_W * 0.5).clamp(0.0, (a.w - mg::NODE_W).max(0.0));
        let ny = (y - a.y - mg::NODE_H * 0.5).clamp(0.0, (a.h - mg::NODE_H).max(0.0));
        let Some(m) = self.manager.as_ref() else {
            return;
        };
        let mut nodes: Vec<(TrackId, f64, f64)> =
            yamaar_model::routing::graph_positions(m.project())
                .into_iter()
                .filter(|(t, ..)| *t != id && graph.node(*t).is_some())
                .map(|(t, px, py)| (TrackId::new(t), px, py))
                .collect();
        nodes.push((TrackId::new(id), f64::from(nx), f64::from(ny)));
        let msg = match self.apply_command(C::SetGraphLayout { nodes }) {
            Ok(()) => "Moved.".to_string(),
            Err(e) => e.to_string(),
        };
        if let Some(g) = self.mixer_graph.as_mut() {
            g.msg = msg;
        }
    }

    /// Removes the selected connection (Delete key or the Remove button).
    pub(super) fn mixer_graph_remove(&mut self) {
        let Some(e) = self.mixer_graph.as_ref().and_then(|g| g.sel) else {
            return;
        };
        let (tf, tt) = (TrackId::new(e.from), TrackId::new(e.to));
        let cmd = match e.kind {
            EdgeKind::Send(send) => Some(C::RemoveSend {
                channel: tf.into(),
                send,
            }),
            EdgeKind::Output => Some(C::SetTrackOutput {
                track: tf,
                to: None,
            }),
            EdgeKind::Sidechain(effect) => Some(C::SetSidechain {
                channel: tt.into(),
                effect,
                source: None,
            }),
            EdgeKind::Folder => Some(C::SetTrackParent {
                track: tf,
                parent: None,
            }),
        };
        let msg = match cmd {
            Some(c) => match self.apply_command(c) {
                Ok(()) => "Connection removed.".to_string(),
                Err(e) => e.to_string(),
            },
            None => "Nothing to remove.".to_string(),
        };
        if let Some(g) = self.mixer_graph.as_mut() {
            g.sel = None;
            g.msg = msg;
        }
    }

    /// Keys while the overlay is open: Escape closes, Delete removes the selected connection.
    pub(super) fn mixer_graph_key(&mut self, k: AppKey) -> Option<bool> {
        self.mixer_graph.as_ref()?;
        match k {
            AppKey::Escape => self.mixer_graph = None,
            AppKey::Delete | AppKey::Backspace => self.mixer_graph_remove(),
            _ => {}
        }
        Some(true)
    }

    pub(super) fn draw_mixer_graph(
        &self,
        c: &mut Canvas,
        p: &crate::palette::Palette,
        f: &UiFonts,
    ) {
        let Some(ui) = &self.mixer_graph else {
            return;
        };
        let Some(graph) = self.mixer_graph_layout() else {
            return;
        };
        c.fill_rect(
            Rect::new(0.0, 0.0, crate::studio::vw(), crate::studio::vh()),
            yamaar_gfx::Color::BLACK.with_alpha_f(0.45),
        );
        let r = panel();
        c.fill_rounded_rect(r, radius::for_rect(r), p.panel);
        c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.border);
        draw_text(
            c,
            &f.bold,
            "Mixer Graph",
            Rect::new(r.x + 20.0, r.y + 12.0, 300.0, 22.0),
            15.0,
            Justify::Left,
            p.text,
        );
        let cb = close_btn();
        draw_text(c, &f.bold, "x", cb, 14.0, Justify::Centre, p.text_dim);
        for (k, (m, name)) in MODES.iter().enumerate() {
            let b = mode_btn(k);
            let on = ui.mode == *m;
            c.fill_rounded_rect(
                b,
                radius::for_rect(b),
                if on { p.accent } else { p.panel_sunken },
            );
            c.stroke_rounded_rect(b, radius::for_rect(b), 1.0, p.border);
            draw_text(
                c,
                &f.bold,
                name,
                b,
                11.5,
                Justify::Centre,
                if on { p.ink_on(p.accent) } else { p.text },
            );
        }
        if ui.sel.is_some() {
            let b = remove_btn();
            c.fill_rounded_rect(b, radius::for_rect(b), p.danger);
            draw_text(
                c,
                &f.bold,
                "Remove connection",
                b,
                11.5,
                Justify::Centre,
                p.ink_on(p.danger),
            );
        }
        c.save();
        c.clip_rect(Rect::new(r.x, r.y + 74.0, r.w, r.h - 74.0));
        let edge_colour = |k: EdgeKind| match k {
            EdgeKind::Send(_) => p.accent,
            EdgeKind::Output => p.ok,
            EdgeKind::Folder => p.text_dim,
            EdgeKind::Sidechain(_) => p.warn,
        };
        for e in &graph.edges {
            let (Some(a), Some(b)) = (graph.node(e.from), graph.node(e.to)) else {
                continue;
            };
            let (s, t) = mg::ends(a.rect, b.rect);
            let selected = ui.sel == Some(*e);
            let w = if selected { 3.0 } else { 1.5 };
            let col = edge_colour(e.kind);
            if matches!(e.kind, EdgeKind::Sidechain(_)) {
                // dashed
                let n = 14;
                for i in (0..n).step_by(2) {
                    let (u, v) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
                    c.draw_line(
                        Point::new(s.x + (t.x - s.x) * u, s.y + (t.y - s.y) * u),
                        Point::new(s.x + (t.x - s.x) * v, s.y + (t.y - s.y) * v),
                        w,
                        col,
                    );
                }
            } else {
                c.draw_line(s, t, w, col);
            }
            // arrow head at the target
            let (dx, dy) = (t.x - s.x, t.y - s.y);
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let (ux, uy) = (dx / len, dy / len);
            c.fill_polygon(
                &[
                    (t.x, t.y),
                    (t.x - ux * 9.0 - uy * 4.5, t.y - uy * 9.0 + ux * 4.5),
                    (t.x - ux * 9.0 + uy * 4.5, t.y - uy * 9.0 - ux * 4.5),
                ],
                col,
            );
        }
        let over = ui
            .drag
            .and_then(|(_, x, y)| graph.node_at(x, y).map(|n| n.id));
        for n in &graph.nodes {
            let mut fill = p.panel_sunken;
            if let (Some((from, ..)), Some(o)) = (ui.drag, over) {
                if o == n.id && o != from {
                    let ok = self
                        .graph_command(ui.mode, from, o)
                        .and_then(|cmd| self.graph_dry_run(&cmd))
                        .is_ok();
                    fill = if ok {
                        p.ok.with_alpha_f(0.45)
                    } else {
                        p.danger.with_alpha_f(0.45)
                    };
                }
            }
            c.fill_rounded_rect(n.rect, radius::for_rect(n.rect), fill);
            c.stroke_rounded_rect(n.rect, radius::for_rect(n.rect), 1.0, p.border);
            let stripe = Rect::new(n.rect.x, n.rect.y, 5.0, n.rect.h);
            c.fill_rounded_rect(stripe, radius::TINY, yamaar_gfx::Color::argb(n.colour));
            let kind = match n.kind {
                TrackKind::Return => "Return",
                TrackKind::Master => "Master",
                TrackKind::Folder => "Folder",
                TrackKind::Midi => "MIDI",
                _ => "",
            };
            let label = if kind.is_empty() {
                n.name.clone()
            } else {
                format!("{}  ({kind})", n.name)
            };
            draw_text(
                c,
                &f.regular,
                &label,
                Rect::new(n.rect.x + 10.0, n.rect.y, n.rect.w - 14.0, n.rect.h),
                11.5,
                Justify::Left,
                p.text,
            );
        }
        if let Some((from, x, y)) = ui.drag {
            if let Some(a) = graph.node(from) {
                c.draw_line(
                    Point::new(a.rect.x + a.rect.w, a.rect.y + a.rect.h * 0.5),
                    Point::new(x, y),
                    2.0,
                    p.accent,
                );
            }
        }
        c.restore();
        draw_text(
            c,
            &f.regular,
            &ui.msg,
            Rect::new(r.x + 20.0, r.y + r.h - 30.0, r.w - 40.0, 22.0),
            12.0,
            Justify::Left,
            p.text,
        );
    }
}
