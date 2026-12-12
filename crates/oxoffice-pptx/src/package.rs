//! Saving and committing: package classes, bytes, files, encryption and signatures, the staged package, and the checked commit of an edit.

use super::*;

/// The startup and macro class carried by a modern PresentationML package.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresentationPackageClass {
    Presentation,
    MacroEnabledPresentation,
    Template,
    MacroEnabledTemplate,
    Slideshow,
    MacroEnabledSlideshow,
}

impl PresentationPackageClass {
    pub(super) fn from_content_type(content_type: &str) -> Option<Self> {
        match content_type {
            content_types::PRESENTATION => Some(Self::Presentation),
            content_types::PRESENTATION_MACRO_ENABLED => Some(Self::MacroEnabledPresentation),
            content_types::PRESENTATION_TEMPLATE => Some(Self::Template),
            content_types::PRESENTATION_TEMPLATE_MACRO_ENABLED => Some(Self::MacroEnabledTemplate),
            content_types::SLIDESHOW => Some(Self::Slideshow),
            content_types::SLIDESHOW_MACRO_ENABLED => Some(Self::MacroEnabledSlideshow),
            _ => None,
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Presentation => content_types::PRESENTATION,
            Self::MacroEnabledPresentation => content_types::PRESENTATION_MACRO_ENABLED,
            Self::Template => content_types::PRESENTATION_TEMPLATE,
            Self::MacroEnabledTemplate => content_types::PRESENTATION_TEMPLATE_MACRO_ENABLED,
            Self::Slideshow => content_types::SLIDESHOW,
            Self::MacroEnabledSlideshow => content_types::SLIDESHOW_MACRO_ENABLED,
        }
    }

    /// The class that a `.pptx`, `.pptm`, `.potx`, `.potm`, `.ppsx`, or `.ppsm` path names.
    fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "pptx" => Some(Self::Presentation),
            "pptm" => Some(Self::MacroEnabledPresentation),
            "potx" => Some(Self::Template),
            "potm" => Some(Self::MacroEnabledTemplate),
            "ppsx" => Some(Self::Slideshow),
            "ppsm" => Some(Self::MacroEnabledSlideshow),
            _ => None,
        }
    }

    fn is_macro_enabled(self) -> bool {
        matches!(
            self,
            Self::MacroEnabledPresentation
                | Self::MacroEnabledTemplate
                | Self::MacroEnabledSlideshow
        )
    }
}

impl Presentation {
    // A save adds no issue to those the presentation was read with: what a
    // file came with is kept verbatim (a relationship to a missing part, a
    // media part nothing uses), what an edit made is a defect. Imported
    // ambiguous shape identities remain readable and source-preserved; they
    // cannot be newly created or edited past a checked structural boundary.
    pub(super) fn save_invariants_preserved(&self) -> bool {
        let mut read_with = None;
        self.validate().iter().all(|issue| {
            // Finite XML diagnostics remain report-only at ordinary save.
            // Checked replacement owns raw/staged source admission separately.
            if issue.is_report_only() {
                return true;
            }
            if let ValidationIssue::DuplicateShapeId { slide, .. } = issue
                && self.slides.get(*slide).is_some_and(|record| {
                    self.package
                        .get_part(&record.part_name)
                        .and_then(|xml| CT_Slide::from_xml(xml).ok())
                        .as_ref()
                        == Some(&record.slide)
                })
            {
                return true;
            }
            read_with
                .get_or_insert_with(|| self.issues_read_with())
                .contains(&self.located(issue))
        })
    }

    /// The issues of the package as it was read from bytes, located by part.
    fn issues_read_with(&self) -> Vec<(ValidationIssue, Option<String>)> {
        #[cfg(debug_assertions)]
        let read = self.read_package.as_deref();
        // Release builds skip the save check that asks.
        #[cfg(not(debug_assertions))]
        let read: Option<&OpcPackage> = None;
        let Some(read) = read else {
            return Vec::new();
        };
        let Ok(read) = Self::from_package(read.clone()) else {
            return Vec::new();
        };
        read.validate()
            .iter()
            .map(|issue| read.located(issue))
            .collect()
    }

    /// An issue with the slide or master it names by position named by its
    /// part instead, so that it compares across slides added or moved.
    fn located(&self, issue: &ValidationIssue) -> (ValidationIssue, Option<String>) {
        let mut issue = issue.clone();
        let part = match &mut issue {
            ValidationIssue::DuplicateShapeId { slide, .. }
            | ValidationIssue::SlideIdOutOfRange { slide, .. }
            | ValidationIssue::EmptyTextBody { slide, .. }
            | ValidationIssue::DuplicatePlaceholderIdx { slide, .. }
            | ValidationIssue::MissingLayoutRel { slide } => {
                let part = self
                    .slides
                    .get(*slide)
                    .map(|record| record.part_name.clone());
                *slide = 0;
                part
            }
            ValidationIssue::MissingThemeRel { master } => {
                let part = self
                    .masters
                    .get(*master)
                    .map(|record| record.part_name.clone());
                *master = 0;
                part
            }
            _ => None,
        };
        (issue, part)
    }

