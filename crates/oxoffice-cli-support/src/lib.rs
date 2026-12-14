//! Shared command-line contracts for OOXML tools.

pub mod api;
pub mod guide;

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

const MAX_RANGE_VALUES: usize = 100_000;

/// An invalid shared command-line value.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    /// A range expression or one of its components is invalid.
    #[error("invalid one-based range component: {0:?}")]
    InvalidRange(String),
    /// A range expression would materialize too many values.
    #[error("range selection exceeds the maximum of {limit} values")]
    RangeTooLarge { limit: usize },
    /// A JSON envelope payload was not an object.
    #[error("JSON payload must be an object")]
    JsonPayloadNotObject,
    /// A JSON envelope payload tried to define the reserved schema field.
    #[error("JSON payload must not define reserved field \"schema\"")]
    ReservedSchemaField,
    /// A replacement map violates the ordered typed array schema.
    #[error("invalid replacement map: {0}")]
    InvalidReplacementMap(String),
    /// An input is password-protected and no password is set.
    #[error(
        "{path} is password-protected: set the {PASSWORD_VAR} environment variable to its password"
    )]
    PasswordRequired { path: String },
    /// `--encrypt` was given and no password is set.
    #[error(
        "--encrypt needs a password: set the {NEW_PASSWORD_VAR} environment variable (or {PASSWORD_VAR})"
    )]
    NewPasswordRequired,
    /// A password variable holds bytes that are not text.
    #[error("the {name} environment variable is not valid UTF-8 text")]
    PasswordNotText { name: &'static str },
}

/// The conversion of an I/O error on `path`, as given, to one whose message
/// names it (`path: reason`), for `map_err(io_at(path))`. The kind is kept.
pub fn io_at(path: &Path) -> impl FnOnce(io::Error) -> io::Error {
    let path = path.to_path_buf();
    move |error| io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// `error` on writing the output `path`, with `path` in its message unless
/// it is there already. The kind is kept.
fn named_output(path: &Path, error: io::Error) -> io::Error {
    let shown = path.display().to_string();
    if error.to_string().contains(&shown) {
        error
    } else {
        io::Error::new(error.kind(), format!("{shown}: {error}"))
    }
}

/// The environment variable that holds the password of an encrypted input.
pub const PASSWORD_VAR: &str = "OXOFFICE_PASSWORD";
/// The environment variable that holds the password of an encrypted output,
/// read before [`PASSWORD_VAR`].
pub const NEW_PASSWORD_VAR: &str = "OXOFFICE_NEW_PASSWORD";

static ENCRYPT_OUTPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DECRYPT_OUTPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Records whether the document written by this run is plain even when its
/// input was password-protected (the global `--decrypt` flag).
pub fn set_decrypt_output(decrypt: bool) {
    DECRYPT_OUTPUT.store(decrypt, std::sync::atomic::Ordering::Relaxed);
}

/// Whether `--decrypt` asks for a plain output.
pub fn decrypt_output() -> bool {
    DECRYPT_OUTPUT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Records whether the document written by this run is password-protected
/// (the global `--encrypt` flag).
pub fn set_encrypt_output(encrypt: bool) {
    ENCRYPT_OUTPUT.store(encrypt, std::sync::atomic::Ordering::Relaxed);
}

/// The password a variable holds: `None` when it is unset or empty, an
/// error when it is not text.
fn env_password(name: &'static str) -> Result<Option<String>, Error> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value).filter(|value| !value.is_empty())),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(Error::PasswordNotText { name }),
    }
}

/// The password to open `path` with: `None` when the file is not
/// password-protected (whether or not a password is set), the value of
/// `OXOFFICE_PASSWORD` when it is, and an error saying to set it when it is
/// not set. The password is never read from an argument, where it would
/// land in the shell history.
pub fn input_password(path: &Path) -> Result<Option<String>, Error> {
    use std::io::Read;
    let Ok(mut file) = File::open(path) else {
        return Ok(None);
    };
    // A compound file starts with these eight bytes; read the rest of a
    // file only then.
    let mut head = [0u8; 8];
    if file.read_exact(&mut head).is_err() || head[..4] != [0xD0, 0xCF, 0x11, 0xE0] {
        return Ok(None);
    }
    let mut bytes = head.to_vec();
    if file.read_to_end(&mut bytes).is_err() {
        return Ok(None);
    }
    if oxoffice_opc::compound_file(&bytes) != Some(oxoffice_opc::CompoundFile::Encrypted) {
        return Ok(None);
    }
    env_password(PASSWORD_VAR)?
        .map(Some)
        .ok_or_else(|| Error::PasswordRequired {
            path: path.display().to_string(),
        })
}

/// The password to protect the output with. With `--encrypt`, the value of
/// `OXOFFICE_NEW_PASSWORD`, else `OXOFFICE_PASSWORD`. Without it, the
/// password of an input that was opened with one (`opened_protected`),
/// unless `--decrypt` asks for a plain output; otherwise `None`.
pub fn output_password(opened_protected: bool) -> Result<Option<String>, Error> {
    if !ENCRYPT_OUTPUT.load(std::sync::atomic::Ordering::Relaxed) {
        if opened_protected && !decrypt_output() {
            return env_password(PASSWORD_VAR);
        }
        return Ok(None);
    }
    let password = match env_password(NEW_PASSWORD_VAR)? {
        Some(password) => Some(password),
        None => env_password(PASSWORD_VAR)?,
    };
    password.map(Some).ok_or(Error::NewPasswordRequired)
}

/// One pair of a replacement map: the text to find, its replacement, and
/// the count the caller expects, when it gives one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplacementPair {
    pub placeholder: String,
    pub value: String,
    pub expect: Option<usize>,
}

