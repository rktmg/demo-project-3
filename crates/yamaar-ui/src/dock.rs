//! A docking model (data + geometry only): a tree of splits and tab stacks of panels.
//! This is the *architecture* for docking: layout, splitter dragging and panel moves are implemented and tested;
//! a drag-and-drop UI on top of it is not (yet).

use yamaar_gfx::Rect;

pub type PanelId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockDir {
    /// Children side by side.
    Row,
    /// Children stacked.
    Column,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DockNode {
    /// Tabbed stack of panels; `active` indexes `panels`.
    Tabs { panels: Vec<PanelId>, active: usize },
    /// Split into children with relative weights.
    Split {
        dir: DockDir,
        weights: Vec<f32>,
        children: Vec<DockNode>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropEdge {
    Left,
    Right,
    Top,
    Bottom,
    /// Add as a tab of the target stack.
    Center,
}

/// Where a panel's content goes after layout.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelRect {
    pub panel: PanelId,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockLayout {
    pub root: DockNode,
    /// Thickness of the dividers.
    pub divider: f32,
    pub min_size: f32,
}

/// Rectangles of every visible panel (the active tab of each stack) and every divider.
#[derive(Clone, Debug, Default)]
pub struct DockGeometry {
    pub panels: Vec<PanelRect>,
    /// `(path to the split node, divider index, rect)`.
    pub dividers: Vec<(Vec<usize>, usize, Rect)>,
    /// Tab-strip rect of each stack with more than one panel: `(active panel, rect)`.
    pub stacks: Vec<(PanelId, Rect)>,
}

impl DockLayout {
    pub fn new(root: DockNode) -> Self {
        DockLayout {
            root,
            divider: 5.0,
            min_size: 60.0,
        }
    }

    pub fn compute(&self, bounds: Rect) -> DockGeometry {
        let mut g = DockGeometry::default();
        self.walk(&self.root, bounds, &mut Vec::new(), &mut g);
        g
    }

    fn walk(&self, n: &DockNode, r: Rect, path: &mut Vec<usize>, g: &mut DockGeometry) {
        match n {
            DockNode::Tabs { panels, active } => {
                if let Some(&p) = panels.get((*active).min(panels.len().saturating_sub(1))) {
                    g.panels.push(PanelRect { panel: p, rect: r });
                    if panels.len() > 1 {
                        g.stacks.push((p, r));
                    }
                }
            }
            DockNode::Split {
                dir,
                weights,
                children,
            } => {
                let n = children.len();
                if n == 0 {
                    return;
                }
                let total_div = self.divider * (n - 1) as f32;
                let main = if *dir == DockDir::Row { r.w } else { r.h } - total_div;
                let wsum: f32 = weights.iter().sum::<f32>().max(1e-6);
                let mut pos = if *dir == DockDir::Row { r.x } else { r.y };
                for (i, c) in children.iter().enumerate() {
                    let len = main.max(0.0) * weights[i] / wsum;
                    let cr = if *dir == DockDir::Row {
                        Rect::new(pos, r.y, len, r.h)
                    } else {
                        Rect::new(r.x, pos, r.w, len)
                    };
                    path.push(i);
                    self.walk(c, cr, path, g);
                    path.pop();
                    pos += len;
                    if i + 1 < n {
                        let dr = if *dir == DockDir::Row {
                            Rect::new(pos, r.y, self.divider, r.h)
                        } else {
                            Rect::new(r.x, pos, r.w, self.divider)
                        };
                        g.dividers.push((path.clone(), i, dr));
                        pos += self.divider;
                    }
                }
            }
        }
    }

    fn node_at_mut<'a>(n: &'a mut DockNode, path: &[usize]) -> Option<&'a mut DockNode> {
        let mut cur = n;
        for &i in path {
            match cur {
                DockNode::Split { children, .. } => cur = children.get_mut(i)?,
                _ => return None,
            }
        }
        Some(cur)
    }

    /// Move divider `index` of the split at `path` by `delta` pixels (positive = towards the end), keeping the minimum sizes.
    /// `bounds` is the rectangle the whole dock occupies.
    pub fn drag_divider(&mut self, bounds: Rect, path: &[usize], index: usize, delta: f32) -> bool {
        // Find the split's own rectangle.
        let geo_rect = self.rect_of(bounds, path);
        let min = self.min_size;
        let div = self.divider;
        let Some(node) = Self::node_at_mut(&mut self.root, path) else {
            return false;
        };
        let DockNode::Split {
            dir,
            weights,
            children,
        } = node
        else {
            return false;
        };
        if index + 1 >= children.len() {
            return false;
        }
        let n = children.len();
        let main = if *dir == DockDir::Row {
            geo_rect.w
        } else {
            geo_rect.h
        } - div * (n - 1) as f32;
        let wsum: f32 = weights.iter().sum::<f32>().max(1e-6);
        let a = main * weights[index] / wsum;
        let b = main * weights[index + 1] / wsum;
        let mut d = delta;
        if a + d < min {
            d = min - a;
        }
        if b - d < min {
            d = b - min;
        }
        if d.abs() < 1e-4 {
            return false;
        }
        weights[index] = (a + d) / main * wsum;
        weights[index + 1] = (b - d) / main * wsum;
        true
    }

    fn rect_of(&self, bounds: Rect, path: &[usize]) -> Rect {
        let mut r = bounds;
        let mut node = &self.root;
        for &i in path {
            let DockNode::Split {
                dir,
                weights,
                children,
            } = node
            else {
                break;
            };
            let n = children.len();
            let main = if *dir == DockDir::Row { r.w } else { r.h } - self.divider * (n - 1) as f32;
            let wsum: f32 = weights.iter().sum::<f32>().max(1e-6);
            let mut pos = if *dir == DockDir::Row { r.x } else { r.y };
            for k in 0..i {
                pos += main * weights[k] / wsum + self.divider;
            }
            let len = main * weights[i] / wsum;
            r = if *dir == DockDir::Row {
                Rect::new(pos, r.y, len, r.h)
            } else {
                Rect::new(r.x, pos, r.w, len)
            };
            node = &children[i];
        }
        r
    }

    /// Does `panel` exist anywhere in the tree?
    pub fn contains(&self, panel: PanelId) -> bool {
        fn has(n: &DockNode, p: PanelId) -> bool {
            match n {
                DockNode::Tabs { panels, .. } => panels.contains(&p),
                DockNode::Split { children, .. } => children.iter().any(|c| has(c, p)),
            }
        }
        has(&self.root, panel)
    }

    /// Remove a panel (empty stacks and single-child splits collapse). Returns false if absent.
    pub fn remove_panel(&mut self, panel: PanelId) -> bool {
        fn rm(n: &mut DockNode, p: PanelId) -> bool {
            match n {
                DockNode::Tabs { panels, active } => {
                    if let Some(i) = panels.iter().position(|&x| x == p) {
                        panels.remove(i);
                        if *active >= panels.len() {
                            *active = panels.len().saturating_sub(1);
                        }
                        true
                    } else {
                        false
                    }
                }
                DockNode::Split {
                    weights, children, ..
                } => {
                    let mut found = false;
                    for c in children.iter_mut() {
                        if rm(c, p) {
                            found = true;
                            break;
                        }
                    }
                    // Collapse empties.
                    let mut i = 0;
                    while i < children.len() {
                        let empty = matches!(&children[i], DockNode::Tabs { panels, .. } if panels.is_empty());
                        if empty {
                            children.remove(i);
                            weights.remove(i);
                        } else {
                            i += 1;
                        }
                    }
                    // A split with one child is replaced by that child by the caller (below).
                    found
                }
            }
        }
        fn simplify(n: &mut DockNode) {
            if let DockNode::Split { children, .. } = n {
                for c in children.iter_mut() {
                    simplify(c);
                }
                if children.len() == 1 {
                    let only = children.remove(0);
                    *n = only;
                }
            }
        }
        let ok = rm(&mut self.root, panel);
        simplify(&mut self.root);
        ok
    }

    /// Dock `panel` onto the stack containing `target` at the given edge. The panel is removed from its old place first.
    pub fn dock(&mut self, panel: PanelId, target: PanelId, edge: DropEdge) -> bool {
        if panel == target || !self.contains(panel) || !self.contains(target) {
            return false;
        }
        self.remove_panel(panel);
        fn place(n: &mut DockNode, panel: PanelId, target: PanelId, edge: DropEdge) -> bool {
            match n {
                DockNode::Tabs { panels, active } => {
                    if !panels.contains(&target) {
                        return false;
                    }
                    match edge {
                        DropEdge::Center => {
                            panels.push(panel);
                            *active = panels.len() - 1;
                        }
                        _ => {
                            let existing = std::mem::replace(
                                n,
                                DockNode::Tabs {
                                    panels: vec![],
                                    active: 0,
                                },
                            );
                            let new = DockNode::Tabs {
                                panels: vec![panel],
                                active: 0,
                            };
                            let (dir, first) = match edge {
                                DropEdge::Left => (DockDir::Row, true),
                                DropEdge::Right => (DockDir::Row, false),
                                DropEdge::Top => (DockDir::Column, true),
                                _ => (DockDir::Column, false),
                            };
                            let children = if first {
                                vec![new, existing]
                            } else {
                                vec![existing, new]
                            };
                            *n = DockNode::Split {
                                dir,
                                weights: vec![1.0, 1.0],
                                children,
                            };
                        }
                    }
                    true
                }
                DockNode::Split { children, .. } => {
                    children.iter_mut().any(|c| place(c, panel, target, edge))
                }
            }
        }
        place(&mut self.root, panel, target, edge)
    }

    pub fn set_active(&mut self, panel: PanelId) {
        fn go(n: &mut DockNode, p: PanelId) {
            match n {
                DockNode::Tabs { panels, active } => {
                    if let Some(i) = panels.iter().position(|&x| x == p) {
                        *active = i;
                    }
                }
                DockNode::Split { children, .. } => children.iter_mut().for_each(|c| go(c, p)),
            }
        }
        go(&mut self.root, panel);
    }
}
