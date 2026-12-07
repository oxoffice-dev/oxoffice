//! Matches across a deleted paragraph mark. The accepted view joins a
//! paragraph whose mark is deleted or moved away to the next one, so
//! counting and replacing read the joined text, as a reader sees it.

use std::ops::Range;

use oxoffice_docx_oxml::content_control::{CT_Sdt, SdtContent};
use oxoffice_docx_oxml::document::{BodyContent, CT_Body};
use oxoffice_docx_oxml::placeholder::{
    OpenFields, SkipCause, note_skipped_match, tail_is_field_result,
};
use oxoffice_docx_oxml::text::CT_P;

/// The byte ranges of the matches in a text, without overlaps.
pub(super) type Find<'a> = dyn Fn(&str) -> Vec<Range<usize>> + 'a;

/// The occurrences of literal `text`, as `str::match_indices` finds them.
pub(super) fn literal(text: &str) -> impl Fn(&str) -> Vec<Range<usize>> + '_ {
    move |haystack| {
        haystack
            .match_indices(text)
            .map(|(at, found)| at..at + found.len())
            .collect()
    }
}

/// The non-empty matches of `regex`.
pub(super) fn regex(regex: &regex::Regex) -> impl Fn(&str) -> Vec<Range<usize>> + '_ {
    move |haystack| {
        regex
            .find_iter(haystack)
            .filter(|found| !found.is_empty())
            .map(|found| found.range())
            .collect()
    }
}

/// A match in the joined text of paragraphs the accepted view joins.
pub(super) struct JoinedMatch {
    /// Its bytes in the joined text.
    range: Range<usize>,
    /// The paragraph it starts in and the one it ends in, by position.
    start: usize,
    end: usize,
    /// How many characters of the paragraph it ends in it takes.
    head: usize,
}

/// The matches `find` gives in the joined text of `texts`, the accepted
/// texts of paragraphs the accepted view joins into one, in order. A
/// paragraph alone is a join of one. Count and every replacement read
/// matches through this one function, so they agree.
pub(super) fn joined_matches(texts: &[String], find: &Find<'_>) -> Vec<JoinedMatch> {
    let joined = texts.concat();
    let mut starts = Vec::with_capacity(texts.len());
    let mut at = 0;
    for text in texts {
        starts.push(at);
        at += text.len();
    }
    // The paragraph that holds byte `byte` of the joined text.
    let holding = |byte: usize| {
        (0..texts.len())
            .rev()
            .find(|index| starts[*index] <= byte && !texts[*index].is_empty())
            .unwrap_or(0)
    };
    find(&joined)
        .into_iter()
        .filter(|range| !range.is_empty())
        .map(|range| {
            let (start, end) = (holding(range.start), holding(range.end - 1));
            let head = joined[starts[end].max(range.start)..range.end]
                .chars()
                .count();
            JoinedMatch {
                range,
                start,
                end,
                head,
            }
        })
        .collect()
}

/// Before a replacement of what `find` matches in `body`: in each run of
/// paragraphs the accepted view joins, in the body and in its block content
/// controls, move the part of a match past a deleted mark into the
/// paragraph the match starts in, so that the replacement of each paragraph
/// finds it there. A match that cannot move is skipped as a replacement
/// skips a match it cannot edit (see
/// `oxoffice_docx_oxml::placeholder::collect_straddling_matches`).
pub(super) fn gather_matches_across_deleted_marks(body: &mut CT_Body, find: &Find<'_>) {
    let joins = (0..body.content.len())
        .map(|index| body.accepted_paragraph_joins_next(index))
        .collect::<Vec<_>>();
    for range in joined_runs(&joins) {
        let mut paragraphs = body.content[range]
            .iter_mut()
            .filter_map(|content| match content {
                BodyContent::Paragraph(paragraph) => Some(paragraph.as_mut()),
                _ => None,
            })
            .collect::<Vec<_>>();
        gather_in_join(&mut paragraphs, find);
    }
    for content in &mut body.content {
        if let BodyContent::ContentControl(control) = content {
            gather_in_control(control, find);
        }
    }
}