/// Parses a replacement map, a JSON array of objects such as
/// `{"placeholder": "{{name}}", "value": "Ada", "expect": 2}`.
///
/// `expect` is optional. The pairs keep their order, because a later pair
/// sees the text an earlier one wrote. Empty arrays succeed. Duplicate object keys
/// follow serde_json last occurrence wins. A missing or non-string field, a negative or
/// fractional `expect`, and any other key are refused, naming the
/// zero-based pair.
pub fn parse_replacement_map(json: &str) -> Result<Vec<ReplacementPair>, Error> {
    let invalid = |message: String| Error::InvalidReplacementMap(message);
    let value: Value =
        serde_json::from_str(json).map_err(|error| invalid(format!("not JSON: {error}")))?;
    let Value::Array(entries) = value else {
        return Err(invalid(
            "expected an array of {\"placeholder\", \"value\", \"expect\"} objects".to_owned(),
        ));
    };
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let index = index + 1;
            let Value::Object(fields) = entry else {
                return Err(invalid(format!("pair {index} is not an object")));
            };
            if let Some(key) = fields
                .keys()
                .find(|key| !matches!(key.as_str(), "placeholder" | "value" | "expect"))
            {
                return Err(invalid(format!(
                    "pair {index} has unknown key \"{key}\" (use placeholder, value, expect)"
                )));
            }
            let text = |key: &str| match fields.get(key) {
                Some(Value::String(text)) => Ok(text.clone()),
                _ => Err(invalid(format!("pair {index} needs a string \"{key}\""))),
            };
            let placeholder = text("placeholder")?;
            let expect = match fields.get("expect") {
                None | Some(Value::Null) => None,
                Some(count) => Some(
                    count
                        .as_u64()
                        .and_then(|count| usize::try_from(count).ok())
                        .ok_or_else(|| {
                            invalid(format!(
                                "pair {index} needs a non-negative integer \"expect\""
                            ))
                        })?,
                ),
            };
            Ok(ReplacementPair {
                placeholder,
                value: text("value")?,
                expect,
            })
        })
        .collect()
}

/// Parses positive one-based values and inclusive ranges.
///
/// Components are comma-separated. Whitespace around components and range
/// endpoints is ignored. The result is sorted and deduplicated. At most
/// 100,000 values may be requested across all components before
/// deduplication.
pub fn parse_range(input: &str) -> Result<Vec<usize>, Error> {
    let mut values = BTreeSet::new();
    let mut expansion_work = 0;

    if input.trim().is_empty() {
        return Err(Error::InvalidRange(input.to_owned()));
    }

    for raw_component in input.split(',') {
        let component = raw_component.trim();
        if component.is_empty() {
            return Err(Error::InvalidRange(raw_component.to_owned()));
        }

        let hyphen_count = component.bytes().filter(|byte| *byte == b'-').count();
        match hyphen_count {
            0 => {
                let value = parse_positive(component)?;
                charge_expansion_work(&mut expansion_work, 1)?;
                values.insert(value);
            }
            1 => {
                let (start, end) = component
                    .split_once('-')
                    .expect("one counted hyphen must split");
                let start = parse_positive(start.trim())?;
                let end = parse_positive(end.trim())?;
                if start > end {
                    return Err(Error::InvalidRange(component.to_owned()));
                }
                let cardinality = end
                    .checked_sub(start)
                    .and_then(|width| width.checked_add(1))
                    .ok_or(Error::RangeTooLarge {
                        limit: MAX_RANGE_VALUES,
                    })?;
                charge_expansion_work(&mut expansion_work, cardinality)?;
                values.extend(start..=end);
            }
            _ => return Err(Error::InvalidRange(component.to_owned())),
        }
    }

    Ok(values.into_iter().collect())
}

