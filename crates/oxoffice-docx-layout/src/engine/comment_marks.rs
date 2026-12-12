//! Where the comments of the main body sit in the projected text of their
//! paragraphs, for the comment margin drawn after layout.

use oxoffice_docx_oxml::text::CommentRangeMarker;

use super::*;

/// What a comment mark is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentMarkKind {
    /// `w:commentRangeStart`.
    RangeStart,
    /// `w:commentRangeEnd`.
    RangeEnd,
    /// The run that holds `w:commentReference`.
    Reference,
}

/// One comment mark of the main body: the paragraph that holds it and the
/// character offset in the paragraph's projected text, the offsets the
/// [`oxoffice_layout::SourceSpan`] of a laid-out glyph run count in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommentMark {
    pub id: i32,
    pub kind: CommentMarkKind,
    pub source: SourceNodeId,
    pub offset: usize,
}

/// The comment marks of the main body (tables and content controls
/// included), in document order, for the revision view of `input`.
///
/// `result` must be the layout of `input`: it names the paragraphs. A mark
/// inside a revision or a content control counts only through its
/// reference run.
pub fn main_body_comment_marks(
    input: &LayoutInput,
    result: &crate::WordLayoutResult,
) -> Result<Vec<CommentMark>> {
    let mut paragraphs = Vec::new();
    for item in body_layout_items(&input.document.body) {
        match item {
            MainStoryLayoutItem::Paragraph(paragraph, children) => {
                paragraphs.push((children, paragraph));
            }
            MainStoryLayoutItem::Table(table, children) => {
                collect_table_paragraphs(table, &children, &mut paragraphs);
            }
        }
    }
    let mut ids = HashMap::new();
    for index in 1.. {
        let Some(id) = SourceNodeId::new(index) else {
            break;
        };
        let Some(path) = result.source_node(id) else {
            break;
        };
        if path.story == WordStory::Document {
            ids.insert(path.children.as_slice(), id);
        }
    }
    let mut marks = Vec::new();
    for (children, paragraph) in paragraphs {
        let has_ranges = !paragraph.comment_ranges.is_empty();
        let has_references = paragraph_has_comment_reference(paragraph);
        if !has_ranges && !has_references {
            continue;
        }
        let Some(&source) = ids.get(children.as_slice()) else {
            continue;
        };
        paragraph_comment_marks(paragraph, input.revision_view, source, &mut marks)?;
    }
    Ok(marks)
}

fn collect_table_paragraphs<'a>(
    table: &'a CT_Tbl,
    prefix: &[usize],
    out: &mut Vec<(Vec<usize>, &'a CT_P)>,
) {
    for (row, row_path) in table::layout_table_rows(table, prefix) {
        for (cell, cell_path) in table::layout_row_cells(row, &row_path) {
            for (index, content) in cell.content.iter().enumerate() {
                let mut path = cell_path.clone();
                path.push(index);
                collect_cell_paragraphs(content, &path, out);
            }
        }
    }
}

fn collect_cell_paragraphs<'a>(
    content: &'a CellContent,
    path: &[usize],
    out: &mut Vec<(Vec<usize>, &'a CT_P)>,
) {
    match content {
        CellContent::Paragraph(paragraph) => out.push((path.to_vec(), paragraph)),
        CellContent::Table(table) => collect_table_paragraphs(table, path, out),
        CellContent::ContentControl(control) => collect_control_paragraphs(control, path, out),
    }
}

fn collect_control_paragraphs<'a>(
    control: &'a CT_Sdt,
    path: &[usize],
    out: &mut Vec<(Vec<usize>, &'a CT_P)>,
) {
    for (index, content) in control.content.iter().enumerate() {
        let mut content_path = path.to_vec();
        content_path.push(index);
        match content {
            SdtContent::Paragraph(paragraph) => out.push((content_path, paragraph)),
            SdtContent::Table(table) => collect_table_paragraphs(table, &content_path, out),
            SdtContent::ContentControl(control) => {
                collect_control_paragraphs(control, &content_path, out)
            }
            SdtContent::Row(_)
            | SdtContent::Cell(_)
            | SdtContent::Run(_)
            | SdtContent::RawXml(_) => {}
        }
    }
}

fn paragraph_has_comment_reference(paragraph: &CT_P) -> bool {
    project_paragraph_runs(paragraph, RevisionView::Tracked)
        .iter()
        .any(|projected| {
            projected
                .run
                .content
                .iter()
                .any(|content| matches!(content, RunContent::CommentReference { .. }))
        })
}

/// The number of characters a projected run adds to the projected text, as
/// [`projected_paragraph_text`] counts them.
fn projected_run_chars(projected: &ProjectedRun<'_>, view: RevisionView) -> Result<usize> {
    let mut count = 0;
    for content in &projected.run.content {
        if let RunContent::Field(field) = content {
            let deleted = matches!(
                projected.revision,
                Some(RevisionKind::Deletion | RevisionKind::MoveFrom)
            );
            for stored in
                stored_note_cache_runs(field, None, view, None, false, deleted, None, false)?
            {
                count += stored.run.text().chars().count();
            }
        } else {
            let run = CT_R {
                content: vec![content.clone()],
                ..CT_R::new("")
            };
            count += run.text().chars().count();
        }
    }
    Ok(count)
}

fn paragraph_comment_marks(
    paragraph: &CT_P,
    view: RevisionView,
    source: SourceNodeId,
    marks: &mut Vec<CommentMark>,
) -> Result<()> {
    let projected = project_paragraph_runs(paragraph, view);
    let mut starts = Vec::with_capacity(projected.len());
    let mut offset = 0;
    let mut found = Vec::new();
    for run in &projected {
        starts.push(offset);
        let mut within = 0;
        for content in &run.run.content {
            if let RunContent::CommentReference { id, .. } = content {
                found.push(CommentMark {
                    id: *id,
                    kind: CommentMarkKind::Reference,
                    source,
                    offset: offset + within,
                });
            } else {
                within += CT_R {
                    content: vec![content.clone()],
                    ..CT_R::new("")
                }
                .text()
                .chars()
                .count();
            }
        }
        offset += projected_run_chars(run, view)?;
    }
    for marker in &paragraph.comment_ranges {
        let (id, run_index, raw_before, kind) = match marker {
            CommentRangeMarker::Start {
                id,
                run_index,
                raw_before,
                ..
            } => (*id, *run_index, *raw_before, CommentMarkKind::RangeStart),
            CommentRangeMarker::End {
                id,
                run_index,
                raw_before,
                ..
            } => (*id, *run_index, *raw_before, CommentMarkKind::RangeEnd),
        };
        // The marker sits before every projected run at a later boundary,
        // and before the runs of its own boundary that come after it.
        let position = projected
            .iter()
            .position(|run| {
                run.boundary > run_index
                    || (run.boundary == run_index && run.raw_order >= RawOrder::Raw(raw_before))
            })
            .map_or(offset, |index| starts[index]);
        found.push(CommentMark {
            id,
            kind,
            source,
            offset: position,
        });
    }
    found.sort_by_key(|mark| mark.offset);
    marks.extend(found);
    Ok(())
}
