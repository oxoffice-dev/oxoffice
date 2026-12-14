//! Error types for the oxoffice-docx high-level API.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{}", opc_message(.0))]
    Opc(#[from] oxoffice_opc::OpcError),

    #[error("OXML parsing error: {0}")]
    Oxml(#[from] oxoffice_docx_oxml::OxmlError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("layout error: {0}")]
    Layout(#[from] oxoffice_layout::LayoutError),

    #[error("PDF conformance error: {0}")]
    Pdf(#[from] oxoffice_pdf::PdfError),

    #[error("raster export error: {0}")]
    Raster(#[from] oxoffice_pdf::RasterError),

    #[error("document has no main document part")]
    NoDocumentPart,

    #[error("image dimensions are unavailable for {filename}")]
    UnavailableImageDimensions { filename: String },

    #[error("RTF parse error at byte {offset}: {message}")]
    Rtf { offset: usize, message: String },

    #[error("HTML import error at {location}: {message}")]
    Html { location: String, message: String },

    #[error("MHTML error in {part:?} at byte {offset}: {message}")]
    Mhtml {
        part: Option<String>,
        offset: u64,
        message: String,
    },

    #[error("ODT import error in {part:?} at byte {offset}: {message}")]
    Odt {
        part: Option<String>,
        offset: u64,
        message: String,
    },

    #[error("{operation} failed: {message}")]
    InvalidEmbeddedMutation {
        operation: &'static str,
        message: String,
    },

    #[error(
        "refusing to save over {}, the file this document was opened from; pass overwrite_source to replace it",
        path.display()
    )]
    OverwritesSource { path: std::path::PathBuf },

    #[error(
        "refusing to save over {}: the file changed since this document was opened; open it again and redo the edits",
        path.display()
    )]
    SourceChanged { path: std::path::PathBuf },

    #[error(
        "refusing to write the fixed document over {}, the file it is read from: name a new file",
        path.display()
    )]
    FixOverwritesInput { path: std::path::PathBuf },

    #[error("story location error: {0}")]
    Story(#[from] crate::document::StoryError),

    #[error("{0}")]
    Other(String),
}

impl Error {
    /// The conversion of an I/O error on `path` (as given) to an error that
    /// names it, for `map_err(Error::io_at(path))`.
    pub fn io_at(path: impl AsRef<std::path::Path>) -> impl FnOnce(std::io::Error) -> Error {
        let path = path.as_ref().to_path_buf();
        move |source| Error::Opc(oxoffice_opc::OpcError::IoAt { path, source })
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The message of a package error: a wrong password reads as plain as the
/// workbook's and the presentation's, the others keep their prefix.
fn opc_message(error: &oxoffice_opc::OpcError) -> String {
    match error {
        #[cfg(feature = "agile-encryption")]
        oxoffice_opc::OpcError::InvalidPassword => error.to_string(),
        // A file that could not be read or written: the path, then the reason.
        oxoffice_opc::OpcError::IoAt { .. } => error.to_string(),
        _ => format!("OPC package error: {error}"),
    }
}
