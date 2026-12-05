//! Frozen snapshots of the deterministic slide text layout, in points.

use pyo3::prelude::*;
use pyo3::types::PyTuple;

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyBoundingBox>()?;
    module.add_class::<PyTextLineLayout>()?;
    module.add_class::<PyTextFrameLayout>()?;
    module.add_class::<PyAutofitUpdate>()?;
    module.add_class::<PyAutofitRefreshResult>()?;
    module.add_class::<PyFitTrial>()?;
    module.add_class::<PyFitFrameReport>()?;
    module.add_class::<PyFitReport>()?;
    Ok(())
}

/// A rectangle on the slide, with ``x``, ``y``, ``width`` and ``height`` in points.
#[pyclass(name = "BoundingBox", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, Copy, PartialEq)]
pub struct PyBoundingBox {
    /// The left edge, in points.
    pub x: f64,
    /// The top edge, in points.
    pub y: f64,
    /// The width, in points.
    pub width: f64,
    /// The height, in points.
    pub height: f64,
}

/// One laid-out line of text: its paragraph, text, ``BoundingBox``, baseline and font size, in points.
#[pyclass(name = "TextLineLayout", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq)]
pub struct PyTextLineLayout {
    paragraph_index: usize,
    text: String,
    bounds: PyBoundingBox,
    baseline: f64,
    font_size: f64,
}

#[pymethods]
impl PyTextLineLayout {
    /// The zero-based paragraph of the shape the line belongs to.
    #[getter]
    fn paragraph_index(&self) -> usize {
        self.paragraph_index
    }

    /// The text drawn on the line (runs and fields), without the bullet marker.
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }

    /// The drawn extent of the line, bullet included, as a ``BoundingBox`` in points; its height is the line height.
    #[getter]
    fn bounds(&self) -> PyBoundingBox {
        self.bounds
    }

    /// The vertical position of the baseline, in points.
    #[getter]
    fn baseline(&self) -> f64 {
        self.baseline
    }

    /// The largest run size on the line after autofit scaling, in points.
    #[getter]
    fn font_size(&self) -> f64 {
        self.font_size
    }
}

/// The measured layout of one text frame: frame and usable boxes, font scale, height, overflow flag and the laid-out
/// ``TextLineLayout`` lines.
#[pyclass(name = "TextFrameLayout", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq)]
pub struct PyTextFrameLayout {
    slide_index: usize,
    shape_id: Option<u32>,
    name: Option<String>,
    autofit: &'static str,
    frame: PyBoundingBox,
    usable: PyBoundingBox,
    font_scale: f64,
    height: f64,
    overflow: bool,
    lines: Vec<PyTextLineLayout>,
    diagnostics: Vec<String>,
}

impl From<&oxoffice_pptx::TextFrameLayout> for PyTextFrameLayout {
    fn from(frame: &oxoffice_pptx::TextFrameLayout) -> Self {
        let layout = &frame.layout;
        Self {
            slide_index: frame.slide_index,
            diagnostics: frame
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect(),
            shape_id: frame.shape_id,
            name: frame.name.clone(),
            autofit: match frame.autofit {
                oxoffice_pptx::AutofitMode::None => "none",
                oxoffice_pptx::AutofitMode::Normal => "normal",
                oxoffice_pptx::AutofitMode::Shape => "shape",
            },
            frame: PyBoundingBox {
                x: layout.frame.x,
                y: layout.frame.y,
                width: layout.frame.width,
                height: layout.frame.height,
            },
            usable: PyBoundingBox {
                x: layout.usable.x,
                y: layout.usable.y,
                width: layout.usable.width,
                height: layout.usable.height,
            },
            font_scale: layout.font_scale,
            height: layout.height,
            overflow: layout.overflow,
            lines: layout
                .lines
                .iter()
                .map(|line| PyTextLineLayout {
                    paragraph_index: line.paragraph_index,
                    text: line.text.clone(),
                    bounds: PyBoundingBox {
                        x: line.bounds.x,
                        y: line.bounds.y,
                        width: line.bounds.width,
                        height: line.bounds.height,
                    },
                    baseline: line.baseline,
                    font_size: line.font_size,
                })
                .collect(),
        }
    }
}