    /// Serialises the package through the deterministic OPC writer.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        debug_assert!(
            self.save_invariants_preserved(),
            "invalid presentation at byte save boundary: {:?}",
            self.validate()
        );
        let mut output = Cursor::new(Vec::new());
        self.saved_package()?.write_to(&mut output)?;
        Ok(output.into_inner())
    }

    /// The package [`Presentation::to_bytes`] writes.
    pub(super) fn saved_package(&self) -> Result<OpcPackage> {
        let package_signatures_invalidated = self.package_signatures_invalidated
            || self.retained_package_signature_would_be_invalidated()?;
        let mut package = self.staged_package(true)?;
        embedded::persist_invalidated_package_signature(
            &mut package,
            package_signatures_invalidated,
        )?;
        Ok(package)
    }

    /// The package that reading back what [`Presentation::to_bytes`] writes
    /// opens, or the error it raises. It is reread in memory when what the
    /// last opening parsed is known.
    pub(super) fn saved_package_read_back(&self) -> Result<OpcPackage> {
        debug_assert!(
            self.save_invariants_preserved(),
            "invalid presentation at byte save boundary: {:?}",
            self.validate()
        );
        let package = self.saved_package()?;
        if let Some(parsed) = self.parsed.as_deref() {
            return Ok(package.reread(&parsed.package)?);
        }
        let mut output = Cursor::new(Vec::new());
        package.write_to(&mut output)?;
        output.set_position(0);
        Ok(OpcPackage::from_reader(output)?)
    }

    /// Whether this presentation and `other` save to the same bytes: what
    /// comparing their [`Presentation::to_bytes`], this one's first, gives,
    /// without writing either ZIP. Packages read back are equal exactly when
    /// the bytes written are.
    #[doc(hidden)]
    pub fn saves_as(&self, other: &Presentation) -> Result<bool> {
        let same: Result<bool> = (|| {
            Ok(self
                .saved_package_read_back()?
                .same_package_as(&other.saved_package_read_back()?))
        })();
        // Debug builds, which run the binding tests, compare the bytes too.
        #[cfg(debug_assertions)]
        match (
            &same,
            (|| Ok::<_, Error>(self.to_bytes()? == other.to_bytes()?))(),
        ) {
            (Ok(same), Ok(bytes)) => assert_eq!(*same, bytes, "saves_as differs from to_bytes"),
            (Err(same), Err(bytes)) => assert_eq!(same.to_string(), bytes.to_string()),
            (same, bytes) => panic!("saves_as gives {same:?} where to_bytes gives {bytes:?}"),
        }
        same
    }

    /// Returns the exact modern package class carried by the main part.
    pub fn package_class(&self) -> Result<PresentationPackageClass> {
        let content_type = self
            .package
            .content_types
            .content_type_for(&self.presentation_part)
            .map(str::to_owned);
        PresentationPackageClass::from_content_type(content_type.as_deref().unwrap_or(""))
            .ok_or(Error::UnsupportedPackageClass { content_type })
    }

    /// Serialises an output copy with the selected package class.
    ///
    /// Executable payloads and every unrelated part and relationship remain
    /// byte-preserved. The live presentation keeps its original class.
    pub fn to_bytes_as(&self, class: PresentationPackageClass) -> Result<Vec<u8>> {
        debug_assert!(
            self.save_invariants_preserved(),
            "invalid presentation at package-class save boundary: {:?}",
            self.validate()
        );
        let class_changed = self.package_class()? != class;
        let preserve_signed_parts = self
            .package
            .package_rels
            .get_by_type(rel_types::DIGITAL_SIGNATURE_ORIGIN)
            .is_some();
        let package_signatures_invalidated = self.package_signatures_invalidated
            || self.retained_package_signature_would_be_invalidated()?
            || (class_changed && preserve_signed_parts);
        let mut package = self.staged_package(true)?;
        package
            .content_types
            .add_override(&self.presentation_part, class.content_type());
        embedded::persist_invalidated_package_signature(
            &mut package,
            package_signatures_invalidated,
        )?;
        let mut output = Cursor::new(Vec::new());
        package.write_to(&mut output)?;
        Ok(output.into_inner())
    }

    /// Serialises the package bytes that [`Presentation::save`] writes to
    /// `path`, plain: a password the presentation was opened with is not
    /// applied (use [`Presentation::to_encrypted_bytes`]).
    pub fn to_bytes_for_path<P: AsRef<Path>>(&self, path: P) -> Result<Vec<u8>> {
        let Some(target) = PresentationPackageClass::from_path(path.as_ref()) else {
            return self.to_bytes();
        };
        let current = self.package_class()?;
        if target == current {
            return self.to_bytes();
        }
        let carries_vba = self
            .package
            .get_part_rels(&self.presentation_part)
            .is_some_and(|relationships| {
                relationships.get_by_type(rel_types::VBA_PROJECT).is_some()
            });
        if carries_vba && !target.is_macro_enabled() {
            return Err(invalid_presentation_mutation(
                "save",
                format!(
                    "{} cannot be written: the presentation carries a VBA project and the extension names a macro-free class, save it as .pptm, .potm, or .ppsm",
                    path.as_ref().display()
                ),
            ));
        }
        self.to_bytes_as(target)
    }

    /// Serialises the current presentation through the fixed Agile write profile.
    #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
    pub fn to_encrypted_bytes(&self, password: &str) -> Result<Vec<u8>> {
        let package_signatures_invalidated = self.package_signatures_invalidated
            || self.retained_package_signature_would_be_invalidated()?;
        let mut package = self.staged_package(true)?;
        embedded::persist_invalidated_package_signature(
            &mut package,
            package_signatures_invalidated,
        )?;
        let mut output = Vec::new();
        package.write_encrypted_to(&mut output, password)?;
        Ok(output)
    }

    /// Verifies signatures against the current staged presentation package.
    /// The signatures of a presentation edited since it was signed are
    /// reported invalid.
    ///
    /// Cryptographic validity authenticates the embedded certificate's key. It
    /// does not establish certificate-chain trust, which remains caller policy.
    #[cfg(feature = "digital-signatures")]
    pub fn verify_signatures(&self) -> Result<Vec<SignatureReport>> {
        Ok(self.staged_package(true)?.verify_signatures()?)
    }

    /// Signs the current staged presentation with the strict RSA-SHA256 profile.
    ///
    /// The private key must be PKCS#8 DER or one unencrypted PRIVATE KEY PEM
    /// block. The certificate must be X.509 DER or one CERTIFICATE PEM block.
    /// The live package changes only after the shared signer verifies the cloned
    /// candidate with complete coverage. Certificate-chain trust remains caller
    /// policy.
    #[cfg(all(feature = "digital-signatures", not(target_arch = "wasm32")))]
    pub fn sign(
        &mut self,
        private_key_pkcs8_der: &[u8],
        certificate_der: &[u8],
    ) -> Result<SignatureReport> {
        let mut candidate = self.staged_package(true)?;
        let report = candidate.sign(private_key_pkcs8_der, certificate_der)?;
        if !report.cryptographically_valid || !report.coverage_complete {
            return Err(OpcError::SignatureCreationFailed(
                "staged presentation signature did not verify with complete coverage".to_owned(),
            )
            .into());
        }
        self.package = candidate;
        self.signature_baseline = embedded::signature_baseline(&self.package);
        Ok(report)
    }
}

