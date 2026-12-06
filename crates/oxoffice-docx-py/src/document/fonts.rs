//! Embedded fonts, font definitions and embedding licences, and the fonts a caller passes.

use super::*;

pub(super) fn collect_caller_fonts<'py>(
    py: Python<'py>,
    fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
    font_dir: Option<PathBuf>,
    font_dirs: Option<Bound<'py, PyAny>>,
) -> PyResult<Option<Vec<oxoffice_layout::FontFile>>> {
    oxoffice_py_support::fonts::collect_caller_fonts(py, fonts, font_dir, font_dirs, |error| {
        docx_to_pyerr(py, oxoffice_docx::Error::Layout(error))
    })
}

/// Caller authorization is required, and the font's own ``fsType`` is read too: a face whose licence forbids
/// embedding (Restricted License, or bitmap embedding only) is refused unless ``overrides_font_restriction`` is true.
#[pyclass(
    name = "FontEmbeddingLicense",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyFontEmbeddingLicense {
    /// Whether the caller states that embedding the font is authorized. ``Document.embed_font`` raises ``ValueError``
    /// unless it is ``True``.
    pub authorized: bool,
    /// Free text naming the licence or the grant the caller relies on. ``Document.embed_font`` raises ``ValueError``
    /// when it is empty.
    pub identity: String,
    /// Whether the caller states that a separate licence allows embedding a face whose own ``fsType`` forbids it
    /// (Restricted License, or bitmap embedding only), which ``embed_font`` refuses otherwise.
    pub overrides_font_restriction: bool,
}
#[pymethods]
impl PyFontEmbeddingLicense {
    #[new]
    #[pyo3(signature = (*, authorized, identity, overrides_font_restriction = false))]
    fn new(authorized: bool, identity: String, overrides_font_restriction: bool) -> Self {
        Self {
            authorized,
            identity,
            overrides_font_restriction,
        }
    }
}

pub(super) use oxoffice_py_support::fonts::checked_font_input;

fn font_kind_name(kind: oxoffice_docx::EmbeddedFontKind) -> &'static str {
    match kind {
        oxoffice_docx::EmbeddedFontKind::Regular => "regular",
        oxoffice_docx::EmbeddedFontKind::Bold => "bold",
        oxoffice_docx::EmbeddedFontKind::Italic => "italic",
        oxoffice_docx::EmbeddedFontKind::BoldItalic => "bold_italic",
    }
}
pub(super) fn checked_font_kind(kind: &str) -> PyResult<oxoffice_docx::EmbeddedFontKind> {
    match kind {
        "regular" => Ok(oxoffice_docx::EmbeddedFontKind::Regular),
        "bold" => Ok(oxoffice_docx::EmbeddedFontKind::Bold),
        "italic" => Ok(oxoffice_docx::EmbeddedFontKind::Italic),
        "bold_italic" => Ok(oxoffice_docx::EmbeddedFontKind::BoldItalic),
        _ => Err(PyValueError::new_err(
            "font kind must be regular, bold, italic or bold_italic",
        )),
    }
}
pub(super) fn checked_font_license(
    license: &PyFontEmbeddingLicense,
) -> PyResult<oxoffice_docx::FontEmbeddingLicense> {
    if !license.authorized || license.identity.trim().is_empty() {
        return Err(PyValueError::new_err(
            "font embedding requires explicit authorization and nonempty license identity",
        ));
    }
    Ok(oxoffice_docx::FontEmbeddingLicense::new(
        license.authorized,
        license.identity.clone(),
    ))
}

/// The native definition of a descriptive record: `method` takes no faces.
pub(super) fn descriptive_font(
    py: Python<'_>,
    font: &PyFontDefinition,
    method: &str,
) -> PyResult<oxoffice_docx::FontDefinition> {
    if !font.embedded_fonts.bind(py).is_empty() {
        return Err(PyValueError::new_err(format!(
            "{method} accepts descriptive records only, use embed_font"
        )));
    }
    Ok(oxoffice_docx::FontDefinition {
        name: font.name.clone(),
        alternate_name: font.alternate_name.clone(),
        family: font.family.clone(),
        pitch: font.pitch.clone(),
        embedded_fonts: Vec::new(),
    })
}

/// The checked native face `embed_font` and `embed_font_at` take.
pub(super) fn embedded_face(
    py: Python<'_>,
    font: &Bound<'_, PyAny>,
    kind: &str,
    license: &PyFontEmbeddingLicense,
    font_key: Option<String>,
    subsetted: bool,
) -> PyResult<oxoffice_docx::EmbeddedFont> {
    let kind = checked_font_kind(kind)?;
    let license = checked_font_license(license)?;
    let data = checked_font_input(font)?;
    let key = match font_key {
        Some(key) => key,
        None => oxoffice_docx::derive_font_key(&data).map_err(|e| docx_to_pyerr(py, e))?,
    };
    Ok(oxoffice_docx::EmbeddedFont::new(kind, data, key, license).with_subsetted(subsetted))
}

