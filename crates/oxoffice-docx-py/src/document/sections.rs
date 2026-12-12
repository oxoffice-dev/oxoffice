//! Section handles and snapshots, and the note policy a section takes.

use super::*;

impl PySectionHandle {
    fn validate(&self, py: Python<'_>) -> PyResult<()> {
        let document = self.document.borrow(py);
        self.path
            .validate_scopes(
                &document.revisions,
                "section",
                "Re-fetch it with document.section(index).",
            )
            .map_err(|error| crate::stale_to_pyerr(py, error))?;
        if !document.owners.iter().any(|owner| {
            owner.owner.same_state(&self.owner)
                && matches!(owner.route_shape(), WordOwnerLocation::Section(index) if *index == self.index)
        }) {
            return Err(PyValueError::new_err(
                "section physical owner is no longer current",
            ));
        }
        if self.index >= document.inner.section_count() {
            return Err(PyIndexError::new_err("section index out of range"));
        }
        Ok(())
    }

    fn snapshot(&self, py: Python<'_>) -> PyResult<PySection> {
        self.validate(py)?;
        Ok(section_snapshot(
            self.document
                .borrow(py)
                .inner
                .section(self.index)
                .expect("validated section"),
        ))
    }

    fn geometry(&mut self, py: Python<'_>, name: &str, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.validate(py)?;
        crate::required_length(
            &value,
            &format!("SectionHandle.{name}"),
            crate::LengthUnit::PageGeometry,
        )?;
        // python-docx's `top_margin` and the others name the same margins.
        let name = match name {
            "top_margin" => "margin_top",
            "right_margin" => "margin_right",
            "bottom_margin" => "margin_bottom",
            "left_margin" => "margin_left",
            name => name,
        };
        let value = Some(value.unbind());
        let mut document = self.document.borrow_mut(py);
        document.update_section(
            py,
            self.index,
            None,
            if name == "page_width" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            if name == "page_height" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            if name == "margin_top" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            if name == "margin_right" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            if name == "margin_bottom" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            if name == "margin_left" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            if name == "gutter" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            None,
            None,
            None,
            if name == "header_distance" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            if name == "footer_distance" {
                value.as_ref().map(|value| value.bind(py).clone())
            } else {
                None
            },
            None,
            None,
        )?;
        Ok(())
    }

    fn furniture(
        &self,
        py: Python<'_>,
        kind: oxoffice_docx::HeaderFooterKind,
        variant: oxoffice_docx::HdrFtrType,
    ) -> PyResult<PyHeaderFooter> {
        self.validate(py)?;
        Ok(PyHeaderFooter {
            document: self.document.clone_ref(py),
            index: self.index,
            kind,
            variant,
            path: self
                .document
                .borrow(py)
                .capture_owner(
                    &WordOwnerLocation::Section(self.index),
                    self.path.segs.clone(),
                    WordView::Content,
                    None,
                )?
                .0,
        })
    }
}

