//! Native tracked-revision inspection and atomic resolution.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use oxoffice_core::xml_reader::Reader;
pub use oxoffice_docx_oxml::RevisionKind;
use oxoffice_docx_oxml::text::CT_P;
use oxoffice_docx_oxml::{CT_Document, CT_Revision};
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use sha2::{Digest, Sha256};

use crate::{Document, Error, ParagraphRef, Result, StoryId};

const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

type NamespaceScope = HashMap<String, String>;
type NamespaceDeclarations = Vec<(String, String)>;
type ResolvedStoryLeaves = (Vec<u8>, usize, Vec<Option<Range<usize>>>);
/// A resolved story part and the ranges of each publication's roots.
type ResolvedPublications = (Vec<u8>, Vec<Vec<Option<Range<usize>>>>);

/// Whether a tracked revision takes its text out of the accepted view, as a
/// deletion or a move away does. The exporters leave that text out.
pub(crate) fn revision_removes_text(revision: &CT_Revision) -> bool {
    matches!(
        revision.kind(),
        RevisionKind::Deletion | RevisionKind::MoveFrom
    )
}

/// The content of a tracked insertion or move in, which the exporters write in
/// place. None for an empty one, and for a deletion, a move away or a property
/// change.
pub(crate) fn accepted_revision_content(revision: &CT_Revision) -> Option<&CT_P> {
    matches!(
        revision.kind(),
        RevisionKind::Insertion | RevisionKind::MoveTo
    )
    .then(|| revision.content_paragraph())
    .flatten()
}

/// Whether the preserved paragraph child `paragraph.extra_xml[index]` is the
/// source of one of the typed `paragraph.revisions`, which the exporters read
/// through the revision instead.
pub(crate) fn raw_is_typed_revision(paragraph: &CT_P, index: usize) -> bool {
    let run_index = paragraph.extra_xml[index].0;
    let slot = paragraph.extra_xml[..index]
        .iter()
        .filter(|(at, _)| *at == run_index)
        .count();
    paragraph
        .revisions
        .iter()
        .any(|(at, revision_slot, _)| *at == run_index && *revision_slot == slot)
}

/// An immutable view of one tracked revision in the main document.
#[derive(Debug, Clone, Copy)]
pub struct RevisionRef<'a> {
    pub(crate) inner: &'a CT_Revision,
}

impl RevisionRef<'_> {
    pub fn id(&self) -> i32 {
        self.inner.id()
    }

    pub fn author(&self) -> &str {
        self.inner.author()
    }

    pub fn timestamp(&self) -> Option<&str> {
        self.inner.timestamp()
    }

    pub fn kind(&self) -> RevisionKind {
        self.inner.kind()
    }

    /// Return the insertion content as a paragraph reader projection.
    ///
    /// This retains runs, hyperlinks, fields, and preserved XML in their
    /// original inline order. Non-insertion revisions return `None`.
    pub fn insertion_paragraph(&self) -> Option<ParagraphRef<'_>> {
        if !matches!(
            self.inner.kind(),
            RevisionKind::Insertion | RevisionKind::MoveTo
        ) {
            return None;
        }
        self.inner
            .content_paragraph()
            .map(|inner| ParagraphRef { inner })
    }
}

/// One owned tracked revision and the Word story that holds it.
///
/// [`Document::story_revisions`] returns one snapshot for each revision
/// element that accepting or rejecting every revision resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoryRevision {
    story: StoryId,
    id: i32,
    author: String,
    timestamp: Option<String>,
    kind: RevisionKind,
    text: String,
}

fn comment_comparison_record(
    document: &Document,
) -> Result<Option<(serde_json::Value, RevisionMetadata)>> {
    let Some(raw) = document
        .package
        .get_part(crate::comparison::COMMENT_COMPARISON_PART)
    else {
        return Ok(None);
    };
    use base64::Engine;
    let encoded = std::str::from_utf8(raw)
        .map_err(|error| Error::Other(error.to_string()))?
        .strip_prefix(crate::comparison::COMMENT_COMPARISON_OPEN)
        .and_then(|xml| xml.strip_suffix(crate::comparison::COMMENT_COMPARISON_CLOSE))
        .ok_or_else(|| Error::Other("invalid comment comparison XML".to_owned()))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| Error::Other(error.to_string()))?;
    let record: serde_json::Value =
        serde_json::from_slice(&data).map_err(|error| Error::Other(error.to_string()))?;
    let metadata = RevisionMetadata {
        kind: RevisionKind::Insertion,
        id: record
            .get("id")
            .and_then(serde_json::Value::as_i64)
            .and_then(|id| i32::try_from(id).ok())
            .ok_or_else(|| Error::Other("invalid comment revision id".to_owned()))?,
        author: record
            .get("author")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| Error::Other("invalid comment revision author".to_owned()))?
            .to_owned(),
        timestamp: Some(
            record
                .get("timestamp")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| Error::Other("invalid comment revision date".to_owned()))?
                .to_owned(),
        ),
    };
    Ok(Some((record, metadata)))
}

pub(crate) fn comment_comparison_revision(
    document: &Document,
    story: StoryId,
) -> Result<Option<StoryRevision>> {
    Ok(
        comment_comparison_record(document)?.map(|(_, metadata)| StoryRevision {
            story,
            id: metadata.id,
            author: metadata.author,
            timestamp: metadata.timestamp,
            kind: metadata.kind,
            text: String::new(),
        }),
    )
}

impl StoryRevision {
    /// Stored visible text of this revision, or its current property owner.
    ///
    /// This owned snapshot does not evaluate fields or change with later edits.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Return the story that holds this revision.
    ///
    /// Table cells fold into the story that holds the table. The identity is
    /// one of those returned by [`Document::stories`] for the same document.
    pub fn story(&self) -> &StoryId {
        &self.story
    }

    pub fn id(&self) -> i32 {
        self.id
    }

    pub fn author(&self) -> &str {
        &self.author
    }

    pub fn timestamp(&self) -> Option<&str> {
        self.timestamp.as_deref()
    }

    pub fn kind(&self) -> RevisionKind {
        self.kind
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Resolution {
    Accept,
    Reject,
}

#[derive(Clone)]
pub(crate) enum RevisionScope<'a> {
    All,
    Author(&'a str),
    Id(i32),
    Ids(&'a HashSet<i32>),
    DateRange { start: Instant, end: Instant },
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RevisionMetadata {
    pub(crate) kind: RevisionKind,
    pub(crate) id: i32,
    pub(crate) author: String,
    pub(crate) timestamp: Option<String>,
}

pub(crate) struct XmlElement {
    pub(crate) start: usize,
    pub(crate) open_end: usize,
    pub(crate) close_start: usize,
    pub(crate) end: usize,
    pub(crate) name: String,
    pub(crate) local: String,
    pub(crate) word: bool,
    pub(crate) modeled: bool,
    pub(crate) empty: bool,
    pub(crate) parent: Option<usize>,
    pub(crate) children: Vec<usize>,
    pub(crate) revision: Option<RevisionMetadata>,
    pub(crate) namespace_declarations: NamespaceDeclarations,
    field_marker: Option<String>,
    snapshot_field_marker: Option<String>,
    snapshot_scalar: String,
}

/// Read-projection facts share the existing tree, never a second parsed model.
struct SnapshotFacts {
    nodes: Vec<SnapshotNode>,
    fields: Vec<SnapshotField>,
}

#[derive(Clone, Copy)]
struct SnapshotNode {
    story: usize,
    domain: usize,
    domain_end: usize,
    canonical_w: bool,
    control_parent: Option<usize>,
    admitted: bool,
    wrappers: bool,
    hidden: bool,
    row_removed: bool,
    seed: Option<usize>,
}

#[derive(Clone, Copy)]
struct SnapshotField {
    previous: Option<usize>,
    domain: usize,
    end: usize,
    instructions: usize,
    result: bool,
}

pub(crate) struct XmlTree<'a> {
    source: &'a [u8],
    pub(crate) elements: Vec<XmlElement>,
    pub(crate) root: usize,
    note_admission: Option<Vec<bool>>,
}

struct RenderState<'a> {
    resolution: Resolution,
    scope: RevisionScope<'a>,
    resolved: HashSet<usize>,
    /// True while rendering content that the resolution removes, such as a
    /// removed row. Its paragraph marks need no merge partner.
    discarded: bool,
    leaf_elements: Vec<usize>,
    leaf_ranges: Vec<Option<Range<usize>>>,
    leaf_updates: Vec<usize>,
    retiring_simple_fields: HashSet<usize>,
    /// Source spans of custody pairs that sit inside a revision wrapper. A
    /// wrapper whose content the resolution removes keeps them in its place.
    custody_pairs: Vec<Range<usize>>,
    /// Paragraphs and range markers after a block content control that a
    /// merge has pulled into the control's last paragraph (see
    /// `merge_after_control`): their own place renders nothing.
    absorbed: HashSet<usize>,
    /// The parts of the named moves the resolution selects (see
    /// [`XmlTree::selected_moves`]): their wrappers and marks, which resolve
    /// with any of them, and their range marks, which go.
    move_parts: HashSet<usize>,
    move_marks: HashSet<usize>,
    /// The comments whose every reference the resolution removes: they go,
    /// their range marks with them, wherever those stand (W9).
    going_comments: HashSet<String>,
    /// The same, with the content a block removes whole (see
    /// `comment_goes_whole`), by that content, each found once.
    going_with_groups: std::cell::RefCell<HashMap<Vec<Range<usize>>, HashSet<String>>>,
}

impl RenderState<'_> {
    /// Whether the resolution selects the change `metadata`, the element at
    /// `index`: by its scope, or as a part of a move it selects.
    fn chosen(&self, index: usize, metadata: &RevisionMetadata) -> bool {
        self.scope.matches(metadata) || self.move_parts.contains(&index)
    }

    fn shift_leaves(&mut self, from: usize, offset: usize) {
        for &index in &self.leaf_updates[from..] {
            if let Some(range) = &mut self.leaf_ranges[index] {
                range.start += offset;
                range.end += offset;
            }
        }
    }
}

/// Operation-private source transport for the comparison Field publication.
/// Ordinary public revision resolution never creates or carries this observer.
pub(crate) struct NotePublication {
    pub(crate) part_name: String,
    pub(crate) revision_id: i32,
    pub(crate) roots: Vec<Option<Range<usize>>>,
    pub(crate) output: Option<Vec<u8>>,
    source_hash: Option<[u8; 32]>,
}

impl NotePublication {
    pub(crate) fn new(part_name: &str, revision_id: i32, roots: &[Range<usize>]) -> Self {
        Self {
            part_name: part_name.to_owned(),
            revision_id,
            roots: roots.iter().cloned().map(Some).collect(),
            output: None,
            source_hash: None,
        }
    }

