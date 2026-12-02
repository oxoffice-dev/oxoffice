//! The runs a paragraph holds once its changes are accepted, and the tracked ones.

use super::*;

pub(super) fn accepted_paragraph_run_paths(paragraph: &CT_P) -> Vec<AcceptedRunPath> {
    let mut output = Vec::new();
    let mut prefix = Vec::new();
    append_accepted_paragraph_run_paths(paragraph, &mut prefix, &mut output);
    output
}

pub(crate) fn append_accepted_paragraph_run_paths(
    paragraph: &CT_P,
    prefix: &mut Vec<AcceptedRunPathSegment>,
    output: &mut Vec<AcceptedRunPath>,
) {
    for boundary in 0..=paragraph.runs.len() {
        for owner in boundary_owners(paragraph, boundary) {
            match owner {
                BoundaryOwner::ContentControl(index) => {
                    prefix.push(AcceptedRunPathSegment::ContentControl(index));
                    paragraph.content_controls[index]
                        .3
                        .append_accepted_run_paths(prefix, output);
                }
                BoundaryOwner::Revision(index) => {
                    prefix.push(AcceptedRunPathSegment::Revision(index));
                    paragraph.revisions[index]
                        .2
                        .append_accepted_run_paths(prefix, output);
                }
                BoundaryOwner::Wrapper(_) => continue,
            }
            prefix.pop();
        }
        if paragraph.runs.get(boundary).is_some() {
            prefix.push(AcceptedRunPathSegment::Run(boundary));
            output.push(AcceptedRunPath {
                segments: prefix.clone(),
            });
            prefix.pop();
        }
    }
}

pub(super) fn accepted_paragraph_runs(paragraph: &CT_P) -> Vec<&CT_R> {
    let mut output = Vec::new();
    for boundary in 0..=paragraph.runs.len() {
        for owner in boundary_owners(paragraph, boundary) {
            match owner {
                BoundaryOwner::ContentControl(index) => {
                    append_accepted_control_runs(&paragraph.content_controls[index].3, &mut output);
                }
                BoundaryOwner::Revision(index) => {
                    append_accepted_revision_runs(&paragraph.revisions[index].2, &mut output);
                }
                BoundaryOwner::Wrapper(_) => {}
            }
        }
        if let Some(run) = paragraph.runs.get(boundary) {
            output.push(run);
        }
    }
    output
}

pub(super) fn append_accepted_control_runs<'a>(control: &'a CT_Sdt, output: &mut Vec<&'a CT_R>) {
    for boundary in 0..=control.content.len() {
        for (_, revision) in control.revisions().iter().filter(|(at, _)| *at == boundary) {
            append_accepted_revision_runs(revision, output);
        }
        let Some(content) = control.content.get(boundary) else {
            continue;
        };
        match content {
            SdtContent::Run(run) => output.push(run),
            SdtContent::ContentControl(control) => append_accepted_control_runs(control, output),
            SdtContent::Paragraph(paragraph) => output.extend(accepted_paragraph_runs(paragraph)),
            SdtContent::Table(table) => append_accepted_table_runs(table, output),
            SdtContent::Row(row) => append_accepted_row_runs(row, output),
            SdtContent::Cell(cell) => append_accepted_cell_runs(cell, output),
            SdtContent::RawXml(_) => {}
        }
    }
}

fn append_accepted_table_runs<'a>(table: &'a CT_Tbl, output: &mut Vec<&'a CT_R>) {
    for boundary in 0..=table.rows.len() {
        for (_, _, control) in table
            .content_controls
            .iter()
            .filter(|(at, _, _)| *at == boundary)
        {
            append_accepted_control_runs(control, output);
        }
        if let Some(row) = table.rows.get(boundary) {
            append_accepted_row_runs(row, output);
        }
    }
}

fn append_accepted_row_runs<'a>(row: &'a CT_Row, output: &mut Vec<&'a CT_R>) {
    for boundary in 0..=row.cells.len() {
        for (_, _, control) in row
            .content_controls
            .iter()
            .filter(|(at, _, _)| *at == boundary)
        {
            append_accepted_control_runs(control, output);
        }
        if let Some(cell) = row.cells.get(boundary) {
            append_accepted_cell_runs(cell, output);
        }
    }
}

fn append_accepted_cell_runs<'a>(cell: &'a CT_Tc, output: &mut Vec<&'a CT_R>) {
    for content in &cell.content {
        match content {
            CellContent::Paragraph(paragraph) => output.extend(accepted_paragraph_runs(paragraph)),
            CellContent::Table(table) => append_accepted_table_runs(table, output),
            CellContent::ContentControl(control) => append_accepted_control_runs(control, output),
        }
    }
}