fn gather_in_control(control: &mut CT_Sdt, find: &Find<'_>) {
    let joins = (0..control.content.len())
        .map(|index| control.accepted_paragraph_joins_next(index))
        .collect::<Vec<_>>();
    for range in joined_runs(&joins) {
        let mut paragraphs = control.content[range]
            .iter_mut()
            .filter_map(|content| match content {
                SdtContent::Paragraph(paragraph) => Some(paragraph),
                _ => None,
            })
            .collect::<Vec<_>>();
        gather_in_join(&mut paragraphs, find);
    }
    for content in &mut control.content {
        if let SdtContent::ContentControl(nested) = content {
            gather_in_control(nested, find);
        }
    }
}

/// The runs of two or more siblings that `joins` (whether each joins the
/// next) puts into one paragraph of the accepted view.
fn joined_runs(joins: &[bool]) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut start = 0;
    for (index, joins_next) in joins.iter().enumerate() {
        if !joins_next {
            if index > start {
                runs.push(start..index + 1);
            }
            start = index + 1;
        }
    }
    runs
}

fn gather_in_join(paragraphs: &mut [&mut CT_P], find: &Find<'_>) {
    let texts = paragraphs
        .iter()
        .map(|paragraph| paragraph.accepted_text())
        .collect::<Vec<_>>();
    let joined = texts.concat();
    // Where each paragraph's text ends in the joined text.
    let ends = texts
        .iter()
        .scan(0, |end, text| {
            *end += text.len();
            Some(*end)
        })
        .collect::<Vec<_>>();
    // The last match first, so that the paragraphs an earlier one moves
    // across keep their text.
    for found in joined_matches(&texts, find).iter().rev() {
        if found.end == found.start {
            continue;
        }
        // The start of the match must be plain runs too, or the replacement
        // of its paragraph would skip it with its rest moved there.
        let tail = joined[found.range.start..ends[found.start]].chars().count();
        // Nor may it be a field's result, which the replacement of its
        // paragraph skips; the fields open before it are read from the join.
        let mut open = OpenFields::default();
        for paragraph in &paragraphs[..found.start] {
            tail_is_field_result(paragraph, 0, &mut open);
        }
        if !paragraphs[found.start].ends_with_plain_runs(tail)
            || tail_is_field_result(paragraphs[found.start], tail, &mut open)
        {
            note_skipped_match(
                &joined[found.range.clone()],
                &joined,
                SkipCause::DeletedParagraphMark,
            );
            continue;
        }
        let kept = paragraphs[found.start..=found.end]
            .iter()
            .map(|paragraph| (**paragraph).clone())
            .collect::<Vec<_>>();
        let moved = (found.start + 1..=found.end).rev().all(|index| {
            let chars = if index == found.end {
                found.head
            } else {
                paragraphs[index].accepted_text().chars().count()
            };
            let (before, after) = paragraphs.split_at_mut(index);
            after[0]
                .move_head_across_deleted_mark(chars, before[index - 1])
                .is_ok()
        });
        if !moved {
            for (paragraph, kept) in paragraphs[found.start..=found.end].iter_mut().zip(kept) {
                **paragraph = kept;
            }
            note_skipped_match(
                &joined[found.range.clone()],
                &joined,
                SkipCause::DeletedParagraphMark,
            );
        }
    }
}