impl Presentation {
    pub(super) fn staged_package(
        &self,
        preserve_unchanged_modelled_parts: bool,
    ) -> Result<OpcPackage> {
        self.stage_package(preserve_unchanged_modelled_parts, None)
    }

    /// The package to read `slides` (ascending, distinct) from, as
    /// `staged_package(false)` gives them: the other slides keep the bytes
    /// the package holds, and the document properties and the thumbnail are
    /// not brought up to date, so that reading one slide does not cost the
    /// deck. Never saved.
    pub(super) fn staged_package_for_slides(&self, slides: &[usize]) -> Result<OpcPackage> {
        self.stage_package(false, Some(slides))
    }

    fn stage_package(
        &self,
        preserve_unchanged_modelled_parts: bool,
        only_slides: Option<&[usize]>,
    ) -> Result<OpcPackage> {
        if self.core_properties_dirty
            && self
                .package
                .package_rels
                .get_by_type(rel_types::CORE_PROPERTIES)
                .is_none()
            && self.package.contains_part(&self.core_properties_part_name)
        {
            return Err(Error::CorePropertiesPartCollision {
                part_name: self.core_properties_part_name.clone(),
            });
        }
        let mut package = self.package.clone();
        self.media_store.write_new_parts(&mut package);
        if let Some(properties) = self
            .core_properties
            .as_ref()
            .filter(|_| self.core_properties_dirty)
        {
            // The part the file holds is patched field by field, as
            // set_core_properties does: an untouched field keeps its bytes.
            let source = self
                .package
                .package_rels
                .get_by_type(rel_types::CORE_PROPERTIES)
                .and_then(|_| self.package.get_part(&self.core_properties_part_name));
            // A part the patch cannot express exactly (an empty value, a
            // duplicate or nested element) is written whole, as before.
            // Written whole, a character the file held as a reference has to
            // go: no XML reader takes it written out.
            let held = source.and_then(|source| CoreProperties::from_xml(source).ok());
            let patched = source.zip(held.as_ref()).and_then(|(source, old)| {
                oxoffice_opc::properties::patch_core_properties(source, old, properties).ok()
            });
            let xml = match patched {
                Some(xml) => xml,
                None => {
                    let mut whole = properties.clone();
                    whole.drop_held_non_xml_characters(held.as_ref());
                    whole.to_xml().map_err(|error| Error::MalformedPart {
                        part_name: self.core_properties_part_name.clone(),
                        message: error.to_string(),
                    })?
                }
            };
            package.set_part(&self.core_properties_part_name, xml);
            package.content_types.add_override(
                &self.core_properties_part_name,
                content_types::CORE_PROPERTIES,
            );
            if package
                .package_rels
                .get_by_type(rel_types::CORE_PROPERTIES)
                .is_none()
            {
                let target = self
                    .core_properties_part_name
                    .strip_prefix('/')
                    .unwrap_or(&self.core_properties_part_name);
                package.package_rels.add(rel_types::CORE_PROPERTIES, target);
            }
        }
        // Whether presentation.xml changed, and whether its slide list did:
        // app.xml's title lists and text counts are then stale.
        let compare = |old: Option<&CT_Presentation>| {
            (
                old != Some(&self.presentation),
                old.is_none_or(|old| old.slide_ids != self.presentation.slide_ids),
            )
        };
        let (presentation_changed, slide_list_changed) = match self
            .parsed
            .as_deref()
            .and_then(|parsed| parsed.presentation(&self.package, &self.presentation_part))
        {
            Some(parsed) => compare(Some(&**parsed)),
            None => compare(
                self.package
                    .get_part(&self.presentation_part)
                    .and_then(|xml| CT_Presentation::from_xml(xml).ok())
                    .as_ref(),
            ),
        };
        // Whether anything that can change the first slide changed: the
        // presentation part (slide size, slide list), a slide, a master, a
        // layout, a theme, or any part written in place (a chart, a picture,
        // a media file). The package thumbnail pictures the first slide and
        // may then be stale, so it goes. A notes-only or docProps-only edit
        // keeps it.
        // Whether a master, a layout or a theme changed: app.xml's title lists name
        // them too (the fonts and themes), and go stale.
        let mut design_changed = self.design_parts_edited_in_place();
        let mut appearance_changed =
            presentation_changed || slide_list_changed || self.package_edited_in_place();
        if !preserve_unchanged_modelled_parts || presentation_changed {
            package.set_part(
                &self.presentation_part,
                self.presentation
                    .to_xml()
                    .map_err(|error| Error::MalformedPart {
                        part_name: self.presentation_part.clone(),
                        message: error.to_string(),
                    })?,
            );
        }
        if let Some(part_name) = self
            .comment_authors_part
            .as_ref()
            .filter(|_| self.comment_authors_dirty)
        {
            package.set_part(
                part_name,
                self.comment_authors
                    .to_xml()
                    .map_err(|error| Error::MalformedPart {
                        part_name: part_name.clone(),
                        message: error.to_string(),
                    })?,
            );
            package
                .content_types
                .add_override(part_name, content_types::POWERPOINT_AUTHORS);
        }
        if let (Some(part_name), Some(master)) = (
            self.notes_master_part
                .as_ref()
                .filter(|_| self.notes_master_dirty),
            &self.notes_master,
        ) {
            package.set_part(
                part_name,
                master.to_xml().map_err(|error| Error::MalformedPart {
                    part_name: part_name.clone(),
                    message: error.to_string(),
                })?,
            );
        }
        if let (Some(part_name), Some(master)) = (
            self.handout_master_part
                .as_ref()
                .filter(|_| self.handout_master_dirty),
            &self.handout_master,
        ) {
            package.set_part(
                part_name,
                master.to_xml().map_err(|error| Error::MalformedPart {
                    part_name: part_name.clone(),
                    message: error.to_string(),
                })?,
            );
        }
        for record in self.masters.iter().filter(|record| record.dirty) {
            let master = record
                .master
                .as_ref()
                .map_err(|message| Error::MalformedPart {
                    part_name: record.part_name.clone(),
                    message: message.clone(),
                })?;
            let original = self
                .package
                .get_part(&record.part_name)
                .and_then(|xml| CT_SlideMaster::from_xml(xml).ok());
            if original.as_ref() != Some(master) {
                appearance_changed = true;
                design_changed = true;
                package.set_part(
                    &record.part_name,
                    master.to_xml().map_err(|error| Error::MalformedPart {
                        part_name: record.part_name.clone(),
                        message: error.to_string(),
                    })?,
                );
            }
        }
        for record in self.layouts.iter().filter(|record| record.dirty) {
            let original = self
                .package
                .get_part(&record.part_name)
                .and_then(|xml| CT_SlideLayout::from_xml(xml).ok());
            if original.as_ref() != Some(&record.layout) {
                appearance_changed = true;
                design_changed = true;
                package.set_part(
                    &record.part_name,
                    record
                        .layout
                        .to_xml()
                        .map_err(|error| Error::MalformedPart {
                            part_name: record.part_name.clone(),
                            message: error.to_string(),
                        })?,
                );
            }
        }
        for record in self.themes.iter().filter(|record| record.dirty) {
            let original = self
                .package
                .get_part(&record.part_name)
                .and_then(|xml| CT_OfficeStyleSheet::from_xml(xml).ok());
            if original.as_ref() != Some(&record.theme) {
                appearance_changed = true;
                design_changed = true;
                package.set_part(
                    &record.part_name,
                    record
                        .theme
                        .to_xml()
                        .map_err(|error| Error::MalformedPart {
                            part_name: record.part_name.clone(),
                            message: error.to_string(),
                        })?,
                );
            }
        }
        // What app.xml must follow: its counts after a slide, its notes or
        // the slide list changed; its title lists and text counts go after
        // the slide list or a slide's content changed, not after a hide or a
        // show alone.
        let mut counts_changed = slide_list_changed;
        let mut text_changed = slide_list_changed;
        let mut visibility_changed = false;
        for (index, record) in self.slides.iter().enumerate() {
            if only_slides.is_some_and(|slides| slides.binary_search(&index).is_err()) {
                continue;
            }
            // A record parsed from the bytes its parts still hold is unchanged
            // without parsing them again.
            let parsed = self
                .parsed
                .as_deref()
                .filter(|parsed| parsed.holds_slide(record, index));
            let parsed_from =
                |part: &str| parsed.is_some_and(|parsed| parsed.same_bytes(&self.package, part));
            let mut slide_changed = false;
            if !parsed_from(&record.part_name) {
                let old = self
                    .package
                    .get_part(&record.part_name)
                    .and_then(|xml| CT_Slide::from_xml(xml).ok());
                slide_changed = old.as_ref() != Some(&record.slide);
                if slide_changed {
                    // A hide or a show alone changes no text.
                    let shown_alike = old.is_some_and(|mut old| {
                        old.set_hidden(record.slide.hidden());
                        old == record.slide
                    });
                    appearance_changed = true;
                    if shown_alike {
                        visibility_changed = true;
                    } else {
                        counts_changed = true;
                        text_changed = true;
                    }
                }
            }
            if !preserve_unchanged_modelled_parts || slide_changed {
                package.set_part(
                    &record.part_name,
                    record
                        .slide
                        .to_xml()
                        .map_err(|error| Error::MalformedPart {
                            part_name: record.part_name.clone(),
                            message: error.to_string(),
                        })?,
                );
            }
            if let Some(notes) = &record.notes {
                let notes_changed = !parsed_from(&notes.part_name) && {
                    self.package
                        .get_part(&notes.part_name)
                        .and_then(|xml| CT_NotesSlide::from_xml(xml).ok())
                        .as_ref()
                        != Some(&notes.notes)
                };
                // The notes count follows a notes text set or cleared.
                counts_changed |= notes_changed;
                if !preserve_unchanged_modelled_parts || notes_changed {
                    package.set_part(
                        &notes.part_name,
                        notes.notes.to_xml().map_err(|error| Error::MalformedPart {
                            part_name: notes.part_name.clone(),
                            message: error.to_string(),
                        })?,
                    );
                }
            }
            if let Some(comments) = record.comments.as_ref().filter(|comments| comments.dirty) {
                package.set_part(
                    &comments.part_name,
                    comments
                        .comments
                        .to_xml()
                        .map_err(|error| Error::MalformedPart {
                            part_name: comments.part_name.clone(),
                            message: error.to_string(),
                        })?,
                );
                package
                    .content_types
                    .add_override(&comments.part_name, content_types::POWERPOINT_COMMENTS);
            }
        }
        if only_slides.is_some() {
            return Ok(package);
        }
        if appearance_changed {
            crate::properties::drop_thumbnail(&mut package);
        }
        // PowerPoint rewrites app.xml on every save; a save after a slide edit
        // refreshes the counts and drops what oxoffice does not recount.
        if (counts_changed || visibility_changed || design_changed)
            && let Some((part, xml, _)) = self
                .refreshed_application_properties(counts_changed, text_changed || design_changed)?
        {
            package.set_part(&part, xml);
        }
        Ok(package)
    }

