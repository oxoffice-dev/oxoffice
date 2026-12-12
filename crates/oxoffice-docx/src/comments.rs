//! Public comment handles and atomic document comment mutations.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use oxoffice_core::xml_reader::NsReader;
use oxoffice_docx_oxml::comments::{CT_Comment, CT_Comments};
use oxoffice_docx_oxml::comments_extended::{CT_CommentEx, CT_CommentsEx};
use oxoffice_docx_oxml::content_control::{CT_Sdt, SdtContent};
use oxoffice_docx_oxml::document::BodyContent;
use oxoffice_docx_oxml::table::{CT_Row, CT_Tbl, CT_Tc, CellContent};
use oxoffice_docx_oxml::text::{CT_P, CT_R, CommentRangeMarker, RangeAnchor, RunContent};
use oxoffice_opc::OpcPackage;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};

use crate::document::{
    CommentParagraphValue, visit_body_paragraphs_mut, visit_body_table_paragraphs_mut,
};
use crate::{ContentLocation, Document, Error, Result};

mod adding;
mod anchors;
mod bookmarks;
mod companions;
mod emptied_controls;
mod fragments;
mod moving;
mod ownership;
mod para_ids;
mod paragraph_walk;
mod removing;
mod story_markers;
mod story_ranges;
mod threads;

use adding::{
    anchor_body_range, anchor_paragraph_range, style_comment_reference, validate_comment_date,
};
pub(crate) use anchors::comment_source_markers;
use anchors::without_comment_marks;
pub(crate) use bookmarks::validate_bookmark_name;
pub(crate) use emptied_controls::without_newly_emptied_controls;
use fragments::only_authored_comment_root_attributes;
use ownership::comment_part_entries;
pub(crate) use para_ids::{allocate_durable_id_from_occupied, allocate_para_id_from_occupied};
use para_ids::{allocate_hex_id, allocate_para_id, occupied_para_ids, parse_para_id};
use paragraph_walk::{
    EachParagraph, body_paragraph, body_paragraph_mut, collect_main_story_paragraphs,
    comment_text_paragraphs, story_paragraph,
};
pub(crate) use story_markers::BookmarkStartNames;
use story_markers::{
    block_bookmark_start_names, bookmark_start_names, located_story_markers,
    pair_located_story_markers, sources_block_bookmarks, sources_bookmark_end_ids,
    word_marker_attribute,
};
use threads::{last_para_id, para_ids, reply_reference_has_only_metadata};

/// Refuses comment fields holding a character XML 1.0 cannot carry, as
/// python-docx refuses such text.
fn reject_non_xml_comment(author: &str, initials: Option<&str>, text: &str) -> Result<()> {
    oxoffice_core::xml::reject_non_xml_characters("comment author", author)?;
    oxoffice_core::xml::reject_non_xml_characters(
        "comment initials",
        initials.unwrap_or_default(),
    )?;
    oxoffice_core::xml::reject_non_xml_characters("comment text", text)?;
    Ok(())
}

pub(crate) const COMMENTS_EXTENDED_REL_TYPE: &str =
    "http://schemas.microsoft.com/office/2011/relationships/commentsExtended";
pub(crate) const COMMENTS_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml";
pub(crate) const COMMENTS_EXTENDED_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml";
const DEFAULT_COMMENTS_PART: &str = "/word/comments.xml";
const DEFAULT_COMMENTS_EXTENDED_PART: &str = "/word/commentsExtended.xml";
pub(crate) const COMMENTS_IDS_REL_TYPE: &str =
    "http://schemas.microsoft.com/office/2016/09/relationships/commentsIds";
pub(crate) const COMMENTS_EXTENSIBLE_REL_TYPE: &str =
    "http://schemas.microsoft.com/office/2018/08/relationships/commentsExtensible";
/// MS-DOCX bounds: a `w14:paraId` is below 0x80000000, a durable id of
/// `commentsIds` above 0 and below 0x7FFFFFFF.
const PARA_ID_LIMIT: u32 = 0x8000_0000;
const DURABLE_ID_LIMIT: u32 = 0x7FFF_FFFF;

