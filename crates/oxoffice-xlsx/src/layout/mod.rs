//! The layout of a sheet: merges, hidden rows and columns, outline groups,
//! default sizes and panes.
//!
//! The outline rules work on [`Lines`], the rows or the columns of a sheet
//! as the file states them (hidden, level, collapsed), so one set of rules
//! serves both axes; `ops` reads a sheet into lines, runs a rule and writes
//! back only the lines that changed.

mod fit;
mod merge;
mod ops;
mod panes;

use std::collections::BTreeMap;

pub use fit::{Autofit, AutofitOptions, AutofitRows};
pub use merge::Merged;
pub(crate) use ops::Axis;
pub use panes::Panes;

/// The deepest outline level Excel writes (its 8 levels count the base).
pub(crate) const DEEPEST_LEVEL: u8 = 7;

/// One row or column: what the file says about its state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Line {
    pub hidden: bool,
    pub level: u8,
    pub collapsed: bool,
}

/// A span already at the deepest level cannot be grouped.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AtDeepest;

/// The lines of one axis. A line that is not listed has level 0, is not
/// collapsed, and is hidden only when the sheet hides what it does not
/// write (`zeroHeight`, rows only).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Lines {
    map: BTreeMap<u32, Line>,
    hidden_by_default: bool,
    /// The summary line is the one after a group (below, right).
    summary_after: bool,
    /// One past the last index of the axis.
    limit: u32,
}

impl Lines {
    pub(crate) fn new(hidden_by_default: bool, summary_after: bool, limit: u32) -> Self {
        Lines {
            map: BTreeMap::new(),
            hidden_by_default,
            summary_after,
            limit,
        }
    }

    pub(crate) fn get(&self, index: u32) -> Line {
        self.map.get(&index).copied().unwrap_or(Line {
            hidden: self.hidden_by_default,
            ..Line::default()
        })
    }

    pub(crate) fn put(&mut self, index: u32, line: Line) {
        if line == self.get_default() {
            self.map.remove(&index);
        } else {
            self.map.insert(index, line);
        }
    }

    fn get_default(&self) -> Line {
        Line {
            hidden: self.hidden_by_default,
            ..Line::default()
        }
    }

    pub(crate) fn hidden_by_default(&self) -> bool {
        self.hidden_by_default
    }

    /// The deepest level of any line.
    pub(crate) fn deepest(&self) -> u8 {
        self.map.values().map(|line| line.level).max().unwrap_or(0)
    }

    /// The indexes whose line differs between `self` and `other`.
    pub(crate) fn changed(&self, other: &Lines) -> Vec<u32> {
        let mut indexes: Vec<u32> = self.map.keys().chain(other.map.keys()).copied().collect();
        indexes.sort_unstable();
        indexes.dedup();
        indexes.retain(|&index| self.get(index) != other.get(index));
        indexes
    }

    fn update(&mut self, index: u32, change: impl FnOnce(&mut Line)) {
        let mut line = self.get(index);
        change(&mut line);
        self.put(index, line);
    }

    /// Sets `hidden` of one line, whatever else it says: the flags and
    /// levels stay as they are.
    pub(crate) fn set_hidden(&mut self, index: u32, hidden: bool) {
        self.update(index, |line| line.hidden = hidden);
    }

    /// Whether a group that is collapsed keeps the line hidden (the line has
    /// a level, and a group around it has its summary line flagged).
    pub(crate) fn kept_by_collapse(&self, index: u32) -> bool {
        self.get(index).level > 0 && self.inside_collapsed(index, 0)
    }

    pub(crate) fn hide(&mut self, first: u32, last: u32) {
        for index in first..=last {
            self.update(index, |line| line.hidden = true);
        }
    }

    pub(crate) fn show(&mut self, first: u32, last: u32) {
        for index in first..=last {
            self.update(index, |line| line.hidden = false);
        }
        self.drop_shown_flags();
    }

    /// Level +1 on every line of the span.
    pub(crate) fn group(&mut self, first: u32, last: u32) -> std::result::Result<(), AtDeepest> {
        if (first..=last).any(|index| self.get(index).level >= DEEPEST_LEVEL) {
            return Err(AtDeepest);
        }
        for index in first..=last {
            self.update(index, |line| line.level += 1);
        }
        Ok(())
    }

