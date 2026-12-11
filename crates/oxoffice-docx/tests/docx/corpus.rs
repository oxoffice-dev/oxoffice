//! Every Word document of the corpus (`tests/corpus/files`) opens, lists its
//! story ranges (Word, Google Docs and LibreOffice all write overlapping
//! comments or bookmarks with crossing markers in some of these files, and
//! LibreOffice bookmark starts with no end), saves without an edit and reopens, with every package part it had, each byte for
//! byte: what the facade does not model is kept verbatim. A file the manifest
//! marks as a known failure may rewrite exactly the parts it lists, and must,
//! until its issue is fixed.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;

use oxoffice_docx::Document;

use crate::support::{CorpusFile, corpus_files, corpus_manifest, corpus_root, map_in_parallel};

/// Every ZIP entry of a package, by name, as stored.
fn entries(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    crate::support::package_parts(bytes)
}

/// What went wrong with a file: broken (it does not open, save or reopen,
/// or loses a part), or only some parts rewritten.
enum Failure {
    Broken(String),
    Rewritten(Vec<String>),
}

/// Lists its story ranges, saves without an edit and reopens: every part is
/// still there, with the same bytes. Takes the document opened from
/// `original`: saving normalises it, so it is the last check to use it.
fn round_trip(original: &[u8], opened: Result<&mut Document, String>) -> Result<(), Failure> {
    let saved = opened
        .map_err(|error| Failure::Broken(format!("open, story ranges or save failed: {error}")))?;
    let saved = saved
        .story_ranges()
        .and_then(|_| saved.to_bytes())
        .map_err(|error| Failure::Broken(format!("open, story ranges or save failed: {error}")))?;
    Document::from_bytes(&saved)
        .map_err(|error| Failure::Broken(format!("the saved file does not reopen: {error}")))?;
    let saved = entries(&saved);
    let (mut lost, mut changed) = (Vec::new(), Vec::new());
    for (name, bytes) in entries(original) {
        match saved.get(&name) {
            None => lost.push(name),
            Some(saved) if *saved != bytes => changed.push(name),
            Some(_) => {}
        }
    }
    if !lost.is_empty() {
        Err(Failure::Broken(format!("parts lost on save: {lost:?}")))
    } else if !changed.is_empty() {
        Err(Failure::Rewritten(changed))
    } else {
        Ok(())
    }
}

/// The same parts, whatever the order they are listed in.
fn same_parts(found: &[String], listed: &[String]) -> bool {
    let (mut found, mut listed) = (found.to_vec(), listed.to_vec());
    found.sort();
    listed.sort();
    found == listed
}

/// A save without an edit rewrites only the parts the manifest lists for a
/// known failure.
fn every_document_saves_every_part_unchanged(
    file: &CorpusFile,
    bytes: &[u8],
    opened: Result<&mut Document, String>,
) -> Result<(), String> {
    match (round_trip(bytes, opened), file.known_failure) {
        (Ok(()), None) => Ok(()),
        (Err(Failure::Rewritten(parts)), Some(issue)) if !same_parts(&parts, &file.rewritten) => {
            Err(format!(
                "a save rewrites {parts:?}, #{issue} allows only {:?}",
                file.rewritten
            ))
        }
        (Err(Failure::Rewritten(_)), Some(_)) => Ok(()),
        (Err(Failure::Broken(error)), _) => Err(error),
        (Err(Failure::Rewritten(parts)), None) => Err(format!(
            "parts rewritten by a save without an edit: {parts:?}"
        )),
        (Ok(()), Some(issue)) => Err(format!(
            "saves unchanged now, remove its known_failure (#{issue}) and rewritten lines from the manifest"
        )),
    }
}

/// Every document lists its fields, numbered by their positions.
fn every_document_of_the_corpus_lists_its_fields(
    opened: Result<&mut Document, String>,
) -> Result<(), String> {
    let fields = opened?.fields().map_err(|error| error.to_string())?;
    match fields
        .iter()
        .enumerate()
        .any(|(index, field)| field.index() != index)
    {
        true => Err("the numbers are not the positions".to_owned()),
        false => Ok(()),
    }
}

