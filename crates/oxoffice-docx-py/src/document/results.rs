//! Results of rendering, layout, comparison and field updates.

use super::*;

/// One difference that ``Document.compare`` could not turn into a tracked change and left as in the original
/// document. ``Document.compare`` returns a tuple of them.
#[pyclass(
    name = "ComparisonDiagnostic",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyComparisonDiagnostic {
    /// Where in the document the difference was found.
    pub location: String,
    /// What was left as it was. The text starts with a stable prefix naming the difference: ``formatting differs``
    /// for formatting that cannot be revised, or ``content-control <name> differs`` for a content control's ``tag``,
    /// ``alias``, ``lock``, ``placeholder`` or ``docPartGallery``.
    pub message: String,
}

#[pymethods]
impl PyComparisonDiagnostic {
    #[new]
    #[pyo3(signature = (*, location, message))]
    fn new(location: String, message: String) -> Self {
        Self { location, message }
    }

    fn __str__(&self) -> String {
        format!("{}: {}", self.location, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "ComparisonDiagnostic(location={:?}, message={:?})",
            self.location, self.message
        )
    }
}

/// One report of a lossy step in lowering a page to SVG, in ``SvgRenderResult.diagnostics``.
#[pyclass(name = "SvgDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PySvgDiagnostic {
    /// Where in the layout the fallback or omission happened.
    pub path: String,
    /// What needed a fallback or was left out, as a stable description.
    pub message: String,
}

#[pymethods]
impl PySvgDiagnostic {
    #[new]
    #[pyo3(signature = (*, path, message))]
    fn new(path: String, message: String) -> Self {
        Self { path, message }
    }

    fn __str__(&self) -> String {
        format!("{}: {}", self.path, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "SvgDiagnostic(path={:?}, message={:?})",
            self.path, self.message
        )
    }
}

#[pymethods]
impl PySvgRenderResult {
    #[new]
    #[pyo3(signature = (*, svg, diagnostics))]
    fn new(svg: String, diagnostics: Vec<PyRef<'_, PySvgDiagnostic>>) -> Self {
        Self {
            svg,
            diagnostics: diagnostics
                .iter()
                .map(|diagnostic| (**diagnostic).clone())
                .collect(),
        }
    }

    /// The page as one self-contained SVG document, a string.
    #[getter]
    fn svg(&self) -> &str {
        &self.svg
    }

    /// A tuple of ``SvgDiagnostic``, one for each lossy conversion, in order. Empty when there was none.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}

/// A rectangle on a page, in points, with its origin at the top-left corner of the page. It is the ``bounds`` of a
/// ``LayoutFragment``.
#[pyclass(name = "BoundingBox", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, Copy, PartialEq)]
pub struct PyBoundingBox {
    /// Horizontal position of the box's left edge, in points from the left edge of the page.
    pub x: f64,
    /// Vertical position of the box's top edge, in points from the top edge of the page.
    pub y: f64,
    /// Width of the box, in points.
    pub width: f64,
    /// Height of the box, in points.
    pub height: f64,
}

#[pymethods]
impl PyBoundingBox {
    #[new]
    #[pyo3(signature = (*, x, y, width, height))]
    fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

#[pymethods]
impl PyLayoutFragment {
    #[new]
    #[pyo3(signature = (*, body_index, physical_page, displayed_page, bounds))]
    fn new(
        body_index: usize,
        physical_page: usize,
        displayed_page: usize,
        bounds: PyRef<'_, PyBoundingBox>,
    ) -> Self {
        Self {
            body_index,
            physical_page,
            displayed_page,
            bounds: *bounds,
        }
    }

    /// The direct body index of the block this fragment belongs to.
    #[getter]
    fn body_index(&self) -> usize {
        self.body_index
    }

    /// The one-based number of the page the fragment is on, counting every page from the start of the document.
    #[getter]
    fn physical_page(&self) -> usize {
        self.physical_page
    }