    fn validate_source(&self, source: &[u8]) -> Result<()> {
        if self.source_hash != Some(Sha256::digest(source).into()) {
            return Err(Error::Other(
                "note publication transport lost its actual source phase".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn remove_ranges(
        &mut self,
        part: &str,
        source: &[u8],
        ranges: &[Range<usize>],
    ) -> Result<()> {
        if self.part_name != part {
            return Ok(());
        }
        self.validate_source(source)?;
        let mut previous = 0;
        for range in ranges {
            if range.start >= range.end || range.end > source.len() || range.start < previous {
                return Err(Error::Other(
                    "note publication edits overlap or leave their actual source".into(),
                ));
            }
            previous = range.end;
        }
        for range in self.roots.iter().flatten() {
            if range.start >= range.end || range.end > source.len() {
                return Err(Error::Other(
                    "note publication root is outside its actual source".into(),
                ));
            }
            for edit in ranges {
                if edit.start < range.end
                    && edit.end > range.start
                    && !(edit.start <= range.start && edit.end >= range.end)
                {
                    return Err(Error::Other(
                        "note publication root partially overlaps a retired source owner".into(),
                    ));
                }
            }
        }
        for root in &mut self.roots {
            let Some(range) = root else {
                continue;
            };
            if range.start >= range.end || range.end > source.len() {
                return Err(Error::Other(
                    "note publication root is outside its actual source".into(),
                ));
            }
            let mut removed = false;
            let mut shift = 0;
            for edit in ranges {
                if edit.start <= range.start && edit.end >= range.end {
                    removed = true;
                    break;
                }
                if edit.start < range.end && edit.end > range.start {
                    return Err(Error::Other(
                        "note publication root partially overlaps a retired source owner".into(),
                    ));
                }
                if edit.end <= range.start {
                    shift += edit.len();
                }
            }
            *root = if removed {
                None
            } else {
                Some(range.start - shift..range.end - shift)
            };
        }
        let mut hash = Sha256::new();
        let mut cursor = 0;
        for range in ranges {
            hash.update(&source[cursor..range.start]);
            cursor = range.end;
        }
        hash.update(&source[cursor..]);
        self.source_hash = Some(hash.finalize().into());
        Ok(())
    }
}

impl Document {
    /// Accept every modeled revision in the main document and related stories.
    pub fn accept_all(&mut self) -> Result<usize> {
        self.resolve_revisions(Resolution::Accept, RevisionScope::All)
    }

    /// Reject every modeled revision in the main document and related stories.
    pub fn reject_all(&mut self) -> Result<usize> {
        self.resolve_revisions(Resolution::Reject, RevisionScope::All)
    }

    /// Accept every modeled revision written by `author`.
    pub fn accept_revisions_by_author(&mut self, author: &str) -> Result<usize> {
        self.resolve_revisions(Resolution::Accept, RevisionScope::Author(author))
    }

    /// Reject every modeled revision written by `author`.
    pub fn reject_revisions_by_author(&mut self, author: &str) -> Result<usize> {
        self.resolve_revisions(Resolution::Reject, RevisionScope::Author(author))
    }

    /// Accept every modeled revision in the inclusive RFC 3339 instant range.
    pub fn accept_revisions_in_date_range(&mut self, start: &str, end: &str) -> Result<usize> {
        let scope = date_scope(start, end)?;
        self.resolve_revisions(Resolution::Accept, scope)
    }

    /// Reject every modeled revision in the inclusive RFC 3339 instant range.
    pub fn reject_revisions_in_date_range(&mut self, start: &str, end: &str) -> Result<usize> {
        let scope = date_scope(start, end)?;
        self.resolve_revisions(Resolution::Reject, scope)
    }

    /// Accept every modeled revision element carrying `id`.
    pub fn accept_revision_id(&mut self, id: i32) -> Result<usize> {
        self.resolve_revision_id(Resolution::Accept, id)
    }

    /// Reject every modeled revision element carrying `id`.
    pub fn reject_revision_id(&mut self, id: i32) -> Result<usize> {
        self.resolve_revision_id(Resolution::Reject, id)
    }

    /// Accept every modeled revision element whose `w:id` is in `ids`.
    pub(crate) fn accept_revision_ids(&mut self, ids: &HashSet<i32>) -> Result<usize> {
        self.resolve_revisions(Resolution::Accept, RevisionScope::Ids(ids))
    }

    /// Reject every modeled revision element whose `w:id` is in `ids`.
    pub(crate) fn reject_revision_ids(&mut self, ids: &HashSet<i32>) -> Result<usize> {
        self.resolve_revisions(Resolution::Reject, RevisionScope::Ids(ids))
    }

    fn resolve_revisions(
        &mut self,
        resolution: Resolution,
        scope: RevisionScope<'_>,
    ) -> Result<usize> {
        self.resolve_revisions_with_note_publication(resolution, scope, None)
    }

    pub(crate) fn resolve_revisions_with_note_publication(
        &mut self,
        resolution: Resolution,
        scope: RevisionScope<'_>,
        mut publication: Option<&mut NotePublication>,
    ) -> Result<usize> {
        let mut candidate = self.clone_for_staging();
        candidate.prepare_staged_package()?;
        // Custody resolves per note kind: footnotes, then endnotes when the
        // document has an endnotes part.
        let mut custody = Vec::new();
        for kind in crate::comparison::resolved_note_kinds(&candidate) {
            custody.push((
                kind,
                crate::comparison::validate_note_custody(&candidate, kind, &scope)?,
            ));
        }
        // The note kind whose part a publication trace follows.
        let mut publication_kind = None;
        if let Some(trace) = publication.as_deref_mut() {
            for kind in crate::comparison::NoteKind::ALL {
                if crate::comparison::note_part_name(&candidate, kind)?.as_deref()
                    == Some(trace.part_name.as_str())
                {
                    publication_kind = Some(kind);
                }
            }
            if publication_kind.is_none() {
                return Err(Error::Other(
                    "publication trace has no positively discovered note part".into(),
                ));
            }
            let bytes = candidate
                .package
                .get_part(&trace.part_name)
                .ok_or_else(|| Error::Other("publication note part is missing".into()))?;
            let roots = trace
                .roots
                .iter()
                .cloned()
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| Error::Other("publication starts with a missing root".into()))?;
            let mut tree = XmlTree::parse(bytes)?;
            tree.qualify_note_revisions()?;
            publication_root_indices(&tree, resolution, &scope, trace.revision_id, &roots)?;
            trace.source_hash = Some(Sha256::digest(bytes).into());
        }
        let source = candidate
            .package
            .get_part(&candidate.doc_part_name)
            .ok_or_else(|| {
                Error::Other(format!(
                    "missing revision story part {}",
                    candidate.doc_part_name
                ))
            })?
            .to_vec();
        let tree = XmlTree::parse(&source)?;
        let mut state = RenderState {
            resolution,
            scope: scope.clone(),
            resolved: HashSet::new(),
            discarded: false,
            leaf_elements: Vec::new(),
            leaf_ranges: Vec::new(),
            leaf_updates: Vec::new(),
            retiring_simple_fields: HashSet::new(),
            custody_pairs: custody
                .iter()
                .flat_map(|(_, units)| units)
                .filter_map(|unit| unit.wrapped_body.clone())
                .collect(),
            absorbed: HashSet::new(),
            move_parts: HashSet::new(),
            move_marks: HashSet::new(),
            going_comments: HashSet::new(),
            going_with_groups: Default::default(),
        };
        (state.move_parts, state.move_marks) = tree.selected_moves(&state.scope)?;
        state.going_comments = tree.going_comments(&state, &[]);
        state.retiring_simple_fields = tree.carried_simple_field_retirements(&state)?;
        let mut output = Vec::with_capacity(source.len());
        output.extend_from_slice(&source[..tree.elements[tree.root].start]);
        output.extend_from_slice(&tree.render(tree.root, &mut state, false)?);
        output.extend_from_slice(&source[tree.elements[tree.root].end..]);
        // Resolving a note reference settles the note side of a custody unit as
        // much as resolving the note itself, so it counts for settlement. Read
        // from this render, per kind, only when the document holds custody
        // pairs of that kind.
        let reference_resolved =
            |kind: crate::comparison::NoteKind, units: &[crate::comparison::FootnoteCustody]| {
                !units.is_empty()
                    && tree.elements.iter().enumerate().any(|(index, node)| {
                        node.word
                            && node.local == kind.reference()
                            && std::iter::successors(Some(index), |&at| tree.elements[at].parent)
                                .any(|at| state.resolved.contains(&at))
                    })
            };
        let mut note_part_resolved = custody
            .iter()
            .map(|(kind, units)| (*kind, reference_resolved(*kind, units)))
            .collect::<HashMap<_, _>>();

        let mut resolved = state.resolved.len();
        if resolved > 0 {
            let staged = CT_Document::from_xml(&output)?;
            staged.to_xml()?;
            candidate.document = crate::document::DocumentModel::unproved(staged);
            candidate.package.set_part(&candidate.doc_part_name, output);
        }

        for (kind, units) in &custody {
            let removed_note_revisions = crate::comparison::remove_selected_note_definitions(
                &mut candidate,
                *kind,
                units,
                matches!(resolution, Resolution::Accept),
                publication
                    .as_deref_mut()
                    .filter(|_| publication_kind == Some(*kind)),
            )?;
            resolved = resolved
                .checked_add(removed_note_revisions)
                .ok_or_else(|| Error::Other("resolved revision count overflowed".into()))?;
            if removed_note_revisions > 0 {
                note_part_resolved.insert(*kind, true);
            }
        }
        let story_parts = crate::comparison::revision_story_parts(&candidate)?;
        for (kind, part_name) in story_parts {
            let part = candidate
                .package
                .get_part(&part_name)
                .ok_or_else(|| Error::Other(format!("missing revision story part {part_name}")))?
                .to_vec();
            let (updated, count) = if let Some(trace) = publication
                .as_deref_mut()
                .filter(|trace| trace.part_name == part_name)
            {
                trace.validate_source(&part)?;
                let active = trace
                    .roots
                    .iter()
                    .enumerate()
                    .filter_map(|(index, root)| root.clone().map(|root| (index, root)))
                    .collect::<Vec<_>>();
                let (updated, count, mapped) = if active.is_empty() {
                    let (updated, count) = resolve_story_xml(&part, resolution, scope.clone())?;
                    (updated, count, Vec::new())
                } else {
                    resolve_story_xml_with_publication_roots(
                        &part,
                        resolution,
                        scope.clone(),
                        trace.revision_id,
                        &active
                            .iter()
                            .map(|(_, root)| root.clone())
                            .collect::<Vec<_>>(),
                    )?
                };
                if mapped.len() != active.len() {
                    return Err(Error::Other(
                        "publication renderer changed its root inventory".into(),
                    ));
                }
                for ((index, _), root) in active.into_iter().zip(mapped) {
                    trace.roots[index] = root;
                }
                trace.source_hash = Some(Sha256::digest(&updated).into());
                (updated, count)
            } else {
                resolve_story_xml(&part, resolution, scope.clone())?
            };
            if count > 0 {
                let note = match kind {
                    crate::StoryKind::Footnote => Some(crate::comparison::NoteKind::Footnote),
                    crate::StoryKind::Endnote => Some(crate::comparison::NoteKind::Endnote),
                    _ => None,
                };
                if let Some(note) = note {
                    note_part_resolved.insert(note, true);
                }
                candidate.package.set_part(&part_name, updated);
                resolved = resolved
                    .checked_add(count)
                    .ok_or_else(|| Error::Other("resolved revision count overflowed".to_owned()))?;
            }
        }
        if let Some((record, metadata)) = comment_comparison_record(&candidate)?
            && scope.matches(&metadata)
        {
            if matches!(resolution, Resolution::Reject) {
                if let Some(ids) = record
                    .get("added_reply_ids")
                    .and_then(serde_json::Value::as_array)
                {
                    for id in ids.iter().rev() {
                        let id = id
                            .as_i64()
                            .and_then(|id| i32::try_from(id).ok())
                            .ok_or_else(|| {
                                Error::Other("invalid comparison reply identity".into())
                            })?;
                        candidate.remove_comment(id)?;
                    }
                }
                crate::comparison::apply_comment_snapshot(
                    &mut candidate,
                    record.get("original").ok_or_else(|| {
                        Error::Other("missing original comment snapshot".to_owned())
                    })?,
                )?;
            } else if let Some(edited) = record.get("edited") {
                // The pending comments also hold the removed ones whose
                // markers the deleted content keeps: accepting gives the
                // edited comments. A record written before holds none.
                crate::comparison::apply_comment_snapshot(&mut candidate, edited)?;
            }
            // A marker the resolution leaves keeps its comment, read from
            // the document as written before the resolution.
            let mut before = self.clone_for_staging();
            before.flush_to_package()?;
            candidate.keep_comment_definitions_from(&before)?;
            candidate
                .package
                .remove_part(crate::comparison::COMMENT_COMPARISON_PART);
            candidate
                .package
                .content_types
                .remove_override(crate::comparison::COMMENT_COMPARISON_PART);
            if let Some(relationships) = candidate
                .package
                .get_part_rels_mut(&candidate.doc_part_name)
            {
                relationships.items.retain(|relationship| {
                    relationship.rel_type != crate::comparison::COMMENT_COMPARISON_REL
                        || oxoffice_opc::OpcPackage::resolve_rel_target(
                            &candidate.doc_part_name,
                            &relationship.target,
                        ) != crate::comparison::COMMENT_COMPARISON_PART
                });
            }
            resolved = resolved
                .checked_add(1)
                .ok_or_else(|| Error::Other("resolved revision count overflowed".to_owned()))?;
        }
        if resolved == 0 {
            return Ok(0);
        }
        for (kind, units) in &custody {
            crate::comparison::settle_note_custody(
                &mut candidate,
                *kind,
                units,
                matches!(resolution, Resolution::Accept),
                note_part_resolved[kind],
                publication
                    .as_deref_mut()
                    .filter(|_| publication_kind == Some(*kind)),
            )?;
        }
        candidate.reconcile_comment_removal(self)?;
        candidate = crate::comparison::reopen_staged(candidate)?;
        // A note this resolution leaves with no reference and no text goes
        // (the rejection of a note inserted with its reference, the
        // acceptance of one deleted with it, in one call or in two), as Word
        // removes a comment whose anchor goes (W9). A note that keeps its
        // text stays, as a compared version may hold it alone.
        if publication.is_none() {
            let after = candidate
                .package
                .get_part(&candidate.doc_part_name)
                .map(<[u8]>::to_vec)
                .unwrap_or_default();
            for (kind, note) in [
                (
                    crate::StoryKind::Footnote,
                    crate::comparison::NoteKind::Footnote,
                ),
                (
                    crate::StoryKind::Endnote,
                    crate::comparison::NoteKind::Endnote,
                ),
            ] {
                // A compared redline's note custody settles its notes.
                if custody
                    .iter()
                    .any(|(kind, units)| *kind == note && !units.is_empty())
                {
                    continue;
                }
                // Read only when the resolution touched a note or a document
                // holding references: a resolution elsewhere costs nothing.
                let Some(part) = crate::comparison::note_part_name(&candidate, note)? else {
                    continue;
                };
                let local: &[u8] = match kind {
                    crate::StoryKind::Footnote => b"footnoteReference",
                    _ => b"endnoteReference",
                };
                let referenced = source.windows(local.len()).any(|window| window == local);
                if !referenced && note_part_resolved.get(&note) != Some(&true) {
                    continue;
                }
                let (before, now) = (
                    note_reference_ids(&source, kind)?,
                    note_reference_ids(&after, kind)?,
                );
                let notes = candidate
                    .package
                    .get_part(&part)
                    .map(|xml| normal_note_ids(xml, kind))
                    .transpose()?
                    .unwrap_or_default();
                for id in notes.difference(&now) {
                    let emptied = note_holds_nothing(&candidate, kind, *id)
                        && (before.contains(id) || !note_holds_nothing(self, kind, *id));
                    if emptied {
                        match kind {
                            crate::StoryKind::Footnote => candidate.remove_footnote(*id)?,
                            _ => candidate.remove_endnote(*id)?,
                        }
                    }
                }
            }
        }
        if let Some(trace) = publication {
            if let Some(bytes) = candidate.package.get_part(&trace.part_name) {
                trace.validate_source(bytes)?;
                trace.output = Some(bytes.to_vec());
            } else if trace.roots.iter().any(Option::is_some) {
                return Err(Error::Other(
                    "publication part disappeared with retained roots".into(),
                ));
            }
        }
        self.commit_staged_mutation(candidate);
        Ok(resolved)
    }
}

/// The ids of the normal notes of `kind` (no `w:type`: no separator) the
/// notes part `xml` holds.
fn normal_note_ids(xml: &[u8], kind: crate::StoryKind) -> Result<HashSet<i32>> {
    let local: &[u8] = match kind {
        crate::StoryKind::Footnote => b"footnote",
        _ => b"endnote",
    };
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
    let mut ids = HashSet::new();
    loop {
        match reader
            .read_event()
            .map_err(|error| Error::Other(format!("notes: {error}")))?
        {
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == local =>
            {
                let mut id = None;
                let mut typed = false;
                for attribute in element.attributes().flatten() {
                    match attribute.key.local_name().as_ref() {
                        b"id" => {
                            id = oxoffice_core::xml::attribute_text(&attribute)
                                .ok()
                                .and_then(|value| value.trim().parse().ok());
                        }
                        b"type" => typed = true,
                        _ => {}
                    }
                }
                if let (Some(id), false) = (id, typed) {
                    ids.insert(id);
                }
            }
            Event::Eof => return Ok(ids),
            _ => {}
        }
    }
}

/// Whether note `id` of `kind` of `document` holds nothing a reader sees:
/// only paragraphs, with no text, no drawing and no object. A note it cannot
/// read, or one holding a table, counts as holding something.
fn note_holds_nothing(document: &Document, kind: crate::StoryKind, id: i32) -> bool {
    let story = match kind {
        crate::StoryKind::Footnote => document.footnote_story(id),
        _ => document.endnote_story(id),
    };
    let Ok(Some(story)) = story else {
        return false;
    };
    let Ok(items) = document.story_items(&story) else {
        return false;
    };
    items.iter().all(|item| {
        item.kind() == crate::StoryItemKind::Paragraph
            && item
                .text()
                .is_ok_and(|text| text.as_deref().is_none_or(|text| text.trim().is_empty()))
            && item.xml().is_ok_and(|xml| {
                !["<w:drawing", "<w:pict", "<w:object"].iter().any(|shown| {
                    xml.windows(shown.len())
                        .any(|window| window == shown.as_bytes())
                })
            })
    })
}

/// The ids of the notes of `kind` the references of `xml`, a story part,
/// show.
fn note_reference_ids(xml: &[u8], kind: crate::StoryKind) -> Result<HashSet<i32>> {
    let local: &[u8] = match kind {
        crate::StoryKind::Footnote => b"footnoteReference",
        _ => b"endnoteReference",
    };
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
    let mut ids = HashSet::new();
    loop {
        match reader
            .read_event()
            .map_err(|error| Error::Other(format!("note references: {error}")))?
        {
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == local =>
            {
                for attribute in element.attributes().flatten() {
                    if attribute.key.local_name().as_ref() == b"id"
                        && let Ok(id) = oxoffice_core::xml::attribute_text(&attribute)
                            .map_err(|error| Error::Other(error.to_string()))?
                            .trim()
                            .parse()
                    {
                        ids.insert(id);
                    }
                }
            }
            Event::Eof => return Ok(ids),
            _ => {}
        }
    }
}

pub(crate) fn resolve_story_xml(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
) -> Result<(Vec<u8>, usize)> {
    let (output, count, _) = resolve_story_xml_with_leaf_ranges(source, resolution, scope, &[])?;
    Ok((output, count))
}

/// Resolve revision `id` in a main part that holds one direct body
/// paragraph (`Document::body_block_in_frame`), as the main part's route
/// renders a whole main part, with no note custody pair: the part and the
/// number of revision elements resolved. The caller proved with
/// [`body_paragraph_resolves_alone`] that the paragraph resolves alone.
pub(crate) fn resolve_body_paragraph_alone(
    xml: &[u8],
    resolution: Resolution,
    id: i32,
) -> Result<(Vec<u8>, usize)> {
    let tree = XmlTree::parse(xml)?;
    let (output, count, _) =
        render_with_source_ranges(&tree, resolution, RevisionScope::Id(id), Vec::new())?;
    Ok((output, count))
}

/// Whether resolving revision `id` in the one direct body paragraph of the
/// main part `xml` (`Document::body_block_in_frame`) reads and changes that
/// paragraph alone, so that it gives the paragraph the whole main part's
/// route gives it, and nothing else changes:
///
/// - no paragraph mark carries a revision of `id`: removing a mark joins
///   the paragraph with the next one;
/// - it holds no section properties, no comment range mark or reference
///   (a comment whose marks go is removed with them), no footnote or
///   endnote reference and no comparison custody pair (note custody), and
///   no field character, field instruction or simple field (a field may
///   cross into another paragraph, and its carriage is checked across the
///   part).
///
/// The checks read the whole paragraph, revised or not, and the stories it
/// holds (text boxes): they keep the route conservative.
pub(crate) fn body_paragraph_resolves_alone(xml: &[u8], id: i32) -> Result<bool> {
    let tree = XmlTree::parse(xml)?;
    let word_child = |parent: usize, local: &str| {
        tree.elements[parent]
            .children
            .iter()
            .copied()
            .filter(|child| tree.elements[*child].word && tree.elements[*child].local == local)
            .collect::<Vec<_>>()
    };
    let [body] = word_child(tree.root, "body")[..] else {
        return Ok(false);
    };
    let owners = tree.elements[body]
        .children
        .iter()
        .copied()
        .filter(|child| tree.story_owner(*child))
        .collect::<Vec<_>>();
    let [paragraph] = owners[..] else {
        return Ok(false);
    };
    if tree.elements[paragraph].local != "p" {
        return Ok(false);
    }
    let span = tree.elements[paragraph].start..tree.elements[paragraph].end;
    let id = id.to_string();
    for (index, element) in tree.elements.iter().enumerate() {
        if !span.contains(&element.start) {
            continue;
        }
        if element.word
            && matches!(
                element.local.as_str(),
                "sectPr"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "commentReference"
                    | "footnoteReference"
                    | "endnoteReference"
                    | "fldChar"
                    | "instrText"
                    | "fldSimple"
                    | "moveFromRangeStart"
                    | "moveFromRangeEnd"
                    | "moveToRangeStart"
                    | "moveToRangeEnd"
            )
        {
            return Ok(false);
        }
        if element.word
            && element.local == "bookmarkStart"
            && tree
                .word_attribute(index, "name")?
                .is_some_and(|name| name.starts_with("_rdocxCmpNote"))
        {
            return Ok(false);
        }
        // A revision of the paragraph mark: a revision element of `id` in
        // the run properties of the paragraph's properties.
        if is_revision_local(&element.local)
            && tree
                .element_id(index)
                .is_some_and(|value| value.trim() == id)
            && element.parent.is_some_and(|properties| {
                let properties = &tree.elements[properties];
                properties.local == "rPr"
                    && properties
                        .parent
                        .is_some_and(|owner| tree.elements[owner].local == "pPr")
            })
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Transport positively associated whole text leaves through the actual resolver.
/// Indices are local source occurrences. No output correspondence is discovered.
pub(crate) fn resolve_story_xml_with_leaf_ranges(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
    leaves: &[Range<usize>],
) -> Result<ResolvedStoryLeaves> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let mut selected = Vec::with_capacity(leaves.len());
    let mut previous_end = 0;
    for range in leaves {
        if range.start >= range.end || range.end > source.len() || range.start < previous_end {
            return Err(Error::Other(
                "invalid or overlapping comparison leaf ranges".into(),
            ));
        }
        let index = tree
            .elements
            .iter()
            .position(|element| element.start == range.start && element.end == range.end)
            .ok_or_else(|| {
                Error::Other("comparison leaf range is not a whole source element".into())
            })?;
        let element = &tree.elements[index];
        if !element.word
            || !matches!(element.local.as_str(), "t" | "delText")
            || !element.children.is_empty()
            || !element.parent.is_some_and(|parent| {
                tree.elements[parent].word && tree.elements[parent].local == "r"
            })
        {
            return Err(Error::Other(
                "comparison range has no qualified text-leaf owner".into(),
            ));
        }
        selected.push(index);
        previous_end = range.end;
    }
    render_with_source_ranges(&tree, resolution, scope, selected)
}

/// Transport a positively proved complete field publication, using the actual
/// renderer's ordinary-element hooks after descendant and namespace changes.
pub(crate) fn resolve_story_xml_with_publication_roots(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
    publication: i32,
    roots: &[Range<usize>],
) -> Result<ResolvedStoryLeaves> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let selected = publication_root_indices(&tree, resolution, &scope, publication, roots)?;
    render_with_source_ranges(&tree, resolution, scope, selected)
}

/// [`resolve_story_xml_with_publication_roots`] for several publications of
/// one part in one resolution: the ranges of each one's roots, in order.
pub(crate) fn resolve_story_xml_with_publications(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
    publications: &[(i32, Vec<Range<usize>>)],
) -> Result<ResolvedPublications> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let mut selected = Vec::new();
    for (publication, roots) in publications {
        selected.extend(publication_root_indices(
            &tree,
            resolution,
            &scope,
            *publication,
            roots,
        )?);
    }
    let (output, _, mut ranges) = render_with_source_ranges(&tree, resolution, scope, selected)?;
    let mut split = Vec::with_capacity(publications.len());
    for (_, roots) in publications.iter().rev() {
        split.push(ranges.split_off(ranges.len() - roots.len()));
    }
    split.reverse();
    Ok((output, split))
}

fn publication_root_indices(
    tree: &XmlTree<'_>,
    resolution: Resolution,
    scope: &RevisionScope<'_>,
    publication: i32,
    roots: &[Range<usize>],
) -> Result<Vec<usize>> {
    let source = tree.source;
    let mut selected = Vec::with_capacity(roots.len());
    let mut previous = 0usize;
    let mut parent = None;
    for range in roots {
        if range.start >= range.end || range.end > source.len() || range.start < previous {
            return Err(Error::Other(
                "invalid or overlapping publication roots".into(),
            ));
        }
        let index = tree
            .elements
            .iter()
            .position(|element| element.start == range.start && element.end == range.end)
            .ok_or_else(|| {
                Error::Other("publication root is not a complete actual element".into())
            })?;
        let element = &tree.elements[index];
        if !element.word
            || !matches!(
                element.local.as_str(),
                "r" | "sdt"
                    | "customXml"
                    | "smartTag"
                    | "dir"
                    | "bdo"
                    | "proofErr"
                    | "permStart"
                    | "permEnd"
                    | "bookmarkStart"
                    | "bookmarkEnd"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "moveFromRangeStart"
                    | "moveFromRangeEnd"
                    | "moveToRangeStart"
                    | "moveToRangeEnd"
                    | "customXmlInsRangeStart"
                    | "customXmlInsRangeEnd"
                    | "customXmlDelRangeStart"
                    | "customXmlDelRangeEnd"
                    | "customXmlMoveFromRangeStart"
                    | "customXmlMoveFromRangeEnd"
                    | "customXmlMoveToRangeStart"
                    | "customXmlMoveToRangeEnd"
            )
        {
            return Err(Error::Other(
                "publication root has no qualified ordinary run-content owner".into(),
            ));
        }
        let actual_parent = element
            .parent
            .ok_or_else(|| Error::Other("publication root lacks a revision owner".into()))?;
        if parent.is_some_and(|parent| parent != actual_parent) {
            return Err(Error::Other(
                "publication roots cross actual revision owners".into(),
            ));
        }
        let metadata = tree.elements[actual_parent]
            .revision
            .as_ref()
            .ok_or_else(|| Error::Other("publication parent is not a modeled revision".into()))?;
        if metadata.id != publication
            || !scope.matches(metadata)
            || !keeps_content(resolution, metadata.kind)
            || !matches!(
                metadata.kind,
                RevisionKind::Insertion | RevisionKind::Deletion
            )
        {
            return Err(Error::Other(
                "publication root belongs to another or discarded revision".into(),
            ));
        }
        parent = Some(actual_parent);
        selected.push(index);
        previous = range.end;
    }
    let parent =
        parent.ok_or_else(|| Error::Other("field publication has no actual roots".into()))?;
    if selected != tree.elements[parent].children {
        return Err(Error::Other(
            "publication root coverage omits or duplicates an actual member".into(),
        ));
    }
    let trivia = |bytes: &[u8]| {
        bytes
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    };
    let mut cursor = tree.elements[parent].open_end;
    for index in &selected {
        let element = &tree.elements[*index];
        if !trivia(&source[cursor..element.start]) {
            return Err(Error::Other(
                "publication root gaps contain independent source".into(),
            ));
        }
        cursor = element.end;
    }
    if !trivia(&source[cursor..tree.elements[parent].close_start]) {
        return Err(Error::Other(
            "publication has independent trailing source".into(),
        ));
    }
    fn marker(tree: &XmlTree<'_>, index: usize) -> Result<String> {
        let element = &tree.elements[index];
        let scope = tree
            .source_scope(index)
            .into_iter()
            .collect::<HashMap<_, _>>();
        let mut reader = Reader::from_reader(&tree.source[element.start..element.end]);
        let (Event::Start(root) | Event::Empty(root)) = reader.read_event().map_err(xml_error)?
        else {
            return Err(Error::Other("field marker is missing".into()));
        };
        let mut kind = None;
        for attribute in root.attributes() {
            let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
            let key = std::str::from_utf8(attribute.key.as_ref())
                .map_err(|error| Error::Other(error.to_string()))?;
            if let Some((prefix, local)) = key.split_once(':')
                && scope.get(prefix).is_some_and(|uri| uri == WORD_NS)
                && local == "fldCharType"
            {
                if kind.is_some() {
                    return Err(Error::Other("duplicate qualified field marker kind".into()));
                }
                kind = Some(
                    attribute
                        .decoded_and_normalized_value(XmlVersion::Implicit1_0, root.decoder())
                        .map_err(xml_error)?
                        .into_owned(),
                );
            }
        }
        kind.ok_or_else(|| Error::Other("field marker lacks a qualified kind".into()))
    }
    fn edge(tree: &XmlTree<'_>, run: usize, marker: usize, begin: bool) -> bool {
        let element = &tree.elements[run];
        let properties = element
            .children
            .iter()
            .filter(|index| tree.elements[**index].word && tree.elements[**index].local == "rPr")
            .copied()
            .collect::<Vec<_>>();
        if properties.len() > 1
            || properties
                .first()
                .is_some_and(|property| element.children.first() != Some(property))
        {
            return false;
        }
        let material = &element.children[usize::from(!properties.is_empty())..];
        if (begin && material.first() != Some(&marker))
            || (!begin && material.last() != Some(&marker))
        {
            return false;
        }
        let boundary = if begin {
            properties
                .first()
                .map_or(element.open_end, |index| tree.elements[*index].end)
                ..tree.elements[marker].start
        } else {
            tree.elements[marker].end..element.close_start
        };
        tree.source[boundary]
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    }
    let mut depth = 0usize;
    let mut separate = false;
    for (slot, run) in selected.iter().copied().enumerate() {
        if tree.elements[run].local != "r" {
            continue;
        }
        for child in tree.elements[run].children.iter().copied() {
            if !tree.elements[child].word || tree.elements[child].local != "fldChar" {
                continue;
            }
            match marker(tree, child)?.as_str() {
                "begin" => {
                    if depth == 0 && (slot != 0 || !edge(tree, run, child, true)) {
                        return Err(Error::Other(
                            "publication begins with a shared or partial field run".into(),
                        ));
                    }
                    depth = depth
                        .checked_add(1)
                        .ok_or_else(|| Error::Other("publication field depth overflow".into()))?;
                }
                "separate" if depth == 1 => {
                    if separate {
                        return Err(Error::Other(
                            "publication has an ambiguous separate run".into(),
                        ));
                    }
                    separate = true;
                }
                "separate" if depth > 1 => {}
                "end" if depth > 0 => {
                    if depth == 1 && (slot + 1 != selected.len() || !edge(tree, run, child, false))
                    {
                        return Err(Error::Other(
                            "publication ends with a shared or partial field run".into(),
                        ));
                    }
                    depth -= 1;
                }
                _ => {
                    return Err(Error::Other(
                        "publication field markers are unbalanced".into(),
                    ));
                }
            }
        }
    }
    if depth != 0 || !separate {
        return Err(Error::Other(
            "publication lacks one complete actual complex field".into(),
        ));
    }
    Ok(selected)
}

fn render_with_source_ranges(
    tree: &XmlTree<'_>,
    resolution: Resolution,
    scope: RevisionScope<'_>,
    selected: Vec<usize>,
) -> Result<ResolvedStoryLeaves> {
    let mut state = RenderState {
        resolution,
        scope,
        resolved: HashSet::new(),
        discarded: false,
        leaf_ranges: vec![None; selected.len()],
        leaf_elements: selected,
        leaf_updates: Vec::new(),
        retiring_simple_fields: HashSet::new(),
        custody_pairs: Vec::new(),
        absorbed: HashSet::new(),
        move_parts: HashSet::new(),
        move_marks: HashSet::new(),
        going_comments: HashSet::new(),
        going_with_groups: Default::default(),
    };
    (state.move_parts, state.move_marks) = tree.selected_moves(&state.scope)?;
    state.going_comments = tree.going_comments(&state, &[]);
    state.retiring_simple_fields = tree.carried_simple_field_retirements(&state)?;
    let mut output = Vec::with_capacity(tree.source.len());
    output.extend_from_slice(&tree.source[..tree.elements[tree.root].start]);
    let root = tree.render(tree.root, &mut state, false)?;
    state.shift_leaves(0, output.len());
    output.extend_from_slice(&root);
    output.extend_from_slice(&tree.source[tree.elements[tree.root].end..]);
    Ok((output, state.resolved.len(), state.leaf_ranges))
}

pub(crate) fn modeled_revision_count(source: &[u8]) -> Result<usize> {
    Ok(modeled_revision_spans(source)?.len())
}

/// The modeled revision elements of one part in document order: the byte
/// range of each element and its `w:id`. These are the elements that
/// [`modeled_revision_count`] counts.
pub(crate) fn modeled_revision_spans(source: &[u8]) -> Result<Vec<(Range<usize>, i32)>> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    Ok(tree
        .elements
        .iter()
        .filter_map(|element| {
            let revision = element.revision.as_ref()?;
            // A grid change with an id alone, which Google Docs writes in
            // every table, records no one's change: comparison leaves it as
            // it leaves any other markup.
            (revision.kind != RevisionKind::TableGridChange || !revision.author.is_empty())
                .then_some((element.start..element.end, revision.id))
        })
        .collect())
}

/// List the modeled revisions of one story part in document order.
///
/// These are the elements that resolving the part counts. Each one belongs to
/// the innermost span in `owners` that holds its start tag.
pub(crate) fn story_part_revisions(
    part_name: &str,
    source: &[u8],
    owners: &[(Range<usize>, StoryId)],
) -> Result<Vec<StoryRevision>> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let facts = tree.snapshot_facts();
    tree.elements
        .iter()
        .enumerate()
        .filter_map(|(index, element)| Some((index, element.start, element.revision.as_ref()?)))
        .map(|(index, start, metadata)| {
            let (_, story) = owners
                .iter()
                .filter(|(span, _)| span.contains(&start))
                .max_by_key(|(span, _)| span.start)
                .ok_or_else(|| {
                    Error::Other(format!(
                        "tracked revision at byte {start} of {part_name} has no story owner"
                    ))
                })?;
            Ok(StoryRevision {
                story: story.clone(),
                id: metadata.id,
                author: metadata.author.clone(),
                timestamp: metadata.timestamp.clone(),
                kind: metadata.kind,
                text: tree.snapshot_text(index, &facts)?,
            })
        })
        .collect()
}

fn date_scope(start: &str, end: &str) -> Result<RevisionScope<'static>> {
    let start = Instant::parse(start)?;
    let end = Instant::parse(end)?;
    if start > end {
        return Err(Error::Other(
            "revision date range starts after it ends".to_owned(),
        ));
    }
    Ok(RevisionScope::DateRange { start, end })
}