fn charge_expansion_work(total: &mut usize, additional: usize) -> Result<(), Error> {
    let charged = total.checked_add(additional).ok_or(Error::RangeTooLarge {
        limit: MAX_RANGE_VALUES,
    })?;
    if charged > MAX_RANGE_VALUES {
        return Err(Error::RangeTooLarge {
            limit: MAX_RANGE_VALUES,
        });
    }
    *total = charged;
    Ok(())
}

fn parse_positive(value: &str) -> Result<usize, Error> {
    let parsed = value
        .parse::<usize>()
        .map_err(|_| Error::InvalidRange(value.to_owned()))?;
    if parsed == 0 {
        return Err(Error::InvalidRange(value.to_owned()));
    }
    Ok(parsed)
}

/// Replaces or adds the requested extension while preserving the input path.
pub fn default_output_path(input: &Path, extension: &str) -> PathBuf {
    let mut output = input.to_path_buf();
    output.set_extension(extension.trim_start_matches('.'));
    output
}

/// Fails before publication when any requested output already exists.
pub fn ensure_output_paths_available(paths: &[PathBuf]) -> io::Result<()> {
    let mut unique = BTreeSet::new();
    for path in paths {
        if !unique.insert(path.clone()) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("duplicate output path {}", path.display()),
            ));
        }
        if path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("output already exists: {}", path.display()),
            ));
        }
    }
    Ok(())
}

/// Fails before publication when a requested output is the input file, is not
/// a regular file, or already exists and `force` is false.
///
/// On Unix an output is the input when both name the same device and inode,
/// so a relative, `..`, symlinked or case-folded spelling of the input, a path
/// through another mount of its directory, and a hard link to it are refused
/// as well. Other platforms compare canonical paths.
///
/// An existing output that is not a regular file, such as a directory, a
/// symbolic link, a device, a FIFO or a socket, is refused even with `force`,
/// since a replacing publication would put a regular file in its place. An
/// output that does not exist yet cannot be the input.
pub fn ensure_output_paths_allowed(paths: &[PathBuf], input: &Path, force: bool) -> io::Result<()> {
    check_output_paths(paths, input, force, true)
}

/// As [`ensure_output_paths_allowed`], for a command that has no `--force`:
/// an existing output is refused, and the message says to pick another path
/// or remove the file instead of naming a flag the command lacks.
pub fn ensure_output_paths_allowed_without_force(
    paths: &[PathBuf],
    input: &Path,
) -> io::Result<()> {
    check_output_paths(paths, input, false, false)
}

fn check_output_paths(
    paths: &[PathBuf],
    input: &Path,
    force: bool,
    has_force_flag: bool,
) -> io::Result<()> {
    let input = file_identity(input)?;
    let mut unique = BTreeSet::new();
    for path in paths {
        if !unique.insert(path) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("duplicate output path {}", path.display()),
            ));
        }
        if fs::symlink_metadata(path).is_err() {
            continue;
        }
        if file_identity(path).is_ok_and(|output| output == input) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("output is the input file: {}", path.display()),
            ));
        }
        check_new_output(path, force, has_force_flag)?;
    }
    Ok(())
}

/// Fails before publication when `path` exists and is not a regular file,
/// or exists and `force` is false: the check of a command that makes a file
/// from nothing, with no input file to compare it with.
pub fn ensure_new_output_allowed(path: &Path, force: bool) -> io::Result<()> {
    check_new_output(path, force, true)
}

fn check_new_output(path: &Path, force: bool, has_force_flag: bool) -> io::Result<()> {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("output is not a regular file: {}", path.display()),
        ));
    }
    if !force {
        let hint = if has_force_flag {
            "pass --force to replace it"
        } else {
            "give another output path, or remove the file first"
        };
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("output already exists: {} ({hint})", path.display()),
        ));
    }
    Ok(())
}

/// Identifies the file `path` names, whatever the spelling of `path`.
#[cfg(unix)]
fn file_identity(path: &Path) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;

    let metadata = fs::metadata(path)?;
    Ok((metadata.dev(), metadata.ino()))
}

