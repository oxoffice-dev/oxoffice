//! Core, application and custom document properties, and the default paragraph format.

use super::*;
use oxoffice_py_support::core_properties::{
    CORE_TEXT_LIMIT, datetime_to_w3cdtf, valid_custom_filetime, w3cdtf_to_datetime,
};

/// One text field of the native core-properties model.

#[pyclass(name = "CustomFileTime", frozen, get_all, skip_from_py_object)]
#[derive(Clone)]
pub struct PyCustomFileTime {
    /// The date as the RFC 3339 string given at construction, with an explicit timezone.
    value: String,
}

#[pymethods]
impl PyCustomFileTime {
    #[new]
    fn new(value: String) -> PyResult<Self> {
        if !valid_custom_filetime(&value) {
            return Err(PyValueError::new_err(
                "CustomFileTime requires a valid Gregorian RFC3339 date with explicit timezone and no leap second",
            ));
        }
        Ok(Self { value })
    }
}

/// One custom document property, a read-only snapshot read from ``Document.custom_properties``.
#[pyclass(name = "CustomProperty", frozen, skip_from_py_object)]
#[derive(Clone)]
pub struct PyCustomProperty {
    property: oxoffice_docx::CustomProperty,
}

#[pymethods]
impl PyCustomProperty {
    /// The property name, or ``None`` when the file gives none.
    #[getter]
    fn name(&self) -> Option<String> {
        self.property.name.clone()
    }
    /// The property id, an ``int``. A property created by ``CustomProperties.set`` takes the smallest id of 2 or more
    /// that is not in use.
    #[getter]
    fn pid(&self) -> i32 {
        self.property.pid
    }
    /// The format id (GUID) of the property as a string. Properties made by ``CustomProperties.set`` use
    /// ``{D5CDD505-2E9C-101B-9397-08002B2CF9AE}``.
    #[getter]
    fn fmtid(&self) -> String {
        self.property.fmtid.clone()
    }
    /// The stored value type as a string: ``"lpstr"`` or ``"lpwstr"`` (text), ``"i4"`` (integer), ``"r8"`` (float),
    /// ``"bool"``, ``"filetime"``, ``"empty"`` or ``"raw"``.
    #[getter]
    fn r#type(&self) -> &'static str {
        use oxoffice_docx::CustomPropertyValue as V;
        match &self.property.value {
            V::Lpstr(_) => "lpstr",
            V::Lpwstr(_) => "lpwstr",
            V::I4(_) => "i4",
            V::R8(_) => "r8",
            V::Bool(_) => "bool",
            V::FileTime(_) => "filetime",
            V::Empty => "empty",
            V::Raw(_) => "raw",
        }
    }
    /// The value: a ``str`` for text and ``filetime`` (an RFC 3339 string), an ``int``, a ``float``, a ``bool``,
    /// ``None`` for ``empty``, and ``bytes`` for ``raw``.
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        use oxoffice_docx::CustomPropertyValue as V;
        Ok(match &self.property.value {
            V::Lpstr(v) | V::Lpwstr(v) | V::FileTime(v) => v.into_pyobject(py)?.into_any().unbind(),
            V::I4(v) => v.into_pyobject(py)?.into_any().unbind(),
            V::R8(v) => v.into_pyobject(py)?.into_any().unbind(),
            V::Bool(v) => v.into_pyobject(py)?.to_owned().into_any().unbind(),
            V::Empty => py.None(),
            V::Raw(v) => PyBytes::new(py, v).into_any().unbind(),
        })
    }
}

/// The default paragraph spacing of the document, a read-only snapshot read from
/// ``Document.default_paragraph_format``. Change it with ``Document.set_default_paragraph_format``.
#[pyclass(name = "DefaultParagraphFormat", frozen, get_all, skip_from_py_object)]
pub struct PyDefaultParagraphFormat {
    /// The default space before a paragraph as a ``Length``, or ``None`` when none is set.
    pub space_before: Option<Py<PyAny>>,
    /// The default space after a paragraph as a ``Length``, or ``None`` when none is set.
    pub space_after: Option<Py<PyAny>>,
    /// The default line spacing: a ``Length`` for an exact or at-least pitch, a ``float`` line multiple for the
    /// automatic rule (``1.0`` is single spacing), or ``None`` when none is set.
    pub line_spacing: Option<Py<PyAny>>,
}