pub(crate) fn validate_revision_timestamp(value: &str) -> Result<()> {
    Instant::parse(value).map(|_| ())
}

impl RevisionScope<'_> {
    pub(crate) fn matches(&self, metadata: &RevisionMetadata) -> bool {
        match self {
            Self::All => true,
            Self::Author(author) => metadata.author == *author,
            Self::Id(id) => metadata.id == *id,
            Self::Ids(ids) => ids.contains(&metadata.id),
            Self::DateRange { start, end } => metadata
                .timestamp
                .as_deref()
                .and_then(|value| Instant::parse(value).ok())
                .is_some_and(|instant| *start <= instant && instant <= *end),
        }
    }
}

/// Track actual paragraph-content owners without moving a simple field or
/// hyperlink into the narrower run-revision grammar. The adaptor supplies only
/// the caller's paragraph root and canonical writer binding, not a new resolver root.
///
/// `published` holds the byte ranges in `source` of paragraph children the
/// caller already wrapped, each a whole field in a wrapper of its own, a
/// child of the paragraph or of a hyperlink in it: they are written as they
/// are, and the markers next to them stay in the wrappers of their other
/// neighbours.
pub(crate) fn tracked_paragraph_children(
    source: &str,
    deleted: bool,
    inside_hyperlink: bool,
    published: &[Range<usize>],
    wrap: &mut impl FnMut(&str) -> Result<String>,
) -> Result<String> {
    struct Frame {
        owner: usize,
        next: usize,
        cursor: usize,
        groups: Vec<(String, bool)>,
        hyperlink: bool,
        output_start: usize,
    }
    fn flush(
        groups: &mut Vec<(String, bool)>,
        output: &mut String,
        wrap: &mut impl FnMut(&str) -> Result<String>,
    ) -> Result<()> {
        if groups.len() > 1
            && let Some((markers, false)) = groups.pop_if(|(_, content)| !*content)
            && let Some((group, _)) = groups.last_mut()
        {
            group.push_str(&markers);
        }
        for (group, _) in groups.drain(..) {
            output.push_str(&wrap(&group)?);
        }
        Ok(())
    }
    let opening = format!("<w:document xmlns:w=\"{WORD_NS}\"><w:body>");
    let input = format!("{opening}{source}</w:body></w:document>");
    let tree = XmlTree::parse(input.as_bytes())?;
    let body = tree.direct_word_child(tree.root, "body")?;
    let [paragraph] = tree.elements[body].children.as_slice() else {
        return Err(Error::Other(
            "whole-paragraph publication needs one actual paragraph".into(),
        ));
    };
    if !tree.elements[*paragraph].word || tree.elements[*paragraph].local != "p" {
        return Err(Error::Other(
            "whole-paragraph publication root is not Word p".into(),
        ));
    }
    let publication_frames = tree.paragraph_publication_frames(body);
    // Source-only paragraph grammar. This does not promote preserved lower
    // hyperlink/control payloads into typed Field or borrowed revision owners.
    let mut inline_source = vec![false; tree.elements.len()];
    let mut hyperlink_source = vec![false; tree.elements.len()];
    for (index, element) in tree.elements.iter().enumerate() {
        inline_source[index] = index == *paragraph
            || element.word
                && element.parent.is_some_and(|parent| {
                    inline_source[parent]
                        && match tree.elements[parent].local.as_str() {
                            "p" | "fldSimple" | "hyperlink" | "sdtContent" => matches!(
                                element.local.as_str(),
                                "r" | "fldSimple" | "hyperlink" | "sdt"
                            ),
                            "sdt" => element.local == "sdtContent",
                            _ => false,
                        }
                });
        hyperlink_source[index] = inline_source[index]
            && (element.local == "hyperlink"
                || element
                    .parent
                    .is_some_and(|parent| hyperlink_source[parent]));
    }
    let mut frames = vec![Frame {
        owner: *paragraph,
        next: 0,
        cursor: tree.elements[*paragraph].open_end,
        groups: Vec::new(),
        hyperlink: inside_hyperlink,
        output_start: 0,
    }];
    let mut output = String::new();
    let mut published_seen = 0;
    while let Some(frame) = frames.last_mut() {
        let owner = &tree.elements[frame.owner];
        let Some(child_index) = owner.children.get(frame.next).copied() else {
            if frame.cursor < owner.close_start {
                frame
                    .groups
                    .push((input[frame.cursor..owner.close_start].to_owned(), false));
            }
            flush(&mut frame.groups, &mut output, wrap)?;
            if frame.owner != *paragraph {
                if owner.local == "hyperlink" && output.len() == frame.output_start {
                    return Err(Error::Other(
                        "comparison cannot track a whole paragraph's empty hyperlink".into(),
                    ));
                }
                output.push_str(&input[owner.close_start..owner.end]);
            }
            frames.pop();
            continue;
        };
        frame.next += 1;
        let child = &tree.elements[child_index];
        if frame.cursor < child.start {
            frame
                .groups
                .push((input[frame.cursor..child.start].to_owned(), false));
        }
        frame.cursor = child.end;
        if (frame.owner == *paragraph || owner.word && owner.local == "hyperlink")
            && published.contains(&(child.start - opening.len()..child.end - opening.len()))
        {
            flush(&mut frame.groups, &mut output, wrap)?;
            output.push_str(&input[child.start..child.end]);
            published_seen += 1;
            continue;
        }
        if publication_frames[child_index] {
            if child.local == "hyperlink" && frame.hyperlink {
                return Err(Error::Other(
                    "comparison cannot track nested hyperlinks in a whole paragraph".into(),
                ));
            }
            flush(&mut frame.groups, &mut output, wrap)?;
            if child.empty {
                if child.local == "hyperlink" {
                    return Err(Error::Other(
                        "comparison cannot track a whole paragraph's empty hyperlink".into(),
                    ));
                }
                output.push_str(&input[child.start..child.end]);
                continue;
            }
            output.push_str(&input[child.start..child.open_end]);
            let mut next = 0;
            let mut cursor = child.open_end;
            if child.local == "fldSimple" {
                let data = child
                    .children
                    .iter()
                    .copied()
                    .filter(|index| {
                        tree.elements[*index].word && tree.elements[*index].local == "fldData"
                    })
                    .collect::<Vec<_>>();
                if data.len() > 1
                    || data
                        .first()
                        .is_some_and(|index| child.children.first() != Some(index))
                {
                    return Err(Error::Other(
                        "whole-field source has ambiguous or late fldData".into(),
                    ));
                }
                if let Some(data) = data.first() {
                    cursor = tree.elements[*data].end;
                    output.push_str(&input[child.open_end..cursor]);
                    next = 1;
                }
            }
            let hyperlink = frame.hyperlink || child.local == "hyperlink";
            let output_start = output.len();
            frames.push(Frame {
                owner: child_index,
                next,
                cursor,
                groups: Vec::new(),
                hyperlink,
                output_start,
            });
            continue;
        }
        let end = tree
            .elements
            .partition_point(|element| element.start < child.end);
        let mut renames = Vec::new();
        for index in child_index..end {
            let element = &tree.elements[index];
            if inline_source[index]
                && element.local == "hyperlink"
                && (frame.hyperlink
                    || element
                        .parent
                        .is_some_and(|parent| hyperlink_source[parent]))
            {
                return Err(Error::Other(
                    "comparison cannot track nested hyperlinks in a whole paragraph".into(),
                ));
            }
            if deleted
                && element.word
                && matches!(element.local.as_str(), "t" | "instrText")
                && element.parent.is_some_and(|parent| {
                    inline_source[parent]
                        && tree.elements[parent].modeled
                        && tree.elements[parent].word
                        && tree.elements[parent].local == "r"
                })
            {
                renames.push(index);
            }
        }
        let mut raw = input[child.start..child.end].to_owned();
        for index in renames.into_iter().rev() {
            let leaf = &tree.elements[index];
            let local = if leaf.local == "t" {
                "delText"
            } else {
                "delInstrText"
            };
            let mut renamed =
                rename_element(&tree.source[leaf.start..leaf.open_end], &leaf.name, local);
            if !leaf.empty {
                renamed.extend_from_slice(&tree.source[leaf.open_end..leaf.close_start]);
                renamed.extend_from_slice(&rename_element(
                    &tree.source[leaf.close_start..leaf.end],
                    &leaf.name,
                    local,
                ));
            }
            raw.replace_range(
                leaf.start - child.start..leaf.end - child.start,
                std::str::from_utf8(&renamed).map_err(|error| Error::Other(error.to_string()))?,
            );
        }
        let mut destination = tree.source_scope(frame.owner);
        destination.retain(|(prefix, _)| prefix != "w");
        destination.push(("w".to_owned(), WORD_NS.to_owned()));
        let declarations = tree.relocation_namespaces(child_index, &destination);
        // Descendant edits leave this atomic owner's opening unchanged. Close
        // its namespace scope on that tag before appending the edited remainder.
        let opening_len = child.open_end - child.start;
        let mut closed = inject_namespace_declarations(
            &raw.as_bytes()[..opening_len],
            &child.namespace_declarations,
            &declarations,
        );
        closed.extend_from_slice(&raw.as_bytes()[opening_len..]);
        raw = String::from_utf8(closed).map_err(|error| Error::Other(error.to_string()))?;
        let marker = child.word
            && matches!(
                child.local.as_str(),
                "bookmarkStart"
                    | "bookmarkEnd"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "proofErr"
            );
        if let Some((group, content)) = frame.groups.last_mut()
            && !*content
        {
            group.push_str(&raw);
            *content = !marker;
        } else {
            frame.groups.push((raw, !marker));
        }
    }
    if published_seen != published.len() {
        return Err(Error::Other(
            "a published whole-paragraph field is not a child of its paragraph".into(),
        ));
    }
    Ok(output)
}

#[derive(Default)]
struct CarriedField {
    markers: [Option<usize>; 3],
    edge_runs: [usize; 2],
    parent: Option<usize>,
    domain: usize,
    domain_end: usize,
    simple_fields: Vec<usize>,
    valid: bool,
}

type CarriedFieldSources = (Vec<CarriedField>, Vec<(usize, Option<usize>)>);

/// The coarse source events used to grow a comparison's paragraph range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FieldEvent {
    Begin,
    End,
    Owner,
}

pub(crate) fn paragraph_field_events(paragraph: &CT_P) -> Result<Vec<FieldEvent>> {
    let mut source = format!("<w:document xmlns:w=\"{WORD_NS}\"><w:body>").into_bytes();
    paragraph.to_xml(&mut quick_xml::Writer::new(&mut source))?;
    source.extend_from_slice(b"</w:body></w:document>");
    let tree = XmlTree::parse(&source)?;
    let body = tree.direct_word_child(tree.root, "body")?;
    let paragraph = tree.direct_word_child(body, "p")?;
    Ok(tree.paragraph_field_events(paragraph))
}

/// The actual paragraph source must establish carriage before its publisher may
/// leave simple/hyperlink shells outside the selected run wrappers.
pub(crate) fn validate_carried_paragraph_fields(paragraphs: &[&CT_P]) -> Result<()> {
    let mut source = format!("<w:document xmlns:w=\"{WORD_NS}\"><w:body>").into_bytes();
    for paragraph in paragraphs {
        paragraph.to_xml(&mut quick_xml::Writer::new(&mut source))?;
    }
    source.extend_from_slice(b"</w:body></w:document>");
    let tree = XmlTree::parse(&source)?;
    let body = tree.direct_word_child(tree.root, "body")?;
    let publication_frames = tree.paragraph_publication_frames(body);
    let (fields, owners) = tree.carried_field_sources()?;
    for (index, owner) in owners {
        if publication_frames[index]
            && owner.is_none_or(|index| {
                !fields[index].valid || fields[index].markers.iter().any(Option::is_none)
            })
        {
            return Err(Error::Other(
                "whole-paragraph field owner lacks a qualified complete source carrier".into(),
            ));
        }
    }
    Ok(())
}

enum SnapshotFieldTransition {
    Keep,
    Pop(Option<usize>),
    Push(SnapshotField),
}

fn snapshot_field_transition_from(
    current: Option<SnapshotField>,
    head: Option<usize>,
    node: SnapshotNode,
    marker: &str,
) -> SnapshotFieldTransition {
    match marker {
        "begin" => SnapshotFieldTransition::Push(SnapshotField {
            previous: head,
            domain: node.domain,
            end: node.domain_end,
            instructions: current.map_or(0, |field| field.instructions) + 1,
            result: false,
        }),
        "separate" => match current {
            Some(field) if field.domain == node.domain && !field.result => {
                SnapshotFieldTransition::Push(SnapshotField {
                    result: true,
                    instructions: field.instructions - 1,
                    ..field
                })
            }
            _ => SnapshotFieldTransition::Keep,
        },
        "end" => match current {
            Some(field) if field.domain == node.domain => {
                SnapshotFieldTransition::Pop(field.previous)
            }
            _ => SnapshotFieldTransition::Keep,
        },
        _ => SnapshotFieldTransition::Keep,
    }
}

impl<'a> XmlTree<'a> {
    // Physical roots come from the same admitted story inventory as discovery.
    // Fold ordinary modeled ancestry once. Only a positively admitted child
    // story may restart that ancestry across a drawing's opaque envelope.
    pub(crate) fn admitted_story_elements(&self, root_kind: crate::StoryKind) -> Result<Vec<bool>> {
        let roots = crate::document::scan_story_owners_with_special(self.source, root_kind, true)?
            .into_iter()
            .map(|owner| (owner.full.start, owner.full.end))
            .collect::<HashSet<_>>();
        let mut admitted = Vec::with_capacity(self.elements.len());
        for element in &self.elements {
            let actual_root = roots.contains(&(element.start, element.end));
            let parent_admitted = element.parent.is_some_and(|parent| admitted[parent]);
            // Each copy of a box an admitted run holds (an alternate
            // content's fallback beside its choice) is the same story.
            let box_copy = element.word
                && element.local == "txbxContent"
                && std::iter::successors(element.parent, |&parent| self.elements[parent].parent)
                    .find(|&ancestor| {
                        self.elements[ancestor].word && self.elements[ancestor].local == "r"
                    })
                    .is_some_and(|run| admitted[run]);
            admitted.push(
                element.word && element.modeled && (actual_root || parent_admitted || box_copy),
            );
        }
        Ok(admitted)
    }

    // This removes metadata only. It neither promotes invalid/special note
    // owners to normal nor changes the inherited generic textbox parser policy.
    pub(crate) fn qualify_note_revisions(&mut self) -> Result<()> {
        let root = &self.elements[self.root];
        if !root.word || root.local != "footnotes" {
            return Ok(());
        }
        let admitted = self.admitted_story_elements(crate::StoryKind::Footnote)?;
        for (element, admitted) in self.elements.iter_mut().zip(&admitted) {
            if !admitted {
                element.revision = None;
            }
        }
        self.note_admission = Some(admitted);
        Ok(())
    }

    // The revision parser models structural containers, while scalar run
    // content remains raw. Only recognized scalar leaves of an admitted run
    // share its semantic authority. Opaque ancestors do not transmit it.
    fn semantic_element(&self, index: usize) -> bool {
        self.note_admission.as_ref().is_none_or(|admitted| {
            let element = &self.elements[index];
            admitted[index]
                || element.word
                    && element.children.is_empty()
                    && matches!(
                        element.local.as_str(),
                        "t" | "delText" | "instrText" | "delInstrText"
                    )
                    && element.parent.is_some_and(|parent| {
                        admitted[parent]
                            && self.elements[parent].word
                            && self.elements[parent].local == "r"
                    })
        })
    }

    /// Build source context once for the whole snapshot batch. Persistent
    /// scalar field heads share prefixes without copying stacks or source text.
    fn snapshot_facts(&self) -> SnapshotFacts {
        let (stories, ends) = self.paragraph_source_domains();
        let mut facts = SnapshotFacts {
            nodes: Vec::with_capacity(self.elements.len()),
            fields: Vec::new(),
        };
        for (index, element) in self.elements.iter().enumerate() {
            let parent = element.parent.map(|parent| facts.nodes[parent]);
            let story = stories[index].unwrap_or(index);
            let mut node = SnapshotNode {
                story,
                domain: parent.map_or(story, |parent| parent.domain),
                domain_end: parent.map_or(element.end, |parent| parent.domain_end),
                canonical_w: parent.is_some_and(|parent| parent.canonical_w),
                control_parent: element.parent.and_then(|parent| {
                    if matches!(self.elements[parent].local.as_str(), "sdt" | "sdtContent") {
                        facts.nodes[parent].control_parent
                    } else {
                        Some(parent)
                    }
                }),
                admitted: false,
                wrappers: true,
                hidden: parent.is_some_and(|parent| parent.hidden),
                row_removed: element.word
                    && element.local == "tr"
                    && self.snapshot_row_removed(index),
                seed: None,
            };
            for (prefix, uri) in &element.namespace_declarations {
                if prefix == "w" {
                    node.canonical_w = uri == WORD_NS;
                }
            }
            if element.word && element.local == "p" {
                node.domain = story;
                node.domain_end = ends.get(&story).copied().unwrap_or(element.end);
            } else if element.word
                && matches!(
                    element.local.as_str(),
                    "fldSimple" | "hyperlink" | "sdtContent"
                )
            {
                node.domain = index;
                node.domain_end = element.end;
            }
            node.hidden |= node.row_removed
                || element.revision.as_ref().is_some_and(|metadata| {
                    matches!(
                        metadata.kind,
                        RevisionKind::Deletion | RevisionKind::MoveFrom
                    )
                });
            // Story roots may independently model textbox contents. An outer
            // owner's traversal still cannot cross the opaque drawing path.
            if element.word
                && element.modeled
                && matches!(
                    element.local.as_str(),
                    "body" | "hdr" | "ftr" | "comment" | "footnote" | "endnote" | "txbxContent"
                )
            {
                node.admitted = true;
            } else if let Some(parent) = element.parent
                && facts.nodes[parent].admitted
                && let Some(wrappers) = self.snapshot_child(parent, index, &facts, node.canonical_w)
            {
                node.admitted = true;
                node.wrappers = wrappers;
            }
            facts.nodes.push(node);
        }
        let mut heads = HashMap::<usize, Option<usize>>::new();
        let mut undo = Vec::<(usize, Option<usize>)>::new();
        let mut branches = Vec::<(usize, usize)>::new();
        for (index, element) in self.elements.iter().enumerate() {
            while branches
                .last()
                .is_some_and(|(end, _)| *end <= element.start)
            {
                let (_, checkpoint) = branches.pop().expect("branch exists");
                while undo.len() > checkpoint {
                    let (story, previous) = undo.pop().expect("undo exists");
                    heads.insert(story, previous);
                }
            }
            let node = facts.nodes[index];
            if !node.admitted {
                continue;
            }
            let mut head = heads.get(&node.story).copied().flatten();
            while let Some(active) = head {
                if facts.fields[active].end > element.start {
                    break;
                }
                head = facts.fields[active].previous;
            }
            let previous = heads.get(&node.story).copied().flatten();
            if head != previous {
                if !branches.is_empty() {
                    undo.push((node.story, previous));
                }
                heads.insert(node.story, head);
            }
            facts.nodes[index].seed = head;
            if element.revision.as_ref().is_some_and(|metadata| {
                matches!(
                    metadata.kind,
                    RevisionKind::Deletion | RevisionKind::MoveFrom
                )
            }) {
                branches.push((element.end, undo.len()));
            }
            if let Some(marker) = element.snapshot_field_marker.as_deref() {
                let next = snapshot_field_transition_from(
                    head.map(|index| facts.fields[index]),
                    head,
                    node,
                    marker,
                );
                let next = match next {
                    SnapshotFieldTransition::Keep => head,
                    SnapshotFieldTransition::Pop(previous) => previous,
                    SnapshotFieldTransition::Push(field) => {
                        let index = facts.fields.len();
                        facts.fields.push(field);
                        Some(index)
                    }
                };
                if next != head {
                    if !branches.is_empty() {
                        undo.push((node.story, head));
                    }
                    heads.insert(node.story, next);
                }
            }
        }
        facts
    }

