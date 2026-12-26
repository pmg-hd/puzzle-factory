//! Undo and redo by keeping copies, which are tiny for machines and levels.

/// Steps that can be undone.
const LIMIT: usize = 200;

#[derive(Clone, Debug)]
pub struct History<T> {
    past: Vec<T>,
    future: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
        }
    }
}

impl<T: Clone + PartialEq> History<T> {
    /// Call after a change with the state from before it.
    pub fn record(&mut self, before: T) {
        if self.past.last() == Some(&before) && self.future.is_empty() {
            return;
        }
        self.future.clear();
        self.past.push(before);
        if self.past.len() > LIMIT {
            self.past.remove(0);
        }
    }

    /// All that can be gone back to, for changes that are no step of their own.
    pub fn steps_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.past.iter_mut().chain(&mut self.future)
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self, now: &mut T) -> bool {
        let Some(before) = self.past.pop() else {
            return false;
        };
        self.future.push(std::mem::replace(now, before));
        true
    }

    pub fn redo(&mut self, now: &mut T) -> bool {
        let Some(after) = self.future.pop() else {
            return false;
        };
        self.past.push(std::mem::replace(now, after));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_back_and_forth() {
        let mut history = History::default();
        let mut now = 0;
        for next in 1..=3 {
            history.record(now);
            now = next;
        }
        assert!(history.undo(&mut now) && history.undo(&mut now));
        assert_eq!(now, 1);
        assert!(history.redo(&mut now));
        assert_eq!(now, 2);
        // A new change forgets what was undone.
        history.record(now);
        now = 9;
        assert!(!history.can_redo() && !history.redo(&mut now));
        assert!(history.undo(&mut now));
        assert_eq!(now, 2);
    }

    #[test]
    fn memory_is_bounded() {
        let mut history = History::default();
        for n in 0..1000 {
            history.record(n);
        }
        let mut now = 1000;
        while history.undo(&mut now) {}
        assert_eq!(now, 1000 - LIMIT as i32);
    }
}
