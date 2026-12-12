//! Word content controls and legacy form fields as fillable form fields.
//!
//! The engine marks what it draws for a control with a [`FormMark`]: the
//! paragraph's source node and the control's position among the paragraph's
//! inline controls, [`BLOCK_FIELD`] for the block control around the
//! paragraph, or [`legacy_mark`] for a legacy form field. After pagination,
//! [`number_form_fields`] turns marks into [`FormFieldId`]s, in document
//! order, and builds the fields from the model.

use std::collections::HashMap;

use oxoffice_docx_oxml::content_control::{SdtContent, SdtFormPayload};
use oxoffice_docx_oxml::document::BodyContent;
use oxoffice_docx_oxml::header_footer::HdrFtrType;
use oxoffice_docx_oxml::table::{CT_Tbl, CellContent};
use oxoffice_docx_oxml::text::{
    CT_P, CT_R, Field, LegacyFormFieldValue, RunContent, SpecialCharacter,
};
use oxoffice_docx_oxml::{CT_Body, CT_Sdt};
use oxoffice_layout::{ChoiceOption, FieldAlignment, FormField, FormFieldKind};

/// The mark field value of the block control around a paragraph.
pub(crate) const BLOCK_FIELD: u32 = u32::MAX;

/// Mark field values from this bit up name a legacy form field: the bit plus
/// the field's index among the paragraph's fields.
const LEGACY_FIELD: u32 = 1 << 31;

/// The mark field value of the legacy form field at this index among the
/// paragraph's fields, in source order.
pub(crate) fn legacy_mark(index: u32) -> u32 {
    LEGACY_FIELD | index.min(BLOCK_FIELD - LEGACY_FIELD - 1)
}

/// Whether a field is a legacy form field that can be a field on its own:
/// `FORMTEXT`, `FORMCHECKBOX` or `FORMDROPDOWN` whose value reads.
pub(crate) fn is_mapped_legacy(field: &Field) -> bool {
    field.legacy_form.is_some() && field.legacy_form_value().is_ok()
}

/// Whether a run holds a legacy form field that maps.
fn run_holds_legacy(run: &CT_R) -> bool {
    run.content
        .iter()
        .any(|content| matches!(content, RunContent::Field(field) if is_mapped_legacy(field)))
}

/// Whether a tag marks a signature: `signature`, or `signature:` and a name,
/// ASCII case ignored.
pub(crate) fn is_signature_tag(tag: Option<&str>) -> bool {
    tag.is_some_and(|tag| {
        tag.eq_ignore_ascii_case("signature")
            || tag
                .get(..10)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("signature:"))
    })
}

/// Whether a control's kind can be a field on its own: text, list, date,
/// check box, or a signature-tagged text or picture control.
fn mappable_kind(control: &CT_Sdt) -> bool {
    let Some(properties) = control.properties.as_ref() else {
        return true;
    };
    match properties.form_facts().map(|facts| facts.payload) {
        Ok(
            SdtFormPayload::PlainText { .. }
            | SdtFormPayload::RichText
            | SdtFormPayload::CheckBox { .. }
            | SdtFormPayload::DropDownList { .. }
            | SdtFormPayload::ComboBox { .. }
            | SdtFormPayload::Date { .. },
        ) => true,
        Ok(SdtFormPayload::Picture) => is_signature_tag(properties.tag.as_deref()),
        // Containers, and kinds this crate does not know yet, stay static.
        _ => false,
    }
}

/// Why a control of a field's kind stays static because its properties do
/// not decode: a field from half-read facts could be wrong.
fn facts_fault(control: &CT_Sdt) -> Option<String> {
    use oxoffice_docx_oxml::content_control::SdtType;
    let properties = control.properties.as_ref()?;
    let field_kind = match properties.control_type {
        None
        | Some(
            SdtType::RichText
            | SdtType::PlainText
            | SdtType::CheckBox
            | SdtType::ComboBox
            | SdtType::DropDownList
            | SdtType::Date,
        ) => true,
        Some(SdtType::Picture) => is_signature_tag(properties.tag.as_deref()),
        Some(_) => false,
    };
    let error = properties.form_facts().err()?;
    field_kind.then(|| {
        let name = properties
            .tag
            .clone()
            .or_else(|| properties.alias.clone())
            .unwrap_or_else(|| "untitled".to_owned());
        format!("form control {name:?} stays static: its properties do not decode ({error})")
    })
}

/// A control that holds other mappable controls, or legacy form fields, is a
/// container.
fn holds_mappable(control: &CT_Sdt) -> bool {
    fn revision_holds(revision: &oxoffice_docx_oxml::revision::CT_Revision) -> bool {
        !deletes(revision) && revision.content_paragraph().is_some_and(paragraph_holds)
    }
    fn paragraph_holds(paragraph: &CT_P) -> bool {
        paragraph
            .content_controls
            .iter()
            .any(|(_, _, _, nested)| mappable_kind(nested) || holds_mappable(nested))
            || paragraph
                .revisions
                .iter()
                .any(|(_, _, revision)| revision_holds(revision))
            || crate::engine::accepted_runs(paragraph)
                .into_iter()
                .any(|(run, _)| run_holds_legacy(run))
    }
    fn table_holds(table: &CT_Tbl) -> bool {
        !table.content_controls.is_empty()
            || table.rows.iter().any(|row| {
                !row.content_controls.is_empty()
                    || row.cells.iter().any(|cell| {
                        cell.content.iter().any(|content| match content {
                            CellContent::Paragraph(paragraph) => paragraph_holds(paragraph),
                            _ => true,
                        })
                    })
            })
    }
    control.content.iter().any(|content| match content {
        SdtContent::ContentControl(nested) => mappable_kind(nested) || holds_mappable(nested),
        SdtContent::Paragraph(paragraph) => paragraph_holds(paragraph),
        SdtContent::Table(table) => table_holds(table),
        SdtContent::Row(_) | SdtContent::Cell(_) => true,
        SdtContent::Run(run) => run_holds_legacy(run),
        SdtContent::RawXml(_) => false,
    }) || control
        .revisions()
        .iter()
        .any(|(_, revision)| revision_holds(revision))
}

/// Whether a control holds paragraphs only, around unmapped wrappers and
/// raw markers such as a block-level bookmark, which draw nothing.
fn paragraphs_only(control: &CT_Sdt) -> bool {
    control.content.iter().all(|content| match content {
        SdtContent::Paragraph(_) | SdtContent::RawXml(_) => true,
        SdtContent::ContentControl(nested) => !mappable_kind(nested) && paragraphs_only(nested),
        _ => false,
    })
}

/// Whether a block control is a field: a mappable kind, paragraphs only, no
/// mappable control inside.
pub(crate) fn block_is_field(control: &CT_Sdt) -> bool {
    mappable_kind(control) && !holds_mappable(control) && paragraphs_only(control)
}

/// Whether a control holds a floating picture, which is not a line item:
/// such a control stays static.
fn holds_floating_picture(control: &CT_Sdt) -> bool {
    fn floats(run: &CT_R) -> bool {
        run.content.iter().any(
            |content| matches!(content, RunContent::Drawing(drawing) if drawing.anchor.is_some()),
        ) || run
            .alt_drawings
            .iter()
            .any(|drawing| drawing.anchor.is_some())
    }
    control.content.iter().any(|content| match content {
        SdtContent::Run(run) => floats(run),
        SdtContent::Paragraph(paragraph) => paragraph.source_runs().into_iter().any(floats),
        SdtContent::ContentControl(nested) => holds_floating_picture(nested),
        _ => false,
    })
}

/// A control's name in a diagnostic: its tag, else its title.
fn control_name(control: &CT_Sdt) -> String {
    control
        .properties
        .as_ref()
        .and_then(|properties| {
            properties
                .tag
                .clone()
                .filter(|tag| !tag.is_empty())
                .or_else(|| properties.alias.clone().filter(|alias| !alias.is_empty()))
        })
        .unwrap_or_else(|| "untitled".to_owned())
}

/// The inline controls of one paragraph, in preorder, with their parents.
pub(crate) struct InlineControls<'a> {
    order: Vec<&'a CT_Sdt>,
    index: HashMap<*const CT_Sdt, u32>,
    parent: HashMap<*const CT_Sdt, &'a CT_Sdt>,
    /// Controls a tracked deletion or move removes from the accepted view.
    deleted: Vec<&'a CT_Sdt>,
}

/// Whether the accepted view drops what a tracked change holds.
fn deletes(revision: &oxoffice_docx_oxml::revision::CT_Revision) -> bool {
    use oxoffice_docx_oxml::revision::RevisionKind;
    matches!(
        revision.kind(),
        RevisionKind::Deletion | RevisionKind::MoveFrom
    )
}

impl<'a> InlineControls<'a> {
    pub(crate) fn new(paragraph: &'a CT_P) -> Self {
        let mut controls = Self {
            order: Vec::new(),
            index: HashMap::new(),
            parent: HashMap::new(),
            deleted: Vec::new(),
        };
        controls.paragraph(paragraph, None);
        controls
    }

