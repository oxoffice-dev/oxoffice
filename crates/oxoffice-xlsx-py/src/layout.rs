//! The panes of a sheet, as a frozen snapshot.

use pyo3::prelude::*;

use oxoffice_xlsx::Panes;

/// How a view is divided: `kind` is `"frozen"` (`rows` and `columns` stay in
/// view, `top_left` is the first cell that scrolls) or `"split"` (`x` and
/// `y` points from the top-left of the window).
#[pyclass(
    name = "Panes",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyPanes {
    kind: &'static str,
    rows: Option<u32>,
    columns: Option<u32>,
    top_left: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
}

#[pymethods]
impl PyPanes {
    fn __repr__(&self) -> String {
        match self.kind {
            "frozen" => format!(
                "<Panes frozen {} rows, {} columns>",
                self.rows.unwrap_or(0),
                self.columns.unwrap_or(0)
            ),
            _ => format!(
                "<Panes split x={} y={}>",
                self.x.unwrap_or(0.0),
                self.y.unwrap_or(0.0)
            ),
        }
    }
}

impl From<Panes> for PyPanes {
    fn from(panes: Panes) -> Self {
        match panes {
            Panes::Frozen {
                rows,
                columns,
                top_left,
            } => PyPanes {
                kind: "frozen",
                rows: Some(rows),
                columns: Some(columns),
                top_left: Some(top_left.to_string()),
                x: None,
                y: None,
            },
            Panes::Split { x, y } => PyPanes {
                kind: "split",
                rows: None,
                columns: None,
                top_left: None,
                x: Some(x),
                y: Some(y),
            },
        }
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPanes>()?;
    Ok(())
}
