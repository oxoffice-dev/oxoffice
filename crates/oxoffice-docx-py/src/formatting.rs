use oxoffice_py_support::ContentPath;
use pyo3::exceptions::{PyIndexError, PyOverflowError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyAny;

use crate::document::PyDocument;
use crate::paragraph::{ParagraphLocation, paragraph_location};
use crate::{
    LengthUnit, color_hex, color_object, enum_object, length_argument, length_object,
    required_length, stale_to_pyerr,
};

type BorderSnapshot = (String, Option<u32>, Option<Py<PyAny>>);

/// Python line multiple checked before [`oxoffice_docx::auto_line_spacing`].
///
/// An exact `n / 240` grid point inside signed 32-bit twips is accepted even
/// when the raw product is one ulp outside `n`. Every other multiple must have
/// a finite raw product inside the closed 32-bit range. Non-finite values and
/// a huge int whose float conversion overflows are `ValueError`.
///
/// The Python number is extracted once. Callers publish this checked `f64`.
pub(crate) fn require_auto_line_spacing(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    let multiple = match value.extract::<f64>() {
        Ok(multiple) => multiple,
        Err(error) if error.is_instance_of::<PyOverflowError>(value.py()) => {
            return Err(PyValueError::new_err(
                "line_spacing multiple must be finite and fit signed twips",
            ));
        }
        Err(error) => return Err(error),
    };
    if !multiple.is_finite() {
        return Err(PyValueError::new_err(
            "line_spacing multiple must be finite and fit signed twips",
        ));
    }
    let scaled = multiple * 240.0;
    let nearest = scaled.round();
    let rescued =
        nearest >= i32::MIN as f64 && nearest <= i32::MAX as f64 && nearest / 240.0 == multiple;
    if !rescued && !(scaled.is_finite() && scaled >= i32::MIN as f64 && scaled <= i32::MAX as f64) {
        return Err(PyValueError::new_err(
            "line_spacing multiple must be finite and fit signed twips",
        ));
    }
    Ok(multiple)
}

// These two Word spacing properties share twip storage but have different signs.
fn checked_spacing_length(
    value: Option<&Bound<'_, PyAny>>,
    name: &str,
    signed: bool,
) -> PyResult<Option<oxoffice_docx::Length>> {
    length_argument(value, name, LengthUnit::Twips)?
        .map(|emu| {
            if !signed && emu < 0 {
                return Err(PyValueError::new_err(format!(
                    "{name} must be nonnegative; use Pt or Twips"
                )));
            }
            i32::try_from(emu / 635).map_err(|_| {
                PyValueError::new_err(format!(
                    "{name} exceeds signed twip range; use a representable Pt, Twips or Emu Length"
                ))
            })?;
            Ok(oxoffice_docx::Length::emu(emu))
        })
        .transpose()
}

pub(crate) fn tab_alignment_from_int(value: i32) -> PyResult<oxoffice_docx::TabAlignment> {
    match value {
        0 => Ok(oxoffice_docx::TabAlignment::Left),
        1 => Ok(oxoffice_docx::TabAlignment::Center),
        2 => Ok(oxoffice_docx::TabAlignment::Right),
        3 => Ok(oxoffice_docx::TabAlignment::Decimal),
        4 => Ok(oxoffice_docx::TabAlignment::Bar),
        6 => Ok(oxoffice_docx::TabAlignment::List),
        7 => Ok(oxoffice_docx::TabAlignment::Clear),
        102 => Ok(oxoffice_docx::TabAlignment::End),
        103 => Ok(oxoffice_docx::TabAlignment::Num),
        104 => Ok(oxoffice_docx::TabAlignment::Start),
        _ => Err(PyValueError::new_err("unsupported tab alignment")),
    }
}

fn tab_alignment_to_int(value: oxoffice_docx::TabAlignment) -> i32 {
    match value {
        oxoffice_docx::TabAlignment::Left => 0,
        oxoffice_docx::TabAlignment::Center => 1,
        oxoffice_docx::TabAlignment::Right => 2,
        oxoffice_docx::TabAlignment::Decimal => 3,
        oxoffice_docx::TabAlignment::Bar => 4,
        oxoffice_docx::TabAlignment::List => 6,
        oxoffice_docx::TabAlignment::Clear => 7,
        oxoffice_docx::TabAlignment::End => 102,
        oxoffice_docx::TabAlignment::Num => 103,
        oxoffice_docx::TabAlignment::Start => 104,
    }
}

pub(crate) fn tab_leader_from_int(
    value: Option<i32>,
) -> PyResult<Option<oxoffice_docx::TabLeader>> {
    match value {
        None | Some(0) => Ok(None),
        Some(1) => Ok(Some(oxoffice_docx::TabLeader::Dot)),
        Some(2) => Ok(Some(oxoffice_docx::TabLeader::Hyphen)),
        Some(3) => Ok(Some(oxoffice_docx::TabLeader::Underscore)),
        Some(4) => Ok(Some(oxoffice_docx::TabLeader::Heavy)),
        Some(5) => Ok(Some(oxoffice_docx::TabLeader::MiddleDot)),
        _ => Err(PyValueError::new_err("unsupported tab leader")),
    }
}

fn tab_leader_to_int(value: Option<oxoffice_docx::TabLeader>) -> i32 {
    match value {
        None | Some(oxoffice_docx::TabLeader::None) => 0,
        Some(oxoffice_docx::TabLeader::Dot) => 1,
        Some(oxoffice_docx::TabLeader::Hyphen) => 2,
        Some(oxoffice_docx::TabLeader::Underscore) => 3,
        Some(oxoffice_docx::TabLeader::Heavy) => 4,
        Some(oxoffice_docx::TabLeader::MiddleDot) => 5,
    }
}

pub(crate) fn paragraph_border_edge(value: &str) -> PyResult<oxoffice_docx::ParagraphBorderEdge> {
    match value {
        "top" => Ok(oxoffice_docx::ParagraphBorderEdge::Top),
        "bottom" => Ok(oxoffice_docx::ParagraphBorderEdge::Bottom),
        "left" => Ok(oxoffice_docx::ParagraphBorderEdge::Left),
        "right" => Ok(oxoffice_docx::ParagraphBorderEdge::Right),
        "between" => Ok(oxoffice_docx::ParagraphBorderEdge::Between),
        "bar" => Ok(oxoffice_docx::ParagraphBorderEdge::Bar),
        _ => Err(PyValueError::new_err(
            "paragraph border edge must be top, bottom, left, right, between or bar",
        )),
    }
}

pub(crate) fn paragraph_color_hex(value: &Bound<'_, PyAny>, parameter: &str) -> PyResult<String> {
    if value
        .extract::<String>()
        .is_ok_and(|value| value.eq_ignore_ascii_case("auto"))
    {
        Ok("auto".to_owned())
    } else {
        color_hex(value, parameter)
    }
}

pub(crate) fn alignment_from_int(value: i32) -> PyResult<oxoffice_docx::Alignment> {
    match value {
        0 => Ok(oxoffice_docx::Alignment::Left),
        1 => Ok(oxoffice_docx::Alignment::Center),
        2 => Ok(oxoffice_docx::Alignment::Right),
        3 => Ok(oxoffice_docx::Alignment::Justify),
        _ => Err(PyValueError::new_err("unsupported paragraph alignment")),
    }
}

pub(crate) fn alignment_to_int(value: oxoffice_docx::Alignment) -> i32 {
    match value {
        oxoffice_docx::Alignment::Left => 0,
        oxoffice_docx::Alignment::Center => 1,
        oxoffice_docx::Alignment::Right => 2,
        oxoffice_docx::Alignment::Justify => 3,
    }
}

fn checked_underline_code(value: i32) -> PyResult<i32> {
    match value {
        // Word's WdUnderline values, heavy and long styles included.
        0 | 1 | 2 | 3 | 4 | 6 | 7 | 9 | 10 | 11 | 20 | 23 | 25 | 26 | 27 | 39 | 43 | 55 => {
            Ok(value)
        }
        _ => Err(PyValueError::new_err("unsupported underline style")),
    }
}

const HIGHLIGHT_COLORS: [&str; 17] = [
    "none",
    "black",
    "blue",
    "cyan",
    "green",
    "magenta",
    "red",
    "yellow",
    "white",
    "darkBlue",
    "darkCyan",
    "darkGreen",
    "darkMagenta",
    "darkRed",
    "darkYellow",
    "darkGray",
    "lightGray",
];

fn checked_highlight(value: &str) -> PyResult<&str> {
    match value {
        "black" | "blue" | "cyan" | "darkBlue" | "darkCyan" | "darkGray" | "darkGreen"
        | "darkMagenta" | "darkRed" | "darkYellow" | "green" | "lightGray" | "magenta" | "none"
        | "red" | "white" | "yellow" => Ok(value),
        _ => Err(PyValueError::new_err(
            "highlight must be a Word highlight color name",
        )),
    }
}

const THEME_COLORS: [&str; 16] = [
    "dark1",
    "light1",
    "dark2",
    "light2",
    "accent1",
    "accent2",
    "accent3",
    "accent4",
    "accent5",
    "accent6",
    "hyperlink",
    "followedHyperlink",
    "text1",
    "background1",
    "text2",
    "background2",
];

pub(crate) struct FontSnapshot {
    name: Option<String>,
    size: Option<f64>,
    color: Option<String>,
    color_theme: Option<String>,
    color_theme_tint: Option<u8>,
    color_theme_shade: Option<u8>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<i32>,
    strike: Option<bool>,
    highlight: Option<String>,
    shading: Option<String>,
    superscript: Option<bool>,
    subscript: Option<bool>,
    all_caps: Option<bool>,
    small_caps: Option<bool>,
    double_strike: Option<bool>,
    hidden: Option<bool>,
    rtl: Option<bool>,
    language: Option<String>,
    language_east_asia: Option<String>,
    language_bidi: Option<String>,
    name_east_asia: Option<String>,
    name_complex_script: Option<String>,
    character_spacing: Option<oxoffice_docx::Length>,
    pub(crate) style_id: Option<String>,
}

impl FontSnapshot {
    fn from_run(run: oxoffice_docx::RunRef<'_>) -> Self {
        Self {
            name: run.font_name().map(str::to_owned),
            size: run.size(),
            color: run.color().map(str::to_owned),
            color_theme: run.color_theme().map(str::to_owned),
            color_theme_tint: run.color_theme_tint(),
            color_theme_shade: run.color_theme_shade(),
            bold: run.bold_value(),
            italic: run.italic_value(),
            underline: run.underline_code_value(),
            strike: run.strike_value(),
            highlight: run.highlight_color().map(str::to_owned),
            shading: run.shading_fill().map(str::to_owned),
            superscript: run.vert_align().map(|value| value == "superscript"),
            subscript: run.vert_align().map(|value| value == "subscript"),
            all_caps: run.all_caps_value(),
            small_caps: run.small_caps_value(),
            double_strike: run.double_strike_value(),
            hidden: run.hidden_value(),
            rtl: run.rtl_value(),
            language: run.language().map(str::to_owned),
            language_east_asia: run.language_east_asia().map(str::to_owned),
            language_bidi: run.language_bidi().map(str::to_owned),
            name_east_asia: run
                .slot_font(oxoffice_docx::RunFontSlot::EastAsia)
                .map(str::to_owned),
            name_complex_script: run
                .slot_font(oxoffice_docx::RunFontSlot::ComplexScript)
                .map(str::to_owned),
            character_spacing: run
                .character_spacing()
                .map(|value| oxoffice_docx::Length::twips(value.0)),
            style_id: run.style_id().map(str::to_owned),
        }
    }
}

#[derive(Clone)]
pub(crate) enum FontUpdate<'a> {
    Name(Option<&'a str>),
    Size(Option<f64>),
    Color(Option<String>),
    ColorTheme(Option<String>, Option<u8>, Option<u8>),
    Bold(Option<bool>),
    Italic(Option<bool>),
    Underline(Option<i32>),
    Strike(Option<bool>),
    Highlight(Option<&'a str>),
    Shading(Option<&'a str>),
    Superscript(Option<bool>),
    Subscript(Option<bool>),
    AllCaps(Option<bool>),
    SmallCaps(Option<bool>),
    DoubleStrike(Option<bool>),
    Hidden(Option<bool>),
    Rtl(Option<bool>),
    Language(Option<&'a str>),
    LanguageEastAsia(Option<&'a str>),
    LanguageBidi(Option<&'a str>),
    NameEastAsia(Option<&'a str>),
    NameComplexScript(Option<&'a str>),
    CharacterSpacing(Option<oxoffice_docx::Length>),
    Style(Option<&'a str>),
}

impl FontUpdate<'_> {
    /// The text this update writes, named, for the refusal of a character
    /// XML 1.0 cannot carry: the Rust setters drop one, Python refuses it.
    fn text(&self) -> Option<(&'static str, &str)> {
        match self {
            Self::Name(value) => value.map(|value| ("font name", value)),
            Self::Color(value) => value.as_deref().map(|value| ("font color", value)),
            Self::ColorTheme(value, _, _) => {
                value.as_deref().map(|value| ("font theme color", value))
            }
            Self::Highlight(value) => value.map(|value| ("highlight color", value)),
            Self::Shading(value) => value.map(|value| ("shading color", value)),
            Self::Language(value) | Self::LanguageEastAsia(value) | Self::LanguageBidi(value) => {
                value.map(|value| ("language", value))
            }
            Self::NameEastAsia(value) | Self::NameComplexScript(value) => {
                value.map(|value| ("font name", value))
            }
            Self::Style(value) => value.map(|value| ("character style", value)),
            _ => None,
        }
    }

    fn apply(self, run: &mut oxoffice_docx::Run<'_>) -> oxoffice_docx::Result<()> {
        if let Some((what, value)) = self.text() {
            oxoffice_core::xml::reject_non_xml_characters(what, value)?;
        }
        match self {
            Self::Name(value) => run.set_font_value(value),
            Self::Size(value) => run.set_size_value(value),
            Self::Color(value) => run.set_color_value(value.as_deref()),
            Self::ColorTheme(value, tint, shade) => {
                run.set_color_theme(value.as_deref(), tint, shade)
            }
            Self::Bold(value) => run.set_bold_value(value),
            Self::Italic(value) => run.set_italic_value(value),
            Self::Underline(value) => {
                let applied = run.set_underline_code_value(value);
                debug_assert!(applied);
            }
            Self::Strike(value) => run.set_strike_value(value),
            Self::Highlight(value) => {
                let applied = run.set_highlight_value(value);
                debug_assert!(applied);
            }
            Self::Shading(value) => run.set_shading_value(value),
            Self::Superscript(value) => run.set_superscript_value(value),
            Self::Subscript(value) => run.set_subscript_value(value),
            Self::AllCaps(value) => run.set_all_caps_value(value),
            Self::SmallCaps(value) => run.set_small_caps_value(value),
            Self::DoubleStrike(value) => run.set_double_strike_value(value),
            Self::Hidden(value) => run.set_hidden_value(value),
            Self::Rtl(value) => run.set_rtl_value(value),
            Self::Language(value) => run.set_language_value(value),
            Self::LanguageEastAsia(value) => run.set_language_east_asia_value(value),
            Self::LanguageBidi(value) => run.set_language_bidi_value(value),
            Self::NameEastAsia(value) => {
                run.set_slot_font(oxoffice_docx::RunFontSlot::EastAsia, value)
            }
            Self::NameComplexScript(value) => {
                run.set_slot_font(oxoffice_docx::RunFontSlot::ComplexScript, value)
            }
            Self::CharacterSpacing(value) => return run.try_set_character_spacing_value(value),
            Self::Style(value) => run.set_style_value(value),
        }
        Ok(())
    }
}

/// The character formatting of a run or a style: a live view whose properties read the direct value, ``None`` when it
/// is inherited, and write it (``None`` clears it).
#[pyclass(name = "Font")]
pub struct PyFont {
    document: Py<PyDocument>,
    path: ContentPath,
    run_path: oxoffice_docx::AcceptedRunPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
}

impl PyFont {
    pub(crate) fn new(
        document: Py<PyDocument>,
        path: ContentPath,
        run_path: oxoffice_docx::AcceptedRunPath,
        related: Option<oxoffice_docx::ContentLocation>,
        owner: Option<oxoffice_py_support::RevisionState>,
    ) -> Self {
        Self {
            document,
            path,
            run_path,
            related,
            owner,
        }
    }

    fn validate(&self, py: Python<'_>) -> PyResult<(ParagraphLocation, usize)> {
        let document = self.document.borrow(py);
        self.path
            .validate_scopes(
                &document.revisions,
                "font",
                "Re-fetch it with paragraph.runs[i].font.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        let location = match &self.related {
            Some(location) => match &self.owner {
                Some(owner) => ParagraphLocation::Related(document.current_run_owner(owner)?.0),
                None => ParagraphLocation::Related(location.clone()),
            },
            None => paragraph_location(&followed_path(&document, &self.path, self.owner.as_ref()))?,
        };
        let index = location
            .read(&document.inner, |paragraph| {
                (0..paragraph.run_count())
                    .find(|index| paragraph.run_path(*index).as_ref() == Some(&self.run_path))
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?
            .ok_or_else(|| PyIndexError::new_err("font run physical owner is no longer present"))?;
        Ok((location, index))
    }

    fn snapshot(&self, py: Python<'_>) -> PyResult<FontSnapshot> {
        let (location, run_index) = self.validate(py)?;
        run_snapshot(py, &self.document, location, run_index)
    }

    fn apply(&self, py: Python<'_>, update: FontUpdate<'_>) -> PyResult<()> {
        let (location, _) = self.validate(py)?;
        apply_run_update(py, &self.document, location, &self.run_path, update)
    }
}

/// `path` of a body handle bound to `owner`, its body block followed to
/// where it sits now ([`PyDocument::followed_segments`]).
fn followed_path(
    document: &PyDocument,
    path: &ContentPath,
    owner: Option<&oxoffice_py_support::RevisionState>,
) -> ContentPath {
    let mut followed = path.clone();
    followed.segs = document.followed_segments(owner, &path.segs);
    followed
}

/// Read the run properties at a run location the caller has validated.
pub(crate) fn run_snapshot(
    py: Python<'_>,
    document: &Py<PyDocument>,
    location: ParagraphLocation,
    run_index: usize,
) -> PyResult<FontSnapshot> {
    let document = document.borrow(py);
    location
        .read(&document.inner, |paragraph| {
            paragraph.run(run_index).map(FontSnapshot::from_run)
        })
        .map_err(|error| crate::docx_to_pyerr(py, error))?
        .ok_or_else(|| PyIndexError::new_err("run index out of range"))
}

/// Apply one run property update at a run location the caller has validated.
pub(crate) fn apply_run_update(
    py: Python<'_>,
    document: &Py<PyDocument>,
    location: ParagraphLocation,
    run_path: &oxoffice_docx::AcceptedRunPath,
    update: FontUpdate<'_>,
) -> PyResult<()> {
    let mut document = document.borrow_mut(py);
    edit_paragraph_properties(py, &mut document, &location, "Font", |paragraph| {
        let mut result = Ok(());
        paragraph.edit_run(run_path, |run| result = update.clone().apply(run))?;
        result
    })
}

/// Apply `edit`, a property edit of the paragraph at `location` or of one of
/// its runs, which moves no content: every handle stays. A direct paragraph
/// of a direct body table cell takes the local cell route, which keeps the
/// cached table in step with the document, so the next edit of a cell stays
/// as cheap as the cell instead of reading the whole table again. Any other
/// paragraph, and a cell that route does not take (tracked changes, content
/// controls, nested content), is edited where it lives.
pub(crate) fn edit_paragraph_properties<T>(
    py: Python<'_>,
    document: &mut PyDocument,
    location: &ParagraphLocation,
    operation: &'static str,
    edit: impl Fn(&mut oxoffice_docx::Paragraph<'_>) -> oxoffice_docx::Result<T>,
) -> PyResult<T> {
    if let ParagraphLocation::Cell { .. } = location
        && let Ok(native) = document.paragraph_route(location, None)
        && let Some(value) =
            document.try_local_cell_paragraph_edit(py, &native, operation, None, &edit)?
    {
        return Ok(value);
    }
    location
        .edit(&mut document.inner, edit)
        .map_err(|error| crate::docx_to_pyerr(py, error))
}

#[pymethods]
impl PyFont {
    /// Whether the text is raised, ``None`` when inherited. As in python-docx, setting it ``False`` clears only
    /// itself, not ``subscript``.
    #[getter]
    fn superscript(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.superscript)
    }
    #[setter]
    fn set_superscript(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::Superscript(value))
    }

    /// Whether the text is lowered, ``None`` when inherited. Setting it ``False`` clears only itself, not
    /// ``superscript``.
    #[getter]
    fn subscript(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.subscript)
    }
    #[setter]
    fn set_subscript(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::Subscript(value))
    }

    /// Whether the text is shown in capitals, ``None`` when inherited.
    #[getter]
    fn all_caps(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.all_caps)
    }
    #[setter]
    fn set_all_caps(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::AllCaps(value))
    }

    /// Whether the text is shown in small capitals, ``None`` when inherited. Written to the file but not drawn by
    /// oxoffice's own renderer.
    #[getter]
    fn small_caps(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.small_caps)
    }
    #[setter]
    fn set_small_caps(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::SmallCaps(value))
    }

    /// Whether the text has a double strike-through, ``None`` when inherited.
    #[getter]
    fn double_strike(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.double_strike)
    }
    #[setter]
    fn set_double_strike(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::DoubleStrike(value))
    }

    /// Whether the text is hidden, ``None`` when inherited.
    #[getter]
    fn hidden(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.hidden)
    }
    #[setter]
    fn set_hidden(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::Hidden(value))
    }

    /// Whether the run is right-to-left text, ``None`` when inherited.
    #[getter]
    fn rtl(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.rtl)
    }
    #[setter]
    fn set_rtl(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::Rtl(value))
    }

    /// The language tag of the text (``"fr-FR"``), or ``None`` when inherited. A malformed tag raises ``ValueError``.
    #[getter]
    fn language(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.language)
    }
    #[setter]
    fn set_language(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        if let Some(value) = value
            && (!value
                .as_bytes()
                .first()
                .is_some_and(|byte| byte.is_ascii_alphabetic())
                || !value.split('-').all(|subtag| {
                    !subtag.is_empty() && subtag.bytes().all(|byte| byte.is_ascii_alphanumeric())
                }))
        {
            return Err(PyValueError::new_err(
                "language tag must begin with an ASCII letter and contain nonempty ASCII alphanumeric subtags separated by single hyphens",
            ));
        }
        self.apply(py, FontUpdate::Language(value))
    }

    /// The language tag of East Asian text, ``None`` when inherited.
    #[getter]
    fn language_east_asia(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.language_east_asia)
    }
    #[setter]
    fn set_language_east_asia(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        self.apply(py, FontUpdate::LanguageEastAsia(value))
    }

    /// The language tag of right-to-left text, ``None`` when inherited.
    #[getter]
    fn language_bidi(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.language_bidi)
    }
    #[setter]
    fn set_language_bidi(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        self.apply(py, FontUpdate::LanguageBidi(value))
    }

    /// The font name used for East Asian characters, ``None`` when inherited. Also set by ``name``.
    #[getter]
    fn name_east_asia(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.name_east_asia)
    }
    #[setter]
    fn set_name_east_asia(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        self.apply(py, FontUpdate::NameEastAsia(value))
    }

    /// The font name used for complex-script characters (Arabic, Hebrew), ``None`` when inherited. Also set by
    /// ``name``.
    #[getter]
    fn name_complex_script(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.name_complex_script)
    }
    #[setter]
    fn set_name_complex_script(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        self.apply(py, FontUpdate::NameComplexScript(value))
    }

    /// The extra space between characters as a ``Length`` (EMU); a negative value condenses. ``None`` when inherited.
    #[getter]
    fn character_spacing(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .character_spacing
            .map(|value| length_object(py, value))
            .transpose()
    }
    #[setter]
    fn set_character_spacing(
        &self,
        py: Python<'_>,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let value = checked_spacing_length(value, "Font.character_spacing", true)?;
        self.apply(py, FontUpdate::CharacterSpacing(value))
    }

    /// The Latin font name written on the run (or style), or ``None`` when it is inherited. Assigning also sets the
    /// East Asian and complex-script names; ``None`` clears the direct value.
    #[getter]
    fn name(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.name)
    }

    #[setter]
    fn set_name(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        self.apply(py, FontUpdate::Name(value))
    }

    /// The font size as a ``Length`` (EMU; ``.pt`` for points), or ``None`` when inherited. Word stores half-points,
    /// so the size is cut to the half-point (``Pt(11.2)`` reads back 11 pt). Assign a length (``Pt(11)``). A bare
    /// nonzero integer (EMU) too small to make a half-point raises ``ValueError``, while a ``Length`` is taken as
    /// given: ``Emu(10)`` is accepted and reads back 0.
    #[getter]
    fn size(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .size
            .map(|points| length_object(py, oxoffice_docx::Length::pt(points)))
            .transpose()
    }

    #[setter]
    fn set_size(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let points = length_argument(value, "Font.size", LengthUnit::HalfPoints)?
            .map(|emu| {
                if emu < 0 || u32::try_from(emu / 6350).is_err() {
                    return Err(PyValueError::new_err(
                        "Font.size must fit nonnegative half-points",
                    ));
                }
                Ok(oxoffice_docx::Length::emu(emu).to_pt())
            })
            .transpose()?;
        self.apply(py, FontUpdate::Size(points))
    }

    /// The ``ColorFormat`` of the text colour: ``rgb``, ``type`` and ``theme_color``. Assigning a colour to
    /// ``font.color`` is a shortcut for ``font.color.rgb = ...``, and ``None`` removes the colour.
    #[getter]
    fn color(&self, py: Python<'_>) -> PyResult<Py<PyColorFormat>> {
        self.snapshot(py)?;
        Py::new(
            py,
            PyColorFormat {
                document: self.document.clone_ref(py),
                path: self.path.clone(),
                run_path: self.run_path.clone(),
                related: self.related.clone(),
                owner: self.owner.clone(),
            },
        )
    }

    #[setter]
    fn set_color(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = value
            .filter(|value| !value.is_none())
            .map(|value| color_hex(value, "Font.color"))
            .transpose()?;
        self.apply(py, FontUpdate::Color(value))
    }

    /// Whether the text is bold: ``True``, ``False``, or ``None`` when inherited. Assigning ``None`` clears the
    /// direct value so the style's applies again.
    #[getter]
    pub(crate) fn bold(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.bold)
    }

    #[setter]
    pub(crate) fn set_bold(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::Bold(value))
    }

    /// Whether the text is italic: ``True``, ``False``, or ``None`` when inherited. Assigning ``None`` clears the
    /// direct value.
    #[getter]
    pub(crate) fn italic(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.italic)
    }

    #[setter]
    pub(crate) fn set_italic(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::Italic(value))
    }

    /// The underline: ``True`` for a single line, ``False`` for none, a ``WD_UNDERLINE`` member for any other kind,
    /// or ``None`` when inherited. Assign a ``bool``, a member or ``None``.
    ///
    /// Every Word underline style is kept as written in the file.
    #[getter]
    pub(crate) fn underline(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.snapshot(py)?.underline {
            None => Ok(None),
            Some(0) => Ok(Some(
                false.into_pyobject(py)?.to_owned().unbind().into_any(),
            )),
            Some(1) => Ok(Some(true.into_pyobject(py)?.to_owned().unbind().into_any())),
            Some(code) => enum_object(py, "WD_UNDERLINE", code).map(Some),
        }
    }

    #[setter]
    pub(crate) fn set_underline(
        &self,
        py: Python<'_>,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let style = match value {
            None => None,
            Some(value) if value.is_none() => None,
            Some(value) if value.is_instance_of::<pyo3::types::PyBool>() => {
                Some(if value.extract::<bool>()? { 1 } else { 0 })
            }
            Some(value) => Some(checked_underline_code(value.extract::<i32>()?)?),
        };
        self.apply(py, FontUpdate::Underline(style))
    }

    /// Whether the text is struck through, ``None`` when inherited.
    #[getter]
    fn strike(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.strike)
    }

    #[setter]
    fn set_strike(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, FontUpdate::Strike(value))
    }

    /// The highlight as a ``WD_COLOR_INDEX`` member, or ``None`` when there is none. Raises ``ValueError`` for a
    /// highlight the enumeration has no member for: read ``highlight`` instead. Assign a member or ``None``.
    #[getter]
    fn highlight_color(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .highlight
            .map(|value| {
                let index = HIGHLIGHT_COLORS
                    .iter()
                    .position(|name| *name == value)
                    .ok_or_else(|| {
                        PyValueError::new_err("use font.highlight for this retained color")
                    })?;
                py.import("oxoffice.docx.enum.text")?
                    .getattr("WD_COLOR_INDEX")?
                    .call1((index,))
                    .map(Bound::unbind)
            })
            .transpose()
    }

    #[setter]
    fn set_highlight_color(
        &self,
        py: Python<'_>,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let color = value.filter(|v| !v.is_none()).map(|value| {
            if value.is_instance_of::<pyo3::types::PyBool>() { return Err(PyTypeError::new_err("highlight_color requires WD_COLOR_INDEX or None; use font.highlight for names")); }
            let index = value.extract::<usize>()?;
            HIGHLIGHT_COLORS.get(index).copied().ok_or_else(|| PyValueError::new_err("use WD_COLOR_INDEX or font.highlight with a supported color name"))
        }).transpose()?;
        self.apply(py, FontUpdate::Highlight(color))
    }

    /// The highlight as Word's colour name (``"yellow"``, ``"green"``, ..., ``"none"``), or ``None`` when inherited.
    /// Assign a name from that list, else ``ValueError``.
    #[getter]
    fn highlight(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.highlight)
    }

    #[setter]
    fn set_highlight(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        let value = value.map(checked_highlight).transpose()?;
        self.apply(py, FontUpdate::Highlight(value))
    }

    /// The background fill behind the text as an ``RGBColor``, ``"auto"``, or ``None`` when there is none. Assign a
    /// colour, ``"auto"`` or ``None``.
    #[getter]
    fn shading(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .shading
            .as_deref()
            .map(|value| color_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_shading(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = value
            .filter(|value| !value.is_none())
            .map(|value| {
                if value
                    .extract::<String>()
                    .is_ok_and(|text| text.eq_ignore_ascii_case("auto"))
                {
                    Ok("auto".to_owned())
                } else {
                    color_hex(value, "Font.shading")
                }
            })
            .transpose()?;
        self.apply(py, FontUpdate::Shading(value.as_deref()))
    }
}

/// A live view of a run's literal and theme colour source.
#[pyclass(name = "ColorFormat")]
pub struct PyColorFormat {
    document: Py<PyDocument>,
    path: ContentPath,
    run_path: oxoffice_docx::AcceptedRunPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
}

impl PyColorFormat {
    fn font(&self, py: Python<'_>) -> PyFont {
        PyFont::new(
            self.document.clone_ref(py),
            self.path.clone(),
            self.run_path.clone(),
            self.related.clone(),
            self.owner.clone(),
        )
    }
}

#[pymethods]
impl PyColorFormat {
    /// The literal colour as an ``RGBColor``, or ``None`` when there is no colour, the colour is automatic, or it
    /// comes from a theme colour. Assign an ``RGBColor`` to set it, ``None`` to remove the colour.
    #[getter]
    fn rgb(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let snapshot = self.font(py).snapshot(py)?;
        match snapshot.color.as_deref() {
            None => Ok(None),
            Some(value) if value.eq_ignore_ascii_case("auto") => Ok(None),
            Some(value) => color_object(py, value).map(Some),
        }
    }

    #[setter]
    fn set_rgb(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = value
            .filter(|value| !value.is_none())
            .map(|value| color_hex(value, "Font.color.rgb"))
            .transpose()?;
        self.font(py).apply(py, FontUpdate::Color(value))
    }

    /// An ``MSO_COLOR_TYPE`` member: ``THEME`` for a theme colour, ``RGB`` for a literal colour, ``AUTO`` for an
    /// automatic colour, or ``None`` when no colour is set.
    #[getter(r#type)]
    fn color_type(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let snapshot = self.font(py).snapshot(py)?;
        let kind = if snapshot.color_theme.is_some() {
            Some(2)
        } else {
            snapshot.color.as_deref().map(|value| {
                if value.eq_ignore_ascii_case("auto") {
                    101
                } else {
                    1
                }
            })
        };
        kind.map(|kind| {
            py.import("oxoffice.docx.enum.dml")?
                .getattr("MSO_COLOR_TYPE")?
                .call1((kind,))
                .map(Bound::unbind)
        })
        .transpose()
    }

    /// The theme colour token as a string such as ``"accent1"``, or ``None`` when the colour is not a theme colour.
    /// Assign a token or an ``MSO_THEME_COLOR`` member; an unsupported value raises ``ValueError``, and another type
    /// ``TypeError``.
    #[getter]
    fn theme_color(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.font(py).snapshot(py)?.color_theme)
    }

    #[setter]
    fn set_theme_color(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = value.filter(|value| !value.is_none()).map(|value| {
            let token = if let Ok(token) = value.extract::<String>() { token }
                else {
                    let code = if value.is_instance_of::<pyo3::types::PyBool>() {
                        None
                    } else { value.extract::<i32>().ok() };
                    let code = code.ok_or_else(|| PyTypeError::new_err(format!(
                        "Font.color.theme_color accepts a supported theme string or MSO_THEME_COLOR, got {}",
                        value.get_type().name().map(|name| name.to_string()).unwrap_or_else(|_| "unknown type".to_owned())
                    )))?;
                    THEME_COLORS.get(usize::try_from(code).ok().and_then(|code| code.checked_sub(1)).unwrap_or(usize::MAX))
                        .ok_or_else(|| PyValueError::new_err("Font.color.theme_color is not a supported MSO_THEME_COLOR"))?.to_string()
                };
            if !THEME_COLORS.contains(&token.as_str()) {
                return Err(PyValueError::new_err("Font.color.theme_color is not a supported theme token"));
            }
            Ok(token)
        }).transpose()?;
        let font = self.font(py);
        let current = font.snapshot(py)?;
        font.apply(
            py,
            FontUpdate::ColorTheme(value, current.color_theme_tint, current.color_theme_shade),
        )
    }
}