#[pymethods]
impl PySectionHandle {
    /// This section itself, for python-docx code that reads ``.element``.
    #[getter]
    fn element<'py>(slf: &Bound<'py, Self>) -> Bound<'py, Self> {
        slf.clone()
    }

    /// The ``w:sectPr`` element of the section as an XML string.
    #[getter]
    fn xml(&self, py: Python<'_>) -> PyResult<String> {
        self.validate(py)?;
        let bytes = self
            .document
            .borrow(py)
            .inner
            .section_properties_xml(self.index)
            .map_err(|error| docx_to_pyerr(py, error))?;
        String::from_utf8(bytes).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    // The section's properties are replaced in place and published as the
    // header and footer edits are: a change of what the section shows
    // retires that section's header and footer handles, a change of its
    // properties alone retires nothing, and every other handle stays.
    /// Replace the properties of the section with ``xml``, a ``w:sectPr`` element. The handle stays valid; the
    /// section's header and footer handles are retired when what it shows changes. Start from ``xml``: the refusals
    /// are those of ``Paragraph.replace_xml``.
    fn replace_xml(&mut self, py: Python<'_>, xml: &str) -> PyResult<()> {
        self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        let index = self.index;
        document.edit_story_parts(py, "Section.replace_xml", |document| {
            document.replace_section_properties_xml(index, xml)
        })?;
        let (next, next_owner) = document.capture_owner(
            &WordOwnerLocation::Section(self.index),
            smallvec![],
            WordView::Owner,
            None,
        )?;
        self.path = next;
        self.owner = next_owner;
        Ok(())
    }

    /// The page width in EMU, read and written; ``None`` when the section sets none. Assign a ``Length`` or an
    /// integer EMU; a bare int below 0.05 inch (45720) other than 0 raises ``ValueError``, use ``Twips(1440)`` or
    /// ``Inches(1)``. Reads an ``Emu``.
    #[getter]
    fn page_width(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.page_width)
    }
    #[setter]
    fn set_page_width(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "page_width", value)
    }
    /// The page height in EMU, read and written; ``None`` when the section sets none.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn page_height(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.page_height)
    }
    #[setter]
    fn set_page_height(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "page_height", value)
    }
    /// The top margin in EMU, read and written; ``None`` when the section sets none. ``top_margin`` is the
    /// python-docx name.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn margin_top(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_top)
    }
    #[setter]
    fn set_margin_top(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "margin_top", value)
    }
    /// The right margin in EMU, read and written; ``None`` when the section sets none. ``right_margin`` is the
    /// python-docx name.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn margin_right(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_right)
    }
    #[setter]
    fn set_margin_right(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "margin_right", value)
    }
    /// The bottom margin in EMU, read and written; ``None`` when the section sets none. ``bottom_margin`` is the
    /// python-docx name.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn margin_bottom(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_bottom)
    }
    #[setter]
    fn set_margin_bottom(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "margin_bottom", value)
    }
    /// The left margin in EMU, read and written; ``None`` when the section sets none. ``left_margin`` is the
    /// python-docx name.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn margin_left(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_left)
    }
    #[setter]
    fn set_margin_left(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "margin_left", value)
    }
    /// The top margin in EMU: the python-docx name of ``margin_top``.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn top_margin(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_top)
    }
    #[setter]
    fn set_top_margin(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "top_margin", value)
    }
    /// The right margin in EMU: the python-docx name of ``margin_right``.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn right_margin(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_right)
    }
    #[setter]
    fn set_right_margin(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "right_margin", value)
    }
    /// The bottom margin in EMU: the python-docx name of ``margin_bottom``.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn bottom_margin(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_bottom)
    }
    #[setter]
    fn set_bottom_margin(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "bottom_margin", value)
    }
    /// The left margin in EMU: the python-docx name of ``margin_left``.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn left_margin(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.margin_left)
    }
    #[setter]
    fn set_left_margin(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "left_margin", value)
    }
    /// The gutter margin in EMU, read and written; ``None`` when the section sets none.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn gutter(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.gutter)
    }
    #[setter]
    fn set_gutter(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "gutter", value)
    }
    /// The distance from the top edge of the page to the header in EMU, read and written.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn header_distance(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.header_distance)
    }
    #[setter]
    fn set_header_distance(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "header_distance", value)
    }
    /// The distance from the bottom edge of the page to the footer in EMU, read and written.
    /// Reads an ``Emu``. A bare int below 0.05 inch (45720) other than 0 raises ``ValueError`` as ``page_width`` does.
    #[getter]
    fn footer_distance(&self, py: Python<'_>) -> PyResult<Option<EmuLength>> {
        Ok(self.snapshot(py)?.footer_distance)
    }
    #[setter]
    fn set_footer_distance(&mut self, py: Python<'_>, value: Bound<'_, PyAny>) -> PyResult<()> {
        self.geometry(py, "footer_distance", value)
    }
    /// ``"portrait"`` or ``"landscape"``. Assigning the other value swaps the page width and height.
    #[getter]
    fn orientation(&self, py: Python<'_>) -> PyResult<Option<String>> {
        Ok(self.snapshot(py)?.orientation)
    }
    #[setter]
    fn set_orientation(&mut self, py: Python<'_>, value: &str) -> PyResult<()> {
        self.validate(py)?;
        self.document.borrow_mut(py).update_section(
            py,
            self.index,
            Some(value),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )?;
        Ok(())
    }
    /// Whether the first page has its own header and footer (``first_page_header`` and ``first_page_footer``).
    /// Writing into a first-page story turns it on. Assign a ``bool``.
    #[getter]
    fn different_first_page_header_footer(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.snapshot(py)?.different_first_page.unwrap_or(false))
    }
    #[setter]
    fn set_different_first_page_header_footer(
        &mut self,
        py: Python<'_>,
        value: bool,
    ) -> PyResult<()> {
        self.validate(py)?;
        self.document.borrow_mut(py).update_section(
            py,
            self.index,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(value),
            None,
        )?;
        Ok(())
    }
    /// Set how the section numbers and places its notes. ``family`` is ``"footnote"`` or ``"endnote"``; ``format`` is
    /// ``"decimal"``, ``"upperRoman"``, ``"lowerRoman"``, ``"upperLetter"``, ``"lowerLetter"`` or ``"chicago"``
    /// (default: decimal for footnotes, lower roman for endnotes); ``start`` the first number (default 1);
    /// ``restart`` ``"continuous"``, ``"eachSect"`` or ``"eachPage"``; ``placement`` ``"pageBottom"``,
    /// ``"beneathText"``, ``"sectEnd"`` or ``"docEnd"`` (default: page bottom for footnotes, document end for
    /// endnotes). ``ValueError`` for another value.
    #[pyo3(signature = (family, *, format=None, start=None, restart="continuous", placement=None))]
    fn set_note_policy(
        &mut self,
        py: Python<'_>,
        family: &str,
        format: Option<&str>,
        start: Option<&Bound<'_, PyAny>>,
        restart: &str,
        placement: Option<&str>,
    ) -> PyResult<()> {
        self.validate(py)?;
        let (family, policy) = checked_note_policy(family, format, start, restart, placement)?;
        // A section property edit, as the geometry setters make: it changes
        // no element a handle names, so it publishes nothing.
        let mut document = self.document.borrow_mut(py);
        // Under tracked changes, the edit is written as a section change.
        let before = document.inner.section_properties_before_edit(self.index);
        document
            .inner
            .section_mut(self.index)
            .ok_or_else(|| PyIndexError::new_err("section index out of range"))?
            .set_note_policy(family, policy)
            .map_err(|error| docx_to_pyerr(py, error))?;
        if let Some(before) = before {
            document
                .inner
                .redline_section_edit(self.index, before)
                .map_err(|error| docx_to_pyerr(py, error))?;
        }
        #[cfg(debug_assertions)]
        assert_section_edit_leaves_body_savable(&document.inner);
        Ok(())
    }

    /// Set the page border of one ``edge`` (``"top"``, ``"left"``, ``"bottom"``, ``"right"``). ``style`` is a border
    /// style name, ``width`` is in eighths of a point, ``space`` the distance from the text in points, ``color`` six
    /// hex digits without ``#``.
    #[pyo3(signature = (edge, *, style="single", width=8, space=0, color="000000"))]
    fn set_page_border(
        &mut self,
        py: Python<'_>,
        edge: &str,
        style: &str,
        width: u32,
        space: u32,
        color: &str,
    ) -> PyResult<()> {
        self.validate(py)?;
        // A section property edit, as the geometry setters make: it changes
        // no element a handle names, so it publishes nothing.
        let mut document = self.document.borrow_mut(py);
        // Under tracked changes, the edit is written as a section change.
        let before = document.inner.section_properties_before_edit(self.index);
        document
            .inner
            .section_mut(self.index)
            .ok_or_else(|| PyIndexError::new_err("section index out of range"))?
            .set_page_border(edge, style, width, space, color)
            .map_err(|error| docx_to_pyerr(py, error))?;
        if let Some(before) = before {
            document
                .inner
                .redline_section_edit(self.index, before)
                .map_err(|error| docx_to_pyerr(py, error))?;
        }
        #[cfg(debug_assertions)]
        assert_section_edit_leaves_body_savable(&document.inner);
        Ok(())
    }

    /// Author actual DrawingML text, with styled real text in both representations. ``width``, ``height`` and
    /// ``font_size`` are required lengths; ``variant`` is ``"default"``, ``"first"`` or ``"even"`` (``ValueError``
    /// otherwise); ``rotation`` is in degrees, ``color`` six hex digits without ``#``, ``font_family`` a font name and
    /// ``opacity`` runs from 0 to 1. Google Docs drops it.
    #[allow(clippy::too_many_arguments)] // Keep explicit checked public watermark operands.
    #[pyo3(signature = (text, *, width, height, font_size, variant="default", rotation=315.0, color="D9D9D9", font_family="Calibri", opacity=0.5))]
    fn set_text_watermark(
        &mut self,
        py: Python<'_>,
        text: &str,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
        font_size: &Bound<'_, PyAny>,
        variant: &str,
        rotation: f64,
        color: &str,
        font_family: &str,
        opacity: f64,
    ) -> PyResult<()> {
        self.validate(py)?;
        let variant = match variant {
            "default" => oxoffice_docx::HdrFtrType::Default,
            "first" => oxoffice_docx::HdrFtrType::First,
            "even" => oxoffice_docx::HdrFtrType::Even,
            _ => {
                return Err(PyValueError::new_err(
                    "watermark variant must be default, first or even",
                ));
            }
        };
        let width = crate::required_length(
            width,
            "SectionHandle.set_text_watermark(width)",
            crate::LengthUnit::Emu,
        )?;
        let height = crate::required_length(
            height,
            "SectionHandle.set_text_watermark(height)",
            crate::LengthUnit::Emu,
        )?;
        let font_size = crate::required_length(
            font_size,
            "SectionHandle.set_text_watermark(font_size)",
            crate::LengthUnit::HalfPoints,
        )?;
        let mut document = self.document.borrow_mut(py);
        let index = self.index;
        document.edit_story_parts(py, "SectionHandle.set_text_watermark", |document| {
            document.set_drawingml_text_watermark_for(
                index,
                variant,
                text,
                oxoffice_docx::TextWatermarkOptions {
                    width: oxoffice_docx::Length::emu(width),
                    height: oxoffice_docx::Length::emu(height),
                    rotation_degrees: rotation,
                    color: color.to_owned(),
                    font_family: Some(font_family.to_owned()),
                    opacity,
                },
                oxoffice_docx::Length::emu(font_size),
            )
        })?;
        let (next, next_owner) = document.capture_owner(
            &WordOwnerLocation::Section(self.index),
            smallvec![],
            WordView::Owner,
            None,
        )?;
        self.path = next;
        self.owner = next_owner;
        Ok(())
    }

    /// Add an image watermark to the section's header of ``variant`` (``"default"``, ``"first"`` or ``"even"``).
    /// ``data`` is the image bytes, ``width`` and ``height`` are required lengths in EMU, ``rotation`` is in degrees
    /// and ``opacity`` runs from 0 to 1. Google Docs drops it.
    #[allow(clippy::too_many_arguments)] // Explicit checked watermark operands.
    #[pyo3(signature = (data, filename, *, width, height, variant="default", rotation=0.0, opacity=0.5))]
    fn set_image_watermark(
        &mut self,
        py: Python<'_>,
        data: &[u8],
        filename: &str,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
        variant: &str,
        rotation: f64,
        opacity: f64,
    ) -> PyResult<()> {
        self.validate(py)?;
        let variant = match variant {
            "default" => oxoffice_docx::HdrFtrType::Default,
            "first" => oxoffice_docx::HdrFtrType::First,
            "even" => oxoffice_docx::HdrFtrType::Even,
            _ => {
                return Err(PyValueError::new_err(
                    "watermark variant must be default, first or even",
                ));
            }
        };
        let width = crate::required_length(
            width,
            "SectionHandle.set_image_watermark(width)",
            crate::LengthUnit::Emu,
        )?;
        let height = crate::required_length(
            height,
            "SectionHandle.set_image_watermark(height)",
            crate::LengthUnit::Emu,
        )?;
        let mut document = self.document.borrow_mut(py);
        let index = self.index;
        document.edit_story_parts(py, "SectionHandle.set_image_watermark", |document| {
            document.set_drawingml_image_watermark_for(
                index,
                variant,
                data,
                filename,
                oxoffice_docx::ImageWatermarkOptions {
                    width: oxoffice_docx::Length::emu(width),
                    height: oxoffice_docx::Length::emu(height),
                    rotation_degrees: rotation,
                    opacity,
                },
            )
        })?;
        let (next, next_owner) = document.capture_owner(
            &WordOwnerLocation::Section(self.index),
            smallvec![],
            WordView::Owner,
            None,
        )?;
        self.path = next;
        self.owner = next_owner;
        Ok(())
    }

    /// Remove the watermark of the header of ``variant`` (``"default"``, ``"first"`` or ``"even"``); nothing happens
    /// when there is none.
    #[pyo3(signature = (*, variant="default"))]
    fn remove_watermark(&mut self, py: Python<'_>, variant: &str) -> PyResult<()> {
        self.validate(py)?;
        let variant = match variant {
            "default" => oxoffice_docx::HdrFtrType::Default,
            "first" => oxoffice_docx::HdrFtrType::First,
            "even" => oxoffice_docx::HdrFtrType::Even,
            _ => {
                return Err(PyValueError::new_err(
                    "watermark variant must be default, first or even",
                ));
            }
        };
        let mut document = self.document.borrow_mut(py);
        let index = self.index;
        document.edit_story_parts(py, "SectionHandle.remove_watermark", |document| {
            document.remove_drawingml_watermark_for(index, variant)
        })?;
        let (next, next_owner) = document.capture_owner(
            &WordOwnerLocation::Section(self.index),
            smallvec![],
            WordView::Owner,
            None,
        )?;
        self.path = next;
        self.owner = next_owner;
        Ok(())
    }

    /// The ``HeaderFooter`` handle of the default header. A new document's header holds no paragraph: add one with
    /// ``add_paragraph``. Re-fetch it from ``document.section(i)`` after an edit.
    #[getter]
    fn header(&self, py: Python<'_>) -> PyResult<PyHeaderFooter> {
        self.furniture(
            py,
            oxoffice_docx::HeaderFooterKind::Header,
            oxoffice_docx::HdrFtrType::Default,
        )
    }
    /// The ``HeaderFooter`` handle of the first-page header. Writing into it turns
    /// ``different_first_page_header_footer`` on.
    #[getter]
    fn first_page_header(&self, py: Python<'_>) -> PyResult<PyHeaderFooter> {
        self.furniture(
            py,
            oxoffice_docx::HeaderFooterKind::Header,
            oxoffice_docx::HdrFtrType::First,
        )
    }
    /// The ``HeaderFooter`` handle of the header of even pages. Writing into it turns
    /// ``odd_and_even_pages_header_footer`` on in the document settings.
    #[getter]
    fn even_page_header(&self, py: Python<'_>) -> PyResult<PyHeaderFooter> {
        self.furniture(
            py,
            oxoffice_docx::HeaderFooterKind::Header,
            oxoffice_docx::HdrFtrType::Even,
        )
    }
    /// The ``HeaderFooter`` handle of the default footer. Re-fetch it from ``document.section(i)`` after an edit.
    #[getter]
    fn footer(&self, py: Python<'_>) -> PyResult<PyHeaderFooter> {
        self.furniture(
            py,
            oxoffice_docx::HeaderFooterKind::Footer,
            oxoffice_docx::HdrFtrType::Default,
        )
    }
    /// The ``HeaderFooter`` handle of the first-page footer. Writing into it turns
    /// ``different_first_page_header_footer`` on.
    #[getter]
    fn first_page_footer(&self, py: Python<'_>) -> PyResult<PyHeaderFooter> {
        self.furniture(
            py,
            oxoffice_docx::HeaderFooterKind::Footer,
            oxoffice_docx::HdrFtrType::First,
        )
    }
    /// The ``HeaderFooter`` handle of the footer of even pages. Writing into it turns
    /// ``odd_and_even_pages_header_footer`` on in the document settings.
    #[getter]
    fn even_page_footer(&self, py: Python<'_>) -> PyResult<PyHeaderFooter> {
        self.furniture(
            py,
            oxoffice_docx::HeaderFooterKind::Footer,
            oxoffice_docx::HdrFtrType::Even,
        )
    }
}