#[pymethods]
impl PyTextFrameLayout {
    /// What the measure of this shape approximated, one message each, as a tuple of ``str``.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.diagnostics)
    }

    /// The zero-based index of the slide the shape is on.
    #[getter]
    fn slide_index(&self) -> usize {
        self.slide_index
    }

    /// The id of the shape, or ``None``.
    #[getter]
    fn shape_id(&self) -> Option<u32> {
        self.shape_id
    }

    /// The name of the shape, or ``None``.
    #[getter]
    fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The autofit mode in effect after placeholder inheritance: ``"none"``, ``"normal"`` (shrink text) or
    /// ``"shape"`` (resize shape).
    #[getter]
    fn autofit(&self) -> &'static str {
        self.autofit
    }

    /// The frame of the shape, as a ``BoundingBox`` in points.
    #[getter]
    fn frame(&self) -> PyBoundingBox {
        self.frame
    }

    /// The text rectangle minus insets and scaled by ``width_factor``, where lines wrap, as a ``BoundingBox`` in
    /// points.
    #[getter]
    fn usable(&self) -> PyBoundingBox {
        self.usable
    }

    /// The normal-autofit font scale the renderer applied, ``1.0`` when none.
    #[getter]
    fn font_scale(&self) -> f64 {
        self.font_scale
    }

    /// The height of the laid-out text, paragraph spacing included, in points; compare with ``usable.height``.
    #[getter]
    fn height(&self) -> f64 {
        self.height
    }

    /// Whether the text misses ``usable`` by the test normal autofit applies.
    #[getter]
    fn overflow(&self) -> bool {
        self.overflow
    }

    /// Every laid-out line in paragraph order, after anchoring, as a tuple of ``TextLineLayout``.
    #[getter]
    fn lines<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.lines.iter().cloned())
    }
}

/// Historical snapshot, never a mutable native owner selector.
#[pyclass(name = "AutofitUpdate", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq)]
pub struct PyAutofitUpdate {
    /// The name of the part that holds the text, for example ``/ppt/slides/slide1.xml``.
    #[pyo3(get)]
    owner_part: String,
    /// The position of the shape in the shape tree of that part, as the indexes from the root down; shape ids are not selectors.
    #[pyo3(get)]
    child_path: Vec<usize>,
    /// The name of the shape, or ``None``.
    #[pyo3(get)]
    name: Option<String>,
    /// What holds the text: ``"slide"``, ``"layout"``, ``"master"``, ``"notes-slide"``, or another label for text that cannot be fitted.
    #[pyo3(get)]
    owner_kind: String,
    /// The zero-based slide index, or ``None`` when the text is not on a slide or a notes page.
    #[pyo3(get)]
    slide_index: Option<usize>,
    /// The id of the shape, or ``None``.
    #[pyo3(get)]
    shape_id: Option<u32>,
    /// The ``(row, column)`` of the table cell, or ``None`` for a shape.
    #[pyo3(get)]
    cell: Option<(usize, usize)>,
    /// The autofit mode of the text: ``"none"``, ``"normal"`` or ``"shape"``.
    #[pyo3(get)]
    mode: &'static str,
    /// What happened: ``"updated"``, ``"unchanged"``, ``"empty"`` (no text), ``"unsupported"`` or ``"unfit"``.
    #[pyo3(get)]
    status: String,
    /// The stored normal-autofit font scale, in thousandths of a percent (``92500`` is 92.5 %), or ``None``.
    #[pyo3(get)]
    font_scale: Option<u32>,
    /// The stored normal-autofit line spacing reduction, in thousandths of a percent, or ``None``.
    #[pyo3(get)]
    line_spacing_reduction: Option<u32>,
    /// The font size in whole points chosen by a fit, or ``None``.
    #[pyo3(get)]
    point_size: Option<u16>,
    /// The bounds of the shape before, as ``(x, y, width, height)`` in EMU.
    #[pyo3(get)]
    old_bounds: (i64, i64, i64, i64),
    /// The bounds of the shape after, as ``(x, y, width, height)`` in EMU.
    #[pyo3(get)]
    new_bounds: (i64, i64, i64, i64),
    /// Whether the update changed the file.
    #[pyo3(get)]
    changed: bool,

    diagnostics: Vec<String>,
}

impl From<&oxoffice_pptx::AutofitUpdate> for PyAutofitUpdate {
    fn from(update: &oxoffice_pptx::AutofitUpdate) -> Self {
        Self {
            owner_part: update.location.owner_part.clone(),
            child_path: update.location.child_path.clone(),
            name: update.name.clone(),
            owner_kind: update.owner_kind.clone(),
            slide_index: update.slide_index,
            shape_id: update.shape_id,
            cell: update.location.cell,
            mode: match update.mode {
                oxoffice_pptx::AutofitMode::None => "none",
                oxoffice_pptx::AutofitMode::Normal => "normal",
                oxoffice_pptx::AutofitMode::Shape => "shape",
            },
            status: update.status.clone(),
            font_scale: update.font_scale,
            line_spacing_reduction: update.line_spacing_reduction,
            point_size: update.point_size,
            old_bounds: update.old_bounds,
            new_bounds: update.new_bounds,
            changed: update.changed,
            diagnostics: update
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect(),
        }
    }
}

#[pymethods]
impl PyAutofitUpdate {
    /// What the update approximated, one message each, as a tuple of ``str``.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.diagnostics)
    }
}

/// The result of refreshing the stored autofit scales: one ``AutofitUpdate`` per frame, the diagnostics and whether
/// the file changed.
#[pyclass(name = "AutofitRefreshResult", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq)]
pub struct PyAutofitRefreshResult {
    updates: Vec<PyAutofitUpdate>,
    diagnostics: Vec<String>,
    changed: bool,
}