fn length_from_twips(
    py: Python<'_>,
    twips: Option<oxoffice_docx::Twips>,
) -> PyResult<Option<Py<PyAny>>> {
    twips
        .map(|twips| crate::length_object(py, oxoffice_docx::Length::twips(twips.0)))
        .transpose()
}

fn line_spacing_value(
    py: Python<'_>,
    properties: &oxoffice_docx::CT_PPr,
) -> PyResult<Option<Py<PyAny>>> {
    let Some(line) = properties.line_spacing else {
        return Ok(None);
    };
    match properties.line_rule.as_deref() {
        Some("exact") | Some("atLeast") => {
            crate::length_object(py, oxoffice_docx::Length::twips(line.0)).map(Some)
        }
        None | Some("auto") => Ok(Some(
            (line.0 as f64 / 240.0)
                .into_pyobject(py)?
                .to_owned()
                .unbind()
                .into_any(),
        )),
        _ => Ok(None),
    }
}

pub(super) fn default_paragraph_format_snapshot(
    py: Python<'_>,
    properties: Option<&oxoffice_docx::CT_PPr>,
) -> PyResult<PyDefaultParagraphFormat> {
    let Some(properties) = properties else {
        return Ok(PyDefaultParagraphFormat {
            space_before: None,
            space_after: None,
            line_spacing: None,
        });
    };
    Ok(PyDefaultParagraphFormat {
        space_before: length_from_twips(py, properties.space_before)?,
        space_after: length_from_twips(py, properties.space_after)?,
        line_spacing: line_spacing_value(py, properties)?,
    })
}

pub(super) fn length_keyword(
    value: &Bound<'_, PyAny>,
    name: &str,
) -> PyResult<Option<oxoffice_docx::Twips>> {
    crate::length_argument(Some(value), name, crate::LengthUnit::Twips)?
        .map(|emu| {
            i32::try_from(emu / 635)
                .map(oxoffice_docx::Twips)
                .map_err(|_| PyValueError::new_err(format!("{name} must fit signed twips")))
        })
        .transpose()
}

/// A default `line_spacing` keyword. `Length` is an exact pitch. A non-bool
/// int or float is a line multiple. `None` clears the line and its rule.
pub(super) fn line_spacing_keyword(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<(oxoffice_docx::Twips, &'static str)>> {
    if value.is_none() {
        return Ok(None);
    }
    let message = "line_spacing requires a numeric line multiple, a Length or None";
    if value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(message));
    }
    if value.is_instance(&py.import("oxoffice.docx")?.getattr("Length")?)? {
        return Ok(
            length_keyword(value, "Document.set_default_paragraph_format(line_spacing)")?
                .map(|twips| (twips, "exact")),
        );
    }
    if !value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyFloat>() {
        return Err(PyTypeError::new_err(message));
    }
    Ok(Some((
        oxoffice_docx::auto_line_spacing(crate::formatting::require_auto_line_spacing(value)?),
        "auto",
    )))
}

#[pymethods]
impl PyCustomProperties {
    fn __len__(&self, py: Python<'_>) -> usize {
        self.document.borrow(py).inner.custom_properties().len()
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let properties = self
            .document
            .borrow(py)
            .inner
            .custom_properties()
            .iter()
            .cloned()
            .map(|property| PyCustomProperty { property })
            .collect::<Vec<_>>();
        PyTuple::new(py, properties)?
            .call_method0("__iter__")
            .map(Bound::unbind)
    }

    fn __getitem__(&self, py: Python<'_>, name: &str) -> PyResult<PyCustomProperty> {
        self.get(py, name)
            .ok_or_else(|| PyKeyError::new_err(name.to_owned()))
    }

