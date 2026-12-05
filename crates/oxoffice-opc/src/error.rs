//! Error types for OPC operations.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum OpcError {
    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// An I/O error on a file, with the path as it was given: the message
    /// is `path: reason`, as the shell tools say it.
    #[error("{}: {source}", path.display())]
    IoAt {
        path: std::path::PathBuf,
        source: std::io::Error,
    },

    #[error("XML error: {0}")]
    Xml(#[from] quick_xml::Error),

    #[error("XML attribute error: {0}")]
    XmlAttr(#[from] quick_xml::events::attributes::AttrError),

    #[error("part not found: {0}")]
    PartNotFound(String),

    #[error("duplicate OPC part name: {0}")]
    DuplicatePartName(String),

    #[error("OPC package exceeds {kind} limit of {limit}")]
    PackageLimitExceeded { kind: &'static str, limit: u64 },

    #[error("invalid content types XML")]
    InvalidContentTypes,

    #[error("invalid relationship XML")]
    InvalidRelationship,

    /// A part read or to be written holds a character XML 1.0 cannot carry,
    /// not even escaped. No XML reader accepts such a part, so the message
    /// says where the character is and what to remove: the character in a
    /// part read, or in the text an edit wrote into a part to be saved.
    #[error(
        "{part} holds U+{code_point:04X} at line {line}, column {column}, a character XML 1.0 cannot carry, so no XML reader accepts that part: remove the character from the part, or from the text written into it"
    )]
    InvalidXmlCharacter {
        part: String,
        code_point: u32,
        line: usize,
        column: usize,
    },

    #[cfg(feature = "agile-encryption")]
    #[error("unsupported encryption: {0}")]
    UnsupportedEncryption(&'static str),

    #[cfg(feature = "agile-encryption")]
    #[error("unsupported encryption algorithm: {0}")]
    UnsupportedEncryptionAlgorithm(String),

    #[cfg(feature = "agile-encryption")]
    #[error("invalid agile encryption information")]
    InvalidEncryptionInfo,

    #[cfg(feature = "agile-encryption")]
    #[error("invalid password")]
    InvalidPassword,

    #[cfg(feature = "agile-encryption")]
    #[error("encrypted package failed integrity verification")]
    EncryptedPackageIntegrity,

    #[cfg(feature = "agile-encryption")]
    #[error("invalid encrypted package stream")]
    InvalidEncryptedPackage,

    #[cfg(feature = "digital-signatures")]
    #[error("invalid digital signature XML: {0}")]
    InvalidSignatureXml(String),

    #[cfg(feature = "digital-signatures")]
    #[error("unsupported digital signature {kind}: {algorithm}")]
    UnsupportedSignatureAlgorithm {
        kind: &'static str,
        algorithm: String,
    },

    #[cfg(feature = "digital-signatures")]
    #[error("invalid signing certificate: {0}")]
    InvalidSigningCertificate(String),

    #[cfg(feature = "digital-signatures")]
    #[error("invalid signing key: {0}")]
    InvalidSigningKey(String),

    #[cfg(feature = "digital-signatures")]
    #[error("digital signature creation failed: {0}")]
    SignatureCreationFailed(String),

    #[error("UTF-8 error: {0}")]
    Utf8(#[from] std::str::Utf8Error),
}

impl OpcError {
    /// The conversion of an I/O error on `path` (as given), for
    /// `map_err(OpcError::at(path))`.
    pub fn at(path: impl AsRef<std::path::Path>) -> impl FnOnce(std::io::Error) -> OpcError {
        let path = path.as_ref().to_path_buf();
        move |source| OpcError::IoAt { path, source }
    }
}

pub type Result<T> = std::result::Result<T, OpcError>;