    /// Saves the deterministic package bytes to a path.
    ///
    /// The bytes are staged in a synced sibling file and renamed over `path`
    /// through [`oxoffice_opc::write_atomic_file`], so a failed save leaves an
    /// existing file as it was. A symbolic link at `path` is kept and the file
    /// it names is replaced, and on Unix that file keeps its permission bits.
    ///
    /// A `.pptx`, `.pptm`, `.potx`, `.potm`, `.ppsx`, or `.ppsm` extension
    /// selects the main part content type, so a template saved as `.pptx`
    /// declares a presentation. Any other extension keeps the opened class,
    /// and `save_encrypted` ignores the extension. When the class changes, a
    /// presentation part that carries a VBA project
    /// cannot be saved under a macro-free extension, because the project
    /// would remain in a file that claims to carry none.
    /// [`Presentation::save_as_package_class`] performs that conversion
    /// explicitly and keeps the VBA part.
    ///
    /// A presentation opened from a file refuses to be saved over that file,
    /// whatever the spelling of `path` (a symbolic link, a relative path, a
    /// hard link), with [`Error::OverwritesSource`]. This differs from
    /// python-pptx. [`Presentation::save_with_options`] with
    /// [`SaveOptions::overwrite_source`] replaces it.
    ///
    /// A presentation opened with a password
    /// ([`Presentation::open_encrypted`]) is saved protected with the same
    /// password; [`Presentation::remove_password`] makes the next save write
    /// a plain file.
    ///
    /// A signed presentation that was edited keeps its signatures as
    /// evidence, marked invalid: the save does not refuse, and
    /// [`Presentation::verify_signatures`] reports them invalid.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        self.save_with_options(path, SaveOptions::default())
    }

    /// Saves to a path, as [`Presentation::save`] does, with `options`.
    pub fn save_with_options<P: AsRef<Path>>(&self, path: P, options: SaveOptions) -> Result<()> {
        self.check_source(path.as_ref(), options)?;
        debug_assert!(
            self.save_invariants_preserved(),
            "invalid presentation at path save boundary: {:?}",
            self.validate()
        );
        let bytes = self.protect(self.to_bytes_for_path(path.as_ref())?)?;
        write_atomic_file(
            path.as_ref(),
            &bytes,
            "oxoffice",
            "invalid PowerPoint package file name",
            "could not allocate PowerPoint package save staging file",
        )
        .map_err(OpcError::from)?;
        self.record_save(path.as_ref(), &bytes);
        Ok(())
    }

    /// `plain` as the file a save writes: protected with the password the
    /// presentation keeps, if it keeps one.
    fn protect(&self, plain: Vec<u8>) -> Result<Vec<u8>> {
        #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
        if let Some(password) = self.source.as_ref().and_then(|source| source.password()) {
            return Ok(OpcPackage::encrypt_bytes(&plain, &password)?);
        }
        Ok(plain)
    }

    /// Refuses a save to `path` that replaces the source, unless
    /// `options` allow it and the file still holds what the presentation was
    /// opened from.
    fn check_source(&self, path: &Path, options: SaveOptions) -> Result<()> {
        let Some(source) = self.source.as_ref().filter(|source| source.is_source(path)) else {
            return Ok(());
        };
        if !options.overwrite_source {
            return Err(Error::OverwritesSource {
                path: path.to_path_buf(),
            });
        }
        if source.changed_since_open(path).map_err(OpcError::from)? {
            return Err(Error::SourceChanged {
                path: path.to_path_buf(),
            });
        }
        Ok(())
    }

    /// After a save over the source, the source is what that save wrote.
    fn record_save(&self, path: &Path, bytes: &[u8]) {
        if let Some(source) = &self.source {
            source.record_save(path, bytes);
        }
    }

    /// Saves a password-protected presentation through an atomic path publication.
    ///
    /// `password` is the one later [`Presentation::save`] calls keep, as a
    /// save with a new password does in PowerPoint.
    ///
    /// A presentation opened from a file refuses to be saved over that file,
    /// as [`Presentation::save`] does;
    /// [`Presentation::save_encrypted_with_options`] replaces it.
    #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
    pub fn save_encrypted<P: AsRef<Path>>(&self, path: P, password: &str) -> Result<()> {
        self.save_encrypted_with_options(path, password, SaveOptions::default())
    }

    /// Saves a password-protected presentation, as
    /// [`Presentation::save_encrypted`] does, with `options`.
    #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
    pub fn save_encrypted_with_options<P: AsRef<Path>>(
        &self,
        path: P,
        password: &str,
        options: SaveOptions,
    ) -> Result<()> {
        self.check_source(path.as_ref(), options)?;
        let bytes = self.to_encrypted_bytes(password)?;
        write_atomic_file(
            path.as_ref(),
            &bytes,
            "oxoffice",
            "invalid file name",
            "could not allocate encrypted-save staging file",
        )
        .map_err(OpcError::from)?;
        self.record_save(path.as_ref(), &bytes);
        if let Some(source) = &self.source {
            source.set_password(password);
        }
        Ok(())
    }

    /// Saves a slideshow package without changing later ordinary saves.
    pub fn save_as_show<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        self.save_as_package_class(path, PresentationPackageClass::Slideshow)
    }

    /// Saves an output copy with the selected modern package class.
    ///
    /// The file is replaced the way [`Presentation::save`] replaces it.
    pub fn save_as_package_class<P: AsRef<Path>>(
        &self,
        path: P,
        class: PresentationPackageClass,
    ) -> Result<()> {
        let bytes = self.protect(self.to_bytes_as(class)?)?;
        write_atomic_file(
            path.as_ref(),
            &bytes,
            "oxoffice",
            "invalid PowerPoint package file name",
            "could not allocate PowerPoint package save staging file",
        )
        .map_err(OpcError::from)?;
        // Written over the source, this is what the source holds now.
        self.record_save(path.as_ref(), &bytes);
        Ok(())
    }
}