    /// A paragraph's controls, those inside its tracked insertions and
    /// moves included, in document order: by run boundary, then by the raw
    /// children before them, as the engine draws them (a tracked change
    /// inside a hyperlink orders by the hyperlink).
    fn paragraph(&mut self, paragraph: &'a CT_P, parent: Option<&'a CT_Sdt>) {
        use crate::engine::RawOrder;
        enum Owner<'a> {
            Control(&'a CT_Sdt),
            Revision(&'a oxoffice_docx_oxml::revision::CT_Revision),
        }
        let mut owners: Vec<((usize, RawOrder, u8), Owner<'a>)> = paragraph
            .content_controls
            .iter()
            .map(|(at, raw, _, control)| ((*at, RawOrder::Raw(*raw), 0), Owner::Control(control)))
            .chain(paragraph.revisions.iter().map(|(at, slot, revision)| {
                (
                    (
                        *at,
                        crate::engine::paragraph_revision_raw_order(paragraph, *at, *slot),
                        1,
                    ),
                    Owner::Revision(revision),
                )
            }))
            .collect();
        owners.sort_by_key(|(at, _)| *at);
        for (_, owner) in owners {
            match owner {
                Owner::Control(control) => self.visit(control, parent),
                Owner::Revision(revision) => self.revision(revision, parent),
            }
        }
    }

    fn revision(
        &mut self,
        revision: &'a oxoffice_docx_oxml::revision::CT_Revision,
        parent: Option<&'a CT_Sdt>,
    ) {
        let Some(paragraph) = revision.content_paragraph() else {
            return;
        };
        if deletes(revision) {
            let mut dropped = InlineControls::new(paragraph);
            self.deleted.append(&mut dropped.order);
            self.deleted.append(&mut dropped.deleted);
        } else {
            self.paragraph(paragraph, parent);
        }
    }

    fn visit(&mut self, control: &'a CT_Sdt, parent: Option<&'a CT_Sdt>) {
        let position = u32::try_from(self.order.len()).unwrap_or(u32::MAX - 1);
        self.index.insert(std::ptr::from_ref(control), position);
        self.order.push(control);
        if let Some(parent) = parent {
            self.parent.insert(std::ptr::from_ref(control), parent);
        }
        // By content boundary, the tracked changes at a boundary before the
        // content there, as the engine draws them.
        for boundary in 0..=control.content.len() {
            for (_, revision) in control.revisions().iter().filter(|(at, _)| *at == boundary) {
                self.revision(revision, Some(control));
            }
            match control.content.get(boundary) {
                Some(SdtContent::ContentControl(nested)) => self.visit(nested, Some(control)),
                Some(SdtContent::Paragraph(paragraph)) => self.paragraph(paragraph, Some(control)),
                _ => {}
            }
        }
    }

    /// The mark of a run whose innermost control is `innermost`: the nearest
    /// mappable control around it, unless that one is a container.
    pub(crate) fn mark_of(&self, innermost: &CT_Sdt) -> Option<u32> {
        let mut current = innermost;
        loop {
            if mappable_kind(current) {
                return (!holds_mappable(current))
                    .then(|| self.index.get(&std::ptr::from_ref(current)).copied())
                    .flatten();
            }
            current = self.parent.get(&std::ptr::from_ref(current))?;
        }
    }

    /// The mark of a mapped control that draws no run in the accepted
    /// view: its field needs an anchor to have a place.
    pub(crate) fn empty_field(&self, control: &CT_Sdt) -> Option<u32> {
        let ordinal = self.index.get(&std::ptr::from_ref(control)).copied()?;
        (self.mark_of(control) == Some(ordinal) && draws_no_run(control)).then_some(ordinal)
    }

    /// Whether `control` is `ancestor` or sits inside it.
    fn within(&self, control: &CT_Sdt, ancestor: &CT_Sdt) -> bool {
        let mut current = control;
        loop {
            if std::ptr::eq(current, ancestor) {
                return true;
            }
            match self.parent.get(&std::ptr::from_ref(current)) {
                Some(parent) => current = parent,
                None => return false,
            }
        }
    }
}

/// Whether an inline control draws no run in the accepted view: no run of
/// its own, of a control inside it or of a tracked insertion in it.
fn draws_no_run(control: &CT_Sdt) -> bool {
    // A run that holds only empty text draws nothing, as one emptied by a
    // tool that sets its text to "" or keeps only its formatting.
    let draws = |run: &CT_R| {
        run.content
            .iter()
            .any(|content| !matches!(content, RunContent::Text(text) if text.text.is_empty()))
    };
    control.content.iter().all(|content| match content {
        SdtContent::ContentControl(nested) => draws_no_run(nested),
        SdtContent::Run(run) => !draws(run),
        SdtContent::RawXml(_) => true,
        _ => false,
    }) && control.revisions().iter().all(|(_, revision)| {
        deletes(revision)
            || revision
                .content_paragraph()
                .is_none_or(|paragraph| !paragraph.source_runs().into_iter().any(draws))
    })
}

/// Appends the text a run shows. A line feed inside a text node shows as a
/// space, as Word and the layout draw it; a break is a line break.
fn push_shown_text(run: &CT_R, text: &mut String) {
    for content in &run.content {
        match content {
            RunContent::Text(shown) => text.extend(shown.text.chars().map(|character| {
                if matches!(character, '\n' | '\r') {
                    ' '
                } else {
                    character
                }
            })),
            RunContent::Tab => text.push('\t'),
            RunContent::Break(..)
            | RunContent::SpecialCharacter(SpecialCharacter::CarriageReturn) => text.push('\n'),
            RunContent::Field(field) => {
                if let Some(projected) = field.effective_projected_text() {
                    text.push_str(&projected);
                }
            }
            _ => {}
        }
    }
}

/// The text a paragraph's runs show in the accepted view, the view the page
/// draws, kept to the runs whose innermost control `keep` takes.
fn shown_text<'p>(paragraph: &'p CT_P, mut keep: impl FnMut(Option<&'p CT_Sdt>) -> bool) -> String {
    let mut text = String::new();
    for (run, control) in crate::engine::accepted_runs(paragraph) {
        if keep(control) {
            push_shown_text(run, &mut text);
        }
    }
    text
}

/// What a block control shows: its paragraphs, through unmapped wrappers,
/// joined by line breaks.
fn block_text(control: &CT_Sdt) -> String {
    fn paragraphs(control: &CT_Sdt, out: &mut Vec<String>) {
        for content in &control.content {
            match content {
                SdtContent::Paragraph(paragraph) => out.push(shown_text(paragraph, |_| true)),
                SdtContent::ContentControl(nested) => paragraphs(nested, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    paragraphs(control, &mut out);
    out.join("\n")
}

/// The field a control becomes, its name not yet made unique. `shown` is
/// the text the control shows in the accepted view.
pub(crate) fn control_field(control: &CT_Sdt, shown: String, block: bool) -> Option<FormField> {
    let properties = control.properties.clone().unwrap_or_default();
    let facts = properties.form_facts().ok()?;
    let placeholder = facts.showing_placeholder;
    let value = if placeholder {
        String::new()
    } else {
        shown.clone()
    };
    let signature = is_signature_tag(properties.tag.as_deref());
    let kind = if signature {
        FormFieldKind::Signature
    } else {
        let editable = matches!(facts.payload, SdtFormPayload::ComboBox { .. });
        match facts.payload {
            SdtFormPayload::PlainText { multiline } => FormFieldKind::Text {
                multiline: multiline || value.contains('\n'),
                value,
                max_len: None,
            },
            SdtFormPayload::RichText | SdtFormPayload::Date { .. } => FormFieldKind::Text {
                multiline: block && value.contains('\n'),
                value,
                max_len: None,
            },
            SdtFormPayload::CheckBox { checked, .. } => FormFieldKind::CheckBox { checked },
            SdtFormPayload::DropDownList { items } | SdtFormPayload::ComboBox { items } => {
                let selected = items
                    .iter()
                    .find(|item| item.display == shown)
                    .map(|item| item.value.clone());
                FormFieldKind::Choice {
                    options: items
                        .into_iter()
                        .filter(|item| !item.value.is_empty() || !item.display.is_empty())
                        .map(|item| ChoiceOption {
                            value: item.value,
                            display: item.display,
                        })
                        .collect(),
                    value: if placeholder {
                        None
                    } else {
                        selected.or_else(|| (!shown.is_empty()).then_some(shown.clone()))
                    },
                    editable,
                }
            }
            _ => return None,
        }
    };
    let kind_name = match &kind {
        FormFieldKind::Text { .. } => "text",
        FormFieldKind::CheckBox { .. } => "checkbox",
        FormFieldKind::Choice { .. } => "list",
        FormFieldKind::Signature => "signature",
    };
    let name = properties
        .tag
        .clone()
        .filter(|tag| !tag.is_empty())
        .or_else(|| properties.alias.clone().filter(|alias| !alias.is_empty()))
        .unwrap_or_else(|| kind_name.to_owned());
    let tooltip = properties
        .alias
        .clone()
        .filter(|alias| !alias.is_empty())
        .or_else(|| (placeholder && !shown.is_empty()).then_some(shown));
    Some(FormField {
        name,
        tooltip,
        kind,
        read_only: facts.lock.content_locked(),
        font_size: 0.0,
        color: oxoffice_layout::Color::BLACK,
        alignment: FieldAlignment::Left,
        placeholder,
    })
}

/// The field a legacy form field becomes, its name not yet made unique.
fn legacy_field(field: &Field) -> Option<FormField> {
    use oxoffice_docx_oxml::text::{LegacyFormInfoText, LegacyTextInputType};
    let data = field.legacy_form.as_ref()?;
    let kind = match field.legacy_form_value().ok()?? {
        LegacyFormFieldValue::Text(text) => {
            // Word shows an empty text field as five en spaces.
            let value = if text.chars().all(|character| character == '\u{2002}') {
                String::new()
            } else {
                text
            };
            FormFieldKind::Text {
                multiline: value.contains('\n'),
                value,
                max_len: data
                    .max_length
                    .filter(|length| *length > 0)
                    .and_then(|length| u32::try_from(length).ok()),
            }
        }
        LegacyFormFieldValue::Checked(checked) => FormFieldKind::CheckBox { checked },
        LegacyFormFieldValue::SelectedIndex(index) => FormFieldKind::Choice {
            options: data
                .choices
                .iter()
                .map(|choice| ChoiceOption {
                    value: choice.clone(),
                    display: choice.clone(),
                })
                .collect(),
            value: data.choices.get(index).cloned(),
            editable: false,
        },
    };
    let kind_name = match &kind {
        FormFieldKind::CheckBox { .. } => "checkbox",
        FormFieldKind::Choice { .. } => "list",
        _ => "text",
    };
    let computed = matches!(
        data.text_input_type,
        Some(
            LegacyTextInputType::CurrentDate
                | LegacyTextInputType::CurrentTime
                | LegacyTextInputType::Calculated
        )
    );
    Some(FormField {
        name: data
            .name
            .clone()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| kind_name.to_owned()),
        tooltip: match &data.help_text {
            Some(LegacyFormInfoText::Text(text)) if !text.is_empty() => Some(text.clone()),
            _ => None,
        },
        kind,
        read_only: !data.enabled || computed,
        font_size: 0.0,
        color: oxoffice_layout::Color::BLACK,
        alignment: FieldAlignment::Left,
        placeholder: false,
    })
}

/// The block content control around a body path, if it is a field.
pub(crate) fn enclosing_block_field<'a>(
    body: &'a CT_Body,
    path: &[usize],
    known: &mut HashMap<*const CT_Sdt, bool>,
) -> Option<&'a CT_Sdt> {
    // Whether a control is a block field walks all its content: once per
    // control, not once per paragraph inside it.
    let mut is_field = |control: &CT_Sdt| {
        *known
            .entry(std::ptr::from_ref(control))
            .or_insert_with(|| block_is_field(control))
    };
    let BodyContent::ContentControl(outer) = body.content.get(*path.first()?)? else {
        return None;
    };
    let mut control: &CT_Sdt = outer;
    let mut field = is_field(control).then_some(control);
    for index in &path[1..] {
        match control.content.get(*index) {
            Some(SdtContent::ContentControl(nested)) => {
                control = nested;
                if is_field(control) {
                    field = Some(control);
                }
            }
            _ => break,
        }
    }
    field
}

/// Makes field names unique in document order: `.` becomes `_`, an empty
/// name `field`, and a name already used takes the next free suffix.
pub(crate) fn unique_names(names: &[String]) -> Vec<String> {
    let repaired: Vec<String> = names
        .iter()
        .map(|name| {
            if name.is_empty() {
                "field".to_owned()
            } else {
                name.replace('.', "_")
            }
        })
        .collect();
    let held: std::collections::HashSet<&str> = repaired.iter().map(String::as_str).collect();
    let mut used = std::collections::HashSet::new();
    repaired
        .iter()
        .map(|name| {
            let candidate = if used.contains(name) {
                (2..)
                    .map(|suffix| format!("{name}_{suffix}"))
                    .find(|candidate| {
                        !used.contains(candidate) && !held.contains(candidate.as_str())
                    })
                    .expect("an unbounded suffix range finds a free name")
            } else {
                name.clone()
            };
            used.insert(candidate.clone());
            candidate
        })
        .collect()
}

/// Why a control in a section of stacked upright text stays static: a
/// widget turns its text, it cannot stack its glyphs.
const STACKED_SECTION: &str = "its section's text is stacked upright";

/// Why a block field over sections of different text directions stays
/// static: one widget cannot hold text turned two ways.
const MIXED_SECTIONS: &str = "it spans sections of different text directions";

/// Why a control in a cell of stacked upright text stays static.
const STACKED_CELL: &str = "its cell's text is stacked upright";

/// Why a control in a text box stays static.
const TURNED_TEXT_BOX: &str = "its text box is turned by other than a right angle";

/// Why a control in a floating text box anchored inside another text box
/// stays static: no export draws that box, so there is no place for a field.
const FLOATING_IN_TEXT_BOX: &str =
    "its floating text box sits inside another text box, which the export does not draw";

/// The text direction of each body layout item's section, each item in its
/// own section as layout reads it.
fn item_directions(
    body: &CT_Body,
    items: &[crate::engine::MainStoryLayoutItem<'_>],
) -> Vec<String> {
    let letter;
    let last = match body.sect_pr.as_ref() {
        Some(section) => section,
        None => {
            letter = oxoffice_docx_oxml::CT_SectPr::default_letter();
            &letter
        }
    };
    crate::engine::main_story_item_sections(items, last)
        .into_iter()
        .map(|section| {
            section
                .text_direction
                .clone()
                .unwrap_or_else(|| "lrTb".to_owned())
        })
        .collect()
}

/// Whether a part is a header or a footer.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum HeaderFooterKind {
    Header,
    Footer,
}

/// The sections of the main story in order, as layout ends them, each with
/// whether its pages take even headers and footers.
fn drawn_sections(
    input: &crate::input::LayoutInput,
) -> Vec<(&oxoffice_docx_oxml::CT_SectPr, bool)> {
    let body = &input.document.body;
    let mut sections: Vec<&oxoffice_docx_oxml::CT_SectPr> = crate::engine::body_layout_items(body)
        .into_iter()
        .filter_map(|item| match item {
            crate::engine::MainStoryLayoutItem::Paragraph(paragraph, _) => paragraph
                .properties
                .as_ref()
                .and_then(|properties| properties.sect_pr.as_ref()),
            crate::engine::MainStoryLayoutItem::Table(..) => None,
        })
        .collect();
    sections.extend(body.sect_pr.as_ref());
    sections
        .into_iter()
        .map(|section| {
            // As the paginator picks a page's variant.
            let even = section
                .header_refs
                .iter()
                .any(|reference| reference.hdr_ftr_type == HdrFtrType::Even);
            (section, even)
        })
        .collect()
}

/// What a field comes from.
enum Source<'a> {
    Control(&'a CT_Sdt),
    Legacy,
}

/// One mapped control or legacy form field of the main body, its text
/// boxes or the notes, in document order.
struct Entry<'a> {
    source: Source<'a>,
    field: FormField,
    /// A header or footer field: drawn on every page of its part, one
    /// widget per page.
    repeats: bool,
}

impl Entry<'_> {
    /// How a diagnostic names the entry: a legacy form field is a "form
    /// field" everywhere, a content control a "form control".
    fn kind(&self) -> &'static str {
        match self.source {
            Source::Control(_) => "form control",
            Source::Legacy => "form field",
        }
    }

