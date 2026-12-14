from typing import TypedDict as _TypedDict
from typing import BinaryIO as _BinaryIO
import datetime as _datetime
import os as _os
from collections.abc import Iterator as _Iterator, Mapping as _Mapping, Sequence as _Sequence
from typing import Literal as _Literal, NoReturn as _Never, final as _final, overload as _overload

from . import CategorySeriesData as _CategorySeriesData
from . import shared as _shared
from .enum import MSO_THEME_COLOR as _MSO_THEME_COLOR
from .enum import dml as _dml
from .enum import section as _section
from .enum import table as _table
from .enum import text as _text

class _SignerCertificateIdentity(_TypedDict):
    subject: str
    issuer: str
    serial_number: str

class _CoveredRelationship(_TypedDict):
    source_part: str
    relationship_id: str

class _SignatureIssue(_TypedDict):
    kind: _Literal["missing_part", "changed_reference", "duplicate_reference", "missing_relationship", "duplicate_relationship", "external_relationship", "missing_relationship_target", "uncovered_part", "uncovered_relationship", "signature_value_mismatch", "orphan_signature_part"]
    details: dict[str, str]

class _SignatureReport(_TypedDict):
    signature_part: str
    signer: _SignerCertificateIdentity | None
    cryptographically_valid: bool
    coverage_complete: bool
    covered_parts: list[str]
    covered_relationships: list[_CoveredRelationship]
    issues: list[_SignatureIssue]

_Path = str | _os.PathLike[str]
_RevisionView = _Literal["accepted", "tracked"]
# A block location: a ContentLocation; a StoryItem, its location; a Paragraph or Table handle, the location of that block
# in its story, at any depth of block content controls; an int, a direct body index whose item count is the body's end;
# a Story, its end.
_Location = int | Paragraph | Table | StoryItem | Story | ContentLocation
_RevisionStyle = _Literal["plain", "legal"]
_BorderStyle = _Literal[
    "none", "single", "thick", "double", "dotted", "dashed", "dotDash", "wave"
]
_BorderEdge = _Literal["top", "bottom", "left", "right", "insideH", "insideV"]
_BibliographyStyleName = _Literal[
    "apa6",
    "chicago",
    "gb7714",
    "gost_name",
    "gost_title",
    "harvard_anglia",
    "ieee",
    "iso690_author_date",
    "iso690_numeric",
    "mla7",
    "sist02",
    "turabian",
]
_BibliographySourceKind = _Literal[
    "article_in_a_periodical",
    "book",
    "book_section",
    "journal_article",
    "conference_proceedings",
    "report",
    "sound_recording",
    "performance",
    "art",
    "document_from_internet_site",
    "internet_site",
    "film",
    "interview",
    "patent",
    "electronic_source",
    "case",
    "misc",
]
_BibliographyContributorRole = _Literal[
    "artist",
    "author",
    "book_author",
    "compiler",
    "composer",
    "conductor",
    "counsel",
    "director",
    "editor",
    "interviewee",
    "interviewer",
    "inventor",
    "performer",
    "producer_name",
    "translator",
    "writer",
]
_BibliographySourceField = _Literal[
    "abbreviated_case_number",
    "album_title",
    "book_title",
    "broadcaster",
    "broadcast_title",
    "case_number",
    "chapter_number",
    "city",
    "comments",
    "conference_name",
    "country_region",
    "court",
    "day",
    "day_accessed",
    "department",
    "distributor",
    "edition",
    "institution",
    "internet_site_title",
    "issue",
    "journal_name",
    "medium",
    "month",
    "month_accessed",
    "number_volumes",
    "pages",
    "patent_number",
    "periodical_title",
    "production_company",
    "publication_title",
    "publisher",
    "recording_number",
    "reference_order",
    "reporter",
    "short_title",
    "standard_number",
    "state_province",
    "station",
    "theater",
    "thesis_type",
    "title",
    "patent_type",
    "url",
    "version",
    "volume",
    "year",
    "year_accessed",
]
_Margins = tuple[
    _shared.Length | None, _shared.Length | None, _shared.Length | None, _shared.Length | None
]
__all__ = [
    "HtmlDiagnostic",
    "FontEmbeddingLicense",
    "EmbeddedFont",
    "FontDefinition",

    "OdtDiagnostic",
    "RtfDiagnostic",
    "EpubDiagnostic",
    "TextDiagnostic",
    "BodyLine",
    "OutlineEntry",
    "TextSelection",
    "ValidationFinding",
    "OdtExportResult",
    "RtfExportResult",
    "EpubExportResult",
    "TextReport",
    "MathConversionDiagnostic",
    "MathConversionResult",
    "EquationConversionResult",
    "Equation",
    "EquationInsertResult",
    "CustomFileTime",
    "CustomProperty",
    "CustomProperties",
    "AppProperties",
    "FragmentConflictPolicy",
    "ContentLocation",
    "DocumentFragment", "Picture", "PictureOptions",
    "ContentControl",
    "ContentControlTypePayload",
    "MailMergePackageSource",
    "MailMergeSettings",
    "MailMergeFieldMapping",
    "MailMergeRecipient",
    "MailMergePackageOptions",
    "MailMergePackageDiagnostic",
    "MailMergePreparedData",
    "LegacyFormField",
    "LegacyFormFieldDefinition",
    "FormFieldTarget",
    "FormFieldValue",
    "FormResetValue",
    "FormFieldRule",
    "FormFieldAssignment",
    "FormValidationIssue",
    "DocumentProtection",
    "ValidationReport",
    "BibliographyPerson",
    "BibliographyContributor",
    "BibliographySource",
    "CitationSource",
    "BibliographySourceInfo",
    "BibliographyStyleInfo",
    "BibliographyUpdateReport",
    "validate_bytes",
    "validate_file",
    "fix_file",
    "FixReport",
    "FixedIssue",
    "LeftIssue",
    "Bookmark", "BoundingBox", "Cell", "CellCollection", "CellParagraphCollection",
    "Chart", "Comment", "ComparisonDiagnostic", "ContentFragment", "CoreProperties", "DefaultParagraphFormat", "Document", "Font", "ColorFormat",
    "FootnoteEndnote", "HeaderFooter", "SectionHandle", "Settings",
    "HeaderFooterVariant", "Hyperlink", "Field", "FieldEvaluation", "FieldsUpdateReport", "LayoutBackedFieldUpdateReport", "LayoutFragment", "LayoutPage", "ListLevel", "Paragraph", "ParagraphCollection", "TextSpan",
    "ParagraphFormat", "Revision", "Row", "RowCollection", "Run", "RunCollection", "RunPosition",
    "RunRange", "Section", "Story", "StoryItem", "StoryParagraph", "StoryRunPosition", "StoryRunRange", "Style",
    "SvgDiagnostic", "SvgRenderResult", "Table", "TableCollection", "TabStop", "TabStops", "TocRebuildReport",
]


@_final
class PictureOptions:
    """Keyword-only options for ``Document.add_picture`` and the other ``add_picture`` calls: the ``name``,
    ``description`` (alternative text) and ``title`` of the picture, ``decorative``, ``crop``, and for a floating
    picture the ``placement`` (``"inline"`` by default), its offsets, alignment, distances and ``relative_height``.
    Lengths are EMU.

    ``decorative=True`` marks the picture as decorative. ``crop`` is ``(left, top, right, bottom)``, each a fraction
    from 0 up to 1 of the picture, leaving a visible rectangle. ``placement`` is ``inline``, ``square``, ``tight``,
    ``top_and_bottom``, ``behind`` or ``in_front``; anything but ``inline`` floats the picture, and an inline picture
    takes no offset, alignment, distance, relative-from or ``relative_height`` operand (``ValueError``).
    ``horizontal_relative_from`` is ``page`` (the default), ``margin``, ``column``, ``character``, ``left_margin``,
    ``right_margin``, ``inside_margin`` or ``outside_margin``; ``vertical_relative_from`` is ``page`` (the default),
    ``margin``, ``paragraph``, ``line``, ``top_margin``, ``bottom_margin``, ``inside_margin`` or ``outside_margin``;
    another value raises ``ValueError``. ``horizontal_alignment`` is ``left``, ``center``, ``right``, ``inside`` or
    ``outside``; ``vertical_alignment`` is ``top``, ``center``, ``bottom``, ``inside`` or ``outside``. An alignment
    and an offset on the same axis conflict (``ValueError``). ``distances`` is the wrap distance ``(top, right,
    bottom, left)``, none negative.
    """

    def __new__(cls, *, name: str | None = None, description: str | None = None,
        title: str | None = None, decorative: bool = False,
        crop: tuple[float, float, float, float] | None = None,
        placement: _Literal["inline", "square", "tight", "top_and_bottom", "behind", "in_front"] = "inline",
        horizontal_relative_from: str = "page", vertical_relative_from: str = "page",
        horizontal_offset: int | None = None, vertical_offset: int | None = None,
        horizontal_alignment: str | None = None, vertical_alignment: str | None = None,
        distances: tuple[int, int, int, int] | None = None, relative_height: int = 0) -> PictureOptions: ...

@_final
class Picture:
    """A frozen physical picture, bound to one document and captured revision."""

    def __new__(cls) -> _Never: ...
    @property
    def width(self) -> int:
        """The width of the picture as drawn, in EMU (a plain ``int``; ``Length(width).inches`` converts)."""
    @property
    def height(self) -> int:
        """The height of the picture as drawn, in EMU (a plain ``int``)."""
    @property
    def relationship_id(self) -> str:
        """The relationship id of the image part in the story's part (``"rId3"``). Several pictures can share one: it
        names the media, not the drawing.
        """
    @property
    def media_part_name(self) -> str | None:
        """The package name of the image part (``"/word/media/image1.png"``), or ``None`` for a linked image that is not
        embedded. Equal for two pictures that share one image.
        """
    @property
    def external_url(self) -> str | None:
        """The address of a linked (not embedded) image, or ``None`` for an embedded one. It is metadata only and is
        never fetched.
        """
    @property
    def content_type(self) -> str:
        """The media type of the image (``"image/png"``)."""
    @property
    def description(self) -> str | None:
        """The alternative text (``descr``) of the picture, or ``None`` when it has none."""
    @property
    def title(self) -> str | None:
        """The title of the picture, or ``None`` when it has none."""
    @property
    def name(self) -> str | None:
        """The name of the drawing object (``"Picture 1"``), or ``None``."""
    @property
    def decorative(self) -> bool:
        """Whether the picture is marked decorative, so that readers skip it."""
    @property
    def anchored(self) -> bool:
        """Whether the picture floats (anchored to a position) rather than sitting inline in the text."""
    @property
    def bytes(self) -> bytes:
        """The bytes of the image file, as stored in the package."""
    @property
    def story(self) -> Story:
        """The ``Story`` that holds the picture (``kind`` is ``"body"``, ``"header"``, ``"footnote"``...)."""
    @property
    def occurrence(self) -> int:
        """The position of this picture among the pictures of its paragraph, from 0."""
    @property
    def location(self) -> ContentLocation:
        """The ``ContentLocation`` of the paragraph that holds the picture, to pass to the block operations. Combine with
        ``occurrence`` to tell two pictures of one paragraph apart.
        """

@_final
class RunPosition:
    """An insertion point between two runs of a body paragraph, named by body index and run boundary."""

    def __new__(cls, *, body_index: int, run_index: int) -> RunPosition: ...
    @property
    def body_index(self) -> int:
        """The direct body index of the paragraph, where a table or a block content control counts as one child.
        ``Document.find_content_index`` returns it.
        """
    @property
    def run_index(self) -> int:
        """The run boundary in the paragraph, counted over the runs that ``Paragraph.runs`` lists, those inside inline
        content controls and tracked insertions included.
        """


@_final
class RunRange:
    """A range of runs in the body, half-open: ``start`` is included and ``end`` is excluded. It is what
    ``Document.add_bookmark`` takes and what ``Bookmark.range`` returns.
    """

    def __new__(cls, *, start: RunPosition, end: RunPosition) -> RunRange: ...
    @property
    def start(self) -> RunPosition:
        """The ``RunPosition`` where the range starts, included."""
    @property
    def end(self) -> RunPosition:
        """The ``RunPosition`` where the range ends, excluded."""


@_final
class Bookmark:
    """A bookmark, or a marker problem, read by ``Document.bookmarks``.

    ``range`` counts paragraphs through tables and block content controls. ``direct_range`` uses the direct body index
    ``add_bookmark`` takes and is ``None`` when a marker sits in a table cell or a block content control.
    """

    def __new__(
        cls,
        *,
        id: int | None,
        name: str | None,
        range: RunRange | None,
        direct_range: RunRange | None,
        text: str,
        issue: str | None,
    ) -> Bookmark: ...
    @property
    def id(self) -> int | None:
        """The ``w:id`` of the bookmark as an ``int``, or ``None`` when the marker has none."""
    @property
    def name(self) -> str | None:
        """The bookmark name, or ``None`` when the marker has none."""
    @property
    def range(self) -> RunRange | None:
        """The bookmark as a ``RunRange`` that counts paragraphs through tables and block content controls, or ``None``
        when it cannot be placed.
        """
    @property
    def direct_range(self) -> RunRange | None:
        """The bookmark as a ``RunRange`` in direct body indexes, the ones ``Document.add_bookmark`` takes. ``None`` when
        a marker sits in a table cell or a block content control, or when the bookmark has an ``issue``.
        """
    @property
    def text(self) -> str:
        """The text the bookmark covers, with the paragraphs it spans joined by a newline."""
    @property
    def issue(self) -> str | None:
        """``None`` for a well-formed bookmark; otherwise a message that says what is wrong with the marker."""


@_final
class Comment:
    """A comment of the document, a read-only snapshot taken by ``Document.comments``. A reply has a ``parent_id``. Edit
    comments through ``Document`` (``add_comment``, ``reply_to``, ``resolve_comment``, ``move_comment``,
    ``remove_comment``).
    """

    def __new__(
        cls,
        *,
        id: int,
        author: str | None,
        initials: str | None,
        date: str | None,
        text: str,
        parent_id: int | None,
        resolved: bool | None,
        anchor_text: str | None = None,
        anchor: StoryRunRange | None = None,
        anchor_issue: str | None = None,
        durable_id: str | None = None,
        date_utc: str | None = None,
    ) -> Comment: ...
    @property
    def id(self) -> int:
        """The comment ``w:id``, an ``int``. The ids ``Document.reply_to``, ``resolve_comment``, ``move_comment`` and
        ``remove_comment`` take. A save and a reopen keep it.
        """
    @property
    def author(self) -> str | None:
        """The author name, or ``None`` when the file holds none."""
    @property
    def initials(self) -> str | None:
        """The author initials, or ``None`` when the file holds none."""
    @property
    def date(self) -> str | None:
        """The comment date as the string stored in the file (RFC 3339 form, for example ``"2026-12-05T22:21:22Z"``), or
        ``None`` for a comment written undated.
        """
    @property
    def text(self) -> str:
        """The text of the comment, with its paragraphs joined by a newline."""
    @property
    def parent_id(self) -> int | None:
        """The ``id`` of the comment this one replies to, or ``None`` for a top-level comment."""
    @property
    def resolved(self) -> bool | None:
        """``True`` when the comment is marked done, ``False`` when it is not, and ``None`` when the file holds no
        resolution entry for it (no ``commentsExtended`` entry). A comment written by oxoffice has an entry, so it
        reads ``False`` until resolved.
        """
    @property
    def durable_id(self) -> str | None:
        """The durable id Word keeps for the comment in ``commentsIds.xml``, eight hexadecimal digits, or ``None`` when
        the file holds none.
        """
    @property
    def date_utc(self) -> str | None:
        """The instant of the comment in UTC as a string, as Word keeps it in ``commentsExtensible.xml``, or ``None``
        when the file holds none for the comment.
        """
    @property
    def anchor_text(self) -> str | None:
        """The text the comment is anchored to, as a reader sees it in the accepted view, with the paragraphs it spans
        joined by a newline; ``None`` when the anchor could not be read (``anchor_issue`` says why). A reply reads the
        text of the range it was written on.
        """
    @property
    def anchor(self) -> StoryRunRange | None:
        """The commented text as a ``StoryRunRange``, or ``None`` when the comment has no readable anchor;
        ``anchor_issue`` then says why.
        """
    @property
    def anchor_issue(self) -> str | None:
        """``None`` when the anchor was read; otherwise the message that says why it could not be read or placed, and
        ``anchor_text`` and ``anchor`` are ``None``. One comment with an unreadable anchor does not stop
        ``Document.comments`` from listing the others.
        """


@_final
class ComparisonDiagnostic:
    """One difference that ``Document.compare`` could not turn into a tracked change and left as in the original
    document. ``Document.compare`` returns a tuple of them.
    """

    def __new__(cls, *, location: str, message: str) -> ComparisonDiagnostic: ...
    @property
    def location(self) -> str:
        """Where in the document the difference was found."""
    @property
    def message(self) -> str:
        """What was left as it was. The text starts with a stable prefix naming the difference: ``formatting differs``
        for formatting that cannot be revised, or ``content-control <name> differs`` for a content control's ``tag``,
        ``alias``, ``lock``, ``placeholder`` or ``docPartGallery``.
        """


@_final
class SvgDiagnostic:
    """One report of a lossy step in lowering a page to SVG, in ``SvgRenderResult.diagnostics``."""

    def __new__(cls, *, path: str, message: str) -> SvgDiagnostic: ...
    @property
    def path(self) -> str:
        """Where in the layout the fallback or omission happened."""
    @property
    def message(self) -> str:
        """What needed a fallback or was left out, as a stable description."""


@_final
class SvgRenderResult:
    """What ``Document.render_page_to_svg`` returns: one page as an SVG document and the diagnostics of the conversion."""

    def __new__(
        cls, *, svg: str, diagnostics: _Sequence[SvgDiagnostic]
    ) -> SvgRenderResult: ...
    @property
    def svg(self) -> str:
        """The page as one self-contained SVG document, a string."""
    @property
    def diagnostics(self) -> tuple[SvgDiagnostic, ...]:
        """A tuple of ``SvgDiagnostic``, one for each lossy conversion, in order. Empty when there was none."""


@_final
class BoundingBox:
    """A rectangle on a page, in points, with its origin at the top-left corner of the page. It is the ``bounds`` of a
    ``LayoutFragment``.
    """

    def __new__(
        cls, *, x: float, y: float, width: float, height: float
    ) -> BoundingBox: ...
    @property
    def x(self) -> float:
        """Horizontal position of the box's left edge, in points from the left edge of the page."""
    @property
    def y(self) -> float:
        """Vertical position of the box's top edge, in points from the top edge of the page."""
    @property
    def width(self) -> float:
        """Width of the box, in points."""
    @property
    def height(self) -> float:
        """Height of the box, in points."""


@_final
class LayoutFragment:
    """The part of one body block that sits on one page, as ``Document.layout`` returns it. A block that runs over
    several pages gives one fragment on each. Read-only snapshot data.
    """

    def __new__(
        cls,
        *,
        body_index: int,
        physical_page: int,
        displayed_page: int,
        bounds: BoundingBox,
    ) -> LayoutFragment: ...
    @property
    def body_index(self) -> int:
        """The direct body index of the block this fragment belongs to."""
    @property
    def physical_page(self) -> int:
        """The one-based number of the page the fragment is on, counting every page from the start of the document."""
    @property
    def displayed_page(self) -> int:
        """The page number shown on the page the fragment is on, after section restarts and number formats."""
    @property
    def bounds(self) -> BoundingBox:
        """The ``BoundingBox`` of the fragment on its page, in points."""


@_final
class LayoutPage:
    """The size and numbers of one page, as ``Document.layout_page`` returns it. Read-only snapshot data."""

    def __new__(
        cls,
        *,
        page_number: int,
        displayed_page_number: int,
        width: float,
        height: float,
    ) -> LayoutPage: ...
    @property
    def page_number(self) -> int:
        """The one-based physical number of the page, counting every page from the start of the document."""
    @property
    def displayed_page_number(self) -> int:
        """The page number shown on the page, after section restarts."""
    @property
    def width(self) -> float:
        """Width of the page, in points."""
    @property
    def height(self) -> float:
        """Height of the page, in points."""


@_final
class Field:
    """A field of the document with its place, a read-only snapshot taken by ``Document.fields``. ``anchor`` runs from the
    field's begin to its end as a ``StoryRunRange``, so ``anchor.start.item`` is the paragraph that holds the field and
    ``anchor.start.item.story`` the story it lives in. Find a field's paragraph this way and edit through ``Document``;
    a snapshot changes nothing.
    """

    def __new__(cls, *, _private: _Never) -> Field: ...
    @property
    def index(self) -> int:
        """The position of the field in ``Document.fields``, from zero, in document order. It is NOT the ``field_index``
        of ``Document.update_all_fields``, which numbers the fields it evaluates and leaves some out.
        """
    @property
    def instruction(self) -> str:
        """The field instruction, trimmed, as ``FieldEvaluation.instruction`` gives it (``"PAGE"``)."""
    @property
    def result(self) -> str:
        """The result text stored in the document. For a field that spans paragraphs, the paragraphs between its separator
        and its end joined with ``"\\n"``. Empty for a field with no result.
        """
    @property
    def kind(self) -> str:
        """``"simple"`` for a ``w:fldSimple`` element, ``"complex"`` for a ``w:fldChar`` begin, separate and end sequence."""
    @property
    def story_kind(self) -> str:
        """The kind of story that holds the field's beginning: ``"body"``, ``"table_cell"``, ``"header"``, ``"footer"``,
        ``"footnote"``, ``"endnote"``, ``"comment"`` or ``"text_box"``.
        """
    @property
    def anchor(self) -> StoryRunRange:
        """The field from its begin to its end as a ``StoryRunRange``: ``start.run_index`` and ``end.run_index`` bound the
        run that holds a field inside one paragraph (the whole hyperlink, content control or revision that owns it, so
        a comment moved onto the anchor wraps the owner), and the two ends are in different paragraphs for a field that
        spans paragraphs. ``anchor.start.item`` leads to the paragraph.
        """
    @property
    def spans_paragraphs(self) -> bool:
        """``True`` when the field begins and ends in different paragraphs, as a table of contents or an ``IF`` over two
        paragraphs does.
        """
    @property
    def dirty(self) -> bool | None:
        """The producer's update marker (``w:dirty``) when the file writes one, else ``None``."""
    @property
    def locked(self) -> bool | None:
        """The field's own lock (``w:fldLock``) when the file writes one, else ``None``."""


@_final
class FieldEvaluation:
    """The evaluation of one field, in ``FieldsUpdateReport.evaluations``. Read-only snapshot data."""

    def __new__(cls, *, _private: _Never) -> FieldEvaluation: ...
    @property
    def field_index(self) -> int:
        """The position of the field among the document's fields, in document order."""
    @property
    def instruction(self) -> str:
        """The field's instruction text."""
    @property
    def cached_result(self) -> str:
        """The result text stored in the document for the field before the update."""
    @property
    def outcome(self) -> dict[str, object]:
        """What the evaluation decided, as a dict with a ``"kind"`` key (``"resolved"``, ``"deferred_pagination"``,
        ``"keep_stored"``, ``"table_of_contents"``, ``"table_of_contents_entry"``, ``"mail_merge_control"`` or
        ``"barcode"``) and the facts of that kind, such as ``"text"`` for ``"resolved"`` and ``"diagnostic"`` for
        ``"keep_stored"``.
        """


@_final
class FieldsUpdateReport:
    """What ``Document.update_all_fields`` returns: how many field caches were updated, the evaluation of each field and
    the diagnostics. Read-only snapshot data.
    """

    def __new__(cls, *, _private: _Never) -> FieldsUpdateReport: ...
    @property
    def ordinary_updated(self) -> int:
        """How many fields whose result does not depend on the page layout were updated."""
    @property
    def layout(self) -> LayoutBackedFieldUpdateReport:
        """The ``LayoutBackedFieldUpdateReport`` for the caches that depend on the page layout (page numbers, page
        counts, page references, sections).
        """
    @property
    def evaluations(self) -> tuple[FieldEvaluation, ...]:
        """A tuple of ``FieldEvaluation``, one for each field, in document order."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """A tuple of strings, one for each problem met while updating the fields. Empty when there was none."""
    @property
    def total_updated(self) -> int:
        """The number of field caches updated in all: ``ordinary_updated`` plus those of ``layout``."""
    @property
    def saved_cache_scope(self) -> str:
        """A string naming which caches were saved. Header and footer PAGE and NUMPAGES fields stay stored as they were."""


@_final
class LayoutBackedFieldUpdateReport:
    """How many field caches that depend on the page layout were written, by kind, by
    ``Document.update_layout_backed_fields``; also the ``layout`` of a ``FieldsUpdateReport``. Read-only snapshot
    data.
    """

    def __new__(
        cls,
        *,
        page_fields: int,
        num_pages_fields: int,
        page_reference_fields: int,
        diagnostics: tuple[str, ...],
        section_fields: int = 0,
        section_pages_fields: int = 0,
    ) -> LayoutBackedFieldUpdateReport: ...
    @property
    def page_fields(self) -> int:
        """How many PAGE field caches were written."""
    @property
    def num_pages_fields(self) -> int:
        """How many NUMPAGES field caches were written."""
    @property
    def page_reference_fields(self) -> int:
        """How many PAGEREF field caches were written."""
    @property
    def section_fields(self) -> int:
        """How many SECTION field caches were written."""
    @property
    def section_pages_fields(self) -> int:
        """How many SECTIONPAGES field caches were written."""
    @property
    def updated_count(self) -> int:
        """The number of field caches written in all, the sum of the five counts."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """A tuple of strings, one for each layout diagnostic, such as a font that was substituted."""
    @property
    def diagnostic_count(self) -> int:
        """The number of diagnostics, the length of ``diagnostics``."""


@_final
class BibliographyPerson:
    """One person's name: last, first and middle parts, each in order.

    Each part takes one string or a sequence of strings (``last=["van", "Gogh"]`` keeps two last-name parts).
    """

    def __new__(
        cls, last: str | _Sequence[str], first: str | _Sequence[str] = ..., middle: str | _Sequence[str] = ...
    ) -> BibliographyPerson: ...
    @property
    def last(self) -> tuple[str, ...]:
        """The last-name parts of the person, in order, as a tuple of ``str`` (empty when there are none)."""
    @property
    def first(self) -> tuple[str, ...]:
        """The first-name parts of the person, in order, as a tuple of ``str`` (empty when there are none)."""
    @property
    def middle(self) -> tuple[str, ...]:
        """The middle-name parts of the person, in order, as a tuple of ``str`` (empty when there are none)."""


@_final
class BibliographyContributor:
    """One contributor in source order: a role and either people or a corporate name.

    Build it as ``BibliographyContributor(role, people=[BibliographyPerson(...)])`` or
    ``BibliographyContributor(role, corporate="NASA")``; giving both or neither raises ``ValueError``.
    """

    @_overload
    def __new__(
        cls, role: _BibliographyContributorRole, *, people: _Sequence[BibliographyPerson], corporate: None = None
    ) -> BibliographyContributor: ...
    @_overload
    def __new__(
        cls, role: _BibliographyContributorRole, *, people: None = None, corporate: str
    ) -> BibliographyContributor: ...
    @property
    def role(self) -> _BibliographyContributorRole:
        """The role of this contributor in the source: ``"artist"``, ``"author"``, ``"book_author"``, ``"compiler"``,
        ``"composer"``, ``"conductor"``, ``"counsel"``, ``"director"``, ``"editor"``, ``"interviewee"``,
        ``"interviewer"``, ``"inventor"``, ``"performer"``, ``"producer_name"``, ``"translator"`` or ``"writer"``; the
        constructor raises ``ValueError`` for another role.
        """
    @property
    def people(self) -> tuple[BibliographyPerson, ...] | None:
        """The people of this contributor as a tuple of ``BibliographyPerson`` in source order, or ``None`` when the
        contributor is a corporate name (see ``corporate``).
        """
    @property
    def corporate(self) -> str | None:
        """The corporate (organisation) name of this contributor, or ``None`` when the contributor is made of people (see
        ``people``).
        """


@_final
class BibliographySource:
    """An editable source: tag, kind, GUID, locale, contributors and fields, each in order.

    ``kind`` is one of ``"article_in_a_periodical"``, ``"book"``, ``"book_section"``, ``"journal_article"``,
    ``"conference_proceedings"``, ``"report"``, ``"sound_recording"``, ``"performance"``, ``"art"``,
    ``"document_from_internet_site"``, ``"internet_site"``, ``"film"``, ``"interview"``, ``"patent"``,
    ``"electronic_source"``, ``"case"`` or ``"misc"``; another value raises ``ValueError``. ``fields`` are
    ``(field, value)`` pairs of strings (a list of two strings is accepted too), for example ``("title", "...")``,
    ``("year", "1903")``, ``("city", "...")``, ``("publisher", "...")``, ``("journal_name", "...")``,
    ``("pages", "...")`` or ``("url", "...")``; the full list of field names is on ``fields``.
    """

    def __new__(
        cls,
        tag: str,
        kind: _BibliographySourceKind,
        *,
        guid: str = "",
        locale: int | None = None,
        contributors: _Sequence[BibliographyContributor] = (),
        fields: _Sequence[tuple[_BibliographySourceField, str]] = (),
    ) -> BibliographySource: ...
    @property
    def tag(self) -> str:
        """The tag of the source, the key a citation uses to refer to it."""
    @property
    def kind(self) -> _BibliographySourceKind:
        """The kind of the source, for example ``"book"``, ``"journal_article"`` or ``"report"``."""
    @property
    def guid(self) -> str:
        """The GUID of the source. It is an empty string when the source holds none."""
    @property
    def locale(self) -> int | None:
        """The locale of the source as a Windows LCID, or ``None`` when the source names none."""
    @property
    def contributors(self) -> tuple[BibliographyContributor, ...]:
        """The contributors of the source, in source order, as a tuple of ``BibliographyContributor``."""
    @property
    def fields(self) -> tuple[tuple[_BibliographySourceField, str], ...]:
        """The fields of the source as a tuple of ``(field, value)`` pairs in source order, where ``field`` is a field
        name such as ``"journal_name"`` or ``"city"`` and ``value`` its text. The names are ``abbreviated_case_number``,
        ``album_title``, ``book_title``, ``broadcaster``, ``broadcast_title``, ``case_number``, ``chapter_number``,
        ``city``, ``comments``, ``conference_name``, ``country_region``, ``court``, ``day``, ``day_accessed``,
        ``department``, ``distributor``, ``edition``, ``institution``, ``internet_site_title``, ``issue``,
        ``journal_name``, ``medium``, ``month``, ``month_accessed``, ``number_volumes``, ``pages``, ``patent_number``,
        ``periodical_title``, ``production_company``, ``publication_title``, ``publisher``, ``recording_number``,
        ``reference_order``, ``reporter``, ``short_title``, ``standard_number``, ``state_province``, ``station``,
        ``theater``, ``thesis_type``, ``title``, ``patent_type``, ``url``, ``version``, ``volume``, ``year`` and
        ``year_accessed``; the constructor raises ``ValueError`` for another name.
        """


@_final
class CitationSource:
    """One cited source and its own switches.

    ``CitationSource(tag, *, pages=None, volume=None, prefix=None, suffix=None, suppress_author=False,
    suppress_year=False, suppress_title=False)``: ``pages``, ``volume``, ``prefix`` and ``suffix`` are strings shown
    in the citation.
    """

    def __new__(
        cls,
        tag: str,
        *,
        pages: str | None = None,
        volume: str | None = None,
        prefix: str | None = None,
        suffix: str | None = None,
        suppress_author: bool = False,
        suppress_year: bool = False,
        suppress_title: bool = False,
    ) -> CitationSource: ...
    @property
    def tag(self) -> str:
        """The tag of the cited source, as in ``BibliographySource.tag``."""
    @property
    def pages(self) -> str | None:
        """The page or page range shown in the citation, or ``None`` when none is set."""
    @property
    def volume(self) -> str | None:
        """The volume shown in the citation, or ``None`` when none is set."""
    @property
    def prefix(self) -> str | None:
        """The text shown before the citation, or ``None`` when none is set."""
    @property
    def suffix(self) -> str | None:
        """The text shown after the citation, or ``None`` when none is set."""
    @property
    def suppress_author(self) -> bool:
        """``True`` when the citation leaves out the author for this source."""
    @property
    def suppress_year(self) -> bool:
        """``True`` when the citation leaves out the year for this source."""
    @property
    def suppress_title(self) -> bool:
        """``True`` when the citation leaves out the title for this source."""


@_final
class BibliographySourceInfo:
    """A source as saved: its identity, the editable source when it has one, and what could not be read."""

    @property
    def tag(self) -> str:
        """The tag of the source as saved."""
    @property
    def guid(self) -> str | None:
        """The GUID of the source as saved, or ``None`` when it has none."""
    @property
    def source_type(self) -> str | None:
        """The source type as saved in the file, or ``None`` when absent. It is reported even when the source is not
        editable.
        """
    @property
    def supported(self) -> BibliographySource | None:
        """The editable ``BibliographySource`` for this source, or ``None`` when its content is not one oxoffice can edit
        (see ``diagnostics``).
        """
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """What could not be read of this source, as a tuple of messages. It is empty when the source was read in full."""


@_final
class BibliographyStyleInfo:
    """The saved style metadata and the style it names, when it is one of the twelve: ``"apa6"``, ``"chicago"``,
    ``"gb7714"``, ``"gost_name"``, ``"gost_title"``, ``"harvard_anglia"``, ``"ieee"``, ``"iso690_author_date"``,
    ``"iso690_numeric"``, ``"mla7"``, ``"sist02"`` and ``"turabian"``.
    """

    @property
    def style_key(self) -> str | None:
        """The saved style name (the ``StyleName`` attribute of the sources collection), or ``None`` when absent."""
    @property
    def style_path(self) -> str | None:
        """The saved style path (the ``SelectedStyle`` attribute of the sources collection), or ``None`` when absent."""
    @property
    def locale(self) -> int | None:
        """Always ``None`` for a style read from a document: the saved style metadata has no formatting locale, which
        belongs to each citation and bibliography field.
        """
    @property
    def supported_style(self) -> _BibliographyStyleName | None:
        """The name of the style, such as ``"apa6"`` or ``"ieee"``, when the saved style is one of the twelve oxoffice
        knows, else ``None``.
        """


@_final
class BibliographyUpdateReport:
    """What an update rebuilt."""

    @property
    def updated_citations(self) -> int:
        """The number of citations whose result the update rewrote."""
    @property
    def rebuilt_bibliographies(self) -> int:
        """The number of bibliographies whose result the update rebuilt."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """Messages about what the update could not do or had to skip, as a tuple of ``str``."""


@_final
class TocRebuildReport:
    """What ``Document.rebuild_toc`` returns: how many entries and bookmarks the rebuild wrote, and its diagnostics.
    Read-only snapshot data.
    """

    def __new__(
        cls, *, entry_count: int, bookmark_count: int, diagnostics: tuple[str, ...]
    ) -> TocRebuildReport: ...
    @property
    def entry_count(self) -> int:
        """The number of entries written into the tables of contents. It is 0 when the document has no table of contents."""
    @property
    def bookmark_count(self) -> int:
        """The number of bookmarks the rebuild wrote for the entries to point at. It is 0 when the entries need none."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """A tuple of strings, one for each field kept as it was that raised a diagnostic."""
    @property
    def diagnostic_count(self) -> int:
        """The number of diagnostics, the length of ``diagnostics``."""


@_final
class Revision:
    """A tracked change of the document, a read-only snapshot taken by ``Document.revisions``. Accept or reject one with
    ``Document.accept_revision_id`` or ``Document.reject_revision_id``.
    """

    def __new__(
        cls,
        *,
        id: int,
        author: str,
        timestamp: str | None,
        kind: str,
        story: Story | None = None,
        text: str = "",
    ) -> Revision: ...
    @property
    def id(self) -> int:
        """The ``w:id`` of the change, an ``int``, as ``Document.accept_revision_id`` and ``reject_revision_id`` take it."""
    @property
    def author(self) -> str:
        """The author of the change."""
    @property
    def timestamp(self) -> str | None:
        """The date of the change as the string stored in the file (RFC 3339 form), or ``None`` when the change is
        undated.
        """
    @property
    def kind(self) -> str:
        """The kind as a string: ``"insertion"``, ``"deletion"``, ``"move_from"``, ``"move_to"``,
        ``"run_property_change"``, ``"paragraph_property_change"``, ``"table_property_change"``,
        ``"section_property_change"``, ``"row_property_change"``, ``"cell_property_change"``,
        ``"table_property_exception_change"``, ``"table_grid_change"``, ``"numbering_change"``, ``"cell_insertion"``
        or ``"cell_deletion"``.
        """
    @property
    def story(self) -> Story | None:
        """The ``Story`` that holds the change, or ``None`` when it is not known. ``Document.revisions`` lists the
        changes of every story, and ``story.kind`` says which (``"body"``, ``"header"``, ``"footnote"``...).
        """
    @property
    def text(self) -> str:
        """The text the change covers: the inserted or deleted text, or the text of the runs a property change applies
        to. An empty string when the change covers no text, as for an inserted paragraph mark.
        """


@_final
class TrackedChanges:
    """A tracked changes session of a document, made by ``Document.track_changes``: its author, its date and the
    revisions it wrote. A context manager that ends the session on exit.
    """
    @property
    def author(self) -> str:
        """The author the session writes its tracked changes under. Read-only."""
    @property
    def timestamp(self) -> str | None:
        """The date given to the session's changes as an RFC 3339 string, or ``None`` for an undated session. Read-only."""
    @property
    def revision_ids(self) -> tuple[int, ...]:
        """The ids of the revisions the session wrote that the document holds, in the order it wrote them: a call refused
        after it took ids leaves none. Read from the document's parts, so it costs a save.
        """
    @property
    def active(self) -> bool:
        """Whether the document's edits still run in this session."""
    def stop(self) -> None:
        """End the session; ending one that has ended does nothing."""
    def __enter__(self) -> TrackedChanges: ...
    def __exit__(self, *exception: object) -> bool: ...