    /// A tuple of ``(name, CustomProperty)`` pairs in file order.
    fn items<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let pairs = self
            .document
            .borrow(py)
            .inner
            .custom_properties()
            .iter()
            .map(|property| {
                (
                    property.name.clone().unwrap_or_default(),
                    PyCustomProperty {
                        property: property.clone(),
                    },
                )
            })
            .collect::<Vec<_>>();
        PyTuple::new(py, pairs)
    }

    fn __setitem__(&self, py: Python<'_>, name: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.set(py, name, value)
    }
    fn __delitem__(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        if name.is_empty() || !self.delete(py, name)? {
            Err(pyo3::exceptions::PyKeyError::new_err(name.to_owned()))
        } else {
            Ok(())
        }
    }
    fn __contains__(&self, py: Python<'_>, name: &str) -> bool {
        !name.is_empty() && self.get(py, name).is_some()
    }
    /// The ``CustomProperty`` called ``name``, or ``None`` when there is none. It is a snapshot: it does not follow
    /// later changes.
    fn get(&self, py: Python<'_>, name: &str) -> Option<PyCustomProperty> {
        self.document
            .borrow(py)
            .inner
            .custom_property(name)
            .cloned()
            .map(|property| PyCustomProperty { property })
    }
    /// Create or overwrite the property ``name``. ``value`` is a ``str``, ``bool``, ``int`` (it must fit a signed
    /// 32-bit integer, else ``OverflowError``), finite ``float`` or ``CustomFileTime``; another type raises
    /// ``TypeError``, and an empty name ``ValueError``.
    fn set(&self, py: Python<'_>, name: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        use oxoffice_docx::CustomPropertyValue as V;
        if name.is_empty() {
            return Err(PyValueError::new_err(
                "custom property name must not be empty",
            ));
        }
        let authored = if value.is_instance_of::<PyBool>() {
            V::Bool(value.extract()?)
        } else if value.is_instance_of::<PyInt>() {
            V::I4(
                value
                    .extract()
                    .map_err(|_| PyOverflowError::new_err("custom integer must fit signed32"))?,
            )
        } else if value.is_instance_of::<PyFloat>() {
            let n: f64 = value.extract()?;
            if !n.is_finite() {
                return Err(PyValueError::new_err("custom float must be finite"));
            }
            V::R8(n)
        } else if value.is_instance_of::<PyString>() {
            V::Lpwstr(value.extract()?)
        } else if let Ok(v) = value.extract::<PyRef<'_, PyCustomFileTime>>() {
            V::FileTime(v.value.clone())
        } else {
            return Err(PyTypeError::new_err(
                "custom property requires str, bool, signed32 int, finite float or CustomFileTime",
            ));
        };
        let mut document = self.document.borrow_mut(py);
        let mut property = if let Some(existing) = document.inner.custom_property(name) {
            existing.clone()
        } else {
            let used: std::collections::BTreeSet<i32> = document
                .inner
                .custom_properties()
                .iter()
                .map(|p| p.pid)
                .collect();
            let pid = (2..=i32::MAX)
                .find(|pid| !used.contains(pid))
                .ok_or_else(|| PyOverflowError::new_err("no custom property PID available"))?;
            oxoffice_docx::CustomProperty {
                fmtid: "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}".into(),
                pid,
                name: Some(name.into()),
                value: V::Empty,
            }
        };
        let authored = match (&property.value, authored) {
            (V::Lpstr(_), V::Lpwstr(v)) => V::Lpstr(v),
            (_, v) => v,
        };
        if property.value == authored {
            return Ok(());
        }
        property.value = authored;
        document
            .inner
            .set_custom_property(property)
            .map_err(|e| docx_to_pyerr(py, e))
    }
    /// Remove the property called ``name``. Returns ``True`` when it existed and ``False`` when it did not.
    fn delete(&self, py: Python<'_>, name: &str) -> PyResult<bool> {
        self.document
            .borrow_mut(py)
            .inner
            .remove_custom_property(name)
            .map(|p| p.is_some())
            .map_err(|e| docx_to_pyerr(py, e))
    }
}

