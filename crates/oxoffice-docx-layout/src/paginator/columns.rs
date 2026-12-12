//! Columns across continuous section breaks: bands of columns on one page,
//! and the balancing Word applies to the columns a continuous break ends.
//!
//! A continuous section break that changes the columns keeps the page: the
//! new section's columns start in a band below the section before. Word first
//! balances the columns of the section before, so their heights even out on
//! the page of the break (ECMA-376 Part 1, 17.6.22, and the compatibility
//! setting `noColumnBalance`, which turns it off). See
//! `specs/2026-12-12-continuous-column-balancing.md`.
//!
//! Balancing lays the band out again from its start with a lower bottom for
//! its columns, and keeps the lowest bottom at which the band still ends on
//! the same page. Laying it out again needs the pager as it was where the band
//! starts on this page: [`ColumnBalancer`] keeps that state, a copy of the
//! pager without the records of the pages before, which only ever grow.

use super::*;

/// The records of a pass that only grow: what the pages already finished put
/// there stays as it is, so a copy of the pager can share them.
#[derive(Clone, Default)]
struct PageRecords {
    pages: Vec<PageFrame>,
    page_policies: Vec<PaintPolicies>,
    page_boundaries: Vec<PagePaintBoundary>,
    outlines: Vec<OutlineEntry>,
    body_fragments: Vec<(BodyKey, WordBodyLayoutFragment)>,
    checkpoints: Vec<PaginationCheckpoint>,
    page_flow_spaces: Vec<PageFlowSpace>,
}

/// How many entries each of the [`PageRecords`] holds.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RecordLengths([usize; 7]);

impl PageRecords {
    fn lengths(&self) -> RecordLengths {
        RecordLengths([
            self.pages.len(),
            self.page_policies.len(),
            self.page_boundaries.len(),
            self.outlines.len(),
            self.body_fragments.len(),
            self.checkpoints.len(),
            self.page_flow_spaces.len(),
        ])
    }

    /// The entries past `lengths`.
    fn tail(&self, lengths: RecordLengths) -> PageRecords {
        let [
            pages,
            policies,
            boundaries,
            outlines,
            fragments,
            checkpoints,
            spaces,
        ] = lengths.0;
        PageRecords {
            pages: self.pages[pages..].to_vec(),
            page_policies: self.page_policies[policies..].to_vec(),
            page_boundaries: self.page_boundaries[boundaries..].to_vec(),
            outlines: self.outlines[outlines..].to_vec(),
            body_fragments: self.body_fragments[fragments..].to_vec(),
            checkpoints: self.checkpoints[checkpoints..].to_vec(),
            page_flow_spaces: self.page_flow_spaces[spaces..].to_vec(),
        }
    }

    /// Cut the records back to `lengths`, then add `tail`.
    fn rewind(&mut self, lengths: RecordLengths, tail: &PageRecords) {
        let [
            pages,
            policies,
            boundaries,
            outlines,
            fragments,
            checkpoints,
            spaces,
        ] = lengths.0;
        self.pages.truncate(pages);
        self.pages.extend_from_slice(&tail.pages);
        self.page_policies.truncate(policies);
        self.page_policies.extend_from_slice(&tail.page_policies);
        self.page_boundaries.truncate(boundaries);
        self.page_boundaries
            .extend_from_slice(&tail.page_boundaries);
        self.outlines.truncate(outlines);
        self.outlines.extend_from_slice(&tail.outlines);
        self.body_fragments.truncate(fragments);
        self.body_fragments.extend_from_slice(&tail.body_fragments);
        self.checkpoints.truncate(checkpoints);
        self.checkpoints.extend_from_slice(&tail.checkpoints);
        self.page_flow_spaces.truncate(spaces);
        self.page_flow_spaces
            .extend_from_slice(&tail.page_flow_spaces);
    }
}

/// The pager at one point of the pass, to lay out again from there.
///
/// It holds the records only past `base`: whoever restores it has kept the
/// entries before, unchanged.
struct PagerSnapshot<'a> {
    pager: Pager<'a>,
    base: RecordLengths,
    tail: PageRecords,
}