pub(crate) struct ParagraphSnapshot {
    pub(crate) style_id: Option<String>,
    pub(crate) numbering: Option<(u32, u32)>,
    alignment: Option<oxoffice_docx::Alignment>,
    space_before: Option<oxoffice_docx::Length>,
    space_after: Option<oxoffice_docx::Length>,
    left_indent: Option<oxoffice_docx::Length>,
    right_indent: Option<oxoffice_docx::Length>,
    first_line_indent: Option<oxoffice_docx::Length>,
    line_spacing: Option<oxoffice_docx::Length>,
    line_spacing_multiple: Option<f64>,
    keep_with_next: Option<bool>,
    keep_together: Option<bool>,
    page_break_before: Option<bool>,
    widow_control: Option<bool>,
    borders: Vec<(
        oxoffice_docx::ParagraphBorderEdge,
        String,
        Option<u32>,
        Option<String>,
    )>,
    shading: Option<String>,
    outline_level: Option<u32>,
    rtl: Option<bool>,
}

impl ParagraphSnapshot {
    fn from_paragraph(paragraph: oxoffice_docx::ParagraphRef<'_>) -> Self {
        Self {
            style_id: paragraph.style_id().map(str::to_owned),
            numbering: paragraph.numbering(),
            alignment: paragraph.alignment(),
            space_before: paragraph.space_before(),
            space_after: paragraph.space_after(),
            left_indent: paragraph.indent_left(),
            right_indent: paragraph.indent_right(),
            first_line_indent: paragraph.first_line_indent(),
            line_spacing: paragraph.line_spacing(),
            line_spacing_multiple: paragraph.line_spacing_multiple(),
            keep_with_next: paragraph.keep_with_next_value(),
            keep_together: paragraph.keep_together_value(),
            page_break_before: paragraph.page_break_before_value(),
            widow_control: paragraph.widow_control_value(),
            borders: [
                oxoffice_docx::ParagraphBorderEdge::Top,
                oxoffice_docx::ParagraphBorderEdge::Bottom,
                oxoffice_docx::ParagraphBorderEdge::Left,
                oxoffice_docx::ParagraphBorderEdge::Right,
                oxoffice_docx::ParagraphBorderEdge::Between,
                oxoffice_docx::ParagraphBorderEdge::Bar,
            ]
            .into_iter()
            .filter_map(|edge| {
                paragraph.border(edge).map(|border| {
                    (
                        edge,
                        border.style().to_owned(),
                        border.size_eighths_pt(),
                        border.color().map(str::to_owned),
                    )
                })
            })
            .collect(),
            shading: paragraph.shading_fill().map(str::to_owned),
            outline_level: paragraph.outline_level(),
            rtl: paragraph.right_to_left_value(),
        }
    }
}

