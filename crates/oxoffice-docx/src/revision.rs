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

mod block_controls;
mod carried_fields;
mod dates;
mod inventory;
mod kinds;
mod notes;
mod paragraph_marks;
mod range_marks;
mod render;
mod selection;
mod snapshots;
mod story_resolution;
mod tree;
mod xml_edit;

pub(crate) use carried_fields::{
    FieldEvent, paragraph_field_events, validate_carried_paragraph_fields,
};
use carried_fields::{SnapshotFieldTransition, snapshot_field_transition_from};
pub(crate) use dates::{dated_in_utc, parse_rfc3339, rfc3339_now, utc_rfc3339};
use inventory::{comment_comparison_record, revision_metadata};
pub(crate) use inventory::{
    comment_comparison_revision, modeled_revision_count, modeled_revision_spans,
    story_part_revisions, tracked_paragraph_children,
};
pub(crate) use kinds::is_annotation_revision;
use kinds::{
    is_comment_marker, is_property_change, is_revision_local, keeps_content, property_owner_local,
    range_marker, removes_content, retained_revision_local,
};
use notes::{normal_note_ids, note_holds_nothing, note_reference_ids};
use story_resolution::publication_root_indices;
pub(crate) use story_resolution::{
    body_paragraph_resolves_alone, resolve_body_paragraph_alone, resolve_story_xml,
    resolve_story_xml_with_leaf_ranges, resolve_story_xml_with_publication_roots,
    resolve_story_xml_with_publications,
};
use tree::{inline_field_control_owner, merged_namespaces, rendered_namespace_scope};
use xml_edit::{
    append_children_to_element, inject_namespace_declarations, insert_first_children,
    prepend_children_to_element, rename_element,
};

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

/// The named moves a resolution selects (see [`XmlTree::selected_moves`]).
#[derive(Default)]
struct SelectedMoves {
    /// Their wrappers and marks, which resolve with any of them.
    parts: HashSet<usize>,
    /// Their range marks, which go.
    marks: HashSet<usize>,
    /// The paragraphs whose end, their mark, one of their ranges holds,
    /// with that range's kind and the move's index among them: the body's
    /// last mark, which carries no marker, goes with the move as Word
    /// removes it (see `last_mark_goes_with_move`).
    held_ends: HashMap<usize, (RevisionKind, usize)>,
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
    /// The paragraphs whose mark a selected move's range holds, with that
    /// range's kind (see [`SelectedMoves`]).
    move_held_ends: HashMap<usize, (RevisionKind, usize)>,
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
            move_held_ends: HashMap::new(),
            going_comments: HashSet::new(),
            going_with_groups: Default::default(),
        };
        let moves = tree.selected_moves(&state.scope)?;
        (state.move_parts, state.move_marks, state.move_held_ends) =
            (moves.parts, moves.marks, moves.held_ends);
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

fn xml_error(error: quick_xml::Error) -> Error {
    Error::Other(format!("revision XML transformation failed: {error}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Instant {
    seconds: i64,
    fraction: String,
}