    /// Level -1 on every line of the span. A line that reaches level 0
    /// shows (it was hidden by the group that goes), and a `collapsed` flag
    /// left without a group goes.
    pub(crate) fn ungroup(&mut self, first: u32, last: u32) {
        let listed: Vec<u32> = self
            .map
            .range(first..=last)
            .map(|(&index, _)| index)
            .collect();
        for index in listed {
            self.update(index, |line| {
                if line.level > 0 {
                    line.level -= 1;
                    if line.level == 0 {
                        line.hidden = false;
                    }
                }
            });
        }
        self.drop_stale_flags(first, last);
    }

    pub(crate) fn set_level(&mut self, first: u32, last: u32, level: u8) {
        for index in first..=last {
            self.update(index, |line| line.level = level);
        }
        self.drop_stale_flags(first, last);
    }

    /// The summary line of a run of lines `first..=last`, none at the edge.
    fn summary_of(&self, first: u32, last: u32) -> Option<u32> {
        if self.summary_after {
            (last + 1 < self.limit).then_some(last + 1)
        } else {
            first.checked_sub(1)
        }
    }

    /// The maximal run of lines with level at least `k` around `index`.
    fn run(&self, index: u32, k: u8) -> (u32, u32) {
        let (mut first, mut last) = (index, index);
        while first > 0 && self.get(first - 1).level >= k {
            first -= 1;
        }
        while last + 1 < self.limit && self.get(last + 1).level >= k {
            last += 1;
        }
        (first, last)
    }

    /// The groups a span names: the least level in the span (at least 1) and
    /// the maximal runs of lines of that level or deeper that the span
    /// touches. None when the span holds no group.
    fn groups_of(&self, first: u32, last: u32) -> Option<(u8, Vec<(u32, u32)>)> {
        let listed = self.map.range(first..=last).count() as u64;
        let whole = u64::from(last - first) + 1;
        let least = if listed < whole {
            0
        } else {
            self.map
                .range(first..=last)
                .map(|(_, line)| line.level)
                .min()
                .unwrap_or(0)
        };
        let k = least.max(1);
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for (&index, line) in self.map.range(first..=last) {
            if line.level < k || runs.last().is_some_and(|run| index <= run.1) {
                continue;
            }
            runs.push(self.run(index, k));
        }
        (!runs.is_empty()).then_some((k, runs))
    }

    /// Hides each group the span names and flags its summary line. False
    /// when the span holds no group.
    pub(crate) fn collapse(&mut self, first: u32, last: u32) -> bool {
        let Some((_, runs)) = self.groups_of(first, last) else {
            return false;
        };
        for (from, to) in runs {
            self.hide(from, to);
            if let Some(summary) = self.summary_of(from, to) {
                self.update(summary, |line| line.collapsed = true);
            }
        }
        true
    }

    /// Whether a deeper group around `index` (deeper than `k`) is collapsed.
    fn inside_collapsed(&self, index: u32, k: u8) -> bool {
        (k + 1..=self.get(index).level).any(|level| {
            let (from, to) = self.run(index, level);
            self.summary_of(from, to)
                .is_some_and(|summary| self.get(summary).collapsed)
        })
    }

    /// Shows each group the span names, but what a deeper collapsed group
    /// keeps hidden, and takes the flag off its summary line.
    pub(crate) fn expand(&mut self, first: u32, last: u32) -> bool {
        let Some((k, runs)) = self.groups_of(first, last) else {
            return false;
        };
        for (from, to) in runs {
            for index in from..=to {
                let hidden = self.get(index).level > k && self.inside_collapsed(index, k);
                self.update(index, |line| line.hidden = hidden);
            }
            if let Some(summary) = self.summary_of(from, to) {
                self.update(summary, |line| line.collapsed = false);
            }
        }
        true
    }

    /// The group a `collapsed` line summarizes: the run of deeper lines
    /// beside it, none when there is no such line.
    fn group_of(&self, index: u32) -> Option<(u32, u32)> {
        let level = self.get(index).level;
        let neighbour = if self.summary_after {
            index.checked_sub(1)
        } else {
            (index + 1 < self.limit).then_some(index + 1)
        }?;
        (self.get(neighbour).level > level).then(|| self.run(neighbour, level + 1))
    }

    /// Removes the `collapsed` flag of a line in `first-1..=last+1` (the
    /// summary lines of the groups a call changed) that has no group beside
    /// it any more. The flags elsewhere are the file's.
    fn drop_stale_flags(&mut self, first: u32, last: u32) {
        let from = first.saturating_sub(1);
        let flagged: Vec<u32> = self
            .map
            .range(from..=last.saturating_add(1))
            .filter(|(_, line)| line.collapsed)
            .map(|(&index, _)| index)
            .collect();
        for index in flagged {
            if self.group_of(index).is_none() {
                self.update(index, |line| line.collapsed = false);
            }
        }
    }

