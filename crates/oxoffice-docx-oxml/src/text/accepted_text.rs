//! The text a paragraph reads as once its changes are accepted.

use super::*;

/// Append the text of the accepted view of `paragraph` to `output`, see
/// [`CT_P::accepted_text`].
pub(super) fn append_accepted_text(paragraph: &CT_P, output: &mut String) {
    append_accepted_text_keeping(paragraph, output, &mut |_| true);
}

/// The text a reader sees in `paragraph`, with the display of each field
/// `keep` refuses left out. `keep` sees every field a reader sees, simple
/// fields inside insertions and wrappers included, outermost first; the
/// fields nested in one are part of its display.
fn append_accepted_text_keeping(
    paragraph: &CT_P,
    output: &mut String,
    keep: &mut dyn FnMut(&Field) -> bool,
) {
    for boundary in 0..=paragraph.runs.len() {
        for owner in boundary_owners(paragraph, boundary) {
            let mut runs = Vec::new();
            match owner {
                BoundaryOwner::ContentControl(index) => {
                    append_accepted_control_runs(&paragraph.content_controls[index].3, &mut runs);
                }
                BoundaryOwner::Revision(index) => {
                    // The whole content of an insertion, simple fields and
                    // other wrappers included.
                    if let Some(content) = accepted_revision_content(&paragraph.revisions[index].2)
                    {
                        append_accepted_text_keeping(content, output, keep);
                    }
                }
                BoundaryOwner::Wrapper(index) => {
                    if let Some(content) =
                        run_wrapper_paragraph(&paragraph.extra_xml[index].1, &["w".to_owned()])
                    {
                        append_accepted_text_keeping(&content, output, keep);
                    }
                }
            }
            for run in runs {
                append_current_run_text(run, output, keep);
            }
        }
        if let Some(run) = paragraph.runs.get(boundary) {
            append_current_run_text(run, output, keep);
        }
    }
}

pub(super) fn append_current_run_text(
    run: &CT_R,
    output: &mut String,
    keep: &mut dyn FnMut(&Field) -> bool,
) {
    if let [RunContent::Field(field)] = run.content.as_slice()
        && field.form() == FieldForm::Simple
        && (field.ordered_result.is_some() || simple_field_source(run).is_none())
    {
        if keep(field) {
            output.push_str(&field.reader_display());
        }
    } else if let Some((raw, prefixes)) = simple_field_source(run) {
        // Its source is read again as a wrapper of its result runs: the field
        // itself is the run's.
        if let [RunContent::Field(field)] = run.content.as_slice()
            && !keep(field)
        {
            return;
        }
        if let Some(paragraph) = run_wrapper_paragraph(raw, prefixes) {
            append_accepted_text_keeping(&paragraph, output, keep);
        }
    } else {
        // A field added to a run beside other content stays in that run until
        // a save writes it out on its own, as a `w:fldSimple`, or as a complex
        // field when its instruction nests one: its result is read in place,
        // as the saved file reads it.
        for content in &run.content {
            match content {
                RunContent::Field(field) => {
                    if keep(field) {
                        output.push_str(&field.reader_display());
                    }
                }
                other => output.push_str(CT_R::content_text(other)),
            }
        }
    }
}