pub(super) fn tracked_paragraph_runs(paragraph: &CT_P) -> Vec<&CT_R> {
    let mut output = TrackedRuns::default();
    walk_tracked_paragraph(paragraph, &mut output);
    output.runs
}

pub(super) fn walk_tracked_paragraph<'a>(paragraph: &'a CT_P, output: &mut TrackedRuns<'a>) {
    for boundary in 0..=paragraph.runs.len() {
        for owner in boundary_owners(paragraph, boundary) {
            match owner {
                BoundaryOwner::ContentControl(index) => {
                    walk_tracked_control(&paragraph.content_controls[index].3, output);
                }
                BoundaryOwner::Revision(index) => {
                    walk_tracked_revision(&paragraph.revisions[index].2, output);
                }
                BoundaryOwner::Wrapper(_) => {}
            }
        }
        if let Some(run) = paragraph.runs.get(boundary) {
            output.runs.push(run);
        }
    }
}

fn walk_tracked_control<'a>(control: &'a CT_Sdt, output: &mut TrackedRuns<'a>) {
    if let Some(starts) = output.starts.as_mut() {
        starts.push((control, output.runs.len()));
    }
    for boundary in 0..=control.content.len() {
        for (_, revision) in control.revisions().iter().filter(|(at, _)| *at == boundary) {
            walk_tracked_revision(revision, output);
        }
        let Some(content) = control.content.get(boundary) else {
            continue;
        };
        match content {
            SdtContent::Run(run) => output.runs.push(run),
            SdtContent::ContentControl(control) => walk_tracked_control(control, output),
            SdtContent::Paragraph(paragraph) => walk_tracked_paragraph(paragraph, output),
            SdtContent::Table(table) => walk_tracked_table(table, output),
            SdtContent::Row(row) => walk_tracked_row(row, output),
            SdtContent::Cell(cell) => walk_tracked_cell(cell, output),
            SdtContent::RawXml(_) => {}
        }
    }
}

fn walk_tracked_revision<'a>(revision: &'a CT_Revision, output: &mut TrackedRuns<'a>) {
    if let Some(paragraph) = revision.content_paragraph() {
        walk_tracked_paragraph(paragraph, output);
        return;
    }
    let crate::revision::RevisionContent::Runs(runs) = revision.content() else {
        return;
    };
    for boundary in 0..=runs.len() {
        for (_, nested) in revision
            .nested_revisions()
            .iter()
            .filter(|(at, _)| *at == boundary)
        {
            walk_tracked_revision(nested, output);
        }
        if let Some(run) = runs.get(boundary) {
            output.runs.push(run);
        }
    }
}

pub(super) fn append_tracked_revision_runs<'a>(
    revision: &'a CT_Revision,
    output: &mut Vec<&'a CT_R>,
) {
    let mut walk = TrackedRuns::default();
    walk_tracked_revision(revision, &mut walk);
    output.append(&mut walk.runs);
}

fn walk_tracked_table<'a>(table: &'a CT_Tbl, output: &mut TrackedRuns<'a>) {
    for boundary in 0..=table.rows.len() {
        for (_, _, control) in table
            .content_controls
            .iter()
            .filter(|(at, _, _)| *at == boundary)
        {
            walk_tracked_control(control, output);
        }
        if let Some(row) = table.rows.get(boundary) {
            walk_tracked_row(row, output);
        }
    }
}

fn walk_tracked_row<'a>(row: &'a CT_Row, output: &mut TrackedRuns<'a>) {
    for boundary in 0..=row.cells.len() {
        for (_, _, control) in row
            .content_controls
            .iter()
            .filter(|(at, _, _)| *at == boundary)
        {
            walk_tracked_control(control, output);
        }
        if let Some(cell) = row.cells.get(boundary) {
            walk_tracked_cell(cell, output);
        }
    }
}

fn walk_tracked_cell<'a>(cell: &'a CT_Tc, output: &mut TrackedRuns<'a>) {
    for content in &cell.content {
        match content {
            CellContent::Paragraph(paragraph) => walk_tracked_paragraph(paragraph, output),
            CellContent::Table(table) => walk_tracked_table(table, output),
            CellContent::ContentControl(control) => walk_tracked_control(control, output),
        }
    }
}