impl Presentation {
    /// Reopen validates the changed source before any live record is replaced.
    pub(super) fn commit_owned_parts(&mut self, xml_owner: Option<ShapeOwner>) -> Result<()> {
        *self = self.checked_commit(|staged| {
            let mut package = staged.staged_package(true)?;
            let mut forced_changed = false;
            if let Some(owner) = xml_owner {
                // A checked XML edit may change retained root attributes which
                // rendering-model equality intentionally does not compare.
                // Force only this actual part, preserving all unrelated sources.
                let name = staged.owner_part_name(owner)?.to_owned();
                let xml = staged.checked_owner_xml(PptXmlOwner::Part(owner))?;
                forced_changed = staged.package.get_part(&name) != Some(xml.as_slice());
                package.set_part(&name, xml);
            }
            let invalidated = staged.package_signatures_invalidated
                || staged.retained_package_signature_would_be_invalidated()?
                || forced_changed
                    && staged
                        .package
                        .package_rels
                        .get_by_type(rel_types::DIGITAL_SIGNATURE_ORIGIN)
                        .is_some();
            embedded::persist_invalidated_package_signature(&mut package, invalidated)?;
            let mut reopened = staged.reopen_staged(package)?;
            reopened.embedded_invalidated_signatures =
                staged.embedded_invalidated_signatures.clone();
            reopened.package_signatures_invalidated = invalidated;
            Ok(reopened)
        })?;
        Ok(())
    }