    /// The same concrete child grammar drives context and owner projection.
    fn snapshot_child(
        &self,
        parent: usize,
        child: usize,
        facts: &SnapshotFacts,
        canonical_w: bool,
    ) -> Option<bool> {
        let element = &self.elements[parent];
        let next = &self.elements[child];
        if !next.word {
            return None;
        }
        let local = next.local.as_str();
        let wrappers = facts.nodes[parent].wrappers;
        let role = if element.local == "sdtContent" {
            facts.nodes[parent]
                .control_parent
                .map(|index| self.elements[index].local.as_str())
                .unwrap_or("")
        } else {
            element.local.as_str()
        };
        if element.local == "sdtContent"
            && matches!(
                role,
                "p" | "hyperlink"
                    | "ins"
                    | "del"
                    | "moveFrom"
                    | "moveTo"
                    | "smartTag"
                    | "customXml"
                    | "fldSimple"
            )
        {
            return matches!(local, "r" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo")
                .then_some(false);
        }
        let admitted = match role {
            "tbl" => matches!(local, "tr" | "sdt"),
            "tr" => matches!(local, "tc" | "sdt"),
            "body" | "hdr" | "ftr" | "comment" | "footnote" | "endnote" | "txbxContent" | "tc" => {
                matches!(local, "p" | "tbl" | "sdt")
            }
            "sdt" => local == "sdtContent",
            "p" | "smartTag" | "customXml" | "fldSimple" => {
                matches!(
                    local,
                    "r" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
                ) || wrappers
                    && canonical_w
                    && !next.empty
                    && matches!(local, "smartTag" | "customXml" | "fldSimple")
            }
            "hyperlink" | "ins" | "del" | "moveFrom" | "moveTo" => matches!(
                local,
                "r" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
            ),
            // A phonetic guide in its run, as Word writes it: its base text
            // is the run's, its phonetic line (`w:rt`) is not.
            "r" => matches!(
                local,
                "t" | "delText" | "tab" | "br" | "cr" | "fldChar" | "ruby"
            ),
            "ruby" => local == "rubyBase",
            "rubyBase" => local == "r",
            _ => false,
        };
        admitted.then_some(if matches!(local, "p" | "tc" | "tbl") {
            true
        } else {
            wrappers
                && !matches!(
                    local,
                    "sdt" | "sdtContent" | "hyperlink" | "ins" | "del" | "moveFrom" | "moveTo"
                )
        })
    }

    fn snapshot_text(&self, revision: usize, facts: &SnapshotFacts) -> Result<String> {
        let kind = self.elements[revision]
            .revision
            .as_ref()
            .expect("revision index")
            .kind;
        let current = matches!(
            kind,
            RevisionKind::RunPropertyChange
                | RevisionKind::ParagraphPropertyChange
                | RevisionKind::TablePropertyChange
        );
        if !matches!(
            kind,
            RevisionKind::Insertion
                | RevisionKind::Deletion
                | RevisionKind::MoveFrom
                | RevisionKind::MoveTo
                | RevisionKind::RunPropertyChange
                | RevisionKind::ParagraphPropertyChange
                | RevisionKind::TablePropertyChange
        ) {
            return Ok(String::new());
        }
        let owner = if current {
            let expected = match kind {
                RevisionKind::RunPropertyChange => ("rPr", "r"),
                RevisionKind::ParagraphPropertyChange => ("pPr", "p"),
                RevisionKind::TablePropertyChange => ("tblPr", "tbl"),
                _ => unreachable!("property kind"),
            };
            let Some(properties) = self.elements[revision].parent else {
                return Ok(String::new());
            };
            let Some(owner) = self.elements[properties].parent else {
                return Ok(String::new());
            };
            if !self.elements[properties].word
                || self.elements[properties].local != expected.0
                || !self.elements[owner].word
                || self.elements[owner].local != expected.1
            {
                return Ok(String::new());
            }
            owner
        } else {
            revision
        };
        if !facts.nodes[owner].admitted || current && facts.nodes[owner].hidden {
            return Ok(String::new());
        }
        let table = self.elements[owner].local == "tbl";
        let mut output = String::new();
        let mut pending = vec![(owner, false, 0usize)];
        let mut heads = HashMap::<usize, Option<usize>>::new();
        let mut local_fields = Vec::<SnapshotField>::new();
        let base = facts.fields.len();
        while let Some((index, exiting, table_depth)) = pending.pop() {
            let element = &self.elements[index];
            let node = facts.nodes[index];
            if exiting {
                if table && element.local == "p" {
                    output.push('\t');
                } else if table && element.local == "tr" && table_depth == 1 {
                    output.push('\n');
                }
                continue;
            }
            if current
                && (node.row_removed
                    || index != owner
                        && element.revision.as_ref().is_some_and(|metadata| {
                            matches!(
                                metadata.kind,
                                RevisionKind::Deletion | RevisionKind::MoveFrom
                            )
                        }))
            {
                continue;
            }
            let head = heads.entry(node.story).or_insert(node.seed);
            while let Some(active) = *head {
                let field = if active < base {
                    facts.fields[active]
                } else {
                    local_fields[active - base]
                };
                if field.end > element.start {
                    break;
                }
                *head = field.previous;
            }
            if let Some(marker) = element.snapshot_field_marker.as_deref() {
                let current = head.map(|active| {
                    if active < base {
                        facts.fields[active]
                    } else {
                        local_fields[active - base]
                    }
                });
                let transition = snapshot_field_transition_from(current, *head, node, marker);
                match transition {
                    SnapshotFieldTransition::Keep => {}
                    SnapshotFieldTransition::Pop(previous) => *head = previous,
                    SnapshotFieldTransition::Push(field) => {
                        *head = Some(base + local_fields.len());
                        local_fields.push(field);
                    }
                }
                continue;
            }
            if matches!(
                element.local.as_str(),
                "t" | "delText" | "tab" | "ptab" | "noBreakHyphen" | "br" | "cr"
            ) {
                let visible = head.is_none_or(|active| {
                    (if active < base {
                        facts.fields[active]
                    } else {
                        local_fields[active - base]
                    })
                    .instructions
                        == 0
                });
                if visible {
                    match element.local.as_str() {
                        "tab" | "ptab" => output.push('\t'),
                        "noBreakHyphen" => output.push('-'),
                        "br" | "cr" => output.push('\n'),
                        _ => output.push_str(&element.snapshot_scalar),
                    }
                }
                continue;
            }
            let depth = table_depth + usize::from(element.local == "tbl");
            pending.push((index, true, depth));
            for child in element.children.iter().rev().copied() {
                if self
                    .snapshot_child(index, child, facts, facts.nodes[child].canonical_w)
                    .is_some()
                {
                    pending.push((child, false, depth));
                }
            }
        }
        Ok(output)
    }

    fn snapshot_row_removed(&self, row: usize) -> bool {
        self.elements[row]
            .children
            .iter()
            .copied()
            .filter(|child| self.elements[*child].word && self.elements[*child].local == "trPr")
            .any(|properties| {
                self.elements[properties].children.iter().any(|child| {
                    self.elements[*child]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| {
                            matches!(
                                metadata.kind,
                                RevisionKind::Deletion | RevisionKind::MoveFrom
                            )
                        })
                })
            })
    }

    /// Exactly the shells left outside run revisions by paragraph publication.
    /// Every other child, including an SDT or opaque drawing, stays atomic.
    fn paragraph_publication_frames(&self, body: usize) -> Vec<bool> {
        let mut frames = vec![false; self.elements.len()];
        for (index, element) in self.elements.iter().enumerate() {
            frames[index] = element.modeled
                && element.word
                && match element.local.as_str() {
                    "p" => element.parent == Some(body),
                    "fldSimple" | "hyperlink" => {
                        element.parent.is_some_and(|parent| frames[parent])
                    }
                    _ => false,
                };
        }
        frames
    }

    /// Consecutive paragraphs share a structural domain. A nested paragraph,
    /// including an independently modeled textbox, starts its own domain.
    fn paragraph_source_domains(&self) -> (Vec<Option<usize>>, HashMap<usize, usize>) {
        let count = self.elements.len();
        let mut stories = vec![None; count];
        let mut next_domain = count;
        let mut domain_ends = HashMap::new();
        for parent in &self.elements {
            let mut domain = None;
            for child in &parent.children {
                let element = &self.elements[*child];
                if element.modeled && element.word && element.local == "p" {
                    let current = *domain.get_or_insert_with(|| {
                        next_domain += 1;
                        next_domain
                    });
                    stories[*child] = Some(current);
                    domain_ends.insert(current, element.end);
                } else {
                    domain = None;
                }
            }
        }
        for (index, element) in self.elements.iter().enumerate() {
            if stories[index].is_none() {
                stories[index] = element.parent.and_then(|parent| stories[parent]);
            }
        }
        (stories, domain_ends)
    }

    fn field_marker_run(&self, index: usize) -> Option<usize> {
        let element = &self.elements[index];
        if !element.word || element.local != "fldChar" {
            return None;
        }
        element.parent.filter(|parent| {
            let parent = &self.elements[*parent];
            parent.modeled && parent.word && parent.local == "r"
        })
    }

    fn paragraph_field_events(&self, paragraph: usize) -> Vec<FieldEvent> {
        let (stories, _) = self.paragraph_source_domains();
        let mut events = Vec::new();
        for (index, element) in self.elements.iter().enumerate() {
            if stories[index] != stories[paragraph] {
                continue;
            }
            if element.parent == Some(paragraph)
                && element.modeled
                && element.word
                && matches!(element.local.as_str(), "fldSimple" | "hyperlink")
            {
                events.push(FieldEvent::Owner);
            } else if self.field_marker_run(index).is_some() {
                match element.field_marker.as_deref() {
                    Some("begin") => events.push(FieldEvent::Begin),
                    Some("end") => events.push(FieldEvent::End),
                    _ => {}
                }
            }
        }
        events
    }

    /// Inventory actual qualified marker occurrences once. Inline owners can
    /// establish marker domains inside the same structural paragraph domain.
    fn carried_field_sources(&self) -> Result<CarriedFieldSources> {
        let count = self.elements.len();
        let (stories, mut domain_ends) = self.paragraph_source_domains();
        let mut domains = vec![None; count];
        let mut fields = Vec::<CarriedField>::new();
        let mut story_fields = HashMap::<usize, Vec<usize>>::new();
        let mut owners = Vec::new();
        for (index, element) in self.elements.iter().enumerate() {
            domains[index] = if element.modeled && element.word && element.local == "p" {
                stories[index]
            } else {
                element.parent.and_then(|parent| domains[parent])
            };
            let Some(story) = stories[index] else {
                continue;
            };
            let active = story_fields.entry(story).or_default();
            while active
                .last()
                .is_some_and(|field| fields[*field].domain_end <= element.start)
            {
                fields[active.pop().expect("active field")].valid = false;
            }
            if element.modeled
                && element.word
                && matches!(element.local.as_str(), "fldSimple" | "hyperlink")
            {
                let owner = active.last().copied();
                owners.push((index, owner));
                if element.local == "fldSimple"
                    && let Some(owner) = owner
                {
                    fields[owner].simple_fields.push(index);
                }
                domains[index] = Some(index);
                domain_ends.insert(index, element.end);
            } else if element.modeled
                && element.word
                && element.local == "sdtContent"
                && inline_field_control_owner(&self.elements, index)
            {
                domains[index] = Some(index);
                domain_ends.insert(index, element.end);
            }
            let Some(run) = self.field_marker_run(index) else {
                continue;
            };
            let Some(domain) = domains[run] else {
                continue;
            };
            match element.field_marker.as_deref() {
                Some("begin") => {
                    let field = fields.len();
                    fields.push(CarriedField {
                        markers: [Some(index), None, None],
                        edge_runs: [run, run],
                        parent: active.last().copied(),
                        domain,
                        domain_end: domain_ends[&domain],
                        simple_fields: Vec::new(),
                        valid: true,
                    });
                    active.push(field);
                }
                Some("separate") => {
                    if let Some(field) = active.last().copied()
                        && fields[field].domain == domain
                        && fields[field].markers[1].replace(index).is_some()
                    {
                        fields[field].valid = false;
                    }
                }
                Some("end") => {
                    if let Some(field) = active.last().copied() {
                        if fields[field].domain == domain {
                            fields[field].markers[2] = Some(index);
                            fields[field].edge_runs[1] = run;
                            active.pop();
                        } else {
                            for field in active.drain(..) {
                                fields[field].valid = false;
                            }
                        }
                    }
                }
                _ => {
                    for field in active.drain(..) {
                        fields[field].valid = false;
                    }
                }
            }
        }
        for active in story_fields.values() {
            for field in active {
                fields[*field].valid = false;
            }
        }
        for field in &mut fields {
            field.valid &= field.markers.iter().all(Option::is_some);
        }
        for index in 0..fields.len() {
            if let Some(parent) = fields[index].parent
                && !fields[parent].valid
            {
                fields[index].valid = false;
            }
        }
        Ok((fields, owners))
    }

    fn carried_simple_field_retirements(&self, state: &RenderState<'_>) -> Result<HashSet<usize>> {
        let (fields, _) = self.carried_field_sources()?;
        let mut has_simple = fields
            .iter()
            .map(|field| !field.simple_fields.is_empty())
            .collect::<Vec<_>>();
        for index in (0..fields.len()).rev() {
            if has_simple[index]
                && let Some(parent) = fields[index].parent
            {
                has_simple[parent] = true;
            }
        }
        let mut watched = vec![false; fields.len()];
        for (index, field) in fields.iter().enumerate() {
            watched[index] = field.valid
                && field.markers.iter().all(Option::is_some)
                && (has_simple[index] || field.parent.is_some_and(|parent| watched[parent]));
        }
        let mut removed = vec![false; self.elements.len()];
        let mut unclaimed_gaps = vec![false; self.elements.len() + 1];
        for element in &self.elements {
            if element.modeled
                && element.word
                && matches!(
                    element.local.as_str(),
                    "p" | "fldSimple" | "hyperlink" | "sdtContent"
                )
            {
                let mut cursor = element.open_end;
                for child in &element.children {
                    let current = &self.elements[*child];
                    unclaimed_gaps[*child] = !self.source[cursor..current.start]
                        .iter()
                        .all(u8::is_ascii_whitespace);
                    cursor = current.end;
                }
                let end = self
                    .elements
                    .partition_point(|child| child.start < element.end);
                unclaimed_gaps[end] |= !self.source[cursor..element.close_start]
                    .iter()
                    .all(u8::is_ascii_whitespace);
            }
        }
        let mut bad = Vec::with_capacity(self.elements.len() + 1);
        bad.push(0usize);
        for (index, element) in self.elements.iter().enumerate() {
            removed[index] = element.parent.is_some_and(|parent| removed[parent])
                || element.revision.as_ref().is_some_and(|metadata| {
                    state.chosen(index, metadata)
                        && removes_content(state.resolution, metadata.kind)
                })
                || self
                    .selected_owner_markers(index, state)
                    .iter()
                    .any(|marker| {
                        removes_content(
                            state.resolution,
                            self.elements[*marker]
                                .revision
                                .as_ref()
                                .expect("actual marker")
                                .kind,
                        )
                    });
            let unselected_revision = element
                .revision
                .as_ref()
                .is_some_and(|metadata| !state.chosen(index, metadata));
            let live_run =
                element.modeled && element.word && element.local == "r" && !removed[index];
            let unclaimed = !removed[index]
                && !element.modeled
                && element.parent.is_some_and(|parent| {
                    let parent = &self.elements[parent];
                    parent.modeled
                        && parent.word
                        && matches!(
                            parent.local.as_str(),
                            "p" | "fldSimple" | "hyperlink" | "sdtContent"
                        )
                        && !(element.word
                            && element.local == "fldData"
                            && parent.local == "fldSimple")
                });
            bad.push(
                bad[index]
                    .checked_add(usize::from(
                        unselected_revision
                            || live_run
                            || unclaimed
                            || unclaimed_gaps[index] && !removed[index],
                    ))
                    .ok_or_else(|| Error::Other("carrier source budget overflow".into()))?,
            );
        }
        // One bottom-up source-material proof per actual XML owner. Prefix
        // budgets separately cover the physical cross-paragraph carrier interval.
        let mut surviving_material = bad
            .windows(2)
            .map(|pair| pair[0] != pair[1])
            .collect::<Vec<_>>();
        for index in (0..self.elements.len()).rev() {
            if surviving_material[index]
                && let Some(parent) = self.elements[index].parent
            {
                surviving_material[parent] = true;
            }
        }
        let mut retiring = HashSet::new();
        let mut removes_field = vec![false; fields.len()];
        for (index, field) in fields.iter().enumerate() {
            if !watched[index] {
                continue;
            }
            let markers = field
                .markers
                .map(|marker| marker.expect("proved complete carrier"));
            let survival = markers.map(|marker| !removed[marker]);
            if survival == [true; 3] {
                continue;
            }
            let end = self
                .elements
                .partition_point(|element| element.start < self.elements[field.edge_runs[1]].end);
            if survival != [false; 3]
                || bad[end] != bad[field.edge_runs[0]]
                || field
                    .simple_fields
                    .iter()
                    .any(|simple| surviving_material[*simple])
            {
                return Err(Error::Other(format!(
                    "selected revision would break complete field carriage at byte {} or leave surviving payload",
                    self.elements[markers[0]].start
                )));
            }
            removes_field[index] = true;
        }
        for (index, field) in fields.iter().enumerate() {
            if field.parent.is_some_and(|parent| removes_field[parent]) {
                removes_field[index] = true;
            }
            if removes_field[index] {
                retiring.extend(field.simple_fields.iter().copied());
            }
        }
        Ok(retiring)
    }

    pub(crate) fn parse(source: &'a [u8]) -> Result<Self> {
        Self::parse_in_scope(source, &NamespaceScope::new())
    }