#[derive(Clone)]
pub(crate) enum ParagraphUpdate {
    Style(Option<String>),
    Numbering(Option<(u32, u32)>),
    Alignment(Option<oxoffice_docx::Alignment>),
    SpaceBefore(Option<oxoffice_docx::Length>),
    SpaceAfter(Option<oxoffice_docx::Length>),
    LeftIndent(Option<oxoffice_docx::Length>),
    RightIndent(Option<oxoffice_docx::Length>),
    FirstLineIndent(Option<oxoffice_docx::Length>),
    LineSpacing(Option<oxoffice_docx::Length>),
    LineSpacingMultiple(f64),
    KeepWithNext(Option<bool>),
    KeepTogether(Option<bool>),
    PageBreakBefore(Option<bool>),
    WidowControl(Option<bool>),
    AddTab(
        oxoffice_docx::TabAlignment,
        oxoffice_docx::Length,
        Option<oxoffice_docx::TabLeader>,
    ),
    RemoveTab(usize),
    ClearTabs,
    Border(
        oxoffice_docx::ParagraphBorderEdge,
        Option<(oxoffice_docx::BorderStyle, u32, String)>,
    ),
    ClearBorders,
    Shading(Option<String>),
    OutlineLevel(Option<u32>),
    Rtl(Option<bool>),
}

