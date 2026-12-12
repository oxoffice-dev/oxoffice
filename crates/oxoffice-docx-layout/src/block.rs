//! Block-level layout: paragraphs and tables as positioned blocks.

use crate::table::TableBlock;
use oxoffice_docx_oxml::borders::CT_PBdr;
use oxoffice_docx_oxml::drawing::{
    AnchorAlignH, AnchorAlignV, ST_RelativeFromH, ST_RelativeFromV, WrapType,
};
use oxoffice_layout::{
    Align, Color, FontMetrics, GroupElement, InlineItem, LayoutError, LayoutLine, LineBreakParams,
    MediaId, PositionedElement, SourceNodeId, StructureId, TextDirection,
};
use std::ops::Deref;
use std::sync::Arc;

/// A floating drawing anchored to a paragraph.
///
/// Offsets are kept in points alongside the frame they are measured from. A
/// `wp:anchor` offset is meaningless on its own: the same number means a
/// different place depending on whether it is relative to the page, the
/// margin, the text column or the paragraph.
#[derive(Debug, Clone)]
pub struct AnchoredDrawing {
    /// Rotation of a modeled shape around its own physical center.
    pub rotation_degrees: f64,
    /// Whether the layout makes form fields: the paginator then brackets
    /// what the drawing paints, so that no field but its own gathers it.
    pub form_fields: bool,
    /// Render underneath the text rather than on top of it.
    pub behind_doc: bool,
    /// Frame the horizontal offset is measured from.
    pub rel_h: ST_RelativeFromH,
    /// Horizontal offset in points.
    pub off_h: f64,
    /// Frame the vertical offset is measured from.
    pub rel_v: ST_RelativeFromV,
    /// Vertical offset in points.
    pub off_v: f64,
    /// Width in points.
    pub width: f64,
    /// Height in points.
    pub height: f64,
    /// How text flows around the drawing.
    pub wrap: WrapType,
    /// Space kept between the drawing and the text wrapping around it, in
    /// points.
    pub dist_top: f64,
    pub dist_bottom: f64,
    pub dist_left: f64,
    pub dist_right: f64,
    /// Horizontal alignment, used instead of the offset when present.
    pub align_h: Option<AnchorAlignH>,
    /// Vertical alignment, used instead of the offset when present.
    pub align_v: Option<AnchorAlignV>,
    /// What the drawing actually holds.
    pub content: AnchoredContent,
    /// Source description for an informative drawing.
    pub alternate_text: Option<String>,
    /// Logical figure node allocated before pagination.
    pub structure_id: Option<StructureId>,
}

/// The drawable content of an anchored drawing.
#[derive(Debug, Clone)]
pub enum AnchoredContent {
    /// A picture resolved to its content-addressed shared media identity.
    Image { media_id: MediaId },
    /// A backend-neutral group rendered in child-local chart coordinates.
    Group(GroupElement),
    /// A shape: preset geometry, an optional fill, and optional text.
    ///
    /// The text arrives already laid out, because breaking it into lines needs
    /// a font manager and that only exists in the engine.
    Shape {
        /// Preset geometry we recognise.
        preset: ShapePreset,
        /// Fill colour, or `None` for `a:noFill` and for fills we cannot
        /// resolve. An unfilled shape draws no body, only its text.
        fill: Option<Color>,
        /// What else the shape's own properties paint: a gradient in place
        /// of the fill, and an outline.
        look: ShapeLook,
        /// Laid-out paragraphs of the shape's text box.
        text: Vec<ParagraphBlock>,
        /// Whether the shape keeps its extent whatever its text: then the
        /// lines that do not fit are hidden, whole.
        fixed_height: bool,
        /// Space between the shape's edges and its text, in points: left,
        /// top, right, bottom.
        insets: [f64; 4],
        /// The turn in degrees, clockwise, of the text about the shape
        /// (`vert` 90, `vert270` -90). The text is laid out along the shape's
        /// height and turned about its centre, as a rotated cell's is.
        text_rotation: Option<f64>,
    },
}

/// A shape's gradient fill and outline, which its colour fill leaves out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShapeLook {
    pub gradient: Option<LookGradient>,
    pub outline: Option<LookOutline>,
}

/// A gradient with its colours resolved (theme and transparency included).
#[derive(Debug, Clone, PartialEq)]
pub struct LookGradient {
    pub kind: oxoffice_docx_oxml::drawing::ShapeGradientKind,
    pub stops: Vec<oxoffice_layout::GradientStop>,
}

/// An outline with its colour resolved, its width and dash in points.
#[derive(Debug, Clone, PartialEq)]
pub struct LookOutline {
    pub color: Color,
    pub width: f64,
    pub dash: Vec<f64>,
}

/// The preset geometries we can draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapePreset {
    /// A rectangle, drawn as a filled box.
    Rect,
    /// A straight line, drawn along the top edge of the extent.
    Line,
    /// A preset drawn from its geometry (`ellipse`, `roundRect`...); one the
    /// geometry does not know draws no body, but its text still is.
    Named(String),
}

impl ShapePreset {
    /// Map an `a:prstGeom@prst` value onto what we can draw.
    pub fn from_prst(prst: Option<&str>) -> Self {
        match prst {
            Some("rect") => ShapePreset::Rect,
            Some("line") | Some("straightConnector1") => ShapePreset::Line,
            Some(name) => ShapePreset::Named(name.to_owned()),
            None => ShapePreset::Named(String::new()),
        }
    }
}

