//! Run positions and run ranges in the body.

use super::*;

/// An insertion point between two runs of a body paragraph, named by body index and run boundary.
#[pyclass(name = "RunPosition", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PyRunPosition {
    /// The direct body index of the paragraph, where a table or a block content control counts as one child.
    /// ``Document.find_content_index`` returns it.
    pub body_index: usize,
    /// The run boundary in the paragraph, counted over the runs that ``Paragraph.runs`` lists, those inside inline
    /// content controls and tracked insertions included.
    pub run_index: usize,
}

#[pymethods]
impl PyRunPosition {
    #[new]
    #[pyo3(signature = (*, body_index, run_index))]
    fn new(body_index: usize, run_index: usize) -> Self {
        Self {
            body_index,
            run_index,
        }
    }
}

impl From<PyRunPosition> for oxoffice_docx::RunPosition {
    fn from(value: PyRunPosition) -> Self {
        Self {
            body_index: value.body_index,
            run_index: value.run_index,
        }
    }
}

/// A range of runs in the body, half-open: ``start`` is included and ``end`` is excluded. It is what
/// ``Document.add_bookmark`` takes and what ``Bookmark.range`` returns.
#[pyclass(name = "RunRange", frozen, eq, skip_from_py_object)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PyRunRange {
    start: PyRunPosition,
    end: PyRunPosition,
}

#[pymethods]
impl PyRunRange {
    #[new]
    #[pyo3(signature = (*, start, end))]
    fn new(start: PyRef<'_, PyRunPosition>, end: PyRef<'_, PyRunPosition>) -> Self {
        Self {
            start: *start,
            end: *end,
        }
    }

    /// The ``RunPosition`` where the range starts, included.
    #[getter]
    fn start(&self) -> PyRunPosition {
        self.start
    }

    /// The ``RunPosition`` where the range ends, excluded.
    #[getter]
    fn end(&self) -> PyRunPosition {
        self.end
    }
}

impl From<PyRunRange> for oxoffice_docx::RunRange {
    fn from(value: PyRunRange) -> Self {
        Self {
            start: value.start.into(),
            end: value.end.into(),
        }
    }
}

impl From<oxoffice_docx::RunRange> for PyRunRange {
    fn from(value: oxoffice_docx::RunRange) -> Self {
        let position = |position: oxoffice_docx::RunPosition| PyRunPosition {
            body_index: position.body_index,
            run_index: position.run_index,
        };
        Self {
            start: position(value.start),
            end: position(value.end),
        }
    }
}
