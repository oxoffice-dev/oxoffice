//! The resolved style of a cell, as frozen snapshots.

use pyo3::prelude::*;

use oxoffice_xlsx::{Alignment, Border, BorderSide, Color, Fill, Font, ResolvedStyle};

/// A colour of a style resolved to RGB, with where it comes from.
#[pyclass(
    name = "Color",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyColor {
    /// ``"RRGGBB"``, ``None`` for an automatic colour or one that cannot be resolved.
    rgb: Option<String>,
    /// Where the colour comes from: ``"rgb"``, ``"theme"``, ``"indexed"`` or ``"auto"``; ``rgb`` is resolved whatever it is.
    source: &'static str,
    /// The theme index (0 ``lt1``, 1 ``dk1``, 2 ``lt2``, 3 ``dk2``, 4-9 accents, 10-11 links) or palette index.
    index: Option<u32>,
    /// -1.0 (black) to 1.0 (white), already applied to ``rgb``.
    tint: f64,
}

#[pymethods]
impl PyColor {
    fn __repr__(&self) -> String {
        format!(
            "<Color {} from {}>",
            self.rgb.as_deref().unwrap_or("auto"),
            self.source
        )
    }
}

fn color(color: &Option<Color>) -> Option<PyColor> {
    color.as_ref().map(|color| PyColor {
        rgb: color.rgb.clone(),
        source: color.source.kind(),
        index: color.source.index(),
        tint: color.tint,
    })
}

/// The font of a style.
#[pyclass(
    name = "Font",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyFont {
    /// The font name (``"Calibri"``), ``None`` when the font writes none.
    name: Option<String>,
    /// In points.
    size: Option<f64>,
    /// Whether the font is bold.
    bold: bool,
    /// Whether the font is italic.
    italic: bool,
    /// ``"single"``, ``"double"``, ``"singleAccounting"`` or ``"doubleAccounting"``.
    underline: Option<String>,
    /// Whether the text is struck through.
    strike: bool,
    /// ``"superscript"`` or ``"subscript"``, else ``None``.
    vertical_align: Option<String>,
    /// The colour of the text, ``None`` when the font writes none.
    color: Option<PyColor>,
}

#[pymethods]
impl PyFont {
    fn __repr__(&self) -> String {
        format!("<Font{}>", self.parts().concat())
    }
}

impl PyFont {
    /// The parts the font sets, each led by a space: what its repr, and a
    /// rich text run's, list.
    pub(crate) fn parts(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if let Some(name) = &self.name {
            parts.push(format!(" name={name:?}"));
        }
        if let Some(size) = self.size {
            parts.push(format!(" size={size}"));
        }
        for (set, word) in [
            (self.bold, "bold"),
            (self.italic, "italic"),
            (self.strike, "strike"),
        ] {
            if set {
                parts.push(format!(" {word}"));
            }
        }
        if let Some(underline) = &self.underline {
            parts.push(format!(" underline={underline}"));
        }
        if let Some(align) = &self.vertical_align {
            parts.push(format!(" vertical_align={align}"));
        }
        if let Some(color) = &self.color {
            parts.push(format!(" color={}", color.rgb.as_deref().unwrap_or("auto")));
        }
        parts
    }
}

impl From<&Font> for PyFont {
    fn from(font: &Font) -> Self {
        PyFont {
            name: font.name.clone(),
            size: font.size,
            bold: font.bold,
            italic: font.italic,
            underline: font.underline.clone(),
            strike: font.strike,
            vertical_align: font.vertical_align.clone(),
            color: color(&font.color),
        }
    }
}

/// A stop of a gradient fill.
#[pyclass(
    name = "GradientStop",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyGradientStop {
    /// Where the stop sits along the gradient, 0.0 to 1.0.
    position: f64,
    /// The colour at the stop, ``None`` when it writes none.
    color: Option<PyColor>,
}

/// A pattern fill (``kind == "pattern"``) or a gradient (``kind == "gradient"``).
#[pyclass(
    name = "Fill",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyFill {
    /// ``"pattern"`` for a pattern or solid fill, ``"gradient"`` for a gradient.
    kind: &'static str,
    /// ``"none"``, ``"solid"``, ``"gray125"``...; ``None`` for a gradient.
    pattern: Option<String>,
    /// The colour of a pattern (the colour of a solid fill), ``None`` for a gradient or when not set.
    foreground: Option<PyColor>,
    /// The background colour behind a pattern, ``None`` for a gradient or when not set.
    background: Option<PyColor>,
    /// ``"linear"`` or ``"path"`` for a gradient, ``None`` for a pattern.
    gradient_type: Option<String>,
    /// The angle of a linear gradient in degrees; 0 for a pattern.
    degree: f64,
    /// The left edge of a path gradient's focus, 0.0 to 1.0.
    left: f64,
    /// The right edge of a path gradient's focus, 0.0 to 1.0.
    right: f64,
    /// The top edge of a path gradient's focus, 0.0 to 1.0.
    top: f64,
    /// The bottom edge of a path gradient's focus, 0.0 to 1.0.
    bottom: f64,
    /// The colour stops of a gradient, as ``GradientStop``; ``[]`` for a pattern.
    stops: Vec<PyGradientStop>,
}

