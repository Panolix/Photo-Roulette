//! A small back/forward stack of items already shown in this session.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct History {
    paths: Vec<PathBuf>,
    pos: Option<usize>,
}

impl History {
    pub fn clear(&mut self) {
        self.paths.clear();
        self.pos = None;
    }

    /// Record a newly dealt item, dropping any forward history first.
    pub fn record(&mut self, path: PathBuf) {
        let keep = self.pos.map_or(0, |pos| pos + 1);
        self.paths.truncate(keep);
        self.paths.push(path);
        self.pos = Some(self.paths.len() - 1);
    }

    pub fn can_go_back(&self) -> bool {
        self.pos.is_some_and(|pos| pos > 0)
    }

    pub fn previous(&self) -> Option<(usize, PathBuf)> {
        let pos = self.pos?;
        let previous = pos.checked_sub(1)?;
        self.paths
            .get(previous)
            .cloned()
            .map(|path| (previous, path))
    }

    /// Step forward through previously visited items before dealing a new card.
    pub fn next(&self) -> Option<(usize, PathBuf)> {
        let pos = self.pos?;
        let next = pos.checked_add(1)?;
        self.paths.get(next).cloned().map(|path| (next, path))
    }

    /// Item at the current cursor, used after removing the shown item while
    /// stepped back in history.
    pub fn current(&self) -> Option<(usize, PathBuf)> {
        let pos = self.pos?;
        self.paths.get(pos).cloned().map(|path| (pos, path))
    }

    pub fn set_pos(&mut self, pos: usize) -> bool {
        if pos < self.paths.len() {
            self.pos = Some(pos);
            true
        } else {
            false
        }
    }

    pub fn remove(&mut self, path: &Path) {
        let mut index = 0;
        while index < self.paths.len() {
            if self.paths[index] == path {
                self.paths.remove(index);
                self.pos = match self.pos {
                    None => None,
                    Some(_) if self.paths.is_empty() => None,
                    Some(pos) if pos > index => Some(pos - 1),
                    Some(pos) if pos == index => Some(index.min(self.paths.len() - 1)),
                    other => other,
                };
            } else {
                index += 1;
            }
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.paths.len()
    }
}

#[cfg(test)]
mod tests {
    use super::History;
    use std::path::PathBuf;

    fn path(name: &str) -> PathBuf {
        PathBuf::from(format!("/photos/{name}.jpg"))
    }

    #[test]
    fn back_and_next_walk_recorded_items() {
        let mut history = History::default();
        history.record(path("a"));
        history.record(path("b"));
        history.record(path("c"));

        assert!(history.can_go_back());
        assert!(history.next().is_none());

        let (pos, previous) = history.previous().expect("previous item");
        assert_eq!(previous, path("b"));
        assert!(history.set_pos(pos));

        let (next_pos, next) = history.next().expect("forward item");
        assert_eq!(next, path("c"));
        assert_eq!(next_pos, 2);

        let (pos, previous) = history.previous().expect("previous item");
        assert_eq!(previous, path("a"));
        assert!(history.set_pos(pos));
        assert!(!history.can_go_back());
        assert_eq!(history.next().map(|(_, p)| p), Some(path("b")));
    }

    #[test]
    fn new_item_drops_forward_history() {
        let mut history = History::default();
        history.record(path("a"));
        history.record(path("b"));
        history.record(path("c"));
        let (pos, _) = history.previous().expect("previous");
        history.set_pos(pos);
        history.record(path("d"));

        assert_eq!(history.len(), 3);
        let (_, previous) = history.previous().expect("previous");
        assert_eq!(previous, path("b"));
        assert!(history.next().is_none());
    }

    #[test]
    fn removing_all_occurrences_keeps_a_sane_position() {
        let mut history = History::default();
        history.record(path("a"));
        history.record(path("b"));
        history.record(path("c"));
        history.record(path("b"));

        history.remove(&path("b"));
        assert_eq!(history.len(), 2);
        let (_, previous) = history.previous().expect("previous after removal");
        assert_eq!(previous, path("a"));
    }

    #[test]
    fn removing_only_item_clears_position() {
        let mut history = History::default();
        history.record(path("a"));
        history.remove(&path("a"));
        assert_eq!(history.len(), 0);
        assert!(!history.can_go_back());
        assert!(history.next().is_none());
    }

    #[test]
    fn removing_current_while_stepped_back_points_at_next_forward_item() {
        let mut history = History::default();
        history.record(path("a"));
        history.record(path("b"));
        history.record(path("c"));
        history.record(path("d"));
        assert!(history.set_pos(1));
        history.remove(&path("b"));
        let (pos, current) = history.current().expect("current after removal");
        assert_eq!(current, path("c"));
        assert_eq!(pos, 1);
        assert_eq!(history.next().map(|(_, p)| p), Some(path("d")));
    }

    #[test]
    fn clearing_resets_everything() {
        let mut history = History::default();
        history.record(path("a"));
        history.clear();
        assert!(!history.can_go_back());
        assert!(history.previous().is_none());
        assert!(history.next().is_none());
    }
}