/// The first match of `find` that starts in paragraph `at` of `siblings`
/// and runs across its deleted mark, read in the whole join around it.
/// `joins(index)` says whether sibling `index` joins the next and
/// `paragraph(index)` gives it.
fn crossing_match_from<'p>(
    at: usize,
    joins: &dyn Fn(usize) -> bool,
    paragraph: &dyn Fn(usize) -> Option<&'p CT_P>,
    find: &Find<'_>,
) -> Option<String> {
    if !joins(at) {
        return None;
    }
    let first = (0..at)
        .rev()
        .take_while(|index| joins(*index))
        .last()
        .unwrap_or(at);
    let last = (at..).find(|index| !joins(*index))?;
    let texts = (first..=last)
        .map(|index| paragraph(index).map(CT_P::accepted_text))
        .collect::<Option<Vec<_>>>()?;
    let joined = texts.concat();
    joined_matches(&texts, find)
        .into_iter()
        .find(|found| found.start == at - first && found.end > found.start)
        .map(|found| joined[found.range].to_owned())
}

/// The first match of `find` in a run of paragraphs `control` joins, nested
/// controls included, that runs across a deleted mark.
fn crossing_match_in_control(control: &CT_Sdt, find: &Find<'_>) -> Option<String> {
    let paragraph = |index: usize| match control.content.get(index) {
        Some(SdtContent::Paragraph(paragraph)) => Some(paragraph),
        _ => None,
    };
    let joins = |index: usize| control.accepted_paragraph_joins_next(index);
    (0..control.content.len())
        .find_map(|at| crossing_match_from(at, &joins, &paragraph, find))
        .or_else(|| {
            control.content.iter().find_map(|content| match content {
                SdtContent::ContentControl(nested) => crossing_match_in_control(nested, find),
                _ => None,
            })
        })
}

impl super::Document {
    /// Refuse a scoped replacement of what `find` matches at `location` when
    /// a match starts in its paragraph, or in a paragraph of its block
    /// content control, and runs across a deleted paragraph mark: the
    /// accepted view joins the paragraphs there, and a scoped replacement
    /// stays inside the paragraphs it names. A whole-document replacement
    /// replaces such a match.
    pub(super) fn refuse_scoped_match_across_deleted_mark(
        &self,
        location: &super::ContentLocation,
        find: &Find<'_>,
    ) -> crate::error::Result<()> {
        use super::{StoryItemKind, StoryKind};
        if location.story.kind != StoryKind::Body || location.is_end {
            return Ok(());
        }
        let body = &self.document.body;
        let control = |slot: usize| match body.content.get(slot) {
            Some(BodyContent::ContentControl(control)) => Some(control.as_ref()),
            _ => None,
        };
        let in_body = |at: usize| {
            crossing_match_from(
                at,
                &|index| body.accepted_paragraph_joins_next(index),
                &|index| match body.content.get(index) {
                    Some(BodyContent::Paragraph(paragraph)) => Some(paragraph.as_ref()),
                    _ => None,
                },
                find,
            )
        };
        let found = match (location.item_kind, location.index_path.as_slice()) {
            (StoryItemKind::Paragraph, [slot]) => in_body(*slot),
            (StoryItemKind::ContentControl, [slot]) => {
                control(*slot).and_then(|control| crossing_match_in_control(control, find))
            }
            (StoryItemKind::Paragraph, [slot, ordinal]) => control(*slot).and_then(|control| {
                // Paragraph `ordinal` of the control, by its place among them.
                let at = control
                    .content
                    .iter()
                    .enumerate()
                    .filter(|(_, content)| matches!(content, SdtContent::Paragraph(_)))
                    .nth(*ordinal)?
                    .0;
                crossing_match_from(
                    at,
                    &|index| control.accepted_paragraph_joins_next(index),
                    &|index| match control.content.get(index) {
                        Some(SdtContent::Paragraph(paragraph)) => Some(paragraph),
                        _ => None,
                    },
                    find,
                )
            }),
            _ => None,
        };
        match found {
            Some(matched) => Err(crate::error::Error::Other(format!(
                "the match {matched:?} runs across a deleted paragraph mark, which the accepted \
                 view joins over, out of the paragraph a scoped replacement edits, so nothing \
                 was replaced; replace it in the whole document, or accept or reject that \
                 tracked change first"
            ))),
            None => Ok(()),
        }
    }
}
