//! Dirty-region tracking: a small set of rectangles that is merged when it grows, so a frame only repaints and presents what changed.

use crate::geometry::IRect;

const MAX_RECTS: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct DirtyRegion {
    rects: Vec<IRect>,
}

impl DirtyRegion {
    pub fn new() -> Self {
        DirtyRegion {
            rects: Vec::with_capacity(MAX_RECTS + 1),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }
    pub fn clear(&mut self) {
        self.rects.clear();
    }
    pub fn rects(&self) -> &[IRect] {
        &self.rects
    }
    /// Union of everything that is dirty.
    pub fn bounds(&self) -> IRect {
        self.rects.iter().fold(IRect::EMPTY, |a, r| a.union(r))
    }
    /// Add a rectangle. Overlapping rectangles are merged; beyond `MAX_RECTS` everything collapses to its bounding box.
    pub fn add(&mut self, r: IRect) {
        if r.is_empty() {
            return;
        }
        let mut r = r;
        loop {
            let mut merged = false;
            let mut i = 0;
            while i < self.rects.len() {
                if self.rects[i].intersects(&r) {
                    r = r.union(&self.rects[i]);
                    self.rects.swap_remove(i);
                    merged = true;
                } else {
                    i += 1;
                }
            }
            if !merged {
                break;
            }
        }
        self.rects.push(r);
        if self.rects.len() > MAX_RECTS {
            let b = self.bounds();
            self.rects.clear();
            self.rects.push(b);
        }
    }
}