@_final
class Story:
    """A story of the document: the body, a header, a footer, a footnote, an endnote, a comment, a table cell or a text
    box, named by its kind, its part and its owner. ``Document.stories`` lists them.

    A header or a footer is one story per part, so each variant (default, first page, even pages) is its own story. A
    text box that Word writes twice (a DrawingML copy and a VML fallback) is one story.
    """

    def __new__(cls, *, kind: str, part_name: str, owner_index: int) -> Story: ...
    @property
    def kind(self) -> str:
        """The kind of the story: ``"body"``, ``"table_cell"``, ``"header"``, ``"footer"``, ``"footnote"``,
        ``"endnote"``, ``"comment"`` or ``"text_box"``.
        """
    @property
    def part_name(self) -> str:
        """The name of the package part the story is in, for example ``/word/document.xml``."""
    @property
    def owner_index(self) -> int:
        """The index of the story's owner in its part. It is 0 for the body."""


@_final
class StoryItem:
    """One top-level item of a story (a paragraph, a table, a content control and so on), a snapshot taken by
    ``Document.story_items`` with the XML of the item.

    The ``text`` of a ``"field"`` item is the result the field shows, read across all its runs for a complex field. A
    paragraph inside a block content control is not listed itself (its control is), but the item that
    ``Comment.anchor`` or ``StoryRunPosition(paragraph=...)`` gives for it has its own ``text`` and a standalone
    ``xml``. ``paragraph`` gives a handle for a paragraph item of any story, a text box included; a replacement or a
    format edit through it reaches both copies of a text box that Word writes twice.
    """

    def __new__(
        cls,
        *,
        story: Story,
        kind: str,
        index_path: tuple[int, ...],
        text: str | None,
        xml: bytes | None = None,
        direct_body_index: int | None = None,
        revision: int = 0,
    ) -> StoryItem: ...
    @property
    def story(self) -> Story:
        """The ``Story`` that holds the item."""
    @property
    def kind(self) -> str:
        """The kind of item: ``"paragraph"``, ``"table"``, ``"content_control"``, ``"field"``, ``"drawing"`` or
        ``"preserved_node"``.
        """
    @property
    def index_path(self) -> tuple[int, ...]:
        """The position of the item in its story, as a tuple of indexes through nested content."""
    @property
    def direct_body_index(self) -> int | None:
        """The index of the item among the direct children of the main body, the coordinate ``RunPosition`` takes.
        ``None`` for an item outside the main body or nested in a table or a content control.
        """
    @property
    def text(self) -> str | None:
        """The text of the item, or ``None`` when it has none (a table, a preserved node or an empty paragraph)."""
    @property
    def xml(self) -> bytes:
        """The XML of the item as ``bytes``, with the namespaces in scope declared so it parses alone."""
    @property
    def paragraph(self) -> Paragraph | None:
        """A paragraph handle for this paragraph item, or ``None`` for another kind or an item that was not read from a
        document.
        """
    @property
    def revision(self) -> int:
        """The document revision counter at the moment of the snapshot. It lets the document tell that the item is stale
        after a structural edit.
        """


@_final
class StoryParagraph:
    """One paragraph of a story, as ``Document.story_paragraphs`` reads it."""

    @property
    def kind(self) -> str:
        """The story of the part: body, header, footer, footnote, endnote or comment. A table cell or a text box takes
        the kind of the story around it.
        """
    @property
    def part_name(self) -> str:
        """The name of the package part the paragraph is in, for example ``/word/document.xml``."""
    @property
    def story(self) -> Story:
        """The story that holds the paragraph: the part's story, a table cell or a text box."""
    @property
    def index_path(self) -> tuple[int, ...]:
        """The index path of the paragraph's item in its story, as ``Document.story_items`` uses it. It counts every item
        of the story, not only paragraphs.
        """
    @property
    def style(self) -> str | None:
        """The style the paragraph names in its own properties, or ``None`` when it names none and the default paragraph
        style applies.
        """
    @property
    def style_name(self) -> str | None:
        """The display name of the style, ``None`` when the paragraph has none or the style has no name (and for a
        paragraph read from a refusal).
        """
    @property
    def text(self) -> str:
        """The accepted-view text of the paragraph: tracked insertions in, deletions and moved-away text out, a tab as
        ``\\t`` and a break as ``\\n``.
        """


@_final
class StoryRunPosition:
    """An insertion point between two runs of a paragraph in any story, named by the paragraph's ``StoryItem`` and a run
    boundary.
    """

    @_overload
    def __new__(
        cls, *, item: StoryItem, run_index: int, paragraph: None = None
    ) -> StoryRunPosition: ...
    @_overload
    def __new__(
        cls, *, item: None = None, run_index: int, paragraph: Paragraph
    ) -> StoryRunPosition: ...
    @property
    def item(self) -> StoryItem:
        """The ``StoryItem`` of the paragraph the position is in."""
    @property
    def run_index(self) -> int:
        """The run boundary in the paragraph, counted from zero."""


@_final
class StoryRunRange:
    """A half-open range of runs in a story: ``start`` is included and ``end`` is excluded. Placing a range takes one
    story owner.
    """

    def __new__(
        cls, *, start: StoryRunPosition, end: StoryRunPosition
    ) -> StoryRunRange: ...
    @property
    def start(self) -> StoryRunPosition:
        """The ``StoryRunPosition`` where the range starts, included."""
    @property
    def end(self) -> StoryRunPosition:
        """The ``StoryRunPosition`` where the range ends, excluded."""


@_final
class ContentFragment:
    """A block of content taken out of a document by ``Document.pop_content``, ready for ``Document.insert_content``. It
    carries the bookmark markers of the block.
    """

    def __new__(cls, *, _private: _Never) -> ContentFragment: ...
    @property
    def kind(
        self,
    ) -> _Literal["paragraph", "table", "content_control", "field", "drawing", "preserved_node"]:
        """The kind of the block the fragment holds: ``"paragraph"``, ``"table"``, ``"content_control"``, ``"field"``,
        ``"drawing"`` or ``"preserved_node"``.
        """


@_final
class Hyperlink:
    """A hyperlink of the document, a read-only snapshot taken by ``Document.hyperlinks``. An external link has a
    ``url``; an internal link has an ``anchor`` (a bookmark name). Change one with ``Document.set_hyperlink_url`` or
    ``Document.remove_hyperlink``.

    The snapshot has no ``tooltip``: a tooltip is written by the calls that add a link, and not read back.
    """

    def __new__(
        cls,
        *,
        story: Story,
        index_path: tuple[int, ...],
        text: str,
        url: str | None,
        anchor: str | None,
        relationship_id: str | None,
    ) -> Hyperlink: ...
    @property
    def story(self) -> Story:
        """The ``Story`` that holds the link."""
    @property
    def index_path(self) -> tuple[int, ...]:
        """The position of the paragraph that holds the link in its story, as a tuple of indexes; links in one paragraph
        share it.
        """
    @property
    def text(self) -> str:
        """The visible text of the link."""
    @property
    def url(self) -> str | None:
        """The target address of an external link, or ``None`` for an internal link."""
    @property
    def anchor(self) -> str | None:
        """The bookmark name an internal link points to, or ``None`` for an external link."""
    @property
    def relationship_id(self) -> str | None:
        """The relationship id (for example ``"rId1"``) of an external link, or ``None`` for an internal link."""


@_final
class HeaderFooterVariant:
    """One slot of the header and footer layout of a section, read from ``Document.header_footer_variants``: a header or
    a footer, in the default, first-page or even-page variant, with the story it shows. It is a read-only snapshot.
    """

    def __new__(
        cls,
        *,
        section_index: int,
        kind: str,
        variant: str,
        story: Story | None,
        source_section: int | None,
        inherited: bool,
    ) -> HeaderFooterVariant: ...
    @property
    def section_index(self) -> int:
        """The index of the section, counted from 0."""
    @property
    def kind(self) -> str:
        """``"header"`` or ``"footer"``."""
    @property
    def variant(self) -> str:
        """``"default"``, ``"first"`` or ``"even"``."""
    @property
    def story(self) -> Story | None:
        """The ``Story`` shown in this slot, or ``None`` when there is none."""
    @property
    def source_section(self) -> int | None:
        """The index (from 0) of the section whose story this slot shows: its own when ``inherited`` is ``False``, an
        earlier one when it is ``True``, and ``None`` when no section has a story for the slot.
        """
    @property
    def inherited(self) -> bool:
        """``True`` when the section has no story of its own for this slot and shows an earlier section's
        (``source_section``).
        """