/// Identifies the file `path` names, whatever the spelling of `path`.
#[cfg(not(unix))]
fn file_identity(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path)
}

/// Stages output files beside their final destinations and publishes them as a set.
pub struct StagedOutputSet {
    staged: Vec<StagedOutput>,
    replace_existing: bool,
}

struct StagedOutput {
    final_path: PathBuf,
    temp_path: PathBuf,
}

impl StagedOutputSet {
    pub fn new() -> Self {
        Self::with_replace_existing(false)
    }

    /// Creates a set that replaces existing destinations when
    /// `replace_existing` is true, and refuses them like `new` otherwise.
    ///
    /// Replacement renames each staged file over its destination, so a
    /// destination holds either its previous or its new complete content. If a
    /// later output fails, the outputs already published stay, since the files
    /// they replaced cannot be restored. Callers check the destinations with
    /// `ensure_output_paths_allowed` first, which refuses the input file and
    /// anything that is not a regular file.
    pub fn with_replace_existing(replace_existing: bool) -> Self {
        Self {
            staged: Vec::new(),
            replace_existing,
        }
    }

    pub fn stage_bytes(&mut self, final_path: &Path, bytes: &[u8]) -> io::Result<()> {
        if self
            .staged
            .iter()
            .any(|staged| staged.final_path == final_path)
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("duplicate output path {}", final_path.display()),
            ));
        }
        if !self.replace_existing && final_path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("output already exists: {}", final_path.display()),
            ));
        }
        // A document or workbook written with --encrypt is a compound file;
        // any other output (PDF, image, text) cannot be protected.
        if ENCRYPT_OUTPUT.load(std::sync::atomic::Ordering::Relaxed)
            && !bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "--encrypt only protects a document or workbook, and {} is not one",
                    final_path.display()
                ),
            ));
        }
        // `--decrypt` is as meaningless for such an output as `--encrypt`.
        if DECRYPT_OUTPUT.load(std::sync::atomic::Ordering::Relaxed)
            && !bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
            && !bytes.starts_with(b"PK")
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "--decrypt only applies to a document or workbook, and {} is not one",
                    final_path.display()
                ),
            ));
        }
        let (temp_path, mut file) =
            create_temp_file(final_path).map_err(|error| named_output(final_path, error))?;
        if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
            let _ = fs::remove_file(&temp_path);
            return Err(named_output(final_path, error));
        }
        self.staged.push(StagedOutput {
            final_path: final_path.to_path_buf(),
            temp_path,
        });
        Ok(())
    }

    pub fn publish(mut self) -> io::Result<()> {
        let mut published = Vec::new();
        for staged in &self.staged {
            let result = if self.replace_existing {
                fs::rename(&staged.temp_path, &staged.final_path)
            } else {
                publish_staged_output(staged)
            }
            .map_err(|error| named_output(&staged.final_path, error));
            match result {
                Ok(()) => {
                    published.push(staged.final_path.clone());
                }
                Err(error) => {
                    // Removing a replaced output would not bring back what it
                    // replaced.
                    if !self.replace_existing {
                        for path in published {
                            let _ = fs::remove_file(path);
                        }
                    }
                    for staged in &self.staged {
                        let _ = fs::remove_file(&staged.temp_path);
                    }
                    self.staged.clear();
                    return Err(error);
                }
            }
        }
        for staged in &self.staged {
            let _ = fs::remove_file(&staged.temp_path);
        }
        self.staged.clear();
        Ok(())
    }
}