    fn parse_in_scope(source: &'a [u8], inherited: &NamespaceScope) -> Result<Self> {
        let mut reader = Reader::from_reader(source);
        reader.config_mut().trim_text(false);
        let mut elements: Vec<XmlElement> = Vec::new();
        let mut stack = Vec::new();
        let mut scopes = vec![inherited.clone()];
        let mut root = None;
        let mut buffer = Vec::new();

        loop {
            let before = reader.buffer_position() as usize;
            let event = reader.read_event_into(&mut buffer).map_err(xml_error)?;
            let after = reader.buffer_position() as usize;
            match event {
                Event::Start(start) => {
                    let (scope, declarations) =
                        element_scope(&start, scopes.last().expect("scope exists"))?;
                    let index = push_element(
                        &mut elements,
                        &stack,
                        &start,
                        &scope,
                        declarations,
                        before,
                        after,
                        false,
                    )?;
                    root.get_or_insert(index);
                    stack.push(index);
                    scopes.push(scope);
                }
                Event::Empty(start) => {
                    let (scope, declarations) =
                        element_scope(&start, scopes.last().expect("scope exists"))?;
                    let index = push_element(
                        &mut elements,
                        &stack,
                        &start,
                        &scope,
                        declarations,
                        before,
                        after,
                        true,
                    )?;
                    root.get_or_insert(index);
                }
                Event::End(_) => {
                    let index = stack.pop().ok_or_else(|| {
                        Error::Other("XML end element has no matching start".to_owned())
                    })?;
                    scopes.pop();
                    elements[index].close_start = before;
                    elements[index].end = after;
                }
                Event::Text(ref text) => {
                    if let Some(index) = stack.last().copied()
                        && elements[index].word
                        && matches!(elements[index].local.as_str(), "t" | "delText")
                    {
                        elements[index]
                            .snapshot_scalar
                            .push_str(&oxoffice_core::xml_text::decode_plain(text));
                    }
                }
                Event::GeneralRef(ref entity) => {
                    if let Some(index) = stack.last().copied()
                        && elements[index].word
                        && matches!(elements[index].local.as_str(), "t" | "delText")
                    {
                        elements[index]
                            .snapshot_scalar
                            .push_str(&oxoffice_core::xml_text::resolve_entity(entity));
                    }
                }
                Event::CData(ref data) => {
                    if let Some(index) = stack.last().copied()
                        && elements[index].word
                        && matches!(elements[index].local.as_str(), "t" | "delText")
                        && let Ok(text) = data.decode()
                    {
                        elements[index]
                            .snapshot_scalar
                            .push_str(&oxoffice_core::xml_text::normalize_line_ends(&text));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
            buffer.clear();
        }

        if !stack.is_empty() {
            return Err(Error::Other("XML has unclosed elements".to_owned()));
        }
        Ok(Self {
            source,
            elements,
            root: root.ok_or_else(|| Error::Other("XML has no root element".to_owned()))?,
            note_admission: None,
        })
    }

    /// Read a selected custody attribute in this tree's actual ancestor scope.
    /// The named moves `scope` selects, as Word links a move's two sides by
    /// the `w:name` of their range starts: the `w:moveFrom` and `w:moveTo`
    /// wrappers and marks between each range start and its end (by id), and
    /// the range marks. A move any part of which `scope` selects (one of its
    /// ids, its author, its date, or every change) is selected whole (F2).
    fn selected_moves(
        &self,
        scope: &RevisionScope<'_>,
    ) -> Result<(HashSet<usize>, HashSet<usize>)> {
        let mut starts: Vec<(usize, Option<String>, Option<String>)> = Vec::new();
        let mut ends: HashMap<String, usize> = HashMap::new();
        for (index, element) in self.elements.iter().enumerate() {
            if !element.word {
                continue;
            }
            match element.local.as_str() {
                "moveFromRangeStart" | "moveToRangeStart" => starts.push((
                    index,
                    self.word_attribute(index, "id")?,
                    self.word_attribute(index, "name")?,
                )),
                "moveFromRangeEnd" | "moveToRangeEnd" => {
                    if let Some(id) = self.word_attribute(index, "id")? {
                        ends.insert(
                            format!("{}:{id}", &element.local[..element.local.len() - 3]),
                            index,
                        );
                    }
                }
                _ => {}
            }
        }
        // A range mark as a change of its own: its id, author and date. An
        // id a revision wrapper or mark also carries names that change.
        let revision_ids = self
            .elements
            .iter()
            .filter_map(|element| element.revision.as_ref().map(|metadata| metadata.id))
            .collect::<HashSet<_>>();
        let mark_id = |index: usize| -> Result<Option<i32>> {
            Ok(self
                .word_attribute(index, "id")?
                .and_then(|id| id.trim().parse().ok())
                .filter(|id| !revision_ids.contains(id)))
        };
        let mark_matches = |index: usize| -> Result<bool> {
            Ok(match scope {
                RevisionScope::All => true,
                RevisionScope::Id(id) => mark_id(index)? == Some(*id),
                RevisionScope::Ids(ids) => mark_id(index)?.is_some_and(|id| ids.contains(&id)),
                RevisionScope::Author(author) => {
                    self.word_attribute(index, "author")?.as_deref() == Some(author)
                }
                RevisionScope::DateRange { start, end } => self
                    .word_attribute(index, "date")?
                    .and_then(|value| Instant::parse(&value).ok())
                    .is_some_and(|instant| *start <= instant && instant <= *end),
            })
        };
        let mut groups: HashMap<String, (Vec<usize>, Vec<usize>)> = HashMap::new();
        for (start, id, name) in starts {
            let local = &self.elements[start].local;
            let end = id
                .as_ref()
                .and_then(|id| ends.get(&format!("{}:{id}", &local[..local.len() - 5])))
                .copied();
            // An unnamed range stands alone.
            let key = name.unwrap_or_else(|| format!("\u{0}{start}"));
            let (parts, marks) = groups.entry(key).or_default();
            marks.push(start);
            let Some(end) = end else {
                continue;
            };
            marks.push(end);
            let wrapper = if local.starts_with("moveFrom") {
                "moveFrom"
            } else {
                "moveTo"
            };
            // The wrappers inside the range, and the marks of the paragraphs
            // whose end it holds: a mark stands at its paragraph's end, so the
            // first paragraph's, before the range start, is a part too, and
            // the mark of a paragraph the range ends inside is not.
            let from = self.elements[start]
                .parent
                .filter(|&parent| self.elements[parent].word && self.elements[parent].local == "p")
                .unwrap_or(start);
            let (opens, closes) = (self.elements[start].start, self.elements[end].start);
            parts.extend((from + 1..end).filter(|&at| {
                let element = &self.elements[at];
                if !(element.word && element.local == wrapper && element.revision.is_some()) {
                    return false;
                }
                let at = self
                    .paragraph_of_mark(at)
                    .map_or(element.start, |paragraph| self.elements[paragraph].end);
                opens < at && at <= closes
            }));
        }
        let (mut parts, mut marks) = (HashSet::new(), HashSet::new());
        for (group_parts, group_marks) in groups.into_values() {
            let mut selected = group_parts.iter().any(|&part| {
                self.elements[part]
                    .revision
                    .as_ref()
                    .is_some_and(|metadata| scope.matches(metadata))
            });
            for &mark in &group_marks {
                selected = selected || mark_matches(mark)?;
            }
            if selected {
                parts.extend(group_parts);
                marks.extend(group_marks);
            }
        }
        Ok((parts, marks))
    }

    /// The paragraph whose mark the revision at `index` marks: it sits in
    /// that paragraph's `w:pPr/w:rPr`.
    fn paragraph_of_mark(&self, index: usize) -> Option<usize> {
        let word_parent = |at: usize, local: &str| {
            self.elements[at].parent.filter(|&parent| {
                self.elements[parent].word && self.elements[parent].local == local
            })
        };
        let properties = word_parent(index, "rPr")?;
        word_parent(word_parent(properties, "pPr")?, "p")
    }

    pub(crate) fn word_attribute(&self, index: usize, wanted: &str) -> Result<Option<String>> {
        let mut ancestors = Vec::new();
        let mut current = Some(index);
        while let Some(at) = current {
            ancestors.push(at);
            current = self.elements[at].parent;
        }
        let mut scope = NamespaceScope::new();
        for at in ancestors.into_iter().rev() {
            scope.extend(self.elements[at].namespace_declarations.iter().cloned());
        }
        let element = &self.elements[index];
        let mut reader = Reader::from_reader(&self.source[element.start..element.open_end]);
        let (Event::Start(start) | Event::Empty(start)) = reader
            .read_event()
            .map_err(|error| Error::Other(error.to_string()))?
        else {
            return Err(Error::Other("note custody element has no start".into()));
        };
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
            let key = std::str::from_utf8(attribute.key.as_ref())
                .map_err(|error| Error::Other(error.to_string()))?;
            let Some((prefix, local)) = key.split_once(':') else {
                continue;
            };
            if local == wanted && scope.get(prefix).map(String::as_str) == Some(WORD_NS) {
                return Ok(Some(
                    attribute
                        .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
                        .map_err(|error| Error::Other(error.to_string()))?
                        .into_owned(),
                ));
            }
        }
        Ok(None)
    }

    fn direct_word_child(&self, index: usize, local: &str) -> Result<usize> {
        self.elements[index]
            .children
            .iter()
            .copied()
            .find(|child| self.elements[*child].word && self.elements[*child].local == local)
            .ok_or_else(|| Error::Other(format!("rendered properties have no direct Word {local}")))
    }

    pub(crate) fn source_scope(&self, index: usize) -> NamespaceDeclarations {
        let mut ancestors = Vec::new();
        let mut current = Some(index);
        while let Some(index) = current {
            ancestors.push(index);
            current = self.elements[index].parent;
        }
        ancestors
            .into_iter()
            .rev()
            .fold(Vec::new(), |scope, index| {
                merged_namespaces(&scope, &self.elements[index].namespace_declarations)
            })
    }

    /// Relocation preserves the source's prefixed context, including prefixes
    /// used only in opaque values. A child-local declaration wins over
    /// inherited context. Identical source and destination bindings need no
    /// extra declaration. The source's default namespace (`xmlns="X"` or
    /// `xmlns=""`) is copied, and a default the destination declares and the
    /// source lacks is undeclared, only when an unprefixed element of the
    /// subtree takes the default from above it: an element that declares its
    /// own default does not.
    fn relocation_namespaces(
        &self,
        index: usize,
        destination: &[(String, String)],
    ) -> NamespaceDeclarations {
        let element = &self.elements[index];
        let source = element
            .parent
            .map(|parent| self.source_scope(parent))
            .unwrap_or_default();
        let mut changed = source
            .into_iter()
            .filter(|(prefix, value)| {
                prefix != "xml"
                    && !element
                        .namespace_declarations
                        .iter()
                        .any(|(name, _)| name == prefix)
                    && !(prefix.is_empty()
                        && value.is_empty()
                        && !destination.iter().any(|(name, _)| name.is_empty()))
                    && !destination
                        .iter()
                        .any(|(name, target)| name == prefix && target == value)
                    // A default namespace binds only the unprefixed
                    // elements that take it from above the subtree.
                    && !(prefix.is_empty() && !self.uses_inherited_default(index))
            })
            .collect::<Vec<_>>();
        if !self
            .source_scope(index)
            .iter()
            .any(|(prefix, _)| prefix.is_empty())
            && destination
                .iter()
                .any(|(prefix, value)| prefix.is_empty() && !value.is_empty())
            && self.uses_inherited_default(index)
        {
            changed.push((String::new(), String::new()));
        }
        changed.sort();
        changed
    }

    /// Whether an element of this subtree has no prefix and takes the
    /// default namespace in scope above the subtree: neither it nor an
    /// ancestor within the subtree declares a default namespace of its own.
    fn uses_inherited_default(&self, index: usize) -> bool {
        let mut pending = vec![index];
        while let Some(at) = pending.pop() {
            let element = &self.elements[at];
            if element
                .namespace_declarations
                .iter()
                .any(|(prefix, _)| prefix.is_empty())
            {
                continue;
            }
            if !element.name.contains(':') {
                return true;
            }
            pending.extend(element.children.iter().copied());
        }
        false
    }

    fn render(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
    ) -> Result<Vec<u8>> {
        self.render_with_namespaces(
            index,
            state,
            convert_deleted_text,
            &self.elements[index]
                .parent
                .map(|parent| self.source_scope(parent))
                .unwrap_or_default(),
        )
    }

    fn render_with_namespaces(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let element = &self.elements[index];
        // The range marks of a move the resolution settles go with it (F2),
        // and those of a comment whose references it removes (W9).
        if state.move_marks.contains(&index)
            || element.word
                && matches!(
                    element.local.as_str(),
                    "commentRangeStart" | "commentRangeEnd"
                )
                && self
                    .element_id(index)
                    .is_some_and(|id| state.going_comments.contains(&id))
        {
            return Ok(Vec::new());
        }
        let semantic = self.semantic_element(index);
        if semantic && state.retiring_simple_fields.contains(&index) {
            self.validate_selected_descendants(index, state)?;
            return Ok(Vec::new());
        }
        // A block content control whose every owner the resolution removes
        // goes whole, as a table whose every row it removes does: a control
        // added or removed whole holds only marked paragraphs and tables. So
        // does one whose paragraphs a merge from before it took.
        if semantic && self.control_owners_all_go(index, state) {
            return self.render_removed_control(index, state);
        }
        if let Some(metadata) = &element.revision
            && semantic
            && self.selects(index, metadata, state)
        {
            // A grid change that goes with its table's change is not one of
            // the changes the caller selected; the parts of a move are.
            if state.chosen(index, metadata) {
                state.resolved.insert(index);
            }
            return self.render_selected_revision(index, metadata.kind, state, destination);
        }
        // A row whose every cell the resolution removes goes whole.
        if semantic && element.word && element.local == "tr" && self.cells_all_remove(index, state)
        {
            self.validate_selected_descendants(index, state)?;
            return Ok(Vec::new());
        }

        if semantic && matches!(state.resolution, Resolution::Reject) {
            let changes = self.selected_property_changes(index, state)?;
            // A grid change that records no old grid keeps the grid.
            let changes = match element.local.as_str() {
                "tblGrid" => changes
                    .into_iter()
                    .filter(|(_, prior)| prior.is_some())
                    .collect(),
                _ => changes,
            };
            if let Some((_, prior)) = changes.first().copied() {
                for (selected, _) in &changes {
                    if self.elements[*selected]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| state.chosen(*selected, metadata))
                    {
                        state.resolved.insert(*selected);
                    }
                    self.validate_selected_descendants(*selected, state)?;
                }

                if !state.discarded
                    && state.leaf_elements.iter().any(|leaf| {
                        self.elements[*leaf].start >= element.start
                            && self.elements[*leaf].end <= element.end
                    })
                {
                    return Err(Error::Other(
                        "comparison leaf transport does not admit property replacement".into(),
                    ));
                }
                return self.render_rejected_property_owner(
                    index,
                    prior,
                    &changes,
                    state,
                    destination,
                );
            }
        }

        let markers = if semantic {
            self.selected_owner_markers(index, state)
        } else {
            Vec::new()
        };
        if markers.iter().any(|marker| {
            let kind = self.elements[*marker]
                .revision
                .as_ref()
                .expect("selected marker is a revision")
                .kind;
            removes_content(state.resolution, kind)
        }) {
            if element.local == "numPr" {
                return self.render_rejected_numbering_owner(index, &markers, state, destination);
            }
            self.validate_selected_descendants(index, state)?;
            return Ok(Vec::new());
        }

        self.render_ordinary(index, state, convert_deleted_text, destination)
    }

    fn render_selected_revision(
        &self,
        index: usize,
        kind: RevisionKind,
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        if is_property_change(kind) {
            let prior = self.prior_property(index, kind)?;
            // A grid change that records no old grid goes both ways.
            if matches!(state.resolution, Resolution::Accept)
                || kind == RevisionKind::TableGridChange && prior.is_none()
            {
                return Ok(Vec::new());
            }

            return match prior {
                Some(prior) => self.render_with_namespaces(prior, state, false, destination),
                None => Ok(self.empty_prior_xml(self.elements[index].parent.unwrap_or(index))),
            };
        }

        if self.is_contextual_marker(index) {
            return Ok(Vec::new());
        }

        if keeps_content(state.resolution, kind) {
            self.render_inner_with_namespaces(
                index,
                state,
                matches!(state.resolution, Resolution::Reject)
                    && matches!(kind, RevisionKind::Deletion | RevisionKind::MoveFrom),
                destination,
            )
        } else {
            self.validate_selected_descendants(index, state)?;
            let whole = self.comments_going_whole(index, state, &[]);
            let mut kept = Vec::new();
            for &child in &self.elements[index].children {
                let node = &self.elements[child];
                if state
                    .custody_pairs
                    .iter()
                    .any(|pair| pair.start <= node.start && node.end <= pair.end)
                {
                    kept.extend(self.render_with_namespaces(child, state, false, destination)?);
                } else {
                    let mut marks = Vec::new();
                    self.surviving_comment_marks(child, &whole, &mut marks);
                    for mark in marks {
                        kept.extend(self.render_with_namespaces(
                            mark,
                            state,
                            false,
                            destination,
                        )?);
                    }
                }
            }
            Ok(kept)
        }
    }

    /// The comments that go whole with the revision wrapper at `index`,
    /// whose content this resolution removes (see `comment_goes_whole`).
    fn comments_going_whole(
        &self,
        index: usize,
        state: &RenderState<'_>,
        group: &[Range<usize>],
    ) -> HashSet<String> {
        let mut ids = HashSet::new();
        let mut pending = self.elements[index].children.clone();
        while let Some(descendant) = pending.pop() {
            let node = &self.elements[descendant];
            if node.word && is_comment_marker(&node.local) {
                ids.extend(self.element_id(descendant));
            }
            pending.extend(node.children.iter().copied());
        }
        ids.retain(|id| self.comment_goes_whole(id, state, group));
        ids
    }

    /// The comment range markers and reference runs that content the
    /// resolution removes keeps, in order: those of the comments that do not
    /// go whole (`whole`). They stay at the place the text collapses to, as
    /// Word keeps a comment on a tracked change it accepts or rejects, and as
    /// LibreOffice writes the end and mark of a comment inside a deletion.
    /// Wrappers in the removed content are searched too.
    fn surviving_comment_marks(
        &self,
        index: usize,
        whole: &HashSet<String>,
        kept: &mut Vec<usize>,
    ) {
        let node = &self.elements[index];
        if !node.word {
            return;
        }
        let survives = |id: Option<String>| id.is_none_or(|id| !whole.contains(&id));
        let marker = matches!(node.local.as_str(), "commentRangeStart" | "commentRangeEnd")
            && survives(self.element_id(index));
        // A run holding nothing but run properties and comment references.
        let references = node.local == "r"
            && node.children.iter().any(|&child| {
                self.elements[child].word && self.elements[child].local == "commentReference"
            })
            && node.children.iter().all(|&child| {
                let child = &self.elements[child];
                child.word && matches!(child.local.as_str(), "rPr" | "commentReference")
            });
        if marker
            || references
                && node.children.iter().all(|&child| {
                    self.elements[child].local != "commentReference"
                        || survives(self.element_id(child))
                })
        {
            kept.push(index);
        } else if matches!(
            node.local.as_str(),
            "del"
                | "ins"
                | "moveFrom"
                | "moveTo"
                | "smartTag"
                | "customXml"
                | "sdt"
                | "sdtContent"
                | "hyperlink"
        ) {
            for &child in &node.children {
                self.surviving_comment_marks(child, whole, kept);
            }
        }
    }

    /// Whether comment `id` goes with this resolution: it removes every
    /// reference of the comment, each in a revision wrapper whose content it
    /// removes or in content it removes whole, `group` (the source spans of
    /// the paragraphs and tables that go whole with a block content control
    /// or before a table). Word removes a comment whose reference run a
    /// rejected insertion or an accepted deletion holds, wherever its range
    /// marks stand, and its range marks with it (W9).
    fn comment_goes_whole(
        &self,
        id: &str,
        state: &RenderState<'_>,
        group: &[Range<usize>],
    ) -> bool {
        if group.is_empty() {
            return state.going_comments.contains(id);
        }
        state
            .going_with_groups
            .borrow_mut()
            .entry(group.to_vec())
            .or_insert_with(|| self.going_comments(state, group))
            .contains(id)
    }

    /// The comments whose every reference goes with this resolution or with
    /// `group` (see `comment_goes_whole`).
    fn going_comments(&self, state: &RenderState<'_>, group: &[Range<usize>]) -> HashSet<String> {
        let mut going = HashMap::new();
        for (index, node) in self.elements.iter().enumerate() {
            if !(node.word && node.local == "commentReference") {
                continue;
            }
            let Some(id) = self.element_id(index) else {
                continue;
            };
            let goes = self.removed_by_resolution(index, state)
                || group
                    .iter()
                    .any(|span| span.start <= node.start && node.end <= span.end);
            *going.entry(id).or_insert(true) &= goes;
        }
        going
            .into_iter()
            .filter_map(|(id, goes)| goes.then_some(id))
            .collect()
    }

    /// Whether the element at `index` lies in a revision wrapper whose content
    /// this resolution removes.
    fn removed_by_resolution(&self, index: usize, state: &RenderState<'_>) -> bool {
        let mut current = self.elements[index].parent;
        while let Some(ancestor) = current {
            if let Some(metadata) = &self.elements[ancestor].revision
                && self.semantic_element(ancestor)
                && state.chosen(ancestor, metadata)
                && !keeps_content(state.resolution, metadata.kind)
            {
                return true;
            }
            current = self.elements[ancestor].parent;
        }
        false
    }

    /// The `id` attribute of an element's start tag.
    fn element_id(&self, index: usize) -> Option<String> {
        let element = &self.elements[index];
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(
            &self.source[element.start..element.open_end],
        );
        let start = match reader.read_event().ok()? {
            Event::Start(start) | Event::Empty(start) => start,
            _ => return None,
        };
        start.attributes().flatten().find_map(|attribute| {
            let key = attribute.key.as_ref();
            (key.rsplit(|byte| *byte == b':').next() == Some(b"id".as_slice())
                && !key.starts_with(b"xmlns"))
            .then(|| oxoffice_core::xml::attribute_text(&attribute).ok())
            .flatten()
            .map(std::borrow::Cow::into_owned)
        })
    }

    fn render_ordinary(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let leaf_mark = state.leaf_updates.len();
        let element = &self.elements[index];
        let declarations = self.relocation_namespaces(index, destination);
        let current_scope = merged_namespaces(
            &merged_namespaces(destination, &declarations),
            &element.namespace_declarations,
        );
        // Rejected deleted text reads as text again, and a deleted field
        // instruction as an instruction, only in its admitted source role.
        let semantic = self.semantic_element(index);
        let restored_local = match element.local.as_str() {
            "delText" if semantic && convert_deleted_text && element.word => Some("t"),
            "delInstrText" if semantic && convert_deleted_text && element.word => Some("instrText"),
            _ => None,
        };
        if element.empty {
            let raw = &self.source[element.start..element.end];
            let raw =
                inject_namespace_declarations(raw, &element.namespace_declarations, &declarations);
            let output = match restored_local {
                Some(local) => rename_element(&raw, &element.name, local),
                None => raw,
            };
            if !state.discarded
                && let Some(leaf) = state
                    .leaf_elements
                    .iter()
                    .position(|selected| *selected == index)
            {
                state.leaf_ranges[leaf] = Some(0..output.len());
                state.leaf_updates.push(leaf);
            }
            return Ok(output);
        }

        let resolves_paragraph_property_change = semantic
            && element.word
            && element.local == "pPr"
            && !self.selected_property_changes(index, state)?.is_empty();
        let removes_empty_property_shell = semantic
            && element.word
            && matches!(element.local.as_str(), "pPr" | "rPr" | "trPr" | "numPr")
            && (resolves_paragraph_property_change
                || self.subtree_contains_selected_contextual_marker(index, state));
        let inner =
            self.render_inner_with_namespaces(index, state, convert_deleted_text, &current_scope)?;
        if semantic
            && element.word
            && element.local == "tbl"
            && self.owned_rows_all_remove(index, state)
        {
            return Ok(Vec::new());
        }
        if semantic
            && element.word
            && element.local == "hyperlink"
            && inner.iter().all(u8::is_ascii_whitespace)
            && self.owned_content_all_removes(index, state)
        {
            return Ok(Vec::new());
        }
        if removes_empty_property_shell
            && inner.iter().all(u8::is_ascii_whitespace)
            && !self.element_has_attributes(index)?
            && element.namespace_declarations.is_empty()
        {
            return Ok(Vec::new());
        }

        let mut output = Vec::with_capacity(element.end - element.start);
        let open = inject_namespace_declarations(
            &self.source[element.start..element.open_end],
            &element.namespace_declarations,
            &declarations,
        );
        if let Some(local) = restored_local {
            output.extend_from_slice(&rename_element(&open, &element.name, local));
        } else {
            output.extend_from_slice(&open);
        }
        state.shift_leaves(leaf_mark, output.len());
        output.extend_from_slice(&inner);
        let close = &self.source[element.close_start..element.end];
        if let Some(local) = restored_local {
            output.extend_from_slice(&rename_element(close, &element.name, local));
        } else {
            output.extend_from_slice(close);
        }
        if !state.discarded
            && let Some(leaf) = state
                .leaf_elements
                .iter()
                .position(|selected| *selected == index)
        {
            state.leaf_ranges[leaf] = Some(0..output.len());
            state.leaf_updates.push(leaf);
        }
        Ok(output)
    }

    fn render_inner_with_namespaces(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let element = &self.elements[index];
        let mut output = Vec::new();
        let mut cursor = element.open_end;
        let mut child_index = 0;
        while child_index < element.children.len() {
            let child = element.children[child_index];
            let child_element = &self.elements[child];
            output.extend_from_slice(&self.source[cursor..child_element.start]);
            if state.absorbed.contains(&child) {
                cursor = child_element.end;
                child_index += 1;
                continue;
            }
            if self.semantic_element(child)
                && child_element.word
                && child_element.local == "p"
                && !state.discarded
                && self.paragraph_mark_removes(child, state)
            {
                let mut paragraphs = vec![child];
                // A table whose every row is removed is crossed, so the
                // paragraphs on either side of it merge. Rendering it resolves
                // its row markers and yields no bytes.
                let mut siblings = vec![child];
                let mut next_index = child_index + 1;
                // A table that stays leaves the paragraphs nothing to merge
                // into, so they go when they keep no content.
                let mut before_table = false;
                // Whether that is a block control that stays: its first
                // paragraph cannot take the merge (not decided yet).
                let mut before_control = false;
                // A control that goes but for its last paragraph, which ends
                // the chain (see `control_last_paragraph_takes_merge`).
                let mut merged_control = None;
                let mut crossed_ends = Vec::new();
                // The range markers crossed after each paragraph of the
                // chain, which the merged paragraph keeps at that join.
                let mut joins = HashMap::<usize, Vec<usize>>::new();
                loop {
                    // The end of the body after a table that stays: as before
                    // a table, the paragraphs go, and the body ends with that
                    // table, as it did before they were inserted or after
                    // they were deleted. After a table this resolution
                    // removes, they go with it, and the body ends with what
                    // came before that table.
                    if element.children[next_index..]
                        .iter()
                        .all(|&next| !self.story_owner(next))
                    {
                        if element.word
                            && element.local == "body"
                            && self.body_end_goes(
                                element,
                                child_index,
                                siblings.iter().any(|sibling| {
                                    matches!(self.elements[*sibling].local.as_str(), "tbl" | "sdt")
                                }),
                                state,
                            )
                        {
                            before_table = true;
                            break;
                        }
                        // The last mark of a block control merges, as Word
                        // merges it, with the paragraph after the control,
                        // which joins the control, past the end of the next
                        // controls too (see `merge_after_control`). With no
                        // paragraph to merge with (the end of the story, or a
                        // table that stays), the last mark of the chain
                        // stays, untracked, and the chain merges into its
                        // paragraph, whose removed content goes: Word cannot
                        // remove a story's last mark either. Google Docs
                        // writes a deleted last paragraph this way.
                        let last = *paragraphs.last().expect("paragraph chain exists");
                        let crossed = *siblings.last().expect("paragraph chain exists");
                        for paragraph in
                            self.merge_after_control(last, crossed, state, &mut joins)?
                        {
                            paragraphs.push(paragraph);
                            state.absorbed.insert(paragraph);
                        }
                        break;
                    }
                    let next = element.children[next_index];
                    let next_element = &self.elements[next];
                    if self.semantic_element(next)
                        && next_element.word
                        && next_element.local == "tbl"
                    {
                        if !self.owned_rows_all_remove(next, state) {
                            before_table = true;
                            break;
                        }
                        siblings.push(next);
                        next_index += 1;
                        continue;
                    }
                    // A block content control is crossed or stays as a table
                    // is: whole.
                    if self.story_owner(next) && next_element.local == "sdt" {
                        if self.control_owners_all_remove(next, state) {
                            siblings.push(next);
                            next_index += 1;
                            continue;
                        }
                        // A control whose content all goes but its last mark,
                        // the one that ended its story: that last paragraph
                        // takes the merge, and the control goes.
                        if let Some(last) = self.control_last_paragraph_takes_merge(next, state) {
                            siblings.push(next);
                            next_index += 1;
                            paragraphs.push(last);
                            merged_control = Some((next, last));
                            break;
                        }
                        before_table = true;
                        before_control = true;
                        break;
                    }
                    // A range marker between the paragraphs, as Google Docs
                    // writes a heading's bookmark, is crossed: the merged
                    // paragraph keeps it where the two join, as Word does.
                    if next_element.word && range_marker(&next_element.local) {
                        siblings.push(next);
                        joins
                            .entry(*paragraphs.last().expect("paragraph chain exists"))
                            .or_default()
                            .push(next);
                        next_index += 1;
                        continue;
                    }
                    if !self.semantic_element(next)
                        || !next_element.word
                        || next_element.local != "p"
                    {
                        return Err(Error::Other(
                            "paragraph mark removal requires an adjacent paragraph".to_owned(),
                        ));
                    }
                    siblings.push(next);
                    next_index += 1;
                    paragraphs.push(next);
                    if !self.paragraph_mark_removes(next, state) {
                        break;
                    }
                }
                // Paragraphs that keep content before a table that stays, or
                // ending the body after one, have no paragraph to merge
                // with: the last mark of the chain stays, as at the end of
                // a story, and the chain merges into its paragraph.
                if before_table
                    && paragraphs
                        .iter()
                        .any(|paragraph| !self.paragraph_content_all_removes(*paragraph, state))
                {
                    // Before a block control that stays, the text would
                    // have to move into the control's first paragraph,
                    // which is not decided (spec of 2026-11-26).
                    if before_control {
                        return Err(Error::Other(
                            "cannot remove the mark of a paragraph that keeps text before a block content \
                             control: the text would have to move into the control"
                                .to_owned(),
                        ));
                    }
                    before_table = false;
                }
                // A crossed table leaves nothing, so a comparison leaf in it
                // has no place in the output.
                if siblings.iter().any(|sibling| {
                    let sibling = &self.elements[*sibling];
                    matches!(sibling.local.as_str(), "tbl" | "sdt")
                        && state.leaf_elements.iter().any(|leaf| {
                            self.elements[*leaf].start >= sibling.start
                                && self.elements[*leaf].end <= sibling.end
                        })
                }) {
                    return Err(Error::Other(
                        "comparison leaf transport does not admit a crossed table".into(),
                    ));
                }
                // Paragraphs that go and merge into nothing leave their range
                // markers where they were: the starts before what the chain
                // crossed, the ends after it.
                if before_table {
                    let (starts, ends) = self.render_removed_paragraphs(&paragraphs, state)?;
                    output.extend_from_slice(&starts);
                    crossed_ends.extend_from_slice(&ends);
                }
                for pair in siblings.windows(2) {
                    output.extend_from_slice(
                        &self.source[self.elements[pair[0]].end..self.elements[pair[1]].start],
                    );
                    // A crossed table yields no bytes, a crossed control only
                    // the range markers it leaves (see `render_removed_control`).
                    // A crossed control's range starts stay in place and its
                    // ends follow the merged paragraph, which holds the
                    // chain's own markers: no range ends before it starts.
                    if self.elements[pair[1]].local == "sdt" {
                        let merged = merged_control
                            .filter(|(control, _)| *control == pair[1])
                            .map(|(_, last)| last);
                        let (starts, ends) = self.render_control_markers(pair[1], merged, state)?;
                        output.extend_from_slice(&starts);
                        crossed_ends.extend_from_slice(&ends);
                    } else if self.elements[pair[1]].local == "tbl" {
                        self.render(pair[1], state, false)?;
                    } else if before_table && range_marker(&self.elements[pair[1]].local) {
                        // The paragraphs go and nothing merges: the marker
                        // stays in place.
                        output.extend_from_slice(&self.render(pair[1], state, false)?);
                    }
                }
                if !before_table {
                    let leaf_mark = state.leaf_updates.len();
                    let merged =
                        self.render_merged_paragraphs(&paragraphs, &joins, state, destination)?;
                    state.shift_leaves(leaf_mark, output.len());
                    output.extend_from_slice(&merged);
                }
                output.extend_from_slice(&crossed_ends);
                cursor = self.elements[*siblings.last().expect("paragraph chain exists")].end;
                child_index = next_index;
                continue;
            }
            let leaf_mark = state.leaf_updates.len();
            let rendered =
                self.render_with_namespaces(child, state, convert_deleted_text, destination)?;
            state.shift_leaves(leaf_mark, output.len());
            output.extend_from_slice(&rendered);
            cursor = child_element.end;
            child_index += 1;
        }
        output.extend_from_slice(&self.source[cursor..element.close_start]);
        Ok(output)
    }

    fn selected_property_changes(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> Result<Vec<(usize, Option<usize>)>> {
        let element = &self.elements[index];
        let expected = match element.local.as_str() {
            "rPr" => RevisionKind::RunPropertyChange,
            "pPr" => RevisionKind::ParagraphPropertyChange,
            "tblPr" => RevisionKind::TablePropertyChange,
            "sectPr" => RevisionKind::SectionPropertyChange,
            "trPr" => RevisionKind::RowPropertyChange,
            "tcPr" => RevisionKind::CellPropertyChange,
            "tblPrEx" => RevisionKind::TablePropertyExceptionChange,
            "tblGrid" => RevisionKind::TableGridChange,
            _ => return Ok(Vec::new()),
        };
        element
            .children
            .iter()
            .filter_map(|child| {
                let metadata = self.elements[*child].revision.as_ref()?;
                (metadata.kind == expected && self.selects(*child, metadata, state))
                    .then_some(*child)
            })
            .map(|change| {
                self.prior_property(change, expected)
                    .map(|prior| (change, prior))
            })
            .collect()
    }

    fn render_rejected_property_owner(
        &self,
        owner: usize,
        prior: Option<usize>,
        selected: &[(usize, Option<usize>)],
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let mut prior_xml = match prior {
            Some(prior) => self.render_with_namespaces(prior, state, false, destination)?,
            None => self.empty_prior_xml(owner),
        };
        let prior_scope = rendered_namespace_scope(&prior_xml, destination, None)?;
        if let Some(prior) = prior
            && let Some(markers) =
                self.legacy_mark_markers(owner, prior, state, &prior_xml, destination)?
            && !markers.is_empty()
        {
            prior_xml = insert_first_children(&prior_xml, "rPr", &markers, destination)?;
        }
        let selected = selected
            .iter()
            .map(|(change, _)| *change)
            .collect::<HashSet<_>>();
        let prior_children = prior.map_or(&[][..], |prior| &self.elements[prior].children);
        let retained = self.render_retained_owner_children(
            owner,
            Some(prior_children),
            &selected,
            state,
            &prior_scope,
        )?;
        // A prior value has the owner's name, so the owner speaks for an
        // empty one.
        let prior_element = &self.elements[prior.unwrap_or(owner)];
        let bare_prior = match prior {
            Some(prior) => {
                !self.element_has_attributes(prior)?
                    && (prior_element.empty
                        || self.source[prior_element.open_end..prior_element.close_start]
                            .iter()
                            .all(u8::is_ascii_whitespace))
            }
            None => true,
        };
        if prior_element.word
            && matches!(
                prior_element.local.as_str(),
                "pPr" | "tblPr" | "trPr" | "tcPr"
            )
            && retained.is_empty()
            && bare_prior
        {
            return Ok(Vec::new());
        }
        if prior_element.word && prior_element.local == "rPr" && !retained.is_empty() {
            let tree = XmlTree::parse_in_scope(&prior_xml, &prior_scope.iter().cloned().collect())?;
            // Retained markers precede any still-unselected prior rPrChange.
            if let Ok(change) = tree.direct_word_child(tree.root, "rPrChange") {
                let at = tree.elements[change].start;
                let mut output = prior_xml[..at].to_vec();
                output.extend_from_slice(&retained);
                output.extend_from_slice(&prior_xml[at..]);
                return Ok(output);
            }
        }
        // The references a section keeps come first, as the schema orders them.
        if prior_element.word && prior_element.local == "sectPr" && !retained.is_empty() {
            return prepend_children_to_element(&prior_xml, &retained);
        }
        append_children_to_element(&prior_xml, &retained)
    }

    fn element_has_attributes(&self, index: usize) -> Result<bool> {
        let element = &self.elements[index];
        let mut reader = Reader::from_reader(&self.source[element.start..element.open_end]);
        let mut buffer = Vec::new();
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(start) | Event::Empty(start) => Ok(start.attributes().next().is_some()),
            _ => Err(Error::Other(
                "property owner XML has no start element".to_owned(),
            )),
        }
    }

    fn render_rejected_numbering_owner(
        &self,
        owner: usize,
        selected: &[usize],
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let selected = selected.iter().copied().collect::<HashSet<_>>();
        for marker in &selected {
            state.resolved.insert(*marker);
            self.validate_selected_descendants(*marker, state)?;
        }
        let element = &self.elements[owner];
        let declarations = self.relocation_namespaces(owner, destination);
        let current_scope = merged_namespaces(
            &merged_namespaces(destination, &declarations),
            &element.namespace_declarations,
        );
        let retained =
            self.render_retained_owner_children(owner, None, &selected, state, &current_scope)?;
        if retained.is_empty() {
            return Ok(Vec::new());
        }
        let mut output = inject_namespace_declarations(
            &self.source[element.start..element.open_end],
            &element.namespace_declarations,
            &declarations,
        );
        output.extend_from_slice(&retained);
        output.extend_from_slice(&self.source[element.close_start..element.end]);
        Ok(output)
    }

    /// The prior mark `w:rPr` of an older rdocx `w:pPrChange`, and the
    /// paragraph-mark markers of the current mark that the rejection leaves
    /// in place, which go first in the prior mark.
    ///
    /// Those redlines put the prior mark formatting in the prior properties,
    /// where it replaces the current mark formatting. A mark formatting change
    /// left in place has no owner then, so it is refused.
    fn legacy_mark_markers(
        &self,
        owner: usize,
        prior: usize,
        state: &mut RenderState<'_>,
        prior_xml: &[u8],
        destination: &[(String, String)],
    ) -> Result<Option<Vec<u8>>> {
        let mark = |properties: usize| {
            self.elements[properties]
                .children
                .iter()
                .copied()
                .find(|child| self.elements[*child].word && self.elements[*child].local == "rPr")
        };
        let owner_element = &self.elements[owner];
        if !owner_element.word || owner_element.local != "pPr" {
            return Ok(None);
        }
        let (Some(current), Some(_)) = (mark(owner), mark(prior)) else {
            return Ok(None);
        };
        let namespaces = rendered_namespace_scope(prior_xml, destination, Some("rPr"))?;
        let mut markers = Vec::new();
        for child in &self.elements[current].children {
            let rendered = self.render_with_namespaces(*child, state, false, &namespaces)?;
            match &self.elements[*child].revision {
                Some(metadata)
                    if matches!(
                        metadata.kind,
                        RevisionKind::Insertion
                            | RevisionKind::Deletion
                            | RevisionKind::MoveFrom
                            | RevisionKind::MoveTo
                    ) =>
                {
                    markers.extend_from_slice(&rendered);
                }
                Some(metadata)
                    if metadata.kind == RevisionKind::RunPropertyChange
                        && !state.chosen(*child, metadata) =>
                {
                    return Err(Error::Other(
                        "rejecting a paragraph property change whose prior properties hold the \
                         mark formatting cannot keep a mark formatting change"
                            .to_owned(),
                    ));
                }
                _ => {}
            }
        }
        Ok(Some(markers))
    }

    /// Render the children of a property owner that its rejected prior value
    /// does not replace.
    ///
    /// A `w:pPrChange` holds only the prior base paragraph properties, so the
    /// paragraph mark `w:rPr` and the `w:sectPr` stay and resolve their own
    /// revisions. Older rdocx redlines put the prior mark formatting in the
    /// prior properties, and that `w:rPr` replaces the current one, see
    /// [`Self::legacy_mark_markers`]. `prior` holds the children of the prior
    /// value, empty for a change that holds none.
    fn render_retained_owner_children(
        &self,
        owner: usize,
        prior: Option<&[usize]>,
        selected: &HashSet<usize>,
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let element = &self.elements[owner];
        // A complete prior rPr replaces run or paragraph-mark formatting,
        // including opaque children. Independently scoped revision markers
        // remain current children and resolve through the normal selection.
        let replaces_run_properties = prior.is_some() && element.word && element.local == "rPr";
        let mut output = Vec::new();
        for child in &element.children {
            let child_element = &self.elements[*child];
            if replaces_run_properties
                && child_element.revision.is_none()
                && !retained_revision_local(&element.local, &child_element.local)
            {
                continue;
            }
            if let Some(prior) = prior
                && element.word
                && element.local == "pPr"
                && child_element.word
                && matches!(child_element.local.as_str(), "rPr" | "sectPr")
            {
                let replaced = child_element.local == "rPr"
                    && prior.iter().any(|replacement| {
                        self.elements[*replacement].word
                            && self.elements[*replacement].local == "rPr"
                    });
                if !replaced {
                    output.extend_from_slice(&self.render_with_namespaces(
                        *child,
                        state,
                        false,
                        destination,
                    )?);
                }
                continue;
            }
            if !selected.contains(child)
                && (child_element.revision.is_some()
                    || !child_element.word
                    || retained_revision_local(&element.local, &child_element.local)
                    || self.subtree_contains_revision(*child))
            {
                output.extend_from_slice(&self.render_with_namespaces(
                    *child,
                    state,
                    false,
                    destination,
                )?);
            }
        }
        Ok(output)
    }

    fn subtree_contains_revision(&self, index: usize) -> bool {
        self.elements[index].children.iter().any(|child| {
            self.elements[*child].revision.is_some() || self.subtree_contains_revision(*child)
        })
    }

    fn subtree_contains_selected_contextual_marker(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> bool {
        self.elements[index].children.iter().any(|child| {
            self.elements[*child]
                .revision
                .as_ref()
                .is_some_and(|metadata| {
                    matches!(
                        metadata.kind,
                        RevisionKind::Insertion
                            | RevisionKind::Deletion
                            | RevisionKind::MoveFrom
                            | RevisionKind::MoveTo
                    ) && state.chosen(*child, metadata)
                })
                || self.subtree_contains_selected_contextual_marker(*child, state)
        })
    }

    fn owned_rows_all_remove(&self, index: usize, state: &RenderState<'_>) -> bool {
        let mut rows = Vec::new();
        for child in &self.elements[index].children {
            self.collect_owned_rows(*child, &mut rows);
        }
        !rows.is_empty()
            && rows
                .iter()
                .all(|row| self.owner_removes(*row, state) || self.cells_all_remove(*row, state))
    }

    /// Whether the resolution removes owner `index` (a row, a cell) by the
    /// marks of its properties.
    fn owner_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.selected_owner_markers(index, state)
            .iter()
            .any(|marker| {
                let kind = self.elements[*marker]
                    .revision
                    .as_ref()
                    .expect("owner marker is a revision")
                    .kind;
                removes_content(state.resolution, kind)
            })
    }

    /// Whether the resolution removes every cell of row `row`, which then
    /// goes whole rather than stay empty.
    fn cells_all_remove(&self, row: usize, state: &RenderState<'_>) -> bool {
        let cells = self.elements[row]
            .children
            .iter()
            .filter(|child| self.elements[**child].word && self.elements[**child].local == "tc")
            .collect::<Vec<_>>();
        !cells.is_empty() && cells.iter().all(|cell| self.owner_removes(**cell, state))
    }

    /// The paragraphs that the removed mark of `last`, the last paragraph of
    /// a block content control, merges with: after `crossed`, the last
    /// element its chain crossed in its container, the owners that follow in
    /// the story, down into the plain block controls they are (see
    /// `plain_wrapper_control`) and out of the controls that end, across the
    /// tables the resolution removes whole, up to the first paragraph whose
    /// mark stays. The walk stops before a table that stays, preserved XML
    /// or the end of the story, and the last paragraph it took then keeps
    /// its mark. The range markers between the paragraphs it takes join the
    /// merged paragraph where they were crossed (`joins`). A block control
    /// with properties of its own on the way refuses the merge: its
    /// paragraph would leave it.
    fn merge_after_control(
        &self,
        last: usize,
        crossed: usize,
        state: &mut RenderState<'_>,
        joins: &mut HashMap<usize, Vec<usize>>,
    ) -> Result<Vec<usize>> {
        let mut merge = vec![last];
        let mut pending = Vec::new();
        let mut at = crossed;
        while let Some(parent) = self.elements[at].parent {
            let from = self.elements[parent]
                .children
                .iter()
                .position(|child| *child == at)
                .map_or(usize::MAX, |position| position + 1);
            if self.merge_from(parent, from, state, &mut merge, &mut pending, joins)? {
                break;
            }
            // The owners of a block control ran out: go on after the
            // control, never out of the story.
            let container = &self.elements[parent];
            match container.parent {
                Some(control)
                    if container.word
                        && container.local == "sdtContent"
                        && self.story_owner(control) =>
                {
                    at = control
                }
                _ => break,
            }
        }
        Ok(merge.split_off(1))
    }

    /// [`Self::merge_after_control`] over the children of `container` from
    /// `from` on: true when the walk stops.
    fn merge_from(
        &self,
        container: usize,
        from: usize,
        state: &mut RenderState<'_>,
        merge: &mut Vec<usize>,
        pending: &mut Vec<usize>,
        joins: &mut HashMap<usize, Vec<usize>>,
    ) -> Result<bool> {
        let children = &self.elements[container].children;
        for &next in children.get(from..).unwrap_or_default() {
            let element = &self.elements[next];
            if element.word && range_marker(&element.local) {
                pending.push(next);
                continue;
            }
            if !self.story_owner(next) {
                if element.word && matches!(element.local.as_str(), "proofErr" | "sectPr") {
                    continue;
                }
                return Ok(true);
            }
            match element.local.as_str() {
                "p" => {
                    let previous = *merge.last().expect("the merge starts with a paragraph");
                    for marker in pending.drain(..) {
                        joins.entry(previous).or_default().push(marker);
                        state.absorbed.insert(marker);
                    }
                    merge.push(next);
                    if !self.paragraph_mark_removes(next, state) {
                        return Ok(true);
                    }
                }
                "tbl" => {
                    if !self.owned_rows_all_remove(next, state) {
                        return Ok(true);
                    }
                }
                _ => {
                    let content = element.children.iter().copied().find(|child| {
                        self.elements[*child].word && self.elements[*child].local == "sdtContent"
                    });
                    match content {
                        Some(content)
                            if self.block_control_owners(next).is_some()
                                && self.plain_wrapper_control(next) =>
                        {
                            if self.merge_from(content, 0, state, merge, pending, joins)? {
                                return Ok(true);
                            }
                        }
                        _ => {
                            return Err(Error::Other(
                                "cannot remove the last paragraph mark of a block content control: the \
                                 block content control after it has properties of its own (a type, a \
                                 placeholder, a data binding, a building block or a title), and its \
                                 paragraph would have to leave it"
                                    .to_owned(),
                            ));
                        }
                    }
                }
            }
        }
        Ok(false)
    }

    /// Whether a block content control is a plain wrapper, as Google Docs
    /// writes one around a paragraph of a suggestion: its properties hold
    /// nothing but an id, a tag, a lock (which oxoffice keeps and does not
    /// enforce in any edit) and run properties. A merge may take its
    /// paragraphs out of it; a typed, data-bound or titled control, a
    /// building block (a table of contents, a cover page) or one showing a
    /// placeholder keeps them.
    fn plain_wrapper_control(&self, index: usize) -> bool {
        self.elements[index].children.iter().all(|&child| {
            let element = &self.elements[child];
            element.local != "sdtPr"
                || element.children.iter().all(|&property| {
                    let property = &self.elements[property];
                    property.word
                        && matches!(property.local.as_str(), "id" | "tag" | "lock" | "rPr")
                })
        })
    }

    /// The paragraphs, tables and block controls a block content control
    /// holds, in order. `None` for any other element, and for a control
    /// that holds runs, rows, cells or markup between its owners other than
    /// proofing marks and range markers.
    fn block_control_owners(&self, index: usize) -> Option<Vec<usize>> {
        let element = &self.elements[index];
        if !(element.word && element.local == "sdt") {
            return None;
        }
        let content = element.children.iter().copied().find(|child| {
            self.elements[*child].word && self.elements[*child].local == "sdtContent"
        })?;
        let mut owners = Vec::new();
        for &child in &self.elements[content].children {
            let child_element = &self.elements[child];
            if self.story_owner(child) {
                owners.push(child);
            } else if !(child_element.word
                && (child_element.local == "proofErr" || range_marker(&child_element.local)))
            {
                return None;
            }
        }
        Some(owners)
    }

    /// Whether the resolution removes every owner of a block content
    /// control: the mark and the content of each paragraph, every row of
    /// each table, and each nested block control whole. A control whose
    /// last mark goes but whose text stays merges with the paragraph after
    /// it instead (see `merge_after_control`).
    fn control_owners_all_remove(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.block_control_owners(index).is_some_and(|owners| {
            !owners.is_empty()
                && owners
                    .iter()
                    .all(|&owner| match self.elements[owner].local.as_str() {
                        "p" => {
                            self.paragraph_mark_removes(owner, state)
                                && self.paragraph_content_all_removes(owner, state)
                        }
                        "tbl" => self.owned_rows_all_remove(owner, state),
                        _ => self.control_owners_all_remove(owner, state),
                    })
        })
    }

    /// Whether every owner of a block content control goes: removed whole
    /// by the resolution (see `control_owners_all_remove`) or taken by a
    /// merge from before the control (see `merge_after_control`), which
    /// leaves it nothing to hold.
    fn control_owners_all_go(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.block_control_owners(index).is_some_and(|owners| {
            !owners.is_empty()
                && owners.iter().all(|&owner| {
                    state.absorbed.contains(&owner)
                        || match self.elements[owner].local.as_str() {
                            "p" => {
                                self.paragraph_mark_removes(owner, state)
                                    && self.paragraph_content_all_removes(owner, state)
                            }
                            "tbl" => self.owned_rows_all_remove(owner, state),
                            _ => self.control_owners_all_go(owner, state),
                        }
                })
        })
    }

    /// The last paragraph of a block content control whose every other owner
    /// the resolution removes whole, and whose own content, but not its mark,
    /// goes: a control that ended the story, whose change the paragraph
    /// before it carries. That paragraph's merge takes the last paragraph,
    /// and the control goes.
    fn control_last_paragraph_takes_merge(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> Option<usize> {
        let owners = self.block_control_owners(index)?;
        let (&last, others) = owners.split_last()?;
        let siblings = &self.elements[self.elements[index].parent?].children;
        let position = siblings.iter().position(|child| *child == index)?;
        let ends_story = siblings[position + 1..]
            .iter()
            .all(|child| !self.story_owner(*child));
        // Its content goes, which an empty paragraph has none of: an empty
        // control stays, as a table does.
        let holds_content = self.elements[last].children.iter().any(|child| {
            let element = &self.elements[*child];
            !(element.word
                && (matches!(element.local.as_str(), "pPr" | "proofErr")
                    || range_marker(&element.local)))
        });
        (ends_story
            && holds_content
            && self.elements[last].local == "p"
            && !self.paragraph_mark_removes(last, state)
            && self.paragraph_content_all_removes(last, state)
            && others
                .iter()
                .all(|&owner| match self.elements[owner].local.as_str() {
                    "p" => {
                        self.paragraph_mark_removes(owner, state)
                            && self.paragraph_content_all_removes(owner, state)
                    }
                    "tbl" => self.owned_rows_all_remove(owner, state),
                    _ => self.control_owners_all_remove(owner, state),
                }))
        .then_some(last)
    }

    /// Whether the resolution removes every child of a paragraph but its
    /// properties, proofing marks and range markers: each a revision wrapper
    /// it removes, a simple field it retires, or a hyperlink, field, inline
    /// control or other wrapper whose own content all goes.
    fn paragraph_content_all_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.elements[index].children.iter().all(|&child| {
            let element = &self.elements[child];
            element.word && matches!(element.local.as_str(), "pPr" | "proofErr")
                || element.word && range_marker(&element.local)
                || self.inline_content_removes(child, state)
        })
    }

    fn inline_content_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        let element = &self.elements[index];
        if state.retiring_simple_fields.contains(&index)
            || element.revision.as_ref().is_some_and(|metadata| {
                state.chosen(index, metadata) && removes_content(state.resolution, metadata.kind)
            })
        {
            return true;
        }
        element.word
            && matches!(
                element.local.as_str(),
                "hyperlink" | "fldSimple" | "sdt" | "sdtContent" | "smartTag" | "customXml"
            )
            && element.children.iter().all(|&child| {
                let inner = &self.elements[child];
                inner.word
                    && matches!(
                        inner.local.as_str(),
                        "sdtPr" | "sdtEndPr" | "smartTagPr" | "customXmlPr" | "proofErr"
                    )
                    || inner.word && range_marker(&inner.local)
                    || self.inline_content_removes(child, state)
            })
    }