@_final
class SectionHandle:
    """The live page setup of one section, from ``Document.section(i)``: margins, page size, orientation, columns,
    headers and footers, watermarks, page borders and note numbering. Reads and writes in place; it raises
    ``StaleElementError`` once an edit has retired it.
    """

    @property
    def element(self) -> SectionHandle:
        """This section itself, for python-docx code that reads ``.element``."""
    @property
    def xml(self) -> str:
        """The ``w:sectPr`` element of the section as an XML string."""
    def replace_xml(self, xml: str) -> None:
        """Replace the properties of the section with ``xml``, a ``w:sectPr`` element. The handle stays valid; the
        section's header and footer handles are retired when what it shows changes. Start from ``xml``: the refusals
        are those of ``Paragraph.replace_xml``.
        """
    def set_text_watermark(self, text: str, *, width: int, height: int, font_size: int, variant: str = "default", rotation: float = 315.0, color: str = "D9D9D9", font_family: str = "Calibri", opacity: float = 0.5) -> None:
        """Author actual DrawingML text, with styled real text in both representations. ``width``, ``height`` and
        ``font_size`` are required lengths; ``variant`` is ``"default"``, ``"first"`` or ``"even"`` (``ValueError``
        otherwise); ``rotation`` is in degrees, ``color`` six hex digits without ``#``, ``font_family`` a font name and
        ``opacity`` runs from 0 to 1. Google Docs drops it.
        """
    def set_image_watermark(self, data: bytes, filename: str, *, width: int, height: int, variant: str = "default", rotation: float = 0.0, opacity: float = 0.5) -> None:
        """Add an image watermark to the section's header of ``variant`` (``"default"``, ``"first"`` or ``"even"``).
        ``data`` is the image bytes, ``width`` and ``height`` are required lengths in EMU, ``rotation`` is in degrees
        and ``opacity`` runs from 0 to 1. Google Docs drops it.
        """
    def remove_watermark(self, *, variant: str = "default") -> None:
        """Remove the watermark of the header of ``variant`` (``"default"``, ``"first"`` or ``"even"``); nothing happens
        when there is none.
        """
    def set_page_border(self, edge: str, *, style: str = "single", width: int = 8, space: int = 0, color: str = "000000") -> None:
        """Set the page border of one ``edge`` (``"top"``, ``"left"``, ``"bottom"``, ``"right"``). ``style`` is a border
        style name, ``width`` is in eighths of a point, ``space`` the distance from the text in points, ``color`` six
        hex digits without ``#``.
        """
    def __new__(cls, *, _private: _Never) -> SectionHandle: ...
    def set_note_policy(self, family: str, *, format: str | None = None, start: int | None = None, restart: str = "continuous", placement: str | None = None) -> None:
        """Set how the section numbers and places its notes. ``family`` is ``"footnote"`` or ``"endnote"``; ``format`` is
        ``"decimal"``, ``"upperRoman"``, ``"lowerRoman"``, ``"upperLetter"``, ``"lowerLetter"`` or ``"chicago"``
        (default: decimal for footnotes, lower roman for endnotes); ``start`` the first number (default 1);
        ``restart`` ``"continuous"``, ``"eachSect"`` or ``"eachPage"``; ``placement`` ``"pageBottom"``,
        ``"beneathText"``, ``"sectEnd"`` or ``"docEnd"`` (default: page bottom for footnotes, document end for
        endnotes). ``ValueError`` for another value.
        """
    @property
    def page_width(self) -> int | None:
        """The page width in EMU, read and written; ``None`` when the section sets none. Assign a ``Length`` or an
        integer EMU; a bare int below 0.05 inch (45720) other than 0 raises ``ValueError``, use ``Twips(1440)`` or
        ``Inches(1)``. Reads an ``Emu``.
        """
    @page_width.setter
    def page_width(self, value: int) -> None: ...
    @property
    def page_height(self) -> int | None:
        """The page height in EMU, read and written; ``None`` when the section sets none.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @page_height.setter
    def page_height(self, value: int) -> None: ...
    @property
    def margin_top(self) -> int | None:
        """The top margin in EMU, read and written; ``None`` when the section sets none. ``top_margin`` is the
        python-docx name.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @margin_top.setter
    def margin_top(self, value: int) -> None: ...
    @property
    def margin_right(self) -> int | None:
        """The right margin in EMU, read and written; ``None`` when the section sets none. ``right_margin`` is the
        python-docx name.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @margin_right.setter
    def margin_right(self, value: int) -> None: ...
    @property
    def margin_bottom(self) -> int | None:
        """The bottom margin in EMU, read and written; ``None`` when the section sets none. ``bottom_margin`` is the
        python-docx name.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @margin_bottom.setter
    def margin_bottom(self, value: int) -> None: ...
    @property
    def margin_left(self) -> int | None:
        """The left margin in EMU, read and written; ``None`` when the section sets none. ``left_margin`` is the
        python-docx name.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @margin_left.setter
    def margin_left(self, value: int) -> None: ...
    @property
    def top_margin(self) -> int | None:
        """The top margin in EMU: the python-docx name of ``margin_top``.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @top_margin.setter
    def top_margin(self, value: int) -> None: ...
    @property
    def right_margin(self) -> int | None:
        """The right margin in EMU: the python-docx name of ``margin_right``.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @right_margin.setter
    def right_margin(self, value: int) -> None: ...
    @property
    def bottom_margin(self) -> int | None:
        """The bottom margin in EMU: the python-docx name of ``margin_bottom``.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @bottom_margin.setter
    def bottom_margin(self, value: int) -> None: ...
    @property
    def left_margin(self) -> int | None:
        """The left margin in EMU: the python-docx name of ``margin_left``.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @left_margin.setter
    def left_margin(self, value: int) -> None: ...
    @property
    def gutter(self) -> int | None:
        """The gutter margin in EMU, read and written; ``None`` when the section sets none.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @gutter.setter
    def gutter(self, value: int) -> None: ...
    @property
    def header_distance(self) -> int | None:
        """The distance from the top edge of the page to the header in EMU, read and written.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @header_distance.setter
    def header_distance(self, value: int) -> None: ...
    @property
    def footer_distance(self) -> int | None:
        """The distance from the bottom edge of the page to the footer in EMU, read and written.
        Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
        """
    @footer_distance.setter
    def footer_distance(self, value: int) -> None: ...
    @property
    def orientation(self) -> str | None:
        """``"portrait"`` or ``"landscape"``. Assigning the other value swaps the page width and height."""
    @orientation.setter
    def orientation(self, value: str) -> None: ...
    @property
    def different_first_page_header_footer(self) -> bool:
        """Whether the first page has its own header and footer (``first_page_header`` and ``first_page_footer``).
        Writing into a first-page story turns it on. Assign a ``bool``.
        """
    @different_first_page_header_footer.setter
    def different_first_page_header_footer(self, value: bool) -> None: ...
    @property
    def header(self) -> HeaderFooter:
        """The ``HeaderFooter`` handle of the default header. A new document's header holds no paragraph: add one with
        ``add_paragraph``. Re-fetch it from ``document.section(i)`` after an edit.
        """
    @property
    def footer(self) -> HeaderFooter:
        """The ``HeaderFooter`` handle of the default footer. Re-fetch it from ``document.section(i)`` after an edit."""
    @property
    def first_page_header(self) -> HeaderFooter:
        """The ``HeaderFooter`` handle of the first-page header. Writing into it turns
        ``different_first_page_header_footer`` on.
        """
    @property
    def first_page_footer(self) -> HeaderFooter:
        """The ``HeaderFooter`` handle of the first-page footer. Writing into it turns
        ``different_first_page_header_footer`` on.
        """
    @property
    def even_page_header(self) -> HeaderFooter:
        """The ``HeaderFooter`` handle of the header of even pages. Writing into it turns
        ``odd_and_even_pages_header_footer`` on in the document settings.
        """
    @property
    def even_page_footer(self) -> HeaderFooter:
        """The ``HeaderFooter`` handle of the footer of even pages. Writing into it turns
        ``odd_and_even_pages_header_footer`` on in the document settings.
        """

@_final
class HeaderFooter:
    """The header or footer of one section for one variant (default, first-page or even-page), read from a
    ``Document.section(index)`` handle. A section without a story of its own is linked to the previous one.

    A header or footer that has just been created holds no paragraph: add one with ``add_paragraph``. Word ignores
    even-page headers while ``Document.settings.odd_and_even_pages_header_footer`` is off.
    """

    def __new__(cls, *, _private: _Never) -> HeaderFooter: ...
    @property
    def is_linked_to_previous(self) -> bool:
        """``True`` when the section has no story of its own and shows the previous section's. Assign ``False`` to give
        the section its own story, which starts as a copy of the inherited content; assign ``True`` to drop the
        section's own story and inherit again.
        """
    @is_linked_to_previous.setter
    def is_linked_to_previous(self, value: bool) -> None: ...
    @property
    def paragraphs(self) -> tuple[Paragraph, ...]:
        """The paragraphs of the story as a tuple; tables are not included. For a linked header or footer these are the
        paragraphs of the section it inherits from, and the tuple is empty when no section has one.
        """
    def add_paragraph(self, text: str = "", style: str | None = None) -> Paragraph:
        """Append a paragraph with ``text`` to the end of the story and return it, creating the story first when the
        section has none. ``style`` is a paragraph style name or id; when omitted the document's ``Header`` or
        ``Footer`` style is used if it has one. On a linked header or footer the paragraph goes into the shared story
        of the earlier section, and ``is_linked_to_previous`` stays ``True``.
        """
    @property
    def tables(self) -> tuple[Table, ...]:
        """The tables of the header or footer, those written in its block content controls too."""
    def add_table(self, rows: int, cols: int) -> Table:
        """Append a table of ``rows`` by ``cols`` to the end of the story and return it, creating the story first when
        the section has none. As ``add_paragraph``, on a linked header or footer the table goes into the shared story.
        """

@_final
class FootnoteEndnote:
    """A footnote or an endnote of the document, returned by ``Document.add_footnote`` and ``Document.add_endnote``. It
    stays valid until the note is deleted; a later read then raises ``StaleElementError``.
    """

    def __new__(cls, *, _private: _Never) -> FootnoteEndnote: ...
    @property
    def id(self) -> int:
        """The ``w:id`` of the note, an ``int``. A structural edit retires the handle and no call fetches it again, but
        the id keeps naming the note: remove it later with ``Document.remove_footnote`` or ``remove_endnote``.
        """
    @property
    def paragraphs(self) -> tuple[Paragraph, ...]:
        """The paragraphs of the note as a tuple; tables are not included. The first paragraph of a note made by
        ``Document.add_footnote`` reads with a leading space, which follows the reference mark.
        """
    @property
    def tables(self) -> tuple[Table, ...]:
        """The tables of the note, those written in its block content controls too."""
    def add_paragraph(self, text: str = "") -> Paragraph:
        """Append a paragraph with ``text`` to the end of the note and return it. Under a tracked changes session the
        paragraph is written as inserted.
        """
    def add_table(self, rows: int, cols: int) -> Table:
        """Append a table of ``rows`` by ``cols`` to the end of the note and return it. Under a tracked changes session
        the table is written as inserted.
        """
    def delete(self) -> None:
        """Delete the note together with its reference in the body. The handle is stale afterwards and raises
        ``StaleElementError`` when used.
        """

@_final
class Settings:
    """The document settings (``word/settings.xml``) the library exposes, read from ``Document.settings``."""

    @property
    def track_revisions(self) -> bool | None:
        """The ``w:trackRevisions`` flag, ``None`` when the file does not hold it. When ``True``, Word records edits as
        tracked changes once the file is open; edits made through this library are not recorded for that reason (use
        ``Document.track_changes``). Assign ``None`` to remove the flag.
        """
    @track_revisions.setter
    def track_revisions(self, value: bool | None) -> None: ...
    def __new__(cls, *, _private: _Never) -> Settings: ...
    @property
    def odd_and_even_pages_header_footer(self) -> bool:
        """Whether odd and even pages have different headers and footers. Assignable. It changes which header a page
        shows, not the header stories themselves.
        """
    @odd_and_even_pages_header_footer.setter
    def odd_and_even_pages_header_footer(self, value: bool) -> None: ...


@_final
class Section:
    """A read-only snapshot of the page setup of one section, from ``Document.sections`` or ``Document.update_section``.
    Lengths are ``Emu`` integers, which the length arguments of ``update_section`` take back as given. Use ``Document.section(i)`` for the live ``SectionHandle``, which also reaches headers
    and footers.
    """

    @property
    def left_margin(self) -> _Never:
        """Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).left_margin``, the
        live handle.
        """
    @left_margin.setter
    def left_margin(self, value: int) -> None: ...
    @property
    def header(self) -> _Never:
        """Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).header``, the live
        handle.
        """
    @property
    def footer(self) -> _Never:
        """Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).footer``, the live
        handle.
        """
    @property
    def first_page_header(self) -> _Never:
        """Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).first_page_header``,
        the live handle.
        """
    @property
    def different_first_page_header_footer(self) -> _Never:
        """Not available on a snapshot: raises ``NotImplementedError`` naming
        ``document.section(i).different_first_page_header_footer``, the live handle.
        """
    @different_first_page_header_footer.setter
    def different_first_page_header_footer(self, value: bool) -> None: ...
    def __new__(
        cls,
        *,
        ordinal: int,
        is_final: bool,
        orientation: str | None,
        page_width: int | None,
        page_height: int | None,
        margin_top: int | None,
        margin_right: int | None,
        margin_bottom: int | None,
        margin_left: int | None,
        gutter: int | None,
        column_count: int | None,
        column_spacing: int | None,
        page_number_start: int | None,
        header_distance: int | None,
        footer_distance: int | None,
        different_first_page: bool | None,
        break_type: str | None,
    ) -> Section: ...
    @property
    def ordinal(self) -> int:
        """The position of the section in the document, from 0."""
    @property
    def is_final(self) -> bool:
        """Whether this is the last section, the one whose properties end the body."""
    @property
    def orientation(self) -> str | None:
        """``"portrait"`` or ``"landscape"``, or ``None`` when the section does not say."""
    @property
    def page_width(self) -> int | None:
        """The page width in EMU (an ``Emu``), or ``None`` when the section sets none."""
    @property
    def page_height(self) -> int | None:
        """The page height in EMU (an ``Emu``), or ``None`` when the section sets none."""
    @property
    def margin_top(self) -> int | None:
        """The top margin in EMU, or ``None`` when the section sets none."""
    @property
    def margin_right(self) -> int | None:
        """The right margin in EMU, or ``None`` when the section sets none."""
    @property
    def margin_bottom(self) -> int | None:
        """The bottom margin in EMU, or ``None`` when the section sets none."""
    @property
    def margin_left(self) -> int | None:
        """The left margin in EMU, or ``None`` when the section sets none."""
    @property
    def gutter(self) -> int | None:
        """The gutter margin, added on the binding side, in EMU, or ``None`` when the section sets none."""
    @property
    def column_count(self) -> int | None:
        """The number of text columns, or ``None`` when the section does not set it (one column)."""
    @property
    def column_spacing(self) -> int | None:
        """The space between text columns in EMU, or ``None`` when the section sets none."""
    @property
    def page_number_start(self) -> int | None:
        """The page number the section restarts at, or ``None`` when its numbering continues."""
    @property
    def header_distance(self) -> int | None:
        """The distance from the top edge of the page to the header in EMU, or ``None`` when the section sets none."""
    @property
    def footer_distance(self) -> int | None:
        """The distance from the bottom edge of the page to the footer in EMU, or ``None`` when the section sets none."""
    @property
    def different_first_page(self) -> bool | None:
        """Whether the first page has its own header and footer, or ``None`` when the section does not say."""
    @property
    def break_type(self) -> str | None:
        """How the section starts (``"nextPage"``, ``"continuous"``, ``"evenPage"``, ``"oddPage"``, ``"nextColumn"``), or
        ``None`` when the section does not say (a new page).
        """


@_final
class Style:
    """A style of the document, a read-only snapshot taken by ``Document.styles``. Style references (``based_on``,
    ``next_style``, ``linked_style``) are style ids, not names. Change styles with ``Document.set_style`` and
    ``Document.add_style``.
    """

    def __new__(
        cls,
        *,
        style_id: str,
        name: str | None,
        based_on: str | None,
        style_type: str,
        linked_style: str | None,
        next_style: str | None,
        priority: int | None,
        auto_redefine: bool | None,
        hidden: bool | None,
        semi_hidden: bool | None,
        unhide_when_used: bool | None,
        quick_format: bool | None,
        locked: bool | None,
        is_default: bool,
    ) -> Style: ...
    @property
    def style_id(self) -> str:
        """The style id, the key the document and ``based_on`` use."""
    @property
    def name(self) -> str | None:
        """The style name as the user sees it (for example ``"heading 1"`` for the id ``Heading1``), or ``None``."""
    @property
    def based_on(self) -> str | None:
        """The style id of the style this one is based on, or ``None``."""
    @property
    def style_type(self) -> str:
        """The type: ``"paragraph"``, ``"character"``, ``"table"`` or ``"numbering"``."""
    @property
    def linked_style(self) -> str | None:
        """The style id of the linked paragraph or character style, or ``None``."""
    @property
    def next_style(self) -> str | None:
        """The style id applied to the paragraph that follows, or ``None``."""
    @property
    def priority(self) -> int | None:
        """The ``w:uiPriority`` sort order of the style, an ``int``, or ``None``."""
    @property
    def auto_redefine(self) -> bool | None:
        """The ``w:autoRedefine`` flag, or ``None`` when the file does not hold it."""
    @property
    def hidden(self) -> bool | None:
        """The ``w:hidden`` flag, or ``None`` when the file does not hold it."""
    @property
    def semi_hidden(self) -> bool | None:
        """The ``w:semiHidden`` flag, or ``None`` when the file does not hold it."""
    @property
    def unhide_when_used(self) -> bool | None:
        """The ``w:unhideWhenUsed`` flag, or ``None`` when the file does not hold it."""
    @property
    def quick_format(self) -> bool | None:
        """The ``w:qFormat`` flag (shown in the quick style gallery), or ``None`` when the file does not hold it."""
    @property
    def locked(self) -> bool | None:
        """The ``w:locked`` flag, or ``None`` when the file does not hold it."""
    @property
    def is_default(self) -> bool:
        """Whether this is the default style of its type."""


@_final
class Chart:
    """Owned, read-only snapshot of one qualified direct-body chart occurrence."""

    def __new__(cls, *, _private: _Never) -> Chart: ...
    @property
    def chart_type(self) -> int | None:
        """The chart type as an ``XL_CHART_TYPE`` integer, or ``None`` when the chart is of a kind that has no
        ``XL_CHART_TYPE`` value here.
        """
    @property
    def categories(self) -> tuple[str, ...]:
        """The category labels of the chart as a tuple of ``str``, as stored in the chart."""
    @property
    def series(self) -> tuple[_CategorySeriesData, ...]:
        """The series of the chart as a tuple of ``CategorySeriesData`` (a new tuple of snapshots on each access), each
        with its name and its values.
        """


@_final
class ListLevel:
    """One level of a numbering definition for ``Document.add_numbering_definition``.

    ``format`` is a Word ``w:numFmt`` name such as ``decimal``, ``lowerLetter`` or ``bullet``. ``text`` is the level
    text, ``%1.`` or a bullet glyph by default. The indents are EMU, as ``Length`` values are, and default to half an
    inch per level with a quarter-inch hanging indent.
    """

    @staticmethod
    def checklist(*, checked: bool = False) -> ListLevel:
        """Build a checklist level: a bullet level whose glyph is the ballot box ``U+2610``, or the checked ballot box
        ``U+2611`` when ``checked`` is ``True``.
        """
    def __new__(
        cls,
        *,
        format: str = "decimal",
        text: str | None = None,
        start: int | None = None,
        left_indent: int | None = None,
        hanging_indent: int | None = None,
        font: str | None = None,
    ) -> ListLevel: ...
    @property
    def format(self) -> str:
        """The Word ``w:numFmt`` name, such as ``"decimal"``, ``"lowerLetter"`` or ``"bullet"``. A name that is not a
        Word numbering format raises ``ValueError`` when the level is built.
        """
    @property
    def font(self) -> str | None:
        """The font name of the number or bullet glyph, or ``None`` to keep the document font."""
    @property
    def text(self) -> str | None:
        """The level text, such as ``"%1."`` or a bullet glyph, or ``None`` for the default."""
    @property
    def start(self) -> int | None:
        """The number the level starts at, or ``None`` for the default."""
    @property
    def left_indent(self) -> int | None:
        """The left indent as an ``int`` in EMU, or ``None`` for the default (half an inch per level)."""
    @property
    def hanging_indent(self) -> int | None:
        """The hanging indent as an ``int`` in EMU, or ``None`` for the default (a quarter inch). It cannot be negative."""


@_final
class CoreProperties:
    """The package core properties (``docProps/core.xml``) under python-docx's attribute names.

    Text properties read as an empty string when absent, ``revision`` as zero, and dates as ``None``. Assigning
    ``None`` or empty text removes a property. A write replaces the native model and creates the part, its package
    relationship and its content type when the document has none. It changes no content, so handles stay valid.
    """

    def __new__(cls, *, _private: _Never) -> CoreProperties: ...
    @property
    def author(self) -> str:
        """The author (``dc:creator``) as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""``
        removes it.
        """
    @author.setter
    def author(self, value: str | None) -> None: ...
    @property
    def category(self) -> str:
        """The category as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it."""
    @category.setter
    def category(self, value: str | None) -> None: ...
    @property
    def comments(self) -> str:
        """The description (``dc:description``) as text, ``""`` when absent. At most 255 characters; assigning ``None``
        or ``""`` removes it.
        """
    @comments.setter
    def comments(self, value: str | None) -> None: ...
    @property
    def content_status(self) -> str:
        """The content status as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes
        it.
        """
    @content_status.setter
    def content_status(self, value: str | None) -> None: ...
    @property
    def created(self) -> _datetime.datetime | None:
        """The creation time as a timezone-aware ``datetime`` in UTC, or ``None`` when absent. Assign a ``datetime`` (a
        naive one is taken as UTC) or ``None`` to remove it; any other type raises ``TypeError``.
        """
    @created.setter
    def created(self, value: _datetime.datetime | None) -> None: ...
    @property
    def identifier(self) -> str:
        """The identifier as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it."""
    @identifier.setter
    def identifier(self, value: str | None) -> None: ...
    @property
    def keywords(self) -> str:
        """The keywords as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it."""
    @keywords.setter
    def keywords(self, value: str | None) -> None: ...
    @property
    def language(self) -> str:
        """The language as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it."""
    @language.setter
    def language(self, value: str | None) -> None: ...
    @property
    def last_modified_by(self) -> str:
        """The name of the last person to modify the file, as text, ``""`` when absent. At most 255 characters; assigning
        ``None`` or ``""`` removes it.
        """
    @last_modified_by.setter
    def last_modified_by(self, value: str | None) -> None: ...
    @property
    def last_printed(self) -> _datetime.datetime | None:
        """The time of the last print as a timezone-aware ``datetime`` in UTC, or ``None`` when absent. Assign a
        ``datetime`` or ``None``; any other type raises ``TypeError``.
        """
    @last_printed.setter
    def last_printed(self, value: _datetime.datetime | None) -> None: ...
    @property
    def modified(self) -> _datetime.datetime | None:
        """The last modification time as a timezone-aware ``datetime`` in UTC, or ``None`` when absent. Assign a
        ``datetime`` or ``None``; any other type raises ``TypeError``. The library does not update it by itself.
        """
    @modified.setter
    def modified(self, value: _datetime.datetime | None) -> None: ...
    @property
    def revision(self) -> int:
        """The revision number as an ``int``, ``0`` when absent or unreadable. Assign an int of at least 1, or ``None``
        to remove it; a smaller value raises ``ValueError``.
        """
    @revision.setter
    def revision(self, value: int | None) -> None: ...
    @property
    def subject(self) -> str:
        """The subject as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it."""
    @subject.setter
    def subject(self, value: str | None) -> None: ...
    @property
    def title(self) -> str:
        """The title as text, ``""`` when absent. At most 255 characters; a longer text raises ``ValueError``, and
        assigning ``None`` or ``""`` removes the title.
        """
    @title.setter
    def title(self, value: str | None) -> None: ...
    @property
    def version(self) -> str:
        """The version as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it."""
    @version.setter
    def version(self, value: str | None) -> None: ...


_FontKind = _Literal["regular", "bold", "italic", "bold_italic"]
_FontInput = bytes | str | _os.PathLike[str] | _BinaryIO

@_final
class FontEmbeddingLicense:
    """Caller authorization is required, and the font's own ``fsType`` is read too: a face whose licence forbids
    embedding (Restricted License, or bitmap embedding only) is refused unless ``overrides_font_restriction`` is true.
    """

    def __new__(
        cls, *, authorized: bool, identity: str, overrides_font_restriction: bool = False
    ) -> FontEmbeddingLicense: ...
    @property
    def authorized(self) -> bool:
        """Whether the caller states that embedding the font is authorized. ``Document.embed_font`` raises ``ValueError``
        unless it is ``True``.
        """
    @property
    def identity(self) -> str:
        """Free text naming the licence or the grant the caller relies on. ``Document.embed_font`` raises ``ValueError``
        when it is empty.
        """
    @property
    def overrides_font_restriction(self) -> bool:
        """Whether the caller states that a separate licence allows embedding a face whose own ``fsType`` forbids it
        (Restricted License, or bitmap embedding only), which ``embed_font`` refuses otherwise.
        """

@_final
class EmbeddedFont:
    """One embedded face of a font, a read-only snapshot read from ``FontDefinition.embedded_fonts``."""

    @property
    def kind(self) -> _FontKind:
        """The face: ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``."""
    @property
    def data(self) -> bytes:
        """The font file bytes as given to ``Document.embed_font``, not the obfuscated form stored in the package. A
        face a file stores unobfuscated is read as is.
        """
    @property
    def font_key(self) -> str:
        """The key (a GUID in braces) that identifies the embedded face. ``Document.embed_font`` derives it from the font
        bytes when none is given.
        """
    @property
    def subsetted(self) -> bool:
        """``True`` when the embedded face is flagged as a subset of the font, as given to ``Document.embed_font``."""
    @property
    def license(self) -> FontEmbeddingLicense:
        """The ``FontEmbeddingLicense`` the caller gave when the face was embedded. A face whose file records no licence
        reads as ``authorized=False`` with an empty identity.
        """

@_final
class FontDefinition:
    """A font entry of the font table (``word/fontTable.xml``), read from ``Document.fonts``: its name, family and pitch
    hints, and any embedded faces. It is a read-only snapshot; build one with ``FontDefinition(name, ...)`` for
    ``Document.set_font``.
    """

    def __new__(cls, name: str, *, alternate_name: str | None = None, family: str | None = None, pitch: str | None = None) -> FontDefinition: ...
    @property
    def name(self) -> str:
        """The font name."""
    @property
    def alternate_name(self) -> str | None:
        """The alternate name of the font (``w:altName``), or ``None``."""
    @property
    def family(self) -> str | None:
        """The font family hint (``w:family``), or ``None``: ``"roman"``, ``"swiss"``, ``"modern"``, ``"script"``,
        ``"decorative"`` or ``"auto"``; ``Document.set_font`` raises ``DocxError`` for any other value.
        """
    @property
    def pitch(self) -> str | None:
        """The pitch hint (``w:pitch``), or ``None``: ``"default"``, ``"fixed"`` or ``"variable"``; ``Document.set_font``
        raises ``DocxError`` for any other value.
        """
    @property
    def embedded_fonts(self) -> tuple[EmbeddedFont, ...]:
        """A tuple of the ``EmbeddedFont`` faces embedded for this font, empty when none is."""

@_final
class MailMergePackageSource:
    """The data of a mail merge: rows held in the document (``MailMergePackageSource.embedded``) or a declaration of an
    external source (``MailMergePackageSource.external``). oxoffice does not open an external source.
    """

    def __new__(cls, *, _private: _Never) -> MailMergePackageSource: ...
    @staticmethod
    def embedded(columns: _Sequence[str], records: _Sequence[_Sequence[str]]) -> MailMergePackageSource:
        """Build a source from rows held in the document: ``columns`` are the column names and ``records`` the rows, each
        a sequence of strings. The rows are stored offline as a custom XML table that oxoffice reads back; Word is not
        known to read it as a data source.
        """
    @staticmethod
    def external(uri: str) -> MailMergePackageSource:
        """Build a source declared by ``uri``, which must be a ``file:`` or ``https:`` URI (``odbc://``, ``http://`` and
        a bare path raise ``DocxError``). oxoffice opens nothing: Word connects when the user merges.
        """
    @property
    def kind(self) -> _Literal["embedded", "external"]:
        """``"embedded"`` for rows held in the document, ``"external"`` for a declared source."""
    @property
    def columns(self) -> tuple[str, ...]:
        """The column names of an embedded source as a tuple of ``str``; empty for an external source."""
    @property
    def records(self) -> tuple[tuple[str, ...], ...]:
        """The rows of an embedded source as a tuple of tuples of ``str``; empty for an external source."""
    @property
    def uri(self) -> str | None:
        """The URI of an external source, or ``None`` for an embedded one."""

@_final
class MailMergeSettings:
    """Word's ``w:mailMerge`` settings of a document (main document type, data type, query, destination, ...). A field
    that is not set reads ``None``. Used in ``MailMergePackageOptions.settings``.
    """

    def __new__(
        cls,
        *,
        main_document_type: _Literal["catalog", "envelopes", "mailingLabels", "formLetters", "email", "fax"] | None = "formLetters",
        link_to_query: bool | None = None,
        data_type: str | None = "textFile",
        connect_string: str | None = None,
        query: str | None = None,
        do_not_suppress_blank_lines: bool | None = None,
        destination: _Literal["newDocument", "printer", "email", "fax"] | None = None,
        address_field_name: str | None = None,
        mail_subject: str | None = None,
        mail_as_attachment: bool | None = None,
        view_merged_data: bool | None = None,
        active_record: int | None = None,
        check_errors: int | None = None,
    ) -> MailMergeSettings: ...
    @property
    def main_document_type(self) -> _Literal["catalog", "envelopes", "mailingLabels", "formLetters", "email", "fax"] | None:
        """The kind of main document: ``"catalog"``, ``"envelopes"``, ``"mailingLabels"``, ``"formLetters"``, ``"email"``
        or ``"fax"``, or ``None`` when not set.
        """
    @property
    def link_to_query(self) -> bool | None:
        """Whether the document is linked to the query, or ``None`` when not set."""
    @property
    def data_type(self) -> str | None:
        """The data source type (for example ``"textFile"``), or ``None`` when not set."""
    @property
    def connect_string(self) -> str | None:
        """The connection string of the data source, or ``None`` when not set."""
    @property
    def query(self) -> str | None:
        """The query that selects the data, or ``None`` when not set."""
    @property
    def do_not_suppress_blank_lines(self) -> bool | None:
        """``True`` when blank lines are not suppressed, ``None`` when not set."""
    @property
    def destination(self) -> _Literal["newDocument", "printer", "email", "fax"] | None:
        """Where the merge goes: ``"newDocument"``, ``"printer"``, ``"email"`` or ``"fax"``, or ``None`` when not set."""
    @property
    def address_field_name(self) -> str | None:
        """The name of the address field, or ``None`` when not set."""
    @property
    def mail_subject(self) -> str | None:
        """The subject of the merged mail, or ``None`` when not set."""
    @property
    def mail_as_attachment(self) -> bool | None:
        """Whether the merged document is mailed as an attachment, or ``None`` when not set."""
    @property
    def view_merged_data(self) -> bool | None:
        """Whether the merged data is shown in place of the fields, or ``None`` when not set."""
    @property
    def active_record(self) -> int | None:
        """The active record number, or ``None`` when not set."""
    @property
    def check_errors(self) -> int | None:
        """The error-checking mode number, or ``None`` when not set."""

@_final
class MailMergeFieldMapping:
    """Maps one column of a mail-merge data source to one of Word's address roles (``FirstName``, ``LastName``,
    ``EmailAddress``, ...). Passed in ``MailMergePackageOptions.mappings`` and read back from it. A role that is not
    one of Word's raises ``DocxError``.
    """

    def __new__(cls, column: int, source_name: str, mapped_name: str, *, language: str | None = None, dynamic_address: bool | None = None) -> MailMergeFieldMapping: ...
    @property
    def column(self) -> int:
        """The zero-based column of the data source that this mapping applies to."""
    @property
    def source_name(self) -> str:
        """The name of the column in the data source."""
    @property
    def mapped_name(self) -> str:
        """The Word address role the column is mapped to, such as ``"FirstName"``, ``"LastName"``, ``"EmailAddress"`` or
        ``"Address1"``.
        """
    @property
    def language(self) -> str | None:
        """The language of the mapping, or ``None`` when not stated."""
    @property
    def dynamic_address(self) -> bool | None:
        """Whether the mapping is dynamic for an address, or ``None`` when not stated."""

@_final
class MailMergeRecipient:
    """Includes or leaves out one recipient of a mail-merge data source. Passed in ``MailMergePackageOptions.recipients``
    and read back from it.
    """

    def __new__(cls, column: int, unique_tag: bytes, *, active: bool = True) -> MailMergeRecipient: ...
    @property
    def column(self) -> int:
        """The zero-based column of the data source this recipient entry refers to."""
    @property
    def unique_tag(self) -> bytes:
        """The opaque identity bytes of the recipient."""
    @property
    def active(self) -> bool:
        """``True`` when the recipient is included in the merge, ``False`` when it is left out."""

@_final
class MailMergePackageOptions:
    """Everything of a document's mail-merge setup: data source, settings, field mappings and recipients. Passed to
    ``Document.set_mail_merge_package`` and returned by ``Document.mail_merge_package``.
    """

    def __new__(
        cls,
        source: MailMergePackageSource,
        *,
        settings: MailMergeSettings | None = None,
        mappings: _Sequence[MailMergeFieldMapping] = (),
        recipients: _Sequence[MailMergeRecipient] = (),
    ) -> MailMergePackageOptions: ...
    @property
    def source(self) -> MailMergePackageSource:
        """The ``MailMergePackageSource`` of the package: its embedded rows or its external declaration."""
    @property
    def settings(self) -> MailMergeSettings:
        """The ``MailMergeSettings`` of the package."""
    @property
    def mappings(self) -> tuple[MailMergeFieldMapping, ...]:
        """The field mappings of the package as a tuple of ``MailMergeFieldMapping``."""
    @property
    def recipients(self) -> tuple[MailMergeRecipient, ...]:
        """The recipient entries of the package as a tuple of ``MailMergeRecipient``."""

@_final
class MailMergePackageDiagnostic:
    """Why ``Document.prepare_mail_merge_data`` returned no records. Read-only; found in
    ``MailMergePreparedData.diagnostics``.
    """

    def __new__(cls, *, _private: _Never) -> MailMergePackageDiagnostic: ...
    @property
    def kind(self) -> _Literal["external_source_blocked", "external_source_unavailable", "unsupported_source"]:
        """Why no records were returned: ``"external_source_blocked"`` (an external source while the policy is offline),
        ``"external_source_unavailable"`` or ``"unsupported_source"``.
        """
    @property
    def message(self) -> str:
        """A text explaining the diagnostic."""

@_final
class MailMergePreparedData:
    """The result of ``Document.prepare_mail_merge_data``: the records as dicts keyed by column name, or no records and
    the diagnostics that explain why. Read-only.
    """

    def __new__(cls, *, _private: _Never) -> MailMergePreparedData: ...
    @property
    def records(self) -> tuple[dict[str, str], ...]:
        """The records as a tuple of dicts, each mapping a column name to its text."""
    @property
    def diagnostics(self) -> tuple[MailMergePackageDiagnostic, ...]:
        """Why ``records`` is empty, as a tuple of ``MailMergePackageDiagnostic`` (empty when the records were prepared)."""

@_final
class Document:
    """A Word document (.docx or .dotx) opened from a path or a stream, or created empty with ``Document()``. Read it
    with ``paragraphs``, ``tables``, ``comments``, ``revisions``; edit it with the ``add_*``, ``insert_*``,
    ``replace_*`` and ``remove_*`` methods; write it with ``save`` or ``to_bytes``. Handles read from it
    (``Paragraph``, ``Run``, ``Table``) go stale after an edit that retires them.

    A new document holds Word's usual styles: Normal, Heading 1 to 9, Title, Subtitle, No Spacing, Quote, List
    Paragraph, Caption and Table Grid.
    """

    def sign(self, private_key: bytes, certificate: bytes) -> _SignatureReport:
        """Sign current typed content with DER or one unencrypted PKCS#8/X.509 PEM block.

        ``private_key`` is the bytes of an RSA key in PKCS#8, ``certificate`` the bytes of an X.509 certificate. The
        signature covers every part and relationship and is in the document when the call returns; it returns the
        report ``verify_signatures`` returns for it. A document that already holds a signature raises ``PackageError``.
        A report is a dict: ``signature_part``, ``signer`` (``subject``, ``issuer``, ``serial_number``),
        ``cryptographically_valid``, ``coverage_complete``, ``covered_parts``, ``covered_relationships`` and
        ``issues``, a list of ``{"kind": ..., "details": {...}}`` such as ``changed_reference`` or
        ``uncovered_relationship``.
        """
    def set_mail_merge_package(self, options: MailMergePackageOptions) -> None:
        """Writes Word's mail-merge setup from a ``MailMergePackageOptions`` (data source, settings, field mappings,
        recipients) without merging anything, replacing any setup the file already had; read it back with
        ``mail_merge_package()``.
        """
    def mail_merge_package(self) -> MailMergePackageOptions | None:
        """The mail-merge setup stored in the document (Word's ``w:mailMerge`` settings and data source) as a
        ``MailMergePackageOptions``, or ``None`` when the document has none. A method, not a property.
        """
    def remove_mail_merge_package(self) -> bool:
        """Remove the mail-merge package (settings and data source) from the document; returns ``True`` when there was
        one and ``False`` otherwise.
        """
    def prepare_mail_merge_data(self, *, policy: _Literal["offline", "caller_supplied"] = "offline", external_records: _Sequence[_Mapping[str, str]] | None = None) -> MailMergePreparedData:
        """Read the records of the stored mail-merge package without merging: returns a ``MailMergePreparedData`` whose
        ``records`` are dicts (column to text) and ``diagnostics`` explain what could not be read. With
        ``policy="offline"`` (default) only an embedded data source is read: an external one gives an
        ``external_source_blocked`` diagnostic and no records, and an embedded one with field mappings or recipients
        gives an ``unsupported_source`` diagnostic and no records. With ``policy="caller_supplied"`` the
        rows you pass in ``external_records`` are returned instead. ``DocxError`` when the document has no mail-merge
        package or when ``external_records`` is given with the offline policy; ``ValueError`` for another ``policy``.
        """
    def verify_signatures(self) -> tuple[_SignatureReport, ...]:
        """Verify serialized current content, without publishing state or asserting chain trust. It returns one report
        (the dict ``sign`` describes) for each signature, an empty tuple when the document is unsigned. It checks the
        document as it is now, so an edit made after signing shows in ``issues``.
        """
    @property
    def fonts(self) -> tuple[FontDefinition, ...]:
        """The font table as a tuple of ``FontDefinition`` (``name``, ``alternate_name``, ``family``, ``pitch``,
        ``embedded_fonts``), a snapshot taken at each access; the index of a record is what ``embed_font_at`` takes.
        A font table can hold two records of one name: the calls that take a name refuse it with ``DocxError``, so
        use the ``_at`` calls with the index.
        """
    def set_font(self, font: FontDefinition) -> None:
        """Adds a font record to the font table, or replaces the record of the same name with the given
        ``FontDefinition`` (its embedded faces are kept, its other fields come from the new definition). Returns
        ``None``. ``DocxError`` when ``family`` or ``pitch`` is not one of the values listed on ``FontDefinition``, or
        when the name matches several records (``set_font_at`` then addresses one).
        """
    def set_font_at(self, index: int, font: FontDefinition) -> None:
        """Replaces the font record at ``index`` of the font table with ``font``. The name must stay the record's own,
        else ``DocxError`` ("does not rename"); an ``index`` out of range raises ``IndexError``.
        """
    def embed_font(self, name: str, font: _FontInput, kind: _FontKind = "regular", *, license: FontEmbeddingLicense, font_key: str | None = None, subsetted: bool = False) -> None:
        """Embed the TrueType or OpenType face ``font`` (a path, bytes or a binary file) in the font record called
        ``name``, creating the record when there is none, as the face ``kind`` (``"regular"``, ``"bold"``,
        ``"italic"`` or ``"bold_italic"``). ``license`` is required, with ``authorized=True`` and a non-empty identity
        (``ValueError`` otherwise); a face whose own licence forbids embedding (the ``fsType`` of its ``OS/2`` table is
        Restricted License or bitmap embedding only, as Word reads it) raises ``DocxError`` unless the licence has
        ``overrides_font_restriction=True``, for a caller who holds a separate licence. A face of the same kind is
        replaced, and an unsupported font raises ``DocxError``.
        ``font_key`` is the GUID the face is stored under, derived from the font data when omitted; one that is not a
        16-byte GUID raises ``DocxError``. ``subsetted`` only writes the flag that says the font is a subset: the
        whole font is stored. Every handle stays valid.

        Embedding turns ``embed_true_type_fonts`` on. The renders of oxoffice (``to_pdf``, the page images) draw
        the embedded face; a font of the same name given by ``fonts=`` or ``font_dir=`` wins over it, and a document
        whose ``embed_true_type_fonts`` is ``False`` has its embedded faces ignored (an absent flag counts as on).
        All four kinds are stored, and the renders of oxoffice use the faces supplied.
        """
    def embed_font_at(self, index: int, font: _FontInput, kind: _FontKind = "regular", *, license: FontEmbeddingLicense, font_key: str | None = None, subsetted: bool = False) -> None:
        """Like ``embed_font`` but addresses the font record by its 0-based index in ``Document.fonts`` instead of its
        name (``IndexError`` when out of range) and never creates a record. The same ``license`` is required, a face
        of the same kind is replaced, and every handle stays valid.
        """
    def remove_font(self, name: str) -> FontDefinition | None:
        """Remove the font record called ``name`` and its embedded faces from the font table; returns the removed
        ``FontDefinition``, or ``None`` when no record has that name. ``DocxError`` when several records carry the
        name: use ``remove_font_at``.
        """
    def remove_font_at(self, index: int) -> FontDefinition:
        """Remove the font record at the zero-based ``index`` of ``doc.fonts`` and return it as a ``FontDefinition``;
        ``IndexError`` when the index is out of range.
        """
    def remove_embedded_font(self, name: str, kind: _FontKind = "regular") -> EmbeddedFont | None:
        """Remove one embedded face of the font record called ``name``; ``kind`` is ``"regular"`` (default), ``"bold"``,
        ``"italic"`` or ``"bold_italic"`` (``ValueError`` otherwise). The record stays in the font table. Returns the
        removed ``EmbeddedFont``, or ``None`` when there was none. ``DocxError`` when several records carry the name:
        use ``remove_embedded_font_at``.
        """
    def remove_embedded_font_at(self, index: int, kind: _FontKind = "regular") -> EmbeddedFont | None:
        """Remove one embedded face of the font record at the zero-based ``index`` of ``doc.fonts``; ``kind`` is
        ``"regular"`` (default), ``"bold"``, ``"italic"`` or ``"bold_italic"``. Returns the removed ``EmbeddedFont``,
        or ``None`` when there was none; ``IndexError`` for an index out of range.
        """
    @property
    def embed_true_type_fonts(self) -> bool | None:
        """Whether Word keeps embedding the document's TrueType fonts when it saves again (``w:embedTrueTypeFonts``):
        ``True``, ``False`` or ``None`` when unset.
        """
    @embed_true_type_fonts.setter
    def embed_true_type_fonts(self, value: bool | None) -> None: ...
    @property
    def save_subset_fonts(self) -> bool | None:
        """Whether Word embeds only the characters in use when it saves the document again (``w:saveSubsetFonts``):
        ``True``, ``False``, or ``None`` when the file does not say.
        """
    @save_subset_fonts.setter
    def save_subset_fonts(self, value: bool | None) -> None: ...
    @property
    def embed_system_fonts(self) -> bool | None:
        """Whether Word also embeds common system fonts when it saves the document again (``w:embedSystemFonts``):
        ``True``, ``False`` or ``None`` when unset.
        """
    @embed_system_fonts.setter
    def embed_system_fonts(self, value: bool | None) -> None: ...

    def add_chart(self, chart_type: int, chart_data: object, width: int, height: int, *, after: Paragraph | None = None) -> Paragraph:
        """Adds an editable chart with its embedded workbook and returns the ``Paragraph`` that holds it (its ``text`` is
        ``""``). ``chart_type`` is an ``XL_CHART_TYPE`` member, ``chart_data`` a ``CategoryChartData`` or
        ``XyChartData`` (the members are python-pptx's: ``LINE`` draws no markers, ``LINE_MARKERS`` does, ``XY_SCATTER``
        draws markers only, ``XY_SCATTER_LINES`` joins them), ``width`` and ``height`` are in EMU; the chart goes at the end of the body, or after the body
        ``Paragraph`` ``after``. Raises ``ValueError`` for an unsupported chart type, and ``DocxError`` under
        ``track_changes``, where it is not recorded yet.
        """
    def chart_legend(self, paragraph: Paragraph) -> dict[str, bool | str]:
        """Effective legend properties of the live direct-body chart paragraph.

        Returns ``{"visible", "position", "overlay"}``. A new chart has no legend, so ``visible`` is False.
        ``position`` is one of ``r``, ``l``, ``t``, ``b``, ``tr``.
        """
    def set_chart_legend(self, paragraph: Paragraph, *, visible: bool | None = None, position: _Literal["r", "l", "t", "b", "tr"] | None = None, overlay: bool | None = None) -> None:
        """None leaves a property unchanged. Hidden legends discard their settings.

        ``visible=True`` adds the legend to a chart that has none. ``position`` takes ``r``, ``l``, ``t``, ``b`` or
        ``tr``; any other value raises ``ValueError``.
        """
    def chart_data(self, paragraph: Paragraph) -> Chart:
        """The kind and cached data of the live direct-body chart paragraph."""
    def replace_chart_data(self, paragraph: Paragraph, chart_data: object) -> None:
        """Replaces the data of the chart in a direct body paragraph, in the chart and in its embedded workbook; the
        series formatting is kept and a chart another drawing shares is copied first.

        The chart kind is kept. A chart linked to an outside workbook raises ``DocxError``, and so does a document
        with track changes on.
        """
    def to_html(self) -> str:
        """The body as a complete HTML document: comments, notes, headers and footers are left out (``oxoffice docx
        convert`` appends them); equations are written as MathML; a chart is written as a table of its cached data.
        """
    def to_markdown(self) -> str:
        """The body as Markdown: comments, notes, headers and footers are left out (``oxoffice docx convert`` appends
        them); equations are written as LaTeX; a chart is written as a table of its cached data.
        """
    def text(self) -> str:
        """A method, not a property: returns the accepted-view text of the body as one string. A paragraph ends with a
        newline, a table row is one line whose cell paragraphs end with a tab, tracked insertions are included and
        tracked deletions are left out. Headers, footers and notes are not included; see ``text_report``.
        """
    def text_report(self) -> TextReport:
        """The body text of ``text`` followed by the other stories, each under a ``--- kind (part name) ---`` line, as a
        ``TextReport`` (``text``, ``scope``, ``revision_view`` always ``"accepted"``, ``diagnostics``). When a story
        part cannot be read (cut short, or with another root element than its kind has), it is left out and ``diagnostics`` names it, the other stories are kept and ``scope`` is
        ``"partial"``; when the other stories cannot be read at all, ``scope`` is ``"main"`` and only the body is
        returned.
        """
    def select_text(self, *, body_range: tuple[int, int] | None = None, section: str | None = None, grep: str | None = None, ignore_case: bool = False, context: int = 0) -> TextSelection:
        """The lines of a part of the body, by body index (``oxoffice docx text --range --section --grep --context``):
        the indexes ``body_range`` (first and last, inclusive; a last index past the end is cut), the section whose
        heading reads ``section`` (see ``section_range``), the indexes whose accepted text contains ``grep`` with
        ``context`` indexes around each. Every filter given applies. The other stories are not read. Raises when the
        range starts past the body or ends before it starts, when the section matches no heading or several, and for
        an empty ``grep``.
        """
    def section_range(self, heading: str) -> tuple[int, int]:
        """First and last body index of a heading and what it holds, down to the next heading of its level or higher (to
        the end of the body for the last). ``heading`` is matched exactly, then without regard to case; no match, or
        several, raises with the candidate headings.
        """
    def outline(self, *, pages: bool = True, body_range: tuple[int, int] | None = None, section: str | None = None, grep: str | None = None, ignore_case: bool = False) -> tuple[OutlineEntry, ...]:
        """The headings alone (``oxoffice docx text --outline``), each with its body index, level, style and, with
        ``pages``, its page: the document is laid out with the bundled fonts, as ``page_count`` and ``inspect`` do;
        ``pages=False`` lays nothing out. The filters are those of ``select_text``.
        """
    def to_odt(self) -> OdtExportResult:
        """Exports the document to OpenDocument Text and returns an ``OdtExportResult`` (``bytes``, ``diagnostics``);
        each ``OdtDiagnostic`` (``path``, ``message``) names something that was dropped. Equations are kept (LibreOffice
        reads them back as equations).
        """
    def to_rtf(self) -> RtfExportResult:
        """Exports the document to RTF and returns an ``RtfExportResult`` (``bytes``, ``diagnostics``); each
        ``RtfDiagnostic`` (``offset``, ``destination``, ``message``) names something that was dropped. Equations are
        kept (Word reads them back as equations), and so are the paragraph styles and each section's page size,
        orientation, margins and columns.
        """
    def to_epub(self) -> EpubExportResult:
        """Exports the document to EPUB and returns an ``EpubExportResult`` (``bytes``, ``diagnostics``); each
        ``EpubDiagnostic`` (``path``, ``message``) names something that was dropped or simplified.
        """
    def word_count(self) -> int:
        """A method, not a property: returns the number of whitespace-separated words of the accepted body text as an
        ``int`` (tracked insertions counted, deletions not). Headers, footers and notes are not counted.
        """
    def character_count(self, *, include_spaces: bool = True) -> int:
        """Returns the number of characters of the body and its tables, as Word counts them; ``include_spaces=False``
        leaves the spaces out.
        """
    def page_count(self, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False) -> int:
        """The number of pages of oxoffice's own layout of the document, an ``int``. The keyword arguments choose the
        fonts as for ``to_pdf`` (``system_fonts`` and ``bundled_fonts_only`` exclude each other, ``ValueError``; a
        missing ``font_dir`` raises ``FileNotFoundError``), so the count can differ with other fonts.
        """
    def pages_holding(self, text: str | None = None, *, body_index: int | None = None, ignore_case: bool = False) -> list[int]:
        """The zero-based pages that hold a text (every body item whose accepted text contains it, a table by all its
        cells) or a body item (``body_index``), ascending and each once: the argument of ``render_pages(pages=...)``,
        so a render of the pages around a text needs no page computed first. Pages are those of the layout with the
        bundled fonts only (the same on every machine, as ``page_count`` with ``bundled_fonts_only``), which can
        differ from the pages of the CLI (one-based, system fonts unless ``--bundled-fonts-only``). Only the body is
        searched, not headers, footers, text boxes or notes. In a table a text gives the pages its matching cells
        start on, a body index every page of the table; in a block content control (a table of contents) a text gives
        the pages of the paragraphs that hold it, a body index every page the control spans. Exactly one of ``text``
        and ``body_index`` (else ``ValueError``); a body index past the body raises ``DocxError``, a text found
        nowhere in the body gives ``[]``.
        """
        ...
    def changed_pages(self, other: Document) -> list[int]:
        """The zero-based pages of this document that are not drawn as the same page of ``other``, an earlier version of
        it: the check after an edit, and the argument of ``render_pages(pages=...)``. Pages are compared by position,
        by what they draw (a text and a formatting change alike), with the bundled fonts only. A page past the end of
        ``other`` is changed; a change that moves the text of the following pages marks them too. Compare
        ``page_count`` of both for a different page count.
        """
        ...
    def contact_sheet(self, pages: _Sequence[int] | None = None, *, dpi: float = 150.0, columns: int = 0, max_size: int = 1600) -> bytes:
        """One PNG of the zero-based ``pages`` (all by default) as thumbnails numbered with their one-based page number,
        in a grid of ``columns`` (0 chooses the number that makes them largest). ``dpi`` is the most the thumbnails
        use; the longest side of the image stays within ``max_size`` pixels, the thumbnails shrinking to fit, and a
        selection too large to read, or a page that does not exist, raises ``DocxError``. Bundled fonts only; pages
        are zero-based, labels one-based.
        """
        ...
    def validate(self) -> ValidationReport:
        """Checks the package and the document against the rules oxoffice knows and returns a ``ValidationReport``:
        ``findings`` (each with a ``severity`` of ``"error"`` or ``"warning"`` and a ``message``) and ``is_valid``. It
        checks the document as a save would write it now, with the checks of ``oxoffice docx validate``. A missing
        title or author is only a warning.
        """
    def render_template(self, data: dict[str, _JsonValue], *, grammar_version: int | None = None) -> int:
        """Render ``{{ path }}`` tags from data; comments are left as written. It returns the number of tags rendered.

        A tag may span runs; the text takes the format of its first run. ``{% for x in path %}`` and ``{% if path %}``
        blocks are closed by ``{% endfor %}`` and ``{% endif %}``, and each marker sits alone in its paragraph or
        table row. Values are written as JSON writes them (``3``, ``1.5``, ``true``): pass a string to control the
        format. A missing path, a marker that is not alone or one that is not closed raises ``ValueError`` naming the
        problem, and the document is left unchanged.
        """
    def set_note_policy(self, family: str, *, format: str | None = None, start: int | None = None, restart: str = "continuous", placement: str | None = None) -> None:
        """Sets how the document numbers and places its footnotes or endnotes: ``family`` is ``"footnote"`` or
        ``"endnote"``, ``format`` one of ``"decimal"``, ``"upperRoman"``, ``"lowerRoman"``, ``"upperLetter"``,
        ``"lowerLetter"``, ``"chicago"`` (the asterisk, dagger, double dagger and section sign, then doubled; ``None``
        keeps the family default: footnotes 1, 2, 3 and endnotes i, ii, iii, as Word shows them and a PDF draws them
        when the file sets no format), ``start`` the first number (a positive ``int``), ``restart`` ``"continuous"``,
        ``"eachSect"`` or ``"eachPage"``, and ``placement`` ``"pageBottom"``,
        ``"beneathText"``, ``"sectEnd"`` or ``"docEnd"`` (default ``"pageBottom"`` for footnotes, ``"docEnd"`` for
        endnotes). An unknown value raises ``ValueError``, ``start`` of 0 raises ``DocxError``; for one section use
        ``section(i).set_note_policy``.
        """
    def set_page_color(self, color: str) -> None:
        """Sets the page background colour of the document from six hex digits without ``#`` (for example ``"FDF6E3"``)
        and turns on its display. Anything else, ``"auto"`` included, raises ``DocxError``; under ``track_changes`` it
        raises ``DocxError`` too. There is no getter.
        """
    def set_text_watermark(self, text: str) -> None:
        """Author the existing native VML compatibility watermark: a VML shape in every active header variant, creating
        the headers where there are none. Google Docs drops it. For one section and variant, with the size, rotation,
        colour and opacity, use ``section(i).set_text_watermark``.
        """
    def set_image_watermark(self, data: bytes, filename: str, width: int, height: int) -> None:
        """Author the existing native VML image watermark, with checked EMU dimensions, in every active header variant.
        Google Docs drops it. For one section and variant, use ``section(i).set_image_watermark``.
        """
    def section(self, index: int) -> SectionHandle:
        """Returns the live ``SectionHandle`` of the section at ``index`` (zero-based), whose headers, footers,
        watermark, page border and note policy can be edited; ``IndexError`` when ``index`` is out of range. For a
        read-only snapshot use ``sections``, and for page setup ``update_section``.
        """
    def add_footnote(self, reference: Paragraph | Run, text: str = "") -> FootnoteEndnote:
        """Add a footnote whose reference goes at the end of ``reference``. Under a tracked changes session the reference
        and the note's content are written as inserted: rejecting removes the note.

        ``reference`` is a body paragraph or its last run. The reference mark takes Word's ``FootnoteReference``
        style, and a notes part that is new gets Word's separator notes. The returned handle is retired by a
        structural edit and cannot be fetched again: keep its ``id`` to remove the note later with
        ``remove_footnote``.
        """
    def add_endnote(self, reference: Paragraph | Run, text: str = "") -> FootnoteEndnote:
        """Add an endnote, as ``add_footnote`` adds a footnote, tracked the same way under a session."""
    @property
    def settings(self) -> Settings:
        """The ``Settings`` of the document, a live view of the flags Word keeps in ``settings.xml``: ``track_revisions``
        (``True``, ``False`` or ``None``) and ``odd_and_even_pages_header_footer``, both readable and assignable.
        """
    @property
    def default_font_name(self) -> str | None:
        """The document default font name written in ``w:docDefaults``, or ``None`` when it sets none. A new document has
        ``"Calibri"``. Assigning writes ``w:docDefaults``; a style that sets its own font keeps it.
        """
    @default_font_name.setter
    def default_font_name(self, value: str | None) -> None: ...
    @property
    def default_font_size(self) -> _shared.Length | None:
        """The document default font size as a ``Length`` (EMU: 139700 for 11 pt), or ``None`` when unset. Assigning
        writes ``w:docDefaults``; a style that sets its own size, such as a heading, keeps it.
        """
    @default_font_size.setter
    def default_font_size(self, value: _shared.Length | int | None) -> None: ...
    def __new__(cls, path: _Path | _BinaryIO | None = None) -> Document: ...
    @staticmethod
    def open(path: _Path | _BinaryIO) -> Document:
        """Open the document at ``path``, a filesystem path or a seekable binary stream read from its start (use
        ``Document.from_bytes`` for bytes). ``PackageError`` when the file is missing or is not a valid package.
        A Strict Open XML document is read as the Transitional one it twins, and a save writes Transitional.
        Static method.
        """
    @staticmethod
    def from_bytes(bytes: bytes) -> Document:
        """Static method: opens a document from the bytes of a .docx or .dotx file. Raises ``PackageError`` when the
        bytes are not a valid package. A Strict Open XML document is read as the Transitional one it twins, and a
        save writes Transitional.
        """
    @staticmethod
    def open_encrypted(path: _Path, password: str) -> Document:
        """Opens the password-protected document at ``path``. A wrong password raises ``PackageError``, as ``Document``,
        ``Document.open`` and ``Document.from_bytes`` do for a protected file. The document is written without a
        password by ``to_bytes``, which is always plain (``to_encrypted_bytes`` protects it); ``save`` writes the same
        password back, until ``remove_password()``.
        """

    @staticmethod
    def from_encrypted_bytes(data: bytes, password: str) -> Document:
        """Opens a password-protected document from the bytes of a file. ``save`` writes the same password back, as for
        ``open_encrypted``.
        """
    @staticmethod
    def from_html(html: str, *, images: _Sequence[tuple[str, bytes, str]] = ...) -> tuple[Document, tuple[HtmlDiagnostic, ...]]:
        """Static method: builds a new document from an HTML string and returns ``(document, diagnostics)``, each
        ``HtmlDiagnostic`` (``location``, ``message``) naming what was dropped or approximated, such as a script or an
        image not found. ``images`` is a list of ``(source, bytes, filename)`` the HTML may refer to, ``filename``
        choosing the media extension; nothing is read from disk. A picture takes the ``width`` and ``height`` of its
        attributes or inline ``style``, else its own size; one wider than the text column of the section is scaled
        down to it, keeping its aspect ratio, and none is scaled up.

        Links with a safe target and ``data:`` images are kept; a ``javascript:`` link loses its target and keeps
        its text, with a diagnostic. A space before or after a bold, italic, underlined or struck span stays outside
        the span, spaces on both sides of a span edge collapse into one (``a <s>b </s> c`` reads ``a b c``), and
        ``&nbsp;`` is kept. ``HtmlDiagnostic.property`` names the CSS property a diagnostic is about.
        """
    @staticmethod
    def open_html(path: _Path, *, images: _Sequence[tuple[str, bytes, str]] = ...) -> tuple[Document, tuple[HtmlDiagnostic, ...]]:
        """Read the UTF-8 HTML file at ``path`` (at most 64 MiB) and convert it to a new document; returns ``(document,
        diagnostics)`` where ``diagnostics`` is a tuple of ``HtmlDiagnostic`` (unsupported CSS properties and the
        like). ``images`` is a list of ``(source, bytes, filename)`` for ``<img src>`` values. ``FileNotFoundError``
        for a missing file, ``ValueError`` for input that is not UTF-8 or is too big. Static method.
        """
    @staticmethod
    def from_markdown(markdown: str, *, template: Document | _Path | None = None, images: _Sequence[tuple[str, bytes, str]] = ...) -> tuple[Document, tuple[HtmlDiagnostic, ...]]:
        """Static method: builds a new document from CommonMark text (with GitHub tables and strikethrough) and returns
        ``(document, diagnostics)``. ``template`` is a ``Document`` or a path whose styles, numbering, headers and
        footers the new document takes, its own content is not kept; ``images`` is a list of ``(source, bytes,
        filename)`` the text may refer to, ``filename`` choosing the media extension, nothing is read from disk. A
        picture wider than the text column of the section is scaled down to it, keeping its aspect ratio; none is
        scaled up.

        Headings take ``Heading 1`` to ``Heading 6``, block quotes ``Quote``, code ``HTMLPreformatted``, lists
        numbering, links hyperlinks, and a table gets a header row. In a diagnostic, ``location`` is a byte range of
        the Markdown text such as ``"bytes 0..23"``.
        """
    @staticmethod
    def open_markdown(path: _Path, *, template: Document | _Path | None = None, images: _Sequence[tuple[str, bytes, str]] = ...) -> tuple[Document, tuple[HtmlDiagnostic, ...]]:
        """Read the UTF-8 Markdown file at ``path`` (at most 64 MiB) and convert it to a new document; returns
        ``(document, diagnostics)`` where ``diagnostics`` is a tuple of ``HtmlDiagnostic``. ``template`` (a
        ``Document`` or a path) supplies the styles, numbering, headers and footers of the result; ``images`` is a
        list of ``(source, bytes, filename)``, and an image not listed is dropped with its alternate text kept and a
        diagnostic. ``FileNotFoundError`` for a missing file. Static method.
        """
    def insert_html(self, html: str, *, after: Paragraph, images: _Sequence[tuple[str, bytes, str]] = ...) -> tuple[HtmlDiagnostic, ...]:
        """Parse ``html`` and insert the resulting blocks right after the body paragraph ``after``
        (``doc.paragraphs[-1]`` for the end); it returns a tuple of ``HtmlDiagnostic`` for what the importer dropped
        or did not understand (empty when nothing was). ``images`` is a list of ``(source, bytes, filename)`` that
        ``<img src>`` values are matched against; a picture wider than the room it is in (the text column of the
        section, or the table cell: its own width, else the grid columns it spans, else its share of the table's
        width or of the text column; less the paragraph's indents) is scaled down to it, keeping its aspect ratio, and
        one taller than the text height too; none is scaled up. ``ValueError`` when ``after`` is not a live paragraph of this
        document; under a tracked changes session the inserted content is a tracked insertion.
        """
    def save(self, path: _Path | _BinaryIO, *, overwrite_source: bool = False) -> None:
        """Save to ``path``, a filesystem path or a binary stream (a ``BytesIO``, ``open(f, "wb")``). A document opened
        from a file refuses to replace that file unless ``overwrite_source`` is true, unlike python-docx. Even then it
        raises ``PackageError``, writing nothing, if that file holds other bytes than the document was opened from
        (someone else saved it since): open it again and redo the edits. A document opened with a password
        (``open_encrypted``) is saved with the same password; ``remove_password()`` first writes a plain file, and a
        stream cannot take a protected file (use ``to_encrypted_bytes``). A signed document that was edited keeps
        its signatures marked invalid, and ``verify_signatures`` reports them invalid.

        The refusal holds however the path is spelled or linked. A path ending ``.docx``, ``.docm``, ``.dotx`` or
        ``.dotm`` writes that package class (a template saved as ``.docx`` becomes a document); any other extension
        keeps the class the document has. A document with a VBA project refuses a macro-free extension. A ``.pdf``
        path raises ``ValueError``: use ``to_pdf``. The file is replaced atomically and keeps its mode.
        """

    @property
    def is_password_protected(self) -> bool:
        """Whether ``save`` writes the file protected by a password: true for a file opened with a password
        (``open_encrypted``, ``from_encrypted_bytes``) or after ``save_encrypted``, until ``remove_password()``.
        """

    def remove_password(self) -> None:
        """Makes the next ``save`` write a plain file: a document opened with a password is otherwise saved with the same
        password. ``save_encrypted`` is unchanged, and makes its password the one later saves keep.
        """

    def save_encrypted(self, path: _Path, password: str, *, overwrite_source: bool = False) -> None:
        """Save to ``path`` protected by ``password``, refusing the file the document was opened from as ``save`` does
        (``overwrite_source=True`` replaces it). Later ``save`` calls keep this password.
        """

    def to_encrypted_bytes(self, password: str) -> bytes:
        """The bytes of the document protected by ``password``."""
    def to_bytes(self) -> bytes:
        """Serializes the document to the bytes of a ``.docx`` file, always plain, also for a document opened with a
        password (``to_encrypted_bytes`` protects it); the document stays open and unchanged.
        """
    def image_data(self, relationship_id: str) -> bytes | None:
        """Returns the bytes of the image stored under the relationship id ``relationship_id``
        (``Picture.relationship_id``), or ``None`` when there is no such image.
        """
    def replace_image(self, relationship_id: str, data: bytes) -> None:
        """Replace the bytes of the image that relationship id ``relationship_id`` (``Picture.relationship_id``) names in
        the main document, with the PNG, JPEG or other image in ``data``; the picture keeps its size on the page.
        ``DocxError`` when the id names no image of the document, when ``data`` is not a supported image, or under a
        tracked changes session.
        """
    def replace_image_for_story(
        self, story: Story, relationship_id: str, data: bytes
    ) -> None:
        """Like ``replace_image`` for an image used in ``story`` (a ``Story``, such as a header, a footer or a note),
        whose relationship ids are its own. ``DocxError`` when the story has no such relationship, when ``data`` is
        not a supported image, or under a tracked changes session.
        """
    def add_heading_hyperlink(self, paragraph: Paragraph, heading: Paragraph, text: str, *, tooltip: str | None = None) -> Run:
        """Appends to ``paragraph`` a link, shown as ``text``, that jumps to the outline heading paragraph ``heading``,
        and returns the new ``Run``. ``heading`` gets a ``Heading_N`` bookmark when it has none, and ``tooltip`` is
        written but not read back; raises ``DocxError`` when ``heading`` is not an outline heading, ``ValueError`` for
        paragraphs of another document, and ``DocxError`` under ``track_changes``, where it is not recorded yet. The
        ``paragraph`` handle stays valid.
        """
    def pictures(self) -> tuple[Picture, ...]:
        """A method, not a property: returns a tuple of ``Picture`` snapshots, one per drawing of an image in the stories
        of the document (the body, headers and footers among them). ``Picture.media_part_name`` tells when two
        drawings share one image.
        """
    def set_picture_size(self, picture: Picture, width: int, height: int) -> None:
        """Resizes that one ``Picture`` to ``width`` by ``height``, plain ints in EMU or ``Length`` values; zero or
        negative sizes raise ``DocxError``. The picture handle is retired by the edit, so re-fetch with ``pictures()``
        before another call, and no tracked revision is written.
        """
    def set_picture_sizes_for_relationship(self, relationship_id: str, width: int, height: int) -> int:
        """Resizes every picture that shows the image relationship ``relationship_id`` (``Picture.relationship_id``) to
        ``width`` by ``height`` (plain ints in EMU or ``Length`` values) and returns how many pictures changed. An
        unknown relationship id raises ``DocxError``, as does a call under ``track_changes``.
        """
    def split_run(
        self, body_index: int | Paragraph, run_index: int, character_offset: int
    ) -> int:
        """Splits the run ``run_index`` of the body paragraph ``body_index`` (a direct body index as an ``int``, or a
        ``Paragraph`` handle) after ``character_offset`` characters, so the formatting of the two halves can differ,
        and returns the index of the run that starts at the split. An offset at either edge of the run splits nothing;
        an offset past the end, a run index or a body index out of range raises ``DocxError``.
        """
    def isolate_span(self, span: TextSpan) -> tuple[int, int]:
        """Split runs so that ``span``, from ``Paragraph.find_text``, covers whole runs, and return the indexes ``(first,
        last)`` of those runs, the last excluded, as ``Paragraph.runs`` counts them. The text does not change, and a
        tab, a break or another text-free item right before or right after the span stays out of those runs, so
        formatting them or setting their text leaves it alone. A paragraph of the body, a table cell, a header, a
        footer, a note or a comment is accepted. In a paragraph of the body itself, the handles of other paragraphs
        and the paragraph's own handle stay bound, and the paragraph's runs are new. Elsewhere a change stales the
        document's earlier handles, the paragraphs of other spans included: find the next span after.
        """
    def to_pdf_with_diagnostics(
        self,
        *,
        fonts: _Sequence[tuple[str, bytes]] | None = None,
        font_dir: _Path | None = None,
        font_dirs: _Sequence[_Path] | None = None,
        system_fonts: bool = False,
        bundled_fonts_only: bool = False,
        revision_view: _RevisionView = "accepted",
        revision_style: _RevisionStyle = "plain",
        comments: str = "none",
        fillable_forms: bool = False,
    ) -> tuple[bytes, tuple[str, ...]]:
        """Renders the document to PDF as ``to_pdf`` does and returns ``(pdf_bytes, diagnostics)``, where ``diagnostics``
        is a tuple of strings such as the font substitutions made (for example ``"Font 'Calibri' substituted: selected
        'Carlito' from the bundled tier"``). ``revision_view`` is ``"accepted"`` (default) or ``"tracked"``,
        ``revision_style`` ``"plain"`` or ``"legal"`` (only with ``"tracked"``), and ``fillable_forms`` (only with
        ``"accepted"``) writes form fields as fillable. ``comments`` is ``"none"`` (default) or ``"margin"``, as for
        ``to_pdf``.
        """
    def to_pdf(
        self,
        *,
        fonts: _Sequence[tuple[str, bytes]] | None = None,
        font_dir: _Path | None = None,
        font_dirs: _Sequence[_Path] | None = None,
        system_fonts: bool = False,
        bundled_fonts_only: bool = False,
        revision_view: _RevisionView = "accepted",
        revision_style: _RevisionStyle = "plain",
        comments: str = "none",
        fillable_forms: bool = False,
    ) -> bytes:
        """Render PDF with ordered caller fonts first, then the embedded and bundled fonts. By default a system font
        draws only the characters those fonts cannot, such as most Chinese, Japanese and Korean text, and
        to_pdf_with_diagnostics names it. bundled_fonts_only=True never takes a system font: the same output on every
        machine, with such text drawn as empty boxes. system_fonts=True resolves font families in the system fonts
        first. The two switches exclude each other (ValueError).

        Directory faces load in sequence order and explicit fonts win last. Singular font_dir and ordered font_dirs
        are mutually exclusive. Missing directories fail, malformed supported font files fail, and empty valid inputs
        retain ordinary fallback. Tracked rendering accepts revision_style="legal" for blue double-underlined
        insertions, red struck deletions and green moves. Plain is the default. Unknown values or legal styling with
        accepted view raise ValueError.

        fillable_forms=True exports the content controls and legacy form fields of the body, its text boxes, the
        headers and footers and the notes as fillable PDF form fields: text, check boxes, lists and dates with their
        values. A control tagged "signature" or "signature:<name>" becomes an empty signature field. It needs the
        accepted view, and raises ValueError with revision_view="tracked".

        revision_view="tracked" draws deletions struck through, insertions underlined and a change bar. A link to a
        bookmark (a table of contents entry, ``add_internal_hyperlink``) goes to the bookmark's paragraph, and links
        are tagged for screen readers. Pictures in PNG (interlaced too) and JPEG are drawn. A chart number format
        oxoffice cannot apply draws its labels as General, with a diagnostic, and Wingdings 2 bullets are mapped to
        Unicode. Every render has a ``..._with_diagnostics`` twin that returns ``(result, diagnostics)``.

        comments="margin" prints the comments of the body in a pane on the right of each page, as Word prints its
        markup; the page shrinks to leave room on the same paper. The default is "none". It excludes fillable_forms
        (ValueError), as does any other value than "none" or "margin".
        """
    def to_pdfa_deterministic(
        self,
        profile: _Literal["pdfa-2b", "pdfa-3b"] = "pdfa-2b",
        *,
        fillable_forms: bool = False,
    ) -> bytes:
        """Renders the document to a byte-for-byte reproducible PDF/A and returns its bytes; ``profile`` is ``"pdfa-2b"``
        (default) or ``"pdfa-3b"``, anything else raises ``ValueError``, and ``fillable_forms=True`` writes form
        fields as fillable. It takes no font or revision options (bundled fonts, accepted view).
        """
    def render_page_to_png_with_diagnostics(self, page_index: int, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False, revision_view: _RevisionView = "accepted", revision_style: _RevisionStyle = "plain", comments: str = "none") -> tuple[bytes | None, tuple[str, ...]]:
        """Like ``render_page_to_png``, returning ``(png, diagnostics)``: the PNG ``bytes`` (``None`` for a page that
        does not exist) and a tuple of ``str`` messages about the render, such as a font that was substituted.
        ``comments="margin"`` prints the comments in a pane on the right of each page, as for ``to_pdf``.
        """
    def render_page_to_png(self, page_index: int, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False, revision_view: _RevisionView = "accepted", revision_style: _RevisionStyle = "plain", comments: str = "none") -> bytes | None:
        """Render the page at the zero-based ``page_index`` to PNG at ``dpi`` (default 150) and return the ``bytes``, or
        ``None`` when the document has no such page. ``revision_view`` is ``"accepted"`` (default) or ``"tracked"``,
        ``revision_style`` ``"plain"`` or ``"legal"`` (tracked view only); the font arguments and ``comments`` are those of ``to_pdf``.
        """
    def render_page_to_svg(self, page_index: int, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False) -> SvgRenderResult | None:
        """Render the page at the zero-based ``page_index`` to SVG and return a ``SvgRenderResult`` (``svg``, the markup
        as a ``str``, and ``diagnostics``, a tuple of ``SvgDiagnostic``), or ``None`` when the document has no such
        page. The font arguments are those of ``to_pdf``.
        """
    def render_all_pages_with_diagnostics(self, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False, revision_view: _RevisionView = "accepted", revision_style: _RevisionStyle = "plain", comments: str = "none") -> tuple[list[bytes], tuple[str, ...]]:
        """Like ``render_all_pages``, returning ``(pages, diagnostics)``: the list of PNG ``bytes`` and a tuple of
        ``str`` messages about the render, such as a font that was substituted. ``comments="margin"`` prints the
        comments in a pane on the right of each page, as for ``to_pdf``.
        """
    def render_all_pages(self, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False, revision_view: _RevisionView = "accepted", revision_style: _RevisionStyle = "plain", comments: str = "none") -> list[bytes]:
        """Render every page to PNG at ``dpi`` (default 150) and return a list of ``bytes``, one per page in order. The
        font arguments are those of ``to_pdf`` (``system_fonts`` and ``bundled_fonts_only`` exclude each other,
        ``ValueError``); ``revision_view`` is ``"accepted"`` (default) or ``"tracked"``, and ``revision_style`` is
        ``"plain"`` (default) or ``"legal"``, which needs the tracked view (``ValueError`` otherwise). ``comments="margin"`` prints the comments in a pane on
        the right of each page, as for ``to_pdf``.
        """
    def render_pages_with_diagnostics(
        self,
        *,
        dpi: float = 150.0,
        format: str = "png",
        quality: int = 90,
        transparent: bool = False,
        pages: list[int] | None = None,
        fonts: _Sequence[tuple[str, bytes]] | None = None,
        font_dir: _Path | None = None,
        font_dirs: _Sequence[_Path] | None = None,
        system_fonts: bool = False,
        bundled_fonts_only: bool = False,
        revision_view: _RevisionView = "accepted",
        revision_style: _RevisionStyle = "plain",
        comments: str = "none",
    ) -> tuple[list[bytes] | bytes, tuple[str, ...]]:
        """Like ``render_pages``, returning ``(images, diagnostics)``: the rendered pages (a list of ``bytes``, or one
        TIFF ``bytes``) and a tuple of ``str`` messages about the render, such as a font that was substituted.
        ``comments="margin"`` prints the comments in a pane on the right of each page, as for ``to_pdf``.
        """
    def render_pages(
        self,
        *,
        dpi: float = 150.0,
        format: str = "png",
        quality: int = 90,
        transparent: bool = False,
        pages: list[int] | None = None,
        fonts: _Sequence[tuple[str, bytes]] | None = None,
        font_dir: _Path | None = None,
        font_dirs: _Sequence[_Path] | None = None,
        system_fonts: bool = False,
        bundled_fonts_only: bool = False,
        revision_view: _RevisionView = "accepted",
        revision_style: _RevisionStyle = "plain",
        comments: str = "none",
    ) -> list[bytes] | bytes:
        """Render pages to images and return them: for ``format`` ``"png"`` (default) or ``"jpeg"`` a list of ``bytes``,
        one per page, for ``"tiff"`` a single ``bytes`` holding one multi-page TIFF. ``pages`` is a list of distinct
        zero-based page indices, rendered in the order given (all pages when None). ``dpi`` defaults to 150,
        ``quality`` (JPEG) to 90, and ``transparent=True`` leaves a PNG background transparent. ``LayoutError`` for a
        page out of range, a repeated page or an empty list, ``DocxError`` for another ``format``; ``revision_view``
        and ``revision_style`` as for ``render_page_to_png``; ``comments="margin"`` prints the comments in a pane on
        the right of each page, as for ``to_pdf``.
        """
    def compare(
        self,
        edited: Document,
        author: str,
        timestamp: str,
        *,
        granularity: _Literal["run", "word", "character"] = "run",
        ignore_formatting: bool = False,
        ignore_whitespace: bool = False,
        ignore_fields: bool = False,
        ignore_comments: bool = False,
        accept_existing: bool = False,
        ignored_stories: _Sequence[
            _Literal["body", "header", "footer", "comment", "text_box", "footnote", "endnote"]
        ] | None = None,
    ) -> tuple[ComparisonDiagnostic, ...]:
        """Record how ``edited`` differs from this document as tracked changes.

        ``granularity`` selects the unit of a text change. The default ``"run"`` replaces a changed run whole, while
        ``"word"`` and ``"character"`` mark only the changed words or characters (``"word"`` writes one deletion then
        one insertion for each changed stretch). A paragraph deleted and inserted whole carries its simple fields in
        Word's complex form and its links as ``HYPERLINK`` fields. ``ignored_stories`` takes
        ``Story.kind`` names. The ignore options and ``ignored_stories`` are left-biased: an ignored difference or
        story keeps this document's content. With ``ignore_comments=True`` the result keeps this document's comments
        and anchors, and the comments of ``edited`` are not carried over. An unknown option value raises
        ``DocxError``.

        This document may already hold tracked changes, such as the redline of an earlier comparison. A paragraph,
        table or content control that holds one is kept byte for byte when ``edited`` holds it unchanged, and the new
        revisions take ids that no compared story of either document uses. Any other change to such a paragraph, table
        or content control raises ``DocxError`` with its location, and the document is left unchanged. Section
        properties holding revisions must also stay unchanged in both inputs. Changing them raises ``DocxError``.
        The error names ``accept_existing=True``: Word's "compare as if tracked changes were accepted". With it, each
        of this document and ``edited`` that holds tracked changes is compared in its accepted view, so the redline
        holds only the new revisions, and the result says it with one ``ComparisonDiagnostic`` per such document
        (location ``original`` or ``edited``: ``accepted N existing tracked revisions of the original before
        comparing``, plus ``; N comments of the deleted text dropped`` when accepting a deletion removed comments). Neither input is changed by the acceptance, and a refused comparison leaves this document as it
        was. Without tracked changes in either, it does nothing.

        Bookmark ids, which Word renumbers on every save, and the ``_Toc`` names a rebuilt table of contents gives its
        heading bookmarks are no change: a body bookmark both documents hold keeps this document's id, a heading
        paired with one of this document's takes its ``_Toc`` name, a new heading takes a fresh one where this
        document uses its own, and the links and page references of ``edited`` follow them. Footnote and endnote ids,
        which Word also renumbers, take this document's, the notes of each kind paired in reference order. A footnote
        or an endnote added or removed is inserted or deleted whole with its reference, and one whose reference moved
        is deleted with its old reference and inserted again, under a new id, with the new one, as Word shows it.
        Comment ids, which Word renumbers too, follow the same rule: a comment of the edited document written as one of
        the original, apart from its id (same attributes, same content as written), is that comment and takes its id; a
        changed author, date or paragraph id makes it another comment, which keeps its own id unless the original uses
        it.

        No tracked change records a bookmark: a paragraph whose bookmarks differ is deleted and inserted whole, the
        insertion first, and a bookmark both documents hold is written once, outside the revision marks, its start in
        the insertion and its end in the deletion, as Word resolves them. Accepting leaves such an end just after the
        inserted paragraph, and rejecting such a start at the restored paragraph's start, over the same text. Such a
        paragraph is still refused when a bookmark both documents hold starts or ends inside its text, or sits under
        another id or inside a hyperlink or control, or when it holds a complex field or a comment range both
        documents hold. A bookmark start or end between two paragraphs, as Google Docs writes the start of each
        heading's bookmark, goes into the deleted or inserted paragraph beside it, in a revision of its own; with no
        such paragraph it is refused. One both documents hold, after paragraphs added or removed with no paragraph
        before them, goes at the start of the paragraph after it.
        """
    @property
    def comments(self) -> tuple[Comment, ...]:
        """Every comment of the document as a tuple of ``Comment``, replies included (``parent_id`` names the comment
        replied to), in a property that returns a new snapshot each time. A ``date`` is ``None`` for an undated
        comment.
        """
    @property
    def fields(self) -> tuple[Field, ...]:
        """Every field of the document as a tuple of ``Field``, in document order, in a property that returns a new
        snapshot each time: the fields of the body, headers, footers, notes, comments and text boxes, nested fields
        included, each with the paragraph that holds it (``Field.anchor.start.item``). It reads the whole document, so
        call it once and keep the result.
        """
    @property
    def sections(self) -> tuple[Section, ...]:
        """The sections of the document as a tuple of ``Section`` snapshots, in order, the last one being the section
        that ends the body (``is_final``). Lengths in a snapshot are plain EMU ints, ``None`` when the section sets
        none. A snapshot is read only: edit a section through ``section(i)`` or ``update_section``.
        """
    def update_section(
        self,
        index: int,
        *,
        orientation: _Literal["portrait", "landscape"] | None = None,
        page_width: _shared.Length | int | None = None,
        page_height: _shared.Length | int | None = None,
        margin_top: _shared.Length | int | None = None,
        margin_right: _shared.Length | int | None = None,
        margin_bottom: _shared.Length | int | None = None,
        margin_left: _shared.Length | int | None = None,
        gutter: _shared.Length | int | None = None,
        column_count: int | None = None,
        column_spacing: _shared.Length | int | None = None,
        page_number_start: int | None = None,
        header_distance: _shared.Length | int | None = None,
        footer_distance: _shared.Length | int | None = None,
        different_first_page: bool | None = None,
        break_type: _Literal[
            "nextPage", "continuous", "evenPage", "oddPage", "nextColumn"
        ] | None = None,
    ) -> Section:
        """Changes the page setup of section ``index`` (zero-based) and returns the updated ``Section`` snapshot; only
        the arguments given change. Lengths (``page_width``, ``page_height``, the margins, ``gutter``,
        ``column_spacing``, ``header_distance``, ``footer_distance``) are ``Length`` values or plain ints in EMU,
        stored in twips. A bare int is EMU: for every length but ``column_spacing`` one below 0.05 inch (45720) and not 0
        raises ``ValueError``, as it is nearly always twips (``1440``); pass ``Twips(1440)`` or ``Inches(1)``. For
        ``column_spacing`` a bare int that rounds to zero twips raises it. ``orientation`` is
        ``"portrait"`` or ``"landscape"`` (a change swaps the page size), ``break_type`` ``"nextPage"``,
        ``"continuous"``, ``"evenPage"``, ``"oddPage"`` or ``"nextColumn"``; an index out of range raises
        ``IndexError``, and under ``track_changes`` the edit is written as a section-properties revision.
        """
    def insert_section(self, index: int) -> None:
        """Insert a section break at section index ``index`` (``0`` to ``len(doc.sections)``, the last position appends
        one after the final section); it is carried by an empty paragraph, and the new section copies the page size,
        margins and columns of the previous one. ``IndexError`` when ``index`` is greater than the number of sections;
        ``DocxError`` under a tracked changes session.
        """
    def remove_section(self, index: int) -> None:
        """Remove the section break at section index ``index`` (zero-based); the paragraphs stay and join the
        neighbouring section. ``IndexError`` when ``index`` is out of range; ``DocxError`` for the only section of a
        document or under a tracked changes session.
        """
    @property
    def styles(self) -> tuple[Style, ...]:
        """The styles of the document as a tuple of ``Style`` snapshots in file order (``name``, ``style_id``,
        ``style_type``, ``is_default``, ``based_on``, ...). Looking one up by name raises ``NotImplementedError``: use
        ``set_style`` to change one.
        """
    def add_style(
        self,
        name: str,
        style_type: _Literal["paragraph", "character", "table"] = "paragraph",
        *,
        style_id: str | None = None,
        based_on: str | None = None,
        next_style: str | None = None,
        font_name: str | None = None,
        font_size: int | None = None,
        bold: bool | None = None,
        italic: bool | None = None,
        color: _shared.RGBColor | tuple[int, int, int] | str | None = None,
        space_before: int | None = None,
        space_after: int | None = None,
        left_indent: int | None = None,
        right_indent: int | None = None,
        first_line_indent: int | None = None,
        alignment: _text.WD_ALIGN_PARAGRAPH | None = None,
        line_spacing: _shared.Length | float | None = None,
        underline: bool | _text.WD_UNDERLINE | None = None,
        keep_with_next: bool | None = None,
        keep_together: bool | None = None,
        page_break_before: bool | None = None,
        borders: _Mapping[str, tuple[_BorderStyle, int, _shared.RGBColor | str]] | None = None,
        shading: _shared.RGBColor | str | None = None,
        tab_stops: _Sequence[tuple[_shared.Length | int, _text.WD_TAB_ALIGNMENT, _text.WD_TAB_LEADER | None]] | None = None,
    ) -> Style:
        """Create a style as python-docx's ``styles.add_style`` does.

        Unless ``style_id`` is given, the ID keeps the ASCII letters, digits and hyphens of the name, as Word derives
        one, or is ``a``, ``a0`` and so on when none is left. ``based_on`` and ``next_style`` take an ID or a name.
        Lengths and the font size are EMU. A Length line_spacing writes an exact pitch, and an int or float writes a
        line multiple with the auto rule. Raises ``KeyError`` when a base or next style names no style, ``TypeError``
        for a bool or another line_spacing type, and ``ValueError`` for a duplicate ID or name or any other invalid
        argument.

        ``borders`` maps an edge (``top``, ``bottom``, ``left``, ``right``, ``between`` or ``bar``) to ``(style, size,
        color)``: a border style name (``none``, ``single``, ``thick``, ``double``, ``dotted``, ``dashed``,
        ``dotDash`` or ``wave``), the width in eighths of a point, and an ``RGBColor``. ``tab_stops`` is a list of
        ``(position, alignment, leader)``: a length, a ``WD_TAB_ALIGNMENT`` member and a ``WD_TAB_LEADER`` member or
        ``None``. The paragraph keywords (spacing, indents, alignment, line spacing, keep and page-break flags, borders,
        shading, tab stops) raise ``ValueError`` on a character style.
        """
    def set_style(
        self,
        style: str,
        *,
        based_on: str | None = None,
        next_style: str | None = None,
        font_name: str | None = None,
        font_size: int | None = None,
        bold: bool | None = None,
        italic: bool | None = None,
        color: _shared.RGBColor | tuple[int, int, int] | str | None = None,
        space_before: int | None = None,
        space_after: int | None = None,
        left_indent: int | None = None,
        right_indent: int | None = None,
        first_line_indent: int | None = None,
        alignment: _text.WD_ALIGN_PARAGRAPH | None = None,
        line_spacing: _shared.Length | float | None = ...,
        underline: bool | _text.WD_UNDERLINE | None = None,
        keep_with_next: bool | None = None,
        keep_together: bool | None = None,
        page_break_before: bool | None = None,
        borders: _Mapping[str, tuple[_BorderStyle, int, _shared.RGBColor | str]] | None = None,
        shading: _shared.RGBColor | str | None = None,
        tab_stops: _Sequence[tuple[_shared.Length | int, _text.WD_TAB_ALIGNMENT, _text.WD_TAB_LEADER | None]] | None = None,
    ) -> Style:
        """Update the supplied formatting on a style selected by ID or name.

        Unspecified properties keep their existing values. None for line_spacing clears the line and its rule.
        Omitting line_spacing keeps both. Lengths and font size are EMU. A Length line_spacing writes an exact pitch,
        and an int or float writes a line multiple with the auto rule. Invalid style references, invalid values or
        graph changes leave the document unchanged.

        ``borders`` and ``tab_stops`` take the forms of ``add_style``. ``borders`` sets the edges it names and leaves
        the others; an empty mapping removes all of them. ``tab_stops`` replaces the whole set; an empty list removes
        it. ``KeyError`` when the style does not exist. ``font_name`` clears the theme font attributes it replaces,
        and ``color`` the theme colour attributes.
        """
    def remove_style(self, style: str) -> bool:
        """Remove the style ``style`` (a name or an id) and return ``True``; ``False`` when no such style is defined.
        ``DocxError`` when another style is based on it or document content still uses it, so change those first.
        """
    def set_default_style(self, style: str) -> None:
        """Makes the paragraph, character or table style ``style`` (name or id) the default of its type, the one Word
        applies when none is named; the style that was the default loses that flag. An unknown style raises
        ``KeyError``.
        """
    @property
    def default_paragraph_format(self) -> DefaultParagraphFormat:
        """The paragraph spacing every paragraph inherits unless its style or itself sets one, as a
        ``DefaultParagraphFormat`` snapshot (``space_before``, ``space_after``, ``line_spacing``, each ``None`` when
        unset). A new document has 8 pt after and 1.08 lines.
        """
    def set_default_paragraph_format(
        self,
        *,
        space_before: _shared.Length | int | None = ...,
        space_after: _shared.Length | int | None = ...,
        line_spacing: _shared.Length | float | None = ...,
    ) -> None:
        """Set document default paragraph spacing.

        An omitted keyword keeps its stored value. None clears only that keyword. A Length or a bare integer EMU
        writes that spacing; a bare integer that would round to zero twips is refused. A Length line_spacing writes an
        exact rule, and a float or int line_spacing writes a line multiple with the auto rule, as set_style does, so
        the value default_paragraph_format reads writes back unchanged. A float for space_before or space_after, a
        bool, or any other type is refused and the document stays unchanged. The ``DefaultParagraphFormat`` read
        before is a snapshot: read it again after setting. No handle is retired.
        """
    def part_names(self) -> tuple[str, ...]:
        """A method, not a property: returns the names of every part the package would write now, as a sorted tuple of
        ``str`` with a leading slash (``/[Content_Types].xml``, ``/_rels/.rels`` and the other ``.rels`` parts
        included).
        """
    def part_xml(self, name: str) -> str:
        """The XML of the package part ``name`` as a save would write it now, edits included, as a ``str``; the leading
        slash of ``name`` is optional (``"word/styles.xml"``). Read only. ``DocxError`` for a missing part or a binary
        one.
        """
    def add_numbering_definition(self, levels: _Sequence[ListLevel]) -> int:
        """Adds a list definition made of 1 to 9 ``ListLevel`` objects and returns its definition id (otherwise
        ``DocxError``). It is not a list yet: make an instance with ``add_numbering_instance`` and assign
        ``paragraph.numbering = (num_id, level)``. The ids it and ``add_numbering_instance`` return keep naming the
        same definition and instance after later edits and after a save.
        """
    def add_numbering_instance(self, definition_id: int, *, start: int | None = None, level: int = 0) -> int:
        """Makes a list instance of the definition ``definition_id`` and returns its ``num_id``, the first half of
        ``paragraph.numbering``. ``start`` writes a start override for ``level``; a nonzero ``level`` requires
        ``start`` (``ValueError``), and ``level`` must be 0 to 8. An unknown definition raises ``DocxError``.
        """
    def add_bullet_list_item(self, text: str, level: int = 0) -> Paragraph:
        """Appends a bullet list item with ``text`` at the end of the body at list level ``level`` (0 to 8, else
        ``ValueError``) and returns the new ``Paragraph``. All bullet items share one list, and the paragraph keeps no
        style. Under ``track_changes`` the item is written as an insertion.
        """
    def add_numbered_list_item(self, text: str, level: int = 0, *, restart: bool = False) -> Paragraph:
        """Appends a numbered list item with ``text`` at the end of the body at list level ``level`` (0 to 8, else
        ``ValueError``) and returns the new ``Paragraph``. Successive items continue the same list; ``restart=True``
        gives the item a numbering instance of its own, so it counts from 1 again, and every earlier handle is
        retired; the items added after it continue that restarted list. Under ``track_changes`` the item is written
        as an insertion.
        """
    def restart_numbering(self, paragraph: Paragraph, *, start: int = 1) -> int:
        """Moves ``paragraph`` and the rest of its list (the later items at its level or deeper, up to the next item
        above it) to a new numbering instance that counts from ``start`` (default 1), and returns the new ``num_id``.
        A paragraph numbered through its style (``List Number``, a numbered heading) gets its own numbering and keeps
        its style. ``paragraph`` must be a direct body paragraph that shows a number: a paragraph with none raises
        ``DocxError``, a ``start`` that is not an ``int`` (or is a ``bool``) raises ``TypeError``, and under
        ``track_changes`` the call raises ``DocxError``.
        """
    def remove_footnote(self, id: int) -> None:
        """Remove the footnote with id ``id`` (``FootnoteEndnote.id``, still valid after later edits) and its reference
        mark in the text. ``DocxError`` when no footnote has that id or under a tracked changes session, ``TypeError`` when
        ``id`` is not an int.
        """
    def remove_endnote(self, id: int) -> None:
        """Remove the endnote with id ``id`` (``FootnoteEndnote.id``, still valid after later edits) and its reference
        mark in the text. ``DocxError`` when no endnote has that id or under a tracked changes session, ``TypeError`` when
        ``id`` is not an int.
        """
    @property
    def charts(self) -> tuple[Chart, ...]:
        """The charts of the body as a tuple of ``Chart`` (``chart_type``, ``categories``, ``series``), a property that
        returns read-only snapshots, empty when there are none.
        """
    def link_style_to_numbering(self, style: str, num_id: int, level: int) -> None:
        """Attach a list to a paragraph style: paragraphs of ``style`` (a name or id) then number as level ``level``
        (zero-based) of the numbering instance ``num_id`` (from ``add_numbering_instance``). ``KeyError`` for an
        unknown style, ``ValueError`` for a character or table style, ``DocxError`` when ``num_id`` does not exist or
        has no such level.
        """
    @property
    def stories(self) -> tuple[Story, ...]:
        """Every story of the document as a tuple of ``Story`` (``kind``, ``part_name``, ``owner_index``): the body, each
        table cell, text box, header, footer, footnote, endnote and comment. A ``Story`` goes with ``ContentLocation``
        to address blocks.
        """
    @property
    def story_items(self) -> tuple[StoryItem, ...]:
        """The direct items of every story as a tuple of ``StoryItem`` snapshots (``kind`` such as ``"paragraph"``,
        ``"table"``, ``"content_control"`` or ``"preserved_node"``, ``story``, ``index_path``, ``direct_body_index``
        (``None`` outside the body), ``text`` (``None`` for items with no text), ``xml``). They are what
        ``set_story_text`` takes and go stale after an edit.
        """
    @property
    def story_paragraphs(self) -> tuple[StoryParagraph, ...]:
        """Every paragraph of every story, including header, footer, note and table-cell paragraphs, as a tuple of
        ``StoryParagraph`` (``kind``, ``story``, ``part_name``, ``index_path``, ``style`` (the style id or ``None``),
        ``style_name``, ``text`` in the accepted view).
        """
    def count_text(self, text: str) -> dict[str, int]:
        """Counts the occurrences of ``text`` without overlaps, matching case, and not across a paragraph end, and
        returns a dict keyed by story kind (``{"body": 3}``); a story kind with no match is absent. The text is
        searched in the text a reader sees, where a body paragraph whose mark is deleted joins the next one, as
        replacing reads it, and an empty ``text`` raises ``ValueError``.

        The comments' own text is counted under ``"comment"``, but ``try_replace_text`` does not change it.
        """
    @property
    def header_footer_variants(self) -> tuple[HeaderFooterVariant, ...]:
        """Returns a tuple of ``HeaderFooterVariant``, six per section in order (header then footer, each ``"default"``,
        ``"first"``, ``"even"``), a property. Each has ``section_index``, ``kind``, ``variant``, ``story`` (``None``
        when the section has no such story), ``inherited`` and ``source_section``, the section a story is inherited
        from.
        """
    def create_section_story(
        self,
        section_index: int,
        kind: _Literal["header", "footer"],
        variant: _Literal["default", "first", "even"],
    ) -> Story:
        """Returns the ``Story`` for the header or footer of section ``section_index`` (0-based; ``IndexError`` out of
        range), creating it when the section has none. ``kind`` is ``"header"`` or ``"footer"``, ``variant`` is
        ``"default"``, ``"first"`` or ``"even"`` (``ValueError`` otherwise). An existing story is returned with its
        content intact, and the call raises ``DocxError`` under ``track_changes``.
        """
    def link_section_story(
        self,
        section_index: int,
        kind: _Literal["header", "footer"],
        variant: _Literal["default", "first", "even"],
        story: Story,
    ) -> Story:
        """Make the header or footer of section ``section_index`` (zero-based) share an existing story: ``kind`` is
        ``"header"`` or ``"footer"``, ``variant`` is ``"default"``, ``"first"`` or ``"even"``, and ``story`` must be a
        story of that kind (for example one from ``create_section_story`` or ``doc.stories``). Returns the linked
        ``Story``. Both story handles passed in and every earlier ``Story`` are retired, so fetch ``doc.stories``
        again. ``IndexError`` for a section out of range, ``ValueError`` for an unknown ``kind`` or ``variant``,
        ``DocxError`` for a story of the wrong kind or under a tracked changes session.
        """
    def unlink_section_story(
        self,
        section_index: int,
        kind: _Literal["header", "footer"],
        variant: _Literal["default", "first", "even"],
    ) -> Story:
        """Gives section ``section_index`` its own copy of the header or footer it shows (``kind`` ``"header"`` or
        ``"footer"``, ``variant`` ``"default"``, ``"first"`` or ``"even"``), so editing it no longer changes the
        sections that share it, and returns the new ``Story``. It raises ``DocxError`` when the section shows no such
        story, ``ValueError`` for a bad ``kind`` or ``variant`` and ``IndexError`` for a section out of range; under
        ``track_changes`` it raises ``DocxError``.
        """
    @property
    def hyperlinks(self) -> tuple[Hyperlink, ...]:
        """Every hyperlink of every story as a tuple of ``Hyperlink`` (``text``, ``url``, ``anchor``, ``story``,
        ``relationship_id``, ``index_path``), a property; ``url`` is ``None`` for a link to a bookmark, whose name is
        in ``anchor``. After a link is removed or added, older entries of that story raise ``DocxError``, so fetch it
        again.
        """
    def insert_document(self, other: Document, *, at: int, policy: FragmentConflictPolicy | None = None) -> None:
        """Insert the whole body of ``other`` before body index ``at`` (``0`` is the start, ``len(doc.paragraphs) +
        len(doc.tables)`` the end of a plain body), with its styles, lists, pictures, links, notes and comments;
        ``other`` is not changed. ``policy`` (a ``FragmentConflictPolicy``) decides how styles and other dependencies
        that clash with the destination are reused or renamed. ``IndexError`` when ``at`` is past the end,
        ``TypeError`` for a bool; under a tracked changes session the inserted blocks are written as tracked
        insertions. Handles into the document are retired.

        Without ``policy`` the inserted text takes the target's formatting, as Word's Insert > Text from File does: a
        style the target defines under the same id and type keeps the target's definition, the document defaults of
        ``other`` are not written, and each inserted list is numbered on its own (it restarts at 1). With a ``policy``
        the named styles of ``other`` are kept: identical ones are reused, a different one comes in under a new id,
        and the default paragraph style and document defaults of ``other`` come in as ``NormalMerge1``. The headers,
        footers and page setup of ``other`` are not copied. To insert only some blocks of ``other``, build a
        ``DocumentFragment`` with ``DocumentFragment.from_range`` and use ``import_fragment``.
        """
    def import_fragment(self, destination: _Location, fragment: DocumentFragment, *, policy: FragmentConflictPolicy | None = None) -> None:
        """Inserts a ``DocumentFragment`` into the body: before the block at ``destination`` (a ``ContentLocation`` or a
        body paragraph or table), or at the end with ``ContentLocation.end(story)``. ``policy`` is a
        ``FragmentConflictPolicy``; by default identical styles are reused and a different one comes in under a new id
        such as ``Heading1Merge1``, and lists reuse an equivalent numbering. Text that names no style keeps the
        default font and size of the source document when the destination's differ. Under ``track_changes`` the
        content is written as insertions.
        """
    def validate_form(self, rules: _Sequence[FormFieldRule], *, date_names_fallback: str | None = None) -> tuple[FormValidationIssue, ...]:
        """Report the issues of the form's fields. With the fallback, a date control in another language is read as
        fill_form writes it: its shown date must be the one the fallback's names give.

        A form is the body content controls (by tag) and the legacy form fields of every story, checked against the
        ``FormFieldRule`` list passed each call: the file stores no rules. Nothing changes. Each
        ``FormValidationIssue`` (``target``, ``source_part``, ``ordinal``, ``message``) is an empty required field
        (``"required value is empty"``) or a value its control does not accept (``"current form value is invalid"``).
        The whole document is read on each call, so pass every rule in one call.
        """
    def fill_form(self, rules: _Sequence[FormFieldRule], assignments: _Sequence[FormFieldAssignment], *, date_names_fallback: str | None = None) -> tuple[int, ...]:
        """Write the assignments' values.

        Each ``FormFieldAssignment`` names a target that a rule names and a ``FormFieldValue``: ``text`` for a text
        field, a date control or a combo box or drop-down control (one of its items, by value or display text),
        ``checked`` for a check box, ``selected_index`` for a legacy drop-down. It returns, for each assignment, the
        number of fields reached. It does not check ``required``: run ``validate_form`` after. It is all or nothing:
        an unknown target, a target no rule names or a value of the wrong kind raises ``DocxError`` and changes
        nothing.
        """
    def reset_form(self, rules: _Sequence[FormFieldRule], *, date_names_fallback: str | None = None) -> tuple[int, ...]:
        """Write the rules' reset values.

        Each rule's ``FormResetValue`` is a ``value`` or, for content controls only, a ``placeholder`` text. It
        returns, for each rule, the number of fields reached, does not check ``required`` and is all or nothing.
        """
    def protect_form(self, rules: _Sequence[FormFieldRule], protection: DocumentProtection, *, date_names_fallback: str | None = None) -> None:
        """Protect the document for forms when validate_form reports no issue, read with the same fallback.

        ``protection`` must be a ``DocumentProtection`` of mode ``"forms"`` (``DocxError`` for another mode), and an
        invalid form is refused with nothing changed.
        """
    @property
    def document_protection(self) -> DocumentProtection | None:
        """The document's Restrict Editing settings as a ``DocumentProtection``, or ``None`` when it has none."""
    def set_document_protection(self, value: DocumentProtection) -> None:
        """Writes Word's Restrict Editing setting (``w:documentProtection``) from a ``DocumentProtection``, replacing the
        one in the file. It derives no password and writes no revision, also under ``track_changes``; read it back
        with ``document_protection``.
        """
    def remove_document_protection(self) -> DocumentProtection | None:
        """Remove the document protection (Word's Restrict Editing) and return the ``DocumentProtection`` that was set,
        or ``None`` when the document had none.
        """
    def add_story_permission_range(self, range: StoryRunRange, *, editor: str | None = None, group: str | None = None) -> int:
        """Marks ``range``, a ``StoryRunRange``, as editable by one ``editor`` (an account) or one ``group`` (such as
        ``"everyone"``) in a document under Restrict Editing, and returns the range id. Exactly one of ``editor`` and
        ``group`` is required (``DocxError`` otherwise), and the call retires the story item handles.
        """
    def bind_content_controls(self, values: dict[str, str], *, date_names_fallback: str | None = None, ignore_unknown: bool = False) -> int:
        """Set values by tag, then by alias. A key that is neither the tag nor the alias of any control raises
        ``KeyError`` naming the unknown keys, and nothing changes; ``ignore_unknown=True`` skips such keys, for one
        dictionary bound to several templates. For ``date_names_fallback`` see set_content_control_value_by_tag.
        """
    def legacy_form_fields(self) -> tuple[LegacyFormField, ...]:
        """A method, not a property: returns a tuple of the document's legacy form fields (Word's ``FORMTEXT``,
        ``FORMCHECKBOX`` and ``FORMDROPDOWN`` fields, in every story) as ``LegacyFormField`` (``name``, ``type``,
        ``value``, ``default_value``, ``choices``, ``source_part``, ``ordinal``...); empty when there are none. Use
        ``source_part`` and ``ordinal`` to address one in ``set_legacy_form_field_value``.
        """
    def insert_legacy_form_field(self, position: StoryRunPosition, definition: LegacyFormFieldDefinition) -> None:
        """Insert a legacy form field (Word's older ``FORMTEXT``, ``FORMCHECKBOX`` or ``FORMDROPDOWN`` field) built from
        ``definition`` (a ``LegacyFormFieldDefinition``) at ``position`` (a ``StoryRunPosition``): before run
        ``position.run_index`` of the story paragraph, or after the last run when it equals the run count; a larger
        index raises ``DocxError``. Story item handles are retired, so build a fresh ``StoryRunPosition`` for the next
        call; ``DocxError`` under a tracked changes session.
        """
    def bibliography_sources(self) -> tuple[BibliographySourceInfo, ...]:
        """Returns a tuple of ``BibliographySourceInfo``, one per source in the bibliography sources part, empty when
        there are none. ``supported`` is a ``BibliographySource`` for a source that can be edited whole and ``None``
        otherwise, and ``diagnostics`` says why.
        """
    def add_bibliography_source(self, source: BibliographySource) -> str:
        """Add a source and return its GUID: the one it holds, or one derived from its content when it holds none."""
    def replace_bibliography_source(self, source: BibliographySource) -> None:
        """Replace the source with the same tag, keeping its GUID: an empty ``guid`` is the one the source has."""
    def remove_bibliography_source(self, tag: str) -> None:
        """Remove the bibliography source whose tag is ``tag``. ``DocxError`` when the document has no source with that
        tag.
        """
    def bibliography_style(self) -> BibliographyStyleInfo | None:
        """Returns the ``BibliographyStyleInfo`` (``style_key``, ``style_path``, ``locale``, ``supported_style``) of the
        document's bibliography style, or ``None`` when none is set.
        """
    def set_bibliography_options(
        self,
        style: _BibliographyStyleName,
        *,
        locale: int | None = None,
        locale_filter: int | None = None,
        tags: _Sequence[str] = (),
    ) -> None:
        """Set the style, and the selectors of every bibliography in the document.

        ``style`` is one of the twelve names listed on ``BibliographyStyleInfo`` (``ValueError`` otherwise, naming
        them). ``locale`` and ``locale_filter`` are Windows locale ids (1033 is en-US).
        """
    def insert_citation(
        self, position: StoryRunPosition, sources: _Sequence[str | CitationSource], *, locale: int | None = None
    ) -> None:
        """Inserts a ``CITATION`` field at ``position``, a ``StoryRunPosition`` (the run boundary ``run_index`` of a
        paragraph item), for ``sources``, a list of tags or ``CitationSource`` objects. The tags are not checked
        against ``bibliography_sources``, an empty list raises ``DocxError``, and ``locale`` is a Windows LCID such as
        1033. It raises ``DocxError`` under ``track_changes``, where it is not recorded yet.
        """
    def insert_citation_after_text(
        self,
        text: str,
        sources: _Sequence[str | CitationSource],
        *,
        occurrence: int = 0,
        locale: int | None = None,
    ) -> None:
        """Cite right after the ``occurrence``-th match of ``text`` in the main story, found as ``add_comment_on_text``
        finds its anchor.
        """
    def insert_bibliography(
        self,
        destination: int | StoryItem | Story,
        style: _BibliographyStyleName,
        *,
        locale: int | None = None,
        locale_filter: int | None = None,
        tags: _Sequence[str] = (),
    ) -> None:
        """Insert a bibliography where ``insert_content`` would put content (a body index, a ``StoryItem`` or a
        ``Story``), and set the style, a name listed on ``BibliographyStyleInfo``.
        """
    def update_bibliography(self, *, default_locale: int | None = None) -> BibliographyUpdateReport:
        """Rebuild every citation and bibliography result. A field not covered yet fails the whole update and changes
        nothing.

        A citation or bibliography field that names no locale takes ``default_locale`` (a Windows locale id such as
        1033); without it, such a field raises ``DocxError``. Every source kind is covered in the ``"apa6"`` style;
        in the 11 other styles only some kinds are (a one-author book is), and a source kind a style does not cover
        yet raises ``DocxError`` ("has no bibliography entry yet"). Only ``"apa6"`` in en-US is checked against
        Word's own results.
        """
    def set_legacy_form_field_value(self, name: str | None, value: str | bool | int, *, source_part: str | None = None, ordinal: int | None = None) -> LegacyFormField:
        """Set the value of the legacy form field (``FORMTEXT``, ``FORMCHECKBOX``, ``FORMDROPDOWN``) called ``name`` and
        return the updated ``LegacyFormField``. ``name`` is required; when several fields share it, ``source_part``
        and ``ordinal`` (both, from ``LegacyFormField``) pick one, and ``source_part`` without ``ordinal`` raises
        ``ValueError``. An unknown or ambiguous name, or a ``name`` that does not match the field at that ordinal,
        raises ``ValueError``. A text field takes a ``str``, a check box a ``bool``, a drop-down the index of one of
        its choices: a wrong type raises ``TypeError``, an index past the choices ``XmlError``, a negative one
        ``OverflowError``. Under ``track_changes`` it raises ``DocxError``.
        """
    def content_controls(self) -> tuple[ContentControl, ...]:
        """A method, not a property: returns the content controls of the body as a tuple of ``ContentControl`` (``tag``,
        ``alias``, ``id``, ``type``, ``text``), empty when there are none.
        """
    def set_content_control_value_by_tag(self, tag: str, value: str, *, date_names_fallback: str | None = None) -> int:
        """Set the value of the controls with ``tag``. A date control whose format shows names (MMMM, dddd, MMM, ddd,
        AM/PM) in a language outside en, fr, de, es, it, pt and nl is refused. ``date_names_fallback`` names one of
        those languages ("en", "fr", "de", "es", "it", "pt", "nl", or a tag such as "de-AT") whose names such a
        control takes instead; a language that is not one of them raises ValueError. Short names (MMM, ddd) need "en",
        the day period (AM/PM) "en-US" ("en" reads as "en-US"). A control in a shipped language is never changed by
        it.

        ``KeyError`` for a tag that no control carries. The value is written as Word does: the placeholder flag goes;
        a check box takes ``"true"`` or ``"false"``; a date control takes ``YYYY-MM-DD``, or ``YYYY-MM-DDTHH:MM[:SS]``
        when its format shows a time (``ValueError`` for a time the format cannot show), gets ``w:fullDate`` and shows
        the date in its format; a drop-down takes one of its items by value or display text and shows the display
        text (``ValueError`` naming the items for another value). The keyword ``date_names_fallback`` is also on
        ``bind_content_controls``, ``fill_form``, ``reset_form``, ``validate_form`` and ``protect_form``.
        """
    def set_content_control_value_by_alias(self, alias: str, value: str, *, date_names_fallback: str | None = None) -> int:
        """Set the value of the controls with ``alias``."""
    @property
    def custom_properties(self) -> CustomProperties:
        """The custom file properties (``docProps/custom.xml``) as a ``CustomProperties`` accessor bound to this
        document. Google Docs drops custom properties.
        """
    @property
    def app_properties(self) -> AppProperties:
        """The extended properties (``docProps/app.xml``) as an ``AppProperties`` accessor bound to this document."""
    @property
    def core_properties(self) -> CoreProperties:
        """The package core properties (``docProps/core.xml``: title, author, dates, revision) as a ``CoreProperties``
        accessor bound to this document. Reading and assigning go through it.
        """
    @property
    def update_fields_on_open(self) -> bool | None:
        """Whether Word is asked to refresh the fields when it opens the file (``w:updateFields``): ``True``, ``False``,
        or ``None`` when the file does not say. It is a property and can be assigned.
        """
    @update_fields_on_open.setter
    def update_fields_on_open(self, value: bool | None) -> None: ...
    def add_comment(
        self,
        range: RunRange | StoryRunRange,
        *,
        author: str,
        text: str,
        initials: str | None = None,
        date: str | None = None,
        undated: bool = False,
    ) -> int:
        """Adds a comment anchored on ``range``, a ``RunRange`` in the body or a ``StoryRunRange`` in another story, and
        returns its id. The date is the current UTC time unless ``date`` gives an RFC 3339 string or ``undated=True``
        writes none (both together raise ``ValueError``; a malformed date raises ``DocxError``); ``initials`` stays
        unset when not given. A comment is not a revision, so ``track_changes`` writes none for it, and the call
        retires the handles taken before it. A comment oxoffice writes opens with Word's annotation mark run
        (``w:annotationRef``, style ``CommentReference``) in a ``CommentText`` paragraph, both styles added when
        missing: the first run of the comment's paragraph is that empty run.
        """
    def add_comment_on_text(
        self,
        anchor: str,
        *,
        author: str,
        text: str,
        occurrence: int = 0,
        tables_only: bool = False,
        initials: str | None = None,
        date: str | None = None,
        undated: bool = False,
    ) -> int:
        """Comment on the ``occurrence``-th match of ``anchor``, counted from zero, in the main story, or among the
        matches in table cells only with ``tables_only``. Matching is case-sensitive, non-overlapping and within one
        paragraph. A match whose range would also show other text, such as a field result, raises.
        """
    def move_comment(self, id: int, range: StoryRunRange) -> None:
        """Move an existing root thread to a checked current story range, atomically. Replies with their own range and
        reference move with the root and cross its new range as ``reply_to`` writes them. Replies with no marker at
        all follow through the thread. Any other reply anchor, such as a reference without a range, refuses the move.
        A reply id is refused: move its thread root. Moving a root onto its own range reattaches replies an earlier
        move left behind. The comment keeps its id, author, date, text and resolved flag; a ``Comment.anchor`` read
        back is a valid ``range``. An unknown id or a range that cannot be placed raises ``DocxError``.
        """
        ...
    def move_comment_to_text(self, id: int, anchor: str, *, occurrence: int = 0) -> None:
        """Move a root comment and its replies onto a literal main-story occurrence, atomically. Replies move with the
        root, as in ``move_comment``.
        """
        ...
    def reply_to(
        self,
        parent_id: int,
        *,
        author: str,
        text: str,
        date: str | None = None,
        initials: str | None = None,
        undated: bool = False,
    ) -> int:
        """Add a reply by ``author`` with ``text`` to the comment ``parent_id`` and return the id of the new comment. The
        reply has its own range over the parent's text; ``initials`` are written on it, ``date`` is an RFC 3339 string
        (the current time when absent) and ``undated=True`` writes none (together with ``date`` it raises
        ``ValueError``). A reply to a reply is attached to the root of the thread. ``DocxError`` for an unknown
        ``parent_id`` or an invalid date; comments are not tracked changes, so it runs as a plain edit under a tracked
        changes session. The reply has its own reference mark, as Word gives it.
        """
    def resolve_comment(self, id: int, *, resolved: bool = True) -> bool:
        """Sets (``resolved=True``, the default) or clears the resolved flag of the comment with this ``id`` and returns
        ``True``, or returns ``False`` when no comment has that id. It writes no revision, also under
        ``track_changes``, and retires no handle.
        """
    def remove_comment(self, id: int) -> bool:
        """Remove the comment with id ``id`` together with its anchor and its replies (a reply alone can be removed too);
        returns ``True`` when a comment was removed and ``False`` when the id does not exist. Comments are not tracked
        changes, so it runs as a plain edit under a tracked changes session.
        """
    @property
    def bookmarks(self) -> tuple[Bookmark, ...]:
        """Every bookmark of the document as a tuple of ``Bookmark`` (``id``, ``name``, ``text``, ``range``,
        ``direct_range``, ``issue``), in a property that returns a new snapshot each time.
        """
    def add_bookmark(self, name: str, range: RunRange) -> int:
        """Adds a bookmark called ``name`` around the body ``RunRange`` ``range`` and returns its id. Raises
        ``DocxError`` for a name Word does not accept or one that already exists, compared without regard to case, and
        for a range that does not sit in body paragraphs. Bookmark markers sit between runs, so no handle is retired,
        and nothing is written as a tracked change.
        """
    def layout(self, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False) -> tuple[LayoutFragment, ...]:
        """The layout of the document as a tuple of ``LayoutFragment``, one for each stretch of a body block (paragraph
        or table) that sits on one page, in body order; a block split across pages gives one fragment per page. A
        fragment gives ``body_index``, ``physical_page`` and ``displayed_page`` (both one-based) and ``bounds`` in
        points (72 per inch). The keyword arguments choose the fonts the same way as for ``to_pdf``; ``system_fonts``
        and ``bundled_fonts_only`` exclude each other (``ValueError``).
        """
    def page_of(self, item: Paragraph | Table, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False) -> tuple[LayoutFragment, ...]:
        """The pages ``item`` takes: one ``LayoutFragment`` per page, with its physical and displayed page and its extent
        in points, in page order.

        ``item`` is a paragraph or table of the body, direct or inside a block content control at any depth (a table
        of contents as Word and Google Docs write it); each fragment's ``body_index`` is the direct body item that
        holds it. A paragraph that takes no room has none. A paragraph of a table cell, or of another story, is
        refused: pass its table. The font options are those of ``layout``.
        """
    def layout_page(self, page_index: int, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, system_fonts: bool = False, bundled_fonts_only: bool = False) -> LayoutPage | None:
        """The ``LayoutPage`` of the page at the zero-based ``page_index``, or ``None`` when the document has no such
        page. The page gives ``page_number`` and ``displayed_page_number`` (both one-based: the page at index 0 has
        number 1), and ``width`` and ``height`` in points. The font arguments are those of ``layout``.
        """
    def rebuild_toc(self) -> TocRebuildReport:
        """Refill the table of contents of the document with entries for its headings, with their page numbers (from
        oxoffice's layout) and the ``TOC1``... styles. Returns a ``TocRebuildReport`` (``entry_count``,
        ``bookmark_count``, ``diagnostics``); a document without a TOC gives a report and no change. ``DocxError``
        under a tracked changes session.

        The entry of a numbered heading gets a left tab stop after its number, as Word writes it. The field's ``\\o
        "1-N"`` switch bounds the levels listed and ``\\u`` adds the paragraphs whose outline level lies within it.
        The entry paragraphs are replaced, so a comment or bookmark marker placed on one is dropped with it.
        """
    def replace_text_at(
        self, item: StoryItem, old: str, new: str, *, expect: int | None = None
    ) -> int:
        """Replace literal text only inside a checked paragraph, table or control item.

        ``item`` is a ``StoryItem`` from ``story_items``, of any story: a body paragraph or table, a table cell's
        paragraph, a header, footer, footnote or endnote paragraph. Matching never crosses a paragraph boundary: a match
        that starts here and runs across a deleted paragraph mark, which the accepted view joins over, raises
        ``DocxError`` (``try_replace_text`` replaces it), and a count that differs from ``expect`` raises
        ``ReplacementCountError`` and changes nothing. A match across the edge
        of a content control, a tracked insertion, a smart tag, a custom XML element or a field, or in the result of a
        complex field, cannot be edited: it raises ``DocxError`` naming the match and why, and changes nothing; there is
        no ``allow_unreached`` here, ``replace_all`` has one. For one paragraph or cell, ``Paragraph.replace_text`` and
        ``Cell.replace_text`` do the same from the handle.
        """
    def try_replace_text(
        self, placeholder: str, replacement: str, *, expect: int | None = None
    ) -> int:
        """Replaces every occurrence of ``placeholder`` in the whole document (body, headers, footers, notes) with
        ``replacement`` and returns the number of replacements, 0 when there is no match. With ``expect=n`` it raises
        ``ReplacementCountError`` and changes nothing when the count is not ``n``; a replacement holding a character
        XML cannot carry raises ``DocxError``. A match across the edge of a content control, a tracked insertion, a
        smart tag, a custom XML element or a field, or in the result of a complex field (``w:fldChar``, such as PAGE,
        MERGEFIELD or a REF whose result spans paragraphs), which is the field's own, cannot be edited: it raises
        ``DocxError`` naming the match and why, and changes nothing. The text of a table of contents' entries is
        replaced like body text, so a heading and its entry change together; a field inside an entry, such as the
        ``PAGEREF`` of its page number, is a field result. A match inside the result of a simple field
        (``w:fldSimple``) directly in the paragraph is replaced there; inside a content control or a tracked insertion
        it is a field result. Under ``track_changes`` each match becomes a deletion and an insertion.

        It searches the body, its tables (nested too) and content controls at every level, the text boxes of the body,
        headers and footers (a Word text box, written twice, counts once), headers and footers with their tables
        (once per variant part), and footnotes and endnotes. Matching runs across run
        boundaries on the text ``Paragraph.text`` reads: a tracked insertion is replaced inside its revision and
        deleted text is not searched. A ``\\t`` in ``replacement`` becomes a tab, a ``\\n`` a line break. Chart labels
        are not text of the document: rename a category in the chart data with ``replace_chart_data``.
        """
    def replace_all(
        self,
        pairs: _Sequence[tuple[str, str] | tuple[str, str, int | None]],
        *,
        allow_unreached: bool = False,
    ) -> tuple[int, ...]:
        """Apply (old, new) or (old, new, expected) pairs in order, one after another, all or nothing: a later pair sees
        what an earlier one wrote, unlike the Rust ``Document::replace_all`` over a map, whose pairs apply together.
        Returns the count of each pair as a tuple, ``(2, 1)`` for two pairs. Raises UnreachedTextError when a pair's text
        is still in a paragraph after its replacement, out of its reach (a match across the edge of a content control,
        a tracked change or a field, or in the result of a complex field such as PAGE), and nothing changes. With
        ``allow_unreached=True`` such a match is left as it is and the others are replaced: the count leaves it out, and
        an ``UnreachedTextWarning`` names each match left. All the pairs are applied in one pass that reads and writes
        the document once: prefer it to a loop of ``try_replace_text`` calls. It searches what ``try_replace_text``
        searches.
        """
    def replace_all_regex_expected(
        self, pairs: _Sequence[tuple[str, str] | tuple[str, str, int | None]], *, allow_unreached: bool = False
    ) -> tuple[int, ...]:
        """Like ``replace_all_regex`` but with a check on the counts: each item is ``(pattern, replacement)`` or
        ``(pattern, replacement, expected)`` where ``expected`` is the number of matches that must be found (``None``
        for no check). Returns a tuple with the number of replacements of each pair; if one count differs,
        ``ReplacementCountError`` is raised and nothing is replaced. ``TypeError`` for a malformed item, ``DocxError``
        for a pattern that does not parse or a match across the edge of a content control, a tracked insertion, a
        smart tag, a custom XML element or a field, or in the result of a complex field, which the replacement cannot
        edit (nothing is replaced). With ``allow_unreached=True`` such a match is left as it is and the others are
        replaced: the count leaves it out (``expected`` is checked against what was replaced), and an
        ``UnreachedTextWarning`` names each match left.
        """
    def fill_content_control_tags(self, pairs: list[tuple[str, str]], *, date_names_fallback: str | None = None) -> tuple[int, ...]:
        """Set the values of distinct tags, all or none."""
    def insert_content_control(
        self,
        destination: ContentLocation,
        placement: _Literal["block", "row", "cell", "paragraph", "inline"],
        kind: _Literal["rich_text", "plain_text", "picture", "checkbox", "combo_box", "dropdown_list", "date", "document_part_list", "document_part_object", "group", "repeating_section", "repeating_section_item", "citation", "equation", "bibliography"],
        tag: str | None = None,
        alias: str | None = None,
        lock: _Literal["unlocked", "sdtLocked", "contentLocked", "sdtContentLocked"] | None = None,
        appearance: _Literal["boundingBox", "tags", "hidden"] | None = None,
        placeholder: bool | None = None,
    ) -> None:
        """Insert an empty content control before ``destination`` (a ``ContentLocation``; ``ContentLocation.end(story)``
        appends at the end of a story). ``placement`` (``"block"``, ``"row"``, ``"cell"``, ``"paragraph"`` or
        ``"inline"``) must match the kind of container the destination sits in, otherwise ``DocxError``; ``kind`` is
        ``"rich_text"`` or ``"plain_text"`` in practice (the other kinds raise ``DocxError``: create a rich or plain
        control, then use ``set_content_control_type``). ``lock`` and ``appearance`` take the same names as their
        setters, ``placeholder`` must be a bool or None, and an unknown name raises ``ValueError``. ``DocxError``
        under a tracked changes session.
        """
    def set_content_control_tag(self, location: ContentLocation, tag: str | None = None) -> None:
        """Sets the tag of the content control at ``location``, or removes it when ``tag`` is ``None``. A ``location``
        that is not a content control raises ``DocxError``, as does a call under ``track_changes``.
        """
    def set_content_control_alias(self, location: ContentLocation, alias: str | None = None) -> None:
        """Sets the alias (the title Word shows) of the content control at ``location``, or removes it when ``alias`` is
        ``None``. Under ``track_changes`` it raises ``DocxError``.
        """
    def set_content_control_lock(
        self,
        location: ContentLocation,
        lock: _Literal["unlocked", "sdtLocked", "contentLocked", "sdtContentLocked"] | None = None,
    ) -> None:
        """Sets the lock of the content control at ``location``: ``"unlocked"``, ``"sdtLocked"`` (the control cannot be
        deleted), ``"contentLocked"`` (its content cannot be edited) or ``"sdtContentLocked"`` (both), or ``None`` to
        remove the setting. Any other string raises ``ValueError``; under ``track_changes`` it raises ``DocxError``.
        """
    def set_content_control_appearance(
        self,
        location: ContentLocation,
        appearance: _Literal["boundingBox", "tags", "hidden"] | None = None,
    ) -> None:
        """Sets how the content control at ``location`` is drawn: ``"boundingBox"``, ``"tags"`` or ``"hidden"``, or
        ``None`` to remove the setting. Any other string raises ``ValueError``; under ``track_changes`` it raises
        ``DocxError``.
        """
    def set_content_control_placeholder(self, location: ContentLocation, placeholder: bool | None = None) -> None:
        """Sets or clears the flag that marks the content of the control at ``location`` as placeholder text (``True``,
        ``False``), or removes the setting with ``None``. Anything else raises ``TypeError``; under ``track_changes``
        it raises ``DocxError``.
        """
    def remove_content_control(self, location: ContentLocation) -> None:
        """Remove the content control at ``location`` (a ``ContentLocation``) with its content;
        ``unwrap_content_control`` keeps the content instead. ``DocxError`` when the location is not a content
        control, or under a tracked changes session.
        """
    def unwrap_content_control(self, location: ContentLocation) -> None:
        """Removes the content control at ``location`` but keeps its content in place as ordinary content. Under
        ``track_changes`` it raises ``DocxError``; ``remove_content_control`` removes the content too.
        """
    def move_content_control(self, source: ContentLocation, destination: ContentLocation) -> None:
        """Move the block content control at ``source`` to just before ``destination`` (``ContentLocation.end(story)``
        for the end of a story); both are ``ContentLocation`` and ``source`` must name a content control, otherwise
        ``DocxError``. The control keeps its id within one story. ``DocxError`` under a tracked changes session.
        """
    def clone_content_control(self, source: ContentLocation, destination: ContentLocation) -> None:
        """Copies the content control at ``source`` (a ``ContentLocation``) before the block at ``destination``, or at
        the end of a story with ``ContentLocation.end(story)``. The copy keeps the tag and alias and gets a new id;
        the destination must suit the control's kind (a block control cannot go among paragraph-level content,
        ``DocxError``).
        """
    def set_content_control_type(self, location: ContentLocation, payload: ContentControlTypePayload) -> None:
        """Changes the type of the content control at ``location`` to the one described by a
        ``ContentControlTypePayload`` (for example ``ContentControlTypePayload.checkbox()``); read it back with
        ``content_controls()``. A type whose payload is not supported yet raises ``DocxError``, as does a call under
        ``track_changes``.
        """
    def repeat_content_control(self, location: ContentLocation) -> None:
        """Add one more item to the repeating section content control at ``location`` (a ``ContentLocation``).
        ``DocxError`` when the location is not a content control or under a tracked changes session.
        """
    def add_custom_xml_store(self, item_xml: bytes, schema_uris: _Sequence[str] = ()) -> str:
        """Adds a custom XML part holding the UTF-8 bytes ``item_xml``, with ``schema_uris`` as its schema references,
        and returns the item id as a braced GUID string, the id ``set_content_control_binding`` takes. Raises
        ``DocxError`` when the bytes are not well-formed XML. No body content changes, so every handle stays valid.
        """
    def set_content_control_binding(
        self,
        location: ContentLocation,
        store_item_id: str,
        xpath: str,
        prefix_mappings: str | None = None,
    ) -> None:
        """Binds the content control at ``location`` to an element of a custom XML store: ``store_item_id`` is the id
        ``add_custom_xml_store`` returned, ``xpath`` selects the element, and ``prefix_mappings`` declares its
        namespace prefixes (for example ``"xmlns:ns0='urn:x'"``). A store id that does not exist, or an XPath that
        selects no element, raises ``DocxError``, as does a call under ``track_changes``.
        """
    def replace_all_regex(self, patterns: list[tuple[str, str]], *, allow_unreached: bool = False) -> int:
        """Replace every match of each ``(pattern, replacement)`` pair of ``patterns`` in the body, tables, headers,
        footers, notes and the other stories ``replace_all`` reaches, across run boundaries. Patterns use Rust regex
        syntax and replacements refer to groups as ``$1`` (not ``\\1``); a pattern that does not parse raises
        ``DocxError``, as does a match across the edge of a content control, a tracked insertion, a smart tag, a custom
        XML element or a field, or in the result of a complex field, which the replacement cannot edit (nothing is
        replaced). With ``allow_unreached=True`` such a match is left as it is and the others are replaced: the total
        leaves it out, and an ``UnreachedTextWarning`` names each match left. Returns the total
        number of matches replaced, ``0`` when none matched; under a tracked changes session each match is a tracked
        deletion and insertion. Handles into the document are retired.
        """
    @property
    def revisions(self) -> tuple[Revision, ...]:
        """The tracked changes of the document, in every story, as a tuple of ``Revision`` snapshots (``id``, ``author``,
        ``timestamp`` (``None`` when undated), ``kind``, ``story``, ``text``); empty when there are none. Read it
        again after an edit.
        """
    def accept_all(self) -> int:
        """Accepts every tracked change in every supported story and returns the number of revisions accepted (0 when
        there are none). It retires every handle taken before the call.
        """
    def reject_all(self) -> int:
        """Reject every tracked change of every supported story, restoring the text as it was before the edits; returns
        the number of revisions rejected (``0`` when there were none). Handles into the document are retired.
        """
    def accept_revisions_by_author(self, author: str) -> int:
        """Accepts every revision written by ``author`` and returns the number accepted. The author is compared exactly,
        case included, so a name that matches nothing returns 0. It retires every handle taken before the call.
        """
    def reject_revisions_by_author(self, author: str) -> int:
        """Reject every tracked change whose author is ``author``; returns the number of revisions rejected, ``0`` when
        that author has none. Handles into the document are retired.
        """
    def accept_revisions_in_date_range(self, *, start: str, end: str) -> int:
        """Accepts every revision whose timestamp lies between ``start`` and ``end``, both included, given as RFC 3339
        strings, and returns the number accepted. Raises ``DocxError`` for a string that is not RFC 3339 or when
        ``start`` is after ``end``. It retires every handle taken before the call.
        """
    def reject_revisions_in_date_range(self, *, start: str, end: str) -> int:
        """Reject every tracked change dated between ``start`` and ``end``, RFC 3339 strings (for example
        ``"2026-03-01T00:00:00Z"``); returns the number of revisions rejected. ``DocxError`` for an invalid timestamp
        or when ``start`` is after ``end``. Handles into the document are retired.
        """
    def accept_revision_id(self, id: int) -> int:
        """Accept the one revision whose id is ``id`` (see ``Document.revisions``) and return the number accepted; an
        unknown id is not an error and returns 0. Every handle stays valid, those of the paragraph that held the
        revision included, which read the accepted text.
        """
    def reject_revision_id(self, id: int) -> int:
        """Reject the revision whose id is ``id`` (see ``Document.revisions``); returns the number of revisions rejected,
        ``0`` when no revision has that id. Every handle stays valid, those of the paragraph that held the revision
        included, which read the rejected text.
        """
    def track_changes(self, author: str, *, timestamp: str | None = None, undated: bool = False) -> TrackedChanges:
        """Start a tracked changes session by ``author``, also a context manager that ends it.

        Until it stops, the edits Word records as revisions are written as tracked changes by ``author``, dated
        ``timestamp`` (RFC 3339; the time of this call when absent, none with ``undated``): text edits in the body,
        headers, footers and notes (``Run.text``, ``Paragraph.text``, ``Cell.text``, ``set_story_text`` and the
        replace calls), run, paragraph, table, row, cell and section properties (``Run.bold``, ``Paragraph.style``,
        ``Table.style``, section margins...), paragraphs, tables and rows added or removed, a picture or a field added
        to a run (``Run.add_picture``, ``Run.add_field``), a link added to a paragraph (``Paragraph.add_hyperlink``),
        notes added, and ``move_content``; a replacement deletes each whole match and inserts its value, as Word's
        tracked Replace All. Edits Word records no revision for (document properties, settings, styles, numbering
        definitions, fonts, comments, bookmarks, protection, accepting and rejecting) run as without a session; any
        other edit raises ``DocxError`` and leaves the document unchanged. An edit of a paragraph's text retires that
        paragraph's run handles, as ``Paragraph.text`` does. A second session while one runs raises ``DocxError``.
        """
    @property
    def tracked_changes(self) -> TrackedChanges | None:
        """The tracked changes session the document's edits run in, if any."""
    def update_fields(
        self,
        *,
        now: _datetime.datetime | None = None,
        file_name: str | None = None,
        file_path: str | None = None,
        merge_fields: dict[str, str] | None = None,
        included_text: dict[str, str] | None = None,
        merge_record_number: int | None = None,
        merge_sequence_number: int | None = None,
    ) -> int:
        """Recomputes the cached result of every field it can evaluate and returns how many were rewritten. ``now`` (a
        ``datetime``, used as given) feeds date fields, ``file_name`` and ``file_path`` feed ``FILENAME`` and
        ``FILEPATH``, ``merge_fields`` feeds ``MERGEFIELD``, ``included_text`` feeds ``INCLUDETEXT``, and
        ``merge_record_number`` and ``merge_sequence_number`` feed the merge counters. ``PAGE``, ``NUMPAGES`` and
        ``PAGEREF`` are not recomputed (see ``update_page_fields``); under ``track_changes`` it raises ``DocxError``.
        """
    def set_header(self, text: str) -> None:
        """Replaces the content of the default header with the plain text ``text`` (fields included), adding the header
        part when there is none. It applies to the header the last section shows: when that header is inherited from
        an earlier section the shared header changes. A comment anchored in the replaced header goes with it. Adding
        the part retires the ``SectionHandle`` and header or footer handles taken before; replacing the text of an
        existing part retires none. Under ``track_changes`` it raises ``DocxError``.
        """
    def set_footer(self, text: str) -> None:
        """Replaces the content of the default footer with the plain text ``text`` (fields included), adding the footer
        part when there is none. It applies to the footer the last section shows: when that footer is inherited from
        an earlier section the shared footer changes. A comment anchored in the replaced footer goes with it. Adding
        the part retires the ``SectionHandle`` and header or footer handles taken before; replacing the text of an
        existing part retires none. Under ``track_changes`` it raises ``DocxError``.
        """
    def set_story_text(self, item: StoryItem, text: str) -> None:
        """Replaces the text of the paragraph ``item`` (a ``StoryItem`` from ``story_items``, in any story: body, header,
        footer, note, cell) with ``text``, keeping the formatting of its first run; a ``\\t`` or ``\\n`` in ``text`` is
        written as a tab or a line break. Under ``track_changes`` it writes a deletion and an insertion; the
        ``StoryItem`` handles taken before the edit go stale, so read ``story_items`` again.
        """
    def add_hyperlink_to_story(self, story: Story, text: str, url: str) -> None:
        """Appends a new paragraph holding a hyperlink with the display ``text`` and the target ``url`` at the end of
        ``story`` (a ``Story`` from ``Document.stories`` or ``create_section_story``). The url is not checked or
        rewritten. It retires the story handle, so fetch ``Document.stories`` again, and raises ``DocxError`` under
        ``track_changes``, where it is not recorded yet.
        """
    def set_hyperlink_url(self, hyperlink: Hyperlink, url: str) -> None:
        """Retargets the external link ``hyperlink`` (from ``hyperlinks``) to ``url``, leaving its text and the other
        links alone, also those that showed the same address. Under ``track_changes`` it raises ``DocxError``; the
        ``Hyperlink`` snapshot you passed keeps the old ``url``, so read ``hyperlinks`` again.
        """
    def remove_hyperlink(self, hyperlink: Hyperlink) -> None:
        """Remove the link of ``hyperlink`` (an entry of ``doc.hyperlinks``) and keep its text. The other ``Hyperlink``
        entries of that story go stale (``DocxError``): fetch ``doc.hyperlinks`` again. ``TypeError`` when the
        argument is not a ``Hyperlink``.
        """
    def add_picture(self, data: bytes | _Path | _BinaryIO, filename: str | None = None,
        width: int | None = None, height: int | None = None, *,
        after: StoryItem | Picture | None = None, options: PictureOptions | None = None) -> Picture:
        """Adds an inline picture in a new paragraph at the end of the body, or after ``after`` (a body ``StoryItem`` or
        ``Picture``), and returns the ``Picture``. ``data`` is bytes, a path or a binary file; ``width`` and
        ``height`` are in EMU and must be given together, or both left out for the image's own size (``DocxError``
        otherwise, as for an unsupported image). ``options`` is a ``PictureOptions``. Raises ``DocxError`` under
        ``track_changes``, where it is not recorded yet.
        """
    def update_all_fields(
        self,
        *,
        now: _datetime.datetime | None = None,
        file_name: str | None = None,
        file_path: str | None = None,
        merge_fields: dict[str, str] | None = None,
        included_text: dict[str, str] | None = None,
        merge_record_number: int | None = None,
        merge_sequence_number: int | None = None,
    ) -> FieldsUpdateReport:
        """Refreshes the cached results of the fields that do not depend on layout (as ``update_fields`` does) and those
        that do (as ``update_layout_backed_fields`` does) in one step, and returns a ``FieldsUpdateReport``
        (``ordinary_updated``, ``layout``, ``evaluations``, ``diagnostics``, ``total_updated``,
        ``saved_cache_scope``). The keyword arguments are those of ``update_fields``; under ``track_changes`` it
        raises ``DocxError``.
        """
    def update_page_fields(self) -> int:
        """Lays the document out and rewrites the cached numbers of the ``PAGE`` and ``PAGEREF`` fields it can place (and
        the other layout-backed fields), returning how many caches changed. Header and footer ``PAGE`` and
        ``NUMPAGES`` caches stay as stored; use ``update_layout_backed_fields`` for per-kind counts. Under
        ``track_changes`` it raises ``DocxError``.
        """
    def update_layout_backed_fields(self) -> LayoutBackedFieldUpdateReport:
        """Lays the document out and writes the caches of the page-dependent fields (``PAGE``, ``NUMPAGES``, section
        numbers and page counts, ``PAGEREF``), returning a ``LayoutBackedFieldUpdateReport`` with a count per kind and
        ``diagnostics``. As Word keeps them on save, ``PAGE`` and ``NUMPAGES`` in headers and footers are left as
        stored; under ``track_changes`` it raises ``DocxError``.
        """
    def insert_toc(self, index: int, max_level: int = 3) -> None:
        """Insert a table of contents field (``TOC \\o "1-N" \\h``) at body index ``index`` (``0`` to the number of body
        blocks), preceded by a "Table of Contents" title paragraph; it holds no entries until ``rebuild_toc()`` is
        called, which lists the headings the document holds then, so the table may be inserted before them; with no
        headings yet, an empty paragraph after the title ends the field. ``max_level`` (1 to 9,
        default 3) is the deepest heading level listed. ``IndexError`` for an index
        past the end, ``ValueError`` for a ``max_level`` outside 1..9, ``DocxError`` under a tracked changes session.
        """
    @property
    def paragraphs(self) -> ParagraphCollection:
        """The body's paragraphs, those of its block content controls too; a table's, in the body or in a control, are
        reached through ``tables``.
        """
    @property
    def tables(self) -> TableCollection:
        """The body's tables, those written in its block content controls too."""
    def add_paragraph(self, text: str = "", style: str | None = None) -> Paragraph:
        """Appends a paragraph with ``text`` at the end of the body and returns the new ``Paragraph``. ``style`` is a
        style id or name that the document must have (``KeyError`` otherwise); ``None`` leaves the default style.
        Under ``track_changes`` the paragraph is written as an insertion.
        """
    def add_table(self, rows: int, cols: int, style: str | None = None) -> Table:
        """Appends a table of ``rows`` by ``cols`` empty cells at the end of the body and returns the ``Table``.
        ``style`` is a style id or name the document must have (``KeyError`` otherwise). Under ``track_changes`` the
        table is written as an insertion.
        """
    def remove_content(self, index: int) -> bool:
        """Remove the direct body item at ``index``.

        A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
        so): the starts just before the item whose bookmark ends inside it, or in the bookmark ends written just after
        it, go too, with those ends and the ends just after it that close a bookmark started inside it; each start
        that goes moves the later items back by one more index.

        A comment the item covers whole goes with its replies. A removal that would cut a comment in part raises
        ``DocxError`` and changes nothing: move the thread first. Removing a picture also removes its image part once
        nothing else uses it.

        Under a tracked changes session the item stays, written as removed (Word's deletion): it keeps its index and
        reads as its accepted text, ``""`` for a paragraph, until the revisions are resolved. Bookmark markers written
        between blocks stay. A block holding a revision, its own session's included, a section break or a content
        control is refused.
        """
    def remove_content_range(self, start: int, end: int) -> int:
        """Remove the direct body items ``start`` to ``end`` (excluded) and return how many items went.

        A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
        so): the starts just before ``start`` whose bookmark ends inside the range, or in the bookmark ends written
        just after it, go too, with those ends and the ends just after it that close a bookmark started inside it; all
        count in the result.

        A comment the range covers whole goes with its replies; one it would cut in part raises ``DocxError`` and
        changes nothing. A reversed range or one outside the body raises ``DocxError``; an empty range removes
        nothing and returns 0. Removing a picture also removes its image part once nothing else uses it. One call
        takes the whole range in one edit, so prefer it to a loop of ``remove_content`` calls.

        Under a tracked changes session the item stays, written as removed (Word's deletion): it keeps its index and
        reads as its accepted text, ``""`` for a paragraph, until the revisions are resolved. Bookmark markers written
        between blocks stay. A block holding a revision, its own session's included, a section break or a content
        control is refused.
        """
    @_overload
    def find_content_index(self, content: Paragraph | Table) -> int:
        """The direct body index of a direct body block. Any other block (in a block content control, a cell, another
        story) has none, so ``ValueError``: pass the handle itself to the location calls.

        A ``str`` is taken as text: the index of the first top-level block that ``find_content_indices`` finds for it,
        ``ValueError`` when there is none.
        """
    @_overload
    def find_content_index(self, content: str) -> int: ...
    def find_content_indices(self, text: str) -> tuple[int, ...]:
        """Returns the body indices (tables count as blocks) of every top-level paragraph whose text contains ``text``,
        matching case, as a tuple, empty when none. It does not search inside tables. The entries of a table of contents
        (a ``TOC`` field's paragraphs, the ``TOC 1``... styles) are left out, so a heading's text finds the heading and
        not its entry; a block content control that holds a table of contents is found by its other paragraphs.
        """
    def insert_paragraph(self, index: int, text: str, style: str | None = None) -> Paragraph:
        """Insert a paragraph before the direct body item at ``index``.

        A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
        so): the paragraph goes before those starts, at the index of the first one.
        """
    def insert_table(self, index: int, rows: int, cols: int) -> Table:
        """Insert a table before the direct body item at ``index``.

        A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
        so): the table goes before those starts, at the index of the first one.
        """
    def pop_content(self, index: _Location) -> ContentFragment:
        """Remove the block at ``index`` (a direct body index, or any location form) and return it as a fragment.

        A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
        so): the starts just before the item whose bookmark ends inside it, or in the bookmark ends written just after
        it (a bookmark around a whole table), go too, with those ends, in the fragment. ``insert_content`` writes them
        back around the item.

        Content that carries a comment raises ``DocxError`` and changes nothing: fragments do not own comment
        threads. The fragment keeps the bytes of a picture it holds, so ``insert_content`` writes the image part back.

        Under a tracked changes session, ``index`` must be a direct body index: the block stays, written as removed,
        as for ``remove_content``, and the fragment holds it as it was.
        """
    def insert_content(
        self, destination: _Location, fragment: ContentFragment
    ) -> None:
        """Insert a fragment, with the bookmark markers it carries.

        An identity the document already holds takes a fresh value (a bookmark id or name, whose REF fields in the
        fragment follow; a control or drawing id), and a note reference whose note another reference shows gets a copy
        of the note; the rest is kept, so a cut and paste changes nothing and the same fragment can be inserted twice.
        A fragment holding a lone bookmark start, whose end it does not hold, keeps its id: inserted where that
        bookmark is whole, it is refused and changes nothing.
        """
    def clone_content(self, source: _Location, destination: _Location) -> None:
        """Copy the block at ``source`` before the block at ``destination``, or at an end. A block holding only part of a
        complex field is refused.

        The copy keeps the formatting, fields and bookmarks; a copied bookmark is renamed ``MailMerge1``,
        ``MailMerge2`` and so on. The comments anchored in the block are copied with it, replies included, under new
        ids. A comment whose range is only partly in the block is copied with its range cut to the block; a comment
        that is only a reference mark stays one.
        """
    def move_content(self, source: _Location, destination: _Location) -> None:
        """Move the block at ``source`` within its story, into or out of a block content control too. A block holding
        only part of a complex field is refused, and so is the only block of a control, header, note or text box.

        ``destination`` is counted before the move: moving the second of ``A B C D E`` to index 3 gives ``A C B D E``.
        The bookmark starts written between blocks whose bookmark ends inside the block move with it.

        Under a tracked changes session, a body paragraph is moved as Word tracks a move: the source stays as moved
        from, the copy goes in as moved to, each side in a range named alike, and one revision id resolves both.
        Refused there: a block outside the body or inside another, a move to the body's end, a table, a content
        control, a section break, the body's last paragraph, and a block that holds a revision, declares namespaces of
        its own, or holds a bookmark, a comment, a note reference or a drawing.
        """

    def add_heading(self, text: str = "", level: int = 1) -> Paragraph:
        """Appends a heading paragraph with ``text`` at the end of the body and returns the new ``Paragraph``. ``level``
        runs from 0 to 9, else ``ValueError``: level 0 uses the ``Title`` style, any other level uses ``HeadingN``.
        Under ``track_changes`` the paragraph is written as an insertion.
        """
    def add_page_break(self) -> Paragraph:
        """Appends a paragraph holding only a page break at the end of the body and returns it. Under ``track_changes``
        it is written as an insertion.
        """
    def add_section(self, start_type: _section.WD_SECTION_START | int | None = None) -> _Never:
        """Always raises ``NotImplementedError``: it exists only so that python-docx code gets a pointer to
        ``document.insert_section(len(document.sections))`` followed by ``update_section(index, break_type=...)``.
        """

@_final
class TextSpan:
    """A stretch of a paragraph's literal run text, as ``Paragraph.find_text`` finds it, for ``Document.isolate_span``."""

    @property
    def paragraph(self) -> Paragraph:
        """The ``Paragraph`` that holds the match."""
    @property
    def start(self) -> int:
        """The start of the match, included, counted in Unicode characters of the paragraph's literal run text."""
    @property
    def end(self) -> int:
        """The end of the match, excluded, counted in Unicode characters of the paragraph's literal run text."""


@_final
class Paragraph:
    """One paragraph of the body, a table cell, a header or footer or a note. A live handle: it raises
    ``StaleElementError`` once an edit has retired it. Use ``text``, ``runs``, ``paragraph_format`` and ``style`` to
    read and format it.
    """

    @property
    def _p(self) -> _Never: ...
    @property
    def _element(self) -> _Never: ...
    def insert_paragraph_before(self, text: str = "", style: str | None = None) -> Paragraph:
        """Insert a paragraph before this one, wherever it is: the body, a block content control at any depth, a table
        cell, a header, footer, note, comment or text box. A direct body paragraph keeps the other handles; elsewhere
        they are re-fetched, as after ``Document.insert_content``.
        """
    @property
    def element(self) -> Paragraph:
        """This paragraph itself, for python-docx code that reads ``.element``. It is not an XML element: read and write
        the XML with ``xml`` and ``replace_xml``.
        """
    @property
    def xml(self) -> str:
        """The ``w:p`` element of the paragraph as an XML string, with the namespace declarations it needs."""
    def replace_xml(self, xml: str) -> None:
        """Replace this paragraph's XML with ``xml``, a ``w:p`` element. The ``Paragraph`` stays valid; its runs and the
        story items are retired. Raises ``XmlError`` (also a ``ValueError``) for XML that is not well formed.

        Start from ``xml`` and change it: ``xml`` declares the namespace prefixes on its root, and every prefix the
        replacement uses must be declared in it (a bare ``<w:p>`` raises ``XmlError``). A DOCTYPE, a second element or
        an element of another kind raises ``XmlError`` too. The document is left unchanged and ``DocxError`` is raised
        for a ``w:`` element oxoffice does not model, a foreign element whose namespace the root's ``mc:Ignorable``
        does not list, a relationship id the part holding the paragraph lacks (a header's ids are those of its own
        part), or a section break added or changed (``SectionHandle.replace_xml`` edits those).
        """
    def equations(self) -> tuple[Equation, ...]:
        """Call it: ``equations()`` returns a tuple of the paragraph's ``Equation`` objects, in order."""
    def add_equation(self, source: str, *, format: _Literal["latex", "mathml"], display: bool = False) -> EquationInsertResult:
        """Add the equation ``source`` to the paragraph. ``format`` is ``"latex"`` or ``"mathml"``, else ``ValueError``;
        ``display=True`` makes a display equation on its own line, the default an inline one. Returns an
        ``EquationInsertResult``: the ``equation`` and the ``diagnostics`` for what did not convert.

        ``DocxError`` when ``source`` does not parse. The LaTeX
        subset that is kept covers fractions, radicals, scripts on their own base, ``\\pi``, ``\\infty``, ``\\to``, an
        upright ``\\lim`` and ``\\,`` thin spaces; anything else is dropped and reported in ``diagnostics``. The
        equation reads back normalized: ``E = mc^2`` becomes ``E=m{c}^{2}``.
        """
    def find_text(self, text: str, occurrence: int = 0) -> TextSpan | None:
        """The ``occurrence``-th match of ``text``, counted from zero, in the paragraph's literal run text, or ``None``.
        Tabs, breaks, field results, drawings, symbols, smart tags and custom XML are not searched, and a match never
        crosses a tab, a break, a field, a drawing, a symbol, a non-breaking hyphen, or a picture, shape or object
        kept as raw XML. A footnote, endnote or comment reference mark is not a barrier.
        """

    def __new__(cls, *, _private: _Never) -> Paragraph: ...
    def replace_text(
        self, old: str, new: str, *, expect: int | None = None
    ) -> int:
        """Replace literal text within this paragraph, retaining run formatting. Returns the number of replacements.

        When ``expect`` is given and the count differs, ``ReplacementCountError`` is raised and nothing changes. A
        match across the edge of a content control, a tracked insertion, a smart tag, a custom XML element or a field,
        or in the result of a complex field, cannot be edited: it raises ``DocxError`` naming the match and why, and
        nothing changes. There is no ``allow_unreached`` here; ``Document.replace_all`` with ``allow_unreached=True``
        leaves such a match and replaces the others.
        """
    @property
    def text(self) -> str:
        """The text of the paragraph as it reads with tracked changes accepted: a tab is ``"\\t"``, a line break ``"\\n"``,
        and the result of a field is included. Assigning sets the text (``XmlError`` for a character XML cannot carry)
        and retires the paragraph's runs and the story items.

        Assigning leaves one run without direct formatting, and keeps the paragraph style and format and the comment
        ranges. It raises ``DocxError`` for a paragraph that holds one end of a field spanning several paragraphs, a
        table of contents for instance.
        """
    @text.setter
    def text(self, value: str | None) -> None: ...
    @property
    def runs(self) -> RunCollection:
        """The runs of the paragraph, a sequence of ``Run`` indexed from 0. It does not hold the text of a simple field,
        a smart tag or a custom XML element, which ``text`` does: an offset in ``text`` is not a run offset.
        """
    @property
    def alignment(self) -> _text.WD_ALIGN_PARAGRAPH | None:
        """The paragraph alignment as a ``WD_ALIGN_PARAGRAPH`` member, or ``None`` when inherited. Assign a member, or
        ``None`` to clear the direct value.
        """
    @alignment.setter
    def alignment(self, value: _text.WD_ALIGN_PARAGRAPH | None) -> None: ...
    def add_run(self, text: str = "") -> Run:
        """Append a run holding ``text`` at the end of the paragraph and return it. Retires the paragraph's other ``Run``
        handles and the story items.
        """
    def add_hyperlink(self, text: str, url: str | None = None, *, tooltip: str | None = None, anchor: object | None = None) -> Run:
        """Append a link run. Under a tracked changes session an external link is written as an inserted ``HYPERLINK``
        field (``\\o`` for the tooltip), as a tracked insertion holds it.

        A ``url`` that starts with ``#`` names a bookmark of the document (``DocxError`` when there is none). The run
        takes the ``Hyperlink`` character style, so ``run.style_id`` reads ``"Hyperlink"``; a document without that
        style gets it, defined as Word does (blue ``0563C1``, underlined). The ``tooltip`` is written but a
        ``Hyperlink`` snapshot has no field to read it back.
        """
    def add_internal_hyperlink(self, text: str, bookmark: str, *, tooltip: str | None = None) -> Run:
        """Append a link that jumps to the bookmark ``bookmark`` of this document, showing ``text``, and return its
        ``Run``. ``tooltip`` is the hover text. Raises ``DocxError`` when the bookmark does not exist or the name
        matches several.
        """
    @property
    def paragraph_format(self) -> ParagraphFormat:
        """The ``ParagraphFormat`` of the paragraph, a live view of its direct formatting."""
    @property
    def style(self) -> str | None:
        """The paragraph style's ID (``"Heading1"``), the string ``style`` accepts back, not python-docx's style object;
        ``style_name`` is its display name.

        Assign a style id or name that the document defines; ``None`` removes the style. ``KeyError`` when the document
        has no style of that id or name, ``ValueError`` when it is a character or table style.
        """
    @property
    def style_name(self) -> str | None:
        """The display name of the paragraph style (``"Heading 1"``), ``None`` when the paragraph has no style or the
        style has no name.
        """
    @style.setter
    def style(self, value: str | None) -> None:
        """Assign a paragraph style by ID, or by name as python-docx does.

        The ID is tried first, then the exact name, then the name regardless of
        case. Raises `KeyError` when no style has that ID or name, and
        `ValueError` when only a character, table or numbering style does.
        `None` removes the paragraph style.
        """
    @property
    def numbering(self) -> tuple[int, int] | None:
        """The list the paragraph belongs to as ``(num_id, level)``, the level from 0 to 8, or ``None`` when it is not
        numbered. Assign a pair or ``None``; a level above 8, or a ``num_id`` the document does not define
        (``add_numbering_instance`` makes one; ``0`` is Word's "no list"), raises ``ValueError``.
        """
    @numbering.setter
    def numbering(self, value: tuple[int, int] | None) -> None: ...


@_final
class ParagraphCollection:
    """The paragraphs of the document outside tables, a sequence of ``Paragraph`` indexed from 0 (negative from the end),
    those in block content controls included.
    """

    def __new__(cls, *, _private: _Never) -> ParagraphCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Paragraph: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Paragraph]: ...
    def __iter__(self) -> _Iterator[Paragraph]: ...


@_final
class Run:
    """One run of text of a ``Paragraph`` with its own character formatting, reached from ``Paragraph.runs`` or
    ``Paragraph.add_run``. A live handle: it raises ``StaleElementError`` once an edit has retired it.
    """

    @property
    def _r(self) -> _Never: ...
    @property
    def _element(self) -> _Never: ...
    @property
    def bold(self) -> bool | None:
        """Whether the run is bold, ``None`` when inherited: the same as ``font.bold``."""
    @bold.setter
    def bold(self, value: bool | None) -> None: ...
    @property
    def italic(self) -> bool | None:
        """Whether the run is italic, ``None`` when inherited: the same as ``font.italic``."""
    @italic.setter
    def italic(self, value: bool | None) -> None: ...
    @property
    def underline(self) -> bool | _text.WD_UNDERLINE | None:
        """The underline, as ``Font.underline`` reads it: ``True``, ``False``, a ``WD_UNDERLINE`` member or ``None``."""
    @underline.setter
    def underline(self, value: bool | _text.WD_UNDERLINE | None) -> None: ...
    @property
    def element(self) -> Run:
        """This run itself, for python-docx code that reads ``.element``."""
    @property
    def xml(self) -> str:
        """The ``w:r`` element of the run as an XML string, with the namespace declarations it needs."""
    def replace_xml(self, xml: str) -> None:
        """Replace this run's XML with ``xml``, a ``w:r`` element. The ``Run`` stays valid; handles inside it are
        retired. Raises ``XmlError`` (also a ``ValueError``) for XML that is not well formed; the other refusals are
        those of ``Paragraph.replace_xml``.
        """
    def __new__(cls, *, _private: _Never) -> Run: ...
    @property
    def text(self) -> str:
        """The text of the run: a tab is ``"\\t"`` and a line or page break ``"\\n"``. Assigning sets it as written, a tab
        or newline in the string staying a character of the text (use ``add_tab`` and ``add_break`` for the elements);
        ``XmlError`` for a character XML cannot carry. It retires the story items.
        """
    @text.setter
    def text(self, value: str) -> None: ...
    def remove(self) -> None:
        """Remove this run from its paragraph, keeping the markers around it."""
    @property
    def font(self) -> Font:
        """The ``Font`` of the run, a live view of its direct character formatting."""
    @property
    def style_id(self) -> str | None:
        """The id of the character style of the run (``"Strong"``), or ``None`` when it has none."""
    @property
    def style_name(self) -> str | None:
        """The display name of the character style, ``None`` when the run has no style or the style has no name."""
    @style_id.setter
    def style_id(self, value: str | None) -> None: ...
    def add_tab(self) -> None:
        """Add a tab at the end of the run. No handle is retired."""
    def add_break(self, kind: str | _text.WD_BREAK_TYPE = "line") -> None:
        """Add a break at the end of the run: ``"line"`` (default), ``"page"`` or ``"column"``, or a ``WD_BREAK`` member.
        Anything else raises ``ValueError``.
        """
    def add_picture(self, data: bytes | _Path | _BinaryIO, filename: str | None = None, width: int | None = None, height: int | None = None, *, options: PictureOptions | None = None) -> Picture:
        """Add an inline picture in this run and return it as a ``Picture``. ``data`` is the bytes, a path or a binary
        stream of the image; ``width`` and ``height`` are lengths in EMU, both or neither (neither uses the image's
        own size, a width alone raises). ``options`` is a ``PictureOptions``. In a header or footer the image is
        related from that part.
        """
    def add_field(self, instruction: str, cached_result: str = "") -> None:
        """Append a field. Under a tracked changes session it is written as inserted ``w:fldChar`` runs.

        A ``PAGE`` or ``NUMPAGES`` field in a header or footer is filled on every page when the document is laid out
        and drawn, whatever ``cached_result`` holds.
        """
    def add_legacy_form_field(self, definition: LegacyFormFieldDefinition) -> None:
        """Add the legacy form field described by ``definition`` (a ``LegacyFormFieldDefinition``: text, check box or
        drop-down) at the end of the run.
        """


@_final
class RunCollection:
    """The runs of a ``Paragraph``, a sequence of ``Run`` indexed from 0 (negative from the end). Runs inside an inline
    content control or a tracked insertion are included; the text of a simple field is not.
    """

    def __new__(cls, *, _private: _Never) -> RunCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Run: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Run]: ...
    def __iter__(self) -> _Iterator[Run]: ...


@_final
class ColorFormat:
    """A live view of a run's literal and theme colour source."""

    def __new__(cls, *, _private: _Never) -> ColorFormat: ...
    @property
    def rgb(self) -> _shared.RGBColor | None:
        """The literal colour as an ``RGBColor``, or ``None`` when there is no colour, the colour is automatic, or it
        comes from a theme colour. Assign an ``RGBColor`` to set it, ``None`` to remove the colour.
        """
    @rgb.setter
    def rgb(self, value: _shared.RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def type(self) -> _dml.MSO_COLOR_TYPE | None:
        """An ``MSO_COLOR_TYPE`` member: ``THEME`` for a theme colour, ``RGB`` for a literal colour, ``AUTO`` for an
        automatic colour, or ``None`` when no colour is set.
        """
    @property
    def theme_color(self) -> str | None:
        """The theme colour token as a string such as ``"accent1"``, or ``None`` when the colour is not a theme colour.
        Assign a token or an ``MSO_THEME_COLOR`` member; an unsupported value raises ``ValueError``, and another type
        ``TypeError``.
        """
    @theme_color.setter
    def theme_color(self, value: str | _MSO_THEME_COLOR | None) -> None: ...


@_final
class Font:
    """The character formatting of a run or a style: a live view whose properties read the direct value, ``None`` when it
    is inherited, and write it (``None`` clears it).
    """

    @property
    def highlight_color(self) -> _text.WD_COLOR_INDEX | None:
        """The highlight as a ``WD_COLOR_INDEX`` member, or ``None`` when there is none. Raises ``ValueError`` for a
        highlight the enumeration has no member for: read ``highlight`` instead. Assign a member or ``None``.
        """
    @highlight_color.setter
    def highlight_color(self, value: _text.WD_COLOR_INDEX | None) -> None: ...
    def __new__(cls, *, _private: _Never) -> Font: ...
    @property
    def superscript(self) -> bool | None:
        """Whether the text is raised, ``None`` when inherited. As in python-docx, setting it ``False`` clears only
        itself, not ``subscript``.
        """
    @superscript.setter
    def superscript(self, value: bool | None) -> None: ...
    @property
    def subscript(self) -> bool | None:
        """Whether the text is lowered, ``None`` when inherited. Setting it ``False`` clears only itself, not
        ``superscript``.
        """
    @subscript.setter
    def subscript(self, value: bool | None) -> None: ...
    @property
    def all_caps(self) -> bool | None:
        """Whether the text is shown in capitals, ``None`` when inherited."""
    @all_caps.setter
    def all_caps(self, value: bool | None) -> None: ...
    @property
    def small_caps(self) -> bool | None:
        """Whether the text is shown in small capitals, ``None`` when inherited. Written to the file but not drawn by
        oxoffice's own renderer.
        """
    @small_caps.setter
    def small_caps(self, value: bool | None) -> None: ...
    @property
    def double_strike(self) -> bool | None:
        """Whether the text has a double strike-through, ``None`` when inherited."""
    @double_strike.setter
    def double_strike(self, value: bool | None) -> None: ...
    @property
    def hidden(self) -> bool | None:
        """Whether the text is hidden, ``None`` when inherited."""
    @hidden.setter
    def hidden(self, value: bool | None) -> None: ...
    @property
    def rtl(self) -> bool | None:
        """Whether the run is right-to-left text, ``None`` when inherited."""
    @rtl.setter
    def rtl(self, value: bool | None) -> None: ...
    @property
    def language(self) -> str | None:
        """The language tag of the text (``"fr-FR"``), or ``None`` when inherited. A malformed tag raises ``ValueError``."""
    @language.setter
    def language(self, value: str | None) -> None: ...
    @property
    def language_east_asia(self) -> str | None:
        """The language tag of East Asian text, ``None`` when inherited."""
    @language_east_asia.setter
    def language_east_asia(self, value: str | None) -> None: ...
    @property
    def language_bidi(self) -> str | None:
        """The language tag of right-to-left text, ``None`` when inherited."""
    @language_bidi.setter
    def language_bidi(self, value: str | None) -> None: ...
    @property
    def name_east_asia(self) -> str | None:
        """The font name used for East Asian characters, ``None`` when inherited. Also set by ``name``."""
    @name_east_asia.setter
    def name_east_asia(self, value: str | None) -> None: ...
    @property
    def name_complex_script(self) -> str | None:
        """The font name used for complex-script characters (Arabic, Hebrew), ``None`` when inherited. Also set by
        ``name``.
        """
    @name_complex_script.setter
    def name_complex_script(self, value: str | None) -> None: ...
    @property
    def character_spacing(self) -> _shared.Length | None:
        """The extra space between characters as a ``Length`` (EMU); a negative value condenses. ``None`` when inherited."""
    @character_spacing.setter
    def character_spacing(self, value: int | None) -> None: ...
    @property
    def name(self) -> str | None:
        """The Latin font name written on the run (or style), or ``None`` when it is inherited. Assigning also sets the
        East Asian and complex-script names; ``None`` clears the direct value.
        """
    @name.setter
    def name(self, value: str | None) -> None: ...
    @property
    def size(self) -> _shared.Length | None:
        """The font size as a ``Length`` (EMU; ``.pt`` for points), or ``None`` when inherited. Word stores half-points,
        so the size is cut to the half-point (``Pt(11.2)`` reads back 11 pt). Assign a length (``Pt(11)``). A bare
        nonzero integer (EMU) too small to make a half-point raises ``ValueError``, while a ``Length`` is taken as
        given: ``Emu(10)`` is accepted and reads back 0.
        """
    @size.setter
    def size(self, value: int | None) -> None: ...
    @property
    def color(self) -> ColorFormat:
        """The ``ColorFormat`` of the text colour: ``rgb``, ``type`` and ``theme_color``. Assigning a colour to
        ``font.color`` is a shortcut for ``font.color.rgb = ...``, and ``None`` removes the colour.
        """
    @color.setter
    def color(self, value: _shared.RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def bold(self) -> bool | None:
        """Whether the text is bold: ``True``, ``False``, or ``None`` when inherited. Assigning ``None`` clears the
        direct value so the style's applies again.
        """
    @bold.setter
    def bold(self, value: bool | None) -> None: ...
    @property
    def italic(self) -> bool | None:
        """Whether the text is italic: ``True``, ``False``, or ``None`` when inherited. Assigning ``None`` clears the
        direct value.
        """
    @italic.setter
    def italic(self, value: bool | None) -> None: ...
    @property
    def underline(self) -> bool | _text.WD_UNDERLINE | None:
        """The underline: ``True`` for a single line, ``False`` for none, a ``WD_UNDERLINE`` member for any other kind,
        or ``None`` when inherited. Assign a ``bool``, a member or ``None``.

        Every Word underline style is kept as written in the file.
        """
    @underline.setter
    def underline(self, value: bool | _text.WD_UNDERLINE | None) -> None: ...
    @property
    def strike(self) -> bool | None:
        """Whether the text is struck through, ``None`` when inherited."""
    @strike.setter
    def strike(self, value: bool | None) -> None: ...
    @property
    def highlight(self) -> _Literal[
        "black", "blue", "cyan", "darkBlue", "darkCyan", "darkGray", "darkGreen",
        "darkMagenta", "darkRed", "darkYellow", "green", "lightGray", "magenta",
        "none", "red", "white", "yellow",
    ] | None:
        """The highlight as Word's colour name (``"yellow"``, ``"green"``, ..., ``"none"``), or ``None`` when inherited.
        Assign a name from that list, else ``ValueError``.
        """
    @highlight.setter
    def highlight(self, value: _Literal[
        "black", "blue", "cyan", "darkBlue", "darkCyan", "darkGray", "darkGreen",
        "darkMagenta", "darkRed", "darkYellow", "green", "lightGray", "magenta",
        "none", "red", "white", "yellow",
    ] | None) -> None: ...
    @property
    def shading(self) -> _shared.RGBColor | _Literal["auto"] | None:
        """The background fill behind the text as an ``RGBColor``, ``"auto"``, or ``None`` when there is none. Assign a
        colour, ``"auto"`` or ``None``.
        """
    @shading.setter
    def shading(self, value: _shared.RGBColor | tuple[int, int, int] | str | None) -> None: ...


@_final
class TabStop:
    """An owned read-only snapshot. It has no mutable child-position identity."""

    @property
    def position(self) -> _shared.Length:
        """The position of the stop from the left margin, a ``Length`` (EMU). Read-only."""
    @property
    def alignment(self) -> _text.WD_TAB_ALIGNMENT:
        """The alignment of text at the stop, a ``WD_TAB_ALIGNMENT`` member. Read-only: delete the stop and add another
        to change it.
        """
    @alignment.setter
    def alignment(self, value: _text.WD_TAB_ALIGNMENT) -> None: ...
    @property
    def leader(self) -> _text.WD_TAB_LEADER:
        """The leader drawn up to the stop, a ``WD_TAB_LEADER`` member (``SPACES`` when there is none). Read-only."""


@_final
class TabStops:
    """The direct tab stops of a paragraph, from ``paragraph.paragraph_format.tab_stops``, kept in position order. It
    supports ``len``, indexing by position in that order, iteration and ``del tabs[i]``; each item is a read-only
    ``TabStop`` snapshot.
    """

    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> TabStop: ...
    def __delitem__(self, index: int, /) -> None: ...
    def __iter__(self) -> _Iterator[TabStop]: ...
    def add_tab_stop(self, position: _shared.Length | int,
                     alignment: _text.WD_TAB_ALIGNMENT | _Literal[0] = ...,
                     leader: _text.WD_TAB_LEADER | None = ...) -> TabStop:
        """Add a stop at ``position`` (a ``Length``; a bare integer is EMU) and return it. ``alignment`` is a
        ``WD_TAB_ALIGNMENT`` member (left by default) and ``leader`` a ``WD_TAB_LEADER`` member or ``None``. A second
        stop at an existing position raises ``ValueError``.
        """
    def clear_all(self) -> None:
        """Remove every direct tab stop of the paragraph."""


@_final
class ParagraphFormat:
    """The paragraph formatting of a ``Paragraph``: a live view whose properties read the direct value, ``None`` when it
    is inherited, and write it (``None`` clears it).
    """

    def set_border(self, edge: _Literal["top", "bottom", "left", "right", "between", "bar"],
                   style: _BorderStyle, *, size: int,
                   color: _shared.RGBColor | tuple[int, int, int] | str) -> None:
        """Set one border of the paragraph. ``style`` is ``"none"``, ``"single"``, ``"thick"``, ``"double"``,
        ``"dotted"``, ``"dashed"``, ``"dotDash"`` or ``"wave"``; ``size`` is in eighths of a point; ``color`` an
        ``RGBColor``, a hex string or an ``(r, g, b)`` triple. ``edge`` is as ``border`` takes it.
        """
    def border(self, edge: _Literal["top", "bottom", "left", "right", "between", "bar"]
               ) -> tuple[str, int | None, _shared.RGBColor | str | None] | None:
        """The paragraph border of one edge as ``(style, size, color)``, or ``None`` when the paragraph sets none;
        ``size`` is in eighths of a point. ``edge`` is ``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"between"``
        or ``"bar"``, else ``ValueError``.
        """
    def clear_border(self, edge: _Literal["top", "bottom", "left", "right", "between", "bar"]) -> None:
        """Remove the border of one edge (``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"between"`` or ``"bar"``)."""
    def clear_borders(self) -> None:
        """Remove every border of the paragraph."""
    @property
    def shading(self) -> _shared.RGBColor | _Literal["auto"] | None:
        """The background fill of the paragraph as an ``RGBColor``, ``"auto"``, or ``None`` when there is none. Assign a
        colour or ``None``.
        """
    @shading.setter
    def shading(self, value: _shared.RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def outline_level(self) -> int | None:
        """The outline level from 0 to 9, ``None`` when inherited. Assigning another number raises ``ValueError``."""
    @outline_level.setter
    def outline_level(self, value: int | None) -> None: ...
    @property
    def rtl(self) -> bool | None:
        """Whether the paragraph runs right to left, ``None`` when inherited."""
    @rtl.setter
    def rtl(self, value: bool | None) -> None: ...
    @property
    def tab_stops(self) -> TabStops:
        """The ``TabStops`` of the paragraph: ``add_tab_stop(position, alignment, leader)`` keeps position order, ``del
        tab_stops[i]`` and ``clear_all()`` remove, and a stop is read-only.
        """
    def __new__(cls, *, _private: _Never) -> ParagraphFormat: ...
    @property
    def alignment(self) -> _text.WD_ALIGN_PARAGRAPH | None:
        """The paragraph alignment as a ``WD_ALIGN_PARAGRAPH`` member, or ``None`` when inherited. Assign a member, or
        ``None`` to clear the direct value.
        """
    @alignment.setter
    def alignment(self, value: _text.WD_ALIGN_PARAGRAPH | None) -> None: ...
    @property
    def space_before(self) -> _shared.Length | None:
        """The space above the paragraph as a ``Length`` (EMU), or ``None`` when inherited. Assign a length or ``None``."""
    @space_before.setter
    def space_before(self, value: int | None) -> None: ...
    @property
    def space_after(self) -> _shared.Length | None:
        """The space below the paragraph as a ``Length`` (EMU), or ``None`` when inherited. Assign a length or ``None``."""
    @space_after.setter
    def space_after(self, value: int | None) -> None: ...
    @property
    def left_indent(self) -> _shared.Length | None:
        """The indent from the left margin as a ``Length`` (EMU), negative to pull into the margin; ``None`` when
        inherited.
        """
    @left_indent.setter
    def left_indent(self, value: int | None) -> None: ...
    @property
    def right_indent(self) -> _shared.Length | None:
        """The indent from the right margin as a ``Length`` (EMU); ``None`` when inherited."""
    @right_indent.setter
    def right_indent(self, value: int | None) -> None: ...
    @property
    def first_line_indent(self) -> _shared.Length | None:
        """The indent of the first line relative to ``left_indent`` as a ``Length`` (EMU): positive indents it, negative
        makes a hanging indent. ``None`` when inherited.
        """
    @first_line_indent.setter
    def first_line_indent(self, value: int | None) -> None: ...
    @property
    def line_spacing(self) -> _shared.Length | float | None:
        """The line spacing: a ``float`` is a multiple of the line (``1.15``, ``2.0``), a ``Length`` is an exact height
        (an imported at-least spacing reads as a length and stays at-least until assigned). ``None`` when inherited.
        Assign a number for a multiple, a length for an exact height; a ``bool`` raises ``TypeError``.
        """
    @line_spacing.setter
    def line_spacing(self, value: int | float | None) -> None: ...
    @property
    def keep_with_next(self) -> bool | None:
        """Whether the paragraph stays on the same page as the next one, ``None`` when inherited."""
    @keep_with_next.setter
    def keep_with_next(self, value: bool | None) -> None: ...
    @property
    def keep_together(self) -> bool | None:
        """Whether the lines of the paragraph stay on one page, ``None`` when inherited."""
    @keep_together.setter
    def keep_together(self, value: bool | None) -> None: ...
    @property
    def page_break_before(self) -> bool | None:
        """Whether the paragraph starts a new page, ``None`` when inherited."""
    @page_break_before.setter
    def page_break_before(self, value: bool | None) -> None: ...
    @property
    def widow_control(self) -> bool | None:
        """Whether a single line of the paragraph is kept from being left alone at the top or bottom of a page, ``None``
        when inherited.
        """
    @widow_control.setter
    def widow_control(self, value: bool | None) -> None: ...


@_final
class Table:
    """One table, reached from ``Document.tables``, ``Document.add_table`` or ``Cell.tables``. A live handle: it raises
    ``StaleElementError`` once an edit has retired it, except that structural edits of its own rows and columns keep
    the ``Table`` valid and retire its rows and cells.
    """

    def add_column(self, width: int) -> _Never:
        """Not modelled: raises ``NotImplementedError`` naming ``insert_column`` and ``set_column_width``."""
    @property
    def columns(self) -> _Never:
        """Not modelled: raises ``NotImplementedError`` naming ``column_count``."""
    @property
    def column_count(self) -> int:
        """The number of columns of the table grid (what python-docx's ``len(table.columns)`` gives; ``columns`` itself
        raises).
        """
    @property
    def element(self) -> Table:
        """This table itself, for python-docx code that reads ``.element``."""
    @property
    def xml(self) -> str:
        """The ``w:tbl`` element as an XML string, with the namespace declarations it needs. A table in the body
        serializes alone.
        """
    def replace_xml(self, xml: str) -> None:
        """Replace this table's XML with ``xml``, a ``w:tbl`` element. The ``Table`` stays valid; the rows, cells and
        paragraphs read before the call are retired. Raises ``XmlError`` (also a ``ValueError``) when the XML is not
        well formed or holds a character XML cannot carry. The other refusals are those of ``Paragraph.replace_xml``.
        """
    def __new__(cls, *, _private: _Never) -> Table: ...
    @property
    def rows(self) -> RowCollection:
        """The rows of the table, a sequence of ``Row`` indexed from 0 (negative indexes count from the end)."""
    def cell(self, row: int, col: int) -> Cell:
        """The ``Cell`` at ``row`` and ``col``, both zero-based, negative counted from the end. ``col`` counts the cells
        of that row, so a merged cell is one cell and a row with merges has fewer than ``column_count``.
        ``IndexError`` when either is out of range.
        """
    @property
    def style(self) -> str | None:
        """The table style's ID, the string the setter accepts back (it also takes the name); ``style_name`` is its
        display name.
        """
    @property
    def style_name(self) -> str | None:
        """The display name of the table style, ``None`` when the table has no style or the style has no name."""
    @style.setter
    def style(self, value: str) -> None: ...
    @property
    def indent(self) -> _shared.Length | None:
        """The indent of the table from the left margin as a ``Length`` (EMU); a negative value pulls the table into the
        margin. ``None`` when not set; assigning ``None`` removes it.
        """
    @indent.setter
    def indent(self, value: int | None) -> None: ...
    @property
    def alignment(self) -> _table.WD_TABLE_ALIGNMENT | None:
        """The alignment of the table between the margins, as a ``WD_TABLE_ALIGNMENT`` member, or ``None`` when it is
        inherited. Assign a member, or ``None`` to clear it.
        """
    @alignment.setter
    def alignment(self, value: _table.WD_TABLE_ALIGNMENT) -> None: ...
    @property
    def width(self) -> _shared.Length | None:
        """The preferred width of the table as a ``Length`` (EMU), or ``None`` when it is not a fixed width (automatic or
        percentage). Assign a length.
        """
    @width.setter
    def width(self, value: int) -> None: ...
    def set_borders(self, style: _BorderStyle, *, size: int, color: _shared.RGBColor | tuple[int, int, int] | str) -> None:
        """Set all six edges of the table (the outer four and the two inside lines) to the same ``style``, ``size``
        (eighths of a point) and ``color``, as ``set_border`` takes them.
        """
    def set_border(
        self, edge: _BorderEdge, style: _BorderStyle, *, size: int, color: _shared.RGBColor | tuple[int, int, int] | str
    ) -> None:
        """Set one table edge without touching the others. ``style`` is ``"none"``, ``"single"``, ``"thick"``,
        ``"double"``, ``"dotted"``, ``"dashed"``, ``"dotDash"`` or ``"wave"``; ``size`` is in eighths of a point;
        ``color`` an ``RGBColor``, a hex string or an ``(r, g, b)`` triple. ``ValueError`` for an unknown edge, style
        or colour.
        """
    def border(self, edge: _BorderEdge) -> tuple[str, int | None, _shared.RGBColor | _Literal["auto"] | None] | None:
        """The explicit border of one table edge as ``(style, size, color)``, or ``None`` when the table does not set it.
        ``edge`` is ``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"insideH"`` or ``"insideV"``; ``size`` is in
        eighths of a point and ``color`` an ``RGBColor`` or ``"auto"``. ``ValueError`` for another edge.
        """
    @property
    def cell_margins(self) -> _Margins | None:
        """The default cell margins of the table as ``(top, right, bottom, left)`` ``Length`` values (EMU), or ``None``
        when the table sets none. A cell's own ``margins`` win over them.
        """
    def set_cell_margins(self, *, top: int, right: int, bottom: int, left: int) -> None:
        """Set the default cell margins of the table. The four lengths are required, keyword-only, and written in twips
        (a bare integer is EMU: build them with ``Pt``, ``Twips`` or ``Cm``).
        """
    @property
    def grid_widths(self) -> tuple[_shared.Length, ...]:
        """The width of each grid column as a tuple of ``Length`` (EMU), in column order. Assign a sequence of lengths to
        change them.
        """
    @grid_widths.setter
    def grid_widths(self, value: _Sequence[int]) -> None: ...
    def set_column_width(self, column: int, width: int) -> None:
        """Set the width of grid column ``column`` (zero-based) and of every cell that covers it, keeping the table grid
        in step. A cell that spans several columns gets the sum of their widths. ``width`` is a ``Length`` or a bare
        integer EMU; ``IndexError`` for a column out of range, ``ValueError`` for a negative width.
        """
    def set_cell_grid_span(self, row: int, col: int, span: int | None) -> None:
        """Set how many grid columns the cell at (``row``, ``col``) spans, as ``Cell.merge`` does: widening takes the
        empty cells to its right, a formatted empty cell included (a cell that cannot be taken raises), and narrowing
        gives cells back. ``None`` or ``1`` removes the span. Retires the table's rows and cells.
        """
    def set_cell_vertical_merge(
        self, row: int, col: int, merge: _Literal["restart", "continue"] | None
    ) -> None:
        """Set the vertical merge of the cell at (``row``, ``col``): ``"restart"`` starts a merged run, ``"continue"``
        continues the one above, ``None`` clears it. The whole merge topology is checked first, and a column left
        inconsistent raises. The table, its rows and its cells stay valid.
        """
    def add_row(self) -> Row:
        """Append a row. Under a tracked changes session it is written as inserted (body tables only).

        Each new cell takes the paragraph formatting and the paragraph-mark formatting of the cell it copies, and not
        its list numbering.
        """
    def insert_column(self, index: int, *, before: bool = True) -> None:
        """Insert a column before (default) or after grid column ``index``, copying the width and the cell formatting of
        that column. The new cells take the paragraph formatting and the paragraph-mark formatting of the cells they
        copy, and not their list numbering. A merged cell that spans the boundary grows by one column. ``IndexError``
        when ``index`` is not a grid column; the table is unchanged on error. Retires the table's rows and cells.
        """
    def delete_column(self, index: int) -> None:
        """Delete grid column ``index`` from every row, narrowing the merged cells that span it; ``DocxError`` when
        ``index`` is out of range. Retires the table's rows and cells.
        """
    @property
    def autofit(self) -> bool:
        """Whether the columns resize to their content. ``False`` means the table has a fixed layout; a table that names
        no layout is autofit. Assign a ``bool``.
        """
    @autofit.setter
    def autofit(self, value: bool) -> None: ...
    @property
    def first_row(self) -> bool:
        """Whether the table style's first-row conditional format applies (the ``w:tblLook`` flag). Assign a ``bool``."""
    @first_row.setter
    def first_row(self, value: bool) -> None: ...
    @property
    def last_row(self) -> bool:
        """Whether the table style's last-row conditional format applies. Assign a ``bool``."""
    @last_row.setter
    def last_row(self, value: bool) -> None: ...
    @property
    def first_column(self) -> bool:
        """Whether the table style's first-column conditional format applies. Assign a ``bool``."""
    @first_column.setter
    def first_column(self, value: bool) -> None: ...
    @property
    def last_column(self) -> bool:
        """Whether the table style's last-column conditional format applies. Assign a ``bool``."""
    @last_column.setter
    def last_column(self, value: bool) -> None: ...
    @property
    def banded_rows(self) -> bool:
        """Whether the table style's banded-row format applies (alternate rows shaded). Assign a ``bool``."""
    @banded_rows.setter
    def banded_rows(self, value: bool) -> None: ...
    @property
    def banded_columns(self) -> bool:
        """Whether the table style's banded-column format applies. Assign a ``bool``."""
    @banded_columns.setter
    def banded_columns(self, value: bool) -> None: ...
    def clone_row(self, index: int, at: int | None = None) -> Row:
        """Copy row ``index`` to ``at`` (after it by default). Under a tracked changes session the copy is written as
        inserted (body tables only).
        """
    def remove_row(self, index: int) -> None:
        """Remove row ``index``; a comment inside the row goes with it. Under a tracked changes session the row stays,
        written as removed, and still counts in ``rows`` until the revisions are resolved (body tables only; a row
        holding a revision is refused).
        """


@_final
class TableCollection:
    """The tables of the document body, a sequence of ``Table`` indexed from 0 (negative from the end)."""

    def __new__(cls, *, _private: _Never) -> TableCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Table: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Table]: ...
    def __iter__(self) -> _Iterator[Table]: ...


@_final
class Row:
    """One row of a ``Table``, reached from ``Table.rows``. A live handle: it raises ``StaleElementError`` once an edit
    has retired it.
    """

    def __new__(cls, *, _private: _Never) -> Row: ...
    @property
    def cells(self) -> CellCollection:
        """The cells of the row, a sequence of ``Cell``. A merged cell appears once, so the row can have fewer cells than
        ``Table.column_count``: use ``cells[-1]`` for the last column.
        """
    # height and height_rule read None for a w:trHeight with an auto rule,
    # which python-docx reads as its value and AUTO, or with no value.
    # Assigning a height keeps the rule of an exact height and writes a
    # minimum otherwise, so an auto rule, or an exact rule without a value,
    # becomes a minimum.
    @property
    def height(self) -> _shared.Length | None:
        """The row height as a ``Length`` (EMU), or ``None`` when the row sets none. Read ``height_rule`` for whether it
        is exact or a minimum.
        """
    @height.setter
    def height(self, value: int) -> None: ...
    @property
    def height_rule(self) -> _table.WD_ROW_HEIGHT_RULE | None:
        """How ``height`` applies, as a ``WD_ROW_HEIGHT_RULE`` member: ``EXACTLY`` or ``AT_LEAST``. ``None`` when the row
        sets no height.
        """
    @height_rule.setter
    def height_rule(self, value: _table.WD_ROW_HEIGHT_RULE) -> None: ...
    @property
    def cant_split(self) -> bool | None:
        """Whether the row is kept on one page instead of splitting across a page break. ``None`` when the row does not
        say. Assign a ``bool``.
        """
    @cant_split.setter
    def cant_split(self, value: bool | None) -> None: ...
    @property
    def is_header(self) -> bool | None:
        """Whether the row repeats at the top of each page (a table header row). ``None`` when the row does not say;
        ``False`` when it says no. Assign a ``bool``.
        """
    @is_header.setter
    def is_header(self, value: bool | None) -> None: ...


@_final
class RowCollection:
    """The rows of a ``Table``, a sequence of ``Row`` indexed from 0 (negative from the end)."""

    def __new__(cls, *, _private: _Never) -> RowCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Row: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Row]: ...
    def __iter__(self) -> _Iterator[Row]: ...


@_final
class Cell:
    """One cell of a ``Table``, reached from ``Table.cell(row, col)`` or ``Row.cells``. A live handle: it raises
    ``StaleElementError`` once an edit has retired it, so re-fetch it from the table after a structural edit.
    """

    @property
    def element(self) -> Cell:
        """This cell itself, for python-docx code that reads ``.element``."""
    @property
    def xml(self) -> str:
        """The ``w:tc`` element of the cell as an XML string, with the namespace declarations it needs."""
    def replace_xml(self, xml: str) -> None:
        """Replace this cell's XML with ``xml``, a ``w:tc`` element. The ``Cell`` stays valid; the paragraphs and tables
        read from it before the call are retired. Raises ``XmlError`` (also a ``ValueError``) for XML that is not well
        formed. A cell left without a paragraph gets an empty one; the other refusals are those of
        ``Paragraph.replace_xml``.
        """
    def add_picture(self, data: bytes | _Path | _BinaryIO, filename: str | None = None, width: int | None = None, height: int | None = None, *, options: PictureOptions | None = None) -> Picture:
        """Add an inline picture at the end of the cell, in a new paragraph, and return it as a ``Picture``. ``data`` is
        the bytes, a path or a binary stream of the image; ``width`` and ``height`` are lengths in EMU, both or
        neither (neither uses the image's own size). ``options`` is a ``PictureOptions``.
        """
    def __new__(cls, *, _private: _Never) -> Cell: ...
    def replace_text(
        self, old: str, new: str, *, expect: int | None = None
    ) -> int:
        """Replace literal text in this cell and its supported nested descendants. Returns the number of replacements.

        When ``expect`` is given and the count differs, ``ReplacementCountError`` is raised and nothing changes. A
        match across the edge of a content control, a tracked insertion, a smart tag, a custom XML element or a field,
        or in the result of a complex field, cannot be edited: it raises ``DocxError`` naming the match and why, and
        nothing changes. There is no ``allow_unreached`` here; ``Document.replace_all`` with ``allow_unreached=True``
        leaves such a match and replaces the others.
        """
    @property
    def text(self) -> str:
        """The text of the cell's paragraphs, joined with ``"\\n"``, as the paragraphs read it with tracked changes
        accepted. Assigning sets the text of the first paragraph and leaves the other paragraphs as they are (a
        character XML cannot carry raises ``XmlError``); it retires the paragraph and run handles of the cell and the
        story items.
        """
    @text.setter
    def text(self, value: str) -> None: ...
    @property
    def paragraphs(self) -> CellParagraphCollection:
        """The paragraphs of the cell, a sequence of ``Paragraph``; a paragraph of a table nested in the cell is not in
        it (see ``Cell.tables``).
        """
    @property
    def tables(self) -> tuple[Table, ...]:
        """The tables of the cell, those written in its block content controls too."""
    def add_table(self, rows: int, cols: int) -> Table:
        """Append a table of ``rows`` by ``cols`` at the end of the cell, as wide as the cell, and return it. Retires
        what the cell held before.
        """
    def merge(self, other: Cell) -> Cell:
        """Merge this cell with ``other`` (the rectangle between the two cells) and return the merged ``Cell``, which
        keeps the paragraphs of every cell it took. A cell that holds one empty paragraph adds no blank paragraph, also
        when the paragraph carries formatting such as an alignment; a paragraph with a tracked mark or a tracked
        property change counts as content and is kept. Raises ``ValueError`` for
        a cell of another document, ``DocxError`` when a merged paragraph holds section properties. Retires the
        table's rows and cells.
        """
    def split(self) -> None:
        """Split a merged cell back into single cells: a horizontal span becomes one cell per grid column and a vertical
        merge ends. Does nothing for a cell that is not merged. Retires the table's rows and cells.
        """
    def add_paragraph(self, text: str = "") -> Paragraph:
        """Append a paragraph with ``text`` at the end of the cell and return it. Retires what the cell held before."""
    @property
    def width(self) -> _shared.Length | None:
        """The width written on the cell as a ``Length`` (EMU), or ``None`` when it has none. Assigning writes the cell
        width, not the table grid: use ``Table.set_column_width`` for the grid.
        """
    @width.setter
    def width(self, value: int) -> None: ...
    @property
    def vertical_alignment(self) -> _table.WD_CELL_VERTICAL_ALIGNMENT | None:
        """The vertical alignment of the content, as a ``WD_CELL_VERTICAL_ALIGNMENT`` member, or ``None`` when inherited.
        Assign a member, or ``None`` to clear it.
        """
    @vertical_alignment.setter
    def vertical_alignment(self, value: _table.WD_CELL_VERTICAL_ALIGNMENT) -> None: ...
    @property
    def grid_span(self) -> int:
        """The number of grid columns the cell spans, ``1`` for a cell that does not span."""
    @property
    def vertical_merge(self) -> _Literal["restart", "continue"] | None:
        """The vertical merge state: ``"restart"`` for the first cell of a merged run, ``"continue"`` for a cell merged
        into the one above, ``None`` for no vertical merge.
        """
    @property
    def shading(self) -> _shared.RGBColor | _Literal["auto"] | None:
        """The background fill of the cell as an ``RGBColor``, ``"auto"`` for the automatic fill, or ``None`` when there
        is none. Assign a colour (an ``RGBColor``, a hex string or an ``(r, g, b)`` triple), or ``None`` to remove the
        fill.
        """
    @shading.setter
    def shading(self, value: _shared.RGBColor | tuple[int, int, int] | str) -> None: ...
    def border(self, edge: _BorderEdge) -> tuple[str, int | None, _shared.RGBColor | _Literal["auto"] | None] | None:
        """The explicit border of one edge of this cell as ``(style, size, color)``, or ``None`` when the cell does not
        set it. ``edge`` is ``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"insideH"`` or ``"insideV"``; ``size``
        is in eighths of a point. ``ValueError`` for another edge.
        """
    def set_border(
        self, edge: _BorderEdge, style: _BorderStyle, *, size: int, color: _shared.RGBColor | tuple[int, int, int] | str
    ) -> None:
        """Set one border of this cell without touching the others. ``style`` is ``"none"``, ``"single"``, ``"thick"``,
        ``"double"``, ``"dotted"``, ``"dashed"``, ``"dotDash"`` or ``"wave"``; ``size`` is in eighths of a point;
        ``color`` an ``RGBColor``, a hex string or an ``(r, g, b)`` triple. ``ValueError`` for an unknown edge, style
        or colour.
        """
    @property
    def margins(self) -> _Margins | None:
        """The margins of this cell as ``(top, right, bottom, left)`` ``Length`` values (EMU), or ``None`` when the cell
        sets none; they win over ``Table.cell_margins``.
        """
    def set_margins(self, *, top: int, right: int, bottom: int, left: int) -> None:
        """Set the margins of this cell. The four lengths are required, keyword-only, and written in twips (a bare
        integer is EMU: build them with ``Pt``, ``Twips`` or ``Cm``).
        """


@_final
class CellCollection:
    """The cells of a ``Row``, a sequence indexed from 0. A merged cell appears once."""

    def __new__(cls, *, _private: _Never) -> CellCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Cell: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Cell]: ...
    def __iter__(self) -> _Iterator[Cell]: ...


@_final
class CellParagraphCollection:
    """The paragraphs of a ``Cell``, a sequence of ``Paragraph`` indexed from 0 (negative from the end)."""

    def __new__(cls, *, _private: _Never) -> CellParagraphCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Paragraph: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Paragraph]: ...
    def __iter__(self) -> _Iterator[Paragraph]: ...

