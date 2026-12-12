//! Input types for the layout engine.

use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_chart::CT_ChartSpace;
use oxoffice_docx_oxml::core_properties::CoreProperties;
use oxoffice_docx_oxml::document::{CT_Body, CT_Document, CT_NoteProperties};
use oxoffice_docx_oxml::footnotes::CT_Footnotes;
use oxoffice_docx_oxml::header_footer::CT_HdrFtr;
use oxoffice_docx_oxml::math::MathProperties;
use oxoffice_docx_oxml::numbering::CT_Numbering;
use oxoffice_docx_oxml::styles::CT_Styles;
use oxoffice_docx_oxml::text::BlockBookmarks;
use oxoffice_docx_oxml::theme::Theme;
use oxoffice_docx_oxml::units::Twips;
use oxoffice_drawing::color::ColorMap;
use oxoffice_drawing::theme::CT_OfficeStyleSheet;
use oxoffice_layout::Diagnostic;
use oxoffice_layout::MediaId;
pub use oxoffice_layout::{FontClass, FontFile};

/// One checked physical embedded font body and its owned source aliases.
pub type EmbeddedFontSource = (Vec<String>, Arc<[u8]>);

/// The tracked-revision projection used for Word layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RevisionView {
    /// Render the document as though all modeled revisions were accepted.
    #[default]
    Accepted,
    /// Render both sides of modeled revisions with tracked decorations.
    Tracked,
}

/// How the tracked view marks revisions. The accepted view shows none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RevisionStyle {
    /// Insertions underlined, deletions struck through, change bars black,
    /// all in the text colour of the run.
    #[default]
    Plain,
    /// The colours of legal comparison tools: insertions blue with a double
    /// underline, deletions red and struck through, moved text green, struck
    /// through where it moved from and double underlined where it moved to.
    /// A change bar takes the colour of its change, black for a property
    /// change.
    Legal,
}

/// Image data keyed by relationship/embed ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageData {
    /// Raw image bytes (PNG, JPEG, etc.).
    pub data: Vec<u8>,
    /// MIME content type (e.g., "image/png").
    pub content_type: String,
}

/// Concrete result-local owner list shared by capture and VML cache custody.
pub(crate) type PictureDrawOwners = Vec<(String, Option<String>)>;

/// Collision-safe media lookup shared by layout and pagination.
#[derive(Debug, Clone)]
pub struct MediaRegistry {
    relationship_ids: HashMap<String, MediaId>,
    media: Arc<HashMap<MediaId, ImageData>>,
    missing_id: MediaId,
    scope: Option<String>,
    picture_draw_owners: Arc<std::sync::Mutex<PictureDrawOwners>>,
}

impl MediaRegistry {
    /// Resolve relationship IDs and image bytes once for a layout operation.
    pub fn new(images: &HashMap<String, ImageData>) -> Self {
        Self::with_hasher(images, MediaId::from_bytes)
    }

    /// Resolve the renderer-local ID for one package relationship.
    pub fn id_for_relationship(&self, relationship_id: &str) -> MediaId {
        self.relationship_ids
            .get(relationship_id)
            .copied()
            .unwrap_or(self.missing_id)
    }

    pub(crate) fn id_for_relationship_with_diagnostic(
        &self,
        relationship_id: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> MediaId {
        let Some(media_id) = self.relationship_ids.get(relationship_id).copied() else {
            if let Some(scope) = self.scope.as_deref() {
                let message = format!(
                    "image relationship {relationship_id} in related story {scope} was not resolved"
                );
                if !diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.message == message)
                {
                    diagnostics.push(Diagnostic { message });
                }
            }
            return self.missing_id;
        };
        media_id
    }

    /// Return a registry that resolves relationships owned by one related
    /// story while sharing the immutable media payloads.
    pub(crate) fn scoped_to_part(&self, part_relationship_id: &str) -> Self {
        let prefix = format!("{part_relationship_id}\0");
        Self {
            relationship_ids: self
                .relationship_ids
                .iter()
                .filter_map(|(id, media_id)| {
                    Some((id.strip_prefix(&prefix)?.to_owned(), *media_id))
                })
                .collect(),
            media: Arc::clone(&self.media),
            missing_id: self.missing_id,
            scope: Some(part_relationship_id.to_owned()),
            picture_draw_owners: Arc::clone(&self.picture_draw_owners),
        }
    }

