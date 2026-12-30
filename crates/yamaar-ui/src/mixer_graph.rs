//! The Mixer Graph: the project's routing drawn as tracks (nodes) and connections (edges): sends to Returns, outputs to a Return
//! bus, folder membership and compressor side-chain keys. This module only reads a `Project` and lays it out; editing a
//! connection is a typed project command chosen by the caller (`app/mixer_graph_ui.rs`), and every refusal (a loop, a send to a
//! non-Return) comes from the project's own commands, not from a second rule set here.

use yamaar_gfx::{Point, Rect};
use yamaar_model::{Project, TrackKind};

pub const NODE_W: f32 = 132.0;
pub const NODE_H: f32 = 30.0;
const GAP_Y: f32 = 14.0;

/// What a connection is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    /// A send of the source to the Return (the send's id).
    Send(i64),
    /// The source's output goes to this Return bus instead of the Master.
    Output,
    /// The source is a child of this folder.
    Folder,
    /// The source's signal keys the compressor / plug-in (effect id) of the target.
    Sidechain(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: i64,
    pub name: String,
    pub kind: TrackKind,
    pub colour: u32,
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub from: i64,
    pub to: i64,
    pub kind: EdgeKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

/// The connections of `p` between its lane tracks (an Insert's organiser track is no lane and is not drawn).
pub fn edges_of(p: &Project) -> Vec<Edge> {
    let shown = |id: i64| p.tracks.iter().any(|t| t.id == id && !t.auto_organised);
    let mut v = Vec::new();
    for t in p.tracks.iter().filter(|t| !t.auto_organised) {
        for s in &t.sends {
            if shown(s.return_id) {
                v.push(Edge {
                    from: t.id,
                    to: s.return_id,
                    kind: EdgeKind::Send(s.id),
                });
            }
        }
        if t.out_insert >= 0 && shown(t.out_insert) {
            v.push(Edge {
                from: t.id,
                to: t.out_insert,
                kind: EdgeKind::Output,
            });
        }
        if t.parent_id >= 0 && shown(t.parent_id) {
            v.push(Edge {
                from: t.id,
                to: t.parent_id,
                kind: EdgeKind::Folder,
            });
        }
        for e in &t.effects {
            if let Some(src) = e.sidechain_source() {
                if shown(src) && src != t.id {
                    v.push(Edge {
                        from: src,
                        to: t.id,
                        kind: EdgeKind::Sidechain(e.id),
                    });
                }
            }
        }
    }
    v
}

/// Lays `p` out inside `area`: a column per routing depth (a track that only receives is further right), the Master last.
pub fn build(p: &Project, area: Rect) -> Graph {
    let tracks: Vec<_> = p.tracks.iter().filter(|t| !t.auto_organised).collect();
    let edges = edges_of(p);
    let n = tracks.len();
    let pos = |id: i64| tracks.iter().position(|t| t.id == id);
    let mut layer = vec![0usize; n];
    // longest path from a source; a loop (which the project refuses to make, but a file may hold) just stops growing
    for _ in 0..n {
        let mut changed = false;
        for e in &edges {
            if let (Some(a), Some(b)) = (pos(e.from), pos(e.to)) {
                if layer[b] < layer[a] + 1 && layer[a] < n {
                    layer[b] = layer[a] + 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let last = layer.iter().copied().max().unwrap_or(0);
    for (i, t) in tracks.iter().enumerate() {
        if t.kind == TrackKind::Master {
            layer[i] = last + 1;
        }
    }
    let cols = layer.iter().copied().max().unwrap_or(0) + 1;
    let pitch = if cols > 1 {
        (NODE_W + 70.0).min(((area.w - 40.0 - NODE_W) / (cols - 1) as f32).max(NODE_W * 0.5))
    } else {
        0.0
    };
    let mut rows = vec![0usize; cols];
    let saved = yamaar_model::routing::graph_positions(p);
    let nodes = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let col = layer[i];
            let row = rows[col];
            rows[col] += 1;
            // a saved place (relative to the area's origin) wins over the signal-flow layout, kept inside the area
            let rect = match saved.iter().find(|(id, ..)| *id == t.id) {
                Some((_, sx, sy)) => Rect::new(
                    area.x + (*sx as f32).clamp(0.0, (area.w - NODE_W).max(0.0)),
                    area.y + (*sy as f32).clamp(0.0, (area.h - NODE_H).max(0.0)),
                    NODE_W,
                    NODE_H,
                ),
                None => Rect::new(
                    area.x + 20.0 + col as f32 * pitch,
                    area.y + 20.0 + row as f32 * (NODE_H + GAP_Y),
                    NODE_W,
                    NODE_H,
                ),
            };
            Node {
                id: t.id,
                name: t.name.clone(),
                kind: t.kind.clone(),
                colour: t.colour,
                rect,
            }
        })
        .collect();
    Graph { nodes, edges }
}

/// Where a connection leaves its source (right side) and enters its target (left side); a connection that goes back (the target
/// is left of the source, as with a side-chain) leaves from the left instead.
pub fn ends(from: Rect, to: Rect) -> (Point, Point) {
    if to.x >= from.x + from.w - 1.0 {
        (
            Point::new(from.x + from.w, from.y + from.h * 0.5),
            Point::new(to.x, to.y + to.h * 0.5),
        )
    } else {
        (
            Point::new(from.x + from.w * 0.5, from.y + from.h),
            Point::new(to.x + to.w * 0.5, to.y),
        )
    }
}

fn dist_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (a.x + t * dx, a.y + t * dy);
    ((p.x - qx).powi(2) + (p.y - qy).powi(2)).sqrt()
}

impl Graph {
    pub fn node(&self, id: i64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The node under `(x, y)`.
    pub fn node_at(&self, x: f32, y: f32) -> Option<&Node> {
        self.nodes.iter().find(|n| {
            x >= n.rect.x && x < n.rect.x + n.rect.w && y >= n.rect.y && y < n.rect.y + n.rect.h
        })
    }

    /// The nearest connection within `tol` pixels of `(x, y)`.
    pub fn edge_at(&self, x: f32, y: f32, tol: f32) -> Option<Edge> {
        let p = Point::new(x, y);
        self.edges
            .iter()
            .filter_map(|e| {
                let (a, b) = ends(self.node(e.from)?.rect, self.node(e.to)?.rect);
                let d = dist_to_segment(p, a, b);
                (d <= tol).then_some((d, *e))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_model::{Send, Track};

    fn project() -> Project {
        let mut p = Project::new("g", "G");
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p.tracks.push(Track::new(2, "B", TrackKind::Audio));
        p.tracks.push(Track::new(9, "Reverb", TrackKind::Return));
        p.tracks.push(Track::new(100, "Master", TrackKind::Master));
        p.tracks[0].sends.push(Send::new(1, 9, 0.5, false));
        p.tracks[1].parent_id = -1;
        p
    }
    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 500.0,
    };

    #[test]
    fn edges_come_from_sends_outputs_folders_and_sidechains() {
        let mut p = project();
        p.tracks[1].out_insert = 9;
        let e = yamaar_model::Effect::new(5, yamaar_model::EffectKind::Compressor, vec![0.5]);
        p.tracks[0].effects.push(e);
        let mut o = yamaar_core::Obj::new();
        o.set("track", yamaar_core::Value::Num(2.0));
        o.set("enabled", yamaar_core::Value::Bool(true));
        p.tracks[0].effects[0]
            .raw
            .set("sidechain", yamaar_core::Value::Obj(o));
        let kinds: Vec<_> = edges_of(&p)
            .iter()
            .map(|e| (e.from, e.to, e.kind))
            .collect();
        assert!(kinds.contains(&(1, 9, EdgeKind::Send(1))));
        assert!(kinds.contains(&(2, 9, EdgeKind::Output)));
        assert!(kinds.contains(&(2, 1, EdgeKind::Sidechain(5))));
    }

    #[test]
    fn layers_follow_the_signal_and_the_master_is_last() {
        let g = build(&project(), AREA);
        let x = |id| g.node(id).unwrap().rect.x;
        assert!(x(1) < x(9), "a source is left of the Return it feeds");
        assert!(x(9) < x(100), "the Master is the last column");
        assert!(g
            .nodes
            .iter()
            .all(|n| n.rect.x + n.rect.w <= AREA.x + AREA.w));
    }

    #[test]
    fn hit_testing_finds_the_node_and_the_nearest_connection() {
        let g = build(&project(), AREA);
        let a = g.node(1).unwrap().rect;
        assert_eq!(g.node_at(a.x + 5.0, a.y + 5.0).map(|n| n.id), Some(1));
        assert!(g.node_at(a.x - 5.0, a.y + 5.0).is_none());
        let (s, t) = ends(a, g.node(9).unwrap().rect);
        let mid = ((s.x + t.x) / 2.0, (s.y + t.y) / 2.0);
        assert_eq!(
            g.edge_at(mid.0, mid.1 + 2.0, 5.0).map(|e| e.kind),
            Some(EdgeKind::Send(1))
        );
        assert!(g.edge_at(mid.0, mid.1 + 60.0, 5.0).is_none());
    }

    #[test]
    fn an_insert_organiser_track_is_not_drawn() {
        let mut p = project();
        p.tracks[1].auto_organised = true;
        let g = build(&p, AREA);
        assert!(g.node(2).is_none());
    }
}