_JsonValue = None | bool | int | float | str | list["_JsonValue"] | dict[str, "_JsonValue"]

@_final
class HtmlDiagnostic:
    """One report of HTML or Markdown content that was not carried over by ``Document.from_html``,
    ``Document.open_html``, ``Document.from_markdown``, ``Document.open_markdown`` or ``Document.insert_html``.
    Read-only snapshot data.
    """

    @property
    def location(self) -> str:
        """Where in the HTML input the loss happened, as a path such as ``html/body/p[1]/blink[1]``."""
    @property
    def message(self) -> str:
        """What was not carried over, as a stable description."""
    @property
    def property(self) -> str | None:
        """The CSS property that was not carried over, or ``None`` when the diagnostic is not about a property."""

@_final
class OdtDiagnostic:
    """One report of content that ODT could not keep, in ``OdtExportResult.diagnostics``."""

    def __new__(cls) -> _Never: ...
    @property
    def path(self) -> str:
        """Where in the source document the content sits, for example ``body[0]/pPr``."""
    @property
    def message(self) -> str:
        """What was dropped, as a stable description."""

@_final
class RtfDiagnostic:
    """One report of content that RTF could not keep, in ``RtfExportResult.diagnostics``."""

    def __new__(cls) -> _Never: ...
    @property
    def offset(self) -> int:
        """A number that identifies the location of the diagnostic. In the diagnostics of ``Document.to_rtf`` it is
        derived from ``destination``: it is not a byte offset into the RTF output.
        """
    @property
    def destination(self) -> str | None:
        """The location in the document of the content that RTF could not keep, as a path. ``None`` when there is none."""
    @property
    def message(self) -> str:
        """What was dropped, as a stable description."""

