//! Content controls: their type payloads, snapshots and the names Python uses.

use super::*;

#[pymethods]
impl PyContentControlTypePayload {
    /// Payload for a rich text control.
    #[staticmethod]
    fn rich_text() -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::RichText,
        }
    }

    /// Payload for a plain text control.
    #[staticmethod]
    fn plain_text() -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::PlainText,
        }
    }

    /// Payload for a date control showing its date in the Word date pattern ``format`` (``"dd/MM/yyyy"``, ``"d MMMM
    /// yyyy"``, ...). The control is written without a language, so names are English.
    #[staticmethod]
    fn date(format: String) -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::Date { format },
        }
    }

    /// Payload for a check box control, written unchecked.
    #[staticmethod]
    fn checkbox() -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::CheckBox,
        }
    }

    /// Payload for a combo box control with the given ``items``, a sequence of ``(display text, value)`` pairs. The
    /// list must not be empty and a value must not repeat.
    #[staticmethod]
    fn combo_box(items: Vec<(String, String)>) -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::ComboBox { items },
        }
    }

    /// Payload for a drop-down list control with the given ``items``, a sequence of ``(display text, value)`` pairs.
    /// The list must not be empty and a value must not repeat.
    #[staticmethod]
    fn drop_down_list(items: Vec<(String, String)>) -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::DropDownList { items },
        }
    }

    /// Payload for a picture control. ``relationship_id`` names an image relationship of the same part that the
    /// control's content embeds, otherwise setting the type fails.
    #[staticmethod]
    fn picture(relationship_id: String) -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::Picture { relationship_id },
        }
    }

    /// Payload for a group control.
    #[staticmethod]
    fn group() -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::Group,
        }
    }

    /// Payload for a repeating section control. The control needs content that is a sequence of blocks: its content
    /// is wrapped in one repeating section item when it is not one already, and a section with no content is refused.
    #[staticmethod]
    fn repeating_section() -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::RepeatingSection,
        }
    }

    /// Payload for a repeating section item control.
    #[staticmethod]
    fn repeating_section_item() -> Self {
        Self {
            inner: oxoffice_docx::ContentControlTypePayload::RepeatingSectionItem,
        }
    }
}

/// One content control of the document body.
#[pyclass(name = "ContentControl", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyContentControl {
    /// The tag of the control, or ``None`` when it has none.
    #[pyo3(get)]
    tag: Option<String>,
    /// The alias (title) of the control, or ``None`` when it has none.
    #[pyo3(get)]
    alias: Option<String>,
    /// The numeric id of the control, or ``None`` when it has none.
    #[pyo3(get)]
    id: Option<i32>,
    /// The type of the control as a string, for example ``"rich_text"``, ``"plain_text"``, ``"date"``,
    /// ``"checkbox"``, ``"combo_box"``, ``"dropdown_list"``, ``"picture"``, ``"group"`` or ``"repeating_section"``. A
    /// control without a type element is ``"rich_text"``.
    #[pyo3(get, name = "type")]
    control_type: &'static str,
    /// The text content of the control, as a ``str`` (empty when the control shows nothing).
    #[pyo3(get)]
    text: String,
}

impl From<oxoffice_docx::ContentControlRef<'_>> for PyContentControl {
    fn from(control: oxoffice_docx::ContentControlRef<'_>) -> Self {
        Self {
            tag: control.tag().map(str::to_owned),
            alias: control.alias().map(str::to_owned),
            id: control.id(),
            control_type: content_control_type_name(control.control_type()),
            text: control.text(),
        }
    }
}

#[pymethods]
impl PyContentControl {
    fn __repr__(&self) -> String {
        let optional = |value: &Option<String>| match value {
            Some(value) => format!("{value:?}"),
            None => "None".to_owned(),
        };
        format!(
            "ContentControl(tag={}, alias={}, type={:?}, text={:?})",
            optional(&self.tag),
            optional(&self.alias),
            self.control_type,
            self.text
        )
    }
}

