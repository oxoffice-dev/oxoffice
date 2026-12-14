from typing import TypedDict as _TypedDict
from typing import BinaryIO as _BinaryIO
import datetime as _datetime
import os as _os
from collections.abc import Iterable as _Iterable, Iterator as _Iterator, Sequence as _Sequence
from typing import (
    IO as _IO,
    ClassVar as _ClassVar,
    Literal as _Literal,
    NoReturn as _Never,
    final as _final,
    overload as _overload,
)

from .dml.color import RGBColor as _RGBColor
from .enum.dml import (
    MSO_THEME_COLOR as _MSO_THEME_COLOR,
    MSO_COLOR_TYPE as _MSO_COLOR_TYPE,
    MSO_PATTERN_TYPE as _MSO_PATTERN_TYPE,
    MSO_ARROWHEAD_LENGTH as _MSO_ARROWHEAD_LENGTH,
    MSO_ARROWHEAD_STYLE as _MSO_ARROWHEAD_STYLE,
    MSO_ARROWHEAD_WIDTH as _MSO_ARROWHEAD_WIDTH,
    MSO_FILL_TYPE as _MSO_FILL_TYPE,
    MSO_LINE_DASH_STYLE as _MSO_LINE_DASH_STYLE,
)
from .enum.lang import MSO_LANGUAGE_ID as _MSO_LANGUAGE_ID
from .enum.shapes import (
    PP_PLACEHOLDER_TYPE as _PP_PLACEHOLDER_TYPE,
    MSO_CONNECTOR_TYPE as _MSO_CONNECTOR_TYPE,
    MSO_SHAPE as _MSO_SHAPE,
    MSO_SHAPE_TYPE as _MSO_SHAPE_TYPE,
)
from .enum.text import (
    MSO_AUTO_SIZE as _MSO_AUTO_SIZE,
    MSO_TEXT_UNDERLINE_TYPE as _MSO_UNDERLINE,
    MSO_VERTICAL_ANCHOR as _MSO_ANCHOR,
    PP_PARAGRAPH_ALIGNMENT as _PP_ALIGN,
)
from .util import Length as _Length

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
_ImageFile = _Path | bytes | _IO[bytes]
_AutoNumberScheme = _Literal[
    "alphaLcParenBoth", "alphaUcParenBoth", "alphaLcParenR", "alphaUcParenR",
    "alphaLcPeriod", "alphaUcPeriod", "arabicParenBoth", "arabicParenR", "arabicPeriod",
    "arabicPlain", "romanLcParenBoth", "romanUcParenBoth", "romanLcParenR", "romanUcParenR",
    "romanLcPeriod", "romanUcPeriod", "circleNumDbPlain", "circleNumWdBlackPlain",
    "circleNumWdWhitePlain", "arabicDbPeriod", "arabicDbPlain", "ea1ChsPeriod", "ea1ChsPlain",
    "ea1ChtPeriod", "ea1ChtPlain", "ea1JpnChsDbPeriod", "ea1JpnKorPlain", "ea1JpnKorPeriod",
    "arabic1Minus", "arabic2Minus", "hebrew2Minus", "thaiAlphaPeriod", "thaiAlphaParenR",
    "thaiAlphaParenBoth", "thaiNumPeriod", "thaiNumParenR", "thaiNumParenBoth",
    "hindiAlphaPeriod", "hindiNumPeriod", "hindiNumParenR", "hindiAlpha1Period",
]

__all__ = [
    "FontEmbeddingLicense",
    "EmbeddedFont",
    "EmbeddedFontFace",
    "EmbeddedTypeface",

    "NotesSlide", "NotesTextFrame", "SlideTransition", "HeaderFooter", "PlaceholderFormat", "SlideMaster", "SlideMasterCollection",
    "Theme", "ThemeFonts", "ThemeFontSet", "ThemeColors", "MasterTextStyles", "TextStyleList",
    "AppProperties", "CoreProperties", "CustomFileTime", "CustomProperties",
    "CustomProperty", "GradientStop", "GradientStops", "MediaInfo", "Section",
    "Presentation", "PresentationTextExport", "Element", "CommentAuthor", "Comment", "CommentReply",
    "AutofitRefreshResult", "AutofitUpdate", "FitReport", "FitFrameReport", "FitTrial",
    "BoundingBox", "TextLineLayout", "TextFrameLayout", "ValidationIssue",
    "ClassicComment", "ConvertedComment", "CompatibilityItem",
    "SlideLayout", "SlideLayoutCollection", "Slide", "Background",
    "SlideCollection", "Shape", "Chart", "ChartSeries", "ShapeCollection", "PlaceholderCollection",
    "Image", "AdjustmentCollection", "FillFormat", "LineFormat", "LineEndFormat",
    "ColorFormat", "ShadowFormat",
    "TextFrame", "Paragraph", "ParagraphCollection", "Run", "RunCollection",
    "Hyperlink", "ShapeClickAction", "ShapeHyperlink", "Font", "Table", "Column", "ColumnCollection", "Row",
    "RowCollection", "Cell",
]


@_final
class CommentAuthor:
    """An author of comments, as the file lists it: id, name, initials and user id."""

    def __new__(cls, *, _private: _Never) -> CommentAuthor: ...
    @property
    def id(self) -> str:
        """The author id that comments name in ``author_id``, as stored in the file."""
    @property
    def name(self) -> str:
        """The display name of the author."""
    @property
    def initials(self) -> str | None:
        """The initials, or ``None`` when the file has none."""
    @property
    def user_id(self) -> str:
        """The user id of the author in the identity provider, as stored in the file."""
    @property
    def provider_id(self) -> str:
        """The identity provider of the author, as stored in the file."""


@_final
class CommentReply:
    """A reply to a modern comment: id, author, status, creation time and text."""

    def __new__(cls, *, _private: _Never) -> CommentReply: ...
    @property
    def id(self) -> str:
        """The id of the reply, as stored in the file."""
    @property
    def author_id(self) -> str:
        """The ``id`` of the ``CommentAuthor`` who wrote the reply."""
    @property
    def status(self) -> str | None:
        """The status stored on the reply, or ``None``."""
    @property
    def created(self) -> str:
        """When the reply was created, as the string written in the file."""
    @property
    def text(self) -> str:
        """The text of the reply, paragraphs joined by newlines."""


@_final
class Comment:
    """A modern (threaded) comment on a slide: id, author, status, creation time, text and its ``CommentReply`` replies."""

    def __new__(cls, *, _private: _Never) -> Comment: ...
    @property
    def id(self) -> str:
        """The comment id that ``slide.resolve_comment`` and ``slide.remove_comment`` take."""
    @property
    def author_id(self) -> str:
        """The ``id`` of the ``CommentAuthor`` who wrote the comment (``presentation.comment_authors``)."""
    @property
    def status(self) -> str | None:
        """The thread status stored on this comment: ``"resolved"`` once the thread is resolved, else ``None`` or the
        value the file holds.
        """
    @property
    def created(self) -> str:
        """When the comment was created, as the string written in the file (not a ``datetime``)."""
    @property
    def text(self) -> str:
        """The text of the comment, paragraphs joined by newlines."""
    @property
    def replies(self) -> tuple[CommentReply, ...]:
        """The replies of the thread, oldest first, as a tuple of ``CommentReply``."""


@_final
class BoundingBox:
    """A rectangle on the slide, with ``x``, ``y``, ``width`` and ``height`` in points."""

    def __new__(cls, *, _private: _Never) -> BoundingBox: ...
    @property
    def x(self) -> float:
        """The left edge, in points."""
    @property
    def y(self) -> float:
        """The top edge, in points."""
    @property
    def width(self) -> float:
        """The width, in points."""
    @property
    def height(self) -> float:
        """The height, in points."""


@_final
class TextLineLayout:
    """One laid-out line of text: its paragraph, text, ``BoundingBox``, baseline and font size, in points."""

    def __new__(cls, *, _private: _Never) -> TextLineLayout: ...
    @property
    def paragraph_index(self) -> int:
        """The zero-based paragraph of the shape the line belongs to."""
    @property
    def text(self) -> str:
        """The text drawn on the line (runs and fields), without the bullet marker."""
    @property
    def bounds(self) -> BoundingBox:
        """The drawn extent of the line, bullet included, as a ``BoundingBox`` in points; its height is the line height."""
    @property
    def baseline(self) -> float:
        """The vertical position of the baseline, in points."""
    @property
    def font_size(self) -> float:
        """The largest run size on the line after autofit scaling, in points."""


@_final
class TextFrameLayout:
    """The measured layout of one text frame: frame and usable boxes, font scale, height, overflow flag and the laid-out
    ``TextLineLayout`` lines.
    """

    @property
    def diagnostics(self) -> tuple[str, ...]:
        """What the measure of this shape approximated, one message each, as a tuple of ``str``."""
    def __new__(cls, *, _private: _Never) -> TextFrameLayout: ...
    @property
    def slide_index(self) -> int:
        """The zero-based index of the slide the shape is on."""
    @property
    def shape_id(self) -> int | None:
        """The id of the shape, or ``None``."""
    @property
    def name(self) -> str | None:
        """The name of the shape, or ``None``."""
    @property
    def autofit(self) -> str:
        """The autofit mode in effect after placeholder inheritance: ``"none"``, ``"normal"`` (shrink text) or
        ``"shape"`` (resize shape).
        """
    @property
    def frame(self) -> BoundingBox:
        """The frame of the shape, as a ``BoundingBox`` in points."""
    @property
    def usable(self) -> BoundingBox:
        """The text rectangle minus insets and scaled by ``width_factor``, where lines wrap, as a ``BoundingBox`` in
        points.
        """
    @property
    def font_scale(self) -> float:
        """The normal-autofit font scale the renderer applied, ``1.0`` when none."""
    @property
    def height(self) -> float:
        """The height of the laid-out text, paragraph spacing included, in points; compare with ``usable.height``."""
    @property
    def overflow(self) -> bool:
        """Whether the text misses ``usable`` by the test normal autofit applies."""
    @property
    def lines(self) -> tuple[TextLineLayout, ...]:
        """Every laid-out line in paragraph order, after anchoring, as a tuple of ``TextLineLayout``."""