@_final
class EpubDiagnostic:
    """One report of content that EPUB could not keep exactly, in ``EpubExportResult.diagnostics``."""

    def __new__(cls) -> _Never: ...
    @property
    def path(self) -> str:
        """Where in the source document the content sits, for example ``body[0]/properties/style``."""
    @property
    def message(self) -> str:
        """What could not be kept, as a stable description."""

@_final
class TextDiagnostic:
    """One report that accompanies a ``TextReport``, in ``TextReport.diagnostics``."""

    def __new__(cls) -> _Never: ...
    @property
    def message(self) -> str:
        """Why part of the text could not be read, as a stable description."""

@_final
class BodyLine:
    """What one body index prints in ``text()``, without its final newline."""
    def __new__(cls) -> _Never: ...
    @property
    def body_index(self) -> int:
        """The direct body index of the line, as the rest of the API counts them. For paragraphs that join (a tracked
        deleted mark), the index of the last of them.
        """
    @property
    def first_index(self) -> int:
        """Below ``body_index`` only for paragraphs that join (a tracked deleted mark); a range naming any of them reads
        the line.
        """
    @property
    def kind(self) -> _Literal["paragraph", "table", "content-control"]:
        """What the line is: ``"paragraph"``, ``"table"`` or ``"content-control"``."""
    @property
    def style(self) -> str | None:
        """The paragraph style id; None for a table, a content control or a paragraph without one."""
    @property
    def text(self) -> str:
        """The accepted-view text of the line, without its final newline. A table or content control keeps one ``\\n``
        between its lines.
        """