    /// The symbol a check box draws in its other state.
    fn other_symbol(&self, checked: bool) -> Option<char> {
        match self.source {
            Source::Control(control) => control
                .properties
                .as_ref()
                .and_then(|properties| properties.form_facts().ok())
                .and_then(|facts| match facts.payload {
                    SdtFormPayload::CheckBox {
                        checked_symbol,
                        unchecked_symbol,
                        ..
                    } => Some(if checked {
                        unchecked_symbol.0
                    } else {
                        checked_symbol.0
                    }),
                    _ => None,
                }),
            // As the layout draws a legacy check box: ☒ checked, ☐ not.
            Source::Legacy => Some(if checked { '\u{2610}' } else { '\u{2612}' }),
        }
    }
}

/// An inline field of a paragraph, before document order sorts them.
enum Inline<'a> {
    Control(u32, &'a CT_Sdt),
    Legacy(u32, &'a Field),
    /// A text box the paragraph anchors, with its story.
    TextBox(
        Option<&'a oxoffice_docx_oxml::drawing::CT_Anchor>,
        &'a CT_Body,
        crate::WordStory,
    ),
}

/// The mapped controls and legacy form fields of the main body, then of
/// the notes, in document order, and the (paragraph node, mark) keys that name each one.
struct Inventory<'a> {
    entries: Vec<Entry<'a>>,
    keys: HashMap<oxoffice_layout::FormMark, usize>,
    by_control: HashMap<*const CT_Sdt, usize>,
    /// Controls of a field's kind whose facts do not decode, and legacy form
    /// fields that stay static, said once each.
    faults: Vec<String>,
    faulted: std::collections::HashSet<*const CT_Sdt>,
    /// Every main-story and note paragraph visited, by source node.
    paragraphs: HashMap<oxoffice_layout::SourceNodeId, FormParagraph>,
    /// Controls already said to stay static for their place.
    said: std::collections::HashSet<*const CT_Sdt>,
    /// Whether a block control is a field, by control.
    block_fields: HashMap<*const CT_Sdt, bool>,
    /// Controls that make no field.
    refused: std::collections::HashSet<*const CT_Sdt>,
    /// The notes the main story references, in the order of their first
    /// reference, while the main story is walked.
    notes: Option<Vec<oxoffice_layout::NoteRef>>,
    /// Whether the walk is inside a text box.
    in_text_box: bool,
}

impl<'a> Inventory<'a> {
    fn new(input: &'a crate::input::LayoutInput, sources: &crate::engine::SourceRegistry) -> Self {
        let mut inventory = Self {
            entries: Vec::new(),
            keys: HashMap::new(),
            by_control: HashMap::new(),
            faults: Vec::new(),
            faulted: std::collections::HashSet::new(),
            paragraphs: HashMap::new(),
            said: std::collections::HashSet::new(),
            block_fields: HashMap::new(),
            refused: std::collections::HashSet::new(),
            notes: Some(Vec::new()),
            in_text_box: false,
        };
        let body = &input.document.body;
        let items = crate::engine::body_layout_items(body);
        let directions = item_directions(body, &items);
        let stacked: Vec<bool> = directions
            .iter()
            .map(|direction| crate::table::text_direction_stacks_upright(direction))
            .collect();
        // A block field over sections of different text directions stays
        // static as a whole: one widget cannot hold text turned two ways.
        let mut block_directions: HashMap<*const CT_Sdt, &str> = HashMap::new();
        let mut mixed_blocks: std::collections::HashSet<*const CT_Sdt> =
            std::collections::HashSet::new();
        for (item, direction) in items.iter().zip(&directions) {
            if let crate::engine::MainStoryLayoutItem::Paragraph(_, path) = item
                && let Some(block) = enclosing_block_field(body, path, &mut inventory.block_fields)
            {
                let block = std::ptr::from_ref(block);
                if *block_directions.entry(block).or_insert(direction) != direction.as_str() {
                    mixed_blocks.insert(block);
                }
            }
        }
        for (index, item) in items.into_iter().enumerate() {
            match item {
                crate::engine::MainStoryLayoutItem::Paragraph(paragraph, path) => {
                    let node = if path.len() == 1 {
                        sources.body_id(path[0])
                    } else {
                        sources.id(&crate::WordStory::Document, &path)
                    };
                    let block = enclosing_block_field(body, &path, &mut inventory.block_fields);
                    inventory.note_block_faults(body, &path);
                    let mixed = block
                        .is_some_and(|block| mixed_blocks.contains(&std::ptr::from_ref(block)));
                    let reason = mixed
                        .then_some(MIXED_SECTIONS)
                        .or(stacked[index].then_some(STACKED_SECTION));
                    inventory.paragraph(input, sources, paragraph, node, block, reason);
                }
                crate::engine::MainStoryLayoutItem::Table(table, path) => {
                    let reason = stacked[index].then_some(STACKED_SECTION);
                    inventory.table(
                        input,
                        sources,
                        &crate::WordStory::Document,
                        table,
                        &path,
                        reason,
                    );
                }
            }
        }
        let notes = inventory.notes.take().unwrap_or_default();
        // Headers and footers come next: section by section, header before
        // footer, default, first page, even page. A part several sections
        // share is walked once, so its controls are one field each.
        let mut walked = std::collections::HashSet::new();
        for (section, even) in drawn_sections(input) {
            for (kind, references) in [
                (HeaderFooterKind::Header, &section.header_refs),
                (HeaderFooterKind::Footer, &section.footer_refs),
            ] {
                for variant in [HdrFtrType::Default, HdrFtrType::First, HdrFtrType::Even] {
                    let drawn = match variant {
                        HdrFtrType::Default => true,
                        HdrFtrType::First => section.title_pg.unwrap_or(false),
                        HdrFtrType::Even => even,
                    };
                    for reference in references
                        .iter()
                        .filter(|reference| drawn && reference.hdr_ftr_type == variant)
                    {
                        if walked.insert((kind, reference.rel_id.as_str())) {
                            inventory.header_footer(input, sources, kind, &reference.rel_id);
                        }
                    }
                }
            }
        }
        // The notes come last: footnotes, then endnotes, each in the order
        // of its first reference.
        for stream in [
            oxoffice_layout::NoteStream::Footnote,
            oxoffice_layout::NoteStream::Endnote,
        ] {
            for note in notes.iter().filter(|note| note.stream == stream) {
                inventory.note(input, sources, *note);
            }
        }
        inventory
    }

    /// A note's paragraphs and tables, as note layout walks them.
    fn note(
        &mut self,
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        note: oxoffice_layout::NoteRef,
    ) {
        let (story, stream) = match note.stream {
            oxoffice_layout::NoteStream::Footnote => (
                crate::WordStory::Footnote { id: note.id },
                input.footnotes.as_ref(),
            ),
            oxoffice_layout::NoteStream::Endnote => (
                crate::WordStory::Endnote { id: note.id },
                input.endnotes.as_ref(),
            ),
        };
        if let Some(body) = input.story_bodies.get(&story) {
            for item in crate::engine::body_layout_items(body) {
                match item {
                    crate::engine::MainStoryLayoutItem::Paragraph(paragraph, path) => {
                        let node = sources.id(&story, &path);
                        let block = enclosing_block_field(body, &path, &mut self.block_fields);
                        self.note_block_faults(body, &path);
                        self.paragraph(input, sources, paragraph, node, block, None);
                    }
                    crate::engine::MainStoryLayoutItem::Table(table, path) => {
                        self.table(input, sources, &story, table, &path, None);
                    }
                }
            }
            return;
        }
        let Some(note) = stream.and_then(|stream| {
            stream
                .footnotes
                .iter()
                .find(|candidate| candidate.id == note.id)
        }) else {
            return;
        };
        for (index, paragraph) in note.paragraphs.iter().enumerate() {
            let node = sources.id(&story, &[index]);
            self.paragraph(input, sources, paragraph, node, None, None);
        }
    }