impl From<&oxoffice_pptx::AutofitRefreshResult> for PyAutofitRefreshResult {
    fn from(result: &oxoffice_pptx::AutofitRefreshResult) -> Self {
        Self {
            updates: result.updates.iter().map(PyAutofitUpdate::from).collect(),
            diagnostics: result
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect(),
            changed: result.changed,
        }
    }
}

#[pymethods]
impl PyAutofitRefreshResult {
    /// One ``AutofitUpdate`` per text owner, as a tuple.
    #[getter]
    fn updates<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.updates.iter().cloned())
    }
    /// What the refresh approximated, one message each, as a tuple of ``str``.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.diagnostics)
    }
    /// Whether the refresh changed any text owner.
    #[getter]
    fn changed(&self) -> bool {
        self.changed
    }
}

/// One shared solver trial. Dimensions and heights are in points.
#[pyclass(name = "FitTrial", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq)]
pub struct PyFitTrial {
    /// The usable text rectangle of the trial, as a ``BoundingBox`` in points.
    usable: PyBoundingBox,
    /// The height of the laid-out text in points.
    physical_height: f64,
    /// The height of the lines by their advance, in points.
    line_advance_height: f64,
    /// The font scale of the trial, ``1.0`` for the full size.
    font_scale: f64,
    /// Whether the shaped lines fit the available width.
    width_fits: bool,
    /// Whether the text fits the usable rectangle.
    fits: bool,
}

/// Read-only physical owner facts from the common native fit provider.
#[pyclass(name = "FitFrameReport", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq)]
pub struct PyFitFrameReport {
    /// The ``AutofitUpdate`` that describes the text owner.
    update: PyAutofitUpdate,
    /// The slide or notes page the measure was made in, as a label.
    context: String,
    /// Whether the text overflows its frame at the stored scale.
    overflow: bool,
    /// The font scale that would make it fit, in thousandths of a percent, or ``None``.
    needed_scale: Option<u32>,
    /// The line spacing reduction that would make it fit, in thousandths of a percent, or ``None``.
    needed_reduction: Option<u32>,
    /// The font scale measured now (``1.0`` is full size), or ``None`` when the text was not measured.
    measured_font_scale: Option<f64>,
    /// The line spacing reduction in force (a fraction), or ``None`` when the text was not measured.
    current_line_spacing_reduction: Option<f64>,
    /// The ``FitTrial`` with every font size rounded to whole points at the needed scale, as an editor that writes
    /// sizes would lay it out; ``None`` when no scale is needed.
    quantized_trial: Option<PyFitTrial>,
    /// The ``FitTrial`` as the renderer draws the needed scale once stored in the file (fractional sizes); ``None``
    /// when no scale is needed.
    persisted_trial: Option<PyFitTrial>,
}

/// The result of a text fit check: one ``FitFrameReport`` per text frame, and the diagnostics.
#[pyclass(name = "FitReport", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq)]
pub struct PyFitReport {
    frames: Vec<PyFitFrameReport>,
    diagnostics: Vec<String>,
}

impl From<&oxoffice_pptx::FitReport> for PyFitReport {
    fn from(report: &oxoffice_pptx::FitReport) -> Self {
        Self {
            frames: report
                .frames
                .iter()
                .map(|frame| PyFitFrameReport {
                    update: PyAutofitUpdate::from(&frame.update),
                    context: frame.context.clone(),
                    overflow: frame.overflow,
                    needed_scale: frame.needed_scale,
                    needed_reduction: frame.needed_reduction,
                    measured_font_scale: frame.measured_font_scale,
                    current_line_spacing_reduction: frame.current_line_spacing_reduction,
                    quantized_trial: frame.quantized_trial.as_ref().map(|trial| PyFitTrial {
                        usable: PyBoundingBox {
                            x: trial.usable.x,
                            y: trial.usable.y,
                            width: trial.usable.width,
                            height: trial.usable.height,
                        },
                        physical_height: trial.physical_height,
                        line_advance_height: trial.line_advance_height,
                        font_scale: trial.font_scale,
                        width_fits: trial.width_fits,
                        fits: trial.fits,
                    }),
                    persisted_trial: frame.persisted_trial.as_ref().map(|trial| PyFitTrial {
                        usable: PyBoundingBox {
                            x: trial.usable.x,
                            y: trial.usable.y,
                            width: trial.usable.width,
                            height: trial.usable.height,
                        },
                        physical_height: trial.physical_height,
                        line_advance_height: trial.line_advance_height,
                        font_scale: trial.font_scale,
                        width_fits: trial.width_fits,
                        fits: trial.fits,
                    }),
                })
                .collect(),
            diagnostics: report
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect(),
        }
    }
}

#[pymethods]
impl PyFitReport {
    /// One ``FitFrameReport`` per text frame measured, as a tuple.
    #[getter]
    fn frames<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.frames.iter().cloned())
    }
    /// What the measure approximated, one message each, as a tuple of ``str``.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.diagnostics)
    }
}
