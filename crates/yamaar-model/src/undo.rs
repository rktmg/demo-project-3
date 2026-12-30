//! Whole-model snapshot undo/redo (the original keeps at most 60 steps).
use yamaar_core::limits::MAX_UNDO_STEPS;

#[derive(Debug)]
pub struct UndoStack<T: Clone> {
    undo: Vec<T>,
    redo: Vec<T>,
    max: usize,
}

impl<T: Clone> Default for UndoStack<T> {
    fn default() -> Self {
        UndoStack {
            undo: Vec::new(),
            redo: Vec::new(),
            max: MAX_UNDO_STEPS,
        }
    }
}

impl<T: Clone> UndoStack<T> {
    pub fn with_limit(max: usize) -> Self {
        UndoStack {
            undo: Vec::new(),
            redo: Vec::new(),
            max: max.max(1),
        }
    }
    /// Record the state *before* an edit. Clears the redo history.
    pub fn record(&mut self, before: &T) {
        self.undo.push(before.clone());
        if self.undo.len() > self.max {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Returns the state to restore; `current` is kept for redo.
    pub fn undo(&mut self, current: &T) -> Option<T> {
        let prev = self.undo.pop()?;
        self.redo.push(current.clone());
        Some(prev)
    }
    pub fn redo(&mut self, current: &T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        Some(next)
    }
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
    pub fn depth(&self) -> usize {
        self.undo.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_cycle() {
        let mut s = UndoStack::default();
        let mut v = 1;
        s.record(&v);
        v = 2;
        s.record(&v);
        v = 3;
        v = s.undo(&v).unwrap();
        assert_eq!(v, 2);
        v = s.undo(&v).unwrap();
        assert_eq!(v, 1);
        assert!(s.undo(&v).is_none());
        v = s.redo(&v).unwrap();
        assert_eq!(v, 2);
        s.record(&v);
        assert!(!s.can_redo(), "a new edit clears redo");
    }

    #[test]
    fn limited_to_max_steps() {
        let mut s = UndoStack::default();
        for i in 0..100 {
            s.record(&i);
        }
        assert_eq!(s.depth(), MAX_UNDO_STEPS);
        let mut cur = 100;
        let mut steps = 0;
        while let Some(p) = s.undo(&cur) {
            cur = p;
            steps += 1;
        }
        assert_eq!(steps, 60);
        assert_eq!(cur, 40, "the oldest 40 states were dropped");
    }
}