/// A part beside the comments that oxoffice keeps as written, adding one
/// entry for each new comment: its relationship from the main part, content
/// type, namespace, root and entry names, and the name and prefix Word
/// gives it.
struct Companion {
    relationship: &'static str,
    content_type: &'static str,
    namespace: &'static str,
    root: &'static str,
    item: &'static str,
    part: &'static str,
    prefix: &'static str,
}

/// Each comment's durable id, keyed by its last paragraph (W10).
const COMMENT_IDS: Companion = Companion {
    relationship: COMMENTS_IDS_REL_TYPE,
    content_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.commentsIds+xml",
    namespace: "http://schemas.microsoft.com/office/word/2016/wordml/cid",
    root: "commentsIds",
    item: "commentId",
    part: "/word/commentsIds.xml",
    prefix: "w16cid",
};

/// Each comment's instant in UTC, keyed by its durable id (W10).
const COMMENT_EXTENSIBLE: Companion = Companion {
    relationship: COMMENTS_EXTENSIBLE_REL_TYPE,
    content_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtensible+xml",
    namespace: "http://schemas.microsoft.com/office/word/2018/wordml/cex",
    root: "commentsExtensible",
    item: "commentExtensible",
    part: "/word/commentsExtensible.xml",
    prefix: "w16cex",
};

/// The authors Word knows (Q8): never made, only added to.
const PEOPLE: Companion = Companion {
    relationship: "http://schemas.microsoft.com/office/2011/relationships/people",
    content_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.people+xml",
    namespace: oxoffice_docx_oxml::comments_extended::W15_NS,
    root: "people",
    item: "person",
    part: "/word/people.xml",
    prefix: "w15",
};

/// A stable insertion point between runs in a body paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RunPosition {
    /// Direct body child index, where a table or a block content control
    /// counts as one child. `Document::find_content_index` returns it.
    pub body_index: usize,
    /// Run boundary in the selected paragraph, counted over the runs that
    /// `Paragraph::runs` lists, including the runs inside inline content
    /// controls and tracked insertions.
    pub run_index: usize,
}

/// A half-open document run range, inclusive at `start` and exclusive at `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RunRange {
    pub start: RunPosition,
    pub end: RunPosition,
}

/// The date a new comment, reply or tracked change carries in `w:date`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RevisionDate<'a> {
    /// The current time, in UTC to the second. Word itself writes its local
    /// time to the minute here, and for a comment the UTC time as
    /// `w16cex:dateUtc` in the extensible comments part
    /// (`commentsExtensible.xml`), which oxoffice does not write. Refused
    /// where the platform has no clock, such as WebAssembly in a browser:
    /// pass a date or [`RevisionDate::Undated`].
    #[default]
    Now,
    /// This RFC 3339 timestamp.
    At(&'a str),
    /// No date, as Word leaves comments and tracked changes once its
    /// Document Inspector removes personal information.
    Undated,
}

/// The date of a new comment or reply: [`RevisionDate`] under its first name.
pub type CommentDate<'a> = RevisionDate<'a>;

impl RevisionDate<'_> {
    /// The timestamp to write, or `None` for an undated comment. A timestamp
    /// that is not RFC 3339 is refused.
    pub(crate) fn resolve(self) -> Result<Option<String>> {
        match self {
            Self::Now => crate::revision::rfc3339_now().map(Some),
            Self::At(value) => {
                validate_comment_date(Some(value))?;
                Ok(Some(value.to_owned()))
            }
            Self::Undated => Ok(None),
        }
    }
}

/// Which match [`Document::add_comment_on_text`] anchors its comment on, and
/// what the comment carries besides its author and text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextCommentOptions<'a> {
    /// The match to anchor on, counted from zero in document order.
    pub occurrence: usize,
    /// Count only the matches in the paragraphs of table cells, nested
    /// tables included.
    pub tables_only: bool,
    /// The author's initials.
    pub initials: Option<&'a str>,
    /// The comment's date, now by default.
    pub date: CommentDate<'a>,
}

/// A stable insertion point between runs in a checked story paragraph.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StoryRunPosition {
    pub location: ContentLocation,
    pub run_index: usize,
}

/// A half-open run range within one checked story owner.
///
/// A comment anchor that [`Document::comment_anchor`] reads may instead run
/// from one table cell into a later cell of the same story, or between a cell
/// and the story around its table. Placing a range still takes one owner.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StoryRunRange {
    pub start: StoryRunPosition,
    pub end: StoryRunPosition,
}