impl ParagraphUpdate {
    fn apply(self, paragraph: &mut oxoffice_docx::Paragraph<'_>) -> oxoffice_docx::Result<()> {
        // The Rust setters drop a character XML 1.0 cannot carry; Python
        // refuses it.
        let text = match &self {
            Self::Style(Some(value)) => Some(("paragraph style", value.as_str())),
            Self::Border(_, Some((_, _, color))) => Some(("border color", color.as_str())),
            Self::Shading(Some(value)) => Some(("shading color", value.as_str())),
            _ => None,
        };
        if let Some((what, value)) = text {
            oxoffice_core::xml::reject_non_xml_characters(what, value)?;
        }
        match self {
            Self::Style(value) => paragraph.set_style_value(value.as_deref()),
            Self::Numbering(value) => {
                let applied = paragraph.set_numbering_value(value);
                debug_assert!(applied);
            }
            Self::Alignment(value) => paragraph.set_alignment_value(value),
            Self::SpaceBefore(value) => paragraph.set_space_before_value(value),
            Self::SpaceAfter(value) => paragraph.set_space_after_value(value),
            Self::LeftIndent(value) => paragraph.set_indent_left_value(value),
            Self::RightIndent(value) => paragraph.set_indent_right_value(value),
            Self::FirstLineIndent(value) => paragraph.set_signed_first_line_indent_value(value),
            Self::LineSpacing(Some(value)) => paragraph.set_line_spacing(value.to_pt()),
            Self::LineSpacing(None) => paragraph.clear_line_spacing(),
            Self::LineSpacingMultiple(value) => paragraph.set_line_spacing_multiple(value),
            Self::KeepWithNext(value) => paragraph.set_keep_with_next_value(value),
            Self::KeepTogether(value) => paragraph.set_keep_together_value(value),
            Self::PageBreakBefore(value) => paragraph.set_page_break_before_value(value),
            Self::WidowControl(value) => paragraph.set_widow_control_value(value),
            Self::AddTab(alignment, position, leader) => {
                paragraph.try_add_tab_stop(alignment, position, leader)?;
            }
            Self::RemoveTab(index) => {
                paragraph.try_remove_tab_stop(index)?;
            }
            Self::ClearTabs => paragraph.try_clear_tab_stops()?,
            Self::Border(edge, value) => paragraph.set_border_value(
                edge,
                value
                    .as_ref()
                    .map(|(style, size, color)| (*style, *size, color.as_str())),
            ),
            Self::ClearBorders => paragraph.clear_borders(),
            Self::Shading(value) => paragraph.set_shading_fill_value(value.as_deref()),
            Self::OutlineLevel(value) => {
                assert!(paragraph.set_outline_level_value(value));
            }
            Self::Rtl(value) => paragraph.set_right_to_left_value(value),
        }
        Ok(())
    }
}