impl<'a> Pager<'a> {
    fn take_records(&mut self) -> PageRecords {
        PageRecords {
            pages: std::mem::take(&mut self.pages),
            page_policies: std::mem::take(&mut self.page_policies),
            page_boundaries: std::mem::take(&mut self.page_boundaries),
            outlines: std::mem::take(&mut self.outlines),
            body_fragments: std::mem::take(&mut self.body_fragments),
            checkpoints: std::mem::take(&mut self.checkpoints),
            page_flow_spaces: std::mem::take(&mut self.page_flow_spaces),
        }
    }

    fn put_records(&mut self, records: PageRecords) {
        self.pages = records.pages;
        self.page_policies = records.page_policies;
        self.page_boundaries = records.page_boundaries;
        self.outlines = records.outlines;
        self.body_fragments = records.body_fragments;
        self.checkpoints = records.checkpoints;
        self.page_flow_spaces = records.page_flow_spaces;
    }

    /// The pager as it is now, with its records past `base`.
    fn snapshot(&mut self, base: Option<RecordLengths>) -> PagerSnapshot<'a> {
        let records = self.take_records();
        let base = base.unwrap_or_else(|| records.lengths());
        let tail = records.tail(base);
        let pager = self.clone();
        self.put_records(records);
        PagerSnapshot { pager, base, tail }
    }

    /// Go back to `snapshot`, keeping the records before its base.
    fn restore(&mut self, snapshot: &PagerSnapshot<'a>) {
        let mut records = self.take_records();
        records.rewind(snapshot.base, &snapshot.tail);
        *self = snapshot.pager.clone();
        self.put_records(records);
    }

    /// Close the band of columns being filled and open `geometry`'s columns
    /// below it, on the same page.
    ///
    /// The band ends below its longest column. Its column rules, when the
    /// section draws them, stop there.
    pub(super) fn open_band(&mut self, geometry: &PageGeometry) {
        let filled = self
            .band_fills
            .iter()
            .copied()
            .fold(self.cursor_y - self.band_top, f64::max);
        if self.section_geometry.column_separator && self.tracks.len() >= 2 && filled > 0.0 {
            let top = self.page_geometry.margin_top + self.band_top;
            for pair in self.tracks.windows(2) {
                let x = (pair[0].x + pair[0].width + pair[1].x) / 2.0;
                self.band_separators.push(PositionedElement::Line {
                    start: Point { x, y: top },
                    end: Point { x, y: top + filled },
                    width: 0.5,
                    color: Color::BLACK,
                    dash_pattern: None,
                });
            }
        }
        self.band_top += filled;
        self.cursor_y = self.band_top;
        self.band_fills.clear();
        self.balance_cap = None;
        self.section_geometry = geometry.clone();
        self.tracks = if geometry.columns.is_empty() {
            // One column at the section's own margins, unless they are the
            // page's.
            let same_margins = geometry.margin_left + self.track_shift
                == self.page_geometry.margin_left
                && geometry.margin_right - self.track_shift == self.page_geometry.margin_right;
            if same_margins {
                Vec::new()
            } else {
                vec![ColumnTrack {
                    x: geometry.margin_left + self.track_shift,
                    width: geometry.text_measure(),
                }]
            }
        } else {
            geometry
                .columns
                .iter()
                .map(|track| ColumnTrack {
                    x: track.x + self.track_shift,
                    width: track.width,
                })
                .collect()
        };
        self.track_index = 0;
        self.apply_active_track();
    }
}