/// Append the accepted view of `paragraph` with its simple-field and
/// wrapper boundaries (Markdown keeps them apart from the typed runs),
/// return its equations and push the bookmarks that start in it on
/// `bookmarks`, all shifted to their place in `runs`.
pub(super) fn append_accepted_inline_paragraph(
    paragraph: &CT_P,
    runs: &mut Vec<CT_R>,
    boundaries: &mut Vec<usize>,
    bookmarks: &mut Vec<(usize, String)>,
) -> Vec<(usize, usize, OfficeMath)> {
    let projection = paragraph.accepted_view_projection(true);
    let offset = runs.len();
    bookmarks.extend(shifted_bookmarks(projection.bookmark_starts, offset));
    let inner = projection.field_boundaries;
    let view = projection.paragraph.into_owned();
    let equations = shifted_equations(&view, offset).collect();
    if !view.runs.is_empty() {
        boundaries.push(offset);
        boundaries.extend(inner.into_iter().map(|at| offset + at));
        boundaries.push(offset + view.runs.len());
        runs.extend(view.runs);
    }
    equations
}

/// Append the accepted view of an inline content control: its runs, with
/// their simple-field and wrapper boundaries, and the equations and bookmarks
/// that start in it, all counted on the runs appended, so that an export
/// writes each at its place among them.
pub(super) fn append_accepted_inline_control(
    control: &CT_Sdt,
    runs: &mut Vec<CT_R>,
    boundaries: &mut Vec<usize>,
    equations: &mut Vec<(usize, usize, OfficeMath)>,
    bookmarks: &mut Vec<(usize, String)>,
) {
    let start = runs.len();
    let boundary_start = boundaries.len();
    boundaries.push(start);
    let mut bindings = None;
    for boundary in 0..=control.content.len() {
        for (_, revision) in control.revisions().iter().filter(|(at, _)| *at == boundary) {
            if let Some(paragraph) = accepted_revision_content(revision) {
                equations.extend(append_accepted_inline_paragraph(
                    paragraph, runs, boundaries, bookmarks,
                ));
            }
        }
        let Some(content) = control.content.get(boundary) else {
            continue;
        };
        bookmarks.extend(shifted_bookmarks(
            sdt_content_bookmark_starts(content, control.word_prefixes()),
            runs.len(),
        ));
        match content {
            SdtContent::Run(run) => runs.push(run.clone()),
            SdtContent::ContentControl(nested) => {
                append_accepted_inline_control(nested, runs, boundaries, equations, bookmarks)
            }
            SdtContent::Paragraph(paragraph) => {
                equations.extend(append_accepted_inline_paragraph(
                    paragraph, runs, boundaries, bookmarks,
                ));
            }
            // Block carriers are emitted separately by Markdown. Retain the
            // accepted typed projection if encountered in a synthetic inline model.
            SdtContent::Table(table) => {
                let mut owned = Vec::new();
                append_accepted_table_runs(table, &mut owned);
                boundaries.push(runs.len());
                runs.extend(owned.into_iter().cloned());
                boundaries.push(runs.len());
            }
            SdtContent::Row(row) => {
                let mut owned = Vec::new();
                append_accepted_row_runs(row, &mut owned);
                boundaries.push(runs.len());
                runs.extend(owned.into_iter().cloned());
                boundaries.push(runs.len());
            }
            SdtContent::Cell(cell) => {
                let mut owned = Vec::new();
                append_accepted_cell_runs(cell, &mut owned);
                boundaries.push(runs.len());
                runs.extend(owned.into_iter().cloned());
                boundaries.push(runs.len());
            }
            // An equation in an inline control is read as a paragraph's.
            SdtContent::RawXml(raw) => {
                let bindings = bindings.get_or_insert_with(|| {
                    crate::numbering::namespace_bindings(control.word_prefixes())
                });
                if let Ok(Some(equation)) = OfficeMath::from_raw(raw, bindings) {
                    equations.push((runs.len(), 0, equation));
                }
            }
        }
    }
    if runs.len() == start {
        boundaries.truncate(boundary_start);
    } else {
        boundaries.push(runs.len());
    }
}

/// The content of an insertion or a move destination, which the accepted
/// view keeps, simple fields included; a deletion or a move source has none.
pub(super) fn accepted_revision_content(revision: &CT_Revision) -> Option<&CT_P> {
    revision.accepted_content()
}

fn append_accepted_revision_runs<'a>(revision: &'a CT_Revision, output: &mut Vec<&'a CT_R>) {
    if let Some(paragraph) = accepted_revision_content(revision) {
        output.extend(accepted_paragraph_runs(paragraph));
    }
}