/// An owned read-only snapshot. It has no mutable child-position identity.
#[pyclass(name = "TabStop", frozen, from_py_object)]
#[derive(Clone)]
pub struct PyTabStop {
    position: oxoffice_docx::Length,
    alignment: oxoffice_docx::TabAlignment,
    leader: Option<oxoffice_docx::TabLeader>,
}

#[pymethods]
impl PyTabStop {
    /// The position of the stop from the left margin, a ``Length`` (EMU). Read-only.
    #[getter]
    fn position(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        length_object(py, self.position)
    }
    /// The alignment of text at the stop, a ``WD_TAB_ALIGNMENT`` member. Read-only: delete the stop and add another
    /// to change it.
    #[getter]
    fn alignment(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_object(py, "WD_TAB_ALIGNMENT", tab_alignment_to_int(self.alignment))
    }
    #[setter]
    fn set_alignment(&self, _value: &Bound<'_, PyAny>) -> PyResult<()> {
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "TabStop is a snapshot. First delete tabs[index], then readd with tabs.add_tab_stop(tab.position, alignment, tab.leader), preserving position and leader",
        ))
    }
    /// The leader drawn up to the stop, a ``WD_TAB_LEADER`` member (``SPACES`` when there is none). Read-only.
    #[getter]
    fn leader(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_object(py, "WD_TAB_LEADER", tab_leader_to_int(self.leader))
    }
}