impl Default for StagedOutputSet {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for StagedOutputSet {
    fn drop(&mut self) {
        for staged in &self.staged {
            let _ = fs::remove_file(&staged.temp_path);
        }
    }
}

fn create_temp_file(final_path: &Path) -> io::Result<(PathBuf, File)> {
    let parent = final_path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = final_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("output");
    for attempt in 0..1000_u32 {
        let temp_path = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            attempt
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(file) => return Ok((temp_path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!(
            "could not create a unique temporary file beside {}",
            final_path.display()
        ),
    ))
}

fn publish_staged_output(staged: &StagedOutput) -> io::Result<()> {
    let mut input = File::open(&staged.temp_path)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged.final_path)?;
    if let Err(error) = io::copy(&mut input, &mut output)
        .and_then(|_| output.sync_all())
        .map(|_| ())
    {
        let _ = fs::remove_file(&staged.final_path);
        return Err(error);
    }
    fs::remove_file(&staged.temp_path)
}

/// Adds the versioned CLI schema field to an object payload.
pub fn json_envelope(mut payload: Value) -> Result<Value, Error> {
    let Value::Object(object) = &mut payload else {
        return Err(Error::JsonPayloadNotObject);
    };
    if object.contains_key("schema") {
        return Err(Error::ReservedSchemaField);
    }
    object.insert("schema".to_owned(), Value::from(1));
    Ok(payload)
}

/// Print the outcome of `verify-signatures` for a package as opened, as JSON
/// or as text, and return whether it is signed and every signature is valid
/// and covers the whole package. Certificate trust is not evaluated.
#[cfg(feature = "digital-signatures")]
pub fn print_signature_verification(
    reports: &[oxoffice_opc::SignatureReport],
    as_json: bool,
    out: &mut impl Write,
) -> io::Result<bool> {
    let valid = !reports.is_empty()
        && reports
            .iter()
            .all(|report| report.cryptographically_valid && report.coverage_complete);
    let status = if reports.is_empty() {
        "unsigned"
    } else if reports.iter().any(|report| !report.cryptographically_valid) {
        "invalid"
    } else if reports.iter().any(|report| !report.coverage_complete) {
        "partial"
    } else {
        "valid"
    };
    if as_json {
        let records = reports
            .iter()
            .map(signature_report_json)
            .collect::<Vec<_>>();
        let payload = json_envelope(serde_json::json!({"status": status, "signatures": records}))
            .map_err(io::Error::other)?;
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&payload).map_err(io::Error::other)?
        )?;
    } else {
        writeln!(
            out,
            "Signatures: {status} (certificate trust not evaluated)"
        )?;
        for report in reports {
            writeln!(
                out,
                "{}: valid={}, complete={}",
                report.signature_part, report.cryptographically_valid, report.coverage_complete
            )?;
            writeln!(out, "{}", signature_report_json(report))?;
        }
    }
    Ok(valid)
}

/// Convert an authenticated native report to an owned JSON value. No chain trust is implied.
#[cfg(feature = "digital-signatures")]
pub fn signature_report_json(report: &oxoffice_opc::SignatureReport) -> serde_json::Value {
    use oxoffice_opc::SignatureIssue;
    use serde_json::json;
    let issues: Vec<_> = report.issues.iter().map(|issue| match issue {
        SignatureIssue::MissingPart { uri } => json!({"kind": "missing_part", "details": {"uri": uri}}),
        SignatureIssue::ChangedReference { uri, expected_digest, actual_digest } => json!({"kind": "changed_reference", "details": {"uri": uri, "expected_digest": expected_digest, "actual_digest": actual_digest}}),
        SignatureIssue::DuplicateReference { uri } => json!({"kind": "duplicate_reference", "details": {"uri": uri}}),
        SignatureIssue::MissingRelationship { source_part, relationship_id } => json!({"kind": "missing_relationship", "details": {"source_part": source_part, "relationship_id": relationship_id}}),
        SignatureIssue::DuplicateRelationship { source_part, relationship_id } => json!({"kind": "duplicate_relationship", "details": {"source_part": source_part, "relationship_id": relationship_id}}),
        SignatureIssue::ExternalRelationship { source_part, relationship_id, target } => json!({"kind": "external_relationship", "details": {"source_part": source_part, "relationship_id": relationship_id, "target": target}}),
        SignatureIssue::MissingRelationshipTarget { source_part, relationship_id, target } => json!({"kind": "missing_relationship_target", "details": {"source_part": source_part, "relationship_id": relationship_id, "target": target}}),
        SignatureIssue::UncoveredPart { part_name } => json!({"kind": "uncovered_part", "details": {"part_name": part_name}}),
        SignatureIssue::UncoveredRelationship { source_part, relationship_id } => json!({"kind": "uncovered_relationship", "details": {"source_part": source_part, "relationship_id": relationship_id}}),
        SignatureIssue::SignatureValueMismatch => json!({"kind": "signature_value_mismatch", "details": {}}),
        SignatureIssue::OrphanSignaturePart { part_name } => json!({"kind": "orphan_signature_part", "details": {"part_name": part_name}}),
    }).collect();
    json!({
        "signature_part": report.signature_part,
        "signer": report.signer.as_ref().map(|signer| json!({"subject": signer.subject, "issuer": signer.issuer, "serial_number": signer.serial_number})),
        "cryptographically_valid": report.cryptographically_valid,
        "coverage_complete": report.coverage_complete,
        "covered_parts": report.covered_parts,
        "covered_relationships": report.covered_relationships.iter().map(|relationship| json!({"source_part": relationship.source_part, "relationship_id": relationship.relationship_id})).collect::<Vec<_>>(),
        "issues": issues,
    })
}