/// A laid-out block element (paragraph or table).
#[derive(Debug, Clone)]
pub enum LayoutBlock {
    Paragraph(ParagraphBlock),
    Table(TableBlock),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct WordFieldOccurrence {
    pub source: oxoffice_layout::FieldSource,
    pub owner_id: Option<u64>,
    pub paint_scope: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WordAnnotationKind {
    EastAsian(oxoffice_docx_oxml::properties::CT_EastAsianLayout),
    Emphasis(oxoffice_docx_oxml::properties::ST_Em),
}

/// Resolved producer values use exact bits, with no style lookup after paint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WordAnnotationStyle {
    pub font_id: oxoffice_layout::FontId,
    pub font_size: u64,
    pub color: [u64; 4],
    pub bold: bool,
    pub italic: bool,
    pub baseline_offset: u64,
    pub spacing: u64,
    pub underline: Option<oxoffice_layout::Underline>,
    pub strike: bool,
    pub dstrike: bool,
    pub highlight: Option<[u64; 4]>,
    pub font_family: Option<String>,
    pub kern: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WordAnnotationRecipe {
    pub occurrence: WordFieldOccurrence,
    pub field_kind: Option<oxoffice_layout::FieldKind>,
    pub source_span: Option<oxoffice_layout::SourceSpan>,
    pub kind: WordAnnotationKind,
    pub fallback_emphasis: Option<oxoffice_docx_oxml::properties::ST_Em>,
    pub style: WordAnnotationStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WordAnnotationRootKind {
    Group,
    EmptySpan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WordInputAnnotation {
    pub slot: usize,
    pub recipe: Arc<WordAnnotationRecipe>,
    pub policies: PaintPolicies,
    pub kind: WordAnnotationRootKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WordLineAnnotation {
    pub line: usize,
    pub item: usize,
    pub input: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PaintAnnotation {
    path: Vec<usize>,
    recipe: Arc<WordAnnotationRecipe>,
    kind: WordAnnotationRootKind,
    base_count: usize,
    placement: [u64; 4],
}

impl WordAnnotationRecipe {
    fn retained_bytes(&self) -> Option<usize> {
        let mut bytes = std::mem::size_of::<Self>()
            .checked_add(2 * std::mem::size_of::<usize>())?
            .checked_add(self.style.font_family.as_ref().map_or(0, String::capacity))?;
        match &self.kind {
            WordAnnotationKind::EastAsian(layout) => {
                bytes = bytes
                    .checked_add(layout.combine_brackets.as_ref().map_or(0, String::capacity))?
                    .checked_add(
                        layout
                            .extra_attributes
                            .capacity()
                            .checked_mul(std::mem::size_of::<(String, String)>())?,
                    )?;
                for (name, value) in &layout.extra_attributes {
                    bytes = bytes
                        .checked_add(name.capacity())?
                        .checked_add(value.capacity())?;
                }
            }
            WordAnnotationKind::Emphasis(oxoffice_docx_oxml::properties::ST_Em::Other(value)) => {
                bytes = bytes.checked_add(value.capacity())?
            }
            _ => {}
        }
        if let Some(oxoffice_docx_oxml::properties::ST_Em::Other(value)) = &self.fallback_emphasis {
            bytes = bytes.checked_add(value.capacity())?;
        }
        Some(bytes)
    }
}

/// Private source facts retained alongside the exact Word paragraph occurrence.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WordParagraphPaint {
    pub rich_layout: bool,
    pub input_annotations: Vec<WordInputAnnotation>,
    pub line_annotations: Vec<WordLineAnnotation>,
    pub field_occurrences: Vec<(usize, WordFieldOccurrence)>,
    pub anchors: Vec<WordAnchorPaint>,
    pub rows: Vec<WordRowPaint>,
    pub plain_field_policy: Option<(bool, bool)>,
    pub structural_count: usize,
    pub legacy_cache: Option<WordLegacyCache>,
}

impl WordParagraphPaint {
    pub(crate) fn bind_annotation_origins(
        &mut self,
        lines: &[LayoutLine],
        origins: &[(usize, usize, usize)],
    ) -> oxoffice_layout::Result<()> {
        if self
            .input_annotations
            .windows(2)
            .any(|pair| pair[0].slot >= pair[1].slot)
        {
            return Err(paint_error());
        }
        let mut bound = Vec::new();
        bound
            .try_reserve_exact(self.input_annotations.len())
            .map_err(|_| paint_error())?;
        for &(line, item, slot) in origins {
            if let Ok(input) = self
                .input_annotations
                .binary_search_by_key(&slot, |annotation| annotation.slot)
            {
                if !matches!(
                    lines.get(line).and_then(|line| line.items.get(item)),
                    Some(oxoffice_layout::LineItem::Group { .. })
                ) {
                    return Err(paint_error());
                }
                bound.push(WordLineAnnotation { line, item, input });
            }
        }
        if bound.len() != self.input_annotations.len() {
            return Err(paint_error());
        }
        self.line_annotations = bound;
        Ok(())
    }

    pub(crate) fn annotation_at(
        &self,
        line: usize,
        item: usize,
    ) -> oxoffice_layout::Result<Option<&WordInputAnnotation>> {
        let Some(bound) = self
            .line_annotations
            .iter()
            .find(|bound| bound.line == line && bound.item == item)
        else {
            return Ok(None);
        };
        self.input_annotations
            .get(bound.input)
            .map(Some)
            .ok_or_else(paint_error)
    }

    pub(crate) fn for_line_range(
        &self,
        lines: &[LayoutLine],
        range: std::ops::Range<usize>,
    ) -> oxoffice_layout::Result<Self> {
        if range.start > range.end || range.end > lines.len() {
            return Err(paint_error());
        }
        let mut selected = self.clone();
        selected
            .line_annotations
            .retain(|bound| range.contains(&bound.line));
        for bound in &mut selected.line_annotations {
            bound.line -= range.start;
        }
        selected.rows.retain(|row| range.contains(&row.line));
        for row in &mut selected.rows {
            row.line -= range.start;
        }
        selected.structural_count = lines[range]
            .iter()
            .flat_map(|line| &line.items)
            .filter(|item| match item {
                oxoffice_layout::LineItem::Text(base) | oxoffice_layout::LineItem::Marker(base) => {
                    base.field_kind.is_some() || base.field_source.is_some()
                }
                _ => false,
            })
            .count();
        Ok(selected)
    }

    pub(crate) fn retained_bytes(&self) -> Option<usize> {
        let mut bytes = std::mem::size_of::<Self>()
            .checked_add(
                self.anchors
                    .capacity()
                    .checked_mul(std::mem::size_of::<WordAnchorPaint>())?,
            )?
            .checked_add(
                self.rows
                    .capacity()
                    .checked_mul(std::mem::size_of::<WordRowPaint>())?,
            )?;
        bytes = bytes
            .checked_add(
                self.input_annotations
                    .capacity()
                    .checked_mul(std::mem::size_of::<WordInputAnnotation>())?,
            )?
            .checked_add(
                self.line_annotations
                    .capacity()
                    .checked_mul(std::mem::size_of::<WordLineAnnotation>())?,
            )?
            .checked_add(
                self.field_occurrences
                    .capacity()
                    .checked_mul(std::mem::size_of::<(usize, WordFieldOccurrence)>())?,
            )?;
        for annotation in &self.input_annotations {
            bytes = bytes
                .checked_add(annotation.recipe.retained_bytes()?)?
                .checked_add(
                    annotation
                        .policies
                        .retained_bytes()?
                        .checked_sub(std::mem::size_of::<PaintPolicies>())?,
                )?;
        }
        if let Some(proof) = &self.legacy_cache {
            bytes = bytes.checked_add(
                proof
                    .producers
                    .capacity()
                    .checked_mul(std::mem::size_of::<WordLegacyProducer>())?,
            )?;
            for producer in &proof.producers {
                bytes =
                    bytes.checked_add(producer.language.as_ref().map_or(0, String::capacity))?;
            }
        }
        for row in &self.rows {
            bytes = bytes.checked_add(
                row.policies
                    .retained_bytes()?
                    .checked_sub(std::mem::size_of::<PaintPolicies>())?,
            )?;
        }
        for anchor in &self.anchors {
            match anchor {
                WordAnchorPaint::Image => {}
                WordAnchorPaint::Group { policies } => {
                    bytes = bytes.checked_add(
                        policies
                            .retained_bytes()?
                            .checked_sub(std::mem::size_of::<PaintPolicies>())?,
                    )?
                }
                WordAnchorPaint::Shape { paragraphs } => {
                    bytes = bytes.checked_add(
                        paragraphs
                            .capacity()
                            .checked_mul(std::mem::size_of::<WordParagraphPaint>())?,
                    )?;
                    for paragraph in paragraphs {
                        bytes = bytes.checked_add(
                            paragraph
                                .retained_bytes()?
                                .checked_sub(std::mem::size_of::<WordParagraphPaint>())?,
                        )?;
                    }
                }
            }
        }
        Some(bytes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WordLegacyCache {
    pub language_bytes_per_span: usize,
    pub producers: Vec<WordLegacyProducer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WordLegacyProducer {
    pub kern: bool,
    pub language: Option<String>,
    pub structural: bool,
    pub atomic_marker: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WordAnchorPaint {
    Image,
    Group { policies: PaintPolicies },
    Shape { paragraphs: Vec<WordParagraphPaint> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WordRowPaint {
    pub line: usize,
    pub item: usize,
    pub behind_end: usize,
    pub flow_end: usize,
    pub children_len: usize,
    pub policies: PaintPolicies,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PaintEntry {
    path: Vec<usize>,
    policy: Option<(bool, bool)>,
    occurrence: Option<WordFieldOccurrence>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PaintPolicies {
    entries: Vec<PaintEntry>,
    annotations: Vec<PaintAnnotation>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PaintedElements {
    elements: Vec<PositionedElement>,
    policies: PaintPolicies,
}

#[derive(Clone, Copy)]
pub(crate) enum FieldPaintOwner {
    Word {
        kern: bool,
        legacy: bool,
        occurrence: Option<WordFieldOccurrence>,
    },
    Neutral,
}

fn copy_paint_path(path: &[usize]) -> oxoffice_layout::Result<Vec<usize>> {
    let mut copied = Vec::new();
    copied
        .try_reserve_exact(path.len())
        .map_err(|_| paint_error())?;
    copied.extend_from_slice(path);
    Ok(copied)
}

fn paint_at_path<'a>(
    mut elements: &'a [PositionedElement],
    path: &[usize],
) -> Option<&'a PositionedElement> {
    let (last, parents) = path.split_last()?;
    for index in parents {
        elements = paint_children(elements.get(*index)?)?;
    }
    elements.get(*last)
}

/// A child-forest splice as the sorted path lists see it.
struct Shift<'a> {
    parent: &'a [usize],
    range: std::ops::Range<usize>,
    replacement_len: usize,
}

/// A paint record that is addressed by its path in the forest.
trait Pathed: Sized {
    fn path(&self) -> &[usize];
    fn path_mut(&mut self) -> &mut Vec<usize>;
}

impl Pathed for PaintEntry {
    fn path(&self) -> &[usize] {
        &self.path
    }
    fn path_mut(&mut self) -> &mut Vec<usize> {
        &mut self.path
    }
}

impl Pathed for PaintAnnotation {
    fn path(&self) -> &[usize] {
        &self.path
    }
    fn path_mut(&mut self) -> &mut Vec<usize> {
        &mut self.path
    }
}

/// The records of a replacement forest, addressed from the forest it lands
/// in: each path gains the parent and the start of the range.
fn rebased<T: Pathed>(mut items: Vec<T>, shift: &Shift<'_>) -> oxoffice_layout::Result<Vec<T>> {
    for item in &mut items {
        let path = item.path_mut();
        let slot = path
            .first()
            .and_then(|slot| slot.checked_add(shift.range.start))
            .ok_or_else(paint_error)?;
        path.try_reserve(shift.parent.len())
            .map_err(|_| paint_error())?;
        path[0] = slot;
        path.splice(0..0, shift.parent.iter().copied());
    }
    Ok(items)
}

/// Where a splice lands in a sorted path list, and what it needs; made
/// before anything is changed, so that the splice itself cannot fail.
struct SplicePlan<T> {
    low: usize,
    high: usize,
    end: usize,
    removed: Vec<T>,
}

/// Splicing the sorted path list of a forest, in two steps: `plan_splice`
/// refuses what cannot be done and reserves what is needed, leaving the list
/// as it was; `splice_paths` then cannot fail.
trait SplicePaths<T: Pathed> {
    fn plan_splice(
        &mut self,
        shift: &Shift<'_>,
        added: &[T],
    ) -> oxoffice_layout::Result<SplicePlan<T>>;

    /// Replace the records under `shift.parent` whose slot is in the range by
    /// `added` (already addressed from the whole forest), move the later
    /// slots of that parent, and return the removed records, addressed from
    /// the removed forest.
    fn splice_paths(&mut self, shift: &Shift<'_>, added: Vec<T>, plan: SplicePlan<T>) -> Vec<T>;
}

impl<T: Pathed> SplicePaths<T> for Vec<T> {
    fn plan_splice(
        &mut self,
        shift: &Shift<'_>,
        added: &[T],
    ) -> oxoffice_layout::Result<SplicePlan<T>> {
        let parent = shift.parent;
        let depth = parent.len();
        // The records strictly under `parent` are contiguous, and ordered by
        // their slot in it first.
        let first = self.partition_point(|item| item.path() < parent);
        let under = self[first..].partition_point(|item| item.path().starts_with(parent));
        let end = first + under;
        let slot = |item: &T| item.path().get(depth).copied();
        let low = first
            + self[first..end]
                .partition_point(|item| slot(item).is_some_and(|s| s < shift.range.start));
        let high = low
            + self[low..end]
                .partition_point(|item| slot(item).is_some_and(|s| s < shift.range.end));
        let removed_len = shift.range.end - shift.range.start;
        // The slot a record after the range takes; the last record is the
        // one with the largest slot.
        let moved = |slot: usize| {
            slot.checked_sub(removed_len)
                .and_then(|slot| slot.checked_add(shift.replacement_len))
        };
        if high < end
            && self[end - 1]
                .path()
                .get(depth)
                .copied()
                .and_then(moved)
                .is_none()
        {
            return Err(paint_error());
        }
        // What was sorted stays so; refuse a replacement whose own records
        // are not.
        let before = low.checked_sub(1).map(|index| self[index].path());
        let after = self.get(high).map(|item| {
            item.path().iter().enumerate().map(|(at, &value)| {
                if at == depth && high < end {
                    moved(value).unwrap_or(value)
                } else {
                    value
                }
            })
        });
        let sorted = added.windows(2).all(|pair| pair[0].path() < pair[1].path())
            && match (before, added.first()) {
                (Some(before), Some(first)) => before < first.path(),
                _ => true,
            }
            && match (added.last(), after) {
                (Some(last), Some(after)) => last.path().iter().copied().cmp(after).is_lt(),
                _ => true,
            };
        if !sorted {
            return Err(paint_error());
        }
        self.try_reserve(added.len()).map_err(|_| paint_error())?;
        let mut removed = Vec::new();
        removed
            .try_reserve_exact(high - low)
            .map_err(|_| paint_error())?;
        Ok(SplicePlan {
            low,
            high,
            end,
            removed,
        })
    }

    fn splice_paths(&mut self, shift: &Shift<'_>, added: Vec<T>, plan: SplicePlan<T>) -> Vec<T> {
        let depth = shift.parent.len();
        let SplicePlan {
            low,
            high,
            end,
            mut removed,
        } = plan;
        let added_len = added.len();
        for mut item in self.splice(low..high, added) {
            let path = item.path_mut();
            path.drain(..depth);
            path[0] -= shift.range.start;
            removed.push(item);
        }
        let removed_len = shift.range.end - shift.range.start;
        if removed_len != shift.replacement_len {
            for item in &mut self[low + added_len..end - (high - low) + added_len] {
                let path = item.path_mut();
                path[depth] = path[depth] - removed_len + shift.replacement_len;
            }
        }
        removed
    }
}

fn paint_error() -> LayoutError {
    LayoutError::Layout("inconsistent positioned field paint ownership".to_owned())
}

fn paint_children(element: &PositionedElement) -> Option<&[PositionedElement]> {
    match element {
        PositionedElement::Group(group) => Some(&group.children),
        PositionedElement::MarkedContent { children, .. } => Some(children),
        _ => None,
    }
}

fn paint_children_mut(element: &mut PositionedElement) -> Option<&mut Vec<PositionedElement>> {
    match element {
        PositionedElement::Group(group) => Some(&mut group.children),
        PositionedElement::MarkedContent { children, .. } => Some(children),
        _ => None,
    }
}

fn paint_field(element: &PositionedElement) -> bool {
    match element {
        PositionedElement::Text(run) => run.field_kind.is_some() || run.field_source.is_some(),
        PositionedElement::MultilingualText(run) => {
            run.field_kind.is_some() || run.field_source.is_some()
        }
        _ => false,
    }
}

impl PaintPolicies {
    pub(crate) fn validate(&self, elements: &[PositionedElement]) -> oxoffice_layout::Result<()> {
        let mut stack = Vec::new();
        stack.try_reserve(1).map_err(|_| paint_error())?;
        stack.push((elements, 0usize));
        let mut path = Vec::new();
        let mut cursor = 0;
        while let Some((forest, next)) = stack.last_mut() {
            if *next == forest.len() {
                stack.pop();
                if !stack.is_empty() {
                    path.pop();
                }
                continue;
            }
            let index = *next;
            *next += 1;
            let element = &forest[index];
            path.try_reserve(1).map_err(|_| paint_error())?;
            path.push(index);
            if paint_field(element) {
                if self
                    .entries
                    .get(cursor)
                    .is_none_or(|entry| entry.path != path)
                {
                    return Err(paint_error());
                }
                cursor += 1;
            }
            if let Some(children) = paint_children(element) {
                stack.try_reserve(1).map_err(|_| paint_error())?;
                stack.push((children, 0));
            } else {
                path.pop();
            }
        }
        if cursor != self.entries.len() {
            return Err(paint_error());
        }
        self.validate_annotations(elements)
    }

    /// Whether an annotation roots at `parent` or above it, so that the
    /// children of `parent` belong to the annotation.
    fn annotation_covers(&self, parent: &[usize]) -> bool {
        (1..=parent.len()).any(|length| {
            self.annotations
                .binary_search_by(|annotation| annotation.path.as_slice().cmp(&parent[..length]))
                .is_ok()
        })
    }

    pub(crate) fn field_occurrence(
        &self,
        path: &[usize],
    ) -> oxoffice_layout::Result<Option<WordFieldOccurrence>> {
        let index = self
            .entries
            .binary_search_by(|entry| entry.path.as_slice().cmp(path))
            .map_err(|_| paint_error())?;
        Ok(self.entries[index].occurrence)
    }

    pub(crate) fn field_count(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn annotation(
        &self,
        path: &[usize],
    ) -> Option<(Arc<WordAnnotationRecipe>, WordAnnotationRootKind, [u64; 4])> {
        self.annotations
            .binary_search_by(|annotation| annotation.path.as_slice().cmp(path))
            .ok()
            .map(|index| {
                let annotation = &self.annotations[index];
                (
                    Arc::clone(&annotation.recipe),
                    annotation.kind,
                    annotation.placement,
                )
            })
    }

    pub(crate) fn annotation_occurrences(
        &self,
    ) -> oxoffice_layout::Result<Vec<WordFieldOccurrence>> {
        let mut occurrences = Vec::new();
        occurrences
            .try_reserve_exact(self.annotations.len())
            .map_err(|_| paint_error())?;
        occurrences.extend(
            self.annotations
                .iter()
                .map(|annotation| annotation.recipe.occurrence),
        );
        Ok(occurrences)
    }

    pub(crate) fn attach_annotation(
        &mut self,
        elements: &[PositionedElement],
        path: &[usize],
        recipe: Arc<WordAnnotationRecipe>,
        kind: WordAnnotationRootKind,
        base_count: usize,
        placement: [u64; 4],
    ) -> oxoffice_layout::Result<()> {
        self.validate(elements)?;
        let annotation = PaintAnnotation {
            path: copy_paint_path(path)?,
            recipe,
            kind,
            base_count,
            placement,
        };
        self.annotations.try_reserve(1).map_err(|_| paint_error())?;
        let index = self
            .annotations
            .binary_search_by(|annotation| annotation.path.as_slice().cmp(path))
            .err()
            .ok_or_else(paint_error)?;
        self.annotations.insert(index, annotation);
        if let Err(error) = self.validate_annotations(elements) {
            self.annotations.remove(index);
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn retire_annotations(&mut self) {
        self.annotations = Vec::new();
    }

    fn validate_annotations(&self, elements: &[PositionedElement]) -> oxoffice_layout::Result<()> {
        if self
            .annotations
            .windows(2)
            .any(|pair| pair[1].path.starts_with(&pair[0].path) || pair[0].path >= pair[1].path)
        {
            return Err(paint_error());
        }
        for annotation in &self.annotations {
            let root = paint_at_path(elements, &annotation.path).ok_or_else(paint_error)?;
            if !matches!(root, PositionedElement::Group(_)) || annotation.base_count == 0 {
                return Err(paint_error());
            }
            let mut count = 0usize;
            for entry in self
                .entries
                .iter()
                .filter(|entry| entry.path.starts_with(&annotation.path))
            {
                let leaf = paint_at_path(elements, &entry.path).ok_or_else(paint_error)?;
                let (source, kind, empty) = match leaf {
                    PositionedElement::Text(run) => (
                        run.field_source,
                        run.field_kind,
                        run.text.is_empty() && run.glyph_ids.is_empty(),
                    ),
                    PositionedElement::MultilingualText(run) => (
                        run.field_source,
                        run.field_kind,
                        run.logical_text.is_empty() && run.glyph_ids.is_empty(),
                    ),
                    _ => return Err(paint_error()),
                };
                if source != Some(annotation.recipe.occurrence.source)
                    || kind != annotation.recipe.field_kind
                    || entry.policy != Some((annotation.recipe.style.kern, true))
                    || entry.occurrence != Some(annotation.recipe.occurrence)
                    || annotation.kind == WordAnnotationRootKind::EmptySpan && !empty
                {
                    return Err(paint_error());
                }
                count = count.checked_add(1).ok_or_else(paint_error)?;
            }
            if count != annotation.base_count
                || annotation
                    .placement
                    .iter()
                    .any(|bits| !f64::from_bits(*bits).is_finite())
            {
                return Err(paint_error());
            }
        }
        Ok(())
    }

    pub(crate) fn translate_annotation_roots(
        &mut self,
        elements: &[PositionedElement],
        dx: f64,
        dy: f64,
    ) -> oxoffice_layout::Result<()> {
        self.validate(elements)?;
        for annotation in &mut self.annotations {
            let nested_group = (1..annotation.path.len()).any(|length| {
                matches!(
                    paint_at_path(elements, &annotation.path[..length]),
                    Some(PositionedElement::Group(_))
                )
            });
            if !nested_group {
                annotation.placement[0] = (f64::from_bits(annotation.placement[0]) + dx).to_bits();
                annotation.placement[1] = (f64::from_bits(annotation.placement[1]) + dy).to_bits();
                annotation.placement[2] = (f64::from_bits(annotation.placement[2]) + dy).to_bits();
            }
        }
        self.validate_annotations(elements)
    }

    pub(crate) fn required(&self, path: &[usize]) -> oxoffice_layout::Result<Option<(bool, bool)>> {
        let index = self
            .entries
            .binary_search_by(|entry| entry.path.as_slice().cmp(path))
            .map_err(|_| paint_error())?;
        Ok(self.entries[index].policy)
    }

    pub(crate) fn retained_bytes(&self) -> Option<usize> {
        let mut bytes = std::mem::size_of::<Self>()
            .checked_add(
                self.entries
                    .capacity()
                    .checked_mul(std::mem::size_of::<PaintEntry>())?,
            )?
            .checked_add(
                self.annotations
                    .capacity()
                    .checked_mul(std::mem::size_of::<PaintAnnotation>())?,
            )?;
        for entry in &self.entries {
            bytes = bytes.checked_add(
                entry
                    .path
                    .capacity()
                    .checked_mul(std::mem::size_of::<usize>())?,
            )?;
        }
        for annotation in &self.annotations {
            bytes = bytes
                .checked_add(
                    annotation
                        .path
                        .capacity()
                        .checked_mul(std::mem::size_of::<usize>())?,
                )?
                .checked_add(annotation.recipe.retained_bytes()?)?;
        }
        Some(bytes)
    }
}

impl PaintedElements {
    pub(crate) fn from_parts(
        elements: Vec<PositionedElement>,
        policies: PaintPolicies,
    ) -> oxoffice_layout::Result<Self> {
        policies.validate(&elements)?;
        Ok(Self { elements, policies })
    }

    pub(crate) fn into_parts(
        self,
    ) -> oxoffice_layout::Result<(Vec<PositionedElement>, PaintPolicies)> {
        self.policies.validate(&self.elements)?;
        Ok((self.elements, self.policies))
    }

    pub(crate) fn non_field(elements: Vec<PositionedElement>) -> oxoffice_layout::Result<Self> {
        Self::from_parts(elements, PaintPolicies::default())
    }

    /// Only the public neutral compatibility boundary may identify neutral fields.
    pub(crate) fn neutral(elements: Vec<PositionedElement>) -> oxoffice_layout::Result<Self> {
        fn collect(
            elements: &[PositionedElement],
            path: &mut Vec<usize>,
            entries: &mut Vec<PaintEntry>,
        ) -> oxoffice_layout::Result<()> {
            for (index, element) in elements.iter().enumerate() {
                path.try_reserve(1).map_err(|_| paint_error())?;
                path.push(index);
                if paint_field(element) {
                    entries.try_reserve(1).map_err(|_| paint_error())?;
                    entries.push(PaintEntry {
                        path: copy_paint_path(path)?,
                        policy: None,
                        occurrence: None,
                    });
                }
                if let Some(children) = paint_children(element) {
                    collect(children, path, entries)?;
                }
                path.pop();
            }
            Ok(())
        }
        let mut policies = PaintPolicies::default();
        collect(&elements, &mut Vec::new(), &mut policies.entries)?;
        Self::from_parts(elements, policies)
    }

    pub(crate) fn push_non_field(
        &mut self,
        element: PositionedElement,
    ) -> oxoffice_layout::Result<()> {
        PaintPolicies::default().validate(std::slice::from_ref(&element))?;
        self.elements.try_reserve(1).map_err(|_| paint_error())?;
        self.elements.push(element);
        Ok(())
    }

    pub(crate) fn push_field(
        &mut self,
        element: PositionedElement,
        owner: FieldPaintOwner,
    ) -> oxoffice_layout::Result<()> {
        if !paint_field(&element) {
            return Err(paint_error());
        }
        let mut path = Vec::new();
        path.try_reserve_exact(1).map_err(|_| paint_error())?;
        path.push(self.elements.len());
        self.elements.try_reserve(1).map_err(|_| paint_error())?;
        self.policies
            .entries
            .try_reserve(1)
            .map_err(|_| paint_error())?;
        let (policy, occurrence) = match owner {
            FieldPaintOwner::Word {
                kern,
                legacy,
                occurrence,
            } => (Some((kern, legacy)), occurrence),
            FieldPaintOwner::Neutral => (None, None),
        };
        self.elements.push(element);
        self.policies.entries.push(PaintEntry {
            path,
            policy,
            occurrence,
        });
        Ok(())
    }

    pub(crate) fn len(&self) -> usize {
        self.elements.len()
    }
    pub(crate) fn elements(&self) -> &[PositionedElement] {
        &self.elements
    }
    pub(crate) fn coordinate_elements_mut(&mut self) -> &mut [PositionedElement] {
        &mut self.elements
    }
    pub(crate) fn policies(&self) -> &PaintPolicies {
        &self.policies
    }

    /// Checked child-forest surgery. All fallible allocation and path work precedes moving glyph storage.
    ///
    /// The cost is that of the change: the paths under `parent` are one
    /// contiguous run of the sorted ownership lists, found by binary search,
    /// and only that run is rewritten, so a page of N fields takes N splices
    /// of work each proportional to the elements they move, not to the page.
    pub(crate) fn splice_at(
        &mut self,
        parent: &[usize],
        range: std::ops::Range<usize>,
        replacement: &mut Self,
    ) -> oxoffice_layout::Result<Self> {
        debug_assert!(self.policies.validate(&self.elements).is_ok());
        replacement.policies.validate(&replacement.elements)?;
        let mut children = self.elements.as_slice();
        for index in parent {
            children = children
                .get(*index)
                .and_then(paint_children)
                .ok_or_else(paint_error)?;
        }
        if range.start > range.end || range.end > children.len() {
            return Err(paint_error());
        }
        if self.policies.annotation_covers(parent) {
            return Err(paint_error());
        }
        let removed_len = range.end - range.start;
        let replacement_len = replacement.len();
        let final_len = children
            .len()
            .checked_sub(removed_len)
            .and_then(|n| n.checked_add(replacement_len))
            .ok_or_else(paint_error)?;
        let shift = Shift {
            parent,
            range: range.clone(),
            replacement_len,
        };
        let new_entries = rebased(std::mem::take(&mut replacement.policies.entries), &shift)?;
        let new_annotations = rebased(
            std::mem::take(&mut replacement.policies.annotations),
            &shift,
        )?;
        let mut removed_elements = Vec::new();
        removed_elements
            .try_reserve_exact(removed_len)
            .map_err(|_| paint_error())?;
        let mut destination = &mut self.elements;
        for index in parent {
            destination =
                paint_children_mut(&mut destination[*index]).expect("validated child forest");
        }
        destination
            .try_reserve(final_len.saturating_sub(destination.len()))
            .map_err(|_| paint_error())?;
        // Both lists are checked before either is changed.
        let entries_plan = self.policies.entries.plan_splice(&shift, &new_entries)?;
        let annotations_plan = self
            .policies
            .annotations
            .plan_splice(&shift, &new_annotations)?;
        let removed = self
            .policies
            .entries
            .splice_paths(&shift, new_entries, entries_plan);
        let removed_annotations =
            self.policies
                .annotations
                .splice_paths(&shift, new_annotations, annotations_plan);
        removed_elements.extend(destination.splice(range, replacement.elements.drain(..)));
        Ok(Self {
            elements: removed_elements,
            policies: PaintPolicies {
                entries: removed,
                annotations: removed_annotations,
            },
        })
    }

    pub(crate) fn append(&mut self, other: &mut Self) -> oxoffice_layout::Result<()> {
        self.splice_at(&[], self.len()..self.len(), other)?;
        Ok(())
    }

    pub(crate) fn split_off(&mut self, index: usize) -> oxoffice_layout::Result<Self> {
        self.splice_at(&[], index..self.len(), &mut Self::default())
    }

    pub(crate) fn permute_at(
        &mut self,
        parent: &[usize],
        positions: &[usize],
        old_for_destination: &[usize],
    ) -> oxoffice_layout::Result<()> {
        self.policies.validate(&self.elements)?;
        if self
            .policies
            .annotations
            .iter()
            .any(|annotation| parent.starts_with(&annotation.path))
        {
            return Err(paint_error());
        }
        let mut children = self.elements.as_slice();
        for index in parent {
            children = children
                .get(*index)
                .and_then(paint_children)
                .ok_or_else(paint_error)?;
        }
        if positions.len() != old_for_destination.len()
            || positions.windows(2).any(|p| p[0] >= p[1])
            || positions.last().is_some_and(|i| *i >= children.len())
        {
            return Err(paint_error());
        }
        let mut inverse = Vec::new();
        inverse
            .try_reserve_exact(positions.len())
            .map_err(|_| paint_error())?;
        inverse.resize(positions.len(), usize::MAX);
        for (destination, old) in old_for_destination.iter().copied().enumerate() {
            if old >= inverse.len() || inverse[old] != usize::MAX {
                return Err(paint_error());
            }
            inverse[old] = destination;
        }
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(self.policies.entries.len())
            .map_err(|_| paint_error())?;
        for entry in &self.policies.entries {
            entries.push(PaintEntry {
                path: copy_paint_path(&entry.path)?,
                policy: entry.policy,
                occurrence: entry.occurrence,
            });
        }
        for entry in &mut entries {
            if entry.path.starts_with(parent)
                && entry.path.len() > parent.len()
                && let Ok(old) = positions.binary_search(&entry.path[parent.len()])
            {
                entry.path[parent.len()] = positions[inverse[old]];
            }
        }
        entries.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        let mut annotations = Vec::new();
        annotations
            .try_reserve_exact(self.policies.annotations.len())
            .map_err(|_| paint_error())?;
        for annotation in &self.policies.annotations {
            let mut path = copy_paint_path(&annotation.path)?;
            if path.starts_with(parent)
                && path.len() > parent.len()
                && let Ok(old) = positions.binary_search(&path[parent.len()])
            {
                path[parent.len()] = positions[inverse[old]];
            }
            annotations.push(PaintAnnotation {
                path,
                recipe: Arc::clone(&annotation.recipe),
                kind: annotation.kind,
                base_count: annotation.base_count,
                placement: annotation.placement,
            });
        }
        annotations.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        let mut slots = Vec::new();
        slots
            .try_reserve_exact(positions.len())
            .map_err(|_| paint_error())?;
        let mut destination = &mut self.elements;
        for index in parent {
            destination =
                paint_children_mut(&mut destination[*index]).expect("validated child forest");
        }
        for position in positions {
            slots.push(Some(std::mem::replace(
                &mut destination[*position],
                PositionedElement::MarkedContent {
                    structure: None,
                    children: Vec::new(),
                },
            )));
        }
        for (position, old) in positions.iter().zip(old_for_destination) {
            destination[*position] = slots[*old].take().expect("validated permutation");
        }
        self.policies.entries = entries;
        self.policies.annotations = annotations;
        Ok(())
    }

    pub(crate) fn wrap(mut self, mut shell: PositionedElement) -> oxoffice_layout::Result<Self> {
        self.policies.validate(&self.elements)?;
        if paint_children(&shell).is_none_or(|children| !children.is_empty()) {
            return Err(paint_error());
        }
        for entry in &mut self.policies.entries {
            entry.path.try_reserve(1).map_err(|_| paint_error())?;
            entry.path.insert(0, 0);
        }
        for annotation in &mut self.policies.annotations {
            annotation.path.try_reserve(1).map_err(|_| paint_error())?;
            annotation.path.insert(0, 0);
        }
        let mut roots = Vec::new();
        roots.try_reserve_exact(1).map_err(|_| paint_error())?;
        *paint_children_mut(&mut shell).expect("validated wrapper") = self.elements;
        roots.push(shell);
        self.elements = roots;
        Ok(self)
    }
}

impl PaintPolicies {
    /// Emit from a known producer before its private context is erased.
    pub(crate) fn emit(
        &mut self,
        elements: &mut Vec<PositionedElement>,
        element: PositionedElement,
        owner: FieldPaintOwner,
    ) -> oxoffice_layout::Result<()> {
        self.validate(elements)?;
        let mut output = PaintedElements {
            elements: std::mem::take(elements),
            policies: std::mem::take(self),
        };
        let result = if paint_field(&element) {
            output.push_field(element, owner)
        } else {
            output.push_non_field(element)
        };
        *elements = output.elements;
        *self = output.policies;
        result
    }

    pub(crate) fn append(
        &mut self,
        elements: &mut Vec<PositionedElement>,
        mut other: PaintedElements,
    ) -> oxoffice_layout::Result<()> {
        self.validate(elements)?;
        let mut output = PaintedElements {
            elements: std::mem::take(elements),
            policies: std::mem::take(self),
        };
        let result = output.append(&mut other);
        *elements = output.elements;
        *self = output.policies;
        result
    }

    pub(crate) fn permute(
        &mut self,
        elements: &mut Vec<PositionedElement>,
        positions: &[usize],
        old_for_destination: &[usize],
    ) -> oxoffice_layout::Result<()> {
        self.validate(elements)?;
        let mut output = PaintedElements {
            elements: std::mem::take(elements),
            policies: std::mem::take(self),
        };
        let result = output.permute_at(&[], positions, old_for_destination);
        *elements = output.elements;
        *self = output.policies;
        result
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PaintLayers {
    pub behind: PaintedElements,
    pub regular: PaintedElements,
    pub front: PaintedElements,
}

impl PaintLayers {
    pub(crate) fn accept_note(
        &mut self,
        note: oxoffice_layout::Result<(f64, PaintLayers)>,
    ) -> oxoffice_layout::Result<f64> {
        let (height, mut layers) = note?;
        self.append(&mut layers)?;
        Ok(height)
    }

    pub(crate) fn append(&mut self, other: &mut Self) -> oxoffice_layout::Result<()> {
        self.behind.append(&mut other.behind)?;
        self.regular.append(&mut other.regular)?;
        self.front.append(&mut other.front)
    }

    pub(crate) fn flatten(mut self) -> oxoffice_layout::Result<PaintedElements> {
        self.behind.append(&mut self.regular)?;
        self.behind.append(&mut self.front)?;
        Ok(self.behind)
    }
}

impl WordParagraphPaint {
    pub(crate) fn remap_sources(
        &mut self,
        nodes: &std::collections::HashMap<SourceNodeId, SourceNodeId>,
    ) -> oxoffice_layout::Result<()> {
        for (_, occurrence) in &mut self.field_occurrences {
            occurrence.source.node = *nodes.get(&occurrence.source.node).ok_or_else(paint_error)?;
        }
        for annotation in &mut self.input_annotations {
            let recipe = Arc::make_mut(&mut annotation.recipe);
            recipe.occurrence.source.node = *nodes
                .get(&recipe.occurrence.source.node)
                .ok_or_else(paint_error)?;
            if let Some(span) = &mut recipe.source_span {
                span.node = *nodes.get(&span.node).ok_or_else(paint_error)?;
            }
            annotation.policies.remap_sources(nodes)?;
        }
        for row in &mut self.rows {
            row.policies.remap_sources(nodes)?;
        }
        for anchor in &mut self.anchors {
            match anchor {
                WordAnchorPaint::Image => {}
                WordAnchorPaint::Group { policies } => policies.remap_sources(nodes)?,
                WordAnchorPaint::Shape { paragraphs } => {
                    for paragraph in paragraphs {
                        paragraph.remap_sources(nodes)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn rebind_source(
        &mut self,
        node: Option<SourceNodeId>,
    ) -> oxoffice_layout::Result<()> {
        let Some(node) = node else {
            if !self.input_annotations.is_empty() {
                return Err(paint_error());
            }
            self.field_occurrences.clear();
            return Ok(());
        };
        for (_, occurrence) in &mut self.field_occurrences {
            occurrence.source.node = node;
        }
        for annotation in &mut self.input_annotations {
            let recipe = Arc::make_mut(&mut annotation.recipe);
            recipe.occurrence.source.node = node;
            if let Some(span) = &mut recipe.source_span {
                span.node = node;
            }
            annotation.policies.rebind_source(node);
        }
        for row in &mut self.rows {
            row.policies.rebind_source(node);
        }
        Ok(())
    }
}

impl PaintPolicies {
    fn remap_sources(
        &mut self,
        nodes: &std::collections::HashMap<SourceNodeId, SourceNodeId>,
    ) -> oxoffice_layout::Result<()> {
        for entry in &mut self.entries {
            if let Some(occurrence) = &mut entry.occurrence {
                occurrence.source.node =
                    *nodes.get(&occurrence.source.node).ok_or_else(paint_error)?;
            }
        }
        for annotation in &mut self.annotations {
            let recipe = Arc::make_mut(&mut annotation.recipe);
            recipe.occurrence.source.node = *nodes
                .get(&recipe.occurrence.source.node)
                .ok_or_else(paint_error)?;
            if let Some(span) = &mut recipe.source_span {
                span.node = *nodes.get(&span.node).ok_or_else(paint_error)?;
            }
        }
        Ok(())
    }

    fn rebind_source(&mut self, node: SourceNodeId) {
        for entry in &mut self.entries {
            if let Some(occurrence) = &mut entry.occurrence {
                occurrence.source.node = node;
            }
        }
        for annotation in &mut self.annotations {
            let recipe = Arc::make_mut(&mut annotation.recipe);
            recipe.occurrence.source.node = node;
            if let Some(span) = &mut recipe.source_span {
                span.node = node;
            }
        }
    }
}

impl PaintedElements {
    pub(crate) fn clear_annotation_kind(&mut self, path: &[usize]) -> oxoffice_layout::Result<()> {
        self.policies.validate(&self.elements)?;
        let index = self
            .policies
            .annotations
            .binary_search_by(|annotation| annotation.path.as_slice().cmp(path))
            .map_err(|_| paint_error())?;
        let mut recipe = self.policies.annotations[index].recipe.as_ref().clone();
        recipe.field_kind = None;
        let recipe = Arc::new(recipe);
        for entry in self
            .policies
            .entries
            .iter()
            .filter(|entry| entry.path.starts_with(path))
        {
            match paint_at_path_mut(&mut self.elements, &entry.path)
                .expect("validated annotation base leaf")
            {
                PositionedElement::Text(run) => run.field_kind = None,
                PositionedElement::MultilingualText(run) => run.field_kind = None,
                _ => unreachable!("validated annotation base kind"),
            }
        }
        self.policies.annotations[index].recipe = recipe;
        Ok(())
    }
}

fn paint_at_path_mut<'a>(
    mut elements: &'a mut Vec<PositionedElement>,
    path: &[usize],
) -> Option<&'a mut PositionedElement> {
    let (last, parents) = path.split_last()?;
    for index in parents {
        elements = paint_children_mut(elements.get_mut(*index)?)?;
    }
    elements.get_mut(*last)
}

impl RowSemantics {
    pub(crate) fn with_repetition_scope(
        &self,
        scope: u64,
    ) -> oxoffice_layout::Result<Option<Self>> {
        let mut owners = std::collections::HashSet::new();
        collect_row_annotation_owners(self, &mut owners)?;
        if owners.is_empty() {
            return Ok(None);
        }
        let mut repeated = self.clone();
        rescope_row_annotations(&mut repeated, &owners, scope);
        Ok(Some(repeated))
    }
}

fn collect_row_annotation_owners(
    row: &RowSemantics,
    owners: &mut std::collections::HashSet<WordFieldOccurrence>,
) -> oxoffice_layout::Result<()> {
    for cell in &row.cells {
        for block in &cell.blocks {
            match block {
                CellBlockSemantics::Paragraph(paragraph) => {
                    collect_paint_annotation_owners(&paragraph.paint, owners)?
                }
                CellBlockSemantics::Table(table) => {
                    for row in &table.rows {
                        collect_row_annotation_owners(row, owners)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn collect_paint_annotation_owners(
    paint: &WordParagraphPaint,
    owners: &mut std::collections::HashSet<WordFieldOccurrence>,
) -> oxoffice_layout::Result<()> {
    owners
        .try_reserve(paint.input_annotations.len())
        .map_err(|_| paint_error())?;
    owners.extend(
        paint
            .input_annotations
            .iter()
            .map(|annotation| annotation.recipe.occurrence),
    );
    for row in &paint.rows {
        let occurrences = row.policies.annotation_occurrences()?;
        owners
            .try_reserve(occurrences.len())
            .map_err(|_| paint_error())?;
        owners.extend(occurrences);
    }
    for anchor in &paint.anchors {
        match anchor {
            WordAnchorPaint::Image => {}
            WordAnchorPaint::Group { policies } => {
                let occurrences = policies.annotation_occurrences()?;
                owners
                    .try_reserve(occurrences.len())
                    .map_err(|_| paint_error())?;
                owners.extend(occurrences);
            }
            WordAnchorPaint::Shape { paragraphs } => {
                for paragraph in paragraphs {
                    collect_paint_annotation_owners(paragraph, owners)?;
                }
            }
        }
    }
    Ok(())
}

fn rescope_row_annotations(
    row: &mut RowSemantics,
    owners: &std::collections::HashSet<WordFieldOccurrence>,
    scope: u64,
) {
    for cell in &mut row.cells {
        for block in &mut cell.blocks {
            match block {
                CellBlockSemantics::Paragraph(paragraph) => {
                    rescope_paint_annotations(Arc::make_mut(&mut paragraph.paint), owners, scope)
                }
                CellBlockSemantics::Table(table) => {
                    for row in &mut table.rows {
                        rescope_row_annotations(row, owners, scope);
                    }
                }
            }
        }
    }
}

fn rescope_paint_annotations(
    paint: &mut WordParagraphPaint,
    owners: &std::collections::HashSet<WordFieldOccurrence>,
    scope: u64,
) {
    for (_, occurrence) in &mut paint.field_occurrences {
        if owners.contains(occurrence) {
            occurrence.paint_scope = scope;
        }
    }
    for annotation in &mut paint.input_annotations {
        if owners.contains(&annotation.recipe.occurrence) {
            Arc::make_mut(&mut annotation.recipe).occurrence.paint_scope = scope;
        }
        annotation.policies.rescope_annotations(owners, scope);
    }
    for row in &mut paint.rows {
        row.policies.rescope_annotations(owners, scope);
    }
    for anchor in &mut paint.anchors {
        match anchor {
            WordAnchorPaint::Image => {}
            WordAnchorPaint::Group { policies } => policies.rescope_annotations(owners, scope),
            WordAnchorPaint::Shape { paragraphs } => {
                for paragraph in paragraphs {
                    rescope_paint_annotations(paragraph, owners, scope);
                }
            }
        }
    }
}

impl PaintPolicies {
    fn rescope_annotations(
        &mut self,
        owners: &std::collections::HashSet<WordFieldOccurrence>,
        scope: u64,
    ) {
        for entry in &mut self.entries {
            if let Some(occurrence) = &mut entry.occurrence
                && owners.contains(occurrence)
            {
                occurrence.paint_scope = scope;
            }
        }
        for annotation in &mut self.annotations {
            if owners.contains(&annotation.recipe.occurrence) {
                Arc::make_mut(&mut annotation.recipe).occurrence.paint_scope = scope;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ParagraphSemantics {
    pub paint: Arc<WordParagraphPaint>,
    pub tb_rl_exact_baseline: Option<(f64, bool)>,
    // Facing group edges are removed only on transient layout clones.
    pub border_group_before: bool,
    pub source_node: Option<SourceNodeId>,
    pub structure_id: Option<StructureId>,
    pub reflow_direction: TextDirection,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CellBlockSemantics {
    Paragraph(ParagraphSemantics),
    Table(TableSemantics),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CellSemantics {
    pub blocks: Vec<CellBlockSemantics>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RowSemantics {
    pub cells: Vec<CellSemantics>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TableSemantics {
    pub rows: Vec<RowSemantics>,
}

#[derive(Debug, Clone)]
pub(crate) enum SharedLayoutBlock {
    Owned {
        semantics: Option<ParagraphSemantics>,
        border_group_before: bool,
        block: Box<LayoutBlock>,
        reflow_direction: TextDirection,
        body_index: Option<BodyKey>,
    },
    Paragraph {
        block: Arc<ParagraphBlock>,
        semantics: ParagraphSemantics,
        body_index: Option<BodyKey>,
    },
    Table {
        block: Arc<TableBlock>,
        semantics: TableSemantics,
        body_index: Option<BodyKey>,
    },
}

/// Which body item a laid-out block belongs to: the direct body index of the
/// item, and, for a paragraph or table of a block content control, its
/// ordinal among the paragraphs and tables the layout lists in that item,
/// from 1 (0 for the direct item itself).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct BodyKey {
    pub index: usize,
    pub inner: u32,
}

impl SharedLayoutBlock {
    pub(crate) fn set_body_index(&mut self, body_index: BodyKey) {
        match self {
            Self::Owned {
                body_index: owner, ..
            }
            | Self::Paragraph {
                body_index: owner, ..
            }
            | Self::Table {
                body_index: owner, ..
            } => *owner = Some(body_index),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ParagraphView<'a> {
    pub line_start: usize,
    pub paint: Option<&'a WordParagraphPaint>,
    pub baseline_policy: Option<(f64, bool, &'a oxoffice_layout::FontManager)>,
    pub line_gaps: &'a [f64],
    pub border_group_before: bool,
    pub block: &'a ParagraphBlock,
    pub semantics: Option<&'a ParagraphSemantics>,
    pub reflow_direction: TextDirection,
    pub reflow_allowed: bool,
}

impl Deref for ParagraphView<'_> {
    type Target = ParagraphBlock;

    fn deref(&self) -> &Self::Target {
        self.block
    }
}

impl ParagraphView<'_> {
    pub fn content_height(self) -> f64 {
        self.block.content_height() + self.line_gaps.iter().sum::<f64>()
    }

    pub fn source_node(self) -> Option<Option<SourceNodeId>> {
        self.semantics.map(|semantics| semantics.source_node)
    }

    pub fn structure_id(self) -> Option<StructureId> {
        self.semantics
            .map_or(self.block.structure_id, |semantics| semantics.structure_id)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TableView<'a> {
    pub block: &'a TableBlock,
    pub semantics: Option<&'a TableSemantics>,
}

impl Deref for TableView<'_> {
    type Target = TableBlock;

    fn deref(&self) -> &Self::Target {
        self.block
    }
}

pub(crate) trait LayoutBlockLike {
    fn paragraph(&self) -> Option<ParagraphView<'_>>;
    fn table(&self) -> Option<TableView<'_>>;

    fn body_index(&self) -> Option<BodyKey> {
        None
    }

    fn paint_owner_valid(&self) -> bool {
        true
    }

    fn content_height(&self) -> f64 {
        self.paragraph().map_or_else(
            || self.table().unwrap().content_height(),
            |p| p.content_height(),
        )
    }

    fn space_before(&self) -> f64 {
        self.paragraph()
            .map_or(0.0, |paragraph| paragraph.space_before)
    }

    fn space_after(&self) -> f64 {
        self.paragraph()
            .map_or(0.0, |paragraph| paragraph.space_after)
    }

    fn page_break_before(&self) -> bool {
        self.paragraph()
            .is_some_and(|paragraph| paragraph.page_break_before)
    }
}

impl LayoutBlockLike for LayoutBlock {
    fn paragraph(&self) -> Option<ParagraphView<'_>> {
        match self {
            Self::Paragraph(block) => Some(ParagraphView {
                line_start: 0,
                paint: None,
                baseline_policy: None,
                line_gaps: &[],
                border_group_before: false,
                block,
                semantics: None,
                reflow_direction: TextDirection::Auto,
                reflow_allowed: true,
            }),
            Self::Table(_) => None,
        }
    }

    fn table(&self) -> Option<TableView<'_>> {
        match self {
            Self::Paragraph(_) => None,
            Self::Table(block) => Some(TableView {
                block,
                semantics: None,
            }),
        }
    }
}

impl LayoutBlockLike for SharedLayoutBlock {
    fn paint_owner_valid(&self) -> bool {
        match self {
            Self::Owned {
                block, semantics, ..
            } => block.paragraph().is_some() == semantics.is_some(),
            Self::Paragraph { .. } | Self::Table { .. } => true,
        }
    }

    fn paragraph(&self) -> Option<ParagraphView<'_>> {
        match self {
            Self::Owned {
                block,
                border_group_before,
                reflow_direction,
                semantics,
                ..
            } => block.paragraph().map(|mut paragraph| {
                paragraph.semantics = semantics.as_ref();
                paragraph.reflow_direction = *reflow_direction;
                paragraph.border_group_before = *border_group_before;
                paragraph
            }),
            Self::Paragraph {
                block, semantics, ..
            } => Some(ParagraphView {
                line_start: 0,
                paint: None,
                baseline_policy: None,
                line_gaps: &[],
                border_group_before: semantics.border_group_before,
                block,
                semantics: Some(semantics),
                reflow_direction: semantics.reflow_direction,
                reflow_allowed: true,
            }),
            Self::Table { .. } => None,
        }
    }

    fn table(&self) -> Option<TableView<'_>> {
        match self {
            Self::Owned { block, .. } => block.table(),
            Self::Paragraph { .. } => None,
            Self::Table {
                block, semantics, ..
            } => Some(TableView {
                block,
                semantics: Some(semantics),
            }),
        }
    }

    fn body_index(&self) -> Option<BodyKey> {
        match self {
            Self::Owned { body_index, .. }
            | Self::Paragraph { body_index, .. }
            | Self::Table { body_index, .. } => *body_index,
        }
    }
}

impl LayoutBlock {
    /// Total height including spacing.
    pub fn total_height(&self) -> f64 {
        match self {
            LayoutBlock::Paragraph(p) => p.total_height(),
            LayoutBlock::Table(t) => t.total_height(),
        }
    }

    /// Content height without spacing.
    pub fn content_height(&self) -> f64 {
        match self {
            LayoutBlock::Paragraph(p) => p.content_height(),
            LayoutBlock::Table(t) => t.content_height(),
        }
    }

    pub fn space_before(&self) -> f64 {
        match self {
            LayoutBlock::Paragraph(p) => p.space_before,
            LayoutBlock::Table(_) => 0.0,
        }
    }

    pub fn space_after(&self) -> f64 {
        match self {
            LayoutBlock::Paragraph(p) => p.space_after,
            LayoutBlock::Table(_) => 0.0,
        }
    }

    pub fn keep_next(&self) -> bool {
        match self {
            LayoutBlock::Paragraph(p) => p.keep_next,
            LayoutBlock::Table(_) => false,
        }
    }

    pub fn keep_lines(&self) -> bool {
        match self {
            LayoutBlock::Paragraph(p) => p.keep_lines,
            LayoutBlock::Table(_) => false,
        }
    }

    pub fn page_break_before(&self) -> bool {
        match self {
            LayoutBlock::Paragraph(p) => p.page_break_before,
            LayoutBlock::Table(_) => false,
        }
    }

    pub fn widow_control(&self) -> bool {
        match self {
            LayoutBlock::Paragraph(p) => p.widow_control,
            LayoutBlock::Table(_) => false,
        }
    }
}

/// What a paragraph needs in order to be broken into lines again.
///
/// Whether a floating drawing overlaps a line is only known once the paragraph
/// has a position on a page, which is after layout and during pagination. The
/// inputs to line breaking therefore have to survive that far.
///
/// `InlineItem::Text` holds the same shaped glyphs `LayoutLine` already holds,
/// so this roughly doubles a paragraph's text memory. It is carried only when
/// the document contains a drawing that wraps, which nearly none do.
#[derive(Debug, Clone)]
pub struct ParagraphReflow {
    pub items: Vec<InlineItem>,
    pub params: LineBreakParams,
    /// The section grid pitch this paragraph's line advance snaps to.
    ///
    /// `LineBreakParams` has no grid, so a re-break around a float would
    /// leave the grid without this. It is `None` for every paragraph off the
    /// grid, including one on an exact `w:lineRule`, so an ungridded reflow
    /// takes the arithmetic it always took.
    pub grid_line_pitch_pt: Option<f64>,
    /// Word's measure of the paragraph mark, which a re-broken line holding
    /// only inline objects takes its proportional spacing from.
    pub paragraph_mark: Option<FontMetrics>,
}

/// A laid-out paragraph with its lines and spacing.
#[derive(Debug, Clone)]
pub struct ParagraphBlock {
    /// Laid-out lines.
    pub lines: Vec<LayoutLine>,
    /// The colour of the change bar the tracked projection draws beside the
    /// paragraph, `None` when it shows no revision.
    pub change_bar: Option<Color>,
    /// Floating drawings anchored to this paragraph.
    ///
    /// These travel with the paragraph so the paginator can resolve a
    /// paragraph-relative or line-relative offset once it knows where the
    /// paragraph actually landed.
    pub anchored: Vec<AnchoredDrawing>,
    /// Space before the paragraph in points.
    pub space_before: f64,
    /// Space after the paragraph in points.
    pub space_after: f64,
    /// Paragraph borders.
    pub borders: Option<CT_PBdr>,
    /// Background shading color.
    pub shading: Option<Color>,
    /// Left indent in points.
    pub indent_left: f64,
    /// Right indent in points.
    pub indent_right: f64,
    /// Paragraph justification.
    pub jc: Option<Align>,
    /// A right-to-left (`w:bidi`) paragraph, whose justified last line ends
    /// on the right.
    pub right_to_left: bool,
    /// Keep with next paragraph.
    pub keep_next: bool,
    /// Keep all lines together on one page.
    pub keep_lines: bool,
    /// Force page break before this paragraph.
    pub page_break_before: bool,
    /// Widow/orphan control.
    pub widow_control: bool,
    /// Heading level (1-9) if this is a heading paragraph, for outline generation.
    pub heading_level: Option<u32>,
    /// Heading text for outline generation.
    pub heading_text: Option<String>,
    /// Names of the bookmarks that start in this paragraph without a marker
    /// of their own: internal links to them land at its top.
    pub bookmarks: Vec<String>,
    /// The bookmarks that start in this paragraph at a page target marker,
    /// by the marker's target id: internal links to them land on the line,
    /// and at the place, where the marker is drawn.
    pub bookmark_targets: Vec<(usize, String)>,
    /// Numbering instance and zero-based nesting level for semantic lists.
    pub list: Option<(u32, u8)>,
    /// Logical paragraph node allocated before pagination.
    pub structure_id: Option<StructureId>,
    /// Inputs for re-breaking this paragraph around a floating drawing.
    ///
    /// `None` unless the document holds a drawing that wraps.
    pub reflow: Option<Box<ParagraphReflow>>,
    /// Vertical space kept clear above the first line, for a drawing this
    /// paragraph must clear rather than flow beside.
    pub content_offset_top: f64,
    /// Whether a following section break absorbs this paragraph's end: its
    /// last page break is dropped and what follows it takes no room, again
    /// after any re-break around a floating drawing.
    pub absorbed_by_section_break: bool,
    /// Whether `w:contextualSpacing` is on for this paragraph: its space
    /// before and after are dropped against a neighbour of the same style.
    pub contextual_spacing: bool,
    /// The paragraph's style, which `contextual_spacing` compares.
    pub spacing_style: Option<std::sync::Arc<str>>,
    /// Whether the space before is Word's HTML auto spacing, which a story's
    /// first paragraph does not keep.
    pub auto_space_before: bool,
    /// Whether the space after is Word's HTML auto spacing, which a story's
    /// last paragraph does not keep.
    pub auto_space_after: bool,
}

/// What the paragraph above a place in a story leaves there: its space
/// after and what contextual spacing needs to know about it.
#[derive(Debug, Clone)]
pub struct SpacingEdge {
    /// The paragraph's space after in points.
    pub space_after: f64,
    contextual: bool,
    style: Option<std::sync::Arc<str>>,
}

impl SpacingEdge {
    /// The vertical gap between the paragraph above and `next`: the larger
    /// of the two facing spaces, or their sum when the document asks for it
    /// (`additive`, `w:doNotUseHTMLParagraphAutoSpacing`).
    ///
    /// Contextual spacing (ECMA-376 `w:contextualSpacing`) drops the space of
    /// the paragraph that asks for it on the side facing a neighbour of the
    /// same style; the neighbour's own space on that side stays unless it
    /// asks as well.
    pub fn gap_above(&self, next: &ParagraphBlock, additive: bool) -> f64 {
        let same_style = self.style == next.spacing_style;
        let after = if self.contextual && same_style {
            0.0
        } else {
            self.space_after
        };
        let before = if next.contextual_spacing && same_style {
            0.0
        } else {
            next.space_before
        };
        if additive {
            after + before
        } else {
            after.max(before)
        }
    }
}

impl ParagraphBlock {
    /// Drop the HTML auto spacing a paragraph keeps against the edge of its
    /// story (a header, a footer, a note, a text box, a table cell): Word
    /// adds none above the first paragraph and none below the last.
    pub fn drop_auto_spacing_at_story_edge(&mut self, first: bool, last: bool) {
        if first && self.auto_space_before {
            self.space_before = 0.0;
        }
        if last && self.auto_space_after {
            self.space_after = 0.0;
        }
    }

    /// The facts about this paragraph its successor's spacing depends on.
    pub fn spacing_edge(&self) -> SpacingEdge {
        SpacingEdge {
            space_after: self.space_after,
            contextual: self.contextual_spacing,
            style: self.spacing_style.clone(),
        }
    }

    /// The gap between this paragraph and `next`, see [`SpacingEdge::gap_above`].
    pub fn gap_above(&self, next: &ParagraphBlock, additive: bool) -> f64 {
        self.spacing_edge().gap_above(next, additive)
    }
}

/// The bands of a compound border style as `(offset, width)` in points, from
/// the side of the lower coordinate (the top or the left) to the other.
///
/// Word draws `thinThick*` with its thick band on the lower side and
/// `thickThin*` with it on the higher side, so the pair of a page frame
/// (`thinThick` on the top and left, `thickThin` on the bottom and right)
/// shows the thick bands outside. The thin band is `u = 0.48 * size` wide, the
/// thick one `2u` and the medium gap `u`: the proportions Word prints for
/// `thinThickMediumGap`, whose three bands measure 2.88, 1.44 and 1.44 pt at
/// 3 pt. The small and the large gap are half and twice that.
pub(crate) fn compound_border_bands(
    style: oxoffice_docx_oxml::shared::ST_Border,
    thickness: f64,
) -> Option<Vec<(f64, f64)>> {
    use oxoffice_docx_oxml::shared::ST_Border as B;
    let unit = 0.48 * thickness;
    // Bands and gaps from the lower side: (is a gap, width in units).
    let pattern: &[(bool, f64)] = match style {
        B::ThinThickSmallGap => &[(false, 2.0), (true, 0.5), (false, 1.0)],
        B::ThinThickMediumGap => &[(false, 2.0), (true, 1.0), (false, 1.0)],
        B::ThinThickLargeGap => &[(false, 2.0), (true, 2.0), (false, 1.0)],
        B::ThickThinSmallGap => &[(false, 1.0), (true, 0.5), (false, 2.0)],
        B::ThickThinMediumGap => &[(false, 1.0), (true, 1.0), (false, 2.0)],
        B::ThickThinLargeGap => &[(false, 1.0), (true, 2.0), (false, 2.0)],
        B::ThinThickThinSmallGap => &[
            (false, 1.0),
            (true, 0.5),
            (false, 2.0),
            (true, 0.5),
            (false, 1.0),
        ],
        B::ThinThickThinMediumGap => &[
            (false, 1.0),
            (true, 1.0),
            (false, 2.0),
            (true, 1.0),
            (false, 1.0),
        ],
        B::ThinThickThinLargeGap => &[
            (false, 1.0),
            (true, 2.0),
            (false, 2.0),
            (true, 2.0),
            (false, 1.0),
        ],
        B::Triple => &[
            (false, 1.0),
            (true, 1.0),
            (false, 1.0),
            (true, 1.0),
            (false, 1.0),
        ],
        _ => return None,
    };
    let mut offset = 0.0;
    let mut bands = Vec::new();
    for (gap, units) in pattern {
        let width = units * unit;
        if !gap {
            bands.push((offset, width));
        }
        offset += width;
    }
    Some(bands)
}

/// The layers of a paragraph or page border edge, `(offset, width)` from its
/// outer side; `outer_low` says the outer side is the lower coordinate (the
/// top and the left of a frame).
pub(crate) fn border_edge_layers(
    edge: Option<&oxoffice_docx_oxml::borders::CT_BorderEdge>,
    outer_low: bool,
) -> Vec<(f64, f64)> {
    let total = paragraph_border_width(edge);
    let Some(edge) = edge.filter(|_| total > 0.0) else {
        return Vec::new();
    };
    let thickness = edge.sz.unwrap_or(4) as f64 / 8.0;
    let mut layers = if let Some(bands) = compound_border_bands(edge.val, thickness) {
        bands
    } else if edge.val == oxoffice_docx_oxml::shared::ST_Border::Double {
        vec![(0.0, thickness), (2.0 * thickness, thickness)]
    } else {
        vec![(0.0, thickness)]
    };
    if !outer_low {
        for layer in &mut layers {
            layer.0 = total - layer.0 - layer.1;
        }
        layers.reverse();
    }
    layers
}

/// Complete painted width of a supported paragraph border edge.
pub(crate) fn paragraph_border_width(
    edge: Option<&oxoffice_docx_oxml::borders::CT_BorderEdge>,
) -> f64 {
    let Some(edge) = edge.filter(|edge| {
        !edge.val.is_none() && !matches!(edge.val, oxoffice_docx_oxml::shared::ST_Border::Art(_))
    }) else {
        return 0.0;
    };
    let width = edge.sz.unwrap_or(4) as f64 / 8.0;
    if edge.val == oxoffice_docx_oxml::shared::ST_Border::Double {
        width * 3.0
    } else if let Some(bands) = compound_border_bands(edge.val, width) {
        bands.last().map_or(width, |(offset, band)| offset + band)
    } else {
        width
    }
}

pub(crate) fn paragraph_border_padding(
    edge: Option<&oxoffice_docx_oxml::borders::CT_BorderEdge>,
) -> f64 {
    let width = paragraph_border_width(edge);
    if width == 0.0 {
        0.0
    } else {
        width + edge.and_then(|edge| edge.space).unwrap_or(0) as f64
    }
}

/// Facing edges of identical adjacent frames belong to the outer group only.
pub(crate) fn paragraph_border_groups(paragraphs: &[Option<&ParagraphBlock>]) -> Vec<(bool, bool)> {
    let joins = |left: Option<&ParagraphBlock>, right: Option<&ParagraphBlock>| {
        matches!((left,right), (Some(left),Some(right)) if !right.page_break_before
            && left.borders.is_some() && left.borders == right.borders
            && left.borders.as_ref().is_some_and(|borders| borders.between.is_none())
            && left.indent_left == right.indent_left && left.indent_right == right.indent_right)
    };
    (0..paragraphs.len())
        .map(|index| {
            (
                index > 0 && joins(paragraphs[index - 1], paragraphs[index]),
                index + 1 < paragraphs.len() && joins(paragraphs[index], paragraphs[index + 1]),
            )
        })
        .collect()
}

pub(crate) fn collapse_shared_border_groups(blocks: &mut [SharedLayoutBlock]) {
    if !blocks.iter().any(|block| {
        block
            .paragraph()
            .is_some_and(|paragraph| paragraph.borders.is_some())
    }) {
        return;
    }
    let paragraphs = blocks
        .iter()
        .map(|block| block.paragraph().map(|paragraph| paragraph.block))
        .collect::<Vec<_>>();
    let groups = paragraph_border_groups(&paragraphs);
    for (block, (top, bottom)) in blocks.iter_mut().zip(groups) {
        if !top && !bottom {
            continue;
        }
        match block {
            SharedLayoutBlock::Paragraph {
                block, semantics, ..
            } => {
                semantics.border_group_before = top;
                Arc::make_mut(block).remove_group_border_edges(top, bottom)
            }
            SharedLayoutBlock::Owned {
                block,
                border_group_before,
                ..
            } => {
                *border_group_before = top;
                if let LayoutBlock::Paragraph(paragraph) = block.as_mut() {
                    paragraph.remove_group_border_edges(top, bottom);
                }
            }
            SharedLayoutBlock::Table { .. } => {}
        }
    }
}

impl ParagraphBlock {
    /// Price frame bands into the existing line stream, so every height
    /// consumer, including note flattening and cell splitting, sees them.
    pub(crate) fn add_border_padding(&mut self) {
        let Some(borders) = &self.borders else {
            return;
        };
        let top = paragraph_border_padding(borders.top.as_ref());
        let bottom = paragraph_border_padding(borders.bottom.as_ref());
        if let Some(first) = self.lines.first_mut() {
            first.height += top;
            first.ascent += top;
        }
        if let Some(last) = self.lines.last_mut() {
            last.height += bottom;
        }
    }

    pub(crate) fn remove_group_border_edges(&mut self, top: bool, bottom: bool) {
        if !top && !bottom {
            return;
        }
        let Some(borders) = &mut self.borders else {
            return;
        };
        if top {
            let padding = paragraph_border_padding(borders.top.as_ref());
            if let Some(first) = self.lines.first_mut() {
                first.height -= padding;
                first.ascent -= padding;
            }
            borders.top = None;
        }
        if bottom {
            let padding = paragraph_border_padding(borders.bottom.as_ref());
            if let Some(last) = self.lines.last_mut() {
                last.height -= padding;
            }
            borders.bottom = None;
        }
    }

    /// Total height of the paragraph lines (not including before/after spacing).
    pub fn content_height(&self) -> f64 {
        self.content_offset_top + self.lines.iter().map(|l| l.height).sum::<f64>()
    }

    /// Total height including spacing.
    pub fn total_height(&self) -> f64 {
        self.space_before + self.content_height() + self.space_after
    }

    /// Number of lines.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
}

/// Build a ParagraphBlock from resolved properties and layout lines.
pub fn build_paragraph_block(
    lines: Vec<LayoutLine>,
    space_before: f64,
    space_after: f64,
    borders: Option<CT_PBdr>,
    shading: Option<Color>,
    indent_left: f64,
    indent_right: f64,
    jc: Option<Align>,
    keep_next: bool,
    keep_lines: bool,
    page_break_before: bool,
    widow_control: bool,
) -> ParagraphBlock {
    let mut block = ParagraphBlock {
        lines,
        change_bar: None,
        anchored: Vec::new(),
        space_before,
        space_after,
        borders,
        shading,
        indent_left,
        indent_right,
        jc,
        right_to_left: false,
        keep_next,
        keep_lines,
        page_break_before,
        widow_control,
        heading_level: None,
        heading_text: None,
        bookmarks: Vec::new(),
        bookmark_targets: Vec::new(),
        list: None,
        structure_id: None,
        reflow: None,
        content_offset_top: 0.0,
        absorbed_by_section_break: false,
        contextual_spacing: false,
        spacing_style: None,
        auto_space_before: false,
        auto_space_after: false,
    };
    block.add_border_padding();
    block
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxoffice_layout::{Color, FieldKind, FontId, GlyphRun, Point};

    /// A text; a field when `field`.
    fn text(label: &str, field: bool) -> PositionedElement {
        PositionedElement::Text(GlyphRun {
            origin: Point { x: 0.0, y: 0.0 },
            font_id: FontId(0),
            font_size: 10.0,
            glyph_ids: Vec::new(),
            advances: Vec::new(),
            text: label.to_owned(),
            source: None,
            color: Color::BLACK,
            bold: false,
            italic: false,
            field_kind: field.then_some(FieldKind::Page),
            field_source: None,
            note: None,
            note_reference_source: None,
            tab_aligned: None,
        })
    }

    fn marked(children: Vec<PositionedElement>) -> PositionedElement {
        PositionedElement::MarkedContent {
            structure: None,
            children,
        }
    }

    /// Fields are written `f<label>`, other texts `p<label>`, a group `[..]`.
    fn forest(spec: &str) -> Vec<PositionedElement> {
        fn parse(words: &mut std::str::SplitWhitespace<'_>) -> Vec<PositionedElement> {
            let mut out = Vec::new();
            while let Some(word) = words.next() {
                match word {
                    "[" => out.push(marked(parse(words))),
                    "]" => break,
                    _ => out.push(text(&word[1..], word.starts_with('f'))),
                }
            }
            out
        }
        parse(&mut spec.split_whitespace())
    }

    fn painted(spec: &str) -> PaintedElements {
        fn collect(
            elements: &[PositionedElement],
            path: &mut Vec<usize>,
            out: &mut Vec<PaintEntry>,
        ) {
            for (index, element) in elements.iter().enumerate() {
                path.push(index);
                if paint_field(element) {
                    out.push(PaintEntry {
                        path: path.clone(),
                        policy: None,
                        occurrence: None,
                    });
                }
                if let Some(children) = paint_children(element) {
                    collect(children, path, out);
                }
                path.pop();
            }
        }
        let elements = forest(spec);
        let mut entries = Vec::new();
        collect(&elements, &mut Vec::new(), &mut entries);
        PaintedElements::from_parts(
            elements,
            PaintPolicies {
                entries,
                annotations: Vec::new(),
            },
        )
        .unwrap()
    }

    /// The forest written as `forest` reads it.
    fn spec(elements: &[PositionedElement]) -> String {
        elements
            .iter()
            .map(|element| match element {
                PositionedElement::Text(run) => {
                    format!(
                        "{}{}",
                        if run.field_kind.is_some() { 'f' } else { 'p' },
                        run.text
                    )
                }
                other => {
                    format!("[ {} ]", spec(paint_children(other).unwrap())).replace("[  ]", "[ ]")
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn a_splice_moves_the_records_of_the_later_children_and_keeps_the_forest_whole() {
        let base = "f0 p1 [ f2 p3 f4 ] f5 [ f6 ] f7";
        let cases = [
            // (parent, range, replacement, forest, removed)
            (
                vec![],
                0..1,
                "fa fb",
                "fa fb p1 [ f2 p3 f4 ] f5 [ f6 ] f7",
                "f0",
            ),
            (vec![], 0..0, "pa", "pa f0 p1 [ f2 p3 f4 ] f5 [ f6 ] f7", ""),
            (
                vec![],
                6..6,
                "fa pb",
                "f0 p1 [ f2 p3 f4 ] f5 [ f6 ] f7 fa pb",
                "",
            ),
            (vec![], 5..6, "", "f0 p1 [ f2 p3 f4 ] f5 [ f6 ]", "f7"),
            (vec![], 0..2, "", "[ f2 p3 f4 ] f5 [ f6 ] f7", "f0 p1"),
            (
                vec![],
                2..3,
                "fa fb fc",
                "f0 p1 fa fb fc f5 [ f6 ] f7",
                "[ f2 p3 f4 ]",
            ),
            // Inside a group.
            (
                vec![2],
                1..2,
                "fa fb fc",
                "f0 p1 [ f2 fa fb fc f4 ] f5 [ f6 ] f7",
                "p3",
            ),
            (vec![2], 0..3, "", "f0 p1 [ ] f5 [ f6 ] f7", "f2 p3 f4"),
            (
                vec![2],
                3..3,
                "fa",
                "f0 p1 [ f2 p3 f4 fa ] f5 [ f6 ] f7",
                "",
            ),
            // Several in one parent, and a group after the one that changes.
            (
                vec![2],
                0..1,
                "fa fb",
                "f0 p1 [ fa fb p3 f4 ] f5 [ f6 ] f7",
                "f2",
            ),
            (
                vec![4],
                0..1,
                "fa fb",
                "f0 p1 [ f2 p3 f4 ] f5 [ fa fb ] f7",
                "f6",
            ),
        ];
        for (parent, range, replacement, expected, removed) in cases {
            let mut forest = painted(base);
            let mut with = painted(replacement);
            let label = format!("{parent:?} {range:?} {replacement:?}");
            let out = forest.splice_at(&parent, range, &mut with).unwrap();
            assert_eq!(spec(&forest.elements), expected, "{label}");
            assert_eq!(spec(&out.elements), removed, "{label}");
            assert!(
                forest.policies.validate(&forest.elements).is_ok(),
                "{label}"
            );
            assert!(out.policies.validate(&out.elements).is_ok(), "{label}");
            assert_eq!(
                forest.policies.field_count(),
                expected.matches('f').count(),
                "{label}"
            );
        }
    }

    #[test]
    fn a_splice_that_cannot_be_made_leaves_the_forest_as_it_was() {
        let base = "f0 p1 [ f2 p3 ] f4";
        for (parent, start, end) in [
            (vec![], 3, 9),
            (vec![2], 3, 2),
            (vec![1], 0, 0),
            (vec![7], 0, 0),
        ] {
            let range = start..end;
            let mut forest = painted(base);
            let mut with = painted("fa");
            assert!(forest.splice_at(&parent, range.clone(), &mut with).is_err());
            assert_eq!(
                spec(&forest.elements),
                "f0 p1 [ f2 p3 ] f4",
                "{parent:?} {range:?}"
            );
            assert!(forest.policies.validate(&forest.elements).is_ok());
        }
    }
}