    /// Removes the `collapsed` flag of a group that is no longer hidden
    /// whole: some of its lines show.
    fn drop_shown_flags(&mut self) {
        let flagged: Vec<u32> = self
            .map
            .iter()
            .filter(|(_, line)| line.collapsed)
            .map(|(&index, _)| index)
            .collect();
        for index in flagged {
            if let Some((from, to)) = self.group_of(index)
                && (from..=to).any(|line| !self.get(line).hidden)
            {
                self.update(index, |line| line.collapsed = false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `3:1 4:1h 6:0c`: line 3 level 1, line 4 level 1 hidden, line 6 level 0
    /// collapsed. Numbers count from 1.
    fn lines(text: &str, after: bool) -> Lines {
        let mut lines = Lines::new(false, after, 1000);
        for item in text.split_whitespace() {
            let (number, rest) = item.split_once(':').unwrap();
            let level: u8 = rest.trim_end_matches(['h', 'c']).parse().unwrap();
            lines.put(
                number.parse::<u32>().unwrap() - 1,
                Line {
                    hidden: rest.contains('h'),
                    level,
                    collapsed: rest.contains('c'),
                },
            );
        }
        lines
    }

    fn text(lines: &Lines) -> String {
        lines
            .map
            .iter()
            .map(|(index, line)| {
                format!(
                    "{}:{}{}{}",
                    index + 1,
                    line.level,
                    if line.hidden { "h" } else { "" },
                    if line.collapsed { "c" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn outline_rules_group_collapse_expand_and_ungroup() {
        // (case, summary after, before, operation, first, last, after)
        let cases = [
            ("group", true, "", "group", 3, 5, "3:1 4:1 5:1"),
            ("nested", true, "3:1 4:1 5:1", "group", 3, 4, "3:2 4:2 5:1"),
            (
                "collapse flags the line after the group",
                true,
                "3:1 4:1 5:1",
                "collapse",
                3,
                5,
                "3:1h 4:1h 5:1h 6:0c",
            ),
            (
                "collapse above flags the line before",
                false,
                "3:1 4:1 5:1",
                "collapse",
                4,
                4,
                "2:0c 3:1h 4:1h 5:1h",
            ),
            (
                "expand",
                true,
                "3:1h 4:1h 5:1h 6:0c",
                "expand",
                3,
                5,
                "3:1 4:1 5:1",
            ),
            (
                "the inner group is collapsed alone",
                true,
                "3:2 4:2 5:1",
                "collapse",
                3,
                4,
                "3:2h 4:2h 5:1c",
            ),
            (
                "expanding the outer leaves the inner collapsed",
                true,
                "3:2h 4:2h 5:1hc 6:0c",
                "expand",
                3,
                5,
                "3:2h 4:2h 5:1c",
            ),
            (
                "ungroup shows what reaches level 0 and drops the flag",
                true,
                "3:1h 4:1h 5:1h 6:0c",
                "ungroup",
                3,
                5,
                "",
            ),
            (
                "showing a row of a collapsed group drops the flag",
                true,
                "3:1h 4:1h 5:1h 6:0c",
                "show",
                4,
                4,
                "3:1h 4:1 5:1h",
            ),
            (
                "a flag the call does not touch is the file's, stale or not",
                true,
                "3:1 4:1 20:0c",
                "ungroup",
                3,
                4,
                "20:0c",
            ),
            (
                "ungroup one line leaves a hole, the flag stays",
                true,
                "3:1h 4:1h 5:1h 6:0c",
                "ungroup",
                4,
                4,
                "3:1h 5:1h 6:0c",
            ),
        ];
        for (case, after, before, operation, first, last, expected) in cases {
            let mut state = lines(before, after);
            let (first, last) = (first - 1, last - 1);
            match operation {
                "group" => state.group(first, last).unwrap(),
                "show" => state.show(first, last),
                "ungroup" => state.ungroup(first, last),
                "collapse" => assert!(state.collapse(first, last), "{case}"),
                "expand" => assert!(state.expand(first, last), "{case}"),
                _ => unreachable!(),
            }
            assert_eq!(text(&state), expected, "{case}");
        }
    }

    #[test]
    fn grouping_stops_at_the_deepest_level_and_a_span_without_a_group_collapses_nothing() {
        let mut deep = lines("3:7", true);
        assert_eq!(deep.group(2, 3), Err(AtDeepest));
        assert_eq!(text(&deep), "3:7");
        let mut plain = lines("3:1", true);
        assert!(!plain.collapse(10, 12));
        assert_eq!(text(&plain), "3:1");
    }
}
