//! Undo / redo by snapshot. The timeline is small (a list of clips), so
//! keeping whole copies is cheap and can't get out of sync.
//!
//! Each step can carry a name ("Split at playhead"), so the History window
//! can list them and jump to any one.

#[derive(Debug, Clone)]
pub struct History<T: Clone> {
    /// (state before the edit, the edit's name), oldest first.
    undo: Vec<(T, String)>,
    /// Steps undone, the next one to redo last.
    redo: Vec<(T, String)>,
    limit: usize,
}

impl<T: Clone> Default for History<T> {
    fn default() -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), limit: 500 }
    }
}

impl<T: Clone> History<T> {
    /// Keep at most `limit` undo steps (the default is 500).
    pub fn with_limit(limit: usize) -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), limit }
    }

    /// Call with the state from *before* an edit that succeeded.
    pub fn record(&mut self, before: T) {
        self.record_named(before, "");
    }

    /// The same as `record`, with the edit's name for the History window.
    pub fn record_named(&mut self, before: T, name: &str) {
        self.undo.push((before, name.to_string()));
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The name of the step Undo would take back, if there is one.
    pub fn undo_name(&self) -> Option<&str> {
        self.undo.last().map(|(_, n)| n.as_str())
    }

    /// The name of the step Redo would put back, if there is one.
    pub fn redo_name(&self) -> Option<&str> {
        self.redo.last().map(|(_, n)| n.as_str())
    }

    pub fn undo(&mut self, current: &mut T) -> bool {
        match self.undo.pop() {
            Some((prev, name)) => {
                self.redo.push((std::mem::replace(current, prev), name));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, current: &mut T) -> bool {
        match self.redo.pop() {
            Some((next, name)) => {
                self.undo.push((std::mem::replace(current, next), name));
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Every step's name in the order they were made, done ones first, then
    /// the ones undone that can still be redone. `position()` of them are done.
    pub fn names(&self) -> Vec<&str> {
        self.undo.iter().chain(self.redo.iter().rev()).map(|(_, n)| n.as_str()).collect()
    }

    /// How many of `names()` are done right now.
    pub fn position(&self) -> usize {
        self.undo.len()
    }

    /// Undo or redo until exactly `done` steps are done. Returns how many
    /// steps moved.
    pub fn go_to(&mut self, current: &mut T, done: usize) -> usize {
        let mut moved = 0;
        while self.undo.len() > done && self.undo(current) {
            moved += 1;
        }
        while self.undo.len() < done && self.redo(current) {
            moved += 1;
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_keep_their_names_through_undo_and_redo() {
        let mut h = History::default();
        let mut v = 0;
        for (n, name) in [(1, "one"), (2, "two"), (3, "three")] {
            h.record_named(v, name);
            v = n;
        }
        assert_eq!(h.names(), ["one", "two", "three"]);
        assert_eq!(h.position(), 3);
        assert!(h.undo(&mut v));
        assert_eq!((v, h.position()), (2, 2));
        assert_eq!(h.names(), ["one", "two", "three"]);
        assert!(h.redo(&mut v));
        assert_eq!(v, 3);
    }

    #[test]
    fn going_to_a_step_undoes_or_redoes_to_it() {
        let mut h = History::default();
        let mut v = 0;
        for n in 1..=5 {
            h.record_named(v, &format!("step {n}"));
            v = n;
        }
        assert_eq!(h.go_to(&mut v, 1), 4);
        assert_eq!(v, 1);
        assert_eq!(h.go_to(&mut v, 4), 3);
        assert_eq!(v, 4);
        assert_eq!(h.go_to(&mut v, 0), 4);
        assert_eq!(v, 0);
        assert_eq!(h.go_to(&mut v, 99), 5);
        assert_eq!(v, 5);
    }

    #[test]
    fn unnamed_steps_still_work() {
        let mut h = History::with_limit(2);
        let mut v = 0;
        for n in 1..=3 {
            h.record(v);
            v = n;
        }
        assert_eq!(h.names(), ["", ""]);
        assert!(h.undo(&mut v) && h.undo(&mut v));
        assert!(!h.undo(&mut v));
        assert_eq!(v, 1);
    }
}