/// The direct tab stops of a paragraph, from ``paragraph.paragraph_format.tab_stops``, kept in position order. It
/// supports ``len``, indexing by position in that order, iteration and ``del tabs[i]``; each item is a read-only
/// ``TabStop`` snapshot.
#[pyclass(name = "TabStops")]
pub struct PyTabStops {
    document: Py<PyDocument>,
    path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
}

impl PyTabStops {
    fn format(&self, py: Python<'_>) -> PyParagraphFormat {
        PyParagraphFormat::new(
            self.document.clone_ref(py),
            self.path.clone(),
            self.related.clone(),
            self.owner.clone(),
        )
    }

    fn snapshots(&self, py: Python<'_>) -> PyResult<Vec<PyTabStop>> {
        let format = self.format(py);
        let location = format.validate(py)?;
        let document = self.document.borrow(py);
        let read = |paragraph: oxoffice_docx::ParagraphRef<'_>| -> PyResult<Vec<PyTabStop>> {
            (0..paragraph.tab_stop_count())
                .map(|index| {
                    let tab = paragraph
                        .tab_stop(index)
                        .expect("index is within native tab count");
                    let (alignment, leader) = tab
                        .checked_values()
                        .map_err(|error| crate::docx_to_pyerr(py, error))?;
                    Ok(PyTabStop {
                        position: tab.position(),
                        alignment,
                        leader,
                    })
                })
                .collect()
        };
        location
            .read(&document.inner, read)
            .map_err(|error| crate::docx_to_pyerr(py, error))?
    }
}