pub(super) fn checked_note_policy(
    family: &str,
    format: Option<&str>,
    start: Option<&Bound<'_, PyAny>>,
    restart: &str,
    placement: Option<&str>,
) -> PyResult<(oxoffice_docx::NoteFamily, oxoffice_docx::NotePolicy)> {
    let family = match family {
        "footnote" => oxoffice_docx::NoteFamily::Footnote,
        "endnote" => oxoffice_docx::NoteFamily::Endnote,
        _ => {
            return Err(PyValueError::new_err(
                "note family must be footnote or endnote",
            ));
        }
    };
    // Without a format Word numbers footnotes 1, 2, 3 and endnotes i, ii, iii.
    let format = match format {
        None if family == oxoffice_docx::NoteFamily::Endnote => {
            oxoffice_docx::NoteNumberFormat::LowerRoman
        }
        None => oxoffice_docx::NoteNumberFormat::Decimal,
        Some(format) => match format {
            "decimal" => oxoffice_docx::NoteNumberFormat::Decimal,
            "upperRoman" => oxoffice_docx::NoteNumberFormat::UpperRoman,
            "lowerRoman" => oxoffice_docx::NoteNumberFormat::LowerRoman,
            "upperLetter" => oxoffice_docx::NoteNumberFormat::UpperLetter,
            "lowerLetter" => oxoffice_docx::NoteNumberFormat::LowerLetter,
            "chicago" => oxoffice_docx::NoteNumberFormat::Chicago,
            _ => return Err(PyValueError::new_err("unsupported note number format")),
        },
    };
    let start = match start {
        None => 1,
        Some(value) if value.is_instance_of::<PyBool>() => {
            return Err(PyTypeError::new_err(
                "note numbering start must be an integer, not bool",
            ));
        }
        Some(value) => value.extract::<u32>()?,
    };
    let restart = match restart {
        "continuous" => oxoffice_docx::NoteRestart::Continuous,
        "eachSect" => oxoffice_docx::NoteRestart::EachSection,
        "eachPage" => oxoffice_docx::NoteRestart::EachPage,
        _ => return Err(PyValueError::new_err("unsupported note restart")),
    };
    let placement = match placement {
        None if family == oxoffice_docx::NoteFamily::Footnote => {
            oxoffice_docx::NotePlacement::PageBottom
        }
        None => oxoffice_docx::NotePlacement::DocumentEnd,
        Some("pageBottom") => oxoffice_docx::NotePlacement::PageBottom,
        Some("beneathText") => oxoffice_docx::NotePlacement::BeneathText,
        Some("sectEnd") => oxoffice_docx::NotePlacement::SectionEnd,
        Some("docEnd") => oxoffice_docx::NotePlacement::DocumentEnd,
        _ => return Err(PyValueError::new_err("unsupported note placement")),
    };
    Ok((
        family,
        oxoffice_docx::NotePolicy {
            format,
            start,
            restart,
            placement,
        },
    ))
}