/// One embedded face of a font, a read-only snapshot read from ``FontDefinition.embedded_fonts``.
#[pyclass(name = "EmbeddedFont", frozen, get_all, skip_from_py_object)]
pub struct PyEmbeddedFont {
    /// The face: ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``.
    pub kind: &'static str,
    /// The font file bytes as given to ``Document.embed_font``, not the obfuscated form stored in the package. A
    /// face a file stores unobfuscated is read as is.
    pub data: Py<PyBytes>,
    /// The key (a GUID in braces) that identifies the embedded face. ``Document.embed_font`` derives it from the font
    /// bytes when none is given.
    pub font_key: String,
    /// ``True`` when the embedded face is flagged as a subset of the font, as given to ``Document.embed_font``.
    pub subsetted: bool,
    /// The ``FontEmbeddingLicense`` the caller gave when the face was embedded. A face whose file records no licence
    /// reads as ``authorized=False`` with an empty identity.
    pub license: Py<PyFontEmbeddingLicense>,
}
impl PyEmbeddedFont {
    pub(super) fn snapshot(
        py: Python<'_>,
        font: oxoffice_docx::EmbeddedFont,
    ) -> PyResult<Py<Self>> {
        let data = PyBytes::new_with(py, font.data.len(), |out| {
            out.copy_from_slice(&font.data);
            Ok(())
        })?
        .unbind();
        let license = Py::new(
            py,
            PyFontEmbeddingLicense {
                authorized: font.license.authorized,
                identity: font.license.identity,
                overrides_font_restriction: false,
            },
        )?;
        Py::new(
            py,
            Self {
                kind: font_kind_name(font.kind),
                data,
                font_key: font.font_key,
                subsetted: font.subsetted,
                license,
            },
        )
    }
}
/// A font entry of the font table (``word/fontTable.xml``), read from ``Document.fonts``: its name, family and pitch
/// hints, and any embedded faces. It is a read-only snapshot; build one with ``FontDefinition(name, ...)`` for
/// ``Document.set_font``.
#[pyclass(name = "FontDefinition", frozen, get_all, skip_from_py_object)]
pub struct PyFontDefinition {
    /// The font name.
    pub name: String,
    /// The alternate name of the font (``w:altName``), or ``None``.
    pub alternate_name: Option<String>,
    /// The font family hint (``w:family``), or ``None``: ``"roman"``, ``"swiss"``, ``"modern"``, ``"script"``,
    /// ``"decorative"`` or ``"auto"``; ``Document.set_font`` raises ``DocxError`` for any other value.
    pub family: Option<String>,
    /// The pitch hint (``w:pitch``), or ``None``: ``"default"``, ``"fixed"`` or ``"variable"``; ``Document.set_font``
    /// raises ``DocxError`` for any other value.
    pub pitch: Option<String>,
    /// A tuple of the ``EmbeddedFont`` faces embedded for this font, empty when none is.
    pub embedded_fonts: Py<PyTuple>,
}
#[pymethods]
impl PyFontDefinition {
    #[new]
    #[pyo3(signature = (name, *, alternate_name=None, family=None, pitch=None))]
    fn new(
        py: Python<'_>,
        name: String,
        alternate_name: Option<String>,
        family: Option<String>,
        pitch: Option<String>,
    ) -> PyResult<Self> {
        Ok(Self {
            name,
            alternate_name,
            family,
            pitch,
            embedded_fonts: PyTuple::new(py, Vec::<Py<PyEmbeddedFont>>::new())?.unbind(),
        })
    }
}
impl PyFontDefinition {
    pub(super) fn snapshot(
        py: Python<'_>,
        font: oxoffice_docx::FontDefinition,
    ) -> PyResult<Py<Self>> {
        let mut faces = Vec::new();
        faces
            .try_reserve_exact(font.embedded_fonts.len())
            .map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("font snapshot allocation failed")
            })?;
        for font in font.embedded_fonts {
            faces.push(PyEmbeddedFont::snapshot(py, font)?);
        }
        let embedded_fonts = PyTuple::new(py, faces)?.unbind();
        Py::new(
            py,
            Self {
                name: font.name,
                alternate_name: font.alternate_name,
                family: font.family,
                pitch: font.pitch,
                embedded_fonts,
            },
        )
    }
}

impl PyDocument {
    /// Refuse an index outside `fonts` with `IndexError`, as the other
    /// indexed calls do.
    pub(super) fn check_font_index(&self, py: Python<'_>, index: usize) -> PyResult<()> {
        let count = self
            .inner
            .font_record_count()
            .map_err(|e| docx_to_pyerr(py, e))?;
        if index >= count {
            return Err(PyIndexError::new_err(format!(
                "font record index {index} is out of range: the font table has {count} records"
            )));
        }
        Ok(())
    }
}