    /// The page number shown on the page the fragment is on, after section restarts and number formats.
    #[getter]
    fn displayed_page(&self) -> usize {
        self.displayed_page
    }

    /// The ``BoundingBox`` of the fragment on its page, in points.
    #[getter]
    fn bounds(&self) -> PyBoundingBox {
        self.bounds
    }
}

/// The size and numbers of one page, as ``Document.layout_page`` returns it. Read-only snapshot data.
#[pyclass(name = "LayoutPage", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, Copy, PartialEq)]
pub struct PyLayoutPage {
    /// The one-based physical number of the page, counting every page from the start of the document.
    pub page_number: usize,
    /// The page number shown on the page, after section restarts.
    pub displayed_page_number: usize,
    /// Width of the page, in points.
    pub width: f64,
    /// Height of the page, in points.
    pub height: f64,
}

#[pymethods]
impl PyLayoutPage {
    #[new]
    #[pyo3(signature = (*, page_number, displayed_page_number, width, height))]
    fn new(page_number: usize, displayed_page_number: usize, width: f64, height: f64) -> Self {
        Self {
            page_number,
            displayed_page_number,
            width,
            height,
        }
    }
}

#[pymethods]
impl PyTocRebuildReport {
    #[new]
    #[pyo3(signature = (*, entry_count, bookmark_count, diagnostics))]
    fn new(entry_count: usize, bookmark_count: usize, diagnostics: Vec<String>) -> Self {
        Self {
            entry_count,
            bookmark_count,
            diagnostics,
        }
    }

    /// The number of entries written into the tables of contents. It is 0 when the document has no table of contents.
    #[getter]
    fn entry_count(&self) -> usize {
        self.entry_count
    }

    /// The number of bookmarks the rebuild wrote for the entries to point at. It is 0 when the entries need none.
    #[getter]
    fn bookmark_count(&self) -> usize {
        self.bookmark_count
    }

    /// A tuple of strings, one for each field kept as it was that raised a diagnostic.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.diagnostics)
    }

    /// The number of diagnostics, the length of ``diagnostics``.
    #[getter]
    fn diagnostic_count(&self) -> usize {
        self.diagnostics.len()
    }
}

#[pymethods]
impl PyLayoutBackedFieldUpdateReport {
    #[new]
    #[pyo3(signature = (*, page_fields, num_pages_fields, page_reference_fields, diagnostics, section_fields=0, section_pages_fields=0))]
    fn new(
        page_fields: usize,
        num_pages_fields: usize,
        page_reference_fields: usize,
        diagnostics: Vec<String>,
        section_fields: usize,
        section_pages_fields: usize,
    ) -> Self {
        Self {
            page_fields,
            num_pages_fields,
            page_reference_fields,
            section_fields,
            section_pages_fields,
            diagnostics,
        }
    }

    /// How many PAGE field caches were written.
    #[getter]
    fn page_fields(&self) -> usize {
        self.page_fields
    }

    /// How many NUMPAGES field caches were written.
    #[getter]
    fn num_pages_fields(&self) -> usize {
        self.num_pages_fields
    }

    /// How many PAGEREF field caches were written.
    #[getter]
    fn page_reference_fields(&self) -> usize {
        self.page_reference_fields
    }

    /// How many SECTION field caches were written.
    #[getter]
    fn section_fields(&self) -> usize {
        self.section_fields
    }

    /// How many SECTIONPAGES field caches were written.
    #[getter]
    fn section_pages_fields(&self) -> usize {
        self.section_pages_fields
    }

    /// The number of field caches written in all, the sum of the five counts.
    #[getter]
    fn updated_count(&self) -> usize {
        self.page_fields
            + self.num_pages_fields
            + self.page_reference_fields
            + self.section_fields
            + self.section_pages_fields
    }

    /// A tuple of strings, one for each layout diagnostic, such as a font that was substituted.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.diagnostics)
    }

    /// The number of diagnostics, the length of ``diagnostics``.
    #[getter]
    fn diagnostic_count(&self) -> usize {
        self.diagnostics.len()
    }
}