/// A length read from a section: an ``Emu``, an ``int`` the length setters take back as given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmuLength(pub i64);

impl<'py> IntoPyObject<'py> for EmuLength {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = PyErr;

    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        py.import("oxoffice.docx")?.getattr("Emu")?.call1((self.0,))
    }
}

/// A read-only snapshot of the page setup of one section, from ``Document.sections`` or ``Document.update_section``.
/// Lengths are ``Emu`` integers, which the length arguments of ``update_section`` take back as given. Use ``Document.section(i)`` for the live ``SectionHandle``, which also reaches headers
/// and footers.
#[pyclass(name = "Section", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PySection {
    /// The position of the section in the document, from 0.
    pub ordinal: usize,
    /// Whether this is the last section, the one whose properties end the body.
    pub is_final: bool,
    /// ``"portrait"`` or ``"landscape"``, or ``None`` when the section does not say.
    pub orientation: Option<String>,
    /// The page width in EMU (an ``Emu``), or ``None`` when the section sets none.
    pub page_width: Option<EmuLength>,
    /// The page height in EMU (an ``Emu``), or ``None`` when the section sets none.
    pub page_height: Option<EmuLength>,
    /// The top margin in EMU, or ``None`` when the section sets none.
    pub margin_top: Option<EmuLength>,
    /// The right margin in EMU, or ``None`` when the section sets none.
    pub margin_right: Option<EmuLength>,
    /// The bottom margin in EMU, or ``None`` when the section sets none.
    pub margin_bottom: Option<EmuLength>,
    /// The left margin in EMU, or ``None`` when the section sets none.
    pub margin_left: Option<EmuLength>,
    /// The gutter margin, added on the binding side, in EMU, or ``None`` when the section sets none.
    pub gutter: Option<EmuLength>,
    /// The number of text columns, or ``None`` when the section does not set it (one column).
    pub column_count: Option<u32>,
    /// The space between text columns in EMU, or ``None`` when the section sets none.
    pub column_spacing: Option<EmuLength>,
    /// The page number the section restarts at, or ``None`` when its numbering continues.
    pub page_number_start: Option<u32>,
    /// The distance from the top edge of the page to the header in EMU, or ``None`` when the section sets none.
    pub header_distance: Option<EmuLength>,
    /// The distance from the bottom edge of the page to the footer in EMU, or ``None`` when the section sets none.
    pub footer_distance: Option<EmuLength>,
    /// Whether the first page has its own header and footer, or ``None`` when the section does not say.
    pub different_first_page: Option<bool>,
    /// How the section starts (``"nextPage"``, ``"continuous"``, ``"evenPage"``, ``"oddPage"``, ``"nextColumn"``), or
    /// ``None`` when the section does not say (a new page).
    pub break_type: Option<String>,
}