/// The four paired marker families supported by checked story ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoryRangeKind {
    Bookmark {
        id: i32,
        name: String,
    },
    Comment {
        id: i32,
    },
    Permission {
        id: i32,
        editor: Option<String>,
        group: Option<String>,
    },
    Proofing {
        kind: String,
    },
}

/// One immutable pair of accepted-view story positions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoryRangeRef {
    kind: StoryRangeKind,
    range: StoryRunRange,
    pub(crate) start_ordinal: usize,
    pub(crate) end_ordinal: usize,
}

impl StoryRangeRef {
    pub fn kind(&self) -> &StoryRangeKind {
        &self.kind
    }

    pub fn range(&self) -> &StoryRunRange {
        &self.range
    }

    pub fn bookmark_id(&self) -> Option<i32> {
        match self.kind {
            StoryRangeKind::Bookmark { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// Where a reply answered in place writes its marks: its start in the
/// direct body paragraph at `start_slot`, before accepted run `start_run`,
/// and its end in the one at `end_slot`, before accepted run `end_run` (just
/// after the parent's reference run).
#[derive(Clone, Copy, Debug)]
struct ReplyMarks {
    start_slot: usize,
    end_slot: usize,
    start_run: usize,
    end_run: usize,
}

impl ReplyMarks {
    /// The distinct slots, ascending.
    fn slots(&self) -> Vec<usize> {
        if self.start_slot == self.end_slot {
            vec![self.start_slot]
        } else {
            vec![self.start_slot, self.end_slot]
        }
    }
}

#[derive(Debug, Clone)]
struct StoryMarker {
    kind: StoryRangeKind,
    start: bool,
    run_index: usize,
    span: Range<usize>,
    location: ContentLocation,
    ordinal: usize,
}

/// Immutable summary of one correlated bookmark or one reported marker issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkRef {
    id: Option<i32>,
    name: Option<String>,
    range: Option<RunRange>,
    direct_range: Option<RunRange>,
    text: String,
    issue: Option<String>,
}

impl BookmarkRef {
    pub fn id(&self) -> Option<i32> {
        self.id
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Return the accepted-view half-open range reported by `Document::bookmarks`.
    ///
    /// Its body index is the paragraph ordinal counted recursively through
    /// tables and block content controls, which field numbering reads.
    /// [`Self::direct_range`] reports the direct body child index instead.
    pub fn range(&self) -> Option<RunRange> {
        self.range
    }

    /// Return the same range with the direct body child index that
    /// `RunPosition`, `Document::add_bookmark` and
    /// `Document::find_content_index` use.
    ///
    /// It is `None` when either marker sits in a table cell or a block content
    /// control, which have no direct body index. Run indexes are the same
    /// accepted-view boundaries as [`Self::range`], which are the
    /// `RunPosition` run indexes that `Document::add_bookmark` and
    /// `Document::add_comment` take.
    pub fn direct_range(&self) -> Option<RunRange> {
        self.direct_range
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn issue(&self) -> Option<&str> {
        self.issue.as_deref()
    }
}

/// Read-only view of a comment and its thread metadata.
#[derive(Clone, Copy)]
pub struct CommentRef<'a> {
    document: &'a Document,
    inner: &'a CT_Comment,
    extension: Option<&'a CT_CommentEx>,
    parent_id: Option<i32>,
}

impl std::fmt::Debug for CommentRef<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CommentRef")
            .field("inner", self.inner)
            .field("extension", &self.extension)
            .field("parent_id", &self.parent_id)
            .finish()
    }
}

impl CommentRef<'_> {
    /// Checked accepted-view range, without an invented parent range for replies.
    pub fn anchor(&self) -> Result<Option<StoryRunRange>> {
        self.document.comment_anchor(self.id())
    }

    /// Checked accepted span text. A point is empty and a known orphan is absent.
    pub fn anchor_text(&self) -> Result<Option<String>> {
        self.document.comment_anchor_text(self.id())
    }

    pub fn id(&self) -> i32 {
        self.inner.id
    }

    pub fn author(&self) -> Option<&str> {
        self.inner.author.as_deref()
    }

    pub fn initials(&self) -> Option<&str> {
        self.inner.initials.as_deref()
    }

    pub fn date(&self) -> Option<&str> {
        self.inner.date.as_deref()
    }

    pub fn text(&self) -> String {
        self.inner
            .paragraphs
            .iter()
            .map(CT_P::accepted_text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn parent_id(&self) -> Option<i32> {
        self.parent_id
    }

    /// The typed comment this handle reads.
    pub(crate) fn model(&self) -> &CT_Comment {
        self.inner
    }

    /// `None` when this comment has no `commentsExtended` entry.
    /// A present entry with no `w15:done` is `Some(false)`.
    pub fn resolved(&self) -> Option<bool> {
        self.extension.map(|entry| entry.done.unwrap_or(false))
    }

    /// The durable id Word keeps for the comment in `commentsIds.xml`, eight
    /// hexadecimal digits keyed by its last paragraph; `None` when the file
    /// holds none for it. It reads that part: for many comments,
    /// [`Document::comment_metadata`] reads it once.
    pub fn durable_id(&self) -> Option<String> {
        self.document
            .comment_metadata_lookup()
            .of(self.inner)
            .durable_id
    }

    /// The comment's instant in UTC, as Word writes it in
    /// `commentsExtensible.xml` beside the local time of [`Self::date`];
    /// `None` when the file holds none for it. As [`Self::durable_id`], it
    /// reads the parts.
    pub fn date_utc(&self) -> Option<String> {
        self.document
            .comment_metadata_lookup()
            .of(self.inner)
            .date_utc
    }
}

/// What Word keeps beside a comment, in the parts next to `comments.xml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentMetadata {
    /// Its durable id, eight hexadecimal digits (`commentsIds.xml`).
    pub durable_id: Option<String>,
    /// Its instant in UTC (`commentsExtensible.xml`).
    pub date_utc: Option<String>,
}

/// The durable ids by paragraph id, and the UTC dates by durable id, both
/// keys in upper case: an unreadable part reads as empty.
struct CommentMetadataLookup {
    durable_ids: HashMap<String, String>,
    dates: HashMap<String, String>,
}

impl Document {
    /// Return comments in their package part order.
    pub fn comments(&self) -> Vec<CommentRef<'_>> {
        let Some(comments) = self.comments.as_ref() else {
            return Vec::new();
        };
        let by_para_id = comments
            .comments
            .iter()
            .flat_map(|comment| para_ids(comment).map(|para_id| (para_id, comment.id)))
            .collect::<HashMap<_, _>>();
        comments
            .comments
            .iter()
            .map(|comment| {
                let extension = last_para_id(comment).and_then(|para_id| {
                    self.comments_extended
                        .as_ref()?
                        .comments
                        .iter()
                        .find(|entry| entry.para_id == para_id)
                });
                let parent_id = extension
                    .and_then(|entry| entry.para_id_parent.as_deref())
                    .and_then(|para_id| by_para_id.get(para_id).copied());
                CommentRef {
                    document: self,
                    inner: comment,
                    extension,
                    parent_id,
                }
            })
            .collect()
    }
}

// Source marker presence deliberately ignores accepted-view range pairing.
// A raw reference inside an opaque wrapper still owns its definition.
#[derive(Debug)]
pub(crate) struct CommentSourceMarker {
    pub(crate) id: i32,
    pub(crate) family: usize,
    pub(crate) span: Range<usize>,
    empty_run: Option<Range<usize>>,
}

struct CommentPartEntry {
    attributes: BTreeMap<String, String>,
    span: Range<usize>,
}

struct CommentOwnership {
    markers: BTreeMap<String, Vec<CommentSourceMarker>>,
    parents: BTreeMap<i32, Option<i32>>,
    entries: BTreeMap<String, Vec<(i32, Range<usize>)>>,
}

// One actual prepared-source read shared by anchor projection and reply checks.
#[allow(clippy::type_complexity)] // Preserve the existing physical paragraph read tuple.
struct CommentAnchorRead {
    ownership: CommentOwnership,
    counts: BTreeMap<i32, [usize; 3]>,
    paragraphs: Vec<(
        ContentLocation,
        CommentParagraphValue,
        HashSet<i32>,
        Vec<u8>,
        (usize, usize),
        usize,
    )>,
    marker_paragraphs: HashMap<i32, Vec<usize>>,
    flow_paragraphs: HashMap<(usize, usize), Vec<usize>>,
}
