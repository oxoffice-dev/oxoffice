//! `validate --fix` for Word documents: a closed list of rewrites of the
//! stored package, each one unable to change what the document shows,
//! applied to what `validate` reports. Every byte a rewrite does not own is
//! kept. See `specs/2026-12-14-docx-validate-fix.md`.

use super::validation::{
    PlacedElement, document_notes, document_story_scan, main_document_related_parts, malformed_xml,
    related_xml_part,
};
use super::*;
use oxoffice_core::fix::{FixReport, FixedIssue, LeftIssue};

/// Writes to `output` the Word package stored at `input` with the faults of
/// form `validate` reports fixed by a closed list of rewrites that cannot
/// change what the document shows, and reports what was fixed and what was
/// left.
///
/// The rewrites work on the stored bytes of the story parts `validate`
/// scans, never through the model: a `w:br` written directly in a `w:p` is
/// put in a run of its own (Word breaks the line there, as the run's break
/// does), and a repeated `w:pPr` or `w:rPr` that is a byte-identical copy of
/// the first one of its paragraph or run is dropped. Every other byte is
/// kept. When no rewrite applies, `output` is a byte copy of `input`.
///
/// The report's `left` is exactly the errors [`validate_document_file`]
/// reports on `output`, each with why it was left; warnings do not make a
/// document invalid and are not listed.
///
/// # Errors
///
/// [`Error::FixOverwritesInput`] when `output` names the file `input` names,
/// before anything is read; the read errors of [`validate_document_file`];
/// the error of writing `output`.
pub fn fix_document_file<P: AsRef<Path>, Q: AsRef<Path>>(input: P, output: Q) -> Result<FixReport> {
    let (input, output) = (input.as_ref(), output.as_ref());
    if input == output || oxoffice_opc::is_same_file(input, output) {
        return Err(Error::FixOverwritesInput {
            path: output.to_path_buf(),
        });
    }
    let bytes = std::fs::read(input).map_err(oxoffice_opc::OpcError::at(input))?;
    let (fixed, report) = fix_document_bytes(&bytes)?;
    oxoffice_opc::write_atomic_file(
        output,
        &fixed,
        "oxoffice-docx-fix",
        "invalid output file name",
        "could not allocate a staging file for the fixed document",
    )
    .map_err(oxoffice_opc::OpcError::at(output))?;
    Ok(report)
}

/// The fixed bytes of a stored package and the report: the rewrites of one
/// pass (they do not make new faults), then `validate` on the result for
/// what is left.
pub(crate) fn fix_document_bytes(bytes: &[u8]) -> Result<(Vec<u8>, FixReport)> {
    let (parts, fixed, refusals) = plan_fixes(bytes)?;
    let current = if parts.is_empty() {
        bytes.to_vec()
    } else {
        let mut package = OpcPackage::from_reader(std::io::Cursor::new(bytes))?;
        for (part, data) in parts {
            package.set_part(&part, data);
        }
        let mut written = std::io::Cursor::new(Vec::new());
        package.write_to(&mut written)?;
        written.into_inner()
    };
    let left = validate_document_bytes(&current)?
        .findings
        .into_iter()
        .filter(|finding| finding.severity == ValidationSeverity::Error)
        .map(|finding| LeftIssue {
            reason: left_reason(&finding, &refusals),
            kind: finding.kind.to_owned(),
            message: finding.message,
        })
        .collect();
    Ok((current, FixReport { fixed, left }))
}

/// The new bytes of each part a rewrite changes, the faults they fix, and
/// why the parts the rewrites could not read were left.
type FixPlan = (
    Vec<(String, Vec<u8>)>,
    Vec<FixedIssue>,
    HashMap<String, String>,
);