    /// A header or footer part's paragraphs and tables, as header layout
    /// walks them. Its fields repeat on every page that draws the part.
    fn header_footer(
        &mut self,
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        kind: HeaderFooterKind,
        relationship_id: &str,
    ) {
        let (story, part) = match kind {
            HeaderFooterKind::Header => (
                crate::WordStory::Header {
                    relationship_id: relationship_id.to_owned(),
                },
                input.headers.get(relationship_id),
            ),
            HeaderFooterKind::Footer => (
                crate::WordStory::Footer {
                    relationship_id: relationship_id.to_owned(),
                },
                input.footers.get(relationship_id),
            ),
        };
        let Some(part) = part else {
            return;
        };
        let first = self.entries.len();
        if let Some(body) = input.story_bodies.get(&story) {
            for item in crate::engine::body_layout_items(body) {
                match item {
                    crate::engine::MainStoryLayoutItem::Paragraph(paragraph, path) => {
                        let node = sources.id(&story, &path);
                        let block = enclosing_block_field(body, &path, &mut self.block_fields);
                        self.note_block_faults(body, &path);
                        self.paragraph(input, sources, paragraph, node, block, None);
                    }
                    crate::engine::MainStoryLayoutItem::Table(table, path) => {
                        self.table(input, sources, &story, table, &path, None);
                    }
                }
            }
        } else {
            for (index, paragraph) in part.paragraphs.iter().enumerate() {
                let node = sources.id(&story, &[index]);
                self.paragraph(input, sources, paragraph, node, None, None);
            }
        }
        for entry in &mut self.entries[first..] {
            entry.repeats = true;
        }
    }

    fn table(
        &mut self,
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        story: &crate::WordStory,
        table: &'a CT_Tbl,
        path: &[usize],
        reason: Option<&'static str>,
    ) {
        for (row, row_path) in crate::table::layout_table_rows(table, path) {
            for (cell, cell_path) in crate::table::layout_row_cells(row, &row_path) {
                // A rotated cell's widget turns with its text; stacked
                // upright glyphs no widget can draw.
                let stacked = cell
                    .properties
                    .as_ref()
                    .and_then(|properties| properties.text_direction.as_deref())
                    .is_some_and(crate::table::text_direction_stacks_upright);
                let reason = reason.or(stacked.then_some(STACKED_CELL));
                for (index, content) in cell.content.iter().enumerate() {
                    let mut content_path = cell_path.clone();
                    content_path.push(index);
                    match content {
                        CellContent::Paragraph(paragraph) => {
                            let node = sources.id(story, &content_path);
                            self.paragraph(input, sources, paragraph, node, None, reason);
                        }
                        CellContent::ContentControl(control) => {
                            self.cell_control(
                                input,
                                sources,
                                story,
                                control,
                                &content_path,
                                None,
                                reason,
                            );
                        }
                        CellContent::Table(nested) => {
                            self.table(input, sources, story, nested, &content_path, reason);
                        }
                    }
                }
            }
        }
    }

    /// A control at a cell's block level and what it holds, as table layout
    /// walks it: the innermost block control field encloses each paragraph.
    #[allow(clippy::too_many_arguments)]
    fn cell_control(
        &mut self,
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        story: &crate::WordStory,
        control: &'a CT_Sdt,
        path: &[usize],
        outer: Option<&'a CT_Sdt>,
        reason: Option<&'static str>,
    ) {
        self.note_fault(control);
        let block = if block_is_field(control) {
            Some(control)
        } else {
            outer
        };
        for (inner, item) in control.content.iter().enumerate() {
            let mut inner_path = path.to_vec();
            inner_path.push(inner);
            match item {
                SdtContent::Paragraph(paragraph) => {
                    let node = sources.id(story, &inner_path);
                    self.paragraph(input, sources, paragraph, node, block, reason);
                }
                SdtContent::ContentControl(nested) => {
                    self.cell_control(input, sources, story, nested, &inner_path, block, reason);
                }
                SdtContent::Table(table) => {
                    self.table(input, sources, story, table, &inner_path, reason);
                }
                _ => {}
            }
        }
    }

    /// Says once why a control that would be a field stays static.
    fn note_static(&mut self, control: &CT_Sdt, reason: &str) {
        if self.said.insert(std::ptr::from_ref(control)) {
            self.faults.push(format!(
                "form control {:?} stays static: {reason}",
                control_name(control)
            ));
        }
    }

    fn paragraph(
        &mut self,
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        paragraph: &'a CT_P,
        node: Option<oxoffice_layout::SourceNodeId>,
        block: Option<&'a CT_Sdt>,
        reason: Option<&'static str>,
    ) {
        if let Some(notes) = self.notes.as_mut()
            && let Ok(references) =
                crate::engine::paragraph_note_references(paragraph, input.revision_view)
        {
            for reference in references {
                if !notes.contains(&reference) {
                    notes.push(reference);
                }
            }
        }
        let alignment = paragraph_alignment(input, paragraph);
        if let Some(node) = node {
            self.paragraphs.insert(
                node,
                FormParagraph {
                    node,
                    block: block.is_some() && reason.is_none(),
                    main: node,
                },
            );
        }
        if let Some(control) = block {
            if let Some(reason) = reason {
                self.note_static(control, reason);
            } else {
                let index = self.add(control, true, alignment, || block_text(control));
                if let (Some(index), Some(node)) = (index, node) {
                    self.keys.insert(
                        oxoffice_layout::FormMark {
                            node,
                            field: BLOCK_FIELD,
                        },
                        index,
                    );
                }
            }
            // A text box floats out of the block field: its controls are
            // fields of their own, after the block's.
            for (_, item) in Self::anchored_text_boxes(input, sources, paragraph, node) {
                if let Inline::TextBox(anchor, body, story) = item {
                    self.text_box(input, sources, anchor, body, &story, reason);
                }
            }
            return;
        }
        let controls = InlineControls::new(paragraph);
        for control in &controls.order {
            self.note_fault(control);
        }
        for control in &controls.deleted {
            if mappable_kind(control) && !holds_mappable(control) {
                self.note_static(control, "a tracked change deletes it");
            }
        }
        // Document order: by where each field starts among the physical
        // runs, its tracked changes included. A control starts before the
        // run at its offset, so it sorts ahead of a legacy field in that run,
        // and one with no run at all still has its own place.
        let runs = paragraph.source_runs();
        let starts: HashMap<*const CT_Sdt, usize> = paragraph
            .source_control_starts()
            .into_iter()
            .map(|(control, at)| (std::ptr::from_ref(control), at))
            .collect();
        let mut inline = Vec::new();
        let mut last = 0;
        for (ordinal, control) in controls.order.iter().enumerate() {
            let ordinal = u32::try_from(ordinal).unwrap_or(u32::MAX - 1);
            last = starts
                .get(&std::ptr::from_ref(*control))
                .copied()
                .unwrap_or(last);
            if controls.mark_of(control) == Some(ordinal) {
                inline.push((last, Inline::Control(ordinal, control)));
            }
        }
        let fields = crate::engine::source_fields(paragraph);
        let field_index: HashMap<*const Field, u32> = fields
            .iter()
            .map(|field| std::ptr::from_ref(*field))
            .zip(0u32..)
            .collect();
        // A field in a tracked deletion is not drawn: it says so, as a
        // deleted control does, and takes no name.
        let accepted: std::collections::HashSet<*const CT_R> =
            crate::engine::accepted_runs(paragraph)
                .into_iter()
                .map(|(run, _)| std::ptr::from_ref(run))
                .collect();
        let mut top_level = std::collections::HashSet::new();
        for (at, run) in runs.iter().enumerate() {
            let deleted = !accepted.contains(&std::ptr::from_ref(*run));
            for content in &run.content {
                let RunContent::Field(field) = content else {
                    continue;
                };
                top_level.insert(std::ptr::from_ref(&**field));
                if field.legacy_form.is_none() {
                    // Form data that does not read leaves no legacy form.
                    if !deleted && field.validate_legacy_form_owner().is_err() {
                        self.faults.push(format!(
                            "form field {:?} stays static: its form data does not read",
                            legacy_name(field)
                        ));
                    }
                    continue;
                }
                if deleted {
                    self.faults.push(format!(
                        "form field {:?} stays static: a tracked change deletes it",
                        legacy_name(field)
                    ));
                    continue;
                }
                if let Some(index) = field_index.get(&std::ptr::from_ref(field)) {
                    inline.push((at, Inline::Legacy(*index, field)));
                }
            }
        }
        for field in &fields {
            if field.legacy_form.is_some() && !top_level.contains(&std::ptr::from_ref(*field)) {
                self.faults.push(format!(
                    "form field {:?} stays static: it sits inside another field",
                    legacy_name(field)
                ));
            }
        }
        // Text boxes, at their anchoring run: a text box's controls sit in
        // that run in the document.
        inline.extend(Self::anchored_text_boxes(input, sources, paragraph, node));
        inline.sort_by_key(|(at, _)| *at);
        for (_, item) in inline {
            if let Inline::TextBox(anchor, body, story) = item {
                self.text_box(input, sources, anchor, body, &story, reason);
                continue;
            }
            if let Some(reason) = reason {
                match item {
                    Inline::Control(_, control) => self.note_static(control, reason),
                    Inline::Legacy(_, field) => self.faults.push(format!(
                        "form field {:?} stays static: {reason}",
                        legacy_name(field)
                    )),
                    Inline::TextBox(..) => {}
                }
                continue;
            }
            let (index, field) = match item {
                Inline::Control(ordinal, control) => (
                    self.add(control, false, alignment, || {
                        shown_text(paragraph, |run_control| {
                            run_control
                                .is_some_and(|run_control| controls.within(run_control, control))
                        })
                    }),
                    ordinal,
                ),
                Inline::Legacy(index, field) => (
                    legacy_field(field).map(|mut built| {
                        built.alignment = alignment;
                        self.entries.push(Entry {
                            source: Source::Legacy,
                            field: built,
                            repeats: false,
                        });
                        self.entries.len() - 1
                    }),
                    legacy_mark(index),
                ),
                Inline::TextBox(..) => continue,
            };
            if let (Some(index), Some(node)) = (index, node) {
                self.keys
                    .insert(oxoffice_layout::FormMark { node, field }, index);
            }
        }
    }

