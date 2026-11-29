//! The document properties of a workbook, named as those of
//! `oxoffice.pptx.Presentation`: `core_properties`, `app_properties` and
//! `custom_properties`.

use oxoffice_py_support::core_properties::{
    CORE_TEXT_LIMIT, datetime_to_w3cdtf, valid_custom_filetime, w3cdtf_to_datetime,
};
use oxoffice_xlsx::{CustomProperty, CustomPropertyValue};
use pyo3::exceptions::{PyOverflowError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyFloat, PyInt, PyString, PyTuple};

use crate::{PyWorkbook, xlsx_to_pyerr};

type CoreField = fn(&mut oxoffice_xlsx::CoreProperties) -> &mut Option<String>;
type AppField = fn(&mut oxoffice_xlsx::AppProperties) -> &mut Option<String>;

/// The core properties of a workbook: text fields read as `""` when unset,
/// dates as aware UTC `datetime`s.
#[pyclass(name = "CoreProperties", module = "oxoffice.xlsx")]
pub struct PyCoreProperties {
    workbook: Py<PyWorkbook>,
}

impl PyCoreProperties {
    fn read(&self, py: Python<'_>, field: CoreField) -> Option<String> {
        let mut properties = self.workbook.borrow(py).inner.core_properties()?.clone();
        field(&mut properties).take()
    }

    fn write(&self, py: Python<'_>, field: CoreField, value: Option<String>) -> PyResult<()> {
        let mut workbook = self.workbook.borrow_mut(py);
        let mut properties = workbook
            .inner
            .core_properties()
            .cloned()
            .unwrap_or_default();
        let value = value.filter(|value| !value.is_empty());
        if *field(&mut properties) == value {
            return Ok(());
        }
        *field(&mut properties) = value;
        workbook
            .inner
            .set_core_properties(properties)
            .map_err(|error| xlsx_to_pyerr(py, error))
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

/// One text property and its setter, each through the field it names.
macro_rules! text_properties {
    ($($name:ident, $setter:ident => $field:ident;)*) => {
        #[pymethods]
        impl PyCoreProperties {
            $(
                #[getter]
                fn $name(&self, py: Python<'_>) -> String {
                    self.text(py, |properties| &mut properties.$field)
                }
                #[setter]
                fn $setter(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
                    self.set_text(py, |properties| &mut properties.$field, value)
                }
            )*

            #[getter]
            fn created(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
                self.date(py, |properties| &mut properties.created)
            }
            #[setter]
            fn set_created(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
                self.set_date(py, |properties| &mut properties.created, value)
            }
            #[getter]
            fn last_printed(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
                self.date(py, |properties| &mut properties.last_printed)
            }
            #[setter]
            fn set_last_printed(
                &self,
                py: Python<'_>,
                value: Option<&Bound<'_, PyAny>>,
            ) -> PyResult<()> {
                self.set_date(py, |properties| &mut properties.last_printed, value)
            }
            #[getter]
            fn modified(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
                self.date(py, |properties| &mut properties.modified)
            }
            #[setter]
            fn set_modified(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
                self.set_date(py, |properties| &mut properties.modified, value)
            }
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
        }
    };
}

text_properties! {
    author, set_author => creator;
    category, set_category => category;
    comments, set_comments => description;
    content_status, set_content_status => content_status;
    identifier, set_identifier => identifier;
    keywords, set_keywords => keywords;
    language, set_language => language;
    last_modified_by, set_last_modified_by => last_modified_by;
    subject, set_subject => subject;
    title, set_title => title;
    version, set_version => version;
}

/// The application properties of a workbook: what the producer wrote, and
/// the manager and the company, which can be set.
#[pyclass(name = "AppProperties", module = "oxoffice.xlsx")]
pub struct PyAppProperties {
    workbook: Py<PyWorkbook>,
}

impl PyAppProperties {
    fn read(&self, py: Python<'_>, field: AppField) -> Option<String> {
        let mut properties = self
            .workbook
            .borrow(py)
            .inner
            .application_properties()?
            .clone();
        field(&mut properties).take()
    }

    fn write(&self, py: Python<'_>, field: AppField, value: Option<String>) -> PyResult<()> {
        let mut workbook = self.workbook.borrow_mut(py);
        let mut properties = workbook
            .inner
            .application_properties()
            .cloned()
            .unwrap_or_default();
        let value = value.filter(|value| !value.is_empty());
        if *field(&mut properties) == value {
            return Ok(());
        }
        *field(&mut properties) = value;
        workbook
            .inner
            .set_application_properties(properties)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }
}

#[pymethods]
impl PyAppProperties {
    #[getter]
    fn template(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |properties| &mut properties.template)
    }
    #[getter]
    fn application(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |properties| &mut properties.application)
    }
    #[getter]
    fn application_version(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |properties| &mut properties.application_version)
    }
    #[getter]
    fn manager(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |properties| &mut properties.manager)
    }
    #[setter]
    fn set_manager(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |properties| &mut properties.manager, value)
    }
    #[getter]
    fn company(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |properties| &mut properties.company)
    }
    #[setter]
    fn set_company(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |properties| &mut properties.company, value)
    }
}