/// No document has a stray bookmark: the form fields LibreOffice writes (a
/// start with no end, then one of the same name that has one) are not findings.
fn no_corpus_document_has_a_stray_bookmark_and_libreoffice_form_fields_are_none(
    bytes: &[u8],
) -> Result<(), String> {
    let stray = oxoffice_docx::validate_document_bytes(bytes)
        .map(|report| {
            report
                .findings
                .into_iter()
                .map(|f| f.message)
                .filter(|m| m.contains("bookmark start") || m.contains("bookmark end"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    match stray.is_empty() {
        true => Ok(()),
        false => Err(format!("{stray:?}")),
    }
}

/// A check that panics fails on its document and the others still run.
fn guarded(check: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(check))
        .unwrap_or_else(|_| Err("panicked".to_owned()))
}

/// Every document of the corpus is opened once and passes every check of the
/// corpus: it saves every part unchanged, lists its fields, and has no stray
/// bookmark. Every failure is collected, with its check and its document.
/// The fields are read first: the round trip saves the document, which
/// normalises it, so it is the last to use it.
#[test]
fn every_document_of_the_corpus_passes_every_corpus_check() {
    let files = corpus_files("docx");
    let outcomes = map_in_parallel(&files, |file| {
        let bytes = file.bytes();
        let mut opened = Document::from_bytes(&bytes).map_err(|error| error.to_string());
        let mut results = Vec::new();
        results.push((
            "every_document_of_the_corpus_lists_its_fields",
            guarded(|| {
                every_document_of_the_corpus_lists_its_fields(
                    opened.as_mut().map_err(|e| e.clone()),
                )
            }),
        ));
        results.push((
            "no_corpus_document_has_a_stray_bookmark_and_libreoffice_form_fields_are_none",
            guarded(|| {
                no_corpus_document_has_a_stray_bookmark_and_libreoffice_form_fields_are_none(&bytes)
            }),
        ));
        results.push((
            "every_document_saves_every_part_unchanged",
            guarded(|| {
                every_document_saves_every_part_unchanged(
                    file,
                    &bytes,
                    opened.as_mut().map_err(|e| e.clone()),
                )
            }),
        ));
        results
    });
    let mut failures = Vec::new();
    for (file, outcome) in files.iter().zip(outcomes) {
        let Some(results) = outcome else {
            failures.push(format!("{}: panicked", file.path));
            continue;
        };
        for (check, result) in results {
            if let Err(error) = result {
                failures.push(format!("{check}: {}: {error}", file.path));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every docx, pptx and xlsx file under `tests/corpus/files` has its manifest
/// entry and the other way round, within the budget of the test suite spec:
/// 1 MiB a file, 20 MiB in all.
#[test]
fn the_manifest_lists_every_corpus_file_within_the_budget() {
    let files = corpus_root().join("files");
    let mut on_disk = BTreeSet::new();
    let mut dirs = vec![files.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).expect("corpus folder is readable") {
            let path = entry.expect("corpus entry is readable").path();
            if path.is_dir() {
                dirs.push(path);
            } else if path
                .extension()
                .is_some_and(|ext| ext == "docx" || ext == "pptx" || ext == "xlsx")
            {
                let relative = path.strip_prefix(&files).unwrap();
                on_disk.insert(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let listed: BTreeSet<String> = corpus_manifest()
        .into_iter()
        .map(|file| file.path)
        .collect();
    let unlisted: Vec<_> = on_disk.difference(&listed).collect();
    let missing: Vec<_> = listed.difference(&on_disk).collect();
    assert!(
        unlisted.is_empty() && missing.is_empty(),
        "run tests/corpus/generate/manifest.py: files without an entry {unlisted:?}, entries without a file {missing:?}"
    );

    let mut total = 0;
    for path in &on_disk {
        let size = fs::metadata(files.join(path)).unwrap().len();
        assert!(size <= 1024 * 1024, "{path} is {size} bytes, over 1 MiB");
        total += size;
    }
    assert!(
        total <= 20 * 1024 * 1024,
        "the corpus is {total} bytes, over 20 MiB"
    );
}

// A known failure of a workflow test names a walk the tests have and a copy
// that walk reads with `OXOFFICE_WORKFLOWS=full`, so that a renamed walk or a
// dropped copy cannot leave a stale entry behind.
#[test]
fn every_workflow_known_failure_names_a_walk_and_a_copy_it_reads() {
    for (file, workflow, known) in crate::support::workflow_known_failures() {
        let copies = crate::support::WORKFLOWS
            .iter()
            .find(|(name, _)| *name == workflow)
            .map(|(_, copies)| copies())
            .unwrap_or_else(|| panic!("{file}: no test walks {workflow} (#{})", known.issue));
        assert!(
            copies.contains(&file),
            "{file}: the {workflow} walk does not read it (#{})",
            known.issue
        );
        assert!(
            !known.message.is_empty(),
            "{file}: {workflow} names its failure"
        );
    }
}