impl From<&Fill> for PyFill {
    fn from(fill: &Fill) -> Self {
        match fill {
            Fill::Pattern {
                pattern,
                foreground,
                background,
            } => PyFill {
                kind: "pattern",
                pattern: Some(pattern.clone()),
                foreground: color(foreground),
                background: color(background),
                gradient_type: None,
                degree: 0.0,
                left: 0.0,
                right: 0.0,
                top: 0.0,
                bottom: 0.0,
                stops: Vec::new(),
            },
            Fill::Gradient {
                kind,
                degree,
                left,
                right,
                top,
                bottom,
                stops,
            } => PyFill {
                kind: "gradient",
                pattern: None,
                foreground: None,
                background: None,
                gradient_type: Some(kind.clone()),
                degree: *degree,
                left: *left,
                right: *right,
                top: *top,
                bottom: *bottom,
                stops: stops
                    .iter()
                    .map(|stop| PyGradientStop {
                        position: stop.position,
                        color: color(&stop.color),
                    })
                    .collect(),
            },
        }
    }
}

/// A side of a border.
#[pyclass(
    name = "BorderSide",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyBorderSide {
    /// ``"none"``, ``"thin"``, ``"medium"``, ``"double"``...
    style: String,
    /// The colour of the line, ``None`` when the side writes none (automatic).
    color: Option<PyColor>,
}

impl From<&BorderSide> for PyBorderSide {
    fn from(side: &BorderSide) -> Self {
        PyBorderSide {
            style: side.style.clone(),
            color: color(&side.color),
        }
    }
}

/// The borders of a style.
#[pyclass(
    name = "Border",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyBorder {
    /// The left side.
    left: PyBorderSide,
    /// The right side.
    right: PyBorderSide,
    /// The top side.
    top: PyBorderSide,
    /// The bottom side.
    bottom: PyBorderSide,
    /// The diagonal line; ``diagonal_up`` and ``diagonal_down`` tell which of the two it draws.
    diagonal: PyBorderSide,
    /// Whether the diagonal rises from the bottom left to the top right.
    diagonal_up: bool,
    /// Whether the diagonal falls from the top left to the bottom right.
    diagonal_down: bool,
}

impl From<&Border> for PyBorder {
    fn from(border: &Border) -> Self {
        PyBorder {
            left: (&border.left).into(),
            right: (&border.right).into(),
            top: (&border.top).into(),
            bottom: (&border.bottom).into(),
            diagonal: (&border.diagonal).into(),
            diagonal_up: border.diagonal_up,
            diagonal_down: border.diagonal_down,
        }
    }
}

/// The alignment of a style.
#[pyclass(
    name = "Alignment",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyAlignment {
    /// ``"general"``, ``"left"``, ``"center"``, ``"right"``, ``"fill"``, ``"justify"``...
    horizontal: String,
    /// ``"top"``, ``"center"``, ``"bottom"``, ``"justify"`` or ``"distributed"``.
    vertical: String,
    /// Whether a long text wraps onto several lines in the cell.
    wrap_text: bool,
    /// Whether the text shrinks to fit the width of the cell.
    shrink_to_fit: bool,
    /// The indent in steps of three spaces, 0 for none.
    indent: u32,
    /// Degrees: 0-90 counterclockwise, 91-180 clockwise (90 less), 255 for vertical text.
    text_rotation: u32,
    /// 0 from the content, 1 left to right, 2 right to left.
    reading_order: u32,
}

impl From<&Alignment> for PyAlignment {
    fn from(alignment: &Alignment) -> Self {
        PyAlignment {
            horizontal: alignment.horizontal.clone(),
            vertical: alignment.vertical.clone(),
            wrap_text: alignment.wrap_text,
            shrink_to_fit: alignment.shrink_to_fit,
            indent: alignment.indent,
            text_rotation: alignment.text_rotation,
            reading_order: alignment.reading_order,
        }
    }
}

/// The protection of a style.
#[pyclass(
    name = "Protection",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyProtection {
    /// Whether the cell is locked (it takes effect when the sheet is protected).
    locked: bool,
    /// Whether the formula is hidden in the formula bar (it takes effect when the sheet is protected).
    hidden: bool,
}