    /// The text boxes a paragraph anchors, each at the position of its
    /// anchoring run among the paragraph's source runs.
    fn anchored_text_boxes(
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        paragraph: &'a CT_P,
        node: Option<oxoffice_layout::SourceNodeId>,
    ) -> Vec<(usize, Inline<'a>)> {
        let Some(owner) = node else {
            return Vec::new();
        };
        let runs = paragraph.source_runs();
        let mut boxes = Vec::new();
        for (index, anchored) in crate::engine::paragraph_anchors(paragraph, input.revision_view)
            .into_iter()
            .enumerate()
        {
            let (Some(shape), Some(story)) = (anchored.shape, sources.text_box_story(owner, index))
            else {
                continue;
            };
            let Some(body) = shape.text_body.as_ref() else {
                continue;
            };
            let at = runs
                .iter()
                .position(|run| std::ptr::eq(*run, anchored.run))
                .unwrap_or(0);
            boxes.push((
                at,
                Inline::TextBox(Some(anchored.anchor), body, story.clone()),
            ));
        }
        boxes.extend(Self::inline_text_boxes(
            input, sources, paragraph, owner, &runs,
        ));
        boxes
    }

    /// The text boxes a paragraph holds in line with its text, each at the
    /// position of its run among the paragraph's source runs.
    fn inline_text_boxes(
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        paragraph: &'a CT_P,
        owner: oxoffice_layout::SourceNodeId,
        runs: &[&CT_R],
    ) -> Vec<(usize, Inline<'a>)> {
        let mut boxes = Vec::new();
        for inline in crate::engine::paragraph_inline_boxes(paragraph, input.revision_view) {
            let (Some(story), Some(body)) = (
                sources.inline_text_box_story(owner, inline.run_index, inline.drawing_index),
                inline.shape.text_body.as_ref(),
            ) else {
                continue;
            };
            let at = runs
                .iter()
                .position(|candidate| std::ptr::eq(*candidate, inline.run))
                .unwrap_or(0);
            boxes.push((at, Inline::TextBox(None, body, story.clone())));
        }
        boxes
    }

    /// A text box's paragraphs and tables, as text box layout walks them,
    /// numbered where the box is anchored or held in line. A box turned by
    /// other than a right angle, and a floating box anchored inside another
    /// box (which no export draws), stay static, with what they hold.
    #[allow(clippy::too_many_arguments)]
    fn text_box(
        &mut self,
        input: &'a crate::input::LayoutInput,
        sources: &crate::engine::SourceRegistry,
        anchor: Option<&oxoffice_docx_oxml::drawing::CT_Anchor>,
        body: &'a CT_Body,
        story: &crate::WordStory,
        reason: Option<&'static str>,
    ) {
        // A widget turns by a right angle (`/MK /R`), not by any other.
        let turned = anchor
            .and_then(oxoffice_docx_oxml::drawing::CT_Anchor::shape_rotation_degrees)
            .is_some_and(|degrees| {
                let off = degrees.rem_euclid(90.0);
                off > 0.01 && off < 90.0 - 0.01
            });
        let floating_in_box = anchor.is_some() && self.in_text_box;
        let reason = reason
            .or(floating_in_box.then_some(FLOATING_IN_TEXT_BOX))
            .or(turned.then_some(TURNED_TEXT_BOX));
        let outer = std::mem::replace(&mut self.in_text_box, true);
        for item in crate::engine::body_layout_items(body) {
            match item {
                crate::engine::MainStoryLayoutItem::Paragraph(paragraph, path) => {
                    let node = sources.id(story, &path);
                    let block = enclosing_block_field(body, &path, &mut self.block_fields);
                    self.note_block_faults(body, &path);
                    self.paragraph(input, sources, paragraph, node, block, reason);
                }
                crate::engine::MainStoryLayoutItem::Table(table, path) => {
                    self.table(input, sources, story, table, &path, reason);
                }
            }
        }
        self.in_text_box = outer;
    }

    fn note_fault(&mut self, control: &CT_Sdt) {
        if self.faulted.insert(std::ptr::from_ref(control))
            && let Some(fault) = facts_fault(control)
        {
            self.faults.push(fault);
        }
    }

    /// The faults of the block controls a body path goes through.
    fn note_block_faults(&mut self, body: &CT_Body, path: &[usize]) {
        let Some(BodyContent::ContentControl(outer)) =
            path.first().and_then(|index| body.content.get(*index))
        else {
            return;
        };
        let mut control: &CT_Sdt = outer;
        self.note_fault(control);
        for index in &path[1..] {
            match control.content.get(*index) {
                Some(SdtContent::ContentControl(nested)) => {
                    control = nested;
                    self.note_fault(control);
                }
                _ => break,
            }
        }
    }

    fn add(
        &mut self,
        control: &'a CT_Sdt,
        block: bool,
        alignment: FieldAlignment,
        shown: impl FnOnce() -> String,
    ) -> Option<usize> {
        if let Some(index) = self.by_control.get(&std::ptr::from_ref(control)) {
            return Some(*index);
        }
        // Each paragraph of a block control asks again: a refusal is
        // decided once, not once per paragraph.
        if self.refused.contains(&std::ptr::from_ref(control)) {
            return None;
        }
        if holds_floating_picture(control) {
            self.refused.insert(std::ptr::from_ref(control));
            self.note_static(control, "it holds a floating picture");
            return None;
        }
        let Some(mut field) = control_field(control, shown(), block) else {
            self.refused.insert(std::ptr::from_ref(control));
            return None;
        };
        field.alignment = alignment;
        self.entries.push(Entry {
            source: Source::Control(control),
            field,
            repeats: false,
        });
        let index = self.entries.len() - 1;
        self.by_control.insert(std::ptr::from_ref(control), index);
        Some(index)
    }
}

/// A legacy form field's name for a diagnostic.
fn legacy_name(field: &Field) -> String {
    field
        .legacy_form_name()
        .unwrap_or_else(|| "untitled".to_owned())
}

/// A paragraph as the form marks see it: the source node marks name, and
/// whether a block control field encloses it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormParagraph {
    pub node: oxoffice_layout::SourceNodeId,
    pub block: bool,
    /// The node the inventory knows the paragraph by, which the text boxes
    /// it holds are looked up under. It is `node` for a paragraph of a
    /// story, and for a paragraph of a text box when its marks name
    /// the registry's nodes.
    pub main: oxoffice_layout::SourceNodeId,
}

/// Which text box of a paragraph: the `n`-th anchored drawing, as layout
/// anchors them, or the drawing of a run held in line with the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum BoxKey {
    Anchored(usize),
    /// The projected run and its drawing, as the registry names them.
    Inline(usize, usize),
}

/// How a text box's own registry names its paragraphs to the inventory:
/// layout numbers a box's paragraphs and table cells in the box's own
/// registry, one node each in the order the main registry numbers them, and
/// its marks move to the main nodes when the box binds its sources.
#[derive(Clone, Debug)]
pub(crate) struct FormBox {
    /// The main registry's node of each local node, in local order. `None`
    /// when the box's registry already names the main nodes.
    nodes: Option<std::sync::Arc<[oxoffice_layout::SourceNodeId]>>,
    /// Whether the box's marks name the main nodes: a box drawn in line is
    /// not bound afterwards.
    main_marks: bool,
}

impl FormBox {
    /// Each local node of the box and the main registry's node it stands
    /// for, when the box's registry numbers its own.
    pub(crate) fn local_to_main(
        &self,
    ) -> Option<HashMap<oxoffice_layout::SourceNodeId, oxoffice_layout::SourceNodeId>> {
        let nodes = self.nodes.as_ref()?;
        Some(
            nodes
                .iter()
                .enumerate()
                .filter_map(|(index, main)| {
                    let local = u32::try_from(index + 1).ok()?;
                    Some((oxoffice_layout::SourceNodeId::new(local)?, *main))
                })
                .collect(),
        )
    }
}

/// The nodes of a text box's body, by the paragraph that holds it.
type BoxNodes = HashMap<
    (oxoffice_layout::SourceNodeId, BoxKey),
    std::sync::Arc<[oxoffice_layout::SourceNodeId]>,
>;

/// The main-story and note paragraphs of one layout, by source node in the registry
/// the inventory used.
#[doc(hidden)]
#[derive(Clone, Debug, Default)]
pub struct FormParagraphs {
    /// The address of that registry. A table laid out with another, a text
    /// box's own, draws no marks.
    registry: usize,
    nodes: HashMap<oxoffice_layout::SourceNodeId, FormParagraph>,
    boxes: BoxNodes,
}

/// The paragraphs of an input the inventory walks, by source node.
pub(crate) fn form_paragraphs(
    input: &crate::input::LayoutInput,
    sources: &crate::engine::SourceRegistry,
) -> FormParagraphs {
    FormParagraphs {
        registry: std::ptr::from_ref(sources).addr(),
        nodes: Inventory::new(input, sources).paragraphs,
        boxes: sources.form_boxes(),
    }
}

/// The form identity of a body paragraph laid out under this source node.
pub(crate) fn body_form_paragraph(
    input: &crate::input::LayoutInput,
    node: Option<oxoffice_layout::SourceNodeId>,
) -> Option<FormParagraph> {
    if !input.form_fields {
        return None;
    }
    input.form_paragraphs.as_ref()?.nodes.get(&node?).copied()
}

/// How a text box's paragraphs are known to the inventory, when the paragraph
/// holding the box is: its own registry names them through the scope. Marks
/// name the box's own nodes, which move to the main ones when the box binds
/// its sources, or the main nodes at once for a box drawn in line, whose
/// marks are never bound afterwards. `identity` says the box's registry
/// numbers its nodes as the main one does.
pub(crate) fn text_box_scope(
    input: &crate::input::LayoutInput,
    owner: Option<FormParagraph>,
    key: BoxKey,
    inline: bool,
    identity: bool,
) -> Option<FormBox> {
    let owner = owner.filter(|_| input.form_fields)?;
    let nodes = input
        .form_paragraphs
        .as_ref()?
        .boxes
        .get(&(owner.main, key))?;
    Some(FormBox {
        nodes: (!identity).then(|| nodes.clone()),
        main_marks: inline,
    })
}

/// The form identity of a paragraph of a text box, laid out under its local
/// source `node`, when the box's registry has a scope.
pub(crate) fn text_box_form_paragraph(
    input: &crate::input::LayoutInput,
    scope: &FormBox,
    node: Option<oxoffice_layout::SourceNodeId>,
) -> Option<FormParagraph> {
    let local = node?;
    let main = match &scope.nodes {
        Some(nodes) => *nodes.get(usize::try_from(local.get()).ok()?.checked_sub(1)?)?,
        None => local,
    };
    let walked = input.form_paragraphs.as_ref()?.nodes.get(&main)?;
    Some(FormParagraph {
        node: if scope.main_marks { main } else { local },
        block: walked.block,
        main,
    })
}