    /// Resolve a block content control that goes whole, into the range
    /// markers it leaves at block level where it was (see
    /// `render_left_markers`). Its paragraphs go whole (see
    /// `collect_removed_paragraph_markers`).
    fn render_removed_control(&self, index: usize, state: &mut RenderState<'_>) -> Result<Vec<u8>> {
        let (mut markers, ends) = self.render_control_markers(index, None, state)?;
        markers.extend_from_slice(&ends);
        Ok(markers)
    }

    /// [`Self::render_removed_control`] for a control whose paragraph
    /// `merged`, if any, a merge takes elsewhere: the range starts it leaves,
    /// then the range ends, so that writing the starts before and the ends
    /// after other content never ends a range before it starts.
    fn render_control_markers(
        &self,
        index: usize,
        merged: Option<usize>,
        state: &mut RenderState<'_>,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        // The owners that go whole with the control, nested controls whole.
        let group = self.elements[index]
            .children
            .iter()
            .filter(|child| {
                self.elements[**child].word && self.elements[**child].local == "sdtContent"
            })
            .flat_map(|content| &self.elements[*content].children)
            .filter(|owner| {
                self.story_owner(**owner)
                    && Some(**owner) != merged
                    && !state.absorbed.contains(*owner)
            })
            .map(|owner| self.elements[*owner].start..self.elements[*owner].end)
            .collect::<Vec<_>>();
        let mut markers = Vec::new();
        self.collect_removed_control_markers(index, merged, state, &group, &mut markers)?;
        self.render_left_markers(markers, state)
    }