#[pymethods]
impl PyTabStops {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        Ok(self.snapshots(py)?.len())
    }
    fn __getitem__(&self, py: Python<'_>, index: isize) -> PyResult<PyTabStop> {
        let tabs = self.snapshots(py)?;
        let index = crate::normalize_index(index, tabs.len(), "tab stop")?;
        Ok(tabs[index].clone())
    }
    fn __delitem__(&self, py: Python<'_>, index: isize) -> PyResult<()> {
        let tabs = self.snapshots(py)?;
        let index = crate::normalize_index(index, tabs.len(), "tab stop")?;
        self.format(py).apply(py, ParagraphUpdate::RemoveTab(index))
    }
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let tabs = self
            .snapshots(py)?
            .into_iter()
            .map(|tab| Py::new(py, tab))
            .collect::<PyResult<Vec<_>>>()?;
        pyo3::types::PyList::new(py, tabs)?
            .call_method0("__iter__")
            .map(Bound::unbind)
    }
    /// Add a stop at ``position`` (a ``Length``; a bare integer is EMU) and return it. ``alignment`` is a
    /// ``WD_TAB_ALIGNMENT`` member (left by default) and ``leader`` a ``WD_TAB_LEADER`` member or ``None``. A second
    /// stop at an existing position raises ``ValueError``.
    #[pyo3(signature = (position, alignment=0, leader=None))]
    fn add_tab_stop(
        &self,
        py: Python<'_>,
        position: &Bound<'_, PyAny>,
        alignment: i32,
        leader: Option<i32>,
    ) -> PyResult<PyTabStop> {
        let position = required_length(
            position,
            "TabStops.add_tab_stop(position)",
            LengthUnit::Twips,
        )?;
        let position = i32::try_from(position / 635)
            .map(oxoffice_docx::Length::twips)
            .map_err(|_| {
                PyValueError::new_err("TabStops.add_tab_stop(position) exceeds signed twip range")
            })?;
        let alignment = tab_alignment_from_int(alignment)?;
        let leader = tab_leader_from_int(leader)?;
        let format = self.format(py);
        let location = format.validate(py)?;
        let duplicate = location
            .read(&self.document.borrow(py).inner, |paragraph| {
                (0..paragraph.tab_stop_count()).any(|index| {
                    paragraph
                        .tab_stop(index)
                        .is_some_and(|tab| tab.position() == position)
                })
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        if duplicate {
            return Err(PyValueError::new_err(
                "a tab stop already exists at this stored position",
            ));
        }
        format.apply(py, ParagraphUpdate::AddTab(alignment, position, leader))?;
        Ok(PyTabStop {
            position,
            alignment,
            leader,
        })
    }
    /// Remove every direct tab stop of the paragraph.
    fn clear_all(&self, py: Python<'_>) -> PyResult<()> {
        self.format(py).apply(py, ParagraphUpdate::ClearTabs)
    }
}

/// The paragraph formatting of a ``Paragraph``: a live view whose properties read the direct value, ``None`` when it
/// is inherited, and write it (``None`` clears it).
#[pyclass(name = "ParagraphFormat")]
pub struct PyParagraphFormat {
    document: Py<PyDocument>,
    path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
}

impl PyParagraphFormat {
    pub(crate) fn new(
        document: Py<PyDocument>,
        path: ContentPath,
        related: Option<oxoffice_docx::ContentLocation>,
        owner: Option<oxoffice_py_support::RevisionState>,
    ) -> Self {
        Self {
            document,
            path,
            related,
            owner,
        }
    }

    fn validate(&self, py: Python<'_>) -> PyResult<ParagraphLocation> {
        let document = self.document.borrow(py);
        self.path
            .validate_scopes(
                &document.revisions,
                "paragraph format",
                "Re-fetch it with paragraph.paragraph_format.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        match &self.related {
            Some(location) => match &self.owner {
                Some(owner) => document
                    .current_paragraph_owner(owner)
                    .map(ParagraphLocation::Related),
                None => Ok(ParagraphLocation::Related(location.clone())),
            },
            None => paragraph_location(&followed_path(&document, &self.path, self.owner.as_ref())),
        }
    }

    fn snapshot(&self, py: Python<'_>) -> PyResult<ParagraphSnapshot> {
        let location = self.validate(py)?;
        paragraph_snapshot(py, &self.document, location)
    }

    fn apply(&self, py: Python<'_>, update: ParagraphUpdate) -> PyResult<()> {
        let location = self.validate(py)?;
        apply_paragraph_update(py, &self.document, location, update)
    }
}

/// Read the paragraph properties at a location the caller has validated.
pub(crate) fn paragraph_snapshot(
    py: Python<'_>,
    document: &Py<PyDocument>,
    location: ParagraphLocation,
) -> PyResult<ParagraphSnapshot> {
    let document = document.borrow(py);
    location
        .read(&document.inner, ParagraphSnapshot::from_paragraph)
        .map_err(|error| crate::docx_to_pyerr(py, error))
}

/// Apply one paragraph property update at a location the caller has validated.
pub(crate) fn apply_paragraph_update(
    py: Python<'_>,
    document: &Py<PyDocument>,
    location: ParagraphLocation,
    update: ParagraphUpdate,
) -> PyResult<()> {
    let mut document = document.borrow_mut(py);
    // A text-box paragraph is rewritten through its physical part. That
    // publication retires the handle, including the one that made the edit.
    // Other related stories keep the direct property edit.
    if let ParagraphLocation::Related(related) = &location
        && related.story().kind() == oxoffice_docx::StoryKind::TextBox
    {
        let mut candidate = document.inner.clone_for_staging();
        ParagraphLocation::Related(related.clone())
            .edit(&mut candidate, |paragraph| update.apply(paragraph))
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        let native = document
            .paragraph_route(&location, None)
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        return document.publish_owner_candidate(
            py,
            candidate,
            "ParagraphFormat",
            crate::document::WordPublication::ParagraphText(native),
        );
    }
    edit_paragraph_properties(
        py,
        &mut document,
        &location,
        "ParagraphFormat",
        |paragraph| update.clone().apply(paragraph),
    )
}

#[pymethods]
impl PyParagraphFormat {
    /// Set one border of the paragraph. ``style`` is ``"none"``, ``"single"``, ``"thick"``, ``"double"``,
    /// ``"dotted"``, ``"dashed"``, ``"dotDash"`` or ``"wave"``; ``size`` is in eighths of a point; ``color`` an
    /// ``RGBColor``, a hex string or an ``(r, g, b)`` triple. ``edge`` is as ``border`` takes it.
    #[pyo3(signature = (edge, style, *, size, color))]
    fn set_border(
        &self,
        py: Python<'_>,
        edge: &str,
        style: &str,
        size: u32,
        color: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let edge = paragraph_border_edge(edge)?;
        let style = crate::table::border_style_from_name(style)?;
        let color = paragraph_color_hex(color, "ParagraphFormat.set_border(color)")?;
        self.apply(
            py,
            ParagraphUpdate::Border(edge, Some((style, size, color))),
        )
    }

    /// The paragraph border of one edge as ``(style, size, color)``, or ``None`` when the paragraph sets none;
    /// ``size`` is in eighths of a point. ``edge`` is ``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"between"``
    /// or ``"bar"``, else ``ValueError``.
    fn border(&self, py: Python<'_>, edge: &str) -> PyResult<Option<BorderSnapshot>> {
        let edge = paragraph_border_edge(edge)?;
        self.snapshot(py)?
            .borders
            .into_iter()
            .find(|(candidate, _, _, _)| *candidate == edge)
            .map(|(_, style, size, color)| {
                Ok((
                    style,
                    size,
                    color
                        .as_deref()
                        .map(|value| color_object(py, value))
                        .transpose()?,
                ))
            })
            .transpose()
    }

    /// Remove the border of one edge (``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"between"`` or ``"bar"``).
    fn clear_border(&self, py: Python<'_>, edge: &str) -> PyResult<()> {
        self.apply(
            py,
            ParagraphUpdate::Border(paragraph_border_edge(edge)?, None),
        )
    }
    /// Remove every border of the paragraph.
    fn clear_borders(&self, py: Python<'_>) -> PyResult<()> {
        self.apply(py, ParagraphUpdate::ClearBorders)
    }
    /// The background fill of the paragraph as an ``RGBColor``, ``"auto"``, or ``None`` when there is none. Assign a
    /// colour or ``None``.
    #[getter]
    fn shading(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .shading
            .as_deref()
            .map(|value| color_object(py, value))
            .transpose()
    }
    #[setter]
    fn set_shading(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = value
            .filter(|value| !value.is_none())
            .map(|value| paragraph_color_hex(value, "ParagraphFormat.shading"))
            .transpose()?;
        self.apply(py, ParagraphUpdate::Shading(value))
    }
    /// The outline level from 0 to 9, ``None`` when inherited. Assigning another number raises ``ValueError``.
    #[getter]
    fn outline_level(&self, py: Python<'_>) -> PyResult<Option<u32>> {
        Ok(self.snapshot(py)?.outline_level)
    }
    #[setter]
    fn set_outline_level(&self, py: Python<'_>, value: Option<i64>) -> PyResult<()> {
        let value = value
            .map(|value| {
                u32::try_from(value)
                    .ok()
                    .filter(|value| *value <= 9)
                    .ok_or_else(|| {
                        PyValueError::new_err("ParagraphFormat.outline_level must be 0..9 or None")
                    })
            })
            .transpose()?;
        self.apply(py, ParagraphUpdate::OutlineLevel(value))
    }
    /// Whether the paragraph runs right to left, ``None`` when inherited.
    #[getter]
    fn rtl(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.rtl)
    }
    #[setter]
    fn set_rtl(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, ParagraphUpdate::Rtl(value))
    }

    /// The ``TabStops`` of the paragraph: ``add_tab_stop(position, alignment, leader)`` keeps position order, ``del
    /// tab_stops[i]`` and ``clear_all()`` remove, and a stop is read-only.
    #[getter]
    fn tab_stops(&self, py: Python<'_>) -> PyResult<PyTabStops> {
        self.validate(py)?;
        Ok(PyTabStops {
            document: self.document.clone_ref(py),
            path: self.path.clone(),
            related: self.related.clone(),
            owner: self.owner.clone(),
        })
    }

    /// The paragraph alignment as a ``WD_ALIGN_PARAGRAPH`` member, or ``None`` when inherited. Assign a member, or
    /// ``None`` to clear the direct value.
    #[getter]
    fn alignment(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .alignment
            .map(|value| enum_object(py, "WD_ALIGN_PARAGRAPH", alignment_to_int(value)))
            .transpose()
    }

    #[setter]
    fn set_alignment(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.apply(
            py,
            ParagraphUpdate::Alignment(value.map(alignment_from_int).transpose()?),
        )
    }

    /// The space above the paragraph as a ``Length`` (EMU), or ``None`` when inherited. Assign a length or ``None``.
    #[getter]
    fn space_before(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .space_before
            .map(|value| length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_space_before(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = length_argument(value, "ParagraphFormat.space_before", LengthUnit::Twips)?;
        self.apply(
            py,
            ParagraphUpdate::SpaceBefore(value.map(oxoffice_docx::Length::emu)),
        )
    }

    /// The space below the paragraph as a ``Length`` (EMU), or ``None`` when inherited. Assign a length or ``None``.
    #[getter]
    fn space_after(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .space_after
            .map(|value| length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_space_after(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = checked_spacing_length(value, "ParagraphFormat.space_after", false)?;
        self.apply(py, ParagraphUpdate::SpaceAfter(value))
    }

    /// The indent from the left margin as a ``Length`` (EMU), negative to pull into the margin; ``None`` when
    /// inherited.
    #[getter]
    fn left_indent(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .left_indent
            .map(|value| length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_left_indent(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = length_argument(value, "ParagraphFormat.left_indent", LengthUnit::Twips)?;
        self.apply(
            py,
            ParagraphUpdate::LeftIndent(value.map(oxoffice_docx::Length::emu)),
        )
    }

    /// The indent from the right margin as a ``Length`` (EMU); ``None`` when inherited.
    #[getter]
    fn right_indent(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .right_indent
            .map(|value| length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_right_indent(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = length_argument(value, "ParagraphFormat.right_indent", LengthUnit::Twips)?;
        self.apply(
            py,
            ParagraphUpdate::RightIndent(value.map(oxoffice_docx::Length::emu)),
        )
    }

    /// The indent of the first line relative to ``left_indent`` as a ``Length`` (EMU): positive indents it, negative
    /// makes a hanging indent. ``None`` when inherited.
    #[getter]
    fn first_line_indent(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.snapshot(py)?
            .first_line_indent
            .map(|value| length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_first_line_indent(
        &self,
        py: Python<'_>,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let value = length_argument(
            value,
            "ParagraphFormat.first_line_indent",
            LengthUnit::Twips,
        )?;
        self.apply(
            py,
            ParagraphUpdate::FirstLineIndent(value.map(oxoffice_docx::Length::emu)),
        )
    }

    /// The line spacing: a ``float`` is a multiple of the line (``1.15``, ``2.0``), a ``Length`` is an exact height
    /// (an imported at-least spacing reads as a length and stays at-least until assigned). ``None`` when inherited.
    /// Assign a number for a multiple, a length for an exact height; a ``bool`` raises ``TypeError``.
    #[getter]
    fn line_spacing(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let snapshot = self.snapshot(py)?;
        if let Some(value) = snapshot.line_spacing {
            return length_object(py, value).map(Some);
        }
        snapshot
            .line_spacing_multiple
            .map(|value| {
                value
                    .into_pyobject(py)
                    .map(|value| value.to_owned().unbind().into_any())
            })
            .transpose()
            .map_err(Into::into)
    }

    #[setter]
    fn set_line_spacing(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let Some(value) = value.filter(|value| !value.is_none()) else {
            return self.apply(py, ParagraphUpdate::LineSpacing(None));
        };
        if value.is_instance_of::<pyo3::types::PyBool>() {
            return Err(PyTypeError::new_err(
                "line_spacing rejects bool; use a numeric line multiple or Pt/Length",
            ));
        }
        if value.is_instance(&py.import("oxoffice.docx.shared")?.getattr("Length")?)? {
            let emu = value.extract::<i64>()?;
            i32::try_from(emu / 635).map_err(|_| {
                PyValueError::new_err(
                    "absolute line_spacing must fit signed twips; use a representable Pt/Length",
                )
            })?;
            return self.apply(
                py,
                ParagraphUpdate::LineSpacing(Some(oxoffice_docx::Length::emu(emu))),
            );
        }
        if !value.is_instance_of::<pyo3::types::PyInt>()
            && !value.is_instance_of::<pyo3::types::PyFloat>()
        {
            return Err(PyTypeError::new_err(
                "line_spacing requires a numeric line multiple or Pt/Length",
            ));
        }
        let multiple = require_auto_line_spacing(value)?;
        self.apply(py, ParagraphUpdate::LineSpacingMultiple(multiple))
    }

    /// Whether the paragraph stays on the same page as the next one, ``None`` when inherited.
    #[getter]
    fn keep_with_next(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.keep_with_next)
    }
    #[setter]
    fn set_keep_with_next(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, ParagraphUpdate::KeepWithNext(value))
    }
    /// Whether the lines of the paragraph stay on one page, ``None`` when inherited.
    #[getter]
    fn keep_together(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.keep_together)
    }
    #[setter]
    fn set_keep_together(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, ParagraphUpdate::KeepTogether(value))
    }
    /// Whether the paragraph starts a new page, ``None`` when inherited.
    #[getter]
    fn page_break_before(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.page_break_before)
    }
    #[setter]
    fn set_page_break_before(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, ParagraphUpdate::PageBreakBefore(value))
    }
    /// Whether a single line of the paragraph is kept from being left alone at the top or bottom of a page, ``None``
    /// when inherited.
    #[getter]
    fn widow_control(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(self.snapshot(py)?.widow_control)
    }
    #[setter]
    fn set_widow_control(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.apply(py, ParagraphUpdate::WidowControl(value))
    }
}