/// The form identity of a note, header, footer or table cell paragraph:
/// only for the stories the inventory walks (the main story, the notes, the
/// headers and footers) and the registry it used, or for a text box's own
/// registry, since table layout serves text boxes too.
pub(crate) fn story_form_paragraph(
    input: &crate::input::LayoutInput,
    sources: Option<&crate::engine::SourceRegistry>,
    story: &crate::WordStory,
    node: Option<oxoffice_layout::SourceNodeId>,
) -> Option<FormParagraph> {
    let paragraphs = input.form_paragraphs.as_ref()?;
    if !input.form_fields {
        return None;
    }
    if let Some(scope) = sources.and_then(|sources| sources.form_box()) {
        // A table's rows are laid out into blocks that keep no marks to
        // rebind: its marks name the main nodes at once.
        return text_box_form_paragraph(input, scope, node).map(|paragraph| FormParagraph {
            node: paragraph.main,
            ..paragraph
        });
    }
    if !matches!(
        story,
        crate::WordStory::Document
            | crate::WordStory::Footnote { .. }
            | crate::WordStory::Endnote { .. }
            | crate::WordStory::Header { .. }
            | crate::WordStory::Footer { .. }
    ) || sources.map(|sources| std::ptr::from_ref(sources).addr()) != Some(paragraphs.registry)
    {
        return None;
    }
    paragraphs.nodes.get(&node?).copied()
}

/// The paragraph's alignment as a field's: start, centre or end, mirrored in
/// a right-to-left paragraph.
fn paragraph_alignment(input: &crate::input::LayoutInput, paragraph: &CT_P) -> FieldAlignment {
    use oxoffice_docx_oxml::shared::ST_Jc;
    let mut properties = crate::style_resolver::resolve_paragraph_properties(
        paragraph
            .properties
            .as_ref()
            .and_then(|properties| properties.style_id.as_deref()),
        &input.styles,
    );
    if let Some(direct) = &paragraph.properties {
        properties.merge_from(direct);
    }
    // Left and right are start and end in a right-to-left paragraph, as for
    // its text (`convert::paragraph_alignment`).
    let right_to_left = properties.bidi == Some(true);
    match (properties.jc, right_to_left) {
        (Some(ST_Jc::Center), _) => FieldAlignment::Center,
        (Some(ST_Jc::Right | ST_Jc::End), false) => FieldAlignment::Right,
        (Some(ST_Jc::Right | ST_Jc::End), true) => FieldAlignment::Left,
        (_, true) => FieldAlignment::Right,
        (_, false) => FieldAlignment::Left,
    }
}

/// The box an element draws, as the numbering pass tests it against a
/// marker: text by its run of advances on its baseline, lines by their two
/// ends, rectangles and pictures whole.
fn extent(element: &oxoffice_layout::PositionedElement) -> Option<oxoffice_layout::Rect> {
    use oxoffice_layout::{PositionedElement as E, Rect};
    match element {
        E::Text(run) => Some(Rect {
            x: run.origin.x,
            y: run.origin.y,
            width: run.advances.iter().sum(),
            height: 0.0,
        }),
        E::MultilingualText(run) => Some(Rect {
            x: run.origin.x,
            y: run.origin.y,
            width: run.x_advances.iter().sum(),
            height: 0.0,
        }),
        E::Line { start, end, .. } => Some(Rect {
            x: start.x.min(end.x),
            y: start.y.min(end.y),
            width: (end.x - start.x).abs(),
            height: (end.y - start.y).abs(),
        }),
        E::FilledRect { rect, .. } | E::Image { rect, .. } => Some(*rect),
        E::MarkedContent { children, .. } if children.len() == 1 => extent(&children[0]),
        _ => None,
    }
}

/// Whether an element's box lies wholly inside a marker's box. A paragraph
/// or cell shading, a border, a leader outside the item, or a list number
/// is wider than any one item, so it stays on the page.
fn inside(rect: oxoffice_layout::Rect, extent: oxoffice_layout::Rect) -> bool {
    const EPSILON: f64 = 0.01;
    extent.x >= rect.x - EPSILON
        && extent.x + extent.width <= rect.x + rect.width + EPSILON
        && extent.y >= rect.y - EPSILON
        && extent.y + extent.height <= rect.y + rect.height + EPSILON
}

/// Whether a marker gathers an element. Text belongs to the item it starts
/// in, so a field result that grows when substituted after layout stays
/// with its field. A picture belongs only to the marker over that very
/// picture: a floating one that happens to lie over a field stays on the
/// page. Other paint must lie wholly inside the item's box.
fn gathers(
    rect: oxoffice_layout::Rect,
    node: oxoffice_layout::SourceNodeId,
    element: &oxoffice_layout::PositionedElement,
) -> bool {
    use oxoffice_layout::PositionedElement as E;
    const EPSILON: f64 = 0.01;
    // Text from another paragraph, such as a floating text box over the
    // field, is not the field's. Field results carry no source.
    let own = |source: Option<oxoffice_layout::SourceSpan>| {
        source.is_none_or(|source| source.node == node)
    };
    match element {
        E::MarkedContent { children, .. } if children.len() == 1 => {
            gathers(rect, node, &children[0])
        }
        E::Text(run) if !own(run.source) => false,
        E::MultilingualText(run) if !own(run.source) => false,
        // An empty control's marker has no width: it gathers its anchor, the
        // empty run that starts where it stands, and nothing after it.
        E::Text(run) if rect.width <= EPSILON => {
            run.glyph_ids.is_empty()
                && (run.origin.x - rect.x).abs() < EPSILON
                && run.origin.y >= rect.y - EPSILON
                && run.origin.y <= rect.y + rect.height + EPSILON
        }
        E::Text(_) | E::MultilingualText(_) => extent(element).is_some_and(|start| {
            start.x >= rect.x - EPSILON
                && start.x < rect.x + rect.width - EPSILON
                && start.y >= rect.y - EPSILON
                && start.y <= rect.y + rect.height + EPSILON
        }),
        E::Image { rect: picture, .. } => {
            (picture.x - rect.x).abs() < EPSILON
                && (picture.y - rect.y).abs() < EPSILON
                && (picture.width - rect.width).abs() < EPSILON
                && (picture.height - rect.height).abs() < EPSILON
        }
        _ => extent(element).is_some_and(|extent| inside(rect, extent)),
    }
}