    /// Whether the element at `index` is a comment range marker whose
    /// comment goes whole with `group` (see `comment_goes_whole`).
    fn comment_marker_goes(
        &self,
        index: usize,
        state: &RenderState<'_>,
        group: &[Range<usize>],
    ) -> bool {
        matches!(
            self.elements[index].local.as_str(),
            "commentRangeStart" | "commentRangeEnd"
        ) && self
            .element_id(index)
            .is_some_and(|id| self.comment_goes_whole(&id, state, group))
    }

    /// Render the range markers that content removed whole leaves, split
    /// into starts and ends. A bookmark whose both ends it holds goes with
    /// it, as Word drops a bookmark whose whole range is deleted (a
    /// heading's `_Toc` bookmark, `_GoBack`); every other marker stays, so
    /// that a bookmark, comment or permission range that only starts or
    /// ends in it keeps both ends.
    fn render_left_markers(
        &self,
        markers: Vec<usize>,
        state: &mut RenderState<'_>,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        let bookmark_ids = |local: &str| -> HashSet<String> {
            markers
                .iter()
                .filter(|marker| self.elements[**marker].local == local)
                .filter_map(|marker| self.element_id(*marker))
                .collect()
        };
        let enclosed = bookmark_ids("bookmarkStart")
            .intersection(&bookmark_ids("bookmarkEnd"))
            .cloned()
            .collect::<HashSet<_>>();
        let (mut starts, mut ends) = (Vec::new(), Vec::new());
        for marker in markers {
            let element = &self.elements[marker];
            if matches!(element.local.as_str(), "bookmarkStart" | "bookmarkEnd")
                && self
                    .element_id(marker)
                    .is_some_and(|id| enclosed.contains(&id))
            {
                continue;
            }
            let rendered = self.render(marker, state, false)?;
            if element.local.ends_with("End") {
                ends.extend_from_slice(&rendered);
            } else {
                starts.extend_from_slice(&rendered);
            }
        }
        Ok((starts, ends))
    }

    /// The range markers of a block content control that goes whole, in
    /// order, its paragraphs going whole with the owners in `group` (see
    /// `collect_removed_paragraph_markers`).
    fn collect_removed_control_markers(
        &self,
        index: usize,
        merged: Option<usize>,
        state: &mut RenderState<'_>,
        group: &[Range<usize>],
        markers: &mut Vec<usize>,
    ) -> Result<()> {
        let refusal = || {
            Error::Other(
                "a content control removed whole requires its paragraphs to keep no content"
                    .to_owned(),
            )
        };
        let content = self.elements[index].children.iter().copied().find(|child| {
            self.elements[*child].word && self.elements[*child].local == "sdtContent"
        });
        for &child in content.map_or(&[][..], |content| &self.elements[content].children[..]) {
            let element = &self.elements[child];
            if Some(child) == merged || state.absorbed.contains(&child) {
                continue;
            }
            match element.local.as_str() {
                "p" if element.word => {
                    if !self.collect_removed_paragraph_markers(child, state, group, markers)? {
                        return Err(refusal());
                    }
                }
                "tbl" if element.word => {
                    self.render(child, state, false)?;
                }
                "sdt" if element.word => {
                    self.collect_removed_control_markers(child, None, state, group, markers)?
                }
                local
                    if element.word
                        && range_marker(local)
                        && !self.comment_marker_goes(child, state, group) =>
                {
                    markers.push(child)
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Resolve a paragraph the resolution removes whole, mark and content,
    /// into the range markers it leaves, in order: false when anything else
    /// of it would stay but its properties and proofing marks. An inline
    /// content control, hyperlink, smart tag or custom XML element left with
    /// nothing inside (see `inline_content_removes`) goes with it, as Google
    /// Docs wraps the runs of a suggestion and the start of a comment in
    /// inline controls; so do the comment range markers that content it
    /// removes keeps (see `surviving_comment_marks`). A comment whose every
    /// marker and reference goes with `group`, the content removed whole with
    /// this paragraph, or with the revisions removed in it, goes whole.
    fn collect_removed_paragraph_markers(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        group: &[Range<usize>],
        markers: &mut Vec<usize>,
    ) -> Result<bool> {
        let element = &self.elements[index];
        let mut cursor = element.open_end;
        for &child in &element.children {
            let inner = &self.elements[child];
            if !self.source[cursor..inner.start]
                .iter()
                .all(u8::is_ascii_whitespace)
            {
                return Ok(false);
            }
            cursor = inner.end;
            let removed_revision = self.semantic_element(child)
                && inner.revision.as_ref().is_some_and(|metadata| {
                    state.chosen(child, metadata)
                        && removes_content(state.resolution, metadata.kind)
                });
            if inner.word && inner.local == "proofErr" {
                continue;
            }
            if inner.word
                && matches!(
                    inner.local.as_str(),
                    "pPr" | "sdtPr" | "sdtEndPr" | "smartTagPr" | "customXmlPr"
                )
            {
                self.validate_selected_descendants(child, state)?;
            } else if inner.word && range_marker(&inner.local) {
                if !self.comment_marker_goes(child, state, group) {
                    markers.push(child);
                }
            } else if removed_revision {
                if self.render(child, state, false)?.is_empty() {
                    continue;
                }
                // Only comment range markers may stay of it: a reference
                // run or a custody pair needs a paragraph.
                if state
                    .custody_pairs
                    .iter()
                    .any(|pair| pair.start < inner.end && inner.start < pair.end)
                {
                    return Ok(false);
                }
                let whole = self.comments_going_whole(child, state, group);
                let mut marks = Vec::new();
                for &descendant in &inner.children {
                    self.surviving_comment_marks(descendant, &whole, &mut marks);
                }
                if !marks
                    .iter()
                    .all(|mark| range_marker(&self.elements[*mark].local))
                {
                    return Ok(false);
                }
                markers.extend(marks);
            } else if inner.word
                && matches!(
                    inner.local.as_str(),
                    "sdt" | "sdtContent" | "hyperlink" | "smartTag" | "customXml"
                )
                && self.inline_content_removes(child, state)
            {
                if !self.collect_removed_paragraph_markers(child, state, group, markers)? {
                    return Ok(false);
                }
            } else if !self.render(child, state, false)?.is_empty() {
                return Ok(false);
            }
        }
        Ok(element.empty
            || self.source[cursor..element.close_start]
                .iter()
                .all(u8::is_ascii_whitespace))
    }

    /// Whether the resolution removes every child of a hyperlink, each a
    /// revision wrapper, which would leave the hyperlink empty. Word reads a
    /// hyperlink as a field, and an empty one shows nothing.
    fn owned_content_all_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        let children = &self.elements[index].children;
        !children.is_empty()
            && children.iter().all(|child| {
                state.retiring_simple_fields.contains(child)
                    || self.elements[*child]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| {
                            state.chosen(*child, metadata)
                                && removes_content(state.resolution, metadata.kind)
                        })
            })
    }

    fn collect_owned_rows(&self, index: usize, rows: &mut Vec<usize>) {
        let element = &self.elements[index];
        if element.word && element.local == "tbl" {
            return;
        }
        if element.word && element.local == "tr" {
            rows.push(index);
            return;
        }
        for child in &element.children {
            self.collect_owned_rows(*child, rows);
        }
    }

    /// Whether the resolution selects revision `index`. A table grid change
    /// with no author, as Word and Google Docs write it, goes with its
    /// table's property change, as well as by its id or with every change.
    fn selects(&self, index: usize, metadata: &RevisionMetadata, state: &RenderState<'_>) -> bool {
        if state.chosen(index, metadata) {
            return true;
        }
        // Not for the ids a caller names, as comparison names its own: those
        // are exactly the changes it means.
        if metadata.kind != RevisionKind::TableGridChange
            || !metadata.author.is_empty()
            || matches!(state.scope, RevisionScope::Ids(_))
        {
            return false;
        }
        let table = self.elements[index]
            .parent
            .and_then(|grid| self.elements[grid].parent);
        table.is_some_and(|table| {
            self.elements[table]
                .children
                .iter()
                .filter(|child| {
                    self.elements[**child].word && self.elements[**child].local == "tblPr"
                })
                .flat_map(|properties| &self.elements[*properties].children)
                .any(|&change| {
                    self.elements[change]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| {
                            metadata.kind == RevisionKind::TablePropertyChange
                                && state.chosen(change, metadata)
                        })
                })
        })
    }

    fn prior_property(&self, change: usize, kind: RevisionKind) -> Result<Option<usize>> {
        let Some(expected) = property_owner_local(kind) else {
            return Err(Error::Other(
                "selected revision is not a property change".to_owned(),
            ));
        };
        let element = &self.elements[change];
        // LibreOffice writes a change with no prior value where Word writes
        // an empty one; both mean the owner had no properties before.
        if element.children.is_empty()
            && (element.empty
                || self.source[element.open_end..element.close_start]
                    .iter()
                    .all(u8::is_ascii_whitespace))
        {
            return Ok(None);
        }
        let children = &element.children;
        if children.len() != 1 {
            return Err(Error::Other(format!(
                "selected property revision requires exactly one prior w:{expected} value"
            )));
        }
        children
            .first()
            .copied()
            .filter(|prior| self.elements[*prior].word && self.elements[*prior].local == expected)
            .map(Some)
            .ok_or_else(|| {
                Error::Other(format!(
                    "selected property revision requires a prior w:{expected} value"
                ))
            })
    }

    /// The empty prior value of a property owner whose change holds none,
    /// as Word writes it: the owner's name with no attribute or child.
    fn empty_prior_xml(&self, owner: usize) -> Vec<u8> {
        format!("<{}/>", self.elements[owner].name).into_bytes()
    }

    fn selected_owner_markers(&self, index: usize, state: &RenderState<'_>) -> Vec<usize> {
        let owner = &self.elements[index];
        let property_local = match owner.local.as_str() {
            "r" => "rPr",
            "tr" => "trPr",
            "tc" => "tcPr",
            "numPr" => "numPr",
            _ => return Vec::new(),
        };
        let property = if owner.local == "numPr" {
            index
        } else {
            let Some(property) = owner.children.iter().find(|child| {
                self.elements[**child].word && self.elements[**child].local == property_local
            }) else {
                return Vec::new();
            };
            *property
        };
        self.elements[property]
            .children
            .iter()
            .filter_map(|child| {
                let metadata = self.elements[*child].revision.as_ref()?;
                (matches!(
                    metadata.kind,
                    RevisionKind::Insertion
                        | RevisionKind::Deletion
                        | RevisionKind::MoveFrom
                        | RevisionKind::MoveTo
                        | RevisionKind::CellInsertion
                        | RevisionKind::CellDeletion
                ) && state.chosen(*child, metadata))
                .then_some(*child)
            })
            .collect()
    }

    fn is_contextual_marker(&self, index: usize) -> bool {
        self.elements[index].parent.is_some_and(|parent| {
            matches!(
                self.elements[parent].local.as_str(),
                "rPr" | "trPr" | "tcPr" | "numPr"
            )
        })
    }

    fn validate_selected_descendants(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
    ) -> Result<()> {
        let discarded = std::mem::replace(&mut state.discarded, true);
        let validated = self.elements[index]
            .children
            .iter()
            .try_for_each(|child| self.render(*child, state, false).map(drop));
        state.discarded = discarded;
        validated
    }

    fn paragraph_mark_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.paragraph_markers(index, state).iter().any(|marker| {
            let kind = self.elements[*marker]
                .revision
                .as_ref()
                .expect("paragraph marker is a revision")
                .kind;
            removes_content(state.resolution, kind)
        })
    }

    fn paragraph_markers(&self, index: usize, state: &RenderState<'_>) -> Vec<usize> {
        let paragraph = &self.elements[index];
        let Some(properties) = paragraph
            .children
            .iter()
            .find(|child| self.elements[**child].word && self.elements[**child].local == "pPr")
        else {
            return Vec::new();
        };
        let Some(run_properties) = self.elements[*properties]
            .children
            .iter()
            .find(|child| self.elements[**child].word && self.elements[**child].local == "rPr")
        else {
            return Vec::new();
        };
        self.elements[*run_properties]
            .children
            .iter()
            .filter_map(|child| {
                let metadata = self.elements[*child].revision.as_ref()?;
                (matches!(
                    metadata.kind,
                    RevisionKind::Insertion
                        | RevisionKind::Deletion
                        | RevisionKind::MoveFrom
                        | RevisionKind::MoveTo
                ) && state.chosen(*child, metadata))
                .then_some(*child)
            })
            .collect()
    }

    /// A paragraph, table or block content control: an owner a story holds,
    /// rather than its section properties or markup around owners.
    fn story_owner(&self, index: usize) -> bool {
        let element = &self.elements[index];
        self.semantic_element(index)
            && element.word
            && matches!(element.local.as_str(), "p" | "tbl" | "sdt")
    }

    /// Whether the paragraphs from child `position` of `parent` to the end
    /// of the body can go: the owner before them, past the tables and block
    /// controls this resolution removes whole, is a table or control it
    /// keeps, or such an owner was crossed, among them (`crossed`) or before
    /// them, so that the body ends with whatever came before it.
    fn body_end_goes(
        &self,
        parent: &XmlElement,
        position: usize,
        mut crossed: bool,
        state: &RenderState<'_>,
    ) -> bool {
        for &child in parent.children[..position].iter().rev() {
            if !self.story_owner(child) {
                continue;
            }
            let element = &self.elements[child];
            if element.local == "tbl" && self.owned_rows_all_remove(child, state)
                || element.local == "sdt" && self.control_owners_all_remove(child, state)
            {
                crossed = true;
                continue;
            }
            return matches!(element.local.as_str(), "tbl" | "sdt") || crossed;
        }
        crossed
    }

    /// Resolve paragraphs whose marks are removed next to a table or block
    /// content control that stays, before it or ending the body after it,
    /// or ending the body after one that goes, and which go, into the range
    /// markers they leave at block level where they were (see
    /// `collect_removed_paragraph_markers`): the starts, then the ends.
    fn render_removed_paragraphs(
        &self,
        paragraphs: &[usize],
        state: &mut RenderState<'_>,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        let group = paragraphs
            .iter()
            .map(|paragraph| self.elements[*paragraph].start..self.elements[*paragraph].end)
            .collect::<Vec<_>>();
        let mut markers = Vec::new();
        for paragraph in paragraphs {
            if !self.collect_removed_paragraph_markers(*paragraph, state, &group, &mut markers)? {
                return Err(Error::Other(
                    "a paragraph that goes whole with its mark must keep no content but range markers: a comment \
                     reference or a field it holds needs a paragraph"
                        .to_owned(),
                ));
            }
        }
        self.render_left_markers(markers, state)
    }

    fn render_merged_paragraphs(
        &self,
        paragraphs: &[usize],
        joins: &HashMap<usize, Vec<usize>>,
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let current = paragraphs[0];
        let next = *paragraphs.last().expect("paragraph chain exists");
        let current_element = &self.elements[current];
        let next_element = &self.elements[next];
        let declarations = self.relocation_namespaces(current, destination);
        let current_scope = merged_namespaces(
            &merged_namespaces(destination, &declarations),
            &current_element.namespace_declarations,
        );
        let mut output = inject_namespace_declarations(
            &self.source[current_element.start..current_element.open_end],
            &current_element.namespace_declarations,
            &declarations,
        );
        // Comparison leaves keep their place in the merged paragraph.
        if let Some(properties) = next_element
            .children
            .iter()
            .find(|child| self.elements[**child].word && self.elements[**child].local == "pPr")
        {
            let leaf_mark = state.leaf_updates.len();
            let rendered =
                self.render_with_namespaces(*properties, state, false, &current_scope)?;
            state.shift_leaves(leaf_mark, output.len());
            output.extend_from_slice(&rendered);
        }
        for paragraph in paragraphs {
            for child in &self.elements[*paragraph].children {
                let child_element = &self.elements[*child];
                if child_element.word && child_element.local == "pPr" {
                    if *paragraph != next {
                        self.validate_selected_descendants(*child, state)?;
                    }
                } else {
                    let leaf_mark = state.leaf_updates.len();
                    let rendered =
                        self.render_with_namespaces(*child, state, false, &current_scope)?;
                    state.shift_leaves(leaf_mark, output.len());
                    output.extend_from_slice(&rendered);
                }
            }
            for marker in joins.get(paragraph).into_iter().flatten() {
                output.extend_from_slice(&self.render_with_namespaces(
                    *marker,
                    state,
                    false,
                    &current_scope,
                )?);
            }
        }
        output.extend_from_slice(&self.source[current_element.close_start..current_element.end]);
        Ok(output)
    }
}

fn rendered_namespace_scope(
    xml: &[u8],
    destination: &[(String, String)],
    local: Option<&str>,
) -> Result<NamespaceDeclarations> {
    if xml.is_empty() {
        return Ok(destination.to_vec());
    }
    let tree = XmlTree::parse_in_scope(xml, &destination.iter().cloned().collect())?;
    let index = match local {
        Some(local) => tree.direct_word_child(tree.root, local)?,
        None => tree.root,
    };
    Ok(merged_namespaces(destination, &tree.source_scope(index)))
}

fn push_element(
    elements: &mut Vec<XmlElement>,
    stack: &[usize],
    start: &BytesStart<'_>,
    scope: &NamespaceScope,
    namespace_declarations: NamespaceDeclarations,
    offset: usize,
    end: usize,
    empty: bool,
) -> Result<usize> {
    let name = std::str::from_utf8(start.name().as_ref())
        .map_err(|error| Error::Other(error.to_string()))?
        .to_owned();
    let local = std::str::from_utf8(start.local_name().as_ref())
        .map_err(|error| Error::Other(error.to_string()))?
        .to_owned();
    let word = element_namespace(&name, scope) == Some(WORD_NS);
    let parent = stack.last().copied();
    let mut modeled = (word && local == "txbxContent")
        || parent.map_or(
            word && matches!(
                local.as_str(),
                "document" | "hdr" | "ftr" | "comments" | "footnotes" | "endnotes"
            ),
            |parent| modeled_child(&elements[parent], word, &local),
        );
    if word && local == "fldSimple" {
        modeled = parent.is_some_and(|index| {
            let parent = &elements[index];
            parent.modeled
                && parent.word
                && match parent.local.as_str() {
                    "p" | "fldSimple" | "hyperlink" => true,
                    "sdtContent" => inline_field_control_owner(elements, index),
                    _ => false,
                }
        });
    }
    let revision = modeled
        .then(|| revision_metadata(start, &local, scope))
        .transpose()?
        .flatten();
    if modeled && is_revision_local(&local) && revision.is_none() {
        modeled = false;
    }
    let mut snapshot_field_marker = None;
    if word
        && local == "fldChar"
        && parent.is_some_and(|parent| elements[parent].word && elements[parent].local == "r")
    {
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
            let key = std::str::from_utf8(attribute.key.as_ref())
                .map_err(|error| Error::Other(error.to_string()))?;
            if let Some((prefix, "fldCharType")) = key.split_once(':')
                && scope.get(prefix).is_some_and(|uri| uri == WORD_NS)
            {
                if snapshot_field_marker.is_some() {
                    snapshot_field_marker = Some(String::new());
                    break;
                }
                snapshot_field_marker = match attribute
                    .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
                {
                    Ok(value) => Some(value.into_owned()),
                    Err(error) if parent.is_some_and(|parent| elements[parent].modeled) => {
                        return Err(xml_error(error));
                    }
                    // Read-only observations do not add resolver errors for an
                    // otherwise opaque run. Its existing admission stays intact.
                    Err(_) => None,
                };
            }
        }
    }
    let index = elements.len();
    elements.push(XmlElement {
        start: offset,
        open_end: end,
        close_start: end,
        end,
        name,
        local,
        word,
        modeled,
        empty,
        parent,
        children: Vec::new(),
        revision,
        namespace_declarations,
        field_marker: parent
            .filter(|parent| elements[*parent].modeled)
            .and(snapshot_field_marker.clone()),
        snapshot_field_marker,
        snapshot_scalar: String::new(),
    });
    if let Some(parent) = parent {
        elements[parent].children.push(index);
    }
    Ok(index)
}

fn element_scope(
    start: &BytesStart<'_>,
    inherited: &NamespaceScope,
) -> Result<(NamespaceScope, NamespaceDeclarations)> {
    let mut scope = inherited.clone();
    let mut declarations = Vec::new();
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        let key = std::str::from_utf8(attribute.key.as_ref())
            .map_err(|error| Error::Other(error.to_string()))?;
        if key == "xmlns" || key.starts_with("xmlns:") {
            let prefix = key.strip_prefix("xmlns:").unwrap_or("").to_owned();
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
                .map_err(xml_error)?
                .into_owned();
            scope.insert(prefix.clone(), value.clone());
            declarations.push((prefix, value));
        }
    }
    Ok((scope, declarations))
}

fn inline_field_control_owner(elements: &[XmlElement], mut index: usize) -> bool {
    loop {
        let element = &elements[index];
        if !element.modeled || !element.word {
            return false;
        }
        match element.local.as_str() {
            "p" | "fldSimple" | "hyperlink" => return true,
            "sdt" | "sdtContent" | "ins" | "del" | "moveFrom" | "moveTo" => {}
            _ => return false,
        }
        let Some(parent) = element.parent else {
            return false;
        };
        index = parent;
    }
}