// These concrete field selectors update the latest owned model, preserving its
// opaque child order and namespace metadata. Reading never creates a part.
type AppTextField = fn(&mut oxoffice_docx::AppProperties) -> &mut Option<String>;
impl PyAppProperties {
    fn text(&self, py: Python<'_>, field: AppTextField) -> Option<String> {
        let mut p = self
            .document
            .borrow(py)
            .inner
            .application_properties()?
            .clone();
        field(&mut p).clone()
    }
    fn set_text(&self, py: Python<'_>, field: AppTextField, value: Option<String>) -> PyResult<()> {
        let mut document = self.document.borrow_mut(py);
        let mut p = document
            .inner
            .application_properties()
            .cloned()
            .unwrap_or_default();
        if *field(&mut p) == value {
            return Ok(());
        }
        *field(&mut p) = value;
        document
            .inner
            .set_application_properties(p)
            .map_err(|e| docx_to_pyerr(py, e))
    }
}
#[pymethods]
impl PyAppProperties {
    /// Company name, or ``None``. Assignable text.
    #[getter]
    fn company(&self, py: Python<'_>) -> Option<String> {
        self.text(py, |p| &mut p.company)
    }
    #[setter]
    fn set_company(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |p| &mut p.company, value)
    }
    /// Manager name, or ``None``. Assignable text.
    #[getter]
    fn manager(&self, py: Python<'_>) -> Option<String> {
        self.text(py, |p| &mut p.manager)
    }
    #[setter]
    fn set_manager(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |p| &mut p.manager, value)
    }
    /// Name of the template the document is based on, or ``None``. Assignable text.
    #[getter]
    fn template(&self, py: Python<'_>) -> Option<String> {
        self.text(py, |p| &mut p.template)
    }
    #[setter]
    fn set_template(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |p| &mut p.template, value)
    }
    /// Name of the application that wrote the file, or ``None``. Assignable text.
    #[getter]
    fn application(&self, py: Python<'_>) -> Option<String> {
        self.text(py, |p| &mut p.application)
    }
    #[setter]
    fn set_application(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |p| &mut p.application, value)
    }
    /// Version of the application that wrote the file, as the file stores it (text), or ``None``. Assignable text.
    #[getter]
    fn application_version(&self, py: Python<'_>) -> Option<String> {
        self.text(py, |p| &mut p.application_version)
    }
    #[setter]
    fn set_application_version(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |p| &mut p.application_version, value)
    }
    /// Stored presentation format, or ``None``. Assignable text.
    #[getter]
    fn presentation_format(&self, py: Python<'_>) -> Option<String> {
        self.text(py, |p| &mut p.presentation_format)
    }
    #[setter]
    fn set_presentation_format(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |p| &mut p.presentation_format, value)
    }
    /// Page count the writing application stored, or ``None``. Read-only, and not recomputed from the content.
    #[getter]
    fn pages(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.pages)
    }
    /// Word count the writing application stored, or ``None``. Read-only, and not recomputed from the content;
    /// ``Document.word_count`` counts the current text.
    #[getter]
    fn words(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.words)
    }
    /// Character count the writing application stored, without spaces, or ``None``. Read-only, and not recomputed
    /// from the content.
    #[getter]
    fn characters(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.characters)
    }
    /// Character count the writing application stored, spaces included, or ``None``. Read-only, and not recomputed
    /// from the content.
    #[getter]
    fn characters_with_spaces(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.characters_with_spaces)
    }
    /// Line count the writing application stored, or ``None``. Read-only, and not recomputed from the content.
    #[getter]
    fn lines(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.lines)
    }
    /// Paragraph count the writing application stored, or ``None``. Read-only, and not recomputed from the content.
    #[getter]
    fn paragraphs(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.paragraphs)
    }
    /// Stored count of slides, or ``None``. Read-only; it belongs to presentations and is rarely set in a Word file.
    #[getter]
    fn slides(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.slides)
    }
    /// Stored count of notes, or ``None``. Read-only; it belongs to presentations and is rarely set in a Word file.
    #[getter]
    fn notes(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.notes)
    }
    /// Total editing time the writing application stored, or ``None``. Read-only, and not recomputed.
    #[getter]
    fn total_time(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.total_time)
    }
    /// Stored count of hidden slides, or ``None``. Read-only; it belongs to presentations and is rarely set in a Word
    /// file.
    #[getter]
    fn hidden_slides(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.hidden_slides)
    }
    /// Stored count of multimedia clips, or ``None``. Read-only; it belongs to presentations and is rarely set in a
    /// Word file.
    #[getter]
    fn multimedia_clips(&self, py: Python<'_>) -> Option<i32> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.multimedia_clips)
    }
    /// Stored flag for how a thumbnail is scaled or cropped, or ``None``. Read-only.
    #[getter]
    fn scale_crop(&self, py: Python<'_>) -> Option<bool> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.scale_crop)
    }
    /// Stored flag that the links are up to date, or ``None``. Read-only.
    #[getter]
    fn links_up_to_date(&self, py: Python<'_>) -> Option<bool> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.links_up_to_date)
    }
    /// Stored flag that the document is shared, or ``None``. Read-only.
    #[getter]
    fn shared_document(&self, py: Python<'_>) -> Option<bool> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.shared_document)
    }
    /// Stored flag that the hyperlinks were changed and need updating, or ``None``. Read-only.
    #[getter]
    fn hyperlinks_changed(&self, py: Python<'_>) -> Option<bool> {
        self.document
            .borrow(py)
            .inner
            .application_properties()
            .and_then(|p| p.hyperlinks_changed)
    }
}