impl PySection {
    fn live_section_alternative(&self, property: &str) -> PyResult<()> {
        Err(pyo3::exceptions::PyNotImplementedError::new_err(format!(
            "Section is a snapshot; use document.section({}).{}",
            self.ordinal, property,
        )))
    }
}

#[pymethods]
impl PySection {
    /// Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).left_margin``, the
    /// live handle.
    #[getter]
    fn left_margin(&self) -> PyResult<()> {
        self.live_section_alternative("left_margin")
    }
    #[setter]
    fn set_left_margin(&self, _value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.live_section_alternative("left_margin")
    }
    /// Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).header``, the live
    /// handle.
    #[getter]
    fn header(&self) -> PyResult<()> {
        self.live_section_alternative("header")
    }
    /// Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).footer``, the live
    /// handle.
    #[getter]
    fn footer(&self) -> PyResult<()> {
        self.live_section_alternative("footer")
    }
    /// Not available on a snapshot: raises ``NotImplementedError`` naming ``document.section(i).first_page_header``,
    /// the live handle.
    #[getter]
    fn first_page_header(&self) -> PyResult<()> {
        self.live_section_alternative("first_page_header")
    }
    /// Not available on a snapshot: raises ``NotImplementedError`` naming
    /// ``document.section(i).different_first_page_header_footer``, the live handle.
    #[getter]
    fn different_first_page_header_footer(&self) -> PyResult<()> {
        self.live_section_alternative("different_first_page_header_footer")
    }
    #[setter]
    fn set_different_first_page_header_footer(&self, _value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.live_section_alternative("different_first_page_header_footer")
    }