/// A control without a type element is a rich text control.
fn content_control_type_name(
    control_type: Option<oxoffice_docx_oxml::content_control::SdtType>,
) -> &'static str {
    use oxoffice_docx_oxml::content_control::SdtType;
    match control_type {
        None | Some(SdtType::RichText) => "rich_text",
        Some(SdtType::PlainText) => "plain_text",
        Some(SdtType::Picture) => "picture",
        Some(SdtType::CheckBox) => "checkbox",
        Some(SdtType::ComboBox) => "combo_box",
        Some(SdtType::DropDownList) => "dropdown_list",
        Some(SdtType::Date) => "date",
        Some(SdtType::DocumentPartList) => "document_part_list",
        Some(SdtType::DocumentPartObject) => "document_part_object",
        Some(SdtType::Group) => "group",
        Some(SdtType::RepeatingSection) => "repeating_section",
        Some(SdtType::RepeatingSectionItem) => "repeating_section_item",
        Some(SdtType::Citation) => "citation",
        Some(SdtType::Equation) => "equation",
        Some(SdtType::Bibliography) => "bibliography",
    }
}

pub(super) fn content_control_kind_from_name(
    name: &str,
) -> PyResult<oxoffice_docx_oxml::content_control::SdtType> {
    use oxoffice_docx_oxml::content_control::SdtType;
    match name {
        "rich_text" => Ok(SdtType::RichText),
        "plain_text" => Ok(SdtType::PlainText),
        "picture" => Ok(SdtType::Picture),
        "checkbox" => Ok(SdtType::CheckBox),
        "combo_box" => Ok(SdtType::ComboBox),
        "dropdown_list" => Ok(SdtType::DropDownList),
        "date" => Ok(SdtType::Date),
        "document_part_list" => Ok(SdtType::DocumentPartList),
        "document_part_object" => Ok(SdtType::DocumentPartObject),
        "group" => Ok(SdtType::Group),
        "repeating_section" => Ok(SdtType::RepeatingSection),
        "repeating_section_item" => Ok(SdtType::RepeatingSectionItem),
        "citation" => Ok(SdtType::Citation),
        "equation" => Ok(SdtType::Equation),
        "bibliography" => Ok(SdtType::Bibliography),
        _ => Err(PyValueError::new_err(format!(
            "unknown content control kind {name:?}"
        ))),
    }
}

pub(super) fn content_control_placement_from_name(
    name: &str,
) -> PyResult<oxoffice_docx::ContentControlPlacement> {
    match name {
        "block" => Ok(oxoffice_docx::ContentControlPlacement::Block),
        "row" => Ok(oxoffice_docx::ContentControlPlacement::Row),
        "cell" => Ok(oxoffice_docx::ContentControlPlacement::Cell),
        "paragraph" => Ok(oxoffice_docx::ContentControlPlacement::Paragraph),
        "inline" => Ok(oxoffice_docx::ContentControlPlacement::Inline),
        _ => Err(PyValueError::new_err(format!(
            "content control placement must be block, row, cell, paragraph, or inline, got {name:?}"
        ))),
    }
}

pub(super) fn content_control_lock_from_name(
    name: &str,
) -> PyResult<oxoffice_docx::ContentControlLock> {
    match name {
        "unlocked" => Ok(oxoffice_docx::ContentControlLock::Unlocked),
        "sdtLocked" => Ok(oxoffice_docx::ContentControlLock::SdtLocked),
        "contentLocked" => Ok(oxoffice_docx::ContentControlLock::ContentLocked),
        "sdtContentLocked" => Ok(oxoffice_docx::ContentControlLock::SdtContentLocked),
        _ => Err(PyValueError::new_err(format!(
            "unknown content control lock {name:?}"
        ))),
    }
}

pub(super) fn content_control_appearance_from_name(
    name: &str,
) -> PyResult<oxoffice_docx::ContentControlAppearance> {
    match name {
        "boundingBox" => Ok(oxoffice_docx::ContentControlAppearance::BoundingBox),
        "tags" => Ok(oxoffice_docx::ContentControlAppearance::Tags),
        "hidden" => Ok(oxoffice_docx::ContentControlAppearance::Hidden),
        _ => Err(PyValueError::new_err(format!(
            "unknown content control appearance {name:?}"
        ))),
    }
}

pub(super) fn optional_python_bool(
    value: Option<&Bound<'_, PyAny>>,
    name: &str,
) -> PyResult<Option<bool>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_none() {
        return Ok(None);
    }
    if !value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(format!(
            "{name} must be a bool or None"
        )));
    }
    value.extract::<bool>().map(Some)
}