    pub(crate) fn record_picture_draw_owner(&self, relationship_id: &str) {
        self.replay_picture_draw_owners(&[(relationship_id.to_owned(), self.scope.clone())]);
    }

    pub(crate) fn record_related_picture_draw_owner(&self, relationship_id: &str, story_id: &str) {
        self.replay_picture_draw_owners(&[(relationship_id.to_owned(), Some(story_id.to_owned()))]);
    }

    pub(crate) fn picture_draw_owner_checkpoint(&self) -> usize {
        self.picture_draw_owners
            .lock()
            .expect("picture owner lock")
            .len()
    }

    pub(crate) fn picture_draw_owners_since(
        &self,
        checkpoint: usize,
    ) -> Vec<(String, Option<String>)> {
        self.picture_draw_owners.lock().expect("picture owner lock")[checkpoint..].to_vec()
    }

    pub(crate) fn replay_picture_draw_owners(&self, owners: &[(String, Option<String>)]) {
        self.picture_draw_owners
            .lock()
            .expect("picture owner lock")
            .extend_from_slice(owners);
    }

    /// Return the image bytes and content types keyed by resolved media ID.
    pub fn media(&self) -> &HashMap<MediaId, ImageData> {
        &self.media
    }

    pub(crate) fn with_hasher<F>(images: &HashMap<String, ImageData>, media_id_for_bytes: F) -> Self
    where
        F: Fn(&[u8]) -> MediaId,
    {
        let missing_id = media_id_for_bytes(&[]);
        let mut media = HashMap::from([(
            missing_id,
            ImageData {
                data: Vec::new(),
                content_type: String::new(),
            },
        )]);
        let mut relationship_ids = HashMap::new();
        let mut images = images.iter().collect::<Vec<_>>();
        images.sort_unstable_by(|(left_id, left), (right_id, right)| {
            left.data
                .cmp(&right.data)
                .then_with(|| left.content_type.cmp(&right.content_type))
                .then_with(|| left_id.cmp(right_id))
        });

        for (relationship_id, image) in images {
            let mut media_id = media_id_for_bytes(&image.data);
            loop {
                match media.get(&media_id) {
                    Some(existing) if existing.data == image.data => break,
                    Some(_) => media_id.0 = media_id.0.wrapping_add(1),
                    None => {
                        media.insert(media_id, image.clone());
                        break;
                    }
                }
            }
            relationship_ids.insert(relationship_id.clone(), media_id);
        }

        Self {
            relationship_ids,
            media: Arc::new(media),
            missing_id,
            scope: None,
            picture_draw_owners: Arc::default(),
        }
    }
}

