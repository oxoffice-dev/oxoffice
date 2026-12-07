//! Saving a workbook: to bytes or to a file, staged in a sibling file and
//! renamed over the path, never over the file it was opened from unless
//! asked; the extension selects the class, and one that names another format
//! is refused.

use std::borrow::Cow;
use std::io::Cursor;
use std::path::Path;

use oxoffice_opc::{OpcError, OpcPackage, write_atomic_file};
use oxoffice_xlsx_oxml::namespaces::{content_types, rel_types, transitional_relationship_type};

use crate::signature;
use crate::{Error, Result, Workbook};

/// What a save does beyond writing the workbook.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveOptions {
    /// Replace the file the workbook was opened from. Off by default: a save
    /// refuses that file, so an edit never silently replaces its input. Even
    /// then the save refuses ([`Error::SourceChanged`]) when the file holds
    /// other bytes than it was opened from.
    /// Saves to bytes ignore it.
    pub overwrite_source: bool,
    /// Drop the cached value of every formula (and of every cell of an array
    /// formula's range), so that an application that does not calculate on
    /// open, as LibreOffice by default, computes them: the save asks for a
    /// calculation on open and removes the calculation chain, as a save
    /// after an edit does, even without one. A workbook without a formula is
    /// saved as it would be without it.
    pub drop_cached_values: bool,
}

/// The class of a workbook package, from its main content type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkbookClass {
    /// `.xlsx`
    Workbook,
    /// `.xlsm`
    MacroEnabledWorkbook,
    /// `.xltx`
    Template,
    /// `.xltm`
    MacroEnabledTemplate,
}

impl WorkbookClass {
    pub(crate) fn from_content_type(content_type: &str) -> Option<Self> {
        [
            WorkbookClass::Workbook,
            WorkbookClass::MacroEnabledWorkbook,
            WorkbookClass::Template,
            WorkbookClass::MacroEnabledTemplate,
        ]
        .into_iter()
        .find(|class| class.content_type().eq_ignore_ascii_case(content_type))
    }

    /// The class a file extension names.
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match extension.as_str() {
            "xlsx" => WorkbookClass::Workbook,
            "xlsm" => WorkbookClass::MacroEnabledWorkbook,
            "xltx" => WorkbookClass::Template,
            "xltm" => WorkbookClass::MacroEnabledTemplate,
            _ => return None,
        })
    }

    /// The extension of the class, without its dot.
    pub fn extension(self) -> &'static str {
        match self {
            WorkbookClass::Workbook => "xlsx",
            WorkbookClass::MacroEnabledWorkbook => "xlsm",
            WorkbookClass::Template => "xltx",
            WorkbookClass::MacroEnabledTemplate => "xltm",
        }
    }

    /// The main content type of the class.
    pub fn content_type(self) -> &'static str {
        match self {
            WorkbookClass::Workbook => content_types::WORKBOOK,
            WorkbookClass::MacroEnabledWorkbook => content_types::WORKBOOK_MACRO_ENABLED,
            WorkbookClass::Template => content_types::TEMPLATE,
            WorkbookClass::MacroEnabledTemplate => content_types::TEMPLATE_MACRO_ENABLED,
        }
    }

    pub fn is_macro_enabled(self) -> bool {
        matches!(
            self,
            WorkbookClass::MacroEnabledWorkbook | WorkbookClass::MacroEnabledTemplate
        )
    }
}

/// The extensions of other formats, which a save refuses: Excel's own
/// (binary, legacy and add-in workbooks and templates), OpenDocument, text
/// and web exports, the Word and PowerPoint formats, and PDF.
const OTHER_FORMAT_EXTENSIONS: &[&str] = &[
    "xls", "xlsb", "xla", "xlam", "xlt", "xlw", "ods", "csv", "tsv", "txt", "xml", "html", "htm",
    "json", "md", "doc", "docx", "docm", "dotx", "dotm", "ppt", "pptx", "pptm", "potx", "pdf",
];

