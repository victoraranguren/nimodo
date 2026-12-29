use std::path::PathBuf;

const MAX_HISTORY_ENTRIES: usize = 128;
const SAME_FILE_LINE_THRESHOLD: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavLocation {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Default)]
pub struct NavigationHistory {
    back: Vec<NavLocation>,
    forward: Vec<NavLocation>,
}

impl NavigationHistory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a location before a navigation jump. Nearby entries in the same
    /// file coalesce so small edits/clicks do not spam the back stack.
    pub fn record(&mut self, loc: NavLocation) {
        if let Some(last) = self.back.last_mut()
            && last.path == loc.path
            && last.line.abs_diff(loc.line) <= SAME_FILE_LINE_THRESHOLD
        {
            *last = loc;
        } else {
            self.back.push(loc);
            if self.back.len() > MAX_HISTORY_ENTRIES {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }

    /// Pops the previous distinct location from the back stack and records
    /// `current` on the forward stack.
    pub fn go_back(&mut self, current: Option<NavLocation>) -> Option<NavLocation> {
        let target = loop {
            let candidate = self.back.pop()?;
            let same_as_current = current
                .as_ref()
                .is_some_and(|cur| cur.path == candidate.path && cur.line == candidate.line);
            if !same_as_current {
                break candidate;
            }
        };

        if let Some(cur) = current {
            let duplicate = self
                .forward
                .last()
                .is_some_and(|last| last.path == cur.path && last.line == cur.line);
            if !duplicate {
                self.forward.push(cur);
                if self.forward.len() > MAX_HISTORY_ENTRIES {
                    self.forward.remove(0);
                }
            }
        }

        Some(target)
    }

    /// Pops the next distinct location from the forward stack and records
    /// `current` on the back stack.
    pub fn go_forward(&mut self, current: Option<NavLocation>) -> Option<NavLocation> {
        let target = loop {
            let candidate = self.forward.pop()?;
            let same_as_current = current
                .as_ref()
                .is_some_and(|cur| cur.path == candidate.path && cur.line == candidate.line);
            if !same_as_current {
                break candidate;
            }
        };

        if let Some(cur) = current {
            let duplicate = self
                .back
                .last()
                .is_some_and(|last| last.path == cur.path && last.line == cur.line);
            if !duplicate {
                self.back.push(cur);
                if self.back.len() > MAX_HISTORY_ENTRIES {
                    self.back.remove(0);
                }
            }
        }

        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(path: &str, line: usize, col: usize) -> NavLocation {
        NavLocation {
            path: PathBuf::from(path),
            line,
            col,
        }
    }

    #[test]
    fn back_and_forward_roundtrip_across_files() {
        let mut history = NavigationHistory::new();
        assert_eq!(history.go_back(Some(loc("a.rs", 0, 0))), None);
        assert_eq!(history.go_forward(Some(loc("a.rs", 0, 0))), None);

        history.record(loc("a.rs", 10, 4));
        history.record(loc("b.rs", 25, 2));

        let back1 = history.go_back(Some(loc("c.rs", 3, 0)));
        assert_eq!(back1, Some(loc("b.rs", 25, 2)));

        let back2 = history.go_back(back1.clone());
        assert_eq!(back2, Some(loc("a.rs", 10, 4)));

        assert_eq!(history.go_back(back2.clone()), None);

        let fwd1 = history.go_forward(back2);
        assert_eq!(fwd1, Some(loc("b.rs", 25, 2)));

        let fwd2 = history.go_forward(fwd1);
        assert_eq!(fwd2, Some(loc("c.rs", 3, 0)));

        assert_eq!(history.go_forward(fwd2), None);
    }

    #[test]
    fn recording_new_jump_clears_forward_stack() {
        let mut history = NavigationHistory::new();
        history.record(loc("a.rs", 1, 0));

        let back = history.go_back(Some(loc("b.rs", 20, 0)));
        assert_eq!(back, Some(loc("a.rs", 1, 0)));

        history.record(loc("a.rs", 50, 0));
        assert_eq!(history.go_forward(Some(loc("d.rs", 5, 0))), None);
    }

    #[test]
    fn nearby_locations_in_same_file_coalesce() {
        let mut history = NavigationHistory::new();
        history.record(loc("a.rs", 10, 0));
        history.record(loc("a.rs", 14, 5));

        assert_eq!(
            history.go_back(Some(loc("b.rs", 1, 0))),
            Some(loc("a.rs", 14, 5))
        );
        assert_eq!(history.go_back(Some(loc("a.rs", 14, 5))), None);
    }
}