    /// Opens `package` again, as writing it and reading the bytes back
    /// does. With what the last opening parsed, the package is reread in
    /// memory, each record whose part bytes it still shares is reused, and
    /// only new media are hashed. Without it, the package goes through the
    /// ZIP.
    pub(super) fn reopen(&self, package: OpcPackage) -> Result<Self> {
        self.reopen_carrying(package, false)
    }

    /// Opens again, as [`Self::reopen`] does, a `package` this presentation
    /// staged (`staged_package`, `saved_package`): the presentation part
    /// the staging wrote is taken back as the model it wrote it from, when
    /// reading that model's XML gives it again, instead of being parsed (its
    /// slide list follows the deck). Debug builds check it against the
    /// reopening through the ZIP (`checked_commit`).
    pub(super) fn reopen_staged(&self, package: OpcPackage) -> Result<Self> {
        self.reopen_carrying(package, true)
    }

    fn reopen_carrying(&self, package: OpcPackage, staged: bool) -> Result<Self> {
        let Some(parsed) = self.parsed.as_deref() else {
            let mut output = Cursor::new(Vec::new());
            package.write_to(&mut output)?;
            let mut reopened = Self::from_bytes(output.get_ref())?;
            reopened.source = self.source.clone();
            #[cfg(debug_assertions)]
            {
                reopened.read_package = self.read_package.clone();
            }
            return Ok(reopened);
        };
        let written = package
            .parts
            .get(&self.presentation_part)
            .filter(|_| staged && self.presentation.rereads_alike(&parsed.presentation.1))
            .filter(|now| {
                !(self.package.parts.get(&self.presentation_part))
                    .is_some_and(|then| Arc::ptr_eq(then, now))
            })
            .cloned();
        let package = package.reread(&parsed.package)?;
        let written = written.as_ref().map(|bytes| (bytes, &self.presentation));
        let mut reopened =
            Self::from_package_reusing(package, Some((parsed, &self.media_store)), written)?;
        reopened.parsed = Some(Arc::new(Parsed::of(&reopened, Some(parsed))));
        reopened.baseline = Some(Arc::new(reopened.package.clone()));
        reopened.source = self.source.clone();
        #[cfg(debug_assertions)]
        {
            reopened.read_package = self.read_package.clone();
        }
        Ok(reopened)
    }

    /// Runs `commit` on this staged presentation. Debug builds, which run the
    /// binding tests, run it again on a copy that forgets what the last
    /// opening parsed, so that it stages by parsing every slide part and
    /// reopens through the ZIP as every commit did before, and assert that
    /// both give the same presentation or the same error.
    pub(super) fn checked_commit(&self, commit: impl Fn(&Self) -> Result<Self>) -> Result<Self> {
        let committed = commit(self);
        #[cfg(debug_assertions)]
        {
            let mut through_zip = self.clone();
            through_zip.parsed = None;
            let expected = commit(&through_zip);
            assert_same_commit(&committed, &expected);
        }
        committed
    }
}

impl Presentation {
    /// Whether a master, a layout or a theme part differs from the baseline: an edit that
    /// writes it directly (a theme's name or colours) changes what app.xml's title lists name.
    fn design_parts_edited_in_place(&self) -> bool {
        let Some(base) = self.baseline.as_deref() else {
            return false;
        };
        let themes = self.masters.iter().filter_map(|record| {
            crate::related_internal_part(&self.package, &record.part_name, rel_types::THEME)
                .ok()
                .flatten()
        });
        let names = (self.masters.iter().map(|record| record.part_name.clone()))
            .chain(self.layouts.iter().map(|record| record.part_name.clone()))
            .chain(self.themes.iter().map(|record| record.part_name.clone()))
            .chain(themes);
        names.into_iter().any(
            |name| match (base.parts.get(&name), self.package.parts.get(&name)) {
                (Some(then), Some(now)) => !(Arc::ptr_eq(now, then) || now == then),
                (None, None) => false,
                _ => true,
            },
        )
    }