/// All inputs needed to lay out a DOCX document.
#[derive(Debug, Clone)]
pub struct LayoutInput {
    /// Result-local sequence decisions supplied only by complete layout entry points.
    /// Full layout regenerates this member from the current physical model.
    /// Detached measurement ignores it.
    #[doc(hidden)]
    pub sequence_snapshot: Option<Arc<crate::WordSequenceSnapshot>>,
    /// The parsed document content.
    pub document: CT_Document,
    /// Whether document settings enable automatic hyphenation.
    pub automatic_hyphenation: bool,
    /// The document `w:defaultTabStop`, which sets the implicit tab interval.
    ///
    /// `None` reproduces Word's half-inch default.
    pub default_tab_stop: Option<Twips>,
    /// Whether the document's `w:compatibilityMode` is 15 or later, where Word
    /// moves a tab stop past the right margin to the end of its line.
    pub clamp_tabs_past_margin: bool,
    /// Whether compatibility mode is absent or below 15, selecting legacy
    /// positioning for eligible top-level tables.
    pub legacy_table_positioning: bool,
    /// Modern continuous-section footnote flow selected by compatibility mode 15.
    pub modern_footnote_layout: bool,
    /// Explicit `w:compat/w:footnoteLayoutLikeWW8` legacy flow override.
    pub footnote_layout_like_word8: bool,
    /// Whether `w:mirrorMargins` makes even displayed pages swap their inside
    /// and outside margins.
    pub mirror_margins: bool,
    /// Whether `w:evenAndOddHeaders` is on, which keeps odd page numbers on
    /// right-hand pages: Word inserts an empty page before a section whose
    /// first number would otherwise fall on the wrong side.
    pub even_and_odd_headers: bool,
    /// Whether `w:gutterAtTop` puts the binding allowance on the top edge
    /// rather than the inside edge. Read only when mirroring is on.
    pub gutter_at_top: bool,
    /// Whether `w:compat/w:doNotUseHTMLParagraphAutoSpacing` is on, which makes
    /// Word add one paragraph's space after to the next one's space before.
    /// Word otherwise keeps only the larger of the two.
    pub do_not_use_html_paragraph_auto_spacing: bool,
    /// Whether `w:compat/w:splitPgBreakAndParaMark` is on, which takes the
    /// mark of a paragraph that ends in a page break to the next page. Word
    /// otherwise keeps it on the page of the break, whatever the
    /// compatibility mode, so a paragraph that holds only the break leaves no
    /// empty line at the top of the next page.
    pub split_page_break_and_paragraph_mark: bool,
    /// Whether `w:compat/w:noColumnBalance` is on, which keeps Word from
    /// balancing the columns of a section that a continuous section break
    /// ends. Word otherwise evens out their heights on the page of the break.
    pub no_column_balance: bool,
    /// Document-wide OfficeMath defaults from the settings part.
    pub math_properties: Option<MathProperties>,
    /// Document-wide note policies from the settings part, footnotes then endnotes.
    pub note_defaults: [Option<CT_NoteProperties>; 2],
    /// The tracked-revision projection to lay out.
    pub revision_view: RevisionView,
    /// How the tracked view marks revisions.
    pub revision_style: RevisionStyle,
    /// Style definitions.
    pub styles: CT_Styles,
    /// Numbering definitions (optional).
    pub numbering: Option<CT_Numbering>,
    /// Physical OPC part names keyed by their modeled story identity.
    ///
    /// An absent mapping disables text-box provenance for that story.
    pub story_part_names: HashMap<crate::WordStory, String>,
    /// Rich block content keyed by physical story identity.
    ///
    /// A present entry replaces the paragraph-only header, footer or note
    /// projection during layout. An absent entry retains the legacy projection.
    pub story_bodies: HashMap<crate::WordStory, CT_Body>,
    /// Bookmark markers between blocks, read once from this input.
    #[doc(hidden)]
    pub block_bookmarks: BlockBookmarkCache,
    /// The bookmark names the layout looks up, read once from this input.
    #[doc(hidden)]
    pub bookmark_names: BookmarkNameCache,
    /// Header parts keyed by relationship ID.
    pub headers: HashMap<String, CT_HdrFtr>,
    /// Footer parts keyed by relationship ID.
    pub footers: HashMap<String, CT_HdrFtr>,
    /// Images keyed by embed ID.
    pub images: HashMap<String, ImageData>,
    /// Parsed chart parts, or contextual relationship failures, keyed by ID.
    pub charts: HashMap<String, std::result::Result<Box<CT_ChartSpace>, String>>,
    /// DrawingML theme used by the shared chart renderer.
    pub chart_theme: CT_OfficeStyleSheet,
    /// Standard Word chart colour mapping.
    pub chart_color_map: ColorMap,
    /// Document core properties (metadata).
    pub core_properties: Option<CoreProperties>,
    /// Hyperlink URLs keyed by relationship ID.
    pub hyperlink_urls: HashMap<String, String>,
    /// Footnote definitions.
    pub footnotes: Option<CT_Footnotes>,
    /// Endnote definitions.
    pub endnotes: Option<CT_Footnotes>,
    /// Document theme (colors + fonts).
    pub theme: Option<Theme>,
    /// Genuine caller font files, with priority over embedded and fallback faces.
    pub fonts: Vec<FontFile>,
    /// Checked physical embedded font bodies with every owned source alias.
    pub embedded_fonts: Vec<EmbeddedFontSource>,
    /// The class (serif, sans, fixed pitch) the font table gives each font,
    /// for the face that stands in for one that is not installed.
    pub font_classes: Vec<(String, FontClass)>,
    /// Lay out the content controls and legacy form fields of the main body
    /// with its text boxes, the headers and footers, and the notes as fillable form fields: `LayoutResult::form_fields` and their
    /// fragments.
    pub form_fields: bool,
    /// Result-local: the main-story and note paragraphs by source node, and whether
    /// a block control field encloses them. Only these paragraphs draw form
    /// marks. Full layout regenerates this member.
    #[doc(hidden)]
    pub form_paragraphs: Option<Arc<crate::forms::FormParagraphs>>,
}

