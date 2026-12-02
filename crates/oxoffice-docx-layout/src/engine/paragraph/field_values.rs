//! The fields of a paragraph and the values computed while laying it out.

use super::*;

/// The value a field computes before pagination, with the kind it is
/// substituted by after it. Neither when its stored result stays.
pub(super) fn computed_layout_field(
    field: &oxoffice_docx_oxml::text::Field,
    source: Option<FieldSource>,
    source_node: Option<SourceNodeId>,
    input: &LayoutInput,
    num_state: &NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> (Option<String>, Option<FieldKind>) {
    let instruction = field.effective_instruction();
    let page_family = matches!(
        instruction.name.as_str(),
        "PAGE" | "NUMPAGES" | "SECTION" | "SECTIONPAGES" | "PAGEREF"
    );
    let (computed_value, field_kind) = if page_family && field.locked() == Some(true) {
        (None, None)
    } else if page_family && let Err(reason) = validate_page_field_instruction(&instruction) {
        diagnostics.push(Diagnostic {
            message: format!("{} retained stored display: {reason}", instruction.name),
        });
        (None, None)
    } else {
        match instruction.name.as_str() {
            "PAGE" => (Some("99".to_owned()), Some(FieldKind::Page)),
            "NUMPAGES" => (Some("99".to_owned()), Some(FieldKind::NumPages)),
            "SECTION" => (Some("99".to_owned()), Some(FieldKind::Section)),
            "SECTIONPAGES" => (Some("99".to_owned()), Some(FieldKind::SectionPages)),
            "SEQ" => {
                let result =
                    source.and_then(|source| input.sequence_snapshot.as_ref()?.field_value(source));
                match result {
                    Some(Ok(value)) => (Some(value.to_owned()), None),
                    Some(Err(message)) => {
                        if source.is_some_and(|source| {
                            input.sequence_snapshot.as_ref().is_some_and(|snapshot| {
                                snapshot.repeat_requests.contains_key(&source)
                            })
                        }) {
                            (Some(String::new()), Some(FieldKind::SequenceRepeat))
                        } else {
                            diagnostics.push(Diagnostic {
                                message: message.to_owned(),
                            });
                            (None, None)
                        }
                    }
                    None => {
                        diagnostics.push(Diagnostic { message: "SEQ retains its stored display without accepted source-qualified context".into() });
                        (None, None)
                    }
                }
            }
            "REF" => {
                let Some(bookmark) = field_text_argument(&instruction, 0) else {
                    return (None, None);
                };
                if let Some(text) = bookmark_text(input, bookmark) {
                    match numbered_ref_text(
                        &instruction,
                        bookmark,
                        text,
                        num_state,
                        source_node,
                        if field_has_switch(&instruction, "p") {
                            input
                                .sequence_snapshot
                                .as_ref()
                                .zip(source)
                                .ok_or_else(|| {
                                    "REF relative source lacks an accepted physical binding"
                                        .to_owned()
                                })
                                .and_then(|(snapshot, source)| {
                                    snapshot
                                        .bookmark_relative_position(bookmark, source)
                                        .map(Some)
                                })
                        } else {
                            Ok(None)
                        },
                    )
                    .and_then(|value| format_numeric_field_display(&instruction, value))
                    {
                        Ok(value) => (Some(value), None),
                        Err(message) => {
                            diagnostics.push(Diagnostic {
                                message: format!("{message}, stored REF display retained"),
                            });
                            (None, None)
                        }
                    }
                } else {
                    diagnostics.push(Diagnostic {
                        message: format!(
                            "REF target {bookmark} was not found, stored display retained"
                        ),
                    });
                    (None, None)
                }
            }
            "PAGEREF" => {
                let Some(bookmark) = field_text_argument(&instruction, 0) else {
                    return (None, None);
                };
                if !bookmark_exists(input, bookmark) {
                    diagnostics.push(Diagnostic {
                        message: format!(
                            "PAGEREF target {bookmark} was not found, stored display retained"
                        ),
                    });
                    (None, None)
                } else if page_reference_keeps_stored_display(&field.cached_result) {
                    (None, None)
                } else if let Some(target) = page_ref_id(input, bookmark) {
                    (Some("99".to_owned()), Some(FieldKind::TargetPage(target)))
                } else {
                    (None, None)
                }
            }
            _ => (None, None),
        }
    };
    // Word draws a legacy checkbox itself from its state, locked or not;
    // any stored result only gives the box its formatting.
    if let Some(glyph) = drawn_legacy_checkbox(field) {
        return (Some(glyph.to_owned()), None);
    }
    if let Some(entry) = drawn_legacy_dropdown(field) {
        return (Some(entry.to_owned()), None);
    }
    let (computed_value, field_kind) = if field.locked() == Some(true) {
        (None, None)
    } else {
        (computed_value, field_kind)
    };
    (computed_value, field_kind)
}

/// The box a legacy checkbox draws from its state, as Word does whatever
/// result it stores: ☒ when checked, ☐ when not.
pub(in crate::engine) fn drawn_legacy_checkbox(
    field: &oxoffice_docx_oxml::text::Field,
) -> Option<&'static str> {
    let data = field.legacy_form.as_ref()?;
    let oxoffice_docx_oxml::text::LegacyFormFieldValue::Checked(checked) = data.value else {
        return None;
    };
    Some(if checked { "\u{2612}" } else { "\u{2610}" })
}

/// The entry a legacy drop-down that stores no result draws: its selected
/// one, as Word draws it. Word saves drop-downs that way.
pub(in crate::engine) fn drawn_legacy_dropdown(
    field: &oxoffice_docx_oxml::text::Field,
) -> Option<&str> {
    field.unstored_dropdown_entry()
}

/// The fields of a paragraph's physical runs in source order, nested fields
/// after the field holding them: the order that names a field by index.
pub(crate) fn source_fields(para: &CT_P) -> Vec<&oxoffice_docx_oxml::text::Field> {
    fn collect<'a>(
        field: &'a oxoffice_docx_oxml::text::Field,
        fields: &mut Vec<&'a oxoffice_docx_oxml::text::Field>,
    ) {
        fields.push(field);
        for nested in field.all_nested_fields_in_source_order() {
            collect(nested, fields);
        }
    }
    let mut fields = Vec::new();
    for field in para
        .source_runs()
        .into_iter()
        .flat_map(|run| &run.content)
        .filter_map(|content| match content {
            RunContent::Field(field) => Some(field),
            _ => None,
        })
    {
        collect(field, &mut fields);
    }
    fields
}