@_final
class OutlineEntry:
    """One heading of the body."""

    def __new__(cls) -> _Never: ...
    @property
    def body_index(self) -> int:
        """The direct body index of the heading paragraph, or of the block content control that wraps it."""
    @property
    def level(self) -> int:
        """The heading level, from 1 to 9."""
    @property
    def style(self) -> str | None:
        """The paragraph style id of the heading, or ``None`` when it names none."""
    @property
    def text(self) -> str:
        """The accepted-view text of the heading, without any list number."""
    @property
    def page(self) -> int | None:
        """One-based physical page the heading starts on; None without a layout."""
    @property
    def displayed_page(self) -> int | None:
        """The page number shown there, after section restarts."""

@_final
class TextSelection:
    """The lines of a part of the body."""

    def __new__(cls) -> _Never: ...
    @property
    def region(self) -> tuple[int, int] | None:
        """The body indexes the range and the section leave to read; None when they share none."""
    @property
    def section(self) -> OutlineEntry | None:
        """The ``OutlineEntry`` of the heading that the ``section`` filter resolved to, or ``None`` when no section
        filter was given.
        """
    @property
    def matches(self) -> tuple[int, ...]:
        """A tuple of the body indexes that match the search, in order. Empty when no ``grep`` was given or nothing
        matched.
        """
    @property
    def groups(self) -> tuple[tuple[int, int], ...]:
        """The stretches of body indexes read, apart from each other; the region itself without a search."""
    @property
    def lines(self) -> tuple[BodyLine, ...]:
        """A tuple of ``BodyLine``, the lines of the body indexes that were read, in order."""