/// A date held by a custom property: a RFC 3339 text with its zone.
#[pyclass(name = "CustomFileTime", module = "oxoffice.xlsx", frozen, get_all)]
pub struct PyCustomFileTime {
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

/// One custom property: its name, identity, kind of value and value.
#[pyclass(name = "CustomProperty", module = "oxoffice.xlsx", frozen, get_all)]
pub struct PyCustomProperty {
    name: Option<String>,
    pid: i32,
    fmtid: String,
    kind: &'static str,
    value: Py<PyAny>,
}

fn custom_property_result(
    py: Python<'_>,
    property: &CustomProperty,
) -> PyResult<Py<PyCustomProperty>> {
    use CustomPropertyValue as Value;
    let (kind, value) = match &property.value {
        Value::Lpstr(v) => ("lpstr", v.clone().into_pyobject(py)?.into_any().unbind()),
        Value::Lpwstr(v) => ("lpwstr", v.clone().into_pyobject(py)?.into_any().unbind()),
        Value::I4(v) => ("i4", v.into_pyobject(py)?.into_any().unbind()),
        Value::R8(v) => ("r8", v.into_pyobject(py)?.into_any().unbind()),
        Value::Bool(v) => ("bool", v.into_pyobject(py)?.to_owned().into_any().unbind()),
        Value::FileTime(v) => (
            "filetime",
            Py::new(py, PyCustomFileTime { value: v.clone() })?.into_any(),
        ),
        Value::Empty => ("empty", py.None()),
        Value::Raw(v) => ("raw", PyBytes::new(py, v).into_any().unbind()),
    };
    Py::new(
        py,
        PyCustomProperty {
            name: property.name.clone(),
            pid: property.pid,
            fmtid: property.fmtid.clone(),
            kind,
            value,
        },
    )
}

/// The custom properties of a workbook, by name: a string, a number, a bool
/// or a date (`CustomFileTime`, or a `datetime`, taken as UTC when naive).
#[pyclass(name = "CustomProperties", module = "oxoffice.xlsx")]
pub struct PyCustomProperties {
    workbook: Py<PyWorkbook>,
}

#[pymethods]
impl PyCustomProperties {
    fn __len__(&self, py: Python<'_>) -> usize {
        self.workbook.borrow(py).inner.custom_properties().len()
    }

    fn get(&self, py: Python<'_>, name: &str) -> PyResult<Option<Py<PyCustomProperty>>> {
        self.workbook
            .borrow(py)
            .inner
            .custom_property(name)
            .map(|property| custom_property_result(py, property))
            .transpose()
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let values = self
            .workbook
            .borrow(py)
            .inner
            .custom_properties()
            .iter()
            .map(|property| custom_property_result(py, property))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)?
            .call_method0("__iter__")
            .map(Bound::unbind)
    }

    /// Sets the property `name`: a new one is appended, one that exists keeps
    /// its place, and a string keeps the kind of string it was.
    fn set(&self, py: Python<'_>, name: String, value: &Bound<'_, PyAny>) -> PyResult<()> {
        use CustomPropertyValue as Value;
        let mut workbook = self.workbook.borrow_mut(py);
        let existing = workbook.inner.custom_property(&name);
        let converted = if value.is_none() {
            Value::Empty
        } else if value.is_instance_of::<PyBool>() {
            Value::Bool(value.extract()?)
        } else if value.is_instance_of::<PyInt>() {
            Value::I4(value.extract::<i32>()?)
        } else if value.is_instance_of::<PyFloat>() {
            let number = value.extract::<f64>()?;
            if !number.is_finite() {
                return Err(PyValueError::new_err("custom float must be finite"));
            }
            Value::R8(number)
        } else if value.is_instance_of::<PyString>() {
            let text = value.extract::<String>()?;
            if existing.is_some_and(|property| matches!(property.value, Value::Lpstr(_))) {
                Value::Lpstr(text)
            } else {
                Value::Lpwstr(text)
            }
        } else if let Ok(filetime) = value.extract::<PyRef<'_, PyCustomFileTime>>() {
            Value::FileTime(filetime.value.clone())
        } else if value.is_instance(&py.import("datetime")?.getattr("datetime")?)? {
            Value::FileTime(datetime_to_w3cdtf(value)?)
        } else {
            return Err(PyTypeError::new_err(
                "custom value must be string, signed32 int, finite float, bool, CustomFileTime, datetime or None",
            ));
        };
        let (pid, fmtid) = if let Some(old) = existing {
            (old.pid, old.fmtid.clone())
        } else {
            let mut pid = 2i32;
            while workbook
                .inner
                .custom_properties()
                .iter()
                .any(|property| property.pid == pid)
            {
                pid = pid
                    .checked_add(1)
                    .ok_or_else(|| PyOverflowError::new_err("custom property PID exhausted"))?;
            }
            (pid, "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}".to_owned())
        };
        workbook
            .inner
            .set_custom_property(CustomProperty {
                fmtid,
                pid,
                name: Some(name),
                value: converted,
            })
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Removes the property `name`; one the workbook lacks is nothing to remove.
    fn delete(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        self.workbook
            .borrow_mut(py)
            .inner
            .remove_custom_property(name)
            .map(|_| ())
            .map_err(|error| xlsx_to_pyerr(py, error))
    }
}

pub(crate) fn core(slf: Py<PyWorkbook>, py: Python<'_>) -> PyResult<Py<PyCoreProperties>> {
    Py::new(py, PyCoreProperties { workbook: slf })
}

pub(crate) fn app(slf: Py<PyWorkbook>, py: Python<'_>) -> PyResult<Py<PyAppProperties>> {
    Py::new(py, PyAppProperties { workbook: slf })
}

pub(crate) fn custom(slf: Py<PyWorkbook>, py: Python<'_>) -> PyResult<Py<PyCustomProperties>> {
    Py::new(py, PyCustomProperties { workbook: slf })
}

/// Registers the property classes on `module`.
pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyCoreProperties>()?;
    module.add_class::<PyAppProperties>()?;
    module.add_class::<PyCustomFileTime>()?;
    module.add_class::<PyCustomProperty>()?;
    module.add_class::<PyCustomProperties>()?;
    Ok(())
}