type CoreField = fn(&mut oxoffice_docx::CoreProperties) -> &mut Option<String>;

impl PyCoreProperties {
    fn read(&self, py: Python<'_>, field: CoreField) -> Option<String> {
        let document = self.document.borrow(py);
        let mut properties = document.inner.core_properties()?.clone();
        field(&mut properties).take()
    }

    fn write(&self, py: Python<'_>, field: CoreField, value: Option<String>) -> PyResult<()> {
        let mut document = self.document.borrow_mut(py);
        let mut properties = document
            .inner
            .core_properties()
            .cloned()
            .unwrap_or_default();
        let value = value.filter(|value| !value.is_empty());
        if *field(&mut properties) == value {
            return Ok(());
        }
        *field(&mut properties) = value;
        document
            .inner
            .set_core_properties(properties)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    fn text(&self, py: Python<'_>, field: CoreField) -> String {
        self.read(py, field).unwrap_or_default()
    }

    fn set_text(&self, py: Python<'_>, field: CoreField, value: Option<String>) -> PyResult<()> {
        if value
            .as_deref()
            .is_some_and(|value| value.chars().count() > CORE_TEXT_LIMIT)
        {
            return Err(PyValueError::new_err(format!(
                "a core property holds at most {CORE_TEXT_LIMIT} characters"
            )));
        }
        self.write(py, field, value)
    }

    fn date(&self, py: Python<'_>, field: CoreField) -> PyResult<Option<Py<PyAny>>> {
        match self.read(py, field) {
            Some(value) => w3cdtf_to_datetime(py, &value),
            None => Ok(None),
        }
    }

    fn set_date(
        &self,
        py: Python<'_>,
        field: CoreField,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let value = value
            .filter(|value| !value.is_none())
            .map(datetime_to_w3cdtf)
            .transpose()?;
        self.write(py, field, value)
    }
}

#[pymethods]
impl PyCoreProperties {
    /// The author (``dc:creator``) as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""``
    /// removes it.
    #[getter]
    fn author(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.creator)
    }
    #[setter]
    fn set_author(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.creator, value)
    }
    /// The category as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it.
    #[getter]
    fn category(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.category)
    }
    #[setter]
    fn set_category(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.category, value)
    }
    /// The description (``dc:description``) as text, ``""`` when absent. At most 255 characters; assigning ``None``
    /// or ``""`` removes it.
    #[getter]
    fn comments(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.description)
    }
    #[setter]
    fn set_comments(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.description, value)
    }
    /// The content status as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes
    /// it.
    #[getter]
    fn content_status(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.content_status)
    }
    #[setter]
    fn set_content_status(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.content_status, value)
    }
    /// The creation time as a timezone-aware ``datetime`` in UTC, or ``None`` when absent. Assign a ``datetime`` (a
    /// naive one is taken as UTC) or ``None`` to remove it; any other type raises ``TypeError``.
    #[getter]
    fn created(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.date(py, |properties| &mut properties.created)
    }
    #[setter]
    fn set_created(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.set_date(py, |properties| &mut properties.created, value)
    }
    /// The identifier as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it.
    #[getter]
    fn identifier(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.identifier)
    }
    #[setter]
    fn set_identifier(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.identifier, value)
    }
    /// The keywords as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it.
    #[getter]
    fn keywords(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.keywords)
    }
    #[setter]
    fn set_keywords(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.keywords, value)
    }
    /// The language as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it.
    #[getter]
    fn language(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.language)
    }
    #[setter]
    fn set_language(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.language, value)
    }
    /// The name of the last person to modify the file, as text, ``""`` when absent. At most 255 characters; assigning
    /// ``None`` or ``""`` removes it.
    #[getter]
    fn last_modified_by(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.last_modified_by)
    }
    #[setter]
    fn set_last_modified_by(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.last_modified_by, value)
    }
    /// The time of the last print as a timezone-aware ``datetime`` in UTC, or ``None`` when absent. Assign a
    /// ``datetime`` or ``None``; any other type raises ``TypeError``.
    #[getter]
    fn last_printed(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.date(py, |properties| &mut properties.last_printed)
    }
    #[setter]
    fn set_last_printed(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.set_date(py, |properties| &mut properties.last_printed, value)
    }
    /// The last modification time as a timezone-aware ``datetime`` in UTC, or ``None`` when absent. Assign a
    /// ``datetime`` or ``None``; any other type raises ``TypeError``. The library does not update it by itself.
    #[getter]
    fn modified(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.date(py, |properties| &mut properties.modified)
    }
    #[setter]
    fn set_modified(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.set_date(py, |properties| &mut properties.modified, value)
    }
    /// The revision number as an ``int``, ``0`` when absent or unreadable. Assign an int of at least 1, or ``None``
    /// to remove it; a smaller value raises ``ValueError``.
    #[getter]
    fn revision(&self, py: Python<'_>) -> i64 {
        self.read(py, |properties| &mut properties.revision)
            .and_then(|value| value.trim().parse::<i64>().ok())
            .map_or(0, |value| value.max(0))
    }
    #[setter]
    fn set_revision(&self, py: Python<'_>, value: Option<i64>) -> PyResult<()> {
        if value.is_some_and(|value| value < 1) {
            return Err(PyValueError::new_err("revision must be a positive integer"));
        }
        self.write(
            py,
            |properties| &mut properties.revision,
            value.map(|value| value.to_string()),
        )
    }
    /// The subject as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it.
    #[getter]
    fn subject(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.subject)
    }
    #[setter]
    fn set_subject(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.subject, value)
    }
    /// The title as text, ``""`` when absent. At most 255 characters; a longer text raises ``ValueError``, and
    /// assigning ``None`` or ``""`` removes the title.
    #[getter]
    fn title(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.title)
    }
    #[setter]
    fn set_title(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.title, value)
    }
    /// The version as text, ``""`` when absent. At most 255 characters; assigning ``None`` or ``""`` removes it.
    #[getter]
    fn version(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.version)
    }
    #[setter]
    fn set_version(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.version, value)
    }
}