/// Watches a pass over continuous sections for the breaks that change the
/// columns, and balances the columns those breaks end.
pub(super) struct ColumnBalancer<'a> {
    sections: &'a [SharedSection],
    /// The index of the first block of each section.
    starts: Vec<usize>,
    /// The pager where the latest block started, while the section has
    /// columns a later break may balance.
    latest: Option<(usize, PagerSnapshot<'a>)>,
    /// The pager where the band on the current page starts: the block that
    /// was being laid out when the page began, or the break that opened the
    /// band.
    restart: Option<(usize, PagerSnapshot<'a>)>,
    /// The page `latest` was taken on.
    page: usize,
}

impl<'a> ColumnBalancer<'a> {
    pub(super) fn new(sections: &'a [SharedSection], pager: &Pager<'a>) -> Self {
        let mut starts = Vec::with_capacity(sections.len());
        let mut next = 0;
        for section in sections {
            starts.push(next);
            next += section.blocks.len();
        }
        ColumnBalancer {
            sections,
            starts,
            latest: None,
            restart: None,
            page: pager.page_number,
        }
    }

    /// The section the block at `block_idx` belongs to, as the pass reads it.
    fn member(&self, block_idx: usize) -> usize {
        let mut end = 0;
        self.sections
            .iter()
            .position(|section| {
                end += section.blocks.len();
                block_idx < end
            })
            .unwrap_or(self.sections.len() - 1)
    }

    /// Run before the pass lays out the block at `block_idx`.
    ///
    /// At a break that changes the columns on a page with text, balance the
    /// columns of the section before, when it has several, then open the new
    /// section's band below them. Within a section whose columns a later
    /// break may balance, keep the pager where the band on this page starts.
    pub(super) fn before_block<B: LayoutBlockLike>(
        &mut self,
        blocks: &[B],
        context: &PassContext<'a>,
        pager: &mut Pager<'a>,
        block_idx: usize,
    ) {
        let member = self.member(block_idx);
        if member != pager.active_member && pager.page_member.is_some() {
            let previous = &self.sections[pager.active_member].geometry;
            let next = &self.sections[member].geometry;
            if opens_band(previous, next) {
                if pager.tracks.len() >= 2 && !previous.no_column_balance {
                    self.balance(blocks, context, pager, block_idx);
                }
                pager.open_band(next);
            }
            self.latest = None;
            self.restart = None;
        }
        let geometry = &self.sections[member].geometry;
        let balanced_later = geometry.columns.len() >= 2
            && !geometry.no_column_balance
            && self
                .starts
                .get(member + 1)
                .is_some_and(|&next| next < blocks.len());
        if !balanced_later {
            self.latest = None;
            self.restart = None;
            return;
        }
        if self.page != pager.page_number || self.restart.is_none() {
            // The page began while the block before was laid out, so the band
            // on this page restarts there; or the band starts here.
            self.restart = match self.latest.take() {
                Some(latest) if self.page != pager.page_number => Some(latest),
                _ => Some((block_idx, pager.snapshot(None))),
            };
        }
        self.latest = Some((block_idx, pager.snapshot(None)));
        self.page = pager.page_number;
    }

    /// Even out the columns of the band on this page, before the block at
    /// `end` opens the next section.
    ///
    /// Word gives the columns the lowest common height that holds the band's
    /// text on this page, and the first columns the longest. The band is laid
    /// out again from its restart point with that height as the bottom of its
    /// columns, found by bisection between the height the text would take
    /// spread evenly and the height its longest column takes now.
    fn balance<B: LayoutBlockLike>(
        &mut self,
        blocks: &[B],
        context: &PassContext<'a>,
        pager: &mut Pager<'a>,
        end: usize,
    ) {
        let Some((start, restart)) = self.restart.take() else {
            return;
        };
        let page = pager.page_number;
        let current = pager.cursor_y - pager.band_top;
        let filled = pager.band_fills.iter().sum::<f64>() + current;
        let longest = pager.band_fills.iter().copied().fold(current, f64::max);
        let mut low = filled / pager.tracks.len() as f64;
        let mut high = longest;
        if high - low <= BALANCE_TOLERANCE {
            return;
        }
        let unbalanced = pager.snapshot(Some(restart.base));
        let trial = |cap: f64, pager: &mut Pager<'a>| {
            pager.restore(&restart);
            pager.balance_cap = Some((page, cap));
            for block_idx in start..end {
                if place_block(blocks, block_idx, context, pager).is_break()
                    || pager.page_number > page
                {
                    return false;
                }
            }
            pager.page_number == page
        };
        let mut holds_high = false;
        if trial(low, pager) {
            return;
        }
        for _ in 0..BALANCE_STEPS {
            if high - low <= BALANCE_TOLERANCE {
                break;
            }
            let middle = (low + high) / 2.0;
            holds_high = trial(middle, pager);
            if holds_high {
                high = middle;
            } else {
                low = middle;
            }
        }
        if !holds_high && !(high < longest && trial(high, pager)) {
            pager.restore(&unbalanced);
        }
    }
}

/// How close, in points, the balanced height comes to the lowest one.
const BALANCE_TOLERANCE: f64 = 0.5;

/// The most layouts a balancing tries after the first. Twelve halvings
/// bring any page height under the tolerance.
const BALANCE_STEPS: usize = 12;
