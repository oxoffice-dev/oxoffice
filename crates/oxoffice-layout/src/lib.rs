//! Format-neutral layout output and font primitives.

pub mod bundled_fonts;
pub mod error;
pub mod font;
pub mod font_embedding;
pub mod glyph_coverage;
pub mod line;
mod narrow;
mod outline;
pub mod output;
pub mod paint;
pub mod path;
pub mod transform;

pub use error::{LayoutError, Result};
pub use font::{
    FontClass, FontContribution, FontContributionScope, FontFile, FontManager, FontMetrics,
    FontTraceEvent, GlyphCluster, MultilingualTextSegment, ShapedText, SystemFonts, TextDirection,
    TextScript,
};
pub use glyph_coverage::{draws_a_glyph, glyph_coverage_diagnostics, missing_glyph_diagnostics};
pub use line::{
    Align, ForcedBreakKind, FormMark, InlineItem, LayoutLine, LineBreakParams, LineClear, LineItem,
    LineSpacing, NoteRef, NoteStream, PositionalTab, TabAlign, TabLeader, TabStop, TextSegment,
    Underline, break_into_lines, break_multilingual_into_lines, first_strong_direction,
    has_right_to_left, shape_visual_line,
};
pub use output::{
    ChoiceOption, Color, Diagnostic, DocumentMetadata, DocumentStructure, Effect, FieldAlignment,
    FieldKind, FieldSource, FontData, FontId, FormField, FormFieldFragment, FormFieldId,
    FormFieldKind, FormMarker, GlyphRun, GroupElement, LayoutResult, MediaId, MultilingualGlyphRun,
    OutlineEntry, PageFrame, PathElement, Point, PositionedElement, Rect, SourceNodeId, SourceSpan,
    StructureId, StructureNode, StructureRole, TabAlignedField, is_language_tag, walk,
};
pub use paint::{GradientStop, LineCap, LineJoin, Paint, Stroke};
pub use path::{FillRule, Path, PathCommand};
pub use transform::Transform;