@_final
class ValidationFinding:
    """One result of ``Document.validate``, with a severity, the check that found it, where, and a message."""

    def __new__(cls) -> _Never: ...
    @property
    def severity(self) -> _Literal["error", "warning"]:
        """``"error"`` or ``"warning"``. A warning does not make the document invalid."""
    @property
    def kind(self) -> str:
        """The check that found it, a stable name such as ``"invalid_xml_child"`` (an element the schema does not allow
        there), ``"repeated_xml_child"``, ``"misplaced_xml_child"`` or ``"undefined_style"``.
        """
    @property
    def part(self) -> str | None:
        """The part the finding is in, such as ``"/word/document.xml"``, or ``None`` when it is about no one part."""
    @property
    def path(self) -> str | None:
        """The element the finding is about, from the part's root down, each name with its position among its
        parent's elements (``"/w:document[1]/w:body[1]/w:p[3]/w:br[2]"``), or ``None``. A name has the usual prefix
        of its namespace (``w``, ``m``, ``r``, ...) whatever prefix the part writes, else ``{uri}local``.
        """
    @property
    def message(self) -> str:
        """What was found, as a stable description."""

@_final
class FixedIssue:
    """One fault ``fix_file`` fixed, with the rewrite of the closed list that fixed it."""

    def __new__(cls) -> _Never: ...
    @property
    def kind(self) -> str:
        """The kind ``validate`` gives the fault, such as ``"repeated_xml_child"``."""
    @property
    def rewrite(self) -> _Literal["wrap_in_run", "drop_identical_copy"]:
        """The rewrite that fixed it: ``"wrap_in_run"`` or ``"drop_identical_copy"``."""
    @property
    def part(self) -> str:
        """The part the fault was in, such as ``"/word/document.xml"``."""
    @property
    def path(self) -> str:
        """The element the fault was, its ``ValidationFinding.path`` in the input."""
    @property
    def message(self) -> str:
        """What the rewrite did, one sentence."""

