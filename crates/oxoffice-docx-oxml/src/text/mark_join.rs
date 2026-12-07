//! Moving the head of a paragraph across a deleted mark, for a match that
//! the accepted view joins into one paragraph.

use super::*;

#[allow(non_snake_case)]
impl CT_P {
    /// Move the first `chars` characters of this paragraph's accepted text
    /// to the end of `to`, the paragraph before it whose mark is deleted, so
    /// that a match across that mark lies in `to` alone. The accepted view
    /// reads the same: the two paragraphs join there.
    ///
    /// The characters must be the text of plain direct runs at the start of
    /// the paragraph: text, tabs and breaks, no field, drawing, note
    /// reference, hyperlink, content control, tracked change, equation or
    /// ruby before their end. Otherwise neither paragraph changes and the
    /// error says what is in the way, in words a reader of the document
    /// knows. Bookmarks and comment marks inside the moved text stay where
    /// the rest of this paragraph starts.
    pub fn move_head_across_deleted_mark(
        &mut self,
        chars: usize,
        to: &mut CT_P,
    ) -> std::result::Result<(), &'static str> {
        const IN_THE_WAY: &str = "a field, a link, a content control, a tracked change or \
                                  other content a replacement cannot move";
        if chars == 0 {
            return Ok(());
        }
        let mut source = self.clone();
        let before = source.accepted_text();
        // Whole runs, then the literal offset in the run that is cut.
        let mut whole = 0;
        let mut left = chars;
        while left > 0 {
            let run = source.runs.get(whole).ok_or(IN_THE_WAY)?;
            if !plain_run(run) {
                return Err(IN_THE_WAY);
            }
            let len = run.accepted_text().chars().count();
            if len > left {
                // Only text may be cut, so its literal offset is its
                // accepted one.
                if !run
                    .content
                    .iter()
                    .all(|content| matches!(content, RunContent::Text(_)))
                {
                    return Err(IN_THE_WAY);
                }
                source.split_run(whole, left).map_err(|_| IN_THE_WAY)?;
                left = 0;
            } else {
                left -= len;
            }
            whole += 1;
        }
        // Nothing that holds text or runs may start before the end of the
        // moved runs.
        let inside = |boundary: usize| boundary < whole;
        if source.hyperlinks.iter().any(|link| inside(link.run_start))
            || source.rubies.iter().any(|ruby| inside(ruby.base_start))
            || source.content_controls.iter().any(|(at, ..)| inside(*at))
            || source.revisions.iter().any(|(at, ..)| inside(*at))
            || source.equations.iter().any(|(at, ..)| inside(*at))
            || source
                .extra_xml
                .iter()
                .any(|(at, _)| *at > 0 && inside(*at))
        {
            return Err(IN_THE_WAY);
        }
        let head = source.runs[..whole].to_vec();
        let removed = (0..source.runs.len())
            .map(|index| index < whole)
            .collect::<Vec<_>>();
        source.remove_runs(&removed).map_err(|_| IN_THE_WAY)?;
        let mut target = to.clone();
        let joined = target.accepted_text();
        target.runs.extend(head);
        // What a reader sees must not change: the moved text leaves the
        // start of this paragraph and ends `to`.
        let moved = before.chars().take(chars).collect::<String>();
        if source.accepted_text() != before.chars().skip(chars).collect::<String>()
            || target.accepted_text() != joined + &moved
        {
            return Err(IN_THE_WAY);
        }
        *self = source;
        *to = target;
        Ok(())
    }

    /// Whether the last `chars` characters of this paragraph's accepted text
    /// are the text of plain direct runs at its end, as
    /// [`Self::move_head_across_deleted_mark`] wants of the text it moves:
    /// the start of a match whose rest that call moves here.
    pub fn ends_with_plain_runs(&self, chars: usize) -> bool {
        if chars == 0 {
            return true;
        }
        let mut first = self.runs.len();
        let mut found = 0;
        while found < chars {
            let Some(run) = first.checked_sub(1).and_then(|index| self.runs.get(index)) else {
                return false;
            };
            if !plain_run(run) {
                return false;
            }
            found += run.accepted_text().chars().count();
            first -= 1;
        }
        let after = |boundary: usize| boundary > first;
        let runs_text = self.runs[first..]
            .iter()
            .map(CT_R::accepted_text)
            .collect::<String>();
        let tail = |text: &str| text.chars().rev().take(chars).collect::<String>();
        !(self.hyperlinks.iter().any(|link| link.run_end > first)
            || self.rubies.iter().any(|ruby| ruby.base_end > first)
            || self.content_controls.iter().any(|(at, ..)| after(*at))
            || self.revisions.iter().any(|(at, ..)| after(*at))
            || self.equations.iter().any(|(at, ..)| after(*at)))
            && tail(&runs_text) == tail(&self.accepted_text())
    }
}

/// Whether `run` holds only text, tabs and breaks, which move with it.
fn plain_run(run: &CT_R) -> bool {
    run.extra_xml.is_empty()
        && run.alt_drawings.is_empty()
        && run.content.iter().all(|content| {
            matches!(
                content,
                RunContent::Text(_) | RunContent::Tab | RunContent::Break(..)
            )
        })
}