    #[new]
    #[pyo3(signature = (*, ordinal, is_final, orientation, page_width, page_height, margin_top, margin_right, margin_bottom, margin_left, gutter, column_count, column_spacing, page_number_start, header_distance, footer_distance, different_first_page, break_type))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        ordinal: usize,
        is_final: bool,
        orientation: Option<String>,
        page_width: Option<i64>,
        page_height: Option<i64>,
        margin_top: Option<i64>,
        margin_right: Option<i64>,
        margin_bottom: Option<i64>,
        margin_left: Option<i64>,
        gutter: Option<i64>,
        column_count: Option<u32>,
        column_spacing: Option<i64>,
        page_number_start: Option<u32>,
        header_distance: Option<i64>,
        footer_distance: Option<i64>,
        different_first_page: Option<bool>,
        break_type: Option<String>,
    ) -> Self {
        Self {
            ordinal,
            is_final,
            orientation,
            page_width: page_width.map(EmuLength),
            page_height: page_height.map(EmuLength),
            margin_top: margin_top.map(EmuLength),
            margin_right: margin_right.map(EmuLength),
            margin_bottom: margin_bottom.map(EmuLength),
            margin_left: margin_left.map(EmuLength),
            gutter: gutter.map(EmuLength),
            column_count,
            column_spacing: column_spacing.map(EmuLength),
            page_number_start,
            header_distance: header_distance.map(EmuLength),
            footer_distance: footer_distance.map(EmuLength),
            different_first_page,
            break_type,
        }
    }
}

/// Debug oracle of a section edit made in place (decision 2 of the edit-cost
/// spec): the save is no longer made at the edit, so debug builds check that a
/// body a typed edit can leave savable still saves after it.
#[cfg(debug_assertions)]
fn assert_section_edit_leaves_body_savable(document: &oxoffice_docx::Document) {
    if document.unsavable_body_edit().is_none()
        && let Err(error) = document.clone_for_staging().to_bytes()
    {
        panic!("a section edit left a savable body unsavable: {error}");
    }
}