fn modeled_child(parent: &XmlElement, word: bool, local: &str) -> bool {
    if !parent.modeled || !word {
        return false;
    }
    match parent.local.as_str() {
        "document" => local == "body",
        "body" => matches!(local, "p" | "tbl" | "sdt" | "sectPr"),
        "hdr" | "ftr" | "comment" | "footnote" | "endnote" | "txbxContent" => {
            matches!(local, "p" | "tbl" | "sdt")
        }
        "comments" => local == "comment",
        "footnotes" => local == "footnote",
        "endnotes" => local == "endnote",
        "p" => matches!(
            local,
            "pPr" | "r" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
        ),
        "hyperlink" => matches!(local, "r" | "ins" | "del" | "moveFrom" | "moveTo"),
        "fldSimple" => matches!(
            local,
            "r" | "fldSimple" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
        ),
        "pPr" => matches!(local, "rPr" | "numPr" | "sectPr" | "pPrChange"),
        "r" => local == "rPr",
        "rPr" => matches!(local, "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange"),
        "tbl" => matches!(local, "tblPr" | "tblGrid" | "tr" | "sdt"),
        "tblPr" => local == "tblPrChange",
        "tblGrid" => local == "tblGridChange",
        "tr" => matches!(local, "tblPrEx" | "trPr" | "tc" | "sdt"),
        "tblPrEx" => local == "tblPrExChange",
        "trPr" => matches!(local, "ins" | "del" | "moveFrom" | "moveTo" | "trPrChange"),
        "tc" => matches!(local, "tcPr" | "p" | "tbl" | "sdt"),
        "tcPr" => matches!(local, "tcPrChange" | "cellIns" | "cellDel"),
        "sdt" => matches!(local, "sdtPr" | "sdtContent"),
        "sdtContent" => matches!(
            local,
            "p" | "tbl"
                | "tr"
                | "tc"
                | "r"
                | "sdt"
                | "ins"
                | "del"
                | "moveFrom"
                | "moveTo"
                | "rPrChange"
                | "pPrChange"
                | "tblPrChange"
                | "sectPrChange"
        ),
        "sectPr" => local == "sectPrChange",
        "numPr" => matches!(local, "ins" | "numberingChange"),
        "ins" | "del" | "moveFrom" | "moveTo" => matches!(
            local,
            "r" | "hyperlink" | "ins" | "del" | "moveFrom" | "moveTo"
        ),
        "rPrChange" | "pPrChange" | "tblPrChange" | "sectPrChange" => false,
        _ => false,
    }
}

fn merged_namespaces(
    inherited: &[(String, String)],
    local: &[(String, String)],
) -> Vec<(String, String)> {
    let mut merged = inherited.to_vec();
    for (prefix, value) in local {
        if let Some((_, existing)) = merged.iter_mut().find(|(name, _)| name == prefix) {
            *existing = value.clone();
        } else {
            merged.push((prefix.clone(), value.clone()));
        }
    }
    merged
}

/// Insert children at the actual direct Word property owner, keeping its QName.
fn insert_first_children(
    xml: &[u8],
    local: &str,
    children: &[u8],
    destination: &[(String, String)],
) -> Result<Vec<u8>> {
    let tree = XmlTree::parse_in_scope(xml, &destination.iter().cloned().collect())?;
    let index = tree.direct_word_child(tree.root, local)?;
    let element = &tree.elements[index];
    let mut output = Vec::with_capacity(xml.len() + children.len() + element.name.len() + 3);
    if element.empty {
        let tag = oxoffice_core::xml_element::start_tag(&xml[element.start..])?;
        output.extend_from_slice(&xml[..element.start + tag.attributes_end]);
        output.push(b'>');
        output.extend_from_slice(children);
        output.extend_from_slice(format!("</{}>", element.name).as_bytes());
    } else {
        output.extend_from_slice(&xml[..element.open_end]);
        output.extend_from_slice(children);
    }
    output.extend_from_slice(&xml[element.open_end..]);
    Ok(output)
}

/// `children` written first in the root element of `element_xml`.
fn prepend_children_to_element(element_xml: &[u8], children: &[u8]) -> Result<Vec<u8>> {
    let tag = oxoffice_core::xml_element::start_tag(element_xml)?;
    let close = element_xml[tag.attributes_end..]
        .iter()
        .position(|byte| *byte == b'>')
        .map(|at| tag.attributes_end + at)
        .ok_or_else(|| Error::Other("property owner XML has no start tag end".to_owned()))?;
    let mut output = Vec::with_capacity(element_xml.len() + children.len() + tag.name.len() + 3);
    if tag.self_closing {
        output.extend_from_slice(&element_xml[..tag.attributes_end]);
        output.push(b'>');
        output.extend_from_slice(children);
        output.extend_from_slice(format!("</{}>", tag.name).as_bytes());
    } else {
        output.extend_from_slice(&element_xml[..=close]);
        output.extend_from_slice(children);
    }
    output.extend_from_slice(&element_xml[close + 1..]);
    Ok(output)
}

fn append_children_to_element(element_xml: &[u8], children: &[u8]) -> Result<Vec<u8>> {
    if children.is_empty() {
        return Ok(element_xml.to_vec());
    }

    let mut reader = Reader::from_reader(element_xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(_) => {
                depth += 1;
            }
            Event::Empty(_) if depth == 0 => {
                let mut output = element_xml[..before].to_vec();
                output.extend(
                    oxoffice_core::xml_element::replace_content(&element_xml[before..], children)?
                        .0,
                );
                return Ok(output);
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let mut output = element_xml[..before].to_vec();
                    output.extend_from_slice(children);
                    output.extend_from_slice(&element_xml[before..]);
                    return Ok(output);
                }
            }
            Event::Eof => {
                return Err(Error::Other(
                    "property XML ended before its root element closed".to_owned(),
                ));
            }
            _ => {}
        }
        buffer.clear();
    }
}

fn retained_revision_local(owner: &str, child: &str) -> bool {
    match owner {
        "pPr" => child == "pPrChange",
        "rPr" => matches!(child, "rPrChange" | "ins" | "del"),
        "tblPr" => child == "tblPrChange",
        // A section's references are not in its old value (`CT_SectPrBase`):
        // they stay, as Word keeps them.
        "sectPr" => matches!(
            child,
            "sectPrChange" | "headerReference" | "footerReference"
        ),
        "numPr" => matches!(child, "ins" | "numberingChange"),
        "trPr" => matches!(child, "trPrChange" | "ins" | "del"),
        "tcPr" => matches!(child, "tcPrChange" | "cellIns" | "cellDel"),
        "tblPrEx" => child == "tblPrExChange",
        "tblGrid" => child == "tblGridChange",
        _ => false,
    }
}

fn inject_namespace_declarations(
    open: &[u8],
    local: &[(String, String)],
    promoted: &[(String, String)],
) -> Vec<u8> {
    let missing = promoted
        .iter()
        .filter(|(prefix, _)| !local.iter().any(|(name, _)| name == prefix))
        .collect::<Vec<_>>();
    if missing.is_empty() {
        return open.to_vec();
    }

    let insertion =
        oxoffice_core::xml_element::start_tag(open).map_or(open.len(), |tag| tag.attributes_end);
    let mut output = Vec::with_capacity(open.len() + missing.len() * 24);
    output.extend_from_slice(&open[..insertion]);
    for (prefix, value) in missing {
        if prefix.is_empty() {
            output.extend_from_slice(b" xmlns=\"");
        } else {
            output.extend_from_slice(b" xmlns:");
            output.extend_from_slice(prefix.as_bytes());
            output.extend_from_slice(b"=\"");
        }
        write_xml_attribute_value(&mut output, value);
        output.push(b'"');
    }
    output.extend_from_slice(&open[insertion..]);
    output
}

fn write_xml_attribute_value(output: &mut Vec<u8>, value: &str) {
    for byte in value.bytes() {
        match byte {
            b'&' => output.extend_from_slice(b"&amp;"),
            b'<' => output.extend_from_slice(b"&lt;"),
            b'"' => output.extend_from_slice(b"&quot;"),
            b'\r' => output.extend_from_slice(b"&#xD;"),
            b'\n' => output.extend_from_slice(b"&#xA;"),
            b'\t' => output.extend_from_slice(b"&#x9;"),
            _ => output.push(byte),
        }
    }
}

fn element_namespace<'a>(name: &str, scope: &'a NamespaceScope) -> Option<&'a str> {
    let prefix = name.split_once(':').map(|(prefix, _)| prefix).unwrap_or("");
    scope.get(prefix).map(String::as_str)
}

fn revision_metadata(
    start: &BytesStart<'_>,
    local: &str,
    scope: &NamespaceScope,
) -> Result<Option<RevisionMetadata>> {
    let kind = match local {
        "ins" => RevisionKind::Insertion,
        "del" => RevisionKind::Deletion,
        "moveFrom" => RevisionKind::MoveFrom,
        "moveTo" => RevisionKind::MoveTo,
        "rPrChange" => RevisionKind::RunPropertyChange,
        "pPrChange" => RevisionKind::ParagraphPropertyChange,
        "tblPrChange" => RevisionKind::TablePropertyChange,
        "sectPrChange" => RevisionKind::SectionPropertyChange,
        "trPrChange" => RevisionKind::RowPropertyChange,
        "tcPrChange" => RevisionKind::CellPropertyChange,
        "tblPrExChange" => RevisionKind::TablePropertyExceptionChange,
        "tblGridChange" => RevisionKind::TableGridChange,
        "numberingChange" => RevisionKind::NumberingChange,
        "cellIns" => RevisionKind::CellInsertion,
        "cellDel" => RevisionKind::CellDeletion,
        _ => return Ok(None),
    };
    let mut id = None;
    let mut author = None;
    let mut timestamp = None;
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        let key = std::str::from_utf8(attribute.key.as_ref())
            .map_err(|error| Error::Other(error.to_string()))?;
        let Some((prefix, local)) = key.split_once(':') else {
            continue;
        };
        if scope.get(prefix).map(String::as_str) != Some(WORD_NS) {
            continue;
        }
        let value = attribute
            .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
            .map_err(xml_error)?
            .into_owned();
        match local {
            "id" => id = value.parse().ok(),
            "author" => author = Some(value),
            "date" => timestamp = Some(value),
            _ => {}
        }
    }
    // Word writes a table grid change with an id alone, as Google Docs does.
    let author = author.or_else(|| (kind == RevisionKind::TableGridChange).then(String::new));
    Ok(id.zip(author).map(|(id, author)| RevisionMetadata {
        kind,
        id,
        author,
        timestamp,
    }))
}

/// Whether a WordprocessingML element of this local name is a tracked change
/// or a move range mark, whose `w:id` is an annotation id: the ones the
/// resolver models and the ones it keeps as written.
pub(crate) fn is_annotation_revision(local: &[u8]) -> bool {
    matches!(
        local,
        b"ins"
            | b"del"
            | b"moveFrom"
            | b"moveTo"
            | b"rPrChange"
            | b"pPrChange"
            | b"tblPrChange"
            | b"tblPrExChange"
            | b"tblGridChange"
            | b"trPrChange"
            | b"tcPrChange"
            | b"sectPrChange"
            | b"numberingChange"
            | b"cellIns"
            | b"cellDel"
            | b"cellMerge"
            | b"moveFromRangeStart"
            | b"moveFromRangeEnd"
            | b"moveToRangeStart"
            | b"moveToRangeEnd"
            | b"customXmlInsRangeStart"
            | b"customXmlInsRangeEnd"
            | b"customXmlDelRangeStart"
            | b"customXmlDelRangeEnd"
            | b"customXmlMoveFromRangeStart"
            | b"customXmlMoveFromRangeEnd"
            | b"customXmlMoveToRangeStart"
            | b"customXmlMoveToRangeEnd"
    )
}

fn is_revision_local(local: &str) -> bool {
    matches!(
        local,
        "ins"
            | "del"
            | "moveFrom"
            | "moveTo"
            | "rPrChange"
            | "pPrChange"
            | "tblPrChange"
            | "sectPrChange"
    )
}

fn is_property_change(kind: RevisionKind) -> bool {
    property_owner_local(kind).is_some()
}

/// The property owner a property change of this kind sits in, which its
/// old value replaces when it is rejected.
fn property_owner_local(kind: RevisionKind) -> Option<&'static str> {
    Some(match kind {
        RevisionKind::RunPropertyChange => "rPr",
        RevisionKind::ParagraphPropertyChange => "pPr",
        RevisionKind::TablePropertyChange => "tblPr",
        RevisionKind::SectionPropertyChange => "sectPr",
        RevisionKind::RowPropertyChange => "trPr",
        RevisionKind::CellPropertyChange => "tcPr",
        RevisionKind::TablePropertyExceptionChange => "tblPrEx",
        RevisionKind::TableGridChange => "tblGrid",
        _ => return None,
    })
}

fn keeps_content(resolution: Resolution, kind: RevisionKind) -> bool {
    !removes_content(resolution, kind)
}

/// A comment range marker or comment reference.
fn is_comment_marker(local: &str) -> bool {
    matches!(
        local,
        "commentRangeStart" | "commentRangeEnd" | "commentReference"
    )
}

/// A bookmark, comment or permission range marker, which may stand at block
/// level as well as in a paragraph.
fn range_marker(local: &str) -> bool {
    matches!(
        local,
        "bookmarkStart"
            | "bookmarkEnd"
            | "commentRangeStart"
            | "commentRangeEnd"
            | "permStart"
            | "permEnd"
            // A move's range ends at body level after its last paragraph, as
            // Word writes it (W7).
            | "moveFromRangeStart"
            | "moveFromRangeEnd"
            | "moveToRangeStart"
            | "moveToRangeEnd"
    )
}

fn removes_content(resolution: Resolution, kind: RevisionKind) -> bool {
    match resolution {
        Resolution::Accept => matches!(
            kind,
            RevisionKind::Deletion | RevisionKind::MoveFrom | RevisionKind::CellDeletion
        ),
        Resolution::Reject => matches!(
            kind,
            RevisionKind::Insertion | RevisionKind::MoveTo | RevisionKind::CellInsertion
        ),
    }
}

fn rename_element(raw: &[u8], qualified_name: &str, local: &str) -> Vec<u8> {
    let replacement = qualified_name
        .split_once(':')
        .map(|(prefix, _)| format!("{prefix}:{local}"))
        .unwrap_or_else(|| local.to_owned());
    let mut output = raw.to_vec();
    let Some(position) = raw
        .windows(qualified_name.len())
        .position(|window| window == qualified_name.as_bytes())
    else {
        return output;
    };
    // An element read empty may be written `<w:t></w:t>`: its raw then ends
    // with its own end tag, renamed with its start tag.
    if let Some(close) = raw.iter().rposition(|byte| *byte == b'<')
        && close > position
        && raw[close..].starts_with(b"</")
        && raw[close + 2..].starts_with(qualified_name.as_bytes())
        && raw[close + 2 + qualified_name.len()..]
            .iter()
            .all(|byte| byte.is_ascii_whitespace() || *byte == b'>')
    {
        output.splice(
            close + 2..close + 2 + qualified_name.len(),
            replacement.as_bytes().iter().copied(),
        );
    }
    output.splice(
        position..position + qualified_name.len(),
        replacement.as_bytes().iter().copied(),
    );
    output
}

fn xml_error(error: quick_xml::Error) -> Error {
    Error::Other(format!("revision XML transformation failed: {error}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Instant {
    seconds: i64,
    fraction: String,
}

impl Instant {
    fn parse(value: &str) -> Result<Self> {
        parse_rfc3339(value)
            .ok_or_else(|| Error::Other(format!("invalid RFC 3339 revision timestamp: {value}")))
    }
}

pub(crate) fn parse_rfc3339(value: &str) -> Option<Instant> {
    let separator = value
        .as_bytes()
        .iter()
        .position(|byte| matches!(byte, b'T' | b't'))?;
    if value.as_bytes()[separator + 1..]
        .iter()
        .any(|byte| matches!(byte, b'T' | b't'))
    {
        return None;
    }
    let date = &value[..separator];
    let time_and_zone = &value[separator + 1..];
    let date = date.as_bytes();
    if date.len() != 10
        || date[4] != b'-'
        || date[7] != b'-'
        || !date[..4].iter().all(u8::is_ascii_digit)
        || !date[5..7].iter().all(u8::is_ascii_digit)
        || !date[8..].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year: i64 = std::str::from_utf8(&date[..4]).ok()?.parse().ok()?;
    let month: u32 = std::str::from_utf8(&date[5..7]).ok()?.parse().ok()?;
    let day: u32 = std::str::from_utf8(&date[8..]).ok()?.parse().ok()?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }

    let (time, offset_seconds) = if let Some(time) = time_and_zone
        .strip_suffix('Z')
        .or_else(|| time_and_zone.strip_suffix('z'))
    {
        (time, 0i64)
    } else {
        if time_and_zone.len() < 6 {
            return None;
        }
        let position = time_and_zone.len() - 6;
        let sign = if time_and_zone.as_bytes()[position] == b'+' {
            1i64
        } else if time_and_zone.as_bytes()[position] == b'-' {
            -1i64
        } else {
            return None;
        };
        let offset = &time_and_zone[position + 1..];
        if offset.len() != 5
            || offset.as_bytes()[2] != b':'
            || !offset[..2].bytes().all(|byte| byte.is_ascii_digit())
            || !offset[3..].bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        let (hours, minutes) = offset.split_once(':')?;
        let hours: i64 = hours.parse().ok()?;
        let minutes: i64 = minutes.parse().ok()?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        (
            &time_and_zone[..position],
            sign * (hours * 3600 + minutes * 60),
        )
    };

    let (clock, fraction) = time
        .split_once('.')
        .map_or((time, ""), |(clock, fraction)| (clock, fraction));
    let clock = clock.as_bytes();
    if clock.len() != 8
        || clock[2] != b':'
        || clock[5] != b':'
        || !clock[..2].iter().all(u8::is_ascii_digit)
        || !clock[3..5].iter().all(u8::is_ascii_digit)
        || !clock[6..].iter().all(u8::is_ascii_digit)
        || (time.contains('.')
            && (fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit())))
    {
        return None;
    }
    let hour: i64 = std::str::from_utf8(&clock[..2]).ok()?.parse().ok()?;
    let minute: i64 = std::str::from_utf8(&clock[3..5]).ok()?.parse().ok()?;
    let second: i64 = std::str::from_utf8(&clock[6..]).ok()?.parse().ok()?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(hour.checked_mul(3600)?)?
        .checked_add(minute.checked_mul(60)?)?
        .checked_add(second)?
        .checked_sub(offset_seconds)?;
    Some(Instant {
        seconds,
        fraction: fraction.trim_end_matches('0').to_owned(),
    })
}

impl Ord for Instant {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.seconds.cmp(&other.seconds).then_with(|| {
            let length = self.fraction.len().max(other.fraction.len());
            (0..length)
                .map(|index| {
                    self.fraction
                        .as_bytes()
                        .get(index)
                        .copied()
                        .unwrap_or(b'0')
                        .cmp(
                            &other
                                .fraction
                                .as_bytes()
                                .get(index)
                                .copied()
                                .unwrap_or(b'0'),
                        )
                })
                .find(|ordering| !ordering.is_eq())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    }
}

impl PartialOrd for Instant {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day of `days` since 1970-01-01, the inverse of
/// [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// A story part's XML with `w16du:dateUtc`, its date in UTC, on each dated
/// revision of these ids that has none, as Word writes it beside the local
/// `w:date` (the part's root then declares `w16du`), `None` when none takes
/// one; and the ids of these the part holds. The revisions are those
/// oxoffice wrote: a producer's own are left as they are, and so are the
/// range marks of a move, which Word writes with `w:date` alone (W7).
pub(crate) fn dated_in_utc(
    xml: &[u8],
    ids: &HashSet<i32>,
) -> Result<(Option<Vec<u8>>, HashSet<i32>)> {
    let tree = XmlTree::parse(xml)?;
    let (mut inserts, mut held) = (Vec::new(), HashSet::new());
    for element in &tree.elements {
        let Some(metadata) = element.revision.as_ref().filter(|_| element.word) else {
            continue;
        };
        if !ids.contains(&metadata.id) {
            continue;
        }
        held.insert(metadata.id);
        let Some(date) = &metadata.timestamp else {
            continue;
        };
        let Some(utc) = utc_rfc3339(date) else {
            continue;
        };
        let tag = oxoffice_core::xml_element::start_tag(&xml[element.start..])?;
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(
            &xml[element.start..element.start + tag.range.end],
        );
        let dated = match reader
            .verbatim()
            .read_event()
            .map_err(|error| Error::Other(error.to_string()))?
        {
            quick_xml::events::Event::Start(start) | quick_xml::events::Event::Empty(start) => {
                start
                    .attributes()
                    .flatten()
                    .any(|attribute| attribute.key.local_name().as_ref() == b"dateUtc")
            }
            _ => true,
        };
        if !dated {
            inserts.push((element.start + tag.attributes_end, utc));
        }
    }
    if inserts.is_empty() {
        return Ok((None, held));
    }
    let mut out = Vec::with_capacity(xml.len() + inserts.len() * 40);
    let mut cursor = 0;
    for (at, utc) in inserts {
        out.extend_from_slice(&xml[cursor..at]);
        out.extend_from_slice(format!(r#" w16du:dateUtc="{utc}""#).as_bytes());
        cursor = at;
    }
    out.extend_from_slice(&xml[cursor..]);
    Ok((Some(out), held))
}

/// The current time as an RFC 3339 UTC timestamp to the second, the form
/// Word writes in `w:date`.
pub(crate) fn rfc3339_now() -> Result<String> {
    // `SystemTime::now` panics where there is no clock, as in a browser.
    if cfg!(all(target_arch = "wasm32", target_os = "unknown")) {
        return Err(Error::Other(
            "the current time is not available on this platform: pass a date, or none".to_owned(),
        ));
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| Error::Other(format!("the system clock is before 1970: {error}")))?
        .as_secs();
    let days = i64::try_from(seconds / 86_400)
        .map_err(|error| Error::Other(format!("the system clock is out of range: {error}")))?;
    let (year, month, day) = civil_from_days(days);
    let second_of_day = seconds % 86_400;
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second_of_day / 3_600,
        second_of_day % 3_600 / 60,
        second_of_day % 60
    ))
}

/// The instant of RFC 3339 timestamp `value` in UTC, `Z` and its fraction of
/// a second as given, as Word writes a comment's `dateUtc` beside its local
/// `w:date`; `None` for a timestamp that is not RFC 3339 or before year 0.
pub(crate) fn utc_rfc3339(value: &str) -> Option<String> {
    let instant = parse_rfc3339(value)?;
    let (year, month, day) = civil_from_days(instant.seconds.div_euclid(86_400));
    let second_of_day = instant.seconds.rem_euclid(86_400);
    let fraction = match instant.fraction.is_empty() {
        true => String::new(),
        false => format!(".{}", instant.fraction),
    };
    (0..=9999).contains(&year).then(|| {
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}{fraction}Z",
            second_of_day / 3_600,
            second_of_day % 3_600 / 60,
            second_of_day % 60
        )
    })
}