/// The box around a set of boxes.
fn union_rect(boxes: &[oxoffice_layout::Rect]) -> oxoffice_layout::Rect {
    let left = boxes
        .iter()
        .map(|rect| rect.x)
        .fold(f64::INFINITY, f64::min);
    let top = boxes
        .iter()
        .map(|rect| rect.y)
        .fold(f64::INFINITY, f64::min);
    let right = boxes
        .iter()
        .map(|rect| rect.x + rect.width)
        .fold(f64::NEG_INFINITY, f64::max);
    let bottom = boxes
        .iter()
        .map(|rect| rect.y + rect.height)
        .fold(f64::NEG_INFINITY, f64::max);
    oxoffice_layout::Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// Whether a box starts strictly inside another.
fn starts_inside(rect: oxoffice_layout::Rect, extent: oxoffice_layout::Rect) -> bool {
    const EPSILON: f64 = 0.01;
    // Text that starts on the box's left edge is under it too: a list or
    // note number on the first line of a block field that wraps, whose
    // later lines start at the margin.
    extent.x > rect.x - EPSILON
        && extent.x < rect.x + rect.width - EPSILON
        && extent.y > rect.y + EPSILON
        && extent.y < rect.y + rect.height - EPSILON
}

/// The boxes of the text a page draws outside any fragment.
fn page_text_extents(
    elements: &[oxoffice_layout::PositionedElement],
) -> Vec<oxoffice_layout::Rect> {
    use oxoffice_layout::PositionedElement as E;
    let mut extents = Vec::new();
    for element in elements {
        match element {
            E::Text(run) if !run.glyph_ids.is_empty() => extents.extend(extent(element)),
            E::MultilingualText(_) => extents.extend(extent(element)),
            E::MarkedContent { children, .. } => extents.extend(page_text_extents(children)),
            _ => {}
        }
    }
    extents
}

/// The text runs among a fragment's children, wrappers looked through.
fn text_runs(elements: &[oxoffice_layout::PositionedElement]) -> Vec<&oxoffice_layout::GlyphRun> {
    use oxoffice_layout::PositionedElement as E;
    let mut runs = Vec::new();
    for element in elements {
        match element {
            E::Text(run) if !run.glyph_ids.is_empty() => runs.push(run),
            E::MarkedContent { children, .. } => runs.extend(text_runs(children)),
            _ => {}
        }
    }
    runs
}

/// Gather what each marker of one element list stands for into its fragment.
/// `figure` tells a figure's structure element: a picture tagged as a
/// figure stays on the page under the widget, so its element keeps content.
fn gather(
    elements: &mut Vec<oxoffice_layout::PositionedElement>,
    resolve: &dyn Fn(oxoffice_layout::FormMark) -> Option<u32>,
    figure: &dyn Fn(oxoffice_layout::StructureId) -> bool,
    tracks: &mut HashMap<u32, Vec<f64>>,
) {
    use oxoffice_layout::{FormFieldFragment, FormFieldId, PositionedElement as E};
    // An anchored drawing wraps each element it paints in marked content of
    // its own, a marker of its text box's lines included: the marker joins
    // its neighbours here, as a body line's does. It draws nothing, so the
    // wrapper tags nothing. A text box with a description is a figure: its
    // marker may still gather what that figure paints, as its own.
    let mut lifted: HashMap<usize, oxoffice_layout::StructureId> = HashMap::new();
    for (index, element) in elements.iter_mut().enumerate() {
        if let E::MarkedContent {
            children,
            structure,
        } = element
            && let [
                E::FormField(FormFieldFragment {
                    mark: Some(_),
                    children: captured,
                    ..
                }),
            ] = children.as_slice()
            && captured.is_empty()
        {
            let structure = *structure;
            if let Some(marker) = children.pop() {
                if let Some(id) = structure {
                    lifted.insert(index, id);
                }
                *element = marker;
            }
        }
    }
    for element in elements.iter_mut() {
        match element {
            E::MarkedContent { children, .. } => gather(children, resolve, figure, tracks),
            E::Group(group) => gather(&mut group.children, resolve, figure, tracks),
            _ => {}
        }
    }
    for element in elements.iter() {
        if let E::FormField(FormFieldFragment {
            mark: Some(marker),
            children,
            ..
        }) = element
            && children.is_empty()
            && let Some(field) = resolve(marker.mark)
        {
            tracks.entry(field).or_default().push(marker.track);
        }
    }
    let markers: Vec<(
        usize,
        oxoffice_layout::Rect,
        Option<u32>,
        oxoffice_layout::Rect,
        oxoffice_layout::SourceNodeId,
    )> = elements
        .iter()
        .enumerate()
        .filter_map(|(index, element)| match element {
            E::FormField(FormFieldFragment {
                rect,
                mark: Some(marker),
                children,
                ..
            }) if children.is_empty() => Some((
                index,
                *rect,
                resolve(marker.mark),
                marker.band.unwrap_or(*rect),
                marker.mark.node,
            )),
            _ => None,
        })
        .collect();
    if markers.is_empty() {
        return;
    }
    // What an anchored drawing paints sits between its brackets: no field
    // gathers it but one whose marker sits there too, its own text box's.
    // Floating paint without a source, a stamp's capitals or a fill, would
    // otherwise join a field it only lies over.
    let mut drawing_of: Vec<Option<usize>> = Vec::with_capacity(elements.len());
    let mut current = None;
    let mut drawings = 0;
    for element in elements.iter() {
        match bracket(element) {
            Some(true) => {
                current = Some(drawings);
                drawings += 1;
                drawing_of.push(current);
            }
            Some(false) => {
                drawing_of.push(current);
                current = None;
            }
            None => drawing_of.push(current),
        }
    }
    let mut owner: Vec<Option<usize>> = vec![None; elements.len()];
    for (marker_index, (at, rect, field, _, node)) in markers.iter().enumerate() {
        if field.is_none() {
            continue;
        }
        let own_figure = lifted.get(at).copied();
        for (index, element) in elements.iter().enumerate() {
            if drawing_of[index] != drawing_of[*at] {
                continue;
            }
            let tagged_figure = matches!(element, E::MarkedContent { structure: Some(id), .. }
                    if figure(*id) && Some(*id) != own_figure);
            // A link stays on the page, bare or in its paragraph's marked
            // content, and so does a destination.
            let link = |element: &E| matches!(element, E::LinkAnnotation { .. });
            let annotation = link(element)
                || matches!(element, E::MarkedContent { children, .. }
                    if !children.is_empty() && children.iter().all(link));
            let free = owner[index].is_none()
                && !tagged_figure
                && !annotation
                && !matches!(element, E::FormField(_) | E::Destination { .. });
            if free && gathers(*rect, *node, element) {
                owner[index] = Some(marker_index);
                // An empty control's marker takes its own anchor only, the
                // first free one where it stands: two empty controls side by
                // side stand at one place.
                if rect.width <= 0.01 {
                    break;
                }
            }
        }
    }
    let mut fragments: Vec<Option<(FormFieldFragment, Option<oxoffice_layout::StructureId>)>> =
        markers
            .iter()
            .map(|(_, _, field, widget, _)| {
                field.map(|field| {
                    (
                        FormFieldFragment {
                            field: FormFieldId(field),
                            rect: *widget,
                            children: Vec::new(),
                            alternate: Vec::new(),
                            mark: None,
                        },
                        None,
                    )
                })
            })
            .collect();
    let mut first_capture: Vec<Option<usize>> = vec![None; markers.len()];
    let old = std::mem::take(elements);
    let mut kept: Vec<Option<E>> = Vec::with_capacity(old.len());
    for (index, element) in old.into_iter().enumerate() {
        if let Some(marker_index) = owner[index]
            && let Some((fragment, structure)) = fragments[marker_index].as_mut()
        {
            if let E::MarkedContent {
                structure: Some(id),
                ..
            } = &element
            {
                structure.get_or_insert(*id);
            }
            fragment.children.push(element);
            first_capture[marker_index].get_or_insert(kept.len());
            kept.push(None);
            continue;
        }
        if let Some(marker_index) = markers
            .iter()
            .position(|(marker, _, _, _, _)| *marker == index)
        {
            // A marker that captured nothing keeps its widget here: a
            // signature field, over a picture that stays on the page or over
            // nothing. Any other field that gathered nothing is made static
            // after gathering.
            if first_capture[marker_index].is_none() && fragments[marker_index].is_some() {
                first_capture[marker_index] = Some(kept.len());
                kept.push(None);
            }
            continue;
        }
        kept.push(Some(element));
    }
    let mut placed = vec![false; markers.len()];
    for (position, slot) in kept.into_iter().enumerate() {
        if let Some(element) = slot {
            elements.push(element);
            continue;
        }
        for marker_index in 0..markers.len() {
            if first_capture[marker_index] == Some(position) && !placed[marker_index] {
                placed[marker_index] = true;
                if let Some((fragment, structure)) = fragments[marker_index].take() {
                    let fragment = E::FormField(fragment);
                    elements.push(match structure {
                        Some(id) => E::MarkedContent {
                            structure: Some(id),
                            children: vec![fragment],
                        },
                        None => fragment,
                    });
                }
            }
        }
    }
}

/// The fields of these elements under whose widget other text lies, one
/// drawing space at a time: a group's children, a rotated cell's or a text
/// box's, are measured in the group's own coordinates, as its fragments are.
/// Several boxes make one widget over their union: wrapped lines, or pieces
/// that bidi reordering set apart on one line. An empty control's box
/// reaches past its anchor, over what follows it.
fn covered_fields(
    elements: &[oxoffice_layout::PositionedElement],
    inked: &std::collections::HashSet<u32>,
    split: &HashMap<u32, &str>,
    covering: &mut std::collections::BTreeSet<u32>,
) {
    use oxoffice_layout::PositionedElement as E;
    fn scope<'e>(
        elements: &'e [E],
        boxes: &mut std::collections::BTreeMap<u32, Vec<oxoffice_layout::Rect>>,
        groups: &mut Vec<&'e [E]>,
    ) {
        for element in elements {
            match element {
                E::FormField(fragment) => boxes
                    .entry(fragment.field.0)
                    .or_default()
                    .push(fragment.rect),
                E::MarkedContent { children, .. } => scope(children, boxes, groups),
                E::Group(group) => groups.push(&group.children),
                _ => {}
            }
        }
    }
    let mut boxes = std::collections::BTreeMap::new();
    let mut groups = Vec::new();
    scope(elements, &mut boxes, &mut groups);
    let mut extents = None;
    for (field, boxes) in boxes {
        if split.contains_key(&field) || (boxes.len() < 2 && inked.contains(&field)) {
            continue;
        }
        let union = union_rect(&boxes);
        if extents
            .get_or_insert_with(|| page_text_extents(elements))
            .iter()
            .any(|extent| starts_inside(union, *extent))
        {
            covering.insert(field);
        }
    }
    for group in groups {
        covered_fields(group, inked, split, covering);
    }
}

/// Empty controls side by side stand at one place, so their boxes would
/// stack: they share that box instead, in document order from where they
/// stand (from the right in a right-to-left line, whose box grows to the
/// left of its anchor). One drawing space at a time, as a group's fragments
/// are in its own coordinates.
fn share_empty_boxes(elements: &mut [oxoffice_layout::PositionedElement]) {
    use oxoffice_layout::{FormFieldFragment, PositionedElement as E};
    fn scope<'e>(
        elements: &'e mut [E],
        empty: &mut Vec<(&'e mut FormFieldFragment, f64)>,
        groups: &mut Vec<&'e mut [E]>,
    ) {
        for element in elements {
            match element {
                E::FormField(fragment) => {
                    let inked = text_runs(&fragment.children)
                        .iter()
                        .any(|run| !run.glyph_ids.is_empty());
                    if let Some(anchor) = anchor_run(&fragment.children).map(|run| run.origin.x)
                        && !inked
                    {
                        empty.push((fragment, anchor));
                    }
                }
                E::MarkedContent { children, .. } => scope(children, empty, groups),
                E::Group(group) => groups.push(&mut group.children),
                _ => {}
            }
        }
    }
    let mut empty = Vec::new();
    let mut groups = Vec::new();
    scope(elements, &mut empty, &mut groups);
    let same = |a: oxoffice_layout::Rect, b: oxoffice_layout::Rect| {
        (a.x - b.x).abs() < 0.01
            && (a.y - b.y).abs() < 0.01
            && (a.width - b.width).abs() < 0.01
            && (a.height - b.height).abs() < 0.01
    };
    empty.sort_by_key(|(fragment, _)| fragment.field.0);
    let mut done = vec![false; empty.len()];
    for first in 0..empty.len() {
        if done[first] {
            continue;
        }
        let shared = empty[first].0.rect;
        let members: Vec<usize> = (first..empty.len())
            .filter(|index| !done[*index] && same(empty[*index].0.rect, shared))
            .collect();
        let count = members.len() as f64;
        // The anchor stands at the box's right edge in a right-to-left line.
        let leftwards =
            (empty[first].1 - (shared.x + shared.width)).abs() < (empty[first].1 - shared.x).abs();
        let piece = shared.width / count;
        for (rank, index) in members.into_iter().enumerate() {
            done[index] = true;
            let rect = &mut empty[index].0.rect;
            rect.width = piece;
            rect.x = if leftwards {
                shared.x + shared.width - (rank as f64 + 1.0) * piece
            } else {
                shared.x + rank as f64 * piece
            };
        }
    }
    for group in groups {
        share_empty_boxes(group);
    }
}

/// The pages a field draws on, in order, each once.
fn pages_of(places: &[(usize, oxoffice_layout::Rect)]) -> Vec<usize> {
    let mut pages: Vec<usize> = places.iter().map(|(page, _)| *page).collect();
    pages.dedup();
    pages
}

/// The empty run an empty control's anchor draws, wrappers looked through.
fn anchor_run(
    elements: &[oxoffice_layout::PositionedElement],
) -> Option<&oxoffice_layout::GlyphRun> {
    use oxoffice_layout::PositionedElement as E;
    elements.iter().find_map(|element| match element {
        E::Text(run) if run.glyph_ids.is_empty() => Some(run),
        E::MarkedContent { children, .. } => anchor_run(children),
        _ => None,
    })
}

/// The mark node of the brackets around what an anchored drawing paints.
const BRACKET_NODE: u32 = u32::MAX;

/// A non-drawing bracket around what an anchored drawing paints, the
/// opening one or the closing one. Gathering reads and removes them.
pub(crate) fn anchored_bracket(open: bool) -> oxoffice_layout::PositionedElement {
    oxoffice_layout::PositionedElement::FormField(oxoffice_layout::FormFieldFragment {
        field: oxoffice_layout::FormFieldId(u32::MAX),
        rect: oxoffice_layout::Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        children: Vec::new(),
        alternate: Vec::new(),
        mark: Some(oxoffice_layout::FormMarker {
            mark: oxoffice_layout::FormMark {
                node: oxoffice_layout::SourceNodeId::new(BRACKET_NODE)
                    .expect("the bracket node is not zero"),
                field: u32::from(open),
            },
            band: None,
            track: 0.0,
        }),
    })
}

/// Whether an element is a drawing's opening bracket, its closing one, or
/// neither.
fn bracket(element: &oxoffice_layout::PositionedElement) -> Option<bool> {
    match element {
        oxoffice_layout::PositionedElement::FormField(oxoffice_layout::FormFieldFragment {
            mark: Some(marker),
            children,
            ..
        }) if children.is_empty() && marker.mark.node.get() == BRACKET_NODE => {
            Some(marker.mark.field == 1)
        }
        _ => None,
    }
}

/// Visit every fragment of a page, wrappers looked through.
fn fragments_mut(
    elements: &mut [oxoffice_layout::PositionedElement],
    f: &mut dyn FnMut(&mut oxoffice_layout::FormFieldFragment),
) {
    use oxoffice_layout::PositionedElement as E;
    for element in elements {
        match element {
            E::FormField(fragment) => f(fragment),
            E::MarkedContent { children, .. } => fragments_mut(children, f),
            E::Group(group) => fragments_mut(&mut group.children, f),
            _ => {}
        }
    }
}

