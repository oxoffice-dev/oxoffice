//! Rich text: the runs of a cell, and what `set_rich_text` takes.

use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyString, PyTuple};

use oxoffice_xlsx::{Color, RichRun};

use crate::style::PyFont;

/// A run of rich text: its text and the font parts it names, a part it
/// leaves out being not set (the cell's font shows). `RichRun(text, bold=True,
/// italic, underline, strike, vertical_align, font_name, font_size,
/// font_color)` makes one: `underline` is `True`, or `"single"`,
/// `"double"`, `"singleAccounting"`, `"doubleAccounting"`; `vertical_align`
/// is `"superscript"` or `"subscript"`; `font_color` is `"RRGGBB"`.
#[pyclass(
    name = "RichRun",
    module = "oxoffice.xlsx",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyRichRun {
    inner: RichRun,
}

impl From<&RichRun> for PyRichRun {
    fn from(inner: &RichRun) -> Self {
        PyRichRun {
            inner: inner.clone(),
        }
    }
}

/// The run of `text` the keys of `parts` describe: `bold`, `italic`,
/// `strike`, `underline`, `vertical_align`, `font_name`, `font_size`,
/// `font_color`, `family`, `charset`, `scheme`.
fn run_of(text: String, parts: Option<&Bound<'_, PyDict>>) -> PyResult<RichRun> {
    let mut run = RichRun::new(text);
    let Some(parts) = parts else {
        return Ok(run);
    };
    let font = &mut run.font;
    for (key, value) in parts.iter() {
        let key: String = key.extract()?;
        let text = |value: &Bound<'_, PyAny>| -> PyResult<String> {
            value
                .extract()
                .map_err(|_| PyTypeError::new_err(format!("{key} is a string")))
        };
        let whole = |value: &Bound<'_, PyAny>| -> PyResult<u32> {
            value
                .extract()
                .map_err(|_| PyTypeError::new_err(format!("{key} is a whole number")))
        };
        let flag = |value: &Bound<'_, PyAny>| -> PyResult<bool> {
            value
                .extract()
                .map_err(|_| PyTypeError::new_err(format!("{key} is True or False")))
        };
        match key.as_str() {
            "bold" => font.bold = flag(&value)?,
            "italic" => font.italic = flag(&value)?,
            "strike" => font.strike = flag(&value)?,
            "underline" => {
                font.underline = if value.is_instance_of::<PyString>() {
                    Some(text(&value)?)
                } else {
                    flag(&value)?.then(|| "single".to_owned())
                }
            }
            "vertical_align" => font.vertical_align = Some(text(&value)?),
            "font_name" => font.name = Some(text(&value)?),
            "font_size" => font.size = Some(crate::number_argument(&value, "font_size", "points")?),
            "font_color" => font.color = Some(Color::from_hex(&text(&value)?)),
            "family" => run.family = Some(whole(&value)?),
            "charset" => run.charset = Some(whole(&value)?),
            "scheme" => run.scheme = Some(text(&value)?),
            other => {
                return Err(PyTypeError::new_err(format!(
                    "{other} is not a part of a run: bold, italic, underline, strike, vertical_align, font_name, font_size, font_color, family, charset or scheme"
                )));
            }
        }
    }
    Ok(run)
}

#[pymethods]
impl PyRichRun {
    #[new]
    #[pyo3(signature = (text, **parts))]
    fn new(text: String, parts: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        Ok(PyRichRun {
            inner: run_of(text, parts)?,
        })
    }

    /// The text of the run.
    #[getter]
    fn text(&self) -> String {
        self.inner.text.clone()
    }

    /// The font parts the run names; ``color`` is as the file says it (``source`` ``"rgb"``, ``"theme"``..).
    #[getter]
    fn font(&self) -> PyFont {
        PyFont::from(&self.inner.font)
    }

    /// The font family (``2`` for a sans serif font such as Calibri), or ``None``.
    #[getter]
    fn family(&self) -> Option<u32> {
        self.inner.family
    }

    /// The character set (``1`` for the default one), or ``None``.
    #[getter]
    fn charset(&self) -> Option<u32> {
        self.inner.charset
    }

    /// The theme font the run follows (``"minor"`` the body font), or ``None``.
    #[getter]
    fn scheme(&self) -> Option<String> {
        self.inner.scheme.clone()
    }

    fn __repr__(&self) -> String {
        let parts = PyFont::from(&self.inner.font).parts();
        format!("<RichRun {:?}{}>", self.inner.text, parts.concat())
    }
}

/// The runs `value` lists: each a `RichRun`, a `str` (in the cell's font),
/// or a `(text, parts)` pair, `parts` a dict of the keys `RichRun` takes.
pub fn runs_argument(value: &Bound<'_, PyAny>) -> PyResult<Vec<RichRun>> {
    let wrong = || {
        PyTypeError::new_err("a run is a RichRun, a str, or a (text, {\"bold\": True, ...}) pair")
    };
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(
            "runs is a list of runs, not a str: for plain text use set_value",
        ));
    }
    value
        .try_iter()
        .map_err(|_| wrong())?
        .map(|run| {
            let run = run?;
            if let Ok(run) = run.cast::<PyRichRun>() {
                return Ok(run.get().inner.clone());
            }
            if let Ok(text) = run.extract::<String>() {
                return Ok(RichRun::new(text));
            }
            let pair = run.cast::<PyTuple>().map_err(|_| wrong())?;
            if pair.len() != 2 {
                return Err(wrong());
            }
            let parts = pair.get_item(1)?;
            let parts = parts.cast::<PyDict>().map_err(|_| wrong())?;
            run_of(pair.get_item(0)?.extract::<String>()?, Some(parts))
        })
        .collect()
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyRichRun>()?;
    Ok(())
}