fn plan_fixes(bytes: &[u8]) -> Result<FixPlan> {
    let (mut parts, mut fixed, mut refusals) = (Vec::new(), Vec::new(), HashMap::new());
    // A package that does not open as one has nothing a rewrite owns: its
    // faults are what `validate` reports, all left.
    let Ok(package) = OpcPackage::from_reader(std::io::Cursor::new(bytes)) else {
        return Ok((parts, fixed, refusals));
    };
    let notes = document_notes(&package);
    for (part, story) in main_document_related_parts(&package) {
        let Some(xml) = related_xml_part(&package, &part).filter(|_| story) else {
            continue;
        };
        if malformed_xml(xml) {
            continue;
        }
        if stored_as_utf16(xml) {
            refusals.insert(
                part,
                "the part is stored as UTF-16, which the fix does not rewrite".to_owned(),
            );
            continue;
        }
        let rewrites = document_story_scan(&package, &part, xml, &notes).1;
        let mut edits: Vec<(std::ops::Range<usize>, Vec<u8>)> = Vec::new();
        for PlacedElement { range, path } in rewrites.stray_breaks {
            let wrapped = match wrap_in_run(xml, range.clone()) {
                Ok(wrapped) => wrapped,
                Err(reason) => {
                    refusals.insert(format!("{part} {path}"), reason.to_owned());
                    continue;
                }
            };
            edits.push((range, wrapped));
            fixed.push(FixedIssue {
                kind: "invalid_xml_child".to_owned(),
                rewrite: "wrap_in_run",
                part: part.clone(),
                path,
                message: "the w:br written directly in its w:p is put in a run of its own, \
                          where Word breaks the line as before"
                    .to_owned(),
            });
        }
        for PlacedElement { range, path } in rewrites.identical_copies {
            // Named as the path names it, whatever prefix the part writes.
            let name = path
                .rsplit('/')
                .next()
                .and_then(|last| last.split('[').next())
                .unwrap_or("the property element")
                .to_owned();
            fixed.push(FixedIssue {
                kind: "repeated_xml_child".to_owned(),
                rewrite: "drop_identical_copy",
                part: part.clone(),
                path,
                message: format!("{name}, an identical copy of the first one, is dropped"),
            });
            edits.push((range, Vec::new()));
        }
        if edits.is_empty() {
            continue;
        }
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut data = xml.to_vec();
        for (range, replacement) in edits {
            data.splice(range, replacement);
        }
        parts.push((part, data));
    }
    Ok((parts, fixed, refusals))
}

/// The bytes of the `w:br` at `range` in a run of its own, the run named
/// with the break's own prefix, or why it is not wrapped: a break that
/// declares a namespace would leave the run's prefix unbound, and Word was
/// seen breaking the line at a stray line break only (every stray `w:br` of
/// the surveyed files has no `w:type`), not at a page or column break.
fn wrap_in_run(
    xml: &[u8],
    range: std::ops::Range<usize>,
) -> std::result::Result<Vec<u8>, &'static str> {
    const UNREAD: &str = "the w:br could not be read again";
    let element = xml.get(range).ok_or(UNREAD)?;
    let name = oxoffice_core::xml_element::start_tag(element)
        .map_err(|_| UNREAD)?
        .name;
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(element);
    let (declares, breaks_more) = match reader.read_event().map_err(|_| UNREAD)? {
        Event::Start(start) | Event::Empty(start) => {
            let attributes: Vec<_> = start.attributes().flatten().collect();
            let declares = attributes.iter().any(|attribute| {
                let key = attribute.key.as_ref();
                key == b"xmlns" || key.starts_with(b"xmlns:")
            });
            let breaks_more = attributes.iter().any(|attribute| {
                attribute.key.local_name().as_ref() == b"type"
                    && oxoffice_core::xml::attribute_text(attribute)
                        .map_or(true, |kind| kind != "textWrapping")
            });
            (declares, breaks_more)
        }
        _ => return Err(UNREAD),
    };
    if declares {
        return Err("the w:br declares a namespace, so a run around it would not name it");
    }
    if breaks_more {
        return Err(
            "the w:br breaks a page or column, and Word was seen keeping a stray line break only",
        );
    }
    let run = match name.split_once(':') {
        Some((prefix, _)) => format!("{prefix}:r"),
        None => "r".to_owned(),
    };
    let mut wrapped = format!("<{run}>").into_bytes();
    wrapped.extend_from_slice(element);
    wrapped.extend_from_slice(format!("</{run}>").as_bytes());
    Ok(wrapped)
}

/// Whether a part is stored as UTF-16, as `validate` reads its signature.
fn stored_as_utf16(xml: &[u8]) -> bool {
    xml.starts_with(&[0xFF, 0xFE])
        || xml.starts_with(&[0xFE, 0xFF])
        || (xml.len() >= 4 && (xml[1] == 0 && xml[3] == 0 || xml[0] == 0 && xml[2] == 0))
}

/// Why the closed list left a finding `validate` reports on the written file.
fn left_reason(finding: &ValidationFinding, refusals: &HashMap<String, String>) -> String {
    let at = |path: &Option<String>| {
        finding
            .part
            .as_deref()
            .zip(path.as_deref())
            .and_then(|(part, path)| refusals.get(&format!("{part} {path}")))
    };
    if let Some(reason) =
        at(&finding.path).or_else(|| finding.part.as_deref().and_then(|part| refusals.get(part)))
    {
        return reason.clone();
    }
    match finding.kind {
        "repeated_xml_child" => "its copies differ, and Word applies all of them, merged: \
                                 no one copy can go"
            .to_owned(),
        "misplaced_xml_child" if finding.message.contains("Pr comes after") => {
            "Word ignores a w:rPr written after its run's content, so moving it first would \
             change what Word shows"
                .to_owned()
        }
        "misplaced_xml_child" | "invalid_xml_child" | "missing_xml_child" => {
            "no rewrite of the closed list moves, drops or adds it without a risk of changing \
             what Word shows"
                .to_owned()
        }
        _ => "not a fault of form: no rewrite of the stored bytes fixes it without changing \
              what the document says"
            .to_owned(),
    }
}