@_final
class AutofitUpdate:
    """Historical snapshot, never a mutable native owner selector."""

    def __new__(cls, *, _private: _Never) -> AutofitUpdate: ...
    @property
    def owner_part(self) -> str:
        """The name of the part that holds the text, for example ``/ppt/slides/slide1.xml``."""
    @property
    def child_path(self) -> list[int]:
        """The position of the shape in the shape tree of that part, as the indexes from the root down; shape ids are not selectors."""
    @property
    def name(self) -> str | None:
        """The name of the shape, or ``None``."""
    @property
    def owner_kind(self) -> str:
        """What holds the text: ``"slide"``, ``"layout"``, ``"master"``, ``"notes-slide"``, or another label for text that cannot be fitted."""
    @property
    def slide_index(self) -> int | None:
        """The zero-based slide index, or ``None`` when the text is not on a slide or a notes page."""
    @property
    def shape_id(self) -> int | None:
        """The id of the shape, or ``None``."""
    @property
    def cell(self) -> tuple[int, int] | None:
        """The ``(row, column)`` of the table cell, or ``None`` for a shape."""
    @property
    def mode(self) -> str:
        """The autofit mode of the text: ``"none"``, ``"normal"`` or ``"shape"``."""
    @property
    def status(self) -> str:
        """What happened: ``"updated"``, ``"unchanged"``, ``"empty"`` (no text), ``"unsupported"`` or ``"unfit"``."""
    @property
    def font_scale(self) -> int | None:
        """The stored normal-autofit font scale, in thousandths of a percent (``92500`` is 92.5 %), or ``None``."""
    @property
    def line_spacing_reduction(self) -> int | None:
        """The stored normal-autofit line spacing reduction, in thousandths of a percent, or ``None``."""
    @property
    def point_size(self) -> int | None:
        """The font size in whole points chosen by a fit, or ``None``."""
    @property
    def old_bounds(self) -> tuple[int, int, int, int]:
        """The bounds of the shape before, as ``(x, y, width, height)`` in EMU."""
    @property
    def new_bounds(self) -> tuple[int, int, int, int]:
        """The bounds of the shape after, as ``(x, y, width, height)`` in EMU."""
    @property
    def changed(self) -> bool:
        """Whether the update changed the file."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """What the update approximated, one message each, as a tuple of ``str``."""


@_final
class FitTrial:
    """One shared solver trial. Dimensions and heights are in points."""

    def __new__(cls, *, _private: _Never) -> FitTrial: ...
    @property
    def usable(self) -> BoundingBox:
        """The usable text rectangle of the trial, as a ``BoundingBox`` in points."""
    @property
    def physical_height(self) -> float:
        """The height of the laid-out text in points."""
    @property
    def line_advance_height(self) -> float:
        """The height of the lines by their advance, in points."""
    @property
    def font_scale(self) -> float:
        """The font scale of the trial, ``1.0`` for the full size."""
    @property
    def width_fits(self) -> bool:
        """Whether the shaped lines fit the available width."""
    @property
    def fits(self) -> bool:
        """Whether the text fits the usable rectangle."""

@_final
class FitFrameReport:
    """Read-only physical owner facts from the common native fit provider."""

    def __new__(cls, *, _private: _Never) -> FitFrameReport: ...
    @property
    def update(self) -> AutofitUpdate:
        """The ``AutofitUpdate`` that describes the text owner."""
    @property
    def context(self) -> str:
        """The slide or notes page the measure was made in, as a label."""
    @property
    def overflow(self) -> bool:
        """Whether the text overflows its frame at the stored scale."""
    @property
    def needed_scale(self) -> int | None:
        """The font scale that would make it fit, in thousandths of a percent, or ``None``."""
    @property
    def needed_reduction(self) -> int | None:
        """The line spacing reduction that would make it fit, in thousandths of a percent, or ``None``."""
    @property
    def measured_font_scale(self) -> float | None:
        """The font scale measured now (``1.0`` is full size), or ``None`` when the text was not measured."""
    @property
    def current_line_spacing_reduction(self) -> float | None:
        """The line spacing reduction in force (a fraction), or ``None`` when the text was not measured."""
    @property
    def quantized_trial(self) -> FitTrial | None:
        """The ``FitTrial`` with every font size rounded to whole points at the needed scale, as an editor that writes
        sizes would lay it out; ``None`` when no scale is needed.
        """
    @property
    def persisted_trial(self) -> FitTrial | None:
        """The ``FitTrial`` as the renderer draws the needed scale once stored in the file (fractional sizes); ``None``
        when no scale is needed.
        """

@_final
class FitReport:
    """The result of a text fit check: one ``FitFrameReport`` per text frame, and the diagnostics."""

    def __new__(cls, *, _private: _Never) -> FitReport: ...
    @property
    def frames(self) -> tuple[FitFrameReport, ...]:
        """One ``FitFrameReport`` per text frame measured, as a tuple."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """What the measure approximated, one message each, as a tuple of ``str``."""

@_final
class AutofitRefreshResult:
    """The result of refreshing the stored autofit scales: one ``AutofitUpdate`` per frame, the diagnostics and whether
    the file changed.
    """

    def __new__(cls, *, _private: _Never) -> AutofitRefreshResult: ...
    @property
    def updates(self) -> tuple[AutofitUpdate, ...]:
        """One ``AutofitUpdate`` per text owner, as a tuple."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """What the refresh approximated, one message each, as a tuple of ``str``."""
    @property
    def changed(self) -> bool:
        """Whether the refresh changed any text owner."""


@_final
class ClassicComment:
    """One classic comment (PowerPoint 2007 to 2019, Google Slides), read only."""

    def __new__(cls, *, _private: _Never) -> ClassicComment: ...
    @property
    def author_id(self) -> int:
        """The classic author id and ``idx`` that identify the comment."""
    @property
    def idx(self) -> int:
        """The index of the comment among those of its author; with the author id it identifies the comment."""
    @property
    def author(self) -> str:
        """The display name of the author."""
    @property
    def initials(self) -> str:
        """The initials of the author."""
    @property
    def date(self) -> str | None:
        """The ``dt`` attribute as written, when present."""
    @property
    def text(self) -> str:
        """The text of the comment."""
    @property
    def parent(self) -> tuple[int, int] | None:
        """The author id and ``idx`` of the comment this one replies to."""
    @property
    def position(self) -> tuple[int, int]:
        """``p:pos`` in 1/8 point (1587.5 EMU), as PowerPoint 2007 to 2019 place it."""


@_final
class ConvertedComment:
    """One modern comment or reply converted to a classic comment."""

    def __new__(cls, *, _private: _Never) -> ConvertedComment: ...
    @property
    def slide(self) -> int:
        """Zero-based slide index."""
    @property
    def id(self) -> str:
        """The modern comment or reply id."""
    @property
    def parent_id(self) -> str | None:
        """The modern thread id, for a reply."""
    @property
    def author_id(self) -> int:
        """The classic author id and ``idx`` the comment took."""
    @property
    def idx(self) -> int:
        """The classic ``idx`` the converted comment took for its author."""
    @property
    def losses(self) -> list[_Literal["resolved_state", "shape_anchor", "text_range_anchor"]]:
        """What it lost: ``resolved_state``, ``shape_anchor``, ``text_range_anchor``."""
    @property
    def loss_messages(self) -> list[str]:
        """One sentence per loss, in the same order."""


@_final
class CompatibilityItem:
    """One thing another application drops or shows differently in a deck."""

    def __new__(cls, *, _private: _Never) -> CompatibilityItem: ...
    @property
    def target(self) -> _Literal["google-slides"]:
        """The application the item is about: ``"google-slides"``."""
    @property
    def kind(self) -> _Literal["modern_comments", "equation_as_picture", "equation_dropped", "soft_edges", "glow", "artistic_effect"]:
        """``modern_comments``, ``equation_as_picture``, ``equation_dropped``, ``soft_edges``, ``glow`` or
        ``artistic_effect``.
        """
    @property
    def part(self) -> str:
        """The part that holds it: a slide, a layout or a master."""
    @property
    def slide(self) -> int | None:
        """The zero-based slide index, when the part is a slide."""
    @property
    def shape_id(self) -> int | None:
        """The id of the shape concerned, or ``None`` when the item is about a whole part."""
    @property
    def shape_name(self) -> str | None:
        """The name of the shape concerned, or ``None``."""
    @property
    def count(self) -> int:
        """How many: the modern comments and replies of a slide, else 1."""
    @property
    def message(self) -> str:
        """One sentence saying what the other application drops or shows differently."""
    @property
    def hint(self) -> str:
        """What to do about it."""


@_final
class ValidationIssue:
    """One issue ``Presentation::validate`` reports, with the snake_case variant name and the line ``oxoffice pptx
    validate`` prints for it.
    """

    def __new__(cls, *, _private: _Never) -> ValidationIssue: ...
    @property
    def kind(self) -> str:
        """The snake_case name of the kind of issue."""
    @property
    def message(self) -> str:
        """The line ``oxoffice pptx validate`` prints for the issue; ``str(issue)`` is the same text."""


@_final
class FixedIssue:
    """One fault ``fix_file`` fixed, with the rewrite of the closed list that fixed it."""

    def __new__(cls, *, _private: _Never) -> FixedIssue: ...
    @property
    def kind(self) -> str:
        """The kind ``validate`` gives the fault, such as ``"repeated_xml_child"``."""
    @property
    def rewrite(self) -> str:
        """The rewrite that fixed it: ``"drop_identical_copy"``, ``"give_master_own_theme"`` or ``"move_to_schema_place"``."""
    @property
    def part(self) -> str:
        """The part the fault was in, such as ``"/ppt/slides/slide1.xml"``."""
    @property
    def path(self) -> str:
        """The place ``validate`` printed for the fault, in the input."""
    @property
    def message(self) -> str:
        """What the rewrite did, one sentence."""

@_final
class LeftIssue:
    """One issue ``validate`` still reports on the file ``fix_file`` wrote, and why no rewrite fixed it."""

    def __new__(cls, *, _private: _Never) -> LeftIssue: ...
    @property
    def kind(self) -> str:
        """The kind ``validate`` gives the issue."""
    @property
    def message(self) -> str:
        """The line ``oxoffice pptx validate`` prints for it on the written file."""
    @property
    def reason(self) -> str:
        """Why it was left, one clause."""

@_final
class FixReport:
    """What ``fix_file`` did: the faults it fixed, then exactly the issues ``validate`` reports on the file it wrote.
    ``str(report)`` is one line per issue, as ``oxoffice pptx validate --fix`` prints them.
    """

    def __new__(cls, *, _private: _Never) -> FixReport: ...
    @property
    def fixed(self) -> tuple[FixedIssue, ...]:
        """The faults fixed, as ``FixedIssue`` values, in the order of the parts and of the places in them."""
    @property
    def left(self) -> tuple[LeftIssue, ...]:
        """The issues ``validate`` reports on the written file, as ``LeftIssue`` values, in its order."""
    @property
    def valid(self) -> bool:
        """Whether nothing is left: ``validate`` passes the written file."""

def fix_file(input: _Path, output: _Path) -> FixReport:
    """Write to ``output`` the deck stored at ``input`` with the faults of form ``validate`` reports fixed by a closed
    list of rewrites that cannot change what the deck shows, and return a ``FixReport``: what was fixed, and what
    ``validate`` still reports on ``output``, each with why it was left. The command is ``oxoffice pptx validate
    --fix``.

    It works on the stored file, never through a ``Presentation``: save an edited deck first. A repeated property
    element that is an identical copy of the first in its parent is dropped (``a:pPr`` and ``a:endParaRPr`` in a
    paragraph, ``p:spPr`` and ``p:style`` in a shape, ``a:avLst``, ``p:clrMapOvr``), a notes master on a slide
    master's theme part gets its own copy of it, and the children of ``p:presentation`` are put in the schema's order. Every other byte is kept, and a deck with nothing to fix is
    copied as it is. ``output`` naming the file ``input`` names raises ``PackageError`` before anything is read.
    """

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
        """Whether the caller states they may embed the font. ``False`` makes ``embed_font`` raise."""
    @property
    def identity(self) -> str:
        """The name of the license the caller embeds the font under; it must not be empty, else ``embed_font`` raises."""
    @property
    def overrides_font_restriction(self) -> bool:
        """Whether the caller states that a separate licence allows embedding a face whose own ``fsType`` forbids it
        (Restricted License, or bitmap embedding only), which ``embed_font`` refuses otherwise.
        """

@_final
class EmbeddedFont:
    """A font file to embed in a presentation: its face, bytes and ``FontEmbeddingLicense``."""

    def __new__(cls, font: _FontInput, kind: _FontKind = "regular", *, license: FontEmbeddingLicense) -> EmbeddedFont: ...
    @property
    def kind(self) -> _FontKind:
        """The face the font is for: ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``."""
    @property
    def data(self) -> bytes:
        """The bytes of the font file."""
    @property
    def license(self) -> FontEmbeddingLicense:
        """The ``FontEmbeddingLicense`` it was authorized with."""

@_final
class EmbeddedFontFace:
    """One embedded face of a typeface, as the file stores it: relationship, part name and storage format.

    It is a detached snapshot, like ``EmbeddedTypeface``.
    """

    @property
    def kind(self) -> _FontKind:
        """The face: ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``."""
    @property
    def relationship_id(self) -> str:
        """The id of the relationship that points to the font part."""
    @property
    def part_name(self) -> str | None:
        """The name of the font part in the package, or ``None`` when the relationship is missing, external or of another
        type.
        """
    @property
    def format(self) -> _Literal["eot", "compressed_eot", "sfnt", "unknown"]:
        """How the font is stored: ``"eot"``, ``"compressed_eot"``, ``"sfnt"`` or ``"unknown"``."""
    @property
    def stored_len(self) -> int:
        """The size in bytes of the stored font part."""
    @property
    def data(self) -> bytes | None:
        """The decoded TrueType or OpenType bytes, or ``None`` when the stored form cannot be decoded."""

@_final
class EmbeddedTypeface:
    """One typeface embedded in a presentation, with the faces the file holds.

    It is a detached snapshot: it does not change when the deck does.
    """

    @property
    def typeface(self) -> str:
        """The name of the typeface."""
    @property
    def panose(self) -> str | None:
        """The PANOSE classification the file records, or ``None``."""
    @property
    def pitch_family(self) -> int | None:
        """The pitch and family byte the file records, or ``None``."""
    @property
    def charset(self) -> int | None:
        """The character set byte the file records, or ``None``."""
    @property
    def faces(self) -> tuple[EmbeddedFontFace, ...]:
        """The embedded faces of the typeface, as a tuple of ``EmbeddedFontFace``."""

@_final
class PresentationTextExport:
    """Detached semantic text, owned image bytes, and loss diagnostics."""

    @property
    def text(self) -> str:
        """The exported HTML or Markdown text, depending on the method that made the export."""
    @property
    def assets(self) -> tuple[tuple[str, bytes], ...]:
        """The images the text refers to when they are not inlined, as a tuple of ``(name, bytes)``."""
    @property
    def diagnostics(self) -> tuple[str, ...]:
        """What the export left out or approximated, one message each, as a tuple of ``str``."""


@_final
class Presentation:
    """An open PowerPoint presentation (``.pptx``, ``.potx``): its slides, masters, layouts, properties and the render
    and export methods.

    ``Presentation()`` is a new 16:9 deck with eleven layouts. Parts an edit does not touch keep their source bytes.
    The package thumbnail pictures slide 1 as last saved, so an edit that can change slide 1 drops it, and a new deck
    has none. A file protected by a password raises ``PackageError`` here: open it with ``open_encrypted``.
    """

    def sign(self, private_key: bytes, certificate: bytes) -> _SignatureReport:
        """Sign current content with DER or one unencrypted PKCS#8/X.509 PEM block.

        It signs every part and relationship and writes ``/_xmlsignatures/sig1.xml``; ``save`` then keeps it. A
        package that is already signed, or has an external relationship (a hyperlink to a web address is one), raises
        ``PackageError``. Any edit afterwards makes the signature invalid.
        """
    def verify_signatures(self) -> tuple[_SignatureReport, ...]:
        """Verify current content. Identity does not assert certificate-chain trust.

        It returns an empty tuple for an unsigned deck. Each report is a ``dict`` with ``signature_part``, ``signer``,
        ``cryptographically_valid``, ``coverage_complete``, ``covered_parts``, ``covered_relationships`` and
        ``issues``.
        """
    @property
    def embedded_fonts(self) -> tuple[EmbeddedTypeface, ...]:
        """The fonts embedded in the deck, one ``EmbeddedTypeface`` per typeface with its faces, as a tuple."""
    def embed_font(self, name: str, font: _FontInput | EmbeddedFont, kind: _FontKind = "regular", *, license: FontEmbeddingLicense) -> None:
        """Embeds one face of the typeface ``name``. ``font`` is the font file (path, ``bytes``, binary stream or an
        ``EmbeddedFont``), a single TrueType or OpenType face (an unreadable one, or one over 64 MiB, raises).
        ``kind`` is ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``; the face of that kind is replaced.
        ``license`` is required and must be authorized with a non-empty identity, else ``ValueError``: embedding is
        never silent. A face whose own licence forbids embedding (the ``fsType`` of its ``OS/2`` table is Restricted
        License or bitmap embedding only, as PowerPoint reads it) raises ``PptxError`` unless the licence has
        ``overrides_font_restriction=True``, for a caller who holds a separate licence.

        The face is stored as an uncompressed EOT that keeps the font's ``fsType``, and ``embed_true_type_fonts`` is
        turned on. The renders draw the embedded faces while ``embed_true_type_fonts`` is ``True``; a ``compressed_eot``
        face is not decoded, so they do not draw it.
        """
    def remove_font(self, name: str) -> EmbeddedTypeface | None:
        """Removes the typeface ``name`` with all its faces and returns it as an ``EmbeddedTypeface``, or ``None`` when
        there was none.
        """
    def remove_embedded_font(self, name: str, kind: _FontKind = "regular") -> EmbeddedFontFace | None:
        """Removes the face ``kind`` of the typeface ``name`` and returns it as an ``EmbeddedFontFace``, or ``None`` when
        there was none.
        """
    @property
    def embed_true_type_fonts(self) -> bool | None:
        """Whether PowerPoint embeds the TrueType fonts the deck uses when it saves (``embedTrueTypeFonts``); ``None``
        when the file does not say. Assign ``True``, ``False`` or ``None``.

        It is ``None`` on a new deck until a font is embedded.
        """
    @embed_true_type_fonts.setter
    def embed_true_type_fonts(self, value: bool | None) -> None: ...
    @property
    def save_subset_fonts(self) -> bool | None:
        """Whether PowerPoint embeds only the characters used (``saveSubsetFonts``); ``None`` when the file does not say.
        Assign ``True``, ``False`` or ``None``.

        ``True`` on a new deck.
        """
    @save_subset_fonts.setter
    def save_subset_fonts(self, value: bool | None) -> None: ...

    def apply_theme(self, source: _Path | bytes, *, source_master: int | None = None, import_masters: bool = False, layout_map: list[tuple[int, int]] | None = None) -> None:
        """Applies selected branding schemes, optionally importing a fresh master graph.

        ``source`` is a path or the bytes of a ``.pptx``, a ``.potx`` or a theme package. The colour, font and format
        schemes of one of its masters' themes (``source_master``, needed when it has several) replace this deck's.
        ``import_masters=True`` also brings that master and its layouts into this deck, and ``layout_map`` lists
        ``(destination layout, imported layout)`` index pairs for it. A theme package has no masters, so it raises
        with ``source_master``, ``import_masters`` or ``layout_map``.
        """

    def __new__(cls, path: _Path | _BinaryIO | None = None) -> Presentation: ...
    @staticmethod
    def open(path: _Path | _BinaryIO) -> Presentation:
        """Opens the presentation at ``path`` (or from a seekable binary stream), as ``Presentation(path)`` does. A Strict
        Open XML presentation is read as the Transitional one it twins, and a save writes Transitional.
        """

    @staticmethod
    def from_bytes(bytes: bytes) -> Presentation:
        """Opens a presentation from the bytes of a file, as ``Presentation(BytesIO(data))`` does. A Strict Open XML
        presentation is read as the Transitional one it twins, and a save writes Transitional.
        """
    @staticmethod
    def open_encrypted(path: _Path, password: str) -> Presentation:
        """Opens the password-protected presentation at ``path``.

        A wrong password raises ``PackageError``. ``save`` of the opened deck keeps the password;
        ``remove_password()`` first writes a plain file.
        """

    @staticmethod
    def from_encrypted_bytes(data: bytes, password: str) -> Presentation:
        """Opens a password-protected presentation from the bytes of a file. ``save`` writes the same password back, as
        for ``open_encrypted``.
        """
    def set_header_footer(self, slide_number: bool = True, footer: str | None = None, date: str | None = None, hide_on_title: bool = True, date_format: str = "datetime1", *, date_cache: str | None = None) -> None:
        """Sets the slide number, footer and date of every slide as PowerPoint's Header and Footer dialog does with Apply
        to All, on the masters and layouts too, so a slide added later gets them. ``footer`` is the footer text
        (``None`` for no footer). ``date`` is a fixed text, ``"auto"`` for a date that updates (its field is
        ``date_format``, ``"datetime1"`` by default, and ``date_cache`` the text shown until it is refreshed) or
        ``None`` for no date. ``hide_on_title=True`` leaves the slides on a title layout without any. It raises,
        changing nothing, when a layout lacks a placeholder a slide needs.

        A slide that lacks a slide-number, footer or date placeholder gets one copied from its layout (or master), and
        the ``hf`` flags of the layouts and masters are set to match.
        """
    @property
    def slide_number_start(self) -> int | None:
        """The number the first slide shows (``firstSlideNum``), or ``None`` when the file does not say. Assign an
        ``int`` or ``None``.

        ``None`` is the number 1, as PowerPoint reads a file that does not say.
        """
    @slide_number_start.setter
    def slide_number_start(self, value: int | None) -> None: ...
    @property
    def slide_masters(self) -> SlideMasterCollection:
        """The slide masters of the deck, as a ``SlideMasterCollection``."""
    @property
    def slide_master(self) -> SlideMaster:
        """The first slide master (``slide_masters[0]``), as a ``SlideMaster``."""
    @property
    def core_properties(self) -> CoreProperties:
        """The core properties (title, author, dates), a live view of this presentation."""
    @property
    def app_properties(self) -> AppProperties:
        """The application properties (``docProps/app.xml``), a live view of this presentation."""
    @property
    def custom_properties(self) -> CustomProperties:
        """The custom document properties (``docProps/custom.xml``), a live view of this presentation."""
    @property
    def sections(self) -> tuple[Section, ...]:
        """The presentation sections in order, empty without sections."""
    def set_sections(self, sections: list[tuple[str, list[int]]]) -> None:
        """Replaces the sections with ``(name, slide_indices)`` pairs. The sections must take every slide once, in slide
        order, as PowerPoint requires, and an empty list removes them. A section keeps the id of a current section
        with the same name.

        It raises ``ValueError`` when a slide is missing or repeated.
        """
    @staticmethod
    def from_odp(file: _Path | bytes) -> tuple[Presentation, list[tuple[str, str]]]:
        """Converts an OpenDocument presentation, from a path or bytes, and returns the deck with the ``(path, message)``
        diagnostics of what the conversion changed or left out.
        """
    def to_html(self, *, include_notes: bool = False, skip_hidden: bool = False, inline_images: bool = True) -> str:
        """Returns semantic html text. Use export_html for diagnostics and assets.

        One section per slide, in outline order, with the text escaped and spaces kept as they are.
        """
    def export_html(self, *, include_notes: bool = False, skip_hidden: bool = False, inline_images: bool = True) -> PresentationTextExport:
        """Returns detached semantic text, image assets, and diagnostics."""
    def save_html(self, path: _Path, *, include_notes: bool = False, skip_hidden: bool = False, inline_images: bool = False) -> tuple[str, ...]:
        """Atomically saves semantic text and adjacent assets, returning diagnostics.

        The images go next to ``path``; ``PptxError`` if a file it would write already exists, ``path`` included.
        """
    def to_markdown(self, *, include_notes: bool = False, skip_hidden: bool = False, inline_images: bool = True) -> str:
        """Returns semantic markdown text. Use export_markdown for diagnostics and assets.

        One section per slide, in outline order. Each space of a run of spaces is written as ``&#32;``, the characters
        Markdown and HTML read as markup are escaped, and bold and italic runs become ``<strong>`` and ``<em>``.
        """
    def export_markdown(self, *, include_notes: bool = False, skip_hidden: bool = False, inline_images: bool = True) -> PresentationTextExport:
        """Returns detached semantic text, image assets, and diagnostics."""
    def save_markdown(self, path: _Path, *, include_notes: bool = False, skip_hidden: bool = False, inline_images: bool = False) -> tuple[str, ...]:
        """Atomically saves semantic text and adjacent assets, returning diagnostics.

        The images go next to ``path``; ``PptxError`` if a file it would write already exists, ``path`` included.
        """
    def to_odp(self) -> tuple[bytes, list[tuple[str, str]]]:
        """Serializes the deck as an OpenDocument presentation and returns the bytes with the ``(path, message)``
        diagnostics of what was left out.
        """
    def save_odp(self, path: _Path) -> list[tuple[str, str]]:
        """Saves the deck as an OpenDocument presentation and returns the ``(path, message)`` diagnostics of what was
        left out.
        """
    @_overload
    def render_slides(self, *, dpi: float = 150.0, format: _Literal["png", "jpeg"] = "png", quality: int | None = None, transparent: bool = False, slides: _Sequence[int] | None = None, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> list[bytes]:
        """Renders slides as PNG or JPEG images, one per slide, or as one multi-page TIFF. ``slides`` picks zero-based
        slides, all by default. ``quality`` (JPEG, 90 by default) and ``transparent`` (PNG) raise for another format
        rather than being ignored.
        """
    @_overload
    def render_slides(self, *, dpi: float = 150.0, format: _Literal["tiff"], quality: None = None, transparent: bool = False, slides: _Sequence[int] | None = None, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> bytes: ...
    def to_pdfa(self, profile: _Literal["pdfa-2b", "pdfa-3b"] = "pdfa-2b", *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> bytes:
        """Archival PDF from one caller-font bundle with the selected exact profile."""
    def to_handout_pdf(self, slides_per_page: int = 6, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> bytes:
        """Audience handout PDF. Legal absent masters use read-only neutral defaults."""
    def render_all_handouts(self, slides_per_page: int = 6, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> list[bytes]:
        """The handout pages as PNGs at ``dpi``, a list of ``bytes``, with ``slides_per_page`` slides on each page: 1, 2,
        3, 4, 6 or 9, else ``ValueError``. Fonts as ``to_pdf``.
        """
    def save(self, path: _Path, *, overwrite_source: bool = False) -> None:
        """Saves to ``path``, which refuses the file the presentation was opened from unless ``overwrite_source`` is
        true. Even then it raises ``PackageError``, writing nothing, if that file holds other bytes than the
        presentation was opened from (someone else saved it since): open it again and redo the edits. A
        presentation opened with a password (``open_encrypted``) is saved with the same password;
        ``remove_password()`` first writes a plain file. A signed presentation that was edited keeps its signatures
        marked invalid, and ``verify_signatures`` reports them invalid.

        The file is written through a temporary file and renamed, so a failed save leaves an existing file as it was,
        and an existing file keeps its permissions. The package kind comes from the extension: a ``.potx`` saved as
        ``.pptx`` becomes a presentation, and a ``.pdf`` raises ``ValueError`` (use ``to_pdf``).
        """

    @property
    def is_password_protected(self) -> bool:
        """Whether ``save`` writes the file protected by a password: true for a file opened with a password
        (``open_encrypted``, ``from_encrypted_bytes``) or after ``save_encrypted``, until ``remove_password()``.
        """

    def remove_password(self) -> None:
        """Makes the next ``save`` write a plain file: a presentation opened with a password is otherwise saved with the same
        password. ``save_encrypted`` is unchanged, and makes its password the one later saves keep.
        """

    def save_encrypted(self, path: _Path, password: str, *, overwrite_source: bool = False) -> None:
        """Saves to ``path`` protected by ``password``, as ``save`` does. Later ``save`` calls keep this password."""

    def to_encrypted_bytes(self, password: str) -> bytes:
        """The bytes of the presentation protected by ``password``."""
    def to_bytes(self) -> bytes:
        """The bytes of the presentation as a plain file, also for one opened with a password (``to_encrypted_bytes``
        protects it); ``save`` writes a path.
        """
    def to_pdf_with_diagnostics(self, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> tuple[bytes, tuple[str, ...]]:
        """``to_pdf`` and the messages about what the render approximated or left out, as ``(pdf_bytes, messages)``."""
    def to_pdf(self, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> bytes:
        """The deck as a PDF, one page per slide, as ``bytes``. Fonts: the fonts embedded in the deck, then ``fonts`` (a
        list of ``(family, bytes)``) and the directories ``font_dir`` or ``font_dirs`` (not both: ``ValueError``),
        then the bundled fonts, then a system font for a character those lack. ``bundled_fonts_only=True`` leaves out
        the system fonts, so the render is the same on every machine and a missing character is drawn as an empty box
        that a diagnostic names.
        """
    def render_slide_to_png_with_diagnostics(self, slide_index: int, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> tuple[bytes | None, tuple[str, ...]]:
        """``render_slide_to_png`` and the messages of that slide's render, as ``(png_or_none, messages)``."""
    def render_slide_to_png(self, slide_index: int, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> bytes | None:
        """One slide as a PNG at ``dpi``, as ``bytes``, or ``None`` when ``slide_index`` (zero-based) is past the last
        slide. Only that slide is laid out. Fonts as ``to_pdf``.
        """
    def render_all_slides_with_diagnostics(self, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> tuple[list[bytes], tuple[str, ...]]:
        """``render_all_slides`` and the messages about the render, as ``(pngs, messages)``."""
    def render_all_slides(self, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> list[bytes]:
        """Every slide as a PNG at ``dpi``, a list of ``bytes`` in slide order. Fonts as ``to_pdf``; ``render_slides``
        also picks slides and formats.
        """
    def text_layout(self, *, width_factor: float = 1.0, slides: _Sequence[int] | None = None, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None) -> tuple[TextFrameLayout, ...]:
        """Where the text of each slide shape breaks into lines, as a tuple of ``TextFrameLayout`` in slide then draw
        order, measured with the renderer's line breaker. ``width_factor`` scales every usable width first (``0.95``
        asks whether the text still fits a narrower frame); ``slides`` limits the measure to those zero-based slides
        (an empty, repeated or unknown index raises). ``fonts``, ``font_dir`` and ``font_dirs`` add fonts to the
        embedded and bundled ones.

        Table cells and speaker notes are not measured here: ``fit_report`` covers them.
        """
    def to_notes_pdf(self, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> bytes:
        """The notes pages of the deck as a PDF, as ``bytes``. Fonts: the fonts embedded in the deck, then ``fonts`` (a
        list of ``(family, bytes)``) and the directories ``font_dir`` or ``font_dirs`` (not both: ``ValueError``),
        then the bundled fonts, then a system font for a character those lack. ``bundled_fonts_only=True`` leaves out
        the system fonts, so the render is the same on every machine and a missing character is drawn as an empty box
        that a diagnostic names.
        """
    def to_notes_pdf_with_diagnostics(self, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> tuple[bytes, tuple[str, ...]]:
        """``to_notes_pdf`` and the messages about the render, as ``(pdf_bytes, messages)``."""
    def render_all_notes(self, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> list[bytes]:
        """The notes pages as PNGs at ``dpi``, a list of ``bytes``. Fonts as ``to_pdf``."""
    def render_all_notes_with_diagnostics(self, dpi: float = 150.0, *, fonts: _Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None, bundled_fonts_only: bool = False) -> tuple[list[bytes], tuple[str, ...]]:
        """``render_all_notes`` and the messages about the render, as ``(pngs, messages)``."""
    def try_replace_text(
        self, placeholder: str, replacement: str, *, expect: int | None = None
    ) -> int:
        """Replaces literal text in slides and speaker notes and returns the count.

        With ``expect``, the replacement runs on a clone, so a count that differs raises and leaves the presentation
        and its revision as they were. Both paths prepare owner retirement before publication. The revision advances
        once only when something was replaced.

        A match that spans several runs is replaced, and the replacement takes the formatting of the first run it
        touches. Without ``expect`` a text that is not found returns 0.
        """
    def replace_all(
        self, pairs: _Sequence[tuple[str, str] | tuple[str, str, int | None]]
    ) -> tuple[int, ...]:
        """Applies an ordered counted batch and publishes one owner revision.

        It applies all the pairs or none: a pair whose count differs from its expected count raises
        ``ReplacementCountError`` and nothing changes.
        """
    def replace_text(
        self, placeholder: str, replacement: str, *, expect: int | None = None
    ) -> int:
        """Alias for the checked literal replacement operation."""
    def validate(self) -> tuple[ValidationIssue, ...]:
        """Returns every package and PresentationML invariant violation of the package ``save`` would write, the check
        ``oxoffice pptx validate`` runs on a file: the same issues for the same deck.

        The kinds include ``shared_slide_part``, a comments or notes part that two slides relate to, and
        ``shared_master_theme``, a notes master and a slide master that relate to one theme part (PowerPoint asks to repair
        such a deck when the notes master list comes before the slide list), and ``repeated_xml_child`` and
        ``misplaced_xml_child``, an element written twice or out of its place, which PowerPoint opens: ``fix_file``
        fixes those it can without changing what the deck shows.
        """
    def convert_comments(self, format: _Literal["classic"]) -> tuple[ConvertedComment, ...]:
        """Converts every modern comment to a classic one (the format PowerPoint 2007 to 2019 wrote), for Google Slides,
        which shows classic comments only. ``format`` must be ``"classic"``. Returns each converted comment with what
        it lost.
        """
    def compatibility_report(self, target: _Literal["google-slides"]) -> tuple[CompatibilityItem, ...]:
        """Returns what ``target`` (``"google-slides"``) drops or shows differently in this deck: slides first, then
        layouts and masters.
        """
    @property
    def slide_width(self) -> _Length | None:
        """The slide width as a ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the deck has no slide size.
        Assign an ``int`` (EMU) or a ``Length``, between 1 and 56 inches, else ``ValueError``.
        """
    @slide_width.setter
    def slide_width(self, value: int) -> None: ...
    @property
    def slide_height(self) -> _Length | None:
        """The slide height as a ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the deck has no slide size.
        Assign an ``int`` (EMU) or a ``Length``, between 1 and 56 inches, else ``ValueError``.
        """
    @slide_height.setter
    def slide_height(self, value: int) -> None: ...
    @property
    def comment_authors(self) -> tuple[CommentAuthor, ...]:
        """The authors of the modern comments of the deck, as a tuple of ``CommentAuthor``."""
    def add_comment_author(
        self,
        *,
        id: str,
        name: str,
        user_id: str,
        provider_id: str,
        initials: str | None = None,
    ) -> None:
        """Adds a comment author with the id ``id`` that comments then name in ``author_id``; ``initials`` is optional.
        An empty field, or an id already used, raises.

        ``id`` must be a GUID in braces, such as ``{9B2E4F10-6A57-4C1D-8E3B-2D7C5A1F0E44}``, else ``PptxError``.
        """
    @property
    def slide_layouts(self) -> SlideLayoutCollection:
        """The slide layouts of the deck, as a ``SlideLayoutCollection``."""
    def changed_slides(self, other: Presentation) -> list[int]:
        """The zero-based slides of this deck that are not drawn as the slide in the same position of ``other``, an
        earlier version of it: the check after an edit, and the argument of ``render_slides(slides=...)``. Slides are
        compared by position, by what they draw (a text and a formatting change alike), with the bundled fonts only; a
        slide past the end of ``other`` is changed. Compare ``len`` of both for a different slide count. Slides are
        zero-based here, one-based in the CLI.
        """
        ...
    def contact_sheet(self, slides: _Sequence[int] | None = None, *, dpi: float = 150.0, columns: int = 0, max_size: int = 1600) -> bytes:
        """One PNG of the zero-based ``slides`` (all by default) as thumbnails numbered with their one-based slide
        number, in a grid of ``columns`` (0 chooses the number that makes them largest). ``dpi`` is the most the
        thumbnails use; the longest side of the image stays within ``max_size`` pixels, the thumbnails shrinking to
        fit; a selection too large to read raises the presentation error. Bundled fonts only (the CLI uses system
        fonts unless ``--bundled-fonts-only``); slides are zero-based, labels one-based.
        """
        ...
    def fit_report(self, *, fonts: list[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None) -> FitReport:
        """Read-only fit facts from the shared native solver, with caller fonts.

        It reports every text owner of the deck: slides, layouts, masters, notes pages and masters, and table cells,
        always the whole deck.
        """
    def refresh_autofit(self, *, fonts: list[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None) -> AutofitRefreshResult:
        """Explicit authoring transaction. Existing content handles keep their paths.

        It writes the stored autofit only for the frames whose ``auto_size`` asks for one (``TEXT_TO_FIT_SHAPE`` or
        ``SHAPE_TO_FIT_TEXT``) and leaves the others as they are. A shrink-text frame whose text fits at no scale gets
        the smallest scale, as in PowerPoint, and its update carries a diagnostic that says the text overflows.
        """
    @property
    def slides(self) -> SlideCollection:
        """The slides of the deck, as a ``SlideCollection`` (``len``, indexing, iteration, ``add_slide``)."""


@_final
class SlideLayout:
    """A slide layout: the template a slide is built from, with its own shapes and placeholders."""

    @property
    def element(self) -> Element:
        """The layout's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace)."""
    def __new__(cls, *, _private: _Never) -> SlideLayout: ...
    @property
    def name(self) -> str | None:
        """The name of the layout (``cSld name``), or ``None``. Assign a ``str`` or ``None``."""
    @name.setter
    def name(self, value: str | None) -> None: ...
    @property
    def slide_master(self) -> SlideMaster:
        """The ``SlideMaster`` the layout belongs to."""
    @property
    def used_by_slides(self) -> tuple[Slide, ...]:
        """The slides that use this layout, as a tuple of ``Slide``."""
    @property
    def shapes(self) -> ShapeCollection:
        """All the shapes of the layout, as a ``ShapeCollection``."""
    @property
    def placeholders(self) -> PlaceholderCollection:
        """The placeholders of the layout, as a ``PlaceholderCollection``."""
    @property
    def background(self) -> Background:
        """The ``Background`` of the layout, which its slides inherit when they follow it."""
    @property
    def show_master_shapes(self) -> bool | None:
        """Whether the shapes of the master show on slides of this layout (``showMasterSp``); ``None`` when the file does
        not say, which PowerPoint reads as ``True``. Assign ``True``, ``False`` or ``None``.
        """
    @show_master_shapes.setter
    def show_master_shapes(self, value: bool | None) -> None: ...
    @property
    def follow_master_background(self) -> bool:
        """Whether the layout takes the background of its master, which is so when it has none of its own. Assigning
        ``True`` removes the layout's own background.
        """
    @follow_master_background.setter
    def follow_master_background(self, value: bool) -> None: ...
    def __eq__(self, other: object, /) -> bool: ...


@_final
class SlideLayoutCollection:
    """The slide layouts of a slide master."""

    def __new__(cls, *, _private: _Never) -> SlideLayoutCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> SlideLayout: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[SlideLayout]: ...
    def __iter__(self) -> _Iterator[SlideLayout]: ...
    def index(self, slide_layout: SlideLayout) -> int:
        """Returns the zero-based index of a layout of this presentation."""
    def duplicate(self, layout: SlideLayout) -> SlideLayout:
        """Duplicates one layout into a fresh part owned by the same master.

        The copy keeps the name of the original.
        """
    def remove(self, layout: SlideLayout) -> None:
        """Removes ``layout`` from the presentation. Raises ``PptxError`` when a slide or anything else still uses it, and
        ``ValueError`` when it belongs to another presentation.
        """


@_final
class Slide:
    """One slide of a presentation: its shapes, placeholders, notes, comments, background, transition and layout.

    The first slide id of a new deck is 256. Two ``Slide`` handles of the same slide compare equal, and a ``Slide`` is
    not hashable.
    """

    @property
    def slide_id(self) -> int:
        """The id of the slide (``p:sldId``), stable when slides are moved. It is not its position: use
        ``slides.index(slide)``.
        """
    @property
    def element(self) -> Element:
        """The slide's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace)."""
    @property
    def media(self) -> tuple[MediaInfo, ...]:
        """The audio and video of the slide in draw order, as a tuple of ``MediaInfo``."""
    def extract_media(self, shape_id: int) -> bytes | None:
        """The bytes of the embedded media of the shape ``shape_id``, or ``None`` when the media is linked."""
    def replace_media(self, shape_id: int, media_file: _ImageFile, mime_type: str | None = None) -> None:
        """Replaces the media of the shape ``shape_id`` with ``media_file`` (a path, ``bytes`` or a binary stream),
        keeping the shape, its poster and its timing. ``mime_type`` is read from the file name when not given.
        """
    def remove_media(self, shape_id: int) -> None:
        """Removes the media shape ``shape_id`` and the parts only it used."""
    @property
    def transition(self) -> SlideTransition:
        """The ``SlideTransition`` of the slide."""
    @property
    def header_footer(self) -> HeaderFooter:
        """The ``HeaderFooter`` of the slide: its slide number, footer and date."""
    def __new__(cls, *, _private: _Never) -> Slide: ...
    def __eq__(self, other: object, /) -> bool: ...
    __hash__: _ClassVar[None]  # type: ignore[assignment]
    @property
    def show_master_shapes(self) -> bool | None:
        """Whether the shapes of the layout and master show on the slide (``showMasterSp``); ``None`` when the file does
        not say, which PowerPoint reads as ``True``. Assign ``True``, ``False`` or ``None``.
        """
    @show_master_shapes.setter
    def show_master_shapes(self, value: bool | None) -> None: ...
    @property
    def shapes(self) -> ShapeCollection:
        """All the shapes of the slide, as a ``ShapeCollection``."""
    @property
    def placeholders(self) -> PlaceholderCollection:
        """The placeholders of the slide, as a ``PlaceholderCollection``."""
    @property
    def has_notes_slide(self) -> bool:
        """Whether the slide has speaker notes. Unlike ``notes_slide`` it does not create them."""
    @property
    def notes_slide(self) -> NotesSlide:
        """The ``NotesSlide`` of the slide. Reading it creates an empty notes slide when the slide has none; test
        ``has_notes_slide`` first to avoid that.
        """
    @property
    def notes_text(self) -> str | None:
        """The speaker notes as text, or ``None`` when the slide has no notes slide. Assign a ``str`` to replace the
        notes, creating the notes slide when needed.
        """
    @notes_text.setter
    def notes_text(self, value: str) -> None: ...
    def try_replace_text(
        self,
        placeholder: str,
        replacement: str,
        *,
        expect: int | None = None,
        notes: bool = True,
    ) -> int:
        """Replaces literal text on this slide, and in its speaker notes when ``notes`` is true, and returns the count.

        The contract is ``Presentation.try_replace_text`` restricted to this slide: with ``expect``, a count that
        differs raises and leaves the presentation and its revision as they were, and the revision advances once only
        when something was replaced. The native call works on a copy of this slide alone.
        """
    @property
    def slide_layout(self) -> SlideLayout:
        """The ``SlideLayout`` the slide uses. Assign a layout of this presentation to move the slide to it; placeholders
        the new layout does not place keep the geometry they inherited.
        """
    @slide_layout.setter
    def slide_layout(self, value: SlideLayout) -> None: ...
    @property
    def hidden(self) -> bool:
        """Whether the slide is hidden in the slide show. Assignable."""
    @hidden.setter
    def hidden(self, value: bool) -> None: ...
    @property
    def background(self) -> Background:
        """The ``Background`` of the slide."""
    @property
    def follow_master_background(self) -> bool:
        """Whether the slide inherits its background from its layout and master."""
    @follow_master_background.setter
    def follow_master_background(self, value: bool) -> None: ...
    @property
    def classic_comments(self) -> tuple[ClassicComment, ...]:
        """The classic comments of the slide (PowerPoint 2007 to 2019, Google Slides), read only, as a tuple of
        ``ClassicComment``.
        """
    @property
    def comments(self) -> tuple[Comment, ...]:
        """The modern comments of the slide, oldest first, as a tuple of ``Comment`` with their replies."""
    def add_comment(
        self, *, id: str, author_id: str, created: str, text: str,
        shape_id: int | None = None, text_start: int | None = None,
        text_length: int | None = None,
    ) -> None:
        """Adds a modern comment, with the ``id``, ``author_id`` (an author added with
        ``presentation.add_comment_author``), ``created`` (the string to write, an ISO 8601 date and time) and
        ``text`` you give. ``shape_id`` anchors it to a shape and, with both ``text_start`` and ``text_length``
        (characters), to a range of its text; ``text_start`` and ``text_length`` need each other and ``shape_id``,
        else ``ValueError``.

        ``id`` must be a GUID in braces and ``created`` an ``xsd:dateTime`` such as ``2026-11-21T10:00:00Z``, else
        ``PptxError``. An unknown author or a ``shape_id`` that no shape has raises ``PptxError`` and changes nothing.
        """
    def reply_to_comment(
        self,
        comment_id: str,
        *,
        id: str,
        author_id: str,
        created: str,
        text: str,
    ) -> None:
        """Adds a reply to the comment ``comment_id``, with the ``id``, ``author_id``, ``created`` and ``text`` you give.
        An unknown comment id raises.
        """
    def resolve_comment(self, comment_id: str) -> None:
        """Marks one comment thread resolved. A reply id is an unknown id."""
    def remove_comment(self, comment_id: str) -> None:
        """Removes one comment thread with its replies, or one reply."""
    def move_comment(self, from_: int, to: int) -> None:
        """Moves the comment at position ``from_`` to position ``to`` (zero-based) among the comments of the slide."""
    def move_reply(self, comment_id: str, from_: int, to: int) -> None:
        """Moves the reply at position ``from_`` of the comment ``comment_id`` to position ``to`` (zero-based) among its
        replies.
        """


@_final
class NotesSlide:
    """The notes owner of one checked physical slide."""

    def __new__(cls, *, _private: _Never) -> NotesSlide: ...
    @property
    def notes_text_frame(self) -> NotesTextFrame | None:
        """The ``NotesTextFrame`` of the one direct notes body, or ``None`` when there is no body; a body that is
        grouped, in alternate content or repeated raises.
        """

@_final
class NotesTextFrame:
    """A scalar frame admitted only for one exact direct notes-body owner."""

    def __new__(cls, *, _private: _Never) -> NotesTextFrame: ...
    @property
    def text(self) -> str:
        """The text of the notes body, paragraphs joined by newlines. Assign a ``str`` to replace it."""
    @text.setter
    def text(self, value: str) -> None: ...

@_final
class SlideCollection:
    """The slides of a presentation, in order, indexed from zero."""

    def __new__(cls, *, _private: _Never) -> SlideCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Slide: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Slide]: ...
    def __iter__(self) -> _Iterator[Slide]: ...
    def add_slide(self, layout: SlideLayout) -> Slide:
        """Appends a slide that uses ``layout`` (a layout of this presentation, else ``ValueError``), with the
        placeholders of the layout, and returns it as a ``Slide``.
        """
    def add_slide_at(self, layout: SlideLayout, position: int) -> Slide:
        """Adds a slide built on ``layout`` so that it ends up at the zero-based index ``position``; the current slide
        count appends it. Raises ``PptxError`` when ``position`` is past the end, and
        ``ValueError`` when ``layout`` belongs to another presentation.
        """
    def import_slide(
        self, slide: Slide, layout: SlideLayout | None = None, index: int | None = None,
        *, keep_source_formatting: bool = False,
    ) -> Slide:
        """Imports one slide, appending by default, with optional source formatting. With it, notes text in East Asian or
        complex scripts takes this deck's script fonts where the source theme leaves them automatic.

        Without ``layout`` the copy takes the layout of this deck with the name of its source layout, and
        ``PptxError`` (``no layout named``) when there is none. ``layout`` together with ``keep_source_formatting``
        raises ``PptxError``, here and in ``import_slides``. Both decks are read as they are in memory, unsaved edits
        included.
        """
    def import_slide_with_diagnostics(
        self, slide: Slide, layout: SlideLayout | None = None, index: int | None = None,
        *, keep_source_formatting: bool = False,
    ) -> tuple[Slide, tuple[str, ...]]:
        """Imports one slide and returns every dropped-jump diagnostic. With keep_source_formatting, notes text in East
        Asian or complex scripts takes this deck's script fonts where the source theme leaves them automatic.

        The diagnostics name each jump to a slide that was not imported, which is dropped. When the source embeds
        fonts and this deck declines (``embed_true_type_fonts`` is ``False``, or unset on a deck that holds faces),
        each face of the imported text is left out and named too. Otherwise those faces come with the slide, and
        ``embed_true_type_fonts`` is turned on when one is copied.
        """
    def import_slides(
        self, source: Presentation, indexes: _Sequence[int] | None = None,
        *, layout: SlideLayout | None = None, index: int | None = None,
        keep_source_formatting: bool = False, keep_sections: bool = False,
        slide_map: _Sequence[tuple[int, int]] | None = None,
    ) -> tuple[tuple[Slide, ...], tuple[str, ...]]:
        """Imports selected source indexes in caller order, or all source slides. Slide maps contain source and existing
        destination indexes before insertion. With keep_source_formatting, notes text in East Asian or complex scripts
        takes this deck's script fonts where the source theme leaves them automatic.
        Imports slides of the presentation ``source``: the zero-based ``indexes`` in the order given (negative counts
        from the end), or all of them, copied to consecutive positions from ``index`` (the end by default). Each copy
        takes ``layout`` when given, else the first layout of this deck named like its source layout;
        ``keep_source_formatting=True`` relates it to a copy of its source layout and master instead.
        ``keep_sections`` brings the source sections, and ``slide_map`` lists ``(source, destination)`` index pairs so
        that a jump to a slide not imported still points at a slide of this deck. Returns ``(slides, diagnostics)``:
        the new ``Slide`` objects and one message for each jump that could not be kept.

        A jump between two imported slides is kept. ``keep_sections=True`` brings the sections of the source and puts
        the slides this deck already has in a section named ``Default Section``. The diagnostics also name the embedded
        fonts left out, as in ``import_slide_with_diagnostics``.
        """
    def remove(self, slide: Slide) -> None:
        """Removes one slide of this presentation with its notes and owned media."""
    def duplicate(self, slide: Slide) -> Slide:
        """Duplicates one slide of this presentation with its notes, modern comments and legacy comments right after the
        source, and returns the new slide.
        """
    def index(self, slide: Slide) -> int:
        """Returns the live zero-based position of one slide of this presentation.

        Raises ``ValueError`` for a slide of another presentation.
        """
    def move(self, from_: int, to: int) -> None:
        """Moves the slide at ``from_`` so that it ends up at index ``to``."""


@_final
class Background:
    """The background of one slide, like python-pptx ``_Background``."""

    def __new__(cls, *, _private: _Never) -> Background: ...
    @property
    def fill(self) -> FillFormat:
        """The slide's own background fill. Reading it never changes the slide."""


@_final
class Shape:
    """A shape on a slide, layout or master: autoshape, picture, table, chart, group, connector, placeholder or other
    graphic frame.
    """

    @property
    def _element(self) -> _Never: ...
    @property
    def alt_text(self) -> str | None:
        """The alternative text (``descr``) read by screen readers, or ``None``. Assign ``None`` to remove it."""
    @alt_text.setter
    def alt_text(self, value: str | None) -> None: ...
    @property
    def alt_title(self) -> str | None:
        """The alternative title (``title``), or ``None``. Assign ``None`` to remove it."""
    @alt_title.setter
    def alt_title(self, value: str | None) -> None: ...
    @property
    def decorative(self) -> bool:
        """Whether the shape is marked decorative, so that screen readers skip it. Assignable.

        It is PowerPoint's ``Mark as decorative``, and ``alt_text`` and ``decorative`` work on every kind of shape,
        tables and connectors included.
        """
    @decorative.setter
    def decorative(self, value: bool) -> None: ...
    @property
    def element(self) -> Element:
        """The shape's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace). There is no lxml tree:
        ``_element`` raises.
        """
    @property
    def has_chart(self) -> bool:
        """Whether the shape is a chart."""
    @property
    def chart(self) -> Chart:
        """The ``Chart`` of a chart shape; raises ``ShapeKindError`` when ``has_chart`` is false."""
    @property
    def is_placeholder(self) -> bool:
        """Whether the shape is a placeholder."""
    @property
    def placeholder_format(self) -> PlaceholderFormat:
        """The ``PlaceholderFormat`` (``idx``, ``type``) of a placeholder; raises ``ShapeKindError`` on a shape that is
        not one.
        """
    def __new__(cls, *, _private: _Never) -> Shape: ...
    @property
    def click_action(self) -> ShapeClickAction:
        """The ``ShapeClickAction`` of the shape: what a click does in a slide show (``target_slide``, ``hyperlink``)."""
    @property
    def left(self) -> _Length | None:
        """The distance from the left edge of the slide, as a ``Length`` (EMU; ``.inches``, ``.pt``). ``None`` when the
        shape has no transform of its own (a placeholder inheriting it from its layout: ``effective_geometry``).
        Assign an ``int`` (EMU) or a ``Length``.

        Assigning ``left``, ``top``, ``width`` or ``height`` on such a placeholder first copies the whole inherited
        position and size, then changes that one value.
        """
    @left.setter
    def left(self, value: int) -> None: ...
    @property
    def top(self) -> _Length | None:
        """The distance from the top edge of the slide, as a ``Length`` (EMU; ``.inches``, ``.pt``). ``None`` when the
        shape has no transform of its own (a placeholder inheriting it from its layout: ``effective_geometry``).
        Assign an ``int`` (EMU) or a ``Length``.
        """
    @top.setter
    def top(self, value: int) -> None: ...
    @property
    def width(self) -> _Length | None:
        """The width, as a ``Length`` (EMU; ``.inches``, ``.pt``). ``None`` when the shape has no transform of its own (a
        placeholder inheriting it from its layout: ``effective_geometry``). Assign an ``int`` (EMU) or a ``Length``,
        zero or more.
        """
    @width.setter
    def width(self, value: int) -> None: ...
    @property
    def height(self) -> _Length | None:
        """The height, as a ``Length`` (EMU; ``.inches``, ``.pt``). ``None`` when the shape has no transform of its own
        (a placeholder inheriting it from its layout: ``effective_geometry``). Assign an ``int`` (EMU) or a
        ``Length``, zero or more.
        """
    @height.setter
    def height(self, value: int) -> None: ...
    @property
    def flip_h(self) -> bool:
        """Whether the shape is flipped horizontally. Raises ``ValueError`` on a shape with no flip flags (opaque
        content). Assignable.
        """
    @flip_h.setter
    def flip_h(self, value: bool) -> None: ...
    @property
    def flip_v(self) -> bool:
        """Whether the shape is flipped vertically. Raises ``ValueError`` on a shape with no flip flags (opaque content).
        Assignable.
        """
    @flip_v.setter
    def flip_v(self, value: bool) -> None: ...
    @property
    def begin_x(self) -> _Length | None:
        """The x of the start of a connector, as a ``Length`` (EMU). Assign an ``int`` (EMU) or a ``Length``; it raises
        ``ValueError`` out of the slide coordinate range and on a shape that is not a connector.
        """
    @begin_x.setter
    def begin_x(self, value: int) -> None: ...
    @property
    def begin_y(self) -> _Length | None:
        """The y of the start of a connector, as a ``Length`` (EMU). Assign an ``int`` (EMU) or a ``Length``; it raises
        ``ValueError`` out of the slide coordinate range and on a shape that is not a connector.
        """
    @begin_y.setter
    def begin_y(self, value: int) -> None: ...
    @property
    def end_x(self) -> _Length | None:
        """The x of the end of a connector, as a ``Length`` (EMU). Assign an ``int`` (EMU) or a ``Length``; it raises
        ``ValueError`` out of the slide coordinate range and on a shape that is not a connector.
        """
    @end_x.setter
    def end_x(self, value: int) -> None: ...
    @property
    def end_y(self) -> _Length | None:
        """The y of the end of a connector, as a ``Length`` (EMU). Assign an ``int`` (EMU) or a ``Length``; it raises
        ``ValueError`` out of the slide coordinate range and on a shape that is not a connector.
        """
    @end_y.setter
    def end_y(self, value: int) -> None: ...
    def begin_connect(self, shape: Shape, site: int) -> None:
        """Glues the start of this connector to connection site ``site`` of ``shape``, which must be on the same slide.

        The sites of a rectangle are numbered 0 top, 1 left, 2 bottom and 3 right. Assigning ``begin_x`` or
        ``begin_y`` afterwards releases the glue; ``end_x`` and ``end_y`` do the same for the end.
        """
    def end_connect(self, shape: Shape, site: int) -> None:
        """Glues the end of this connector to connection site ``site`` of ``shape``, which must be on the same slide."""
    def ungroup(self) -> list[Shape]:
        """Replaces the group by its members, which keep their place in the z-order, and returns them as a list of
        ``Shape``. Raises on a shape that is not a group.
        """
    def remove_style(self) -> None:
        """Removes ``p:style`` from a shape or connector. Absence is not an error.

        A picture, table, group, or alternate content raises and does not publish.
        """
    def effective_geometry(self) -> tuple[_Length, _Length, _Length, _Length] | None:
        """Left, top, width and height as rendering places the shape.

        A placeholder without its own transform reports the one it inherits from its layout and master, where ``left``
        and the other properties report ``None``.
        """
    @property
    def shape_id(self) -> int | None:
        """The id of the shape on its slide (``cNvPr id``), or ``None``. It is not a position in ``slide.shapes``."""
    @property
    def name(self) -> str | None:
        """The name of the shape (``cNvPr name``), or ``None``. Assign a ``str``."""
    @name.setter
    def name(self, value: str) -> None: ...
    @property
    def rotation(self) -> float:
        """Clockwise rotation in degrees, normalized to ``0.0 <= rotation < 360.0``."""
    @rotation.setter
    def rotation(self, value: float) -> None: ...
    @property
    def shape_type(self) -> _MSO_SHAPE_TYPE | None:
        """The ``MSO_SHAPE_TYPE`` of the shape (``PICTURE``, ``TABLE``, ``CHART``, ``GROUP``, ``PLACEHOLDER``,
        ``TEXT_BOX``, ``AUTO_SHAPE``, ``LINE``...), or ``None`` for content it does not classify.
        """
    @property
    def auto_shape_type(self) -> _MSO_SHAPE | None:
        """The ``MSO_SHAPE`` member of an auto shape's preset geometry.

        A picture reports its mask, or ``None`` without a preset. Any other shape raises ``ValueError``, as
        python-pptx does.
        """
    @auto_shape_type.setter
    def auto_shape_type(self, value: _MSO_SHAPE | str) -> None: ...
    @property
    def adjustments(self) -> AdjustmentCollection:
        """The adjustment values of an auto shape's preset geometry, as an ``AdjustmentCollection``; raises
        ``ShapeKindError`` on any other shape.
        """
    @property
    def fill(self) -> FillFormat:
        """The ``FillFormat`` of the shape; raises ``ShapeKindError`` on a shape with no shape properties."""
    @property
    def line(self) -> LineFormat:
        """The ``LineFormat`` of the outline; raises ``ShapeKindError`` on a shape with no shape properties."""
    @property
    def shadow(self) -> ShadowFormat:
        """The shadow of a shape, picture, connector, or group.

        A graphic frame raises ``NotImplementedError``, as in python-pptx.
        """
    @property
    def theme_effect_index(self) -> int | None:
        """The theme effect style index the shape's ``p:style`` references, or ``None`` without one. Writing 0 removes
        the theme's effect, such as the shadow of a connector from ``add_connector``. The setter takes an ``int``
        only: ``None`` is refused, because dropping ``p:style`` would leave a connector without a direct line
        invisible.

        The setter raises ``PptxError`` on a shape that has no ``p:style``.
        """
    @theme_effect_index.setter
    def theme_effect_index(self, value: int) -> None: ...
    @property
    def xml(self) -> bytes:
        """The shape element serialized on its own, as bytes."""
    @property
    def image(self) -> Image:
        """The ``Image`` of a picture; raises ``ShapeKindError`` (an ``AttributeError``) on a shape that is not a
        picture.
        """
    @property
    def crop_left(self) -> float:
        """The share of the image cropped from the picture's left edge."""
    @crop_left.setter
    def crop_left(self, value: float) -> None: ...
    @property
    def crop_top(self) -> float:
        """The share of the image cropped from the picture's top edge."""
    @crop_top.setter
    def crop_top(self, value: float) -> None: ...
    @property
    def crop_right(self) -> float:
        """The share of the image cropped from the picture's right edge."""
    @crop_right.setter
    def crop_right(self, value: float) -> None: ...
    @property
    def crop_bottom(self) -> float:
        """The share of the image cropped from the picture's bottom edge."""
    @crop_bottom.setter
    def crop_bottom(self, value: float) -> None: ...
    def insert_picture(self, image_file: _ImageFile) -> Shape:
        """Replaces this picture placeholder and returns the new picture owner.

        It works on a picture placeholder only: a content placeholder raises ``PptxError``. The picture is cropped to
        fill the frame.
        """
    def replace_image(self, image_file: _ImageFile) -> None:
        """Replaces the picture's image, keeping its position, size, and crop."""
    @property
    def shapes(self) -> ShapeCollection:
        """The members of a group, as a ``ShapeCollection``."""
    @property
    def text(self) -> str:
        """The text of the shape, paragraphs joined by newlines; for a table, the rows joined by newlines and the cells
        by tabs. Raises ``ShapeKindError`` on a shape with no text. Assign a ``str`` to replace the text, one
        paragraph per line.
        """
    @text.setter
    def text(self, value: str) -> None: ...
    @property
    def has_text_frame(self) -> bool:
        """Whether the shape has a text frame."""
    @property
    def text_frame(self) -> TextFrame:
        """The ``TextFrame`` of the shape; raises ``ShapeKindError`` when ``has_text_frame`` is false."""
    @property
    def has_table(self) -> bool:
        """Whether the shape is a table."""
    @property
    def table(self) -> Table:
        """The ``Table`` of a table shape; raises ``ShapeKindError`` when ``has_table`` is false."""


@_final
class ShapeCollection:
    """The shapes of a slide, layout, master or group, in z-order, back to front."""

    def add_chart(self, chart_type: int, left: int, top: int, width: int, height: int, chart_data: object) -> Shape:
        """Adds a chart of ``chart_type`` (an ``XL_CHART_TYPE`` integer) at ``left``, ``top`` with the size ``width`` by
        ``height`` (``int`` EMU or ``Length``), filled with ``chart_data`` (``CategoryChartData`` or ``XyChartData``),
        and returns its ``Shape``. Only on a slide's own shapes, not in a group; an unsupported chart type raises
        ``ValueError``.

        The ``XL_CHART_TYPE`` members are python-pptx's: ``AREA``, ``COLUMN_CLUSTERED``, ``DOUGHNUT``, ``PIE``,
        ``RADAR``, the lines (``LINE`` draws no markers, ``LINE_MARKERS`` does, with their stacked forms) and the
        scatters (``XY_SCATTER`` draws markers only, ``XY_SCATTER_LINES`` joins them, with the smooth and no-marker
        forms).
        """
    def add_movie(self, movie_file: _ImageFile, left: int, top: int, width: int, height: int, poster_frame_image: _ImageFile | None = None, mime_type: str | None = None) -> Shape:
        """Adds a video, or an audio clip for an ``audio/`` type, played on click, with ``poster_frame_image`` shown
        until it plays, as python-pptx ``add_movie`` does. Without a poster a black frame shows. ``mime_type``
        defaults to the one the file extension names.

        ``mime_type`` is required, else ``ValueError``, when the file has no known extension (a ``bytes`` or stream
        source has none).
        """
    def __new__(cls, *, _private: _Never) -> ShapeCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Shape: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Shape]: ...
    def __iter__(self) -> _Iterator[Shape]: ...
    def walk(self) -> list[tuple[int, Shape]]:
        """Every shape of this collection and of the groups below it, depth first in z-order, a group before its
        children, as ``(depth, shape)`` pairs: depth 0 for the shapes of this collection. An alternate-content block
        is listed but not entered, since its fallback members cannot be edited; its own ``.shapes`` reads them.
        """
    @property
    def title(self) -> Shape | None:
        """The title placeholder of the slide (``title`` or ``ctrTitle``), or ``None`` when there is none."""
    @property
    def placeholders(self) -> PlaceholderCollection:
        """The placeholders of the slide, as a ``PlaceholderCollection``."""
    def add_textbox(self, left: int, top: int, width: int, height: int) -> Shape:
        """Adds an empty text box at ``left``, ``top`` with the size ``width`` by ``height`` (``int`` EMU or ``Length``)
        and returns its ``Shape``.
        """
    def add_shape(
        self, shape_type: _MSO_SHAPE | str, left: int, top: int, width: int, height: int
    ) -> Shape:
        """Adds an auto shape of the preset ``shape_type`` (an ``MSO_SHAPE`` member or its name) at ``left``, ``top``
        with the size ``width`` by ``height`` (``int`` EMU or ``Length``) and returns its ``Shape``.

        It writes the ``p:style`` python-pptx writes: the line and fill of ``accent1``, the theme's effect style 2 and
        the minor font in ``lt1``. ``add_textbox`` writes no style, and ``add_connector`` one with effect style 1. A
        negative width or height raises ``PptxError``.
        """
    def add_connector(
        self,
        connector_type: _MSO_CONNECTOR_TYPE,
        begin_x: int,
        begin_y: int,
        end_x: int,
        end_y: int,
    ) -> Shape:
        """Adds a connector of ``connector_type`` (``MSO_CONNECTOR.STRAIGHT``, ``ELBOW`` or ``CURVE``, else
        ``ValueError``) from ``(begin_x, begin_y)`` to ``(end_x, end_y)`` (``int`` EMU or ``Length``) and returns its
        ``Shape``.
        """
    def add_group_shape(self) -> Shape:
        """Appends an empty group, which its own ``shapes`` collection populates.

        The group takes the position and size of the shapes added to its ``shapes`` and grows with each one.
        """
    def add_table(
        self, rows: int, cols: int, left: int, top: int, width: int, height: int
    ) -> Shape:
        """Adds a table of ``rows`` by ``cols`` at ``left``, ``top`` with the size ``width`` by ``height`` (``int`` EMU
        or ``Length``) and returns the graphic frame ``Shape`` that holds it (``shape.table``).
        """
    def add_picture(
        self,
        image_file: _ImageFile,
        left: int,
        top: int,
        width: int | None = None,
        height: int | None = None,
    ) -> Shape:
        """Adds the picture ``image_file`` (a path, ``bytes`` or a binary stream) at ``left``, ``top`` and returns its
        ``Shape``. Give ``width`` and ``height`` (``int`` EMU or ``Length``), or one of them to keep the aspect ratio,
        or neither for the native size at 72 dpi. An unrecognised image raises.
        """
    def group(self, shapes: _Iterable[Shape]) -> Shape:
        """Groups the ``shapes`` of this collection into one group, put at the z-order place of the first one, and
        returns it as a ``Shape``. The shapes must be next to each other, none a placeholder and each with its own
        position and size, else the call raises and changes nothing. Shape ids do not change.
        """
    def align(self, shapes: _Iterable[Shape], alignment: _Literal["left", "center", "right", "top", "middle", "bottom"], reference: _Literal["selection", "slide"] | None = None, *, relative_to: _Literal["selection", "slide"] | None = None) -> None:
        """Lines up the ``shapes`` on one edge or centre line, as PowerPoint's Align does: ``alignment`` is ``"left"``,
        ``"center"``, ``"right"``, ``"top"``, ``"middle"`` or ``"bottom"``. ``reference`` (or its alias
        ``relative_to``) is ``"selection"`` (the box around the shapes, the default) or ``"slide"``. Rotated and
        flipped shapes line up by what is drawn.
        """
    def distribute(self, shapes: _Iterable[Shape], direction: _Literal["horizontal", "vertical"], reference: _Literal["selection", "slide"] | None = None, *, relative_to: _Literal["selection", "slide"] | None = None) -> None:
        """Spaces the ``shapes`` evenly, as PowerPoint's Distribute does: ``direction`` is ``"horizontal"`` or
        ``"vertical"``. Relative to the selection (the default) the first and last stay and the others move, which
        needs three shapes; relative to ``"slide"`` the first starts at the slide edge and the last ends at the other.
        ``reference`` and its alias ``relative_to`` must agree.
        """
    def duplicate(self, shape: Shape, *, offset: tuple[int, int] | None = None, index: int | None = None, target: Slide | None = None) -> Shape:
        """Copies one shape of this collection, as PowerPoint's copy and paste: same name, own ids, charts and diagrams
        with their own data, a placeholder as a text box that looks the same, no animation.

        The copy goes just above ``shape``, or on top of the slide ``target``; ``index`` gives another z-order index.
        ``offset`` is ``(x, y)`` lengths to move it by.
        """
    def remove(self, shape: Shape) -> None:
        """Removes one shape of this slide and the package parts only it used."""
    def move(self, from_: int, to: int) -> None:
        """Moves the shape at ``from_`` so that it ends up at z-order index ``to``, where later shapes draw on top."""


@_final
class PlaceholderCollection:
    """The placeholders of a slide, layout or master, in order.

    ``placeholders[idx]`` takes the ``idx`` of the placeholder (``placeholder_format.idx``), not its position, and
    raises ``IndexError`` when none has it. Iteration on a slide goes in ``idx`` order; on a layout or a master, in
    document order.
    """

    def __new__(cls, *, _private: _Never) -> PlaceholderCollection: ...
    def __len__(self) -> int: ...
    def __getitem__(self, placeholder_idx: int, /) -> Shape: ...
    def __iter__(self) -> _Iterator[Shape]: ...


@_final
class Image:
    """A snapshot of the image one picture shows, like python-pptx ``Image``."""

    def __new__(cls, *, _private: _Never) -> Image: ...
    @property
    def blob(self) -> bytes:
        """The bytes of the image file."""
    @property
    def content_type(self) -> str:
        """The MIME type of the image, for example ``"image/png"``."""
    @property
    def ext(self) -> str:
        """The file extension without the dot, as python-pptx writes it (``"jpg"`` for JPEG)."""


@_final
class AdjustmentCollection:
    """The preset adjustments of one shape, like python-pptx ``AdjustmentCollection``.

    Values are normalized so that 1.0 is the raw guide value 100000.
    """

    def __new__(cls, *, _private: _Never) -> AdjustmentCollection: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> float: ...
    def __setitem__(self, index: int, value: float, /) -> None: ...
    def __iter__(self) -> _Iterator[float]: ...


@_final
class FillFormat:
    """A live view of one shape fill, line fill, or slide background fill."""

    def __new__(cls, *, _private: _Never) -> FillFormat: ...
    @property
    def type(self) -> _MSO_FILL_TYPE | None:
        """The kind of fill, as an ``MSO_FILL_TYPE`` member (``SOLID``, ``PATTERNED``, ``GRADIENT``, ``BACKGROUND``,
        ``PICTURE``), or ``None`` when the fill is inherited.
        """
    def solid(self) -> None:
        """Sets a solid fill, keeping an existing solid fill and its colour."""
    def background(self) -> None:
        """Sets an explicit no-fill, so what lies behind shows through."""
    def gradient(self) -> None:
        """Sets python-pptx's default linear gradient, accent 1 shaded from top to bottom, keeping an existing gradient
        as it is.
        """
    def patterned(self) -> None:
        """Sets a pattern fill, five percent black dots on white, keeping an existing pattern fill as it is. PowerPoint,
        LibreOffice and oxoffice draw the supported pattern presets. Google Slides degrades them.
        """
    def picture(self, image_file: _ImageFile) -> None:
        """Uses a stretched image owned by this shape, cell or slide background."""
    @property
    def transparency(self) -> float | None:
        """The transparent fraction of a solid fill, from zero to one.

        It is stored as an alpha value: ``0.8`` writes ``alpha`` 20000.
        """
    @transparency.setter
    def transparency(self, value: float) -> None: ...
    @property
    def fore_color(self) -> ColorFormat:
        """The ``ColorFormat`` of a solid fill, or of the foreground of a pattern fill. Raises ``TypeError`` on any other
        fill (none, gradient, picture): set ``solid()`` first.
        """
    @property
    def back_color(self) -> ColorFormat:
        """The ``ColorFormat`` of the background of a pattern fill. Raises ``TypeError`` on any other fill: set
        ``patterned()`` first.
        """
    @property
    def pattern(self) -> _MSO_PATTERN_TYPE | None:
        """The preset of a pattern fill as an ``MSO_PATTERN_TYPE`` member, or ``None`` when the fill names none."""
    @pattern.setter
    def pattern(self, value: int | _MSO_PATTERN_TYPE) -> None: ...
    @property
    def gradient_angle(self) -> float:
        """The angle of a linear gradient in degrees, counter-clockwise from the positive x axis as python-pptx reports
        it, in ``0.0 <= angle < 360.0``. Raises ``TypeError`` on a fill that is not a gradient, and ``ValueError`` on a
        gradient that is not linear.
        """
    @gradient_angle.setter
    def gradient_angle(self, value: float) -> None: ...
    @property
    def gradient_path(self) -> _Literal["circle", "rect", "shape"] | None:
        """The shape of a path gradient, ``circle``, ``rect``, or ``shape``, or ``None`` for a linear gradient. Assigning
        a shape makes the gradient radiate from the centre, and ``None`` makes it linear, left to right. PowerPoint
        and LibreOffice draw a path gradient, Google Slides degrades it, and oxoffice's own renderer draws supported
        path gradients.
        """
    @gradient_path.setter
    def gradient_path(self, value: _Literal["circle", "rect", "shape"] | None) -> None: ...
    @property
    def gradient_stops(self) -> GradientStops:
        """The stops of a gradient fill, as a ``GradientStops`` in document order. Raises ``TypeError`` on a fill that is
        not a gradient.
        """


@_final
class GradientStops:
    """The stops of a gradient fill, a sequence of ``GradientStop`` in position order."""

    def __new__(cls, *, _private: _Never) -> GradientStops: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> GradientStop: ...
    def __iter__(self) -> _Iterator[GradientStop]: ...
    def __delitem__(self, index: int, /) -> None: ...
    def append(self, position: float) -> GradientStop:
        """Inserts a stop at ``position`` (a ``float`` from 0.0 to 1.0, else ``ValueError``), in position order, with the
        colour of the stop before it, and returns it as a ``GradientStop``.
        """


@_final
class GradientStop:
    """One colour stop of a gradient fill, with its ``color`` and ``position``."""

    def __new__(cls, *, _private: _Never) -> GradientStop: ...
    @property
    def color(self) -> ColorFormat:
        """The ``ColorFormat`` of the stop."""
    @property
    def position(self) -> float:
        """Where the stop sits along the gradient, from 0.0 to 1.0. Assign a ``float`` in that range, else
        ``ValueError``.
        """
    @position.setter
    def position(self, value: float) -> None: ...


@_final
class LineFormat:
    """A live view of the outline of one shape, picture, or connector, or of one table cell border."""

    def __new__(cls, *, _private: _Never) -> LineFormat: ...
    @property
    def color(self) -> ColorFormat:
        """Returns the line colour. Setting its ``rgb`` makes the line fill solid."""
    @property
    def fill(self) -> FillFormat:
        """The ``FillFormat`` of the outline."""
    @property
    def width(self) -> _Length:
        """The width of the outline as a ``Length`` (EMU; ``.pt``), ``0`` when not set. Assign an ``int`` (EMU), a
        ``Length`` or ``None`` (zero), within the range PowerPoint takes, else ``ValueError``.
        """
    @width.setter
    def width(self, value: int | None) -> None: ...
    @property
    def dash_style(self) -> _MSO_LINE_DASH_STYLE | None:
        """Returns the preset dash, or ``None`` without one or with a custom dash."""
    @dash_style.setter
    def dash_style(self, value: _MSO_LINE_DASH_STYLE | None) -> None: ...
    @property
    def head_end(self) -> LineEndFormat:
        """Returns the ``a:headEnd``, the end at the first point of the line."""
    @property
    def tail_end(self) -> LineEndFormat:
        """Returns the ``a:tailEnd``, the end at the last point of the line."""


@_final
class LineEndFormat:
    """A live view of one end of a line, its ``a:headEnd`` or ``a:tailEnd``.

    Each property is ``None`` when its attribute is absent. Assigning ``None`` removes the attribute, and an end left
    with no attribute is removed. An ``a:ln`` left empty is kept, as python-pptx keeps it.
    """

    def __new__(cls, *, _private: _Never) -> LineEndFormat: ...
    @property
    def type(self) -> _MSO_ARROWHEAD_STYLE | None:
        """The shape of the arrowhead, as an ``MSO_ARROWHEAD_STYLE`` member, or ``None`` when not set. Assign a member or
        ``None``; ``NONE`` writes ``type="none"``, as PowerPoint scripting does.
        """
    @type.setter
    def type(self, value: _MSO_ARROWHEAD_STYLE | None) -> None: ...
    @property
    def width(self) -> _MSO_ARROWHEAD_WIDTH | None:
        """The width of the arrowhead, as an ``MSO_ARROWHEAD_WIDTH`` member (``NARROW``, ``MEDIUM``, ``WIDE``), or
        ``None`` when not set. Assign a member or ``None``.
        """
    @width.setter
    def width(self, value: _MSO_ARROWHEAD_WIDTH | None) -> None: ...
    @property
    def length(self) -> _MSO_ARROWHEAD_LENGTH | None:
        """The length of the arrowhead, as an ``MSO_ARROWHEAD_LENGTH`` member (``SHORT``, ``MEDIUM``, ``LONG``), or
        ``None`` when not set. Assign a member or ``None``.
        """
    @length.setter
    def length(self, value: _MSO_ARROWHEAD_LENGTH | None) -> None: ...


@_final
class ColorFormat:
    """A live view of the foreground colour of one fill, or of a shadow colour."""

    def __new__(cls, *, _private: _Never) -> ColorFormat: ...
    @property
    def rgb(self) -> _RGBColor | None:
        """The colour as an ``RGBColor``, or ``None`` when it is not an RGB colour (a theme or preset colour: see
        ``theme_color``). Assigning an ``RGBColor`` makes it one.
        """
    @rgb.setter
    def rgb(self, value: _RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def type(self) -> _MSO_COLOR_TYPE | None:
        """The kind of colour, as an ``MSO_COLOR_TYPE`` member: ``RGB``, ``SCHEME``, ``PRESET`` or ``SYSTEM``.

        ``None`` when there is no colour, and for an ``a:hslClr`` or ``a:scrgbClr`` colour, which oxoffice does not
        model.
        """
    @property
    def theme_color(self) -> _MSO_THEME_COLOR:
        """The theme slot of a theme colour, as an ``MSO_THEME_COLOR`` member; ``NOT_THEME_COLOR`` for another kind of
        colour. Raises ``AttributeError`` when there is no colour yet, and ``NotImplementedError`` for a scheme token
        it cannot project. Assign a member (or its name) to make it a theme colour.
        """
    @theme_color.setter
    def theme_color(self, value: str | _MSO_THEME_COLOR | None) -> None: ...
    @property
    def brightness(self) -> float | None:
        """The lightening (positive) or darkening (negative) applied to the colour, from -1.0 to 1.0, ``0.0`` for none,
        ``None`` when there is no colour. Assign a number in that range, else ``ValueError``; a colour it cannot model
        raises.
        """
    @brightness.setter
    def brightness(self, value: float) -> None: ...


_RectAlignment = _Literal["tl", "t", "tr", "l", "ctr", "r", "bl", "b", "br"]


@_final
class ShadowFormat:
    """A live view of the shadow of one shape, picture, connector, or group.

    ``inherit`` is python-pptx's: whether the shape has no ``a:effectLst`` of its own and so takes its theme effect.
    The other properties read and write the shape's own ``a:outerShdw``. They read ``None`` when the shape has none,
    and a property the element omits reads as its schema default. Setting one on a shape without an outer shadow first
    adds PowerPoint's Offset Diagonal Bottom Right shadow, preset black at 40% opacity with a 4 pt blur, 3 pt away at
    45 degrees.
    """

    def __new__(cls, *, _private: _Never) -> ShadowFormat: ...
    @property
    def inherit(self) -> bool:
        """Whether the shape takes its effects from the theme.

        Setting ``True`` removes the shape's ``a:effectLst``, and with it every effect of its own. Setting ``False``
        adds an empty one when absent, so no effect shows, as python-pptx does.
        """
    @inherit.setter
    def inherit(self, value: bool) -> None: ...
    @property
    def visible(self) -> bool:
        """Whether the shape has an outer shadow of its own.

        A theme shadow reached through ``inherit`` is not reported. Setting ``False`` removes the outer shadow and
        keeps the effect list, so the theme shadow does not return either. On a shape without an outer shadow of its
        own it changes nothing.
        """
    @visible.setter
    def visible(self, value: bool) -> None: ...
    @property
    def color(self) -> ColorFormat:
        """The ``ColorFormat`` of the shadow."""
    @property
    def alpha(self) -> float | None:
        """The shadow opacity from 0.0, transparent, to 1.0, opaque.

        A colour oxoffice does not model, ``a:scrgbClr`` or ``a:hslClr``, reads ``None`` and refuses a new opacity
        until ``color.rgb`` replaces it.
        """
    @alpha.setter
    def alpha(self, value: float) -> None: ...
    @property
    def blur_radius(self) -> _Length | None:
        """The blur radius of the shadow, as a ``Length`` (EMU; ``.pt``). ``None`` when the shape has no outer shadow of
        its own, ``0`` when it has one that sets no blur. Assign an ``int`` (EMU) or a ``Length``.
        """
    @blur_radius.setter
    def blur_radius(self, value: int) -> None: ...
    @property
    def distance(self) -> _Length | None:
        """How far the shadow is from the shape, as a ``Length`` (EMU; ``.pt``). ``None`` when the shape has no outer
        shadow of its own, ``0`` when it has one that sets no distance. Assign an ``int`` (EMU) or a ``Length``.
        """
    @distance.setter
    def distance(self, value: int) -> None: ...
    @property
    def direction(self) -> float | None:
        """The direction the shadow is cast in, in degrees clockwise from the positive x axis, normalized to ``0.0 <=
        direction < 360.0``.
        """
    @direction.setter
    def direction(self, value: float) -> None: ...
    @property
    def align(self) -> _RectAlignment | None:
        """The ``ST_RectAlignment`` token the shadow is anchored at: ``tl``, ``t``, ``tr``, ``l``, ``ctr``, ``r``,
        ``bl``, ``b``, or ``br``.
        """
    @align.setter
    def align(self, value: _RectAlignment) -> None: ...
    @property
    def rotate_with_shape(self) -> bool | None:
        """Whether the shadow turns with the shape; ``True`` when not set. Assign a ``bool``."""
    @rotate_with_shape.setter
    def rotate_with_shape(self, value: bool) -> None: ...


@_final
class TextFrame:
    """The text of a shape or table cell: its paragraphs, autofit, wrapping and margins."""

    @property
    def _txBody(self) -> _Never: ...
    @property
    def element(self) -> Element:
        """The text body's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace). There is no lxml tree:
        ``_txBody`` raises.
        """
    def __new__(cls, *, _private: _Never) -> TextFrame: ...
    @property
    def text(self) -> str:
        """The text of the frame, paragraphs joined by newlines. Assign a ``str`` to replace the content, one paragraph
        per line.

        Assigning an empty string leaves one paragraph with no run.
        """
    @text.setter
    def text(self, value: str) -> None: ...
    def clear(self) -> None:
        """Leaves one paragraph, keeps its properties, and drops its runs. Held runs of this frame become stale. Other
        shapes stay live.
        """
    @property
    def paragraphs(self) -> ParagraphCollection:
        """The paragraphs of the frame, as a ``ParagraphCollection`` (``len``, indexing, iteration)."""
    def try_replace_text(
        self, placeholder: str, replacement: str, *, expect: int | None = None
    ) -> int:
        """Replaces literal text in this text frame only and returns the count.

        The contract is ``Presentation.try_replace_text`` restricted to this frame: with ``expect``, the replacement
        runs on a copy of the text body, a count that differs raises and leaves the presentation and its revision as
        they were, and the revision advances once only when something was replaced.
        """
    def fit_text(self, font_family: str | None = None, max_size: int = 18, *, fonts: list[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: _Sequence[_Path] | None = None) -> AutofitUpdate:
        """Sets one whole-point font size on all the text of the frame: the largest size up to ``max_size`` (1 to 4000,
        18 by default) at which the text fits the shape, measured as the renderer draws it. ``font_family`` also sets the
        typeface. ``fonts``, ``font_dir`` and ``font_dirs`` give the font files to measure with. Returns an
        ``AutofitUpdate`` that tells whether the file changed; an empty frame is left as it is. Raises ``PptxError``
        when the text does not fit even at 1 pt, or when the frame cannot be fitted.

        It turns autofit off (``auto_size`` becomes ``NONE``) and word wrap on.
        """
    def add_paragraph(self) -> Paragraph:
        """Appends an empty paragraph and returns it as a ``Paragraph``."""
    @property
    def autofit(self) -> str | None:
        """The autofit mode as a string: ``"none"``, ``"normal"`` (shrink the text on overflow) or ``"shape"`` (resize
        the shape to the text), or ``None`` when the frame sets none. ``auto_size`` is the same as an
        ``MSO_AUTO_SIZE`` member.
        """
    @property
    def auto_size(self) -> _MSO_AUTO_SIZE | None:
        """The autofit mode as an ``MSO_AUTO_SIZE`` member (``NONE``, ``SHAPE_TO_FIT_TEXT``, ``TEXT_TO_FIT_SHAPE``), or
        ``None`` when the frame sets none. Assign a member or ``None``; another value raises ``ValueError``.
        Assigning ``TEXT_TO_FIT_SHAPE`` also writes the font scale (``a:normAutofit fontScale``, and
        ``lnSpcReduction``) the text needs to fit the shape, measured with the layout engine and the deck's embedded
        fonts then the bundled ones (``refresh_autofit(fonts=...)`` measures with the caller's); no other frame changes.
        The text never makes it raise: the scale is written with the flag, or the flag alone with a ``UserWarning``
        that says why when the frame cannot be measured (a layout or master frame no slide shows, a text owner the
        engine cannot read, a deck the measure refuses). A layout or master frame is measured on the first slide that
        shows it. A ``UserWarning`` also names a font that neither the deck nor the bundle has, measured with a
        stand-in that only approximates it (a metric clone, such as Carlito for Calibri or Liberation Sans for Arial,
        measures as the font does and is not named), once per font whatever the frame, and text that does not fit even
        at the smallest scale: it gets that scale, as in PowerPoint, and overflows (``Presentation.fit_report`` lists
        such a frame). Edit the text afterwards and call
        ``Presentation.refresh_autofit`` to measure again.
        """
    @auto_size.setter
    def auto_size(self, value: _MSO_AUTO_SIZE | None) -> None: ...
    @property
    def margin_left(self) -> _Length | None:
        """The left inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the frame does not set it,
        in which case the inherited value applies. Assign an ``int`` (EMU), a ``Length`` or ``None``.
        """
    @margin_left.setter
    def margin_left(self, value: int | None) -> None: ...
    @property
    def margin_right(self) -> _Length | None:
        """The right inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the frame does not set it,
        in which case the inherited value applies. Assign an ``int`` (EMU), a ``Length`` or ``None``.
        """
    @margin_right.setter
    def margin_right(self, value: int | None) -> None: ...
    @property
    def margin_top(self) -> _Length | None:
        """The top inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the frame does not set it, in
        which case the inherited value applies. Assign an ``int`` (EMU), a ``Length`` or ``None``.
        """
    @margin_top.setter
    def margin_top(self, value: int | None) -> None: ...
    @property
    def margin_bottom(self) -> _Length | None:
        """The bottom inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the frame does not set it,
        in which case the inherited value applies. Assign an ``int`` (EMU), a ``Length`` or ``None``.
        """
    @margin_bottom.setter
    def margin_bottom(self, value: int | None) -> None: ...
    @property
    def vertical_anchor(self) -> _MSO_ANCHOR | None:
        """Where the text sits vertically in the frame, as an ``MSO_ANCHOR`` member, or ``None`` when inherited. Assign a
        member or ``None``.
        """
    @vertical_anchor.setter
    def vertical_anchor(self, value: _MSO_ANCHOR | None) -> None: ...
    @property
    def word_wrap(self) -> bool | None:
        """Whether lines wrap at the frame width; ``None`` when inherited. Assign ``True``, ``False`` or ``None``."""
    @word_wrap.setter
    def word_wrap(self, value: bool | None) -> None: ...


@_final
class Paragraph:
    """One paragraph of a text frame: its runs, alignment, spacing and level."""

    @property
    def element(self) -> Element:
        """The paragraph's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace)."""
    def __new__(cls, *, _private: _Never) -> Paragraph: ...
    @property
    def text(self) -> str:
        """The text of the paragraph (runs, line breaks and fields). Assign a ``str`` to replace the content with one
        run; a line feed, a CRLF pair or a vertical tab in it becomes a line break within the paragraph.
        """
    @text.setter
    def text(self, value: str) -> None: ...
    @property
    def level(self) -> int:
        """The outline level, 0 to 8, 0 when not set. Assign an ``int`` from 0 to 8, else ``ValueError``."""
    @level.setter
    def level(self, value: int) -> None: ...
    @property
    def font(self) -> Font:
        """The ``Font`` over the default character properties of the paragraph (``defRPr`` of its properties); a run's
        own ``font`` is separate.
        """
    @property
    def runs(self) -> RunCollection:
        """The runs of the paragraph, as a ``RunCollection`` (``len``, indexing, iteration)."""
    def add_field(self, field_type: str, text: str | None = None) -> None:
        """Appends a field to the paragraph: ``field_type`` is ``"slidenum"``, ``"datetime"`` or ``"datetime1"`` to
        ``"datetime13"``, else it raises; ``text`` is the text shown until PowerPoint refreshes it.
        """
    def add_run(self, text: str = "") -> Run:
        """Appends a run with ``text`` (empty by default) and returns it as a ``Run``."""
    @property
    def alignment(self) -> _PP_ALIGN | None:
        """The horizontal alignment, as a ``PP_ALIGN`` member, or ``None`` when inherited. Assign a member or ``None``."""
    @alignment.setter
    def alignment(self, value: _PP_ALIGN | None) -> None: ...
    @property
    def line_spacing(self) -> float | _Length | None:
        """The line spacing: a ``float`` multiple of the line height (``1.5``) or a ``Length`` in points, or ``None``
        when inherited. Assign a positive ``float``, a positive ``Length`` (``Pt(18)``) or ``None``; a ``bool`` raises
        ``TypeError``.

        Zero or a negative value raises ``ValueError``.
        """
    @line_spacing.setter
    def line_spacing(self, value: float | _Length | None) -> None: ...
    @property
    def space_before(self) -> _Length | float | None:
        """The space above the paragraph: a ``Length`` in points, or a ``float`` when stored as a percentage of the line,
        or ``None`` when inherited. Assign a ``Length``, a ``float`` multiple of the line or ``None``.
        """
    @space_before.setter
    def space_before(self, value: int | float | None) -> None: ...
    @property
    def space_after(self) -> _Length | float | None:
        """The space below the paragraph: a ``Length`` in points, or a ``float`` when stored as a percentage of the line,
        or ``None`` when inherited. Assign a ``Length``, a ``float`` multiple of the line or ``None``.
        """
    @space_after.setter
    def space_after(self, value: int | float | None) -> None: ...
    @property
    def left_indent(self) -> _Length | None:
        """The left margin of the paragraph, as a ``Length`` (EMU), or ``None`` when inherited. Assign an ``int`` (EMU),
        a ``Length`` or ``None``.
        """
    @left_indent.setter
    def left_indent(self, value: int | None) -> None: ...
    @property
    def right_indent(self) -> _Length | None:
        """The right margin of the paragraph, as a ``Length`` (EMU), or ``None`` when inherited. Assign an ``int`` (EMU),
        a ``Length`` or ``None``.
        """
    @right_indent.setter
    def right_indent(self, value: int | None) -> None: ...
    @property
    def first_line_indent(self) -> _Length | None:
        """The indent of the first line relative to ``left_indent``, as a ``Length`` (EMU; negative for a hanging
        indent), or ``None`` when inherited. Assign an ``int`` (EMU), a ``Length`` or ``None``.
        """
    @first_line_indent.setter
    def first_line_indent(self, value: int | None) -> None: ...
    @property
    def bullet(self) -> str | bool | None:
        """The bullet: the bullet character as a ``str``, ``False`` for no bullet, ``True`` for a numbered or picture
        bullet, or ``None`` when inherited. Assign a character, ``False`` or ``None``; ``True`` raises ``ValueError``.
        """
    @bullet.setter
    def bullet(self, value: str | bool | None) -> None: ...
    @property
    def bullet_char(self) -> str | bool | None:
        """Compatibility spelling for the same checked bullet choice."""
    @bullet_char.setter
    def bullet_char(self, value: str | bool | None) -> None: ...

    @property
    def auto_number(self) -> _AutoNumberScheme | None:
        """The auto-numbering scheme of a numbered paragraph, such as ``arabicPeriod`` (1. 2. 3.), ``alphaLcParenR`` (a)
        b) c)), or ``romanUcPeriod`` (I. II. III.), or ``None`` when the paragraph is not numbered. Assigning a scheme
        numbers the paragraph, keeping a start value already set, and ``None`` removes the numbering.
        """
    @auto_number.setter
    def auto_number(self, value: _AutoNumberScheme | None) -> None: ...
    @property
    def auto_number_start(self) -> int | None:
        """The number of the first paragraph of an auto-numbered list, from 1 to 32767, or ``None`` to start at 1."""
    @auto_number_start.setter
    def auto_number_start(self, value: int | None) -> None: ...
    @property
    def bullet_color(self) -> _RGBColor | None:
        """The sRGB colour of the bullet or number as an ``RGBColor``, or ``None`` when it follows the text or uses
        another kind of colour.
        """
    @bullet_color.setter
    def bullet_color(self, value: _RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def bullet_size(self) -> float | _Length | None:
        """The bullet or number size. A float from 0.25 to 4.0 is a fraction of the text size. A ``Length`` is an
        absolute point size. ``None`` removes the explicit size owner. The getter returns the stored kind.
        """
    @bullet_size.setter
    def bullet_size(self, value: float | _Length | None) -> None: ...
    @property
    def bullet_font(self) -> str | None:
        """The typeface of a bullet character, such as ``Wingdings``, or ``None`` when it follows the text."""
    @bullet_font.setter
    def bullet_font(self, value: str | None) -> None: ...


@_final
class ParagraphCollection:
    """The paragraphs of a text frame, in order."""

    def __new__(cls, *, _private: _Never) -> ParagraphCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Paragraph: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Paragraph]: ...
    def __iter__(self) -> _Iterator[Paragraph]: ...


@_final
class Run:
    """A run of text with the same formatting, inside a paragraph."""

    @property
    def element(self) -> Element:
        """The run's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace)."""
    def __new__(cls, *, _private: _Never) -> Run: ...
    @property
    def text(self) -> str:
        """The text of the run. Assign a ``str`` to replace it in place; the run keeps its formatting."""
    @text.setter
    def text(self, value: str) -> None: ...
    @property
    def font(self) -> Font:
        """The ``Font`` of the run: character formatting set on the run itself."""
    @property
    def hyperlink(self) -> Hyperlink:
        """The ``Hyperlink`` of the run: its ``address`` is the link target, ``None`` for no link."""


@_final
class Hyperlink:
    """The click hyperlink of one run, like python-pptx ``_Hyperlink``."""

    def __new__(cls, *, _private: _Never) -> Hyperlink: ...
    @property
    def address(self) -> str | None:
        """The address the run's click hyperlink opens, or ``None`` without one.

        It works on the runs of table cells too.
        """
    @address.setter
    def address(self, value: str | None) -> None: ...

    @property
    def target_slide(self) -> Slide | None:
        """The checked named slide-jump target, or None for another click action."""
    @target_slide.setter
    def target_slide(self, value: Slide | None) -> None: ...


@_final
class ShapeClickAction:
    """The click action of a shape: a ``hyperlink`` or a ``target_slide`` to jump to."""

    def __new__(cls, *, _private: _Never) -> ShapeClickAction: ...
    @property
    def hyperlink(self) -> ShapeHyperlink:
        """The ``ShapeHyperlink`` of the shape, for a click that opens an address."""
    @property
    def target_slide(self) -> Slide | None:
        """The slide the click action jumps to, or ``None`` for any other action."""
    @target_slide.setter
    def target_slide(self, value: Slide | None) -> None: ...


@_final
class ShapeHyperlink:
    """The hyperlink of a shape click action, with its ``address``."""

    def __new__(cls, *, _private: _Never) -> ShapeHyperlink: ...
    @property
    def address(self) -> str | None:
        """The address the click opens, or ``None``. Assign a ``str`` or ``None`` to remove it.

        For a click that jumps to a slide it reads the name of the target part (``slide3.xml``); ``target_slide``
        gives the slide itself. When the target slide is removed, both read ``None``.
        """
    @address.setter
    def address(self, value: str | None) -> None: ...


@_final
class RunCollection:
    """The runs of a paragraph, in order."""

    def __new__(cls, *, _private: _Never) -> RunCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Run: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Run]: ...
    def __iter__(self) -> _Iterator[Run]: ...


@_final
class Font:
    """The character formatting of a run, paragraph or text style: typeface, size, bold, italic, underline and colour."""

    def __new__(cls, *, _private: _Never) -> Font: ...
    @property
    def name(self) -> str | None:
        """The Latin typeface name, or ``None`` when inherited. Assign a ``str`` or ``None``.

        An empty string raises ``ValueError``; assign ``None`` to inherit.
        """
    @name.setter
    def name(self, value: str | None) -> None: ...
    @property
    def color(self) -> ColorFormat:
        """The ``ColorFormat`` of the text. Assign an ``RGBColor`` to set a solid colour, or ``None`` to remove it."""
    @color.setter
    def color(self, value: _RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def highlight_color(self) -> ColorFormat:
        """The same as ``highlight``: the ``ColorFormat`` of the highlight behind the text. Assignable."""
    @highlight_color.setter
    def highlight_color(self, value: _RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def highlight(self) -> ColorFormat:
        """The ``ColorFormat`` of the highlight behind the text. Assign an ``RGBColor`` or ``None``."""
    @highlight.setter
    def highlight(self, value: _RGBColor | tuple[int, int, int] | str | None) -> None: ...
    @property
    def bold(self) -> bool | None:
        """Whether the text is bold. ``None`` means inherited from the layout or master. Assign ``True``, ``False`` or
        ``None``.
        """
    @bold.setter
    def bold(self, value: bool | None) -> None: ...
    @property
    def italic(self) -> bool | None:
        """Whether the text is italic. ``None`` means inherited from the layout or master. Assign ``True``, ``False`` or
        ``None``.
        """
    @italic.setter
    def italic(self, value: bool | None) -> None: ...
    @property
    def underline(self) -> bool | _MSO_UNDERLINE | None:
        """The underline: ``True`` (single), ``False`` (none), an ``MSO_TEXT_UNDERLINE_TYPE`` member for another style,
        or ``None`` when inherited. Assign any of these.
        """
    @underline.setter
    def underline(self, value: bool | _MSO_UNDERLINE | None) -> None: ...
    @property
    def strike(self) -> bool | None:
        """Whether the text is struck through (single or double). ``None`` means inherited from the layout or master.
        Assign ``True``, ``False`` or ``None``.
        """
    @strike.setter
    def strike(self, value: bool | None) -> None: ...
    @property
    def all_caps(self) -> bool | None:
        """Whether the text is shown in capitals. ``None`` means inherited from the layout or master. Assign ``True``,
        ``False`` or ``None``.
        """
    @all_caps.setter
    def all_caps(self, value: bool | None) -> None: ...
    @property
    def small_caps(self) -> bool | None:
        """Whether the text is shown in small capitals. ``None`` means inherited from the layout or master. Assign
        ``True``, ``False`` or ``None``.
        """
    @small_caps.setter
    def small_caps(self, value: bool | None) -> None: ...
    @property
    def size(self) -> _Length | None:
        """The size as a ``Length`` (``.pt``), or ``None`` when inherited. Assign a ``Length`` (``Pt(18)``) or ``int``
        EMU from 1 to 4000 points, else ``ValueError``, or ``None``.
        """
    @size.setter
    def size(self, value: int | None) -> None: ...

    @property
    def baseline(self) -> float | None:
        """The vertical offset as a fraction of the font size: positive raises the text (0.3 is PowerPoint's
        superscript), negative lowers it (-0.25 is its subscript), and ``None`` inherits.
        """
    @baseline.setter
    def baseline(self, value: float | None) -> None: ...
    @property
    def spacing(self) -> _Length | None:
        """The character spacing as a ``Length``, positive to expand and negative to condense, or ``None`` to inherit."""
    @spacing.setter
    def spacing(self, value: int | None) -> None: ...
    @property
    def language_id(self) -> _MSO_LANGUAGE_ID:
        """The language of the text as an ``MSO_LANGUAGE_ID`` member, used by proofing and hyphenation. Assign a member
        or ``None`` to inherit; ``language`` is the same as a tag.
        """
    @language_id.setter
    def language_id(self, value: _MSO_LANGUAGE_ID | int | None) -> None: ...
    @property
    def language(self) -> str | None:
        """The language tag of the text, such as ``en-US`` or ``fr-FR``, which proofing and hyphenation use, or ``None``
        to inherit.
        """
    @language.setter
    def language(self, value: str | None) -> None: ...
    @property
    def east_asian_name(self) -> str | None:
        """The East Asian typeface (``a:ea``), or ``None`` to inherit."""
    @east_asian_name.setter
    def east_asian_name(self, value: str | None) -> None: ...
    @property
    def complex_script_name(self) -> str | None:
        """The complex-script typeface (``a:cs``), used for Arabic, Hebrew, Thai and other complex scripts, or ``None``
        to inherit.
        """
    @complex_script_name.setter
    def complex_script_name(self, value: str | None) -> None: ...


@_final
class Table:
    """A table on a slide: its rows, columns and cells, and the banding flags."""

    @property
    def element(self) -> Element:
        """The table's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace)."""
    def __new__(cls, *, _private: _Never) -> Table: ...
    @property
    def first_row(self) -> bool:
        """Whether the first row is formatted as a header row by the table style (``firstRow``). Assignable."""
    @first_row.setter
    def first_row(self, value: bool) -> None: ...
    @property
    def last_row(self) -> bool:
        """Whether the last row is formatted as a total row by the table style (``lastRow``). Assignable."""
    @last_row.setter
    def last_row(self, value: bool) -> None: ...
    @property
    def first_col(self) -> bool:
        """Whether the first column is formatted specially by the table style (``firstCol``). Assignable."""
    @first_col.setter
    def first_col(self, value: bool) -> None: ...
    @property
    def last_col(self) -> bool:
        """Whether the last column is formatted specially by the table style (``lastCol``). Assignable."""
    @last_col.setter
    def last_col(self, value: bool) -> None: ...
    @property
    def horz_banding(self) -> bool:
        """Whether the table style shades alternate rows (``bandRow``). Assignable."""
    @horz_banding.setter
    def horz_banding(self, value: bool) -> None: ...
    @property
    def vert_banding(self) -> bool:
        """Whether the table style shades alternate columns (``bandCol``). Assignable."""
    @vert_banding.setter
    def vert_banding(self, value: bool) -> None: ...
    @property
    def column_count(self) -> int:
        """The number of columns, as ``len(table.columns)``."""
    @property
    def style_id(self) -> str | None:
        """The id (a braced GUID) of the table style, or ``None`` when the table names none. Assign a style id or
        ``None``.

        Assigning a value that is not a braced GUID raises ``PptxError``.
        """
    @style_id.setter
    def style_id(self, value: str | None) -> None: ...
    @property
    def columns(self) -> ColumnCollection:
        """The columns of the table, as a ``ColumnCollection`` (``len``, indexing, iteration). Not a list of cells: use
        ``table.cell(row, col)`` or ``row.cells``.
        """
    @property
    def rows(self) -> RowCollection:
        """The rows of the table, as a ``RowCollection`` (``len``, indexing, iteration)."""
    def cell(self, row: int, col: int) -> Cell:
        """The ``Cell`` at ``row``, ``col`` (zero-based; negative counts from the end, as for a list). An index out of
        range raises ``IndexError``.
        """


@_final
class ColumnCollection:
    """The columns of a table, in order."""

    def __new__(cls, *, _private: _Never) -> ColumnCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Column: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Column]: ...
    def __iter__(self) -> _Iterator[Column]: ...
    def add_column(self, index: int | None = None) -> Column:
        """Inserts a grid column before ``index``, or appends one, and returns it.

        The column copies the width and cell formatting, without the text, of the column left of it, or of the first
        column when it becomes the first, and the table frame grows by its width. The revision advances once.
        """
    def remove(self, column: Column) -> None:
        """Removes one column of this table and shrinks the table frame by its width. The revision advances once."""


@_final
class Column:
    """One column of a table, with its width."""

    def __new__(cls, *, _private: _Never) -> Column: ...
    @property
    def width(self) -> int:
        """The width of the column in EMU, as an ``int``. Assign an ``int`` (EMU) or a ``Length``."""
    @width.setter
    def width(self, value: int) -> None: ...


@_final
class RowCollection:
    """The rows of a table, in order."""

    def __new__(cls, *, _private: _Never) -> RowCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> Row: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[Row]: ...
    def __iter__(self) -> _Iterator[Row]: ...
    def add_row(self, index: int | None = None) -> Row:
        """Inserts a row before ``index``, or appends one, and returns it.

        The row copies the height and cell formatting, without the text, of the row above it, or of the first row when
        it becomes the first, and the table frame grows by its height. The revision advances once.
        """
    def remove(self, row: Row) -> None:
        """Removes one row of this table and shrinks the table frame by its height. The revision advances once."""


@_final
class Row:
    """One row of a table, with its height and cells."""

    def __new__(cls, *, _private: _Never) -> Row: ...
    @property
    def cells(self) -> tuple[Cell, ...]:
        """The cells of the row, as a tuple of ``Cell`` (merged-away cells included: see ``is_spanned``)."""
    @property
    def height(self) -> _Length:
        """The stored row height, a minimum that PowerPoint grows to fit text."""
    @height.setter
    def height(self, value: int) -> None: ...


@_final
class Cell:
    """One cell of a table: its text, margins, fill, vertical anchor and merge state."""

    @property
    def element(self) -> Element:
        """The cell's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace)."""
    def __new__(cls, *, _private: _Never) -> Cell: ...
    @property
    def vertical_anchor(self) -> _MSO_ANCHOR | None:
        """How the text sits in the cell, as an ``MSO_VERTICAL_ANCHOR`` member, or ``None`` when the cell sets none and
        the table style decides. It is the cell's own setting, not the ``vertical_anchor`` of its ``text_frame``.
        Assign a member, or ``None`` to remove the cell's setting.
        """
    @vertical_anchor.setter
    def vertical_anchor(self, value: _MSO_ANCHOR | None) -> None: ...
    @property
    def text(self) -> str:
        """The text of the cell, paragraphs joined by newlines. Assign a ``str`` to replace it."""
    @text.setter
    def text(self, value: str) -> None: ...
    @property
    def text_frame(self) -> TextFrame:
        """The ``TextFrame`` of the cell, for paragraphs, runs and formatting."""
    def merge(self, other_cell: Cell) -> None:
        """Merges the rectangle between this cell and ``other_cell``, moving the text of the spanned cells into the
        top-left origin, as python-pptx does.
        """
    def split(self) -> None:
        """Splits this merge origin back into its grid cells."""
    @property
    def is_merge_origin(self) -> bool:
        """Whether the cell is the top-left cell of a merged range."""
    @property
    def is_spanned(self) -> bool:
        """Whether the cell continues a merge from another cell, so that its text is not shown."""
    @property
    def span_height(self) -> int:
        """The cell's own ``rowSpan``: the height of the merge on a merge origin, 1 on an unmerged cell, and on a covered
        cell what the producer wrote (1, or its origin's).
        """
    @property
    def span_width(self) -> int:
        """The cell's own ``gridSpan``: the width of the merge on a merge origin, 1 on an unmerged cell, and on a covered
        cell what the producer wrote (1, or its origin's).
        """
    @property
    def fill(self) -> FillFormat:
        """The ``FillFormat`` of the cell background."""
    @property
    def margin_left(self) -> _Length | None:
        """The left inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the cell does not set it, in
        which case PowerPoint's default applies. Assign an ``int`` (EMU, within 32 bits), a ``Length`` or ``None``.
        """
    @margin_left.setter
    def margin_left(self, value: int | None) -> None: ...
    @property
    def margin_right(self) -> _Length | None:
        """The right inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the cell does not set it,
        in which case PowerPoint's default applies. Assign an ``int`` (EMU, within 32 bits), a ``Length`` or ``None``.
        """
    @margin_right.setter
    def margin_right(self, value: int | None) -> None: ...
    @property
    def margin_top(self) -> _Length | None:
        """The top inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the cell does not set it, in
        which case PowerPoint's default applies. Assign an ``int`` (EMU, within 32 bits), a ``Length`` or ``None``.
        """
    @margin_top.setter
    def margin_top(self, value: int | None) -> None: ...
    @property
    def margin_bottom(self) -> _Length | None:
        """The bottom inner margin. A ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the cell does not set it,
        in which case PowerPoint's default applies. Assign an ``int`` (EMU, within 32 bits), a ``Length`` or ``None``.
        """
    @margin_bottom.setter
    def margin_bottom(self, value: int | None) -> None: ...
    @property
    def border_left(self) -> LineFormat:
        """The ``a:lnL`` border as a live ``LineFormat``."""
    @property
    def border_right(self) -> LineFormat:
        """The ``a:lnR`` border as a live ``LineFormat``."""
    @property
    def border_top(self) -> LineFormat:
        """The ``a:lnT`` border as a live ``LineFormat``."""
    @property
    def border_bottom(self) -> LineFormat:
        """The ``a:lnB`` border as a live ``LineFormat``."""


@_final
class HeaderFooter:
    """The header and footer placeholders of a slide, layout or master: slide number, footer and date.

    ``policy_source`` is ``"layout"`` or ``"master"``, the one whose flags the slide inherits, or ``"absent"`` when
    neither sets any.
    """

    def __new__(cls, *, _private: _Never) -> HeaderFooter: ...
    @property
    def slide_number(self) -> bool:
        """Whether the slide owns a slide-number placeholder."""
    @slide_number.setter
    def slide_number(self, value: bool) -> None: ...
    @property
    def footer(self) -> str | None:
        """The footer text, ``None`` without a footer placeholder."""
    @footer.setter
    def footer(self, value: str | None) -> None: ...
    @property
    def date(self) -> str | None:
        """``None``, the fixed date text, or ``"auto"`` for a date field."""
    @date.setter
    def date(self, value: str | None) -> None: ...
    @property
    def date_format(self) -> str | None:
        """The date field type, such as ``datetime1``, ``None`` for a fixed or no date."""
    @date_format.setter
    def date_format(self, value: str) -> None: ...
    @property
    def date_cache(self) -> str | None:
        """The text shown for an automatic date until PowerPoint refreshes it, or ``None``."""
    @property
    def date_mode(self) -> str:
        """``"off"`` (no date), ``"fixed"`` (a date text) or ``"automatic"`` (a date field)."""
    @property
    def source(self) -> str:
        """Where the slide's header and footer come from: ``"slide"`` when it owns any of the placeholders, else
        ``policy_source``.
        """
    @property
    def policy_source(self) -> str:
        """Legal inherited policy is independent of materialized slide-owned content."""
    @property
    def slide_number_policy(self) -> bool | None:
        """The slide-number flag of the layout (or master) the slide inherits, or ``None`` when it sets none."""
    @property
    def footer_policy(self) -> bool | None:
        """The footer flag of the layout (or master) the slide inherits, or ``None`` when it sets none."""
    @property
    def date_policy(self) -> bool | None:
        """The date flag of the layout (or master) the slide inherits, or ``None`` when it sets none."""
    @property
    def footer_present(self) -> bool:
        """Whether the slide has a footer placeholder."""
    @property
    def date_present(self) -> bool:
        """Whether the slide has a date placeholder."""
    @property
    def slide_number_present(self) -> bool:
        """Whether the slide has a slide-number placeholder."""


@_final
class PlaceholderFormat:
    """Read-only placeholder metadata bound to its current causal shape owner."""

    def __new__(cls, *, _private: _Never) -> PlaceholderFormat: ...
    @property
    def idx(self) -> int:
        """The index (``idx``) of the placeholder, which a layout and its slides share."""
    @property
    def type(self) -> _PP_PLACEHOLDER_TYPE:
        """The ``PP_PLACEHOLDER`` type of the placeholder; ``OBJECT`` when the file gives none."""


@_final
class SlideMaster:
    """A slide master: the theme, layouts, shapes, background and text styles slides inherit from."""

    @property
    def element(self) -> Element:
        """The master's XML as an ``Element`` (``.xml`` to read, ``.replace_xml`` to replace)."""
    def __new__(cls, *, _private: _Never) -> SlideMaster: ...
    @property
    def theme(self) -> Theme:
        """The theme this master uses, read when accessed."""
    @property
    def slide_layouts(self) -> tuple[SlideLayout, ...]:
        """The layouts this master owns, as ``prs.slide_layouts`` members."""
    @property
    def shapes(self) -> ShapeCollection:
        """All the shapes of the master, as a ``ShapeCollection``."""
    @property
    def placeholders(self) -> PlaceholderCollection:
        """The placeholders of the master, as a ``PlaceholderCollection``."""
    @property
    def background(self) -> Background:
        """The ``Background`` of the master."""
    @property
    def text_styles(self) -> MasterTextStyles:
        """The title, body and other text styles of the master, as ``MasterTextStyles``."""
    def __eq__(self, other: object, /) -> bool: ...


@_final
class SlideMasterCollection:
    """The slide masters of a presentation."""

    def __new__(cls, *, _private: _Never) -> SlideMasterCollection: ...
    def __len__(self) -> int: ...
    @_overload
    def __getitem__(self, key: int, /) -> SlideMaster: ...
    @_overload
    def __getitem__(self, key: slice, /) -> list[SlideMaster]: ...
    def __iter__(self) -> _Iterator[SlideMaster]: ...


@_final
class Theme:
    """A live view that resolves its original master part on every access."""

    def __new__(cls, *, _private: _Never) -> Theme: ...
    @property
    def name(self) -> str | None:
        """The name of the theme, or ``None``. Assign a ``str``."""
    @name.setter
    def name(self, value: str) -> None: ...
    @property
    def colors(self) -> ThemeColors:
        """The colour scheme, as a ``ThemeColors`` mapping of slot name to ``RGBColor``."""
    @property
    def fonts(self) -> ThemeFonts:
        """The font scheme, as ``ThemeFonts`` with a ``major`` (headings) and a ``minor`` (body) set."""


@_final
class ThemeColors:
    """Live access to the twelve concrete color-scheme slots of the owning theme.

    Assign a hex string such as ``"FF8800"``, an ``(r, g, b)`` tuple or an ``RGBColor``. A slot that is not in
    ``keys()`` raises ``PptxError``, and iterating gives the slot names.
    """

    def __new__(cls, *, _private: _Never) -> ThemeColors: ...
    def __len__(self) -> int: ...
    def __iter__(self) -> _Iterator[str]: ...
    def __getitem__(self, slot: str, /) -> _RGBColor | None: ...
    def __setitem__(self, slot: str, value: _RGBColor | tuple[int, int, int] | str, /) -> None: ...
    def keys(self) -> tuple[str, ...]:
        """The slot names of the colour scheme (``dk1``, ``lt1``, ``dk2``, ``lt2``, ``accent1`` to ``accent6``,
        ``hlink``, ``folHlink``), as a tuple.
        """

@_final
class MasterTextStyles:
    """Master title, body and other styles, bound to the existing physical owner."""

    def __new__(cls, *, _private: _Never) -> MasterTextStyles: ...
    @property
    def title(self) -> TextStyleList:
        """The title style of the master, as a ``TextStyleList`` of nine levels."""
    @property
    def body(self) -> TextStyleList:
        """The body style of the master, as a ``TextStyleList`` of nine levels."""
    @property
    def other(self) -> TextStyleList:
        """The style of other text of the master, as a ``TextStyleList`` of nine levels."""

@_final
class TextStyleList:
    """Nine master levels with the existing paragraph-format editing interface."""

    def __new__(cls, *, _private: _Never) -> TextStyleList: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> Paragraph: ...
    def level(self, level: int) -> Paragraph:
        """One-based selection matching the native DrawingML level number."""
    @property
    def font(self) -> Font:
        """The first level's direct font, without materializing absent defaults."""


@_final
class ThemeFonts:
    """The owning theme's heading and body font collections."""

    def __new__(cls, *, _private: _Never) -> ThemeFonts: ...
    @property
    def major(self) -> ThemeFontSet:
        """The ``ThemeFontSet`` of headings."""
    @property
    def minor(self) -> ThemeFontSet:
        """The ``ThemeFontSet`` of body text."""


@_final
class ThemeFontSet:
    """Live typefaces in one theme collection, empty when the source names none."""

    def __new__(cls, *, _private: _Never) -> ThemeFontSet: ...
    @property
    def latin(self) -> str:
        """The typeface for Latin text, empty when the theme names none. Assign a typeface name."""
    @latin.setter
    def latin(self, value: str) -> None: ...
    @property
    def east_asian(self) -> str:
        """The typeface for East Asian text, empty when the theme names none. Assign a typeface name."""
    @east_asian.setter
    def east_asian(self, value: str) -> None: ...
    @property
    def complex_script(self) -> str:
        """The typeface for complex scripts, empty when the theme names none. Assign a typeface name."""
    @complex_script.setter
    def complex_script(self, value: str) -> None: ...


@_final
class SlideTransition:
    """One slide's transition, read and written live (oxoffice extension).

    ``type`` is one of ``fade``, ``push``, ``wipe``, ``split``, ``cover``, ``uncover``, ``cut``, ``zoom``, or
    ``None``. Another producer's effect reads as its element name and cannot be assigned. Durations are in seconds.
    """

    def __new__(cls, *, _private: _Never) -> SlideTransition: ...
    @property
    def type(self) -> str | None:
        """The transition effect (``fade``, ``push``, ``wipe``, ``split``, ``cover``, ``uncover``, ``cut`` or ``zoom``),
        or ``None`` for no transition. Assigning another name raises ``ValueError`` listing these; the direction is
        kept when the new effect takes it.
        """
    @type.setter
    def type(self, value: str | None) -> None: ...
    @property
    def direction(self) -> str | None:
        """The direction the incoming slide moves, such as ``left`` (``dir="l"``, PowerPoint's "From Right"), ``None``
        for the effect's default.

        The names are ``left``, ``up``, ``right``, ``down``, ``left-up``, ``right-up``, ``left-down``, ``right-down``,
        ``in``, ``out``, ``horizontal-in``, ``horizontal-out``, ``vertical-in`` and ``vertical-out``; another raises
        ``ValueError``. Each effect takes only some of them, and a direction it does not take raises ``PptxError``.
        """
    @direction.setter
    def direction(self, value: str | None) -> None: ...
    @property
    def duration(self) -> float | None:
        """The effect duration in seconds, ``None`` for the default speed."""
    @duration.setter
    def duration(self, value: float | None) -> None: ...
    @property
    def advance_on_click(self) -> bool | None:
        """Whether a click advances the slide show. ``None`` until it is set, which PowerPoint reads as true."""
    @advance_on_click.setter
    def advance_on_click(self, value: bool | None) -> None: ...
    @property
    def advance_after(self) -> float | None:
        """Seconds after which the slide show advances by itself, or ``None``."""
    @advance_after.setter
    def advance_after(self, value: float | None) -> None: ...
    def apply_to_all(self) -> None:
        """Gives every slide this slide's transition, as PowerPoint's Apply To All."""


@_final
class CoreProperties:
    """The core properties of a presentation, such as ``author``, ``title``, ``created`` and ``modified``.

    A new presentation is stamped ``created`` and ``modified`` at 2000-01-01 UTC with revision 1. The date setters
    take a ``datetime``; a ``str`` raises ``TypeError``.
    """

    def __new__(cls, *, _private: _Never) -> CoreProperties: ...
    @property
    def author(self) -> str:
        """The author (``dc:creator``). Empty text when unset; assign ``None`` to clear. Text of more than 255 characters
        raises ``ValueError``.
        """
    @author.setter
    def author(self, value: str | None) -> None: ...
    @property
    def category(self) -> str:
        """The category, empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @category.setter
    def category(self, value: str | None) -> None: ...
    @property
    def comments(self) -> str:
        """The description (``dc:description``), empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @comments.setter
    def comments(self, value: str | None) -> None: ...
    @property
    def content_status(self) -> str:
        """The content status (for example ``"Draft"``), empty text when unset; assign ``None`` to clear. At most 255
        characters.
        """
    @content_status.setter
    def content_status(self, value: str | None) -> None: ...
    @property
    def created(self) -> _datetime.datetime | None:
        """When the deck was created, as an aware UTC ``datetime``; ``None`` when unset or unreadable. Assign a
        ``datetime`` (a naive one is taken as UTC, an aware one converted to UTC) or ``None`` to clear.
        """
    @created.setter
    def created(self, value: _datetime.datetime | None) -> None: ...
    @property
    def identifier(self) -> str:
        """The identifier, empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @identifier.setter
    def identifier(self, value: str | None) -> None: ...
    @property
    def keywords(self) -> str:
        """The keywords, empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @keywords.setter
    def keywords(self, value: str | None) -> None: ...
    @property
    def language(self) -> str:
        """The language, empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @language.setter
    def language(self, value: str | None) -> None: ...
    @property
    def last_modified_by(self) -> str:
        """The name of the last person who modified the deck, empty text when unset; assign ``None`` to clear. At most
        255 characters.
        """
    @last_modified_by.setter
    def last_modified_by(self, value: str | None) -> None: ...
    @property
    def last_printed(self) -> _datetime.datetime | None:
        """When the deck was last printed, as an aware UTC ``datetime``; ``None`` when unset or unreadable. Assign a
        ``datetime`` or ``None``.
        """
    @last_printed.setter
    def last_printed(self, value: _datetime.datetime | None) -> None: ...
    @property
    def modified(self) -> _datetime.datetime | None:
        """When the deck was last modified, as an aware UTC ``datetime``; ``None`` when unset or unreadable. Assign a
        ``datetime`` or ``None``.
        """
    @modified.setter
    def modified(self, value: _datetime.datetime | None) -> None: ...
    @property
    def revision(self) -> int:
        """The revision number, 0 when unset or unreadable. Assign an ``int`` of at least 1 (anything lower raises
        ``ValueError``) or ``None`` to clear.
        """
    @revision.setter
    def revision(self, value: int | None) -> None: ...
    @property
    def subject(self) -> str:
        """The subject, empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @subject.setter
    def subject(self, value: str | None) -> None: ...
    @property
    def title(self) -> str:
        """The title of the deck, empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @title.setter
    def title(self, value: str | None) -> None: ...
    @property
    def version(self) -> str:
        """The version, empty text when unset; assign ``None`` to clear. At most 255 characters."""
    @version.setter
    def version(self, value: str | None) -> None: ...

@_final
class AppProperties:
    """The extended (app) properties of a presentation, such as ``company``, ``manager`` and the counts of pages, words
    and characters.
    """

    def __new__(cls, *, _private: _Never) -> AppProperties: ...
    @property
    def template(self) -> str | None:
        """The name of the template the deck was made from, or ``None`` when the file has none. Application properties
        are what the file says, except that a save after a slide edit refreshes the slide, notes and hidden-slide
        counts and drops the word and paragraph counts, which PowerPoint writes again. Assignable.
        """
    @template.setter
    def template(self, value: str | None) -> None: ...
    @property
    def manager(self) -> str | None:
        """The name of the manager of the author, or ``None``. Assignable."""
    @manager.setter
    def manager(self, value: str | None) -> None: ...
    @property
    def company(self) -> str | None:
        """The company name, or ``None``. Assignable."""
    @company.setter
    def company(self, value: str | None) -> None: ...
    @property
    def pages(self) -> int | None:
        """The page count the application recorded, or ``None``. Assignable."""
    @pages.setter
    def pages(self, value: int | None) -> None: ...
    @property
    def words(self) -> int | None:
        """The word count the application recorded, or ``None``. Assignable."""
    @words.setter
    def words(self, value: int | None) -> None: ...
    @property
    def characters(self) -> int | None:
        """The character count the application recorded, without spaces, or ``None``. Assignable."""
    @characters.setter
    def characters(self, value: int | None) -> None: ...
    @property
    def presentation_format(self) -> str | None:
        """The intended output of the deck (for example ``"Widescreen"``), or ``None``. Assignable."""
    @presentation_format.setter
    def presentation_format(self, value: str | None) -> None: ...
    @property
    def lines(self) -> int | None:
        """The line count the application recorded, or ``None``. Assignable."""
    @lines.setter
    def lines(self, value: int | None) -> None: ...
    @property
    def paragraphs(self) -> int | None:
        """The paragraph count the application recorded, or ``None``. Assignable."""
    @paragraphs.setter
    def paragraphs(self, value: int | None) -> None: ...
    @property
    def slides(self) -> int | None:
        """The slide count the application recorded, or ``None``. Assignable."""
    @slides.setter
    def slides(self, value: int | None) -> None: ...
    @property
    def notes(self) -> int | None:
        """The number of slides with notes the application recorded, or ``None``. Assignable."""
    @notes.setter
    def notes(self, value: int | None) -> None: ...
    @property
    def total_time(self) -> int | None:
        """The total editing time in minutes the application recorded, or ``None``. Assignable."""
    @total_time.setter
    def total_time(self, value: int | None) -> None: ...
    @property
    def hidden_slides(self) -> int | None:
        """The number of hidden slides the application recorded, or ``None``. Assignable."""
    @hidden_slides.setter
    def hidden_slides(self, value: int | None) -> None: ...
    @property
    def multimedia_clips(self) -> int | None:
        """The number of sound or video clips the application recorded, or ``None``. Assignable."""
    @multimedia_clips.setter
    def multimedia_clips(self, value: int | None) -> None: ...
    @property
    def scale_crop(self) -> bool | None:
        """Whether the thumbnail is scaled (``True``) or cropped (``False``), or ``None`` when not set. Assignable."""
    @scale_crop.setter
    def scale_crop(self, value: bool | None) -> None: ...
    @property
    def links_up_to_date(self) -> bool | None:
        """Whether the links of the deck are up to date, or ``None`` when not set. Assignable."""
    @links_up_to_date.setter
    def links_up_to_date(self, value: bool | None) -> None: ...
    @property
    def characters_with_spaces(self) -> int | None:
        """The character count the application recorded, spaces included, or ``None``. Assignable."""
    @characters_with_spaces.setter
    def characters_with_spaces(self, value: int | None) -> None: ...
    @property
    def shared_document(self) -> bool | None:
        """Whether the deck is shared between several producers, or ``None`` when not set. Assignable."""
    @shared_document.setter
    def shared_document(self, value: bool | None) -> None: ...
    @property
    def hyperlinks_changed(self) -> bool | None:
        """Whether the hyperlinks were changed since the last save by the application, or ``None`` when not set.
        Assignable.
        """
    @hyperlinks_changed.setter
    def hyperlinks_changed(self, value: bool | None) -> None: ...
    @property
    def application(self) -> str | None:
        """The name of the application that last saved the deck (for example ``"Microsoft Office PowerPoint"``), or
        ``None``. Assignable.
        """
    @application.setter
    def application(self, value: str | None) -> None: ...
    @property
    def application_version(self) -> str | None:
        """The version of that application as the file writes it (for example ``"16.0000"``), or ``None``. Assignable."""
    @application_version.setter
    def application_version(self, value: str | None) -> None: ...

@_final
class CustomFileTime:
    """A custom property value holding a date and time, given as the RFC 3339 string the file holds."""

    def __new__(cls, value: str) -> CustomFileTime: ...
    @property
    def value(self) -> str:
        """The date and time as the RFC 3339 string the file holds, with its time zone."""

@_final
class CustomProperty:
    """One custom document property: its name, id, format id, kind and value."""

    def __new__(cls, *, _private: _Never) -> CustomProperty: ...
    @property
    def name(self) -> str:
        """The name of the property, or ``None`` when the file gives none."""
    @property
    def pid(self) -> int:
        """The property id, unique in the file."""
    @property
    def fmtid(self) -> str:
        """The format id (a braced GUID) of the property."""
    @property
    def kind(self) -> str:
        """How the value is typed in the file: ``"lpstr"``, ``"lpwstr"``, ``"i4"``, ``"r8"``, ``"bool"``, ``"filetime"``,
        ``"empty"`` or ``"raw"`` (a type kept as bytes).
        """
    @property
    def value(self) -> str | int | float | bool | CustomFileTime | bytes | None:
        """The value: a ``str``, ``int``, ``float``, ``bool``, ``CustomFileTime``, ``None`` (kind ``"empty"``) or
        ``bytes`` (kind ``"raw"``).
        """

@_final
class CustomProperties:
    """The custom document properties of a presentation, looked up by name with ``get``, ``set`` and ``delete``."""

    def __new__(cls, *, _private: _Never) -> CustomProperties: ...
    def __len__(self) -> int: ...
    def __iter__(self) -> _Iterator[CustomProperty]: ...
    def get(self, name: str) -> CustomProperty | None:
        """The ``CustomProperty`` called ``name``, or ``None`` when there is none."""
    def set(self, name: str, value: str | int | float | bool | CustomFileTime | None) -> None:
        """Sets the custom property ``name``, adding it when it is new. ``value`` is a ``str``, an ``int`` that fits in
        32 bits, a finite ``float``, a ``bool``, a ``CustomFileTime`` or ``None`` (an empty value); another type
        raises ``TypeError``, a number out of range ``ValueError`` or ``OverflowError``. An existing property keeps
        its id.
        """
    def delete(self, name: str) -> None:
        """Removes the custom property ``name``; a name that is not there is ignored."""

@_final
class Section:
    """One presentation section: a named, contiguous run of slides."""

    def __new__(cls, *, _private: _Never) -> Section: ...
    @property
    def id(self) -> str:
        """The braced GUID PowerPoint identifies the section by."""
    @property
    def name(self) -> str:
        """The name of the section."""
    @property
    def slide_indices(self) -> tuple[int, ...]:
        """The zero-based indices of the slides of the section, in order."""
    @property
    def slide_ids(self) -> tuple[int, ...]:
        """The ids of the slides of the section (``slide.slide_id``), in order."""

@_final
class MediaInfo:
    """An immutable media inventory snapshot in slide draw order."""

    def __new__(cls, *, _private: _Never) -> MediaInfo: ...
    @property
    def slide_index(self) -> int:
        """The zero-based index of the slide the media is on."""
    @property
    def shape_id(self) -> int:
        """The id of the shape that shows the media, to give to ``extract_media``, ``replace_media`` and
        ``remove_media``.
        """
    @property
    def kind(self) -> str:
        """``"audio"`` or ``"video"``."""
    @property
    def part_name(self) -> str | None:
        """The name of the part that holds the media, or ``None`` when it is linked."""
    @property
    def content_type(self) -> str | None:
        """The MIME type of the embedded media, or ``None`` when it is linked."""
    @property
    def target(self) -> str | None:
        """The address of linked media, or ``None`` when it is embedded."""
    @property
    def poster_relationship_id(self) -> str | None:
        """The id of the relationship to the poster image, or ``None``."""
    @property
    def trim_start_ms(self) -> int | None:
        """Where playback starts, in milliseconds from the start of the media, or ``None``."""
    @property
    def trim_end_ms(self) -> int | None:
        """Where playback ends, in milliseconds from the start of the media, or ``None``."""
    @property
    def volume(self) -> int:
        """The volume in thousandths of a percent: ``100000`` is full volume."""
    @property
    def looped(self) -> bool:
        """Whether the media repeats until stopped."""
    @property
    def show_when_stopped(self) -> bool:
        """Whether the shape stays visible when the media is not playing."""
    @property
    def trigger(self) -> _Literal["automatic", "on_click", "in_click_sequence"]:
        """What starts playback: ``"automatic"``, ``"on_click"`` or ``"in_click_sequence"``."""
    @property
    def diagnostics(self) -> tuple[tuple[str, str | None], ...]:
        """What the inspection could not tell, as a tuple of ``(kind, detail)``: ``unsupported_content_type``,
        ``missing_playback_timing``, ``unsupported_playback_command`` or ``missing_poster``; ``detail`` is ``None``
        when the kind has none.
        """

@_final
class Element:
    """A checked physical XML owner. Snapshots are detached strings, while writes stage the native package and all owner
    tokens before one publication.
    """

    def __new__(cls, *, _private: _Never) -> Element: ...
    @property
    def xml(self) -> str:
        """The XML of the element as a string, a detached snapshot: editing it changes nothing until ``replace_xml``."""
    def replace_xml(self, xml: str) -> None:
        """Replaces the element with ``xml``, whose root must be the same element (namespace and name), with
        relationships it already has; it raises ``PptxError`` (``XmlError`` when the XML is malformed) and changes
        nothing when the check fails.

        A ``DOCTYPE`` is refused.
        """
@_final
class Chart:
    """A chart on a slide: its type, legend, categories and series, and ``replace_data``."""

    def __new__(cls, *, _private: _Never) -> Chart: ...
    @property
    def has_legend(self) -> bool:
        """Whether the chart shows a legend. Assignable."""
    @has_legend.setter
    def has_legend(self, value: bool) -> None: ...
    @property
    def legend_position(self) -> _Literal["r", "l", "t", "b", "tr"]:
        """Where the legend sits: ``"r"``, ``"l"``, ``"t"``, ``"b"`` or ``"tr"``. Any other value raises ``ValueError``.
        Assignable.
        """
    @legend_position.setter
    def legend_position(self, value: _Literal["r", "l", "t", "b", "tr"]) -> None: ...
    @property
    def legend_overlay(self) -> bool:
        """Whether the legend overlaps the plot area instead of shrinking it. Assign a ``bool``; another type raises
        ``TypeError``.
        """
    @legend_overlay.setter
    def legend_overlay(self, value: bool) -> None: ...
    @property
    def chart_type(self) -> int | None:
        """The ``XL_CHART_TYPE`` integer of the chart, or ``None`` when the chart is of a type not modelled."""
    @property
    def categories(self) -> tuple[str, ...]:
        """The category labels, as a tuple of ``str``."""
    @property
    def series(self) -> tuple[ChartSeries, ...]:
        """The series, as a tuple of ``ChartSeries``."""
    def replace_data(self, chart_data: object) -> None:
        """Replaces the categories and series with ``chart_data`` (``CategoryChartData`` or ``XyChartData``), keeping the
        chart type and its formatting.

        The series names, the categories and the values are replaced; the series keep their formatting.
        """

@_final
class ChartSeries:
    """One series of a chart: its ``name`` and ``values``."""

    def __new__(cls, *, _private: _Never) -> ChartSeries: ...
    @property
    def name(self) -> str:
        """The name of the series."""
    @property
    def values(self) -> list[float]:
        """The values of the series, as a list of ``float``."""