impl Workbook {
    /// The bytes of the workbook as it stands, in its class, always plain:
    /// a password the workbook was opened with is not applied (use
    /// [`Workbook::to_encrypted_bytes`]).
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.to_bytes_with_options(SaveOptions::default())
    }

    /// The bytes of the workbook as it stands, saved with `options`, always
    /// plain.
    pub fn to_bytes_with_options(&self, options: SaveOptions) -> Result<Vec<u8>> {
        let mut bytes = Cursor::new(Vec::new());
        self.saved_package(options, None)?.write_to(&mut bytes)?;
        Ok(bytes.into_inner())
    }

    /// Saves the workbook to `path`.
    ///
    /// The bytes are staged in a synced sibling file and renamed over `path`
    /// through [`oxoffice_opc::write_atomic_file`], so a failed save leaves
    /// an existing file as it was. A symbolic link at `path` is kept and the
    /// file it names replaced; on Unix that file keeps its permission bits.
    ///
    /// A `.xlsx`, `.xlsm`, `.xltx` or `.xltm` extension selects the main
    /// content type. An extension that names another format (see
    /// [`Error::OtherFormatExtension`]: `.xls`, `.xlsb`, `.ods`, `.csv`,
    /// `.docx`, `.pdf` and the like) is refused, the file written being an
    /// Open XML workbook; only the last extension counts (`a.xls.xlsx` is
    /// saved). Any other extension, or none, keeps the class the workbook
    /// was opened with. A workbook that carries a VBA project cannot be
    /// saved under a macro-free extension ([`Error::MacroFreeExtension`]).
    ///
    /// A workbook opened from a file refuses to be saved over it, whatever
    /// the spelling of `path` (a symbolic link, a relative path, a hard
    /// link), with [`Error::OverwritesSource`];
    /// [`Workbook::save_with_options`] with
    /// [`SaveOptions::overwrite_source`] replaces it, unless the file holds
    /// other bytes than the workbook was opened from (someone else saved it
    /// since), which is [`Error::SourceChanged`] with nothing written.
    ///
    /// A workbook opened with a password ([`Workbook::open_encrypted`]) is
    /// saved protected with the same password; [`Workbook::remove_password`]
    /// makes the next save write a plain file.
    ///
    /// A signed workbook that was edited keeps its signatures as evidence,
    /// marked invalid: the save does not refuse.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        self.save_with_options(path, SaveOptions::default())
    }

    /// Saves to `path`, as [`Workbook::save`] does, with `options`. Over the
    /// source, `overwrite_source` saves only when the file still holds the
    /// bytes the workbook was opened from, or that the last save over it
    /// wrote.
    pub fn save_with_options<P: AsRef<Path>>(&self, path: P, options: SaveOptions) -> Result<()> {
        let path = path.as_ref();
        #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
        if let Some(password) = self.source.as_ref().and_then(|source| source.password()) {
            return self.save_encrypted_with_options(path, &password, options);
        }
        self.check_source(path, options)?;
        let mut bytes = Cursor::new(Vec::new());
        self.saved_package(options, self.class_for_path(path)?)?
            .write_to(&mut bytes)?;
        publish(path, bytes.get_ref())?;
        self.record_save(path, bytes.get_ref());
        Ok(())
    }

    /// The bytes of the workbook protected by `password` (Agile encryption).
    #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
    pub fn to_encrypted_bytes(&self, password: &str) -> Result<Vec<u8>> {
        self.to_encrypted_bytes_with_options(password, SaveOptions::default())
    }

    /// The bytes of the workbook protected by `password`, saved with
    /// `options`.
    #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
    pub fn to_encrypted_bytes_with_options(
        &self,
        password: &str,
        options: SaveOptions,
    ) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.saved_package(options, None)?
            .write_encrypted_to(&mut bytes, password)?;
        Ok(bytes)
    }

    /// Saves the workbook to `path` protected by `password`, as
    /// [`Workbook::save`] saves it. `password` is the one later
    /// [`Workbook::save`] calls keep, as a save with a new password does in
    /// Excel.
    #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
    pub fn save_encrypted<P: AsRef<Path>>(&self, path: P, password: &str) -> Result<()> {
        self.save_encrypted_with_options(path, password, SaveOptions::default())
    }

    /// Saves to `path` protected by `password`, with `options`.
    #[cfg(all(feature = "agile-encryption", not(target_arch = "wasm32")))]
    pub fn save_encrypted_with_options<P: AsRef<Path>>(
        &self,
        path: P,
        password: &str,
        options: SaveOptions,
    ) -> Result<()> {
        let path = path.as_ref();
        self.check_source(path, options)?;
        let mut bytes = Vec::new();
        self.saved_package(options, self.class_for_path(path)?)?
            .write_encrypted_to(&mut bytes, password)?;
        publish(path, &bytes)?;
        self.record_save(path, &bytes);
        if let Some(source) = &self.source {
            source.set_password(password);
        }
        Ok(())
    }

    /// Refuses a save to `path` that replaces the source, unless
    /// `options` allow it and the file still holds what the workbook was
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

    /// The class a save to `path` writes, when it is not the workbook's.
    fn class_for_path(&self, path: &Path) -> Result<Option<WorkbookClass>> {
        self.refuse_other_format(path)?;
        let Some(target) = WorkbookClass::from_path(path).filter(|target| *target != self.class)
        else {
            return Ok(None);
        };
        let carries_vba =
            self.package
                .get_part_rels(&self.workbook_part)
                .is_some_and(|relationships| {
                    relationships.items.iter().any(|relationship| {
                        transitional_relationship_type(&relationship.rel_type)
                            == rel_types::VBA_PROJECT
                    })
                });
        if carries_vba && !target.is_macro_enabled() {
            return Err(Error::MacroFreeExtension {
                path: path.to_path_buf(),
            });
        }
        Ok(Some(target))
    }

    /// Refuses an extension that names another format than the workbook
    /// written: the file would be an Open XML workbook under a legacy or
    /// foreign name, which Excel opens with a format warning.
    fn refuse_other_format(&self, path: &Path) -> Result<()> {
        let Some(extension) = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|extension| OTHER_FORMAT_EXTENSIONS.contains(&extension.as_str()))
        else {
            return Ok(());
        };
        let suggestion = match (extension.as_str(), self.class.is_macro_enabled()) {
            ("xlt", true) => "a .xltm template",
            ("xlt", false) => "a .xltx template",
            (_, true) => "a .xlsm workbook",
            (_, false) => "a .xlsx workbook",
        };
        Err(Error::OtherFormatExtension {
            path: path.to_path_buf(),
            extension,
            suggestion,
        })
    }

    /// The package a save writes: the workbook's own while nothing changes
    /// it, else a copy with the changes made ([`Workbook::write_staged_parts`]).
    /// A package signature the package no longer matches is marked invalidated.
    fn saved_package(
        &self,
        options: SaveOptions,
        class: Option<WorkbookClass>,
    ) -> Result<Cow<'_, OpcPackage>> {
        let drop = options.drop_cached_values && (self.calculates || self.holds_formula());
        let saved = if class.is_none() && !self.edited && !drop {
            Cow::Borrowed(&self.package)
        } else {
            let mut package = self.package.clone();
            if self.edited || drop {
                self.write_staged_parts(&mut package, drop)?;
            }
            if let Some(class) = class {
                package
                    .content_types
                    .add_override(&self.workbook_part, class.content_type());
            }
            Cow::Owned(package)
        };
        let invalidated = self.signature_invalid
            || self
                .signature_baseline
                .as_deref()
                .is_some_and(|baseline| !signature::unchanged(&saved, baseline));
        if !invalidated {
            return Ok(saved);
        }
        let mut package = saved.into_owned();
        signature::mark_invalidated(&mut package)?;
        Ok(Cow::Owned(package))
    }
}

fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_file(
        path,
        bytes,
        "oxoffice",
        "invalid workbook file name",
        "could not allocate workbook save staging file",
    )
    .map_err(OpcError::from)?;
    Ok(())
}