/// Replace the fragments of `fields` by their children: those controls stay
/// static.
fn flatten_fields(
    elements: &mut Vec<oxoffice_layout::PositionedElement>,
    fields: &std::collections::HashSet<u32>,
) {
    use oxoffice_layout::PositionedElement as E;
    let old = std::mem::take(elements);
    for mut element in old {
        match &mut element {
            E::FormField(fragment) if fields.contains(&fragment.field.0) => {
                elements.append(&mut fragment.children);
                continue;
            }
            E::MarkedContent { children, .. } => flatten_fields(children, fields),
            E::Group(group) => flatten_fields(&mut group.children, fields),
            _ => {}
        }
        elements.push(element);
    }
}

/// Turn the markers of a laid-out document into form fields: gather what
/// each control drew into fragments, number the fields in document order,
/// and build `form_fields` from the model.
pub(crate) fn number_form_fields(
    result: &mut oxoffice_layout::LayoutResult,
    input: &crate::input::LayoutInput,
    sources: &crate::engine::SourceRegistry,
) {
    use oxoffice_layout::{Diagnostic, FormFieldKind};
    let inventory = Inventory::new(input, sources);
    let resolve = |mark: oxoffice_layout::FormMark| {
        inventory
            .keys
            .get(&mark)
            .and_then(|index| u32::try_from(*index).ok())
    };
    let figures: std::collections::HashSet<oxoffice_layout::StructureId> = result
        .structure
        .iter()
        .flat_map(|structure| &structure.nodes)
        .filter(|node| node.role == oxoffice_layout::StructureRole::Figure)
        .map(|node| node.id)
        .collect();
    let figure = |id: oxoffice_layout::StructureId| figures.contains(&id);
    // The column tracks each field's markers sit in, page by page: a header
    // field draws on every page, maybe in sections of other columns.
    let mut tracks: HashMap<(u32, usize), Vec<f64>> = HashMap::new();
    for (page_index, page) in result.pages.iter_mut().enumerate() {
        let page = std::sync::Arc::make_mut(page);
        let mut page_tracks = HashMap::new();
        gather(&mut page.elements, &resolve, &figure, &mut page_tracks);
        tracks.extend(
            page_tracks
                .into_iter()
                .map(|(field, tracks)| ((field, page_index), tracks)),
        );
    }

    for page in &mut result.pages {
        share_empty_boxes(&mut std::sync::Arc::make_mut(page).elements);
    }

    // Where each field draws, in drawing order: (page, fragment box), and
    // the fields whose fragments gathered something.
    let mut placed: HashMap<u32, Vec<(usize, oxoffice_layout::Rect)>> = HashMap::new();
    let mut gathered: std::collections::HashSet<u32> = std::collections::HashSet::new();
    // The fields that draw a glyph: an empty control draws only its anchor.
    let mut inked: std::collections::HashSet<u32> = std::collections::HashSet::new();
    for (page_index, page) in result.pages.iter_mut().enumerate() {
        let page = std::sync::Arc::make_mut(page);
        fragments_mut(&mut page.elements, &mut |fragment| {
            placed
                .entry(fragment.field.0)
                .or_default()
                .push((page_index, fragment.rect));
            if !fragment.children.is_empty() {
                gathered.insert(fragment.field.0);
            }
            if text_runs(&fragment.children)
                .iter()
                .any(|run| !run.glyph_ids.is_empty())
            {
                inked.insert(fragment.field.0);
            }
        });
    }
    // A field drawn on more than one page, or in more than one column of
    // its page, stays static: one widget over both would cover what lies
    // between. In drawing order, a box above the one before it starts a new
    // column. A header or footer field draws whole on each page of its part,
    // with one widget per page: each page is checked on its own.
    // A field that gathered nothing would be a widget over what it left on
    // the page. A signature field is the exception: it is empty by design,
    // over a picture that stays on the page or over nothing.
    let split: HashMap<u32, &str> = placed
        .iter()
        .filter_map(|(field, places)| {
            let entry = inventory.entries.get(*field as usize);
            let repeats = entry.is_some_and(|entry| entry.repeats);
            let signature =
                entry.is_some_and(|entry| matches!(entry.field.kind, FormFieldKind::Signature));
            let columns = pages_of(places).into_iter().any(|page| {
                let page_places: Vec<_> = places.iter().filter(|(at, _)| *at == page).collect();
                tracks.get(&(*field, page)).is_some_and(|tracks| {
                    tracks.iter().any(|track| (track - tracks[0]).abs() > 0.01)
                }) || page_places
                    .windows(2)
                    .any(|pair| pair[1].1.y + pair[1].1.height <= pair[0].1.y + 0.01)
            });
            let pages = pages_of(places).len();
            if !repeats && pages > 1 {
                Some((*field, "it is split across pages"))
            } else if signature && pages > 1 {
                // One signature signs one place: signers expect one widget.
                Some((*field, "a signature cannot repeat on every page"))
            } else if columns {
                Some((*field, "it is split across columns"))
            } else if !gathered.contains(field) && !signature {
                Some((*field, "what it draws could not be gathered"))
            } else {
                None
            }
        })
        .collect();
    if !split.is_empty() {
        let split: std::collections::HashSet<u32> = split.keys().copied().collect();
        for page in &mut result.pages {
            flatten_fields(&mut std::sync::Arc::make_mut(page).elements, &split);
        }
    }
    // How many lines each field's widget spans, the most any page draws: a
    // header shared by sections of other widths may wrap otherwise there.
    let mut lines_of: HashMap<u32, usize> = HashMap::new();
    for (field, places) in &placed {
        if split.contains_key(field) {
            continue;
        }
        for page in pages_of(places) {
            let mut boxes: Vec<oxoffice_layout::Rect> = places
                .iter()
                .filter(|(at, _)| *at == page)
                .map(|(_, rect)| *rect)
                .collect();
            boxes.sort_by(|a, b| a.y.total_cmp(&b.y));
            let mut lines = 0;
            let mut bottom = f64::NEG_INFINITY;
            for rect in &boxes {
                if rect.y >= bottom - 0.01 {
                    lines += 1;
                }
                bottom = bottom.max(rect.y + rect.height);
            }
            let most = lines_of.entry(*field).or_default();
            *most = (*most).max(lines);
        }
    }
    // The fields under whose widget other text lies, on any page: text
    // before a wrapped inline control on its first line, after it on its
    // last, or between pieces.
    let mut covering: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    for page in &result.pages {
        covered_fields(&page.elements, &inked, &split, &mut covering);
    }

    let mut fields: Vec<FormField> = inventory
        .entries
        .iter()
        .map(|entry| entry.field.clone())
        .collect();
    let names = unique_names(
        &fields
            .iter()
            .map(|field| field.name.clone())
            .collect::<Vec<_>>(),
    );
    for (field, name) in fields.iter_mut().zip(names) {
        field.name = name;
    }
    for (index, field) in fields.iter_mut().enumerate() {
        let lines = lines_of.get(&(index as u32)).copied().unwrap_or(0);
        if let FormFieldKind::Text { multiline, .. } = &mut field.kind
            && lines > 1
        {
            *multiline = true;
        }
    }
    let fonts = result.fonts.clone();
    let mut drawn = std::collections::HashSet::new();
    for page in &mut result.pages {
        let page = std::sync::Arc::make_mut(page);
        fragments_mut(&mut page.elements, &mut |fragment| {
            let index = fragment.field.0 as usize;
            let Some(field) = fields.get_mut(index) else {
                return;
            };
            let runs = text_runs(&fragment.children);
            // An empty control has only its anchor, in its paragraph mark's
            // font: the default appearance takes that font's size.
            if let Some(run) = runs
                .first()
                .copied()
                .or_else(|| anchor_run(&fragment.children))
                && !drawn.contains(&index)
            {
                field.font_size = run.font_size;
                field.color = run.color;
            }
            drawn.insert(index);
            if let FormFieldKind::CheckBox { checked } = field.kind {
                let other = inventory.entries[index].other_symbol(checked);
                checkbox_fragment(fragment, other, &fonts);
            }
        });
    }
    for (index, entry) in inventory.entries.iter().enumerate() {
        // A header or footer part no page draws, as the default header of a
        // one-page document with a first page header, has nothing to say:
        // its story is not drawn.
        if drawn.contains(&index) || (entry.repeats && !placed.contains_key(&(index as u32))) {
            continue;
        }
        let reason = split
            .get(&(index as u32))
            .copied()
            .unwrap_or("nothing it draws could be placed");
        result.diagnostics.push(Diagnostic {
            message: format!(
                "{} {:?} stays static: {reason}",
                entry.kind(),
                entry.field.name
            ),
        });
    }
    for field in &covering {
        result.diagnostics.push(Diagnostic {
            message: format!(
                "{} {:?}: other text on its lines sits under its box",
                inventory.entries[*field as usize].kind(),
                fields[*field as usize].name
            ),
        });
    }
    result
        .diagnostics
        .extend(inventory.faults.iter().map(|message| Diagnostic {
            message: message.clone(),
        }));
    result.form_fields = fields;
}

/// A check box's widget covers its symbol, and its other state draws the
/// other symbol in the same font.
fn checkbox_fragment(
    fragment: &mut oxoffice_layout::FormFieldFragment,
    other: Option<char>,
    fonts: &[oxoffice_layout::FontData],
) {
    let Some(run) = text_runs(&fragment.children)
        .first()
        .map(|run| (*run).clone())
    else {
        return;
    };
    let width: f64 = run.advances.iter().sum();
    fragment.rect = oxoffice_layout::Rect {
        x: run.origin.x,
        width,
        ..fragment.rect
    };
    let (Some(other), Some(font)) = (other, fonts.iter().find(|font| font.id == run.font_id))
    else {
        return;
    };
    let Ok(face) = ttf_parser::Face::parse(&font.data, font.face_index) else {
        return;
    };
    let Some(glyph) = face.glyph_index(other) else {
        return;
    };
    let advance = face.glyph_hor_advance(glyph).map_or(width, |advance| {
        f64::from(advance) * run.font_size / f64::from(face.units_per_em())
    });
    fragment.alternate = vec![oxoffice_layout::PositionedElement::Text(
        oxoffice_layout::GlyphRun {
            glyph_ids: vec![glyph.0],
            advances: vec![advance],
            text: other.to_string(),
            source: None,
            ..run
        },
    )];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_tags_need_the_exact_word_or_a_colon() {
        assert!(is_signature_tag(Some("signature")));
        assert!(is_signature_tag(Some("Signature:Client")));
        assert!(!is_signature_tag(Some("signature_date")));
        assert!(!is_signature_tag(Some("sign")));
        assert!(!is_signature_tag(None));
    }

    #[test]
    fn names_are_repaired_and_made_unique_in_document_order() {
        let names: Vec<String> = ["a", "a", "a_2", "x.y", ""]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        assert_eq!(unique_names(&names), ["a", "a_3", "a_2", "x_y", "field"]);
    }
}