/// The style of a cell, resolved: the theme and indexed colours turned into RGB.
///
/// Read it by property path: ``cell.style.font.size``, ``.font.bold``, ``.font.color.rgb``, ``.fill.foreground.rgb``
/// (a solid fill's colour, ``.fill.pattern`` says ``"solid"``), ``.border.bottom.style``, ``.border.bottom.color.rgb``,
/// ``.alignment.horizontal``, ``.alignment.wrap_text``, ``.protection.locked``. A style is not a dict
/// (``style["font"]`` raises ``TypeError``): ``to_dict()`` gives the record ``oxoffice xlsx cells --json`` prints.
#[pyclass(
    name = "Style",
    module = "oxoffice.xlsx",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyStyle {
    /// The number format code (``"General"``, ``"#,##0.00"``).
    #[pyo3(get)]
    number_format: String,
    /// The font.
    #[pyo3(get)]
    font: PyFont,
    /// ``True`` when ``font.size`` is the workbook's first font's because the cell's font writes no ``sz``
    /// (Google Sheets' fonts); ``False`` when the font writes its size. ``font.size`` reads the same either way.
    #[pyo3(get)]
    font_size_inherited: bool,
    /// The fill.
    #[pyo3(get)]
    fill: PyFill,
    /// The borders.
    #[pyo3(get)]
    border: PyBorder,
    /// The alignment.
    #[pyo3(get)]
    alignment: PyAlignment,
    /// The protection.
    #[pyo3(get)]
    protection: PyProtection,
    /// The name of the cell style the record follows (``"Normal"``).
    #[pyo3(get)]
    style_name: Option<String>,
    /// What `to_dict` builds its records from.
    resolved: ResolvedStyle,
}

#[pymethods]
impl PyStyle {
    /// The style as a dict, the ``style`` object of ``oxoffice xlsx cells --json`` (nested ``font``, ``fill``,
    /// ``border``, ``alignment``, ``protection``, colours as ``{"rgb", "source", "index", "tint"}``).
    ///
    /// ``compact=True`` gives the flat record of ``cells --json --compact``: only the parts that differ from the
    /// default, under the keyword names of ``Worksheet.set_style`` (``font_name`` and ``font_size`` always;
    /// ``bold``, ``italic``, ``underline``, ``strike``, ``font_vertical_align``, ``font_color`` ``"RRGGBB"`` (left out
    /// when it is the theme's text colour, ``theme`` 1 untinted: the round trip assumes the workbook's Normal font has it), ``fill`` ``"RRGGBB"`` for a solid fill, ``number_format`` unless
    /// ``"General"``, ``horizontal``, ``vertical``, ``indent``, ``wrap_text``, ``shrink_to_fit``, ``text_rotation``,
    /// ``reading_order``, ``border`` with ``border_color`` (the four sides when they are alike), else ``border_left`` ...
    /// ``border_bottom``, and ``border_diagonal``, each with ``border_<side>_color``, ``border_diagonal_up`` / ``_down``, ``locked`` (when false), ``hidden`` (when true)), so that
    /// ``ws.set_style(range, **record)`` writes it back when it is made of those parts. What ``set_style`` cannot
    /// write is told under a key of its own: ``underline_style`` (an underline other than ``"single"``),
    /// ``fill_pattern`` with ``fill_pattern_color`` / ``fill_pattern_background`` (a pattern other than solid),
    /// ``fill_gradient``, and ``style_name`` (unless it is the workbook's default cell style, whatever its name); pass them out before calling ``set_style``.
    #[pyo3(signature = (compact = false))]
    fn to_dict<'py>(&self, py: Python<'py>, compact: bool) -> PyResult<Bound<'py, PyAny>> {
        let record = oxoffice_xlsx::style_json::style(&self.resolved, compact);
        let text = serde_json::to_string(&record)
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.to_string()))?;
        py.import("json")?.call_method1("loads", (text,))
    }

    fn __repr__(&self) -> String {
        format!(
            "<Style {:?} {} {}>",
            self.style_name.as_deref().unwrap_or(""),
            self.font.name.as_deref().unwrap_or("-"),
            self.number_format
        )
    }
}

impl From<&ResolvedStyle> for PyStyle {
    fn from(style: &ResolvedStyle) -> Self {
        PyStyle {
            number_format: style.number_format.clone(),
            font: (&style.font).into(),
            font_size_inherited: style.font_size_inherited,
            fill: (&style.fill).into(),
            border: (&style.border).into(),
            alignment: (&style.alignment).into(),
            protection: PyProtection {
                locked: style.protection.locked,
                hidden: style.protection.hidden,
            },
            style_name: style.style_name.clone(),
            resolved: style.clone(),
        }
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyColor>()?;
    module.add_class::<PyFont>()?;
    module.add_class::<PyGradientStop>()?;
    module.add_class::<PyFill>()?;
    module.add_class::<PyBorderSide>()?;
    module.add_class::<PyBorder>()?;
    module.add_class::<PyAlignment>()?;
    module.add_class::<PyProtection>()?;
    module.add_class::<PyStyle>()?;
    Ok(())
}