    /// Whether any part outside `docProps/` and the signature parts, or any relationship of one, was
    /// added, removed or changed since the package was opened or last
    /// committed, by an edit that writes the package directly (a chart's data,
    /// a picture, a media file, a SmartArt drawing). Slides, layouts, masters
    /// and themes edited through their models are caught by the staging
    /// itself. Without a baseline (a package built in memory) it is false.
    fn package_edited_in_place(&self) -> bool {
        let Some(base) = self.baseline.as_deref() else {
            return false;
        };
        let owned =
            |name: &str| !name.starts_with("/docProps/") && !name.starts_with("/_xmlsignatures/");
        let same = |name: &String, now: &Arc<Vec<u8>>| {
            base.parts
                .get(name)
                .is_some_and(|then| Arc::ptr_eq(now, then) || now == then)
        };
        let now_parts = self.package.parts.iter().filter(|(name, _)| owned(name));
        let then_parts = base.parts.keys().filter(|name| owned(name));
        let now_rels = self
            .package
            .part_rels
            .iter()
            .filter(|(name, _)| owned(name));
        let then_rels = base.part_rels.keys().filter(|name| owned(name));
        now_parts.clone().count() != then_parts.count()
            || now_parts
                .into_iter()
                .any(|(name, bytes)| !same(name, bytes))
            || now_rels.clone().count() != then_rels.count()
            || now_rels
                .into_iter()
                .any(|(name, rels)| base.part_rels.get(name).map(|r| &r.items) != Some(&rels.items))
            || self.media_store.has_new_media()
    }

    pub(super) fn commit_candidate(&mut self, staged: Self) -> Result<()> {
        *self = staged.checked_commit(|staged| {
            let package_signatures_invalidated = staged.package_signatures_invalidated
                || staged.retained_package_signature_would_be_invalidated()?;
            let mut package = staged.staged_package(true)?;
            embedded::persist_invalidated_package_signature(
                &mut package,
                package_signatures_invalidated,
            )?;
            let mut reopened = staged.reopen_staged(package)?;
            reopened.embedded_invalidated_signatures =
                staged.embedded_invalidated_signatures.clone();
            reopened.package_signatures_invalidated = package_signatures_invalidated;
            Ok(reopened)
        })?;
        Ok(())
    }
}