@_final
class LeftIssue:
    """One error ``validate`` still reports on the file ``fix_file`` wrote, and why no rewrite fixed it."""

    def __new__(cls) -> _Never: ...
    @property
    def kind(self) -> str:
        """The kind ``validate`` gives the issue."""
    @property
    def message(self) -> str:
        """The line ``oxoffice docx validate`` prints for it on the written file."""
    @property
    def reason(self) -> str:
        """Why it was left, one clause."""

@_final
class FixReport:
    """What ``fix_file`` did: the faults it fixed, then exactly the errors ``validate`` reports on the file it wrote.
    ``str(report)`` is one line per issue, as ``oxoffice docx validate --fix`` prints them.
    """

    def __new__(cls) -> _Never: ...
    @property
    def fixed(self) -> tuple[FixedIssue, ...]:
        """The faults fixed, as ``FixedIssue`` values, in the order of the parts and of the places in them."""
    @property
    def left(self) -> tuple[LeftIssue, ...]:
        """The errors ``validate`` reports on the written file, as ``LeftIssue`` values, in its order. Warnings do not
        make a document invalid and are not listed.
        """
    @property
    def valid(self) -> bool:
        """Whether nothing is left: ``validate`` passes the written file."""

@_final
class OdtExportResult:
    """What ``Document.to_odt`` returns: the ODT file and the losses of the conversion."""

    def __new__(cls) -> _Never: ...
    @property
    def bytes(self) -> bytes:
        """The ODT file, as ``bytes``."""
    @property
    def diagnostics(self) -> tuple[OdtDiagnostic, ...]:
        """A tuple of ``OdtDiagnostic``, one for each part of the content that ODT could not keep. Empty when nothing was
        lost.
        """

@_final
class RtfExportResult:
    """What ``Document.to_rtf`` returns: the RTF file and the losses of the conversion."""

    def __new__(cls) -> _Never: ...
    @property
    def bytes(self) -> bytes:
        """The RTF file, as ``bytes``."""
    @property
    def diagnostics(self) -> tuple[RtfDiagnostic, ...]:
        """A tuple of ``RtfDiagnostic``, one for each part of the content that RTF could not keep. Empty when nothing was
        lost.
        """

@_final
class EpubExportResult:
    """What ``Document.to_epub`` returns: the EPUB file and the losses of the conversion."""

    def __new__(cls) -> _Never: ...
    @property
    def bytes(self) -> bytes:
        """The EPUB file, as ``bytes``."""
    @property
    def diagnostics(self) -> tuple[EpubDiagnostic, ...]:
        """A tuple of ``EpubDiagnostic``, one for each part of the content that EPUB could not keep exactly. Empty when
        nothing was lost.
        """

@_final
class TextReport:
    """What ``Document.text_report`` returns: the text of the document in the accepted view, the scope it covers and the
    diagnostics. Read-only snapshot data.
    """

    def __new__(cls) -> _Never: ...
    @property
    def text(self) -> str:
        """The text of the document as ``oxoffice docx text`` prints it."""
    @property
    def scope(self) -> _Literal["main", "partial", "all-supported-stories"]:
        """Which stories the text covers: ``"all-supported-stories"``, ``"partial"`` when a story part was left out (see
        ``diagnostics``), or ``"main"`` when the other stories cannot be read at all.
        """
    @property
    def revision_view(self) -> _Literal["accepted"]:
        """The revision view the text is in, always ``"accepted"``: tracked insertions in, deletions out."""
    @property
    def diagnostics(self) -> tuple[TextDiagnostic, ...]:
        """A tuple of ``TextDiagnostic``, for the stories whose text could not be read. Empty when all were read."""

@_final
class ValidationReport:
    """What ``Document.validate`` returns: the findings, in document order. Read-only snapshot data."""

    def __new__(cls) -> _Never: ...
    @property
    def findings(self) -> tuple[ValidationFinding, ...]:
        """A tuple of ``ValidationFinding``, in document order."""
    @property
    def is_valid(self) -> bool:
        """``True`` when no finding has the severity ``"error"``. Warnings do not invalidate a document."""

def validate_bytes(data: bytes) -> ValidationReport: ...
def validate_file(path: _Path) -> ValidationReport: ...
def fix_file(input: _Path, output: _Path) -> FixReport: ...
def diff_json(old: object, new: object, form: bool = False) -> str: ...

@_final
class CustomFileTime:
    """One text field of the native core-properties model."""

    def __new__(cls, value: str) -> CustomFileTime: ...
    @property
    def value(self) -> str:
        """The date as the RFC 3339 string given at construction, with an explicit timezone."""

@_final
class CustomProperty:
    """One custom document property, a read-only snapshot read from ``Document.custom_properties``."""

    def __new__(cls) -> _Never: ...
    @property
    def name(self) -> str | None:
        """The property name, or ``None`` when the file gives none."""
    @property
    def pid(self) -> int:
        """The property id, an ``int``. A property created by ``CustomProperties.set`` takes the smallest id of 2 or more
        that is not in use.
        """
    @property
    def fmtid(self) -> str:
        """The format id (GUID) of the property as a string. Properties made by ``CustomProperties.set`` use
        ``{D5CDD505-2E9C-101B-9397-08002B2CF9AE}``.
        """
    @property
    def type(self) -> _Literal["lpstr", "lpwstr", "i4", "r8", "bool", "filetime", "empty", "raw"]:
        """The stored value type as a string: ``"lpstr"`` or ``"lpwstr"`` (text), ``"i4"`` (integer), ``"r8"`` (float),
        ``"bool"``, ``"filetime"``, ``"empty"`` or ``"raw"``.
        """
    @property
    def value(self) -> str | int | float | bool | bytes | None:
        """The value: a ``str`` for text and ``filetime`` (an RFC 3339 string), an ``int``, a ``float``, a ``bool``,
        ``None`` for ``empty``, and ``bytes`` for ``raw``.
        """

@_final
class DefaultParagraphFormat:
    """The default paragraph spacing of the document, a read-only snapshot read from
    ``Document.default_paragraph_format``. Change it with ``Document.set_default_paragraph_format``.
    """

    def __new__(cls) -> _Never: ...
    @property
    def space_before(self) -> _shared.Length | None:
        """The default space before a paragraph as a ``Length``, or ``None`` when none is set."""
    @property
    def space_after(self) -> _shared.Length | None:
        """The default space after a paragraph as a ``Length``, or ``None`` when none is set."""
    @property
    def line_spacing(self) -> _shared.Length | float | None:
        """The default line spacing: a ``Length`` for an exact or at-least pitch, a ``float`` line multiple for the
        automatic rule (``1.0`` is single spacing), or ``None`` when none is set.
        """

@_final
class CustomProperties:
    """The custom document properties (``docProps/custom.xml``), read from ``Document.custom_properties``. It behaves
    like a mapping by name: ``props[name]``, ``props[name] = value``, ``del props[name]``, ``name in props`` and
    ``len(props)``; a missing name raises ``KeyError`` on read or delete. Iterating yields ``CustomProperty``
    snapshots.
    """

    def __new__(cls) -> _Never: ...
    def __len__(self) -> int: ...
    def __iter__(self) -> _Iterator[CustomProperty]: ...
    def __getitem__(self, name: str, /) -> CustomProperty: ...
    def items(self) -> tuple[tuple[str, CustomProperty], ...]:
        """A tuple of ``(name, CustomProperty)`` pairs in file order."""
    def __setitem__(self, name: str, value: str | int | float | bool | CustomFileTime, /) -> None: ...
    def __delitem__(self, name: str, /) -> None: ...
    def __contains__(self, name: str, /) -> bool: ...
    def get(self, name: str) -> CustomProperty | None:
        """The ``CustomProperty`` called ``name``, or ``None`` when there is none. It is a snapshot: it does not follow
        later changes.
        """
    def set(self, name: str, value: str | int | float | bool | CustomFileTime) -> None:
        """Create or overwrite the property ``name``. ``value`` is a ``str``, ``bool``, ``int`` (it must fit a signed
        32-bit integer, else ``OverflowError``), finite ``float`` or ``CustomFileTime``; another type raises
        ``TypeError``, and an empty name ``ValueError``.
        """
    def delete(self, name: str) -> bool:
        """Remove the property called ``name``. Returns ``True`` when it existed and ``False`` when it did not."""

@_final
class AppProperties:
    """The application properties of the package (``docProps/app.xml``), read from ``Document.app_properties``. A
    property the file does not hold reads as ``None``. The text fields can be assigned, and ``None`` clears one; the
    counts and flags are read-only.
    """

    def __new__(cls) -> _Never: ...
    @property
    def company(self) -> str | None:
        """Company name, or ``None``. Assignable text."""
    @company.setter
    def company(self, value: str | None) -> None: ...
    @property
    def manager(self) -> str | None:
        """Manager name, or ``None``. Assignable text."""
    @manager.setter
    def manager(self, value: str | None) -> None: ...
    @property
    def template(self) -> str | None:
        """Name of the template the document is based on, or ``None``. Assignable text."""
    @template.setter
    def template(self, value: str | None) -> None: ...
    @property
    def application(self) -> str | None:
        """Name of the application that wrote the file, or ``None``. Assignable text."""
    @application.setter
    def application(self, value: str | None) -> None: ...
    @property
    def application_version(self) -> str | None:
        """Version of the application that wrote the file, as the file stores it (text), or ``None``. Assignable text."""
    @application_version.setter
    def application_version(self, value: str | None) -> None: ...
    @property
    def presentation_format(self) -> str | None:
        """Stored presentation format, or ``None``. Assignable text."""
    @presentation_format.setter
    def presentation_format(self, value: str | None) -> None: ...
    @property
    def pages(self) -> int | None:
        """Page count the writing application stored, or ``None``. Read-only, and not recomputed from the content."""
    @property
    def words(self) -> int | None:
        """Word count the writing application stored, or ``None``. Read-only, and not recomputed from the content;
        ``Document.word_count`` counts the current text.
        """
    @property
    def characters(self) -> int | None:
        """Character count the writing application stored, without spaces, or ``None``. Read-only, and not recomputed
        from the content.
        """
    @property
    def characters_with_spaces(self) -> int | None:
        """Character count the writing application stored, spaces included, or ``None``. Read-only, and not recomputed
        from the content.
        """
    @property
    def lines(self) -> int | None:
        """Line count the writing application stored, or ``None``. Read-only, and not recomputed from the content."""
    @property
    def paragraphs(self) -> int | None:
        """Paragraph count the writing application stored, or ``None``. Read-only, and not recomputed from the content."""
    @property
    def slides(self) -> int | None:
        """Stored count of slides, or ``None``. Read-only; it belongs to presentations."""
    @property
    def notes(self) -> int | None:
        """Stored count of notes, or ``None``. Read-only."""
    @property
    def total_time(self) -> int | None:
        """Total editing time the writing application stored, or ``None``. Read-only, and not recomputed."""
    @property
    def hidden_slides(self) -> int | None:
        """Stored count of hidden slides, or ``None``. Read-only."""
    @property
    def multimedia_clips(self) -> int | None:
        """Stored count of multimedia clips, or ``None``. Read-only; it belongs to presentations and is rarely set in a
        Word file.
        """
    @property
    def scale_crop(self) -> bool | None:
        """Stored flag for how a thumbnail is scaled or cropped, or ``None``. Read-only."""
    @property
    def links_up_to_date(self) -> bool | None:
        """Stored flag that the links are up to date, or ``None``. Read-only."""
    @property
    def shared_document(self) -> bool | None:
        """Stored flag that the document is shared, or ``None``. Read-only."""
    @property
    def hyperlinks_changed(self) -> bool | None:
        """Stored flag that the hyperlinks were changed and need updating, or ``None``. Read-only."""

@_final
class FragmentConflictPolicy:
    """How content imported from another document is reconciled with the destination: whether equivalent styles,
    numbering definitions and related parts are reused or given a fresh identity. Start from
    ``FragmentConflictPolicy.reuse_equivalent()`` or ``FragmentConflictPolicy.rename_all()`` and adjust with the
    ``with_*`` methods, each of which returns a new policy.
    """

    def __new__(cls, *, _private: _Never) -> FragmentConflictPolicy: ...
    @staticmethod
    def reuse_equivalent() -> FragmentConflictPolicy:
        """Reuse equivalent dependencies and rename different ones. A default character, table or numbering style under
        an id the destination lacks (Word's localized Policepardfaut) takes the destination's default. A default
        paragraph style does when it is that default under another id; a different one is imported under its own id,
        no longer a default: the styles based on it and the text that names it keep its look, text that names no style
        takes the destination's default paragraph style and keeps the source's default font (every script) and size,
        written on its runs where the destination's differ; a theme font is written as the font the source's theme
        names.
        """
    @staticmethod
    def rename_all() -> FragmentConflictPolicy:
        """A fresh destination identity for every dependency, except a default style, which takes the destination's
        default as reuse_equivalent says.
        """
    def with_style_reuse(self, reuse: bool) -> FragmentConflictPolicy:
        """Return a policy that reuses equivalent style definitions of the destination when ``reuse`` is ``True``, or
        imports each under a fresh identity when ``False``. The policy it is called on does not change.
        """
    def with_numbering_reuse(self, reuse: bool) -> FragmentConflictPolicy:
        """Return a policy that reuses equivalent numbering definitions of the destination when ``reuse`` is ``True``, or
        imports each under a fresh identity when ``False``. The policy it is called on does not change.
        """
    def with_related_part_reuse(self, reuse: bool) -> FragmentConflictPolicy:
        """Return a policy that reuses equivalent parts reached by relationships (pictures and other leaf parts) when
        ``reuse`` is ``True``, or copies each when ``False``. The policy it is called on does not change.
        """
    def with_destination_formatting(self, keep: bool) -> FragmentConflictPolicy:
        """Select whether imported content takes the destination's look: a style the source also defines under the same
        id and type keeps the destination's definition, and so do the document defaults (the source's are not
        carried), as Word's Insert > Text from File does. Otherwise a different style is imported under a new id.
        """

@_final
class ContentLocation:
    """Where a block operation reads or writes: ``(i,)``, story item ``i`` (a direct child of the story, or a block
    content control written in another block control); ``(c, k)``, paragraph ``k`` of block content control ``c``, or
    with the item kind ``"table"`` its table ``k``; ``end(story)``, after the story's last block; ``control_end(story,
    c)``, after the last child of control ``c``'s content.
    """
    def __new__(cls, story: Story, item_kind: str, index_path: _Sequence[int]) -> ContentLocation: ...
    @staticmethod
    def end(story: Story) -> ContentLocation:
        """Build the location after the last block of ``story``, where a block inserted there goes to the end."""
    @staticmethod
    def control_end(story: Story, control_index: int) -> ContentLocation:
        """The boundary after the last child of the content of the block content control that is story item
        ``control_index`` of ``story``. ``(control_index, n)``, past its ``n`` paragraphs (or tables), names nothing.
        """
    @property
    def is_end(self) -> bool:
        """Whether this location is an end: of its story, or of a block content control's content."""
    @property
    def story(self) -> Story:
        """The ``Story`` the location is in."""
    @property
    def item_kind(self) -> str:
        """The kind of item the location names, as a string such as ``"paragraph"``, ``"table"`` or
        ``"content_control"``. It is ``"preserved_node"`` for the end of a story.
        """
    @property
    def index_path(self) -> tuple[int, ...]:
        """The index path of the location, a tuple of ints. It is empty for the end of a story."""

@_final
class DocumentFragment:
    """A range of blocks taken from a document with ``DocumentFragment.from_range``, carrying the relationships they use,
    to insert with ``Document.import_fragment``. It is not built directly.
    """

    def __new__(cls, *, _private: _Never) -> DocumentFragment: ...
    @staticmethod
    def from_range(document: Document, start: _Location, end: _Location, *, include_final_section_properties: bool = False) -> DocumentFragment:
        """The blocks from ``start`` to ``end``, excluded, in one container (the story, or the content of one block
        control: end a range there at ``ContentLocation.control_end``). A range holding only part of a complex field
        is refused.
        """

@_final
class LegacyFormField:
    """An owned immutable legacy field inventory entry."""

    def __new__(cls, *, _private: _Never) -> LegacyFormField: ...
    @property
    def source_part(self) -> str:
        """The name of the part that holds the field, for example ``"/word/document.xml"`` or a header part."""
    @property
    def ordinal(self) -> int:
        """The zero-based position of the field among the legacy fields of its part, in document order. With
        ``source_part`` it identifies the field when several share a name.
        """
    @property
    def name(self) -> str | None:
        """The name of the field, or ``None`` when it has none."""
    @property
    def enabled(self) -> bool:
        """``True`` when the user can fill the field."""
    @property
    def calculate_on_exit(self) -> bool:
        """``True`` when the field is set to run its calculation on exit."""
    @property
    def type(self) -> _Literal["text", "checkbox", "dropdown"]:
        """The kind of the field: ``"text"``, ``"checkbox"`` or ``"dropdown"``."""
    @property
    def value(self) -> str | bool | int:
        """The current value of the field: a ``str`` for a text field, a ``bool`` for a check box, the ``int`` index of
        the selected choice for a drop-down.
        """
    @property
    def choices(self) -> tuple[str, ...]:
        """The choices of a drop-down field as a tuple of ``str``; empty for a text field or a check box."""
    @property
    def default_value(self) -> str | bool | int | None:
        """The default value of the field (``str`` for a text field, ``bool`` for a check box, ``int`` index for a
        drop-down), or ``None`` when the field defines none.
        """

@_final
class LegacyFormFieldDefinition:
    """Frozen authoring payload for one legacy form field."""

    def __new__(cls, _private: _Never) -> LegacyFormFieldDefinition: ...
    @staticmethod
    def text_input(*, value: str = "", default: str | None = None, input_type: _Literal["regular", "number", "date", "currentTime", "currentDate", "calculated"] = "regular", max_length: int | None = None, format: str | None = None, name: str | None = None, enabled: bool = True, calculate_on_exit: bool = False, help_text: tuple[_Literal["text", "autoText"], str] | None = None, status_text: tuple[_Literal["text", "autoText"], str] | None = None) -> LegacyFormFieldDefinition:
        """Definition of a text field. ``value`` is its current text, ``default`` its default text (``None`` for none),
        ``input_type`` one of ``"regular"``, ``"number"``, ``"date"``, ``"currentTime"``, ``"currentDate"`` or
        ``"calculated"``, ``max_length`` a length limit (``None`` for none) and ``format`` Word's format string.
        ``name`` is the field name, ``enabled`` and ``calculate_on_exit`` are flags, and ``help_text`` and
        ``status_text`` are ``("text", str)`` or ``("autoText", name)`` pairs or ``None``.
        """
    @staticmethod
    def checkbox(*, checked: bool = False, default: bool = False, size_half_points: int | None = None, name: str | None = None, enabled: bool = True, calculate_on_exit: bool = False, help_text: tuple[_Literal["text", "autoText"], str] | None = None, status_text: tuple[_Literal["text", "autoText"], str] | None = None) -> LegacyFormFieldDefinition:
        """Definition of a check box field. ``checked`` is its current state and ``default`` its default;
        ``size_half_points`` is the box size in half points (``None`` for automatic). ``name``, ``enabled``,
        ``calculate_on_exit``, ``help_text`` and ``status_text`` are as for ``text_input``.
        """
    @staticmethod
    def drop_down_list(choices: _Sequence[str], *, selected_index: int = 0, default_index: int = 0, name: str | None = None, enabled: bool = True, calculate_on_exit: bool = False, help_text: tuple[_Literal["text", "autoText"], str] | None = None, status_text: tuple[_Literal["text", "autoText"], str] | None = None) -> LegacyFormFieldDefinition:
        """Definition of a drop-down field with the given ``choices`` (a sequence of ``str``). ``selected_index`` is the
        current choice and ``default_index`` the default, both zero-based. ``name``, ``enabled``,
        ``calculate_on_exit``, ``help_text`` and ``status_text`` are as for ``text_input``.
        """

@_final
class FormFieldTarget:
    """Frozen tag or legacy identity for one form field."""

    def __new__(cls, _private: _Never) -> FormFieldTarget: ...
    @staticmethod
    def content_control_tag(tag: str) -> FormFieldTarget:
        """Target every content control that has the given ``tag``."""
    @staticmethod
    def legacy(source_part: str, ordinal: int) -> FormFieldTarget:
        """Target one legacy form field, named by the ``source_part`` and ``ordinal`` of a ``LegacyFormField`` from
        ``Document.legacy_form_fields``. ``ordinal`` is an integer that cannot be negative.
        """

@_final
class FormFieldValue:
    """Frozen typed value for one form field."""

    def __new__(cls, _private: _Never) -> FormFieldValue: ...
    @staticmethod
    def text(value: str) -> FormFieldValue:
        """A text value: for a text field, a date control (``YYYY-MM-DD``) or a combo box or drop-down control (one of
        its items).
        """
    @staticmethod
    def checked(value: bool) -> FormFieldValue:
        """A check box value: ``True`` for checked. ``value`` must be a ``bool``."""
    @staticmethod
    def selected_index(value: int) -> FormFieldValue:
        """The value of a legacy drop-down: the zero-based index of one of its choices. ``value`` must be an ``int`` that
        is not negative.
        """

@_final
class FormResetValue:
    """Frozen reset payload. A value and a placeholder are separate factories."""

    def __new__(cls, _private: _Never) -> FormResetValue: ...
    @staticmethod
    def value(value: FormFieldValue) -> FormResetValue:
        """Reset the field to the given ``FormFieldValue`` (it must be a ``FormFieldValue``, otherwise ``TypeError``)."""
    @staticmethod
    def placeholder(text: str) -> FormResetValue:
        """Reset a content control to its placeholder text ``text``. It does not apply to legacy fields."""

@_final
class FormFieldRule:
    """One transient validation and reset rule."""

    def __new__(cls, *, target: FormFieldTarget, reset: FormResetValue, required: bool = False) -> FormFieldRule: ...
    @property
    def target(self) -> FormFieldTarget:
        """The ``FormFieldTarget`` this rule applies to."""
    @property
    def reset(self) -> FormResetValue:
        """The ``FormResetValue`` that ``Document.reset_form`` writes to the target."""
    @property
    def required(self) -> bool:
        """``True`` when the field must not be empty for ``Document.validate_form`` to report no issue."""

@_final
class FormFieldAssignment:
    """One value to publish for a target that a rule already names."""

    def __new__(cls, *, target: FormFieldTarget, value: FormFieldValue) -> FormFieldAssignment: ...
    @property
    def target(self) -> FormFieldTarget:
        """The ``FormFieldTarget`` to write."""
    @property
    def value(self) -> FormFieldValue:
        """The ``FormFieldValue`` to write to the target."""

@_final
class FormValidationIssue:
    """One current-state problem for one physical control or legacy field."""

    def __new__(cls, _private: _Never) -> FormValidationIssue: ...
    @property
    def target(self) -> FormFieldTarget:
        """The ``FormFieldTarget`` of the rule that selected the field. A target that matches several fields gives one
        issue per field, told apart by ``source_part`` and ``ordinal``.
        """
    @property
    def source_part(self) -> str:
        """The name of the part (for example ``"/word/document.xml"``) that holds the control or field with the problem."""
    @property
    def ordinal(self) -> int:
        """The ordinal of the control or field with the problem within ``source_part``. For a legacy field it is the
        ``LegacyFormField.ordinal``.
        """
    @property
    def message(self) -> str:
        """The problem found, for example ``"required value is empty"`` or ``"current form value is invalid"``."""

@_final
class DocumentProtection:
    """Caller-supplied ``w:documentProtection`` metadata. No password is derived."""

    def __new__(
        cls,
        *,
        mode: _Literal["readOnly", "comments", "trackedChanges", "forms"],
        enforcement: bool | None = None,
        formatting: bool | None = None,
        provider_type: _Literal["rsaAES", "rsaFull", "custom"] | None = None,
        algorithm_class: _Literal["hash", "custom"] | None = None,
        algorithm_type: _Literal["typeAny", "custom"] | None = None,
        algorithm_sid: int | None = None,
        spin_count: int | None = None,
        hash: str | None = None,
        salt: str | None = None,
    ) -> DocumentProtection: ...
    @property
    def mode(self) -> _Literal["readOnly", "comments", "trackedChanges", "forms"]:
        """The editing restriction (``w:edit``): ``"readOnly"``, ``"comments"``, ``"trackedChanges"`` or ``"forms"``."""
    @property
    def enforcement(self) -> bool | None:
        """The ``w:enforcement`` flag: whether the protection is enforced. ``None`` when not set."""
    @property
    def formatting(self) -> bool | None:
        """The ``w:formatting`` flag: whether formatting is restricted to the permitted styles. ``None`` when not set."""
    @property
    def provider_type(self) -> _Literal["rsaAES", "rsaFull", "custom"] | None:
        """The ``w:cryptProviderType``: ``"rsaAES"``, ``"rsaFull"`` or ``"custom"``, or ``None`` when not set."""
    @property
    def algorithm_class(self) -> _Literal["hash", "custom"] | None:
        """The ``w:cryptAlgorithmClass``: ``"hash"`` or ``"custom"``, or ``None`` when not set."""
    @property
    def algorithm_type(self) -> _Literal["typeAny", "custom"] | None:
        """The ``w:cryptAlgorithmType``: ``"typeAny"`` or ``"custom"``, or ``None`` when not set."""
    @property
    def algorithm_sid(self) -> int | None:
        """The ``w:cryptAlgorithmSid`` (the algorithm id) as an ``int``, or ``None`` when not set."""
    @property
    def spin_count(self) -> int | None:
        """The ``w:cryptSpinCount`` (the hash iteration count) as an ``int``, or ``None`` when not set."""
    @property
    def hash(self) -> str | None:
        """The ``w:hash`` value, the password hash as the caller supplied it, or ``None``. The library does not compute
        it.
        """
    @property
    def salt(self) -> str | None:
        """The ``w:salt`` value as the caller supplied it, or ``None``."""

@_final
class ContentControlTypePayload:
    """Type payload for ``Document.set_content_control_type``."""

    def __new__(cls, *, _private: _Never) -> ContentControlTypePayload: ...
    @staticmethod
    def rich_text() -> ContentControlTypePayload:
        """Payload for a rich text control."""
    @staticmethod
    def plain_text() -> ContentControlTypePayload:
        """Payload for a plain text control."""
    @staticmethod
    def date(format: str) -> ContentControlTypePayload:
        """Payload for a date control showing its date in the Word date pattern ``format`` (``"dd/MM/yyyy"``, ``"d MMMM
        yyyy"``, ...). The control is written without a language, so names are English.
        """
    @staticmethod
    def checkbox() -> ContentControlTypePayload:
        """Payload for a check box control, written unchecked."""
    @staticmethod
    def combo_box(items: _Sequence[tuple[str, str]]) -> ContentControlTypePayload:
        """Payload for a combo box control with the given ``items``, a sequence of ``(display text, value)`` pairs. The
        list must not be empty and a value must not repeat.
        """
    @staticmethod
    def drop_down_list(items: _Sequence[tuple[str, str]]) -> ContentControlTypePayload:
        """Payload for a drop-down list control with the given ``items``, a sequence of ``(display text, value)`` pairs.
        The list must not be empty and a value must not repeat.
        """
    @staticmethod
    def picture(relationship_id: str) -> ContentControlTypePayload:
        """Payload for a picture control. ``relationship_id`` names an image relationship of the same part that the
        control's content embeds, otherwise setting the type fails.
        """
    @staticmethod
    def group() -> ContentControlTypePayload:
        """Payload for a group control."""
    @staticmethod
    def repeating_section() -> ContentControlTypePayload:
        """Payload for a repeating section control. The control needs content that is a sequence of blocks: its content
        is wrapped in one repeating section item when it is not one already, and a section with no content is refused.
        """
    @staticmethod
    def repeating_section_item() -> ContentControlTypePayload:
        """Payload for a repeating section item control."""

@_final
class ContentControl:
    """One content control of the document body."""

    def __new__(cls) -> _Never: ...
    @property
    def tag(self) -> str | None:
        """The tag of the control, or ``None`` when it has none."""
    @property
    def alias(self) -> str | None:
        """The alias (title) of the control, or ``None`` when it has none."""
    @property
    def id(self) -> int | None:
        """The numeric id of the control, or ``None`` when it has none."""
    @property
    def type(self) -> str:
        """The type of the control as a string, for example ``"rich_text"``, ``"plain_text"``, ``"date"``,
        ``"checkbox"``, ``"combo_box"``, ``"dropdown_list"``, ``"picture"``, ``"group"`` or ``"repeating_section"``. A
        control without a type element is ``"rich_text"``.
        """
    @property
    def text(self) -> str:
        """The text content of the control, as a ``str`` (empty when the control shows nothing)."""

@_final
class MathConversionDiagnostic:
    """A note that an equation conversion could not represent something, with the ``path`` where it happened. Read-only."""

    def __new__(cls) -> _Never: ...
    @property
    def path(self) -> str:
        """Where in the equation the problem is, as a path such as ``"/oMath"``."""
    @property
    def message(self) -> str:
        """What the conversion could not represent, as text."""

@_final
class MathConversionResult:
    """The converted text of one equation (LaTeX or MathML) and the diagnostics of its conversion. Read-only; found in
    ``EquationConversionResult.equations``.
    """

    def __new__(cls) -> _Never: ...
    @property
    def value(self) -> str:
        """The converted text: LaTeX or MathML, depending on the call that produced it."""
    @property
    def diagnostics(self) -> tuple[MathConversionDiagnostic, ...]:
        """What this conversion could not represent, as a tuple of ``MathConversionDiagnostic`` (empty when nothing was
        lost).
        """

@_final
class EquationConversionResult:
    """The result of ``Equation.to_latex()`` or ``Equation.to_mathml()``: one ``MathConversionResult`` per equation, plus
    the diagnostics of the whole equation. Read-only.
    """

    def __new__(cls) -> _Never: ...
    @property
    def is_display(self) -> bool:
        """``True`` when the converted equation is a display equation, ``False`` when it is inline."""
    @property
    def equations(self) -> tuple[MathConversionResult, ...]:
        """The converted equations as a tuple of ``MathConversionResult``: one for an inline equation, one per equation
        of the group for a display equation.
        """
    @property
    def diagnostics(self) -> tuple[MathConversionDiagnostic, ...]:
        """Diagnostics that concern the whole equation (for example display-group content or justification the
        per-equation conversion does not represent), as a tuple of ``MathConversionDiagnostic``. The diagnostics of
        each converted equation are on that result.
        """

@_final
class Equation:
    """A read-only snapshot of one Office Math equation of a paragraph, returned by ``Paragraph.equations`` (or by
    ``EquationInsertResult.equation``). ``to_latex()`` and ``to_mathml()`` convert it.
    """

    def __new__(cls) -> _Never: ...
    @property
    def is_display(self) -> bool:
        """``True`` for a display equation (an ``oMathPara`` that may group several equations), ``False`` for an inline
        one.
        """
    def to_latex(self) -> EquationConversionResult:
        """Convert the equation to LaTeX and return an ``EquationConversionResult``. A display equation gives one result
        per equation of the group; what the conversion cannot represent is listed in ``diagnostics``.
        """
    def to_mathml(self) -> EquationConversionResult:
        """Convert the equation to MathML and return an ``EquationConversionResult``. A display equation gives one result
        per equation of the group; what the conversion cannot represent is listed in ``diagnostics``.
        """

@_final
class EquationInsertResult:
    """The result of ``Paragraph.add_equation``: the inserted ``Equation`` and the diagnostics of converting the source.
    Read-only.
    """

    def __new__(cls) -> _Never: ...
    @property
    def equation(self) -> Equation:
        """The ``Equation`` that was inserted."""
    @property
    def diagnostics(self) -> tuple[MathConversionDiagnostic, ...]:
        """What the conversion of the source could not represent, as a tuple of ``MathConversionDiagnostic`` (empty when
        nothing was lost).
        """
