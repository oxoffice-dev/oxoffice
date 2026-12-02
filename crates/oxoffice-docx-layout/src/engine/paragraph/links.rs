//! The hyperlinks of a paragraph's runs.

use super::*;

/// The URL of each ordinary run inside a hyperlink, by run index.
pub(super) fn run_hyperlink_urls(para: &CT_P, input: &LayoutInput) -> HashMap<usize, String> {
    // Build hyperlink URL map: run index → URL
    let mut run_hyperlink_url: std::collections::HashMap<usize, String> =
        std::collections::HashMap::new();
    for hl in &para.hyperlinks {
        if let Some(url) = hyperlink_target(hl, input) {
            for run_idx in hl.run_start..hl.run_end {
                run_hyperlink_url.insert(run_idx, url.clone());
            }
        }
    }
    run_hyperlink_url
}

/// Where a run links: the hyperlink around it, else the field whose stored
/// result it draws.
pub(super) fn hyperlink_url_of_run(
    ctx: &ParagraphContext<'_>,
    tables: &RunTables<'_>,
    display: &DisplayRun<'_>,
) -> Option<String> {
    let &ParagraphContext { para, input, .. } = ctx;
    let &RunTables {
        original_runs,
        prepared_runs,
        ref paragraph_fields,
        ref run_hyperlink_url,
        ..
    } = tables;
    let &DisplayRun {
        projected_index,
        projected,
        stored_cache,
        stored_source,
        ..
    } = display;

    projected
        .ordinary_run_index
        .and_then(|run_index| run_hyperlink_url.get(&run_index).cloned())
        .or_else(|| {
            projected
                .hyperlink_index
                .and_then(|index| para.hyperlinks.get(index))
                .and_then(|hyperlink| hyperlink_target(hyperlink, input))
        })
        .or_else(|| {
            // The stored result of a cross-reference or a hyperlink
            // field, drawn as the runs it caches, links as the field
            // that displays the run (a page reference nested in a table
            // of contents), else as the field the run belongs to.
            if !stored_cache {
                return None;
            }
            let nested = stored_source
                .and_then(|source| paragraph_fields.get(source.index as usize))
                .and_then(|field| field_link(&field.effective_instruction()));
            let owner = prepared_runs[projected_index]
                .as_ref()
                .unwrap_or(original_runs[projected_index].run);
            let outer = || match owner.content.as_slice() {
                [RunContent::Field(field)] => field_link(&field.effective_instruction()),
                _ => None,
            };
            nested
                .or_else(outer)
                .and_then(|link| hyperlink_url_of_field(&link, input))
        })
}

/// Whether a run is the entry of a table of contents.
pub(super) fn is_toc_entry(ctx: &ParagraphContext<'_>, projected: &ProjectedRun<'_>) -> bool {
    let para = ctx.para;
    let toc_paragraph = ctx.properties.toc_paragraph;

    // Word writes each entry of a table of contents as a hyperlink to a
    // `_Toc` bookmark whose runs carry the Hyperlink character style, and
    // draws the entry in its TOC paragraph style without that style's
    // colour and underline. LibreOffice does the same.
    toc_paragraph
        && projected
            .hyperlink_index
            .and_then(|index| para.hyperlinks.get(index))
            .or_else(|| {
                let run_index = projected.ordinary_run_index?;
                para.hyperlinks
                    .iter()
                    .find(|hyperlink| (hyperlink.run_start..hyperlink.run_end).contains(&run_index))
            })
            .and_then(|hyperlink| hyperlink.anchor.as_deref())
            .is_some_and(|anchor| anchor.starts_with("_Toc"))
}

/// Where a hyperlink goes: its relationship's URL, else `#` and the bookmark
/// its anchor names, an internal link.
fn hyperlink_target(
    hyperlink: &oxoffice_docx_oxml::text::HyperlinkSpan,
    input: &LayoutInput,
) -> Option<String> {
    match hyperlink.rel_id.as_deref() {
        Some(rel_id) => input.hyperlink_urls.get(rel_id).cloned(),
        // The link names its bookmark as the bookmark's start does.
        None => hyperlink
            .anchor
            .as_deref()
            .filter(|anchor| !anchor.is_empty())
            .map(|anchor| {
                let name = bookmark_spelling(input, anchor);
                format!("#{}", name.as_deref().unwrap_or(anchor))
            }),
    }
}

/// The link a field's result makes in the output: an internal link to a
/// bookmark of the document, or an external target. An internal link to no
/// bookmark makes none.
pub(super) fn hyperlink_url_of_field(link: &str, input: &LayoutInput) -> Option<String> {
    match link.strip_prefix('#') {
        Some(name) => bookmark_exists(input, name)
            .then(|| bookmark_spelling(input, name))
            .flatten()
            .map(|name| format!("#{name}")),
        None => Some(link.to_owned()),
    }
}