/// Asserts that a commit gives what the commit through the ZIP gives: the
/// same error, or the same package, the same records (their models and
/// their XML), the same media store and the same package a save stages. A
/// difference panics naming the part or the field that differs.
#[cfg(debug_assertions)]
fn assert_same_commit(committed: &Result<Presentation>, through_zip: &Result<Presentation>) {
    fn xml<E: std::fmt::Display>(xml: std::result::Result<Vec<u8>, E>) -> String {
        match xml {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) => format!("error: {error}"),
        }
    }
    /// Each field of `presentation` a commit sets, named, as its debug text.
    fn state(presentation: &Presentation) -> Vec<(String, String)> {
        let mut fields = Vec::new();
        let mut field = |name: String, value: String| fields.push((name, value));
        let part = &presentation.presentation_part;
        field("presentation part name".to_string(), part.clone());
        field(
            format!("{part}: XML"),
            xml(presentation.presentation.to_xml()),
        );
        // A commit may keep the model it wrote instead of parsing what it
        // wrote: the lists and sizes later edits work on, beside its XML. (A
        // model read from a file and one read from its own XML may keep
        // their namespace declarations apart and still write the same XML.)
        let model = &presentation.presentation;
        field(
            format!("{part}: slide and master lists, sizes"),
            format!(
                "{:#?}",
                (
                    &model.slide_ids,
                    &model.slide_master_ids,
                    &model.slide_size,
                    &model.notes_size
                )
            ),
        );
        field(
            "core properties".to_owned(),
            format!(
                "{:?} {:?} {}",
                presentation
                    .core_properties
                    .as_ref()
                    .map(|properties| xml(properties.to_xml())),
                presentation.core_properties_part_name,
                presentation.core_properties_dirty
            ),
        );
        field(
            "application properties".to_owned(),
            format!(
                "{:?}",
                presentation
                    .application_properties
                    .as_ref()
                    .map(|p| xml(p.to_xml()))
            ),
        );
        field(
            "custom properties".to_owned(),
            format!(
                "{:?}",
                presentation
                    .custom_properties
                    .as_ref()
                    .map(|p| xml(p.to_xml()))
            ),
        );
        field(
            "comment authors".to_owned(),
            format!(
                "{:?} {} {}",
                presentation.comment_authors_part,
                xml(presentation.comment_authors.to_xml()),
                presentation.comment_authors_dirty
            ),
        );
        field(
            "notes master".to_owned(),
            format!(
                "{:?} {:?} {}",
                presentation.notes_master_part,
                presentation
                    .notes_master
                    .as_ref()
                    .map(|master| xml(master.to_xml())),
                presentation.notes_master_dirty
            ),
        );
        field(
            "handout master".to_owned(),
            format!(
                "{:?} {:?} {}",
                presentation.handout_master_part,
                presentation
                    .handout_master
                    .as_ref()
                    .map(|master| xml(master.to_xml())),
                presentation.handout_master_dirty
            ),
        );
        let mut invalidated = (presentation.embedded_invalidated_signatures.iter())
            .cloned()
            .collect::<Vec<_>>();
        invalidated.sort();
        field(
            "signatures".to_owned(),
            format!(
                "{invalidated:?} {}",
                presentation.package_signatures_invalidated
            ),
        );
        field(
            "theme count".to_owned(),
            presentation.themes.len().to_string(),
        );
        field(
            "slide count".to_owned(),
            presentation.slides.len().to_string(),
        );
        for record in &presentation.slides {
            let slide = &record.part_name;
            field(format!("{slide}: id"), record.id.to_string());
            field(format!("{slide}: XML"), xml(record.slide.to_xml()));
            field(
                format!("{slide}: notes"),
                format!(
                    "{:?}",
                    (record.notes.as_ref())
                        .map(|notes| (notes.part_name.clone(), xml(notes.notes.to_xml())))
                ),
            );
            field(
                format!("{slide}: comments"),
                format!(
                    "{:?}",
                    record.comments.as_ref().map(|comments| {
                        (
                            comments.part_name.clone(),
                            xml(comments.comments.to_xml()),
                            comments.dirty,
                        )
                    })
                ),
            );
        }
        field(
            "layout count".to_owned(),
            presentation.layouts.len().to_string(),
        );
        for record in &presentation.layouts {
            field(
                format!("{}: layout", record.part_name),
                format!("{} {}", xml(record.layout.to_xml()), record.dirty),
            );
        }
        field(
            "master count".to_owned(),
            presentation.masters.len().to_string(),
        );
        for record in &presentation.masters {
            let master = match &record.master {
                Ok(master) => xml(master.to_xml()),
                Err(message) => format!("unprojectable: {message}"),
            };
            field(
                format!("{}: master", record.part_name),
                format!("{:?} {master} {}", record.id, record.dirty),
            );
        }
        let mut media = (presentation.media_store.by_id.iter())
            .map(|(id, bucket)| {
                let bucket = bucket
                    .iter()
                    .map(|entry| {
                        (
                            entry.part_name.clone(),
                            entry.bytes.clone(),
                            entry.extension.clone(),
                            entry.content_type.clone(),
                            entry.newly_inserted,
                        )
                    })
                    .collect::<Vec<_>>();
                (id.0, bucket)
            })
            .collect::<Vec<_>>();
        media.sort();
        field("media store".to_owned(), format!("{media:?}"));
        field(
            "parsed".to_owned(),
            presentation.parsed.is_some().to_string(),
        );
        fields
    }
    /// The first field that differs, with the first line of its text that
    /// differs.
    fn assert_same_state(committed: &Presentation, through_zip: &Presentation) {
        let (committed, through_zip) = (state(committed), state(through_zip));
        for ((name, left), (other, right)) in committed.iter().zip(&through_zip) {
            assert_eq!(
                name, other,
                "a commit has other records than its ZIP round trip"
            );
            if left != right {
                let line = (left.lines().zip(right.lines()))
                    .position(|(left, right)| left != right)
                    .unwrap_or_else(|| left.lines().count().min(right.lines().count()));
                let at = |text: &str| text.lines().nth(line).unwrap_or("(end)").to_owned();
                let before = (left.lines().skip(line.saturating_sub(4)).take(line.min(4)))
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(" ");
                panic!(
                    "a commit differs from its ZIP round trip in {name}, line {} (after {before:?}): \
                     {:?} where {:?}",
                    line + 1,
                    at(left),
                    at(right)
                );
            }
        }
    }
    /// The first part, relationship set or content type that differs.
    fn package_difference(committed: &OpcPackage, through_zip: &OpcPackage) -> String {
        if committed.content_types != through_zip.content_types {
            return "the content types".to_owned();
        }
        let mut names = (committed.parts.keys().chain(through_zip.parts.keys()))
            .cloned()
            .collect::<Vec<_>>();
        names.sort();
        names.dedup();
        for name in &names {
            if committed.parts.get(name) != through_zip.parts.get(name) {
                return format!("part {name}");
            }
        }
        let mut owners = (committed
            .part_rels
            .keys()
            .chain(through_zip.part_rels.keys()))
        .cloned()
        .collect::<Vec<_>>();
        owners.sort();
        owners.dedup();
        for owner in &owners {
            let items = |package: &OpcPackage| {
                package
                    .part_rels
                    .get(owner)
                    .map(|relationships| relationships.items.clone())
            };
            if items(committed) != items(through_zip) {
                return format!("the relationships of {owner}");
            }
        }
        if committed.package_rels.items != through_zip.package_rels.items {
            return "the package relationships".to_owned();
        }
        "the bytes a save writes for the relationships or the content types".to_owned()
    }
    fn same_package(committed: &OpcPackage, through_zip: &OpcPackage, what: &str) {
        assert!(
            committed.same_package_as(through_zip),
            "a commit gives another {what} than its ZIP round trip: {} differs",
            package_difference(committed, through_zip)
        );
    }
    match (committed, through_zip) {
        (Ok(committed), Ok(through_zip)) => {
            same_package(&committed.package, &through_zip.package, "package");
            assert_same_state(committed, through_zip);
            match (
                committed.staged_package(true),
                through_zip.staged_package(true),
            ) {
                (Ok(committed), Ok(through_zip)) => {
                    same_package(&committed, &through_zip, "saved package")
                }
                (committed, through_zip) => assert_eq!(
                    committed.err().map(|error| error.to_string()),
                    through_zip.err().map(|error| error.to_string()),
                    "a commit saves otherwise than its ZIP round trip"
                ),
            }
        }
        (Err(committed), Err(through_zip)) => assert_eq!(
            committed.to_string(),
            through_zip.to_string(),
            "a commit fails otherwise than its ZIP round trip"
        ),
        (committed, through_zip) => panic!(
            "a commit gives {:?} where its ZIP round trip gives {:?}",
            committed.as_ref().map(|_| ()),
            through_zip.as_ref().map(|_| ())
        ),
    }
}

#[cfg(all(test, debug_assertions, feature = "default-template"))]
mod save_check {
    use super::*;

    const IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

    #[test]
    fn the_save_check_takes_the_issues_a_file_came_with_and_refuses_new_ones() {
        let mut clean = Presentation::new().unwrap();
        clean.add_slide(0).unwrap();
        let clean = Presentation::from_bytes(&clean.to_bytes().unwrap()).unwrap();
        let slide = clean.slides[0].part_name.clone();
        let dangling = |package: &mut OpcPackage| {
            package.get_or_create_part_rels(&slide).add_with_id(
                "rId99",
                IMAGE,
                "../media/missing.png",
            );
        };

        let mut read_with = clean.package.clone();
        dangling(&mut read_with);
        let mut bytes = Cursor::new(Vec::new());
        read_with.write_to(&mut bytes).unwrap();
        let read_with = Presentation::from_bytes(bytes.get_ref()).unwrap();
        assert!(!read_with.validate().is_empty());
        assert!(read_with.save_invariants_preserved());

        let mut edited = clean.clone();
        dangling(&mut edited.package);
        assert!(!edited.validate().is_empty());
        assert!(!edited.save_invariants_preserved());
    }
}