/// The exit code of a `--strict` render or conversion that left content out
/// (a picture it could not draw). The files are written first: the code says
/// they are incomplete. `1` stays the code of every failure, `2` the one of
/// `diff --exit-code`.
pub const LEFT_OUT_EXIT_CODE: i32 = 3;

/// Content the render left out, found by `--strict`.
#[derive(Debug, thiserror::Error)]
#[error(
    "{count} {what} left out of the render (--strict exits with code {LEFT_OUT_EXIT_CODE}); \
     the output was written"
)]
pub struct LeftOut {
    count: usize,
    what: &'static str,
}

/// The note a render makes of content it left out (see
/// `oxoffice_layout::Diagnostic::LEFT_OUT`): a picture it could not draw.
const LEFT_OUT_MARK: &str = "left out of the render";

/// `Ok` unless `strict` is set and a message says content was left out.
/// Other notes (a font substituted, an approximation) never fail it.
pub fn check_strict<'a>(
    strict: bool,
    messages: impl IntoIterator<Item = &'a str>,
) -> Result<(), LeftOut> {
    if !strict {
        return Ok(());
    }
    let count = messages
        .into_iter()
        .filter(|message| message.contains(LEFT_OUT_MARK))
        .count();
    match count {
        0 => Ok(()),
        count => Err(LeftOut {
            count,
            what: if count == 1 {
                "piece of content was"
            } else {
                "pieces of content were"
            },
        }),
    }
}

/// The process exit code of a failed command: [`LEFT_OUT_EXIT_CODE`] for a
/// `--strict` render that left content out, `1` for any other error.
pub fn exit_code(error: &(dyn std::error::Error + 'static)) -> i32 {
    if error.downcast_ref::<LeftOut>().is_some() {
        LEFT_OUT_EXIT_CODE
    } else {
        1
    }
}

/// The schema-1 JSON record of `validate --fix`: the input, the output, the
/// verdict on the output (`valid`: nothing left), every fixed issue (kind,
/// rewrite, part, path, message) and every left issue (kind, message,
/// reason).
pub fn fix_report_json(
    input: &Path,
    output: &Path,
    report: &oxoffice_core::fix::FixReport,
) -> Result<Value, Error> {
    let fixed = report
        .fixed
        .iter()
        .map(|issue| {
            serde_json::json!({
                "kind": issue.kind,
                "rewrite": issue.rewrite,
                "part": issue.part,
                "path": issue.path,
                "message": issue.message,
            })
        })
        .collect::<Vec<_>>();
    let left = report
        .left
        .iter()
        .map(|issue| {
            serde_json::json!({
                "kind": issue.kind,
                "message": issue.message,
                "reason": issue.reason,
            })
        })
        .collect::<Vec<_>>();
    json_envelope(serde_json::json!({
        "file": input.display().to_string(),
        "output": output.display().to_string(),
        "valid": report.valid(),
        "fixed": fixed,
        "left": left,
    }))
}

/// Prints the outcome of `validate --fix` and returns whether nothing is
/// left. As JSON ([`fix_report_json`]) on `out`; as text, one
/// `Fixed <part> <path>: <message>` line per fix on `out`, one
/// `Left <issue> (<reason>)` line per issue on `err`, where `validate`
/// prints its issues, then `Written to <output>: N fixed, M left` on `out`.
/// A reader that closes `out` early, as `| head` does, does not change the
/// verdict.
pub fn print_fix_report(
    input: &Path,
    output: &Path,
    report: &oxoffice_core::fix::FixReport,
    as_json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<bool> {
    let quiet_pipe = |result: io::Result<()>| match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    };
    if as_json {
        let record = fix_report_json(input, output, report)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let text = serde_json::to_string_pretty(&record)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        quiet_pipe(writeln!(out, "{text}"))?;
        return Ok(report.valid());
    }
    for issue in &report.fixed {
        quiet_pipe(writeln!(out, "{issue}"))?;
    }
    for issue in &report.left {
        writeln!(err, "{issue}")?;
    }
    quiet_pipe(writeln!(
        out,
        "Written to {}: {} fixed, {} left",
        output.display(),
        report.fixed.len(),
        report.left.len()
    ))?;
    Ok(report.valid())
}