/// The bookmark markers that sit between blocks of a layout input, read on
/// first use. A clone starts empty, since its paragraphs live elsewhere.
#[doc(hidden)]
#[derive(Default)]
pub struct BlockBookmarkCache(std::sync::OnceLock<(usize, BlockBookmarks)>);

impl Clone for BlockBookmarkCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for BlockBookmarkCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlockBookmarkCache")
    }
}

/// The bookmark names of a layout input: the page target names, by target
/// id, and the spelling of each bookmark that starts in it.
#[doc(hidden)]
#[derive(Default)]
pub struct BookmarkNameCache(
    pub(crate) std::sync::OnceLock<((usize, RevisionView), BookmarkNames)>,
);

#[derive(Debug, Default, Clone)]
pub(crate) struct BookmarkNames {
    /// The bookmarks a page target marker records, by target id.
    pub(crate) page_targets: Vec<String>,
    /// The target id of each of them, by folded name.
    pub(crate) page_target_ids: HashMap<String, usize>,
    /// The first spelling of each bookmark that starts in the input, by
    /// folded name.
    pub(crate) spellings: HashMap<String, String>,
    /// The identifier of every bookmark end of the input's stories.
    pub(crate) end_ids: std::collections::HashSet<i32>,
    /// Where each bookmark's range lies, read once on the first lookup.
    pub(crate) ranges: std::sync::OnceLock<BookmarkRanges>,
}

/// A bookmark marker's place in a story: the paragraph, the projected run it
/// sits before, and its order of encounter.
pub(crate) type BookmarkPosition = (usize, usize, usize);

/// The start and end of each bookmark of one story that has exactly one of
/// each, by folded name.
pub(crate) type StoryBookmarkCandidates =
    HashMap<String, Vec<(BookmarkPosition, BookmarkPosition)>>;

/// The runs of a bookmark, one row per paragraph.
pub(crate) type BookmarkRows = Arc<Vec<Vec<oxoffice_docx_oxml::text::CT_R>>>;

/// The bookmark ranges of the stories of a layout input, by folded name, so
/// that finding one bookmark does not read every paragraph again.
#[derive(Debug, Default, Clone)]
pub(crate) struct BookmarkRanges {
    /// How many starts of each name open a bookmark (see `opens_bookmark`),
    /// in every story together.
    pub(crate) named_starts: HashMap<String, usize>,
    /// Per story: its start and end of each bookmark that has exactly one of
    /// each, by folded name of the start; `None` when a marker sits past the
    /// last run of its paragraph, which leaves no bookmark of that story.
    pub(crate) stories: Vec<Option<StoryBookmarkCandidates>>,
    /// The runs each bookmark holds as the revision view shows them, one row
    /// per paragraph, by folded name, read on the first lookup of any. A
    /// bookmark left out (the ranges together are far longer than the
    /// document) is read where it lies.
    pub(crate) rows:
        std::sync::OnceLock<HashMap<String, Arc<Vec<Vec<oxoffice_docx_oxml::text::CT_R>>>>>,
}

impl Clone for BookmarkNameCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for BookmarkNameCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BookmarkNameCache")
    }
}

impl LayoutInput {
    /// The bookmark markers between blocks of the main story and of the
    /// rich story bodies, each attributed to the paragraph it wraps.
    pub(crate) fn block_bookmarks(&self) -> std::borrow::Cow<'_, BlockBookmarks> {
        let owner = self.document.body.content.as_ptr().addr();
        let read = || {
            let mut bookmarks = BlockBookmarks::of_blocks(&self.document.body.content);
            for body in self.story_bodies.values() {
                bookmarks.add_blocks(&body.content);
            }
            bookmarks
        };
        let (cached_owner, cached) = self.block_bookmarks.0.get_or_init(|| (owner, read()));
        if *cached_owner == owner {
            std::borrow::Cow::Borrowed(cached)
        } else {
            std::borrow::Cow::Owned(read())
        }
    }
}
