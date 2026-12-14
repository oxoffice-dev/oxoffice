//! OPC Package reader and writer for ZIP-based OOXML packages.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use sha2::{Digest, Sha256};
use zip::ZipWriter;
use zip::read::ZipArchive;
use zip::write::SimpleFileOptions;

use crate::content_types::ContentTypes;
use crate::error::{OpcError, Result};
use crate::relationship::{Relationship, Relationships, rel_types};
use crate::shared::Shared;
use crate::shared_map::SharedMap;

const EOCD_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const ZIP64_EOCD_LOCATOR_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x06, 0x07];
const ZIP64_EOCD_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x06, 0x06];
const MAX_ZIP_COMMENT_LEN: u64 = u16::MAX as u64;
const EOCD_LEN: u64 = 22;
const ZIP64_EOCD_LOCATOR_LEN: u64 = 20;
const MIN_ZIP64_EOCD_LEN: u64 = 56;
const ZIP_TAIL_LEN: u64 =
    MAX_ZIP_COMMENT_LEN + EOCD_LEN + ZIP64_EOCD_LOCATOR_LEN + MIN_ZIP64_EOCD_LEN;

/// A single part within the OPC package.
#[derive(Debug, Clone)]
pub struct PackagePart {
    /// Part name (URI), e.g. "/word/document.xml"
    pub name: String,
    /// Raw bytes of the part content
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContentTypesSource {
    xml: Vec<u8>,
    content_types: Shared<ContentTypes>,
}

struct SerializedPackage<'a> {
    content_types: Vec<u8>,
    package_relationships: Vec<u8>,
    part_relationships: Vec<(String, Vec<u8>)>,
    parts: Vec<(&'a str, &'a [u8])>,
}

/// Resource limits applied while expanding an OPC ZIP archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageReadLimits {
    pub max_entries: usize,
    pub max_part_uncompressed_bytes: u64,
    pub max_total_uncompressed_bytes: u64,
}

impl PackageReadLimits {
    pub const UNBOUNDED: Self = Self {
        max_entries: usize::MAX,
        max_part_uncompressed_bytes: u64::MAX,
        max_total_uncompressed_bytes: u64::MAX,
    };
}

/// An in-memory representation of an OPC package (ZIP archive).
#[derive(Debug, Clone)]
pub struct OpcPackage {
    /// Content types from `[Content_Types].xml`
    pub content_types: Shared<ContentTypes>,
    /// Package-level relationships from `_rels/.rels`
    pub package_rels: Relationships,
    /// Part-level relationships keyed by the part they belong to.
    /// Key is the part name (e.g. "/word/document.xml"),
    /// value is the parsed relationships. Each owner's relationships are
    /// shared on their own, and the map fragment by fragment, so the first
    /// write after a clone copies the relationships it writes and one
    /// fragment of the map, not every owner's.
    pub part_rels: SharedMap<Shared<Relationships>>,
    /// All parts keyed by their URI (e.g. "/word/document.xml"). The bytes
    /// are shared, and the map fragment by fragment, so cloning a package
    /// copies pointers, and its first write one fragment of the map.
    pub parts: SharedMap<Arc<Vec<u8>>>,
    content_types_source: Option<Arc<ContentTypesSource>>,
    /// Set only by a byte read or a reread of such a package. A hand-built
    /// package is not a baseline, and reread then uses the ZIP.
    trusted_baseline: bool,
    /// The part writes recorded since [`Self::open_part_journal`], if open.
    part_journal: PartJournalSlot,
}

/// What the parts of a package held before an in-place edit wrote them, so
/// that a refused edit puts them back at the cost of the parts it wrote. A
/// part is recorded at its first write only.
#[derive(Clone, Debug, Default)]
pub struct PartJournal {
    written: std::collections::HashSet<String>,
    before: Vec<(String, Option<Arc<Vec<u8>>>)>,
    /// The relationships of each owner recorded before the edit changed
    /// them, at the first record of that owner.
    relationships_written: std::collections::HashSet<String>,
    relationships_before: Vec<(String, Option<Shared<Relationships>>)>,
    /// The relationships removed one by one
    /// ([`OpcPackage::remove_relationships_where`]), in removal order: the
    /// stored owner, the position the item held when it was removed, and
    /// the item. An owner whose relationships were recorded whole before
    /// records no removal: the recorded copy puts it back.
    relationships_removed: Vec<(String, usize, Relationship)>,
    /// The content type overrides removed, with their stored names.
    overrides_removed: Vec<(String, String)>,
    /// The relationships retargeted one by one
    /// ([`OpcPackage::set_relationship_target`]), in change order: the
    /// stored owner, the relationship id and its target before. An owner
    /// whose relationships were recorded whole before records no change.
    relationships_retargeted: Vec<(String, String, String)>,
}

impl PartJournal {
    /// The stored names of the parts written, in their first-write order.
    pub fn written_parts(&self) -> impl Iterator<Item = &str> {
        self.before.iter().map(|(name, _)| name.as_str())
    }

    /// Whether `part_name`, as stored, was written.
    pub fn wrote(&self, part_name: &str) -> bool {
        self.written.contains(part_name)
    }

    /// Whether the relationship `id` of `owner` was removed one by one
    /// ([`OpcPackage::remove_relationships_where`]).
    pub fn removed_relationship(&self, owner: &str, id: &str) -> bool {
        let identity = part_identity(owner);
        self.relationships_removed
            .iter()
            .any(|(removed, _, item)| item.id == id && has_part_identity(removed, &identity))
    }

    /// Whether the content type override of `part_name` was removed.
    pub fn removed_override(&self, part_name: &str) -> bool {
        self.overrides_removed
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(part_name))
    }

    /// Append `later`, a journal opened after this one closed: a part both
    /// wrote keeps this journal's earlier bytes.
    pub fn extend(&mut self, later: PartJournal) {
        for (name, bytes) in later.before {
            if self.written.insert(name.clone()) {
                self.before.push((name, bytes));
            }
        }
        for (owner, relationships) in later.relationships_before {
            if self.relationships_written.insert(owner.clone()) {
                self.relationships_before.push((owner, relationships));
            }
        }
        // An owner this journal recorded whole was copied before `later`
        // opened: the copy holds the items `later` removed one by one, so
        // those removals are not undone again on top of it.
        let whole = &self.relationships_written;
        self.relationships_removed.extend(
            later
                .relationships_removed
                .into_iter()
                .filter(|(owner, _, _)| !whole.contains(owner)),
        );
        self.overrides_removed.extend(later.overrides_removed);
        self.relationships_retargeted.extend(
            later
                .relationships_retargeted
                .into_iter()
                .filter(|(owner, _, _)| !whole.contains(owner)),
        );
    }
}

/// A copy of a package starts without a journal, and the journal takes no
/// part in what the package holds.
#[derive(Debug, Default)]
struct PartJournalSlot(Option<PartJournal>);

impl Clone for PartJournalSlot {
    fn clone(&self) -> Self {
        Self(None)
    }
}

impl OpcPackage {
    /// Start recording the bytes each part holds before its first write.
    pub fn open_part_journal(&mut self) {
        debug_assert!(self.part_journal.0.is_none(), "a part journal is open");
        self.part_journal.0 = Some(PartJournal::default());
    }

    /// The journal open now, if any.
    pub fn part_journal(&self) -> Option<&PartJournal> {
        self.part_journal.0.as_ref()
    }

    /// Whether the open journal recorded the relationships of `owner` whole
    /// ([`Self::record_part_rels`], [`Self::remove_part_rels`]): its undo
    /// puts back that owner's relationships as they were, whatever the edit
    /// added to them since, so another journal need not record those adds.
    pub fn part_journal_records_rels(&self, owner: &str) -> bool {
        self.part_journal.0.as_ref().is_some_and(|journal| {
            let identity = part_identity(owner);
            journal
                .relationships_written
                .iter()
                .any(|recorded| has_part_identity(recorded, &identity))
        })
    }

    /// Stop recording and return what was recorded.
    pub fn close_part_journal(&mut self) -> PartJournal {
        debug_assert!(
            self.part_journal.0.is_some(),
            "no part journal is open (a nested commit replaced the package?)"
        );
        self.part_journal.0.take().unwrap_or_default()
    }

    /// Whether a part `journal` recorded holds other bytes now than before
    /// its first write: a rewrite with the same bytes changes nothing.
    pub fn part_journal_changed(&self, journal: &PartJournal) -> bool {
        journal
            .before
            .iter()
            .any(|(name, before)| match (before, self.parts.get(name)) {
                (Some(before), Some(now)) => !Arc::ptr_eq(before, now) && before != now,
                (None, None) => false,
                _ => true,
            })
            || journal.relationships_before.iter().any(|(owner, before)| {
                self.part_rels.get(owner).map(|now| &now.items)
                    != before.as_ref().map(|before| &before.items)
            })
            || journal
                .relationships_removed
                .iter()
                .any(|(owner, _, item)| {
                    !self
                        .part_rels
                        .get(owner)
                        .is_some_and(|now| now.items.contains(item))
                })
            || journal
                .overrides_removed
                .iter()
                .any(|(name, content_type)| {
                    self.content_types.overrides.get(name) != Some(content_type)
                })
            || journal
                .relationships_retargeted
                .iter()
                .any(|(owner, id, target)| {
                    self.part_rels
                        .get(owner)
                        .and_then(|now| now.get_by_id(id))
                        .is_none_or(|now| now.target != *target)
                })
    }

    /// Put back, latest first, the bytes `journal` recorded.
    pub fn undo_part_journal(&mut self, journal: PartJournal) {
        for (name, bytes) in journal.before.into_iter().rev() {
            match bytes {
                Some(bytes) => {
                    self.parts.insert(name, bytes);
                }
                None => {
                    self.parts.remove(&name);
                }
            }
        }
        for (owner, relationships) in journal.relationships_before.into_iter().rev() {
            match relationships {
                Some(relationships) => {
                    self.part_rels.insert(owner, relationships);
                }
                None => {
                    self.part_rels.remove(&owner);
                }
            }
        }
        // After the copies: a removal is recorded one by one only before its
        // owner is recorded whole, so the copy holds the relationships the
        // removal left, and the removal goes back into them.
        for (owner, index, item) in journal.relationships_removed.into_iter().rev() {
            let relationships = self.part_rels.entry(owner).or_default();
            let index = index.min(relationships.items.len());
            relationships.items.insert(index, item);
        }
        for (name, content_type) in journal.overrides_removed.into_iter().rev() {
            self.content_types.overrides.insert(name, content_type);
        }
        // After the removals: a relationship retargeted then removed goes
        // back with the target it had before the edit.
        for (owner, id, target) in journal.relationships_retargeted.into_iter().rev() {
            if let Some(relationship) = self
                .part_rels
                .get_mut(&owner)
                .and_then(|relationships| relationships.items.iter_mut().find(|item| item.id == id))
            {
                relationship.target = target;
            }
        }
    }

    /// Point the relationship `id` of `part_name` at `target`, recording
    /// its target before in the open journal, which an undo puts back, at
    /// the cost of that one relationship rather than of the owner's
    /// relationships; an owner already recorded whole
    /// ([`Self::record_part_rels`]) records nothing more. Answers whether
    /// the owner holds that relationship.
    pub fn set_relationship_target(&mut self, part_name: &str, id: &str, target: &str) -> bool {
        let Some(key) = deterministic_part_key(self.part_rels.keys(), part_name).cloned() else {
            return false;
        };
        let Some(relationship) = self
            .part_rels
            .get_mut(&key)
            .and_then(|relationships| relationships.items.iter_mut().find(|item| item.id == id))
        else {
            return false;
        };
        // The first change of a relationship holds its target before the
        // edit; a later one is undone by it.
        if let Some(journal) = &mut self.part_journal.0
            && !journal.relationships_written.contains(&key)
            && !journal
                .relationships_retargeted
                .iter()
                .any(|(owner, known, _)| *owner == key && known == id)
        {
            journal.relationships_retargeted.push((
                key,
                id.to_owned(),
                std::mem::replace(&mut relationship.target, target.to_owned()),
            ));
        } else {
            relationship.target = target.to_owned();
        }
        true
    }

    /// Record the relationships of `part_name` before an edit changes them
    /// in place ([`Self::get_part_rels_mut`] records nothing), so that the
    /// open journal puts them back. It costs that owner's relationships.
    pub fn record_part_rels(&mut self, part_name: &str) {
        let key = deterministic_part_key(self.part_rels.keys(), part_name)
            .cloned()
            .unwrap_or_else(|| part_name.to_owned());
        if let Some(journal) = &mut self.part_journal.0
            && journal.relationships_written.insert(key.clone())
        {
            journal
                .relationships_before
                .push((key.clone(), self.part_rels.get(&key).cloned()));
        }
    }

    /// Remove the relationships of `part_name` that `remove` selects and
    /// return them, in order. The open journal records each removed item
    /// and its position, which an undo puts back, at the cost of the items
    /// removed rather than of the owner's relationships; an owner already
    /// recorded whole ([`Self::record_part_rels`]) records nothing more.
    pub fn remove_relationships_where(
        &mut self,
        part_name: &str,
        mut remove: impl FnMut(&Relationship) -> bool,
    ) -> Vec<Relationship> {
        let Some(key) = deterministic_part_key(self.part_rels.keys(), part_name).cloned() else {
            return Vec::new();
        };
        let mut journal = self
            .part_journal
            .0
            .as_mut()
            .filter(|journal| !journal.relationships_written.contains(&key));
        let relationships = self
            .part_rels
            .get_mut(&key)
            .expect("the owner key was just found");
        let mut removed = Vec::new();
        let mut index = 0;
        while index < relationships.items.len() {
            if !remove(&relationships.items[index]) {
                index += 1;
                continue;
            }
            let item = relationships.items.remove(index);
            if let Some(journal) = journal.as_mut() {
                journal
                    .relationships_removed
                    .push((key.clone(), index, item.clone()));
            }
            removed.push(item);
        }
        removed
    }

    /// Remove the content type overrides of `part_name` (every case
    /// variant), recording them in the open journal. Returns the first one,
    /// as [`ContentTypes::remove_override`] does.
    pub fn remove_content_type_override(&mut self, part_name: &str) -> Option<String> {
        let mut removed = self
            .content_types
            .overrides
            .keys()
            .filter(|candidate| candidate.eq_ignore_ascii_case(part_name))
            .cloned()
            .collect::<Vec<_>>();
        removed.sort_unstable();
        let mut first = None;
        for name in removed {
            if let Some(content_type) = self.content_types.overrides.remove(&name) {
                first.get_or_insert_with(|| content_type.clone());
                if let Some(journal) = &mut self.part_journal.0 {
                    journal.overrides_removed.push((name, content_type));
                }
            }
        }
        first
    }

    fn record_part_write(&mut self, key: &str) {
        if let Some(journal) = &mut self.part_journal.0
            && journal.written.insert(key.to_owned())
        {
            journal
                .before
                .push((key.to_owned(), self.parts.get(key).cloned()));
        }
    }
}

impl OpcPackage {
    /// Open an OPC package from a file path.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        refuse_directory(path.as_ref())?;
        let file = std::fs::File::open(path.as_ref()).map_err(OpcError::at(path.as_ref()))?;
        Self::from_reader(file)
    }

    /// Open an OPC package from a file path, with the source a save over
    /// that file checks. The file is read once: the bytes parsed are the
    /// bytes hashed.
    pub fn open_tracked<P: AsRef<Path>>(path: P) -> Result<(Self, Option<OpenedSource>)> {
        refuse_directory(path.as_ref())?;
        let bytes = std::fs::read(path.as_ref()).map_err(OpcError::at(path.as_ref()))?;
        let package = Self::from_reader(std::io::Cursor::new(&bytes))?;
        Ok((package, OpenedSource::new(path.as_ref(), &bytes)))
    }

    /// Open an agile-encrypted OPC package from a file path, with the source
    /// a save over that file checks (the digest is of the encrypted file).
    #[cfg(feature = "agile-encryption")]
    pub fn open_encrypted_tracked<P: AsRef<Path>>(
        path: P,
        password: &str,
    ) -> Result<(Self, Option<OpenedSource>)> {
        refuse_directory(path.as_ref())?;
        let bytes = std::fs::read(path.as_ref()).map_err(OpcError::at(path.as_ref()))?;
        let package = Self::from_encrypted_reader(std::io::Cursor::new(&bytes), password)?;
        Ok((
            package,
            OpenedSource::new(path.as_ref(), &bytes).map(|source| source.with_password(password)),
        ))
    }

    /// Open an OPC package from any reader that implements Read + Seek.
    pub fn from_reader<R: Read + Seek>(reader: R) -> Result<Self> {
        Self::from_reader_with_limits(reader, PackageReadLimits::UNBOUNDED)
    }

    /// Open an agile-encrypted OPC package with no archive-expansion limit.
    #[cfg(feature = "agile-encryption")]
    pub fn from_encrypted_reader<R: Read + Seek>(reader: R, password: &str) -> Result<Self> {
        Self::from_encrypted_reader_with_limits(reader, password, PackageReadLimits::UNBOUNDED)
    }

    /// Authenticate and open an agile-encrypted OPC package with expansion limits.
    #[cfg(feature = "agile-encryption")]
    pub fn from_encrypted_reader_with_limits<R: Read + Seek>(
        reader: R,
        password: &str,
        limits: PackageReadLimits,
    ) -> Result<Self> {
        let plaintext = crate::encryption::decrypt_package(reader, password, limits)?;
        Self::from_reader_with_limits(std::io::Cursor::new(plaintext), limits)
    }

    /// Open an OPC package while bounding archive expansion.
    pub fn from_reader_with_limits<R: Read + Seek>(
        mut reader: R,
        limits: PackageReadLimits,
    ) -> Result<Self> {
        let entry_count = pre_index_entry_count(&mut reader)?;
        if entry_count > limits.max_entries as u64 {
            return Err(OpcError::PackageLimitExceeded {
                kind: "entry count",
                limit: limits.max_entries as u64,
            });
        }

        let mut archive = ZipArchive::new(&mut reader)?;
        if entry_count > archive.len() as u64 {
            let directory_start = archive.central_directory_start();
            let metadata = archive.metadata();
            drop(archive);
            let name =
                physical_duplicate_part_name(&mut reader, directory_start, entry_count, &metadata)?
                    .ok_or_else(|| {
                        invalid_zip("central directory entry count differs from ZIP index")
                    })?;
            return Err(OpcError::DuplicatePartName(name));
        }
        if archive.len() > limits.max_entries {
            return Err(OpcError::PackageLimitExceeded {
                kind: "entry count",
                limit: limits.max_entries as u64,
            });
        }
        refuse_before_inflating(&archive.metadata(), limits)?;
        let mut raw_parts: HashMap<String, Vec<u8>> = HashMap::new();
        let mut raw_part_identities = HashSet::new();
        let mut total_uncompressed_bytes = 0_u64;

        // Read all entries from the ZIP
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            if entry.size() > limits.max_part_uncompressed_bytes {
                return Err(OpcError::PackageLimitExceeded {
                    kind: "part size",
                    limit: limits.max_part_uncompressed_bytes,
                });
            }
            if total_uncompressed_bytes
                .checked_add(entry.size())
                .is_none_or(|total| total > limits.max_total_uncompressed_bytes)
            {
                return Err(OpcError::PackageLimitExceeded {
                    kind: "total uncompressed size",
                    limit: limits.max_total_uncompressed_bytes,
                });
            }
            let name = normalize_part_name(entry.name()?.as_ref());
            let name = name.strip_prefix('/').unwrap_or(&name).to_string();
            if !raw_part_identities.insert(name.to_ascii_lowercase()) {
                return Err(OpcError::DuplicatePartName(name));
            }
            let mut data = Vec::new();
            let read_limit = limits
                .max_part_uncompressed_bytes
                .min(limits.max_total_uncompressed_bytes - total_uncompressed_bytes);
            entry
                .by_ref()
                .take(read_limit.saturating_add(1))
                .read_to_end(&mut data)?;
            let data_len = data.len() as u64;
            if data_len > limits.max_part_uncompressed_bytes {
                return Err(OpcError::PackageLimitExceeded {
                    kind: "part size",
                    limit: limits.max_part_uncompressed_bytes,
                });
            }
            total_uncompressed_bytes = total_uncompressed_bytes
                .checked_add(data_len)
                .filter(|total| *total <= limits.max_total_uncompressed_bytes)
                .ok_or(OpcError::PackageLimitExceeded {
                    kind: "total uncompressed size",
                    limit: limits.max_total_uncompressed_bytes,
                })?;
            raw_parts.insert(name, data);
        }

        // Parse [Content_Types].xml
        let ct_xml = deterministic_part_key(raw_parts.keys(), "/[Content_Types].xml")
            .and_then(|name| raw_parts.get(name))
            .ok_or_else(|| OpcError::PartNotFound("[Content_Types].xml".into()))?;
        let content_types = ContentTypes::from_xml(ct_xml)?;

        let mut entry_names = raw_parts.keys().collect::<Vec<_>>();
        entry_names.sort();
        for name in entry_names {
            if is_xml_entry(&content_types, name)
                && let Some((code_point, line, column)) =
                    first_invalid_xml_character(&raw_parts[name])
            {
                return Err(OpcError::InvalidXmlCharacter {
                    part: format!("/{}", name.trim_start_matches('/')),
                    code_point,
                    line,
                    column,
                });
            }
        }

        // Parse package-level relationships: _rels/.rels
        let package_rels = if let Some(rels_xml) =
            deterministic_part_key(raw_parts.keys(), "/_rels/.rels")
                .and_then(|name| raw_parts.get(name))
        {
            Relationships::from_xml(rels_xml)?
        } else {
            Relationships::new()
        };

        // Parse all part-level .rels files
        let mut part_rels = HashMap::new();
        let rels_entries: Vec<String> = raw_parts
            .keys()
            .filter(|name| {
                name.to_ascii_lowercase().ends_with(".rels")
                    && part_identity(name) != part_identity("/_rels/.rels")
            })
            .cloned()
            .collect();

        for rels_path in rels_entries {
            if let Some(xml_data) = raw_parts.get(&rels_path) {
                let rels = Relationships::from_xml(xml_data)?;
                // Convert rels path to the part name it belongs to.
                // e.g. "word/_rels/document.xml.rels" → "/word/document.xml"
                let part_name = rels_path_to_part_name(&rels_path);
                part_rels.insert(part_name, Shared::new(rels));
            }
        }

        // A UTF-8 byte order mark is an encoding signature, not content, and
        // quick-xml leaves it out of every offset its readers report: a scanner
        // that slices the part by those offsets lands three bytes early. The
        // parts are therefore kept without it. A signed package keeps the
        // bytes it was signed over.
        let signed = raw_parts
            .keys()
            .any(|name| part_identity(name).starts_with("/_xmlsignatures/"));

        // Build parts map with leading "/" normalized
        let mut parts = HashMap::new();
        for (name, data) in &raw_parts {
            if part_identity(name) == part_identity("/[Content_Types].xml")
                || part_identity(name) == part_identity("/_rels/.rels")
                || name.to_ascii_lowercase().ends_with(".rels")
            {
                continue;
            }
            let normalized = if name.starts_with('/') {
                name.clone()
            } else {
                format!("/{name}")
            };
            let data = match data.strip_prefix(&UTF8_BOM) {
                Some(body) if !signed && is_xml_entry(&content_types, name) => body,
                _ => data.as_slice(),
            };
            parts.insert(normalized, Arc::new(data.to_vec()));
        }

        let content_types = Shared::new(content_types);
        Ok(OpcPackage {
            content_types_source: Some(Arc::new(ContentTypesSource {
                xml: ct_xml.clone(),
                content_types: content_types.clone(),
            })),
            content_types,
            package_rels,
            part_rels: part_rels.into(),
            parts: parts.into(),
            trusted_baseline: true,
            part_journal: PartJournalSlot::default(),
        })
    }

    /// Save the OPC package to a file path.
    ///
    /// The complete ZIP is built in memory and published through
    /// [`write_atomic_file`], so a failed save leaves an existing file as it
    /// was.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        let mut output = std::io::Cursor::new(Vec::new());
        self.write_to(&mut output)?;
        write_atomic_file(
            path.as_ref(),
            output.get_ref(),
            "oxoffice-opc",
            "invalid package file name",
            "could not allocate package save staging file",
        )?;
        Ok(())
    }

    /// Write the OPC package to any writer.
    pub fn write_to<W: Write + Seek>(&self, writer: W) -> Result<()> {
        // Serialize before the ZIP writer exists: a failure then writes nothing.
        let entries = self.zip_entries()?;
        let mut zip = ZipWriter::new(writer);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            zip.start_file(name, options)?;
            zip.write_all(&data)?;
        }
        zip.finish()?;
        Ok(())
    }

    /// Gives the package that writing this one with [`OpcPackage::write_to`]
    /// and reading the bytes back gives, or the error the write raises,
    /// without building the ZIP when the fast path is proved.
    ///
    /// Precondition: `read` is still the unmodified package a read or an
    /// earlier reread produced, and this package is the candidate edited
    /// from that baseline. A later edit of `read` is not a baseline. The
    /// trusted flag records that read or reread provenance. It does not
    /// detect an edit made after the read, and it does not detect an
    /// arbitrary public part-map edit. A hand-built package starts
    /// untrusted, so the known hand-built fallback is the ZIP path because
    /// the flag is false, not because the flag inspected the map. The parts this package
    /// still shares with `read` are taken to pass the checks of a write
    /// because a read or an earlier reread made them. Read-proved XML has
    /// already passed the forbidden-character check. Relationships and content types that still hold
    /// what they were read from are kept as they are, and only what changed
    /// is serialized and parsed again. A package with a name a write would
    /// store under another entry name, a part too large for a plain ZIP
    /// entry goes through the ZIP.
    ///
    /// Most edits take a shorter path, whose cost follows what they changed,
    /// not the package: only the parts, relationship sets and content types
    /// that differ from `read` are checked, and what differs comes back
    /// alike through a write and a read of it alone, so nothing is written
    /// whole (see `reread_changes`).
    #[doc(hidden)]
    pub fn reread(mut self, read: &OpcPackage) -> Result<Self> {
        if read.trusted_baseline && self.reread_changes(read) {
            return Ok(self);
        }
        if !read.trusted_baseline
            || self.parts.keys().any(|name| renamed_part(name))
            || self.part_rels.keys().any(|owner| !written_as_is(owner))
            || self
                .parts
                .values()
                .any(|data| data.len() >= u32::MAX as usize)
        {
            let mut bytes = std::io::Cursor::new(Vec::new());
            self.write_to(&mut bytes)?;
            bytes.set_position(0);
            return Self::from_reader(bytes);
        }

        // The checks of `serialize`, in its order, on the entries that may
        // differ from what was read: relationships equal to those read were
        // checked when read. With no renamed entry, the ZIP entry names
        // cannot collide once the part and relationship maps hold no two
        // equivalent names.
        self.validate_graph()?;
        let content_types = self.content_types_bytes()?;
        let package_relationships = self.package_rels.to_xml()?;
        let mut owners =
            self.part_rels
                .iter()
                .filter(|(owner, relationships)| {
                    !read.part_rels.get(owner).is_some_and(|read| {
                        read.ptr_eq(relationships) || read.same_as(relationships)
                    })
                })
                .map(|(owner, _)| owner.clone())
                .collect::<Vec<_>>();
        owners.sort();
        let mut part_relationships = Vec::with_capacity(owners.len());
        for owner in owners {
            let xml = self.part_rels[&owner].to_xml()?;
            part_relationships.push((owner, xml));
        }
        // A part read as an XML entry held no character XML 1.0 forbids, so
        // a shared part is checked again only when its content type may have
        // made it one.
        let retyped_overrides = self
            .content_types
            .overrides
            .iter()
            .filter(|(name, content_type)| {
                read.content_types.overrides.get(name) != Some(content_type)
            })
            .chain(
                read.content_types
                    .overrides
                    .iter()
                    .filter(|(name, _)| !self.content_types.overrides.contains_key(name)),
            )
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        let retyped = |name: &str| {
            self.content_types.defaults != read.content_types.defaults
                || retyped_overrides
                    .iter()
                    .any(|retyped| retyped.eq_ignore_ascii_case(name))
        };
        let mut parts = self
            .parts
            .iter()
            .filter(|(name, data)| {
                let shared = read
                    .parts
                    .get(name)
                    .is_some_and(|read| Arc::ptr_eq(read, data));
                (!shared || retyped(name))
                    && is_xml_entry(&self.content_types, name)
                    && !(shared && is_xml_entry(&read.content_types, name))
            })
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect::<Vec<_>>();
        parts.sort_by_key(|(name, _)| *name);
        self.reject_written_xml_characters("[Content_Types].xml", &content_types)?;
        self.reject_written_xml_characters("_rels/.rels", &package_relationships)?;
        for (owner, xml) in &part_relationships {
            self.reject_written_xml_characters(&part_name_to_rels_path(owner), xml)?;
        }
        for (name, data) in parts {
            self.reject_written_xml_characters(name, data)?;
        }

        // What reading the written entries back parses.
        if !self
            .content_types_source
            .as_ref()
            .is_some_and(|source| source.content_types == self.content_types)
        {
            self.content_types = Shared::new(ContentTypes::from_xml(&content_types)?);
            self.content_types_source = Some(Arc::new(ContentTypesSource {
                content_types: self.content_types.clone(),
                xml: content_types,
            }));
        }
        if !self.package_rels.is_as_read() {
            self.package_rels = Relationships::from_xml(&package_relationships)?;
        }
        for (owner, xml) in part_relationships {
            if !self.part_rels[&owner].is_as_read() {
                self.part_rels
                    .insert(owner, Shared::new(Relationships::from_xml(&xml)?));
            }
        }
        self.trusted_baseline = true;
        Ok(self)
    }

    /// Rereads this package in place at the cost of what differs from
    /// `read`, a trusted read or reread it was edited from, and says whether
    /// it did. `read` passed every check of a write, so only the parts, the
    /// relationship sets and the content types that differ from it are
    /// checked, and the relationships and content types are not written:
    /// those that differ come back alike through a write and a read of what
    /// differs alone, so writing them whole and reading them back would give
    /// them unchanged (the save then writes them from these items). A
    /// difference that may fail or change on the way, a renamed entry or a
    /// part too large gives false, with this package unchanged, and the
    /// caller rereads it whole, which raises the error a write raises.
    fn reread_changes(&mut self, read: &OpcPackage) -> bool {
        let content_types_changed = !Shared::ptr_eq(&self.content_types, &read.content_types)
            && *self.content_types != *read.content_types;
        let retyped = if content_types_changed {
            match self.content_types.changes_reread_alike(&read.content_types) {
                Some(names) => names,
                None => return false,
            }
        } else {
            Vec::new()
        };
        for (name, data) in self.parts.iter() {
            let then = read.parts.get(name);
            let shared = then.is_some_and(|then| Arc::ptr_eq(then, data));
            let retyped = retyped.iter().any(|other| other.eq_ignore_ascii_case(name));
            if shared && !retyped {
                continue;
            }
            if then.is_none() {
                let identity = part_identity(name);
                if renamed_part(name)
                    || self
                        .parts
                        .keys()
                        .any(|other| other != name && has_part_identity(other, &identity))
                {
                    return false;
                }
            }
            if data.len() >= u32::MAX as usize {
                return false;
            }
            // A part read as an XML entry held no character XML 1.0 forbids.
            if is_xml_entry(&self.content_types, name)
                && !(shared && is_xml_entry(&read.content_types, name))
                && Self::reject_part_xml_characters(name, data).is_err()
            {
                return false;
            }
        }
        let mut settle = Vec::new();
        for (owner, relationships) in self.part_rels.iter() {
            let then = read.part_rels.get(owner);
            if then.is_some_and(|then| {
                Shared::ptr_eq(then, relationships) || then.same_as(relationships)
            }) {
                continue;
            }
            if then.is_none() {
                let identity = part_identity(owner);
                if !written_as_is(owner)
                    || self
                        .part_rels
                        .keys()
                        .any(|other| other != owner && has_part_identity(other, &identity))
                {
                    return false;
                }
            }
            if !relationships.reread_alike(then.map(|then| &**then)) {
                return false;
            }
            if !relationships.counter_as_read() || relationships.source_left() {
                settle.push(owner.clone());
            }
        }
        let package_relationships_changed = !self.package_rels.same_as(&read.package_rels);
        if package_relationships_changed
            && !self.package_rels.reread_alike(Some(&read.package_rels))
        {
            return false;
        }
        // What reading the written entries back parses: the same items, the
        // identifier counters reading them sets, and no source bytes the
        // items left.
        if content_types_changed {
            self.content_types_source = None;
        }
        if package_relationships_changed {
            self.package_rels.set_counter_as_read();
            self.package_rels.forget_source_left();
        }
        for owner in settle {
            if let Some(relationships) = self.part_rels.get_mut(&owner) {
                relationships.set_counter_as_read();
                relationships.forget_source_left();
            }
        }
        self.trusted_baseline = true;
        true
    }

    /// Whether two packages hold the same parts, relationships and content
    /// types, and write the same bytes for them: a relationship set or the
    /// content types an edit changed write their items anew, as the same
    /// items read back write the bytes they were read from.
    ///
    /// Precondition: each package is a normalized read or a reread. A read
    /// normalizes part names. A reread has the same shape when the fast path
    /// holds or after the ZIP fallback. Under that precondition the packages
    /// are the same exactly when the bytes written for them are. This does
    /// not compare an arbitrary hand-built package, and it does not detect
    /// a public map edit made after the read.
    #[doc(hidden)]
    pub fn same_package_as(&self, other: &OpcPackage) -> bool {
        let same_content_types_bytes = || {
            self.content_types_source == other.content_types_source
                || match (self.content_types_bytes(), other.content_types_bytes()) {
                    (Ok(left), Ok(right)) => left == right,
                    (Err(left), Err(right)) => left.to_string() == right.to_string(),
                    _ => false,
                }
        };
        self.content_types == other.content_types
            && same_content_types_bytes()
            && self.package_rels.writes_as(&other.package_rels)
            && self.part_rels.len() == other.part_rels.len()
            && self.part_rels.iter().all(|(owner, relationships)| {
                other
                    .part_rels
                    .get(owner)
                    .is_some_and(|other| relationships.writes_as(other))
            })
            && self.parts.len() == other.parts.len()
            && self.parts.iter().all(|(name, data)| {
                other
                    .parts
                    .get(name)
                    .is_some_and(|other| Arc::ptr_eq(data, other) || data == other)
            })
    }

    /// The ZIP entries [`Self::write_to`] writes, in its order, each as the
    /// exact entry-name string the writer emits and its bytes.
    ///
    /// `[Content_Types].xml` and `_rels/.rels` come first, then one
    /// relationship part per relationship owner, sorted by owner part name,
    /// then the parts, sorted by part name. An ordinary part drops at most
    /// one leading slash from the first authored stored key. Metadata and
    /// relationship names use the existing serializer mappings. Metadata
    /// bytes are owned. Ordinary part bytes are borrowed from the package.
    /// The same package always yields the same entries, and a package that
    /// cannot be saved returns that save error.
    pub fn zip_entries(&self) -> Result<Vec<(String, Cow<'_, [u8]>)>> {
        let serialized = self.serialize()?;
        let mut entries =
            Vec::with_capacity(2 + serialized.part_relationships.len() + serialized.parts.len());
        entries.push((
            "[Content_Types].xml".to_owned(),
            Cow::Owned(serialized.content_types),
        ));
        entries.push((
            "_rels/.rels".to_owned(),
            Cow::Owned(serialized.package_relationships),
        ));
        entries.extend(
            serialized
                .part_relationships
                .into_iter()
                .map(|(rels_path, rels_xml)| (rels_path, Cow::Owned(rels_xml))),
        );
        entries.extend(serialized.parts.into_iter().map(|(name, data)| {
            (
                name.strip_prefix('/').unwrap_or(name).to_owned(),
                Cow::Borrowed(data),
            )
        }));
        for (name, _) in &entries {
            reject_zip_local_entry_name(name)?;
        }
        Ok(entries)
    }

    /// Append a password-protected CFB envelope around the deterministic OPC ZIP.
    ///
    /// The output buffer is unchanged if package serialization, encryption, or
    /// allocation fails.
    #[cfg(feature = "agile-encryption")]
    pub fn write_encrypted_to(&self, output: &mut Vec<u8>, password: &str) -> Result<()> {
        let mut plaintext = std::io::Cursor::new(Vec::new());
        self.write_to(&mut plaintext)?;
        crate::encryption::write_encrypted_package(output, &plaintext.into_inner(), password)
    }

    /// The bytes of a plain package file (`plain`, as written by `write_to`)
    /// as a password-protected file.
    #[cfg(feature = "agile-encryption")]
    pub fn encrypt_bytes(plain: &[u8], password: &str) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        crate::encryption::write_encrypted_package(&mut output, plain, password)?;
        Ok(output)
    }

    /// Get raw bytes of a part by its URI.
    pub fn get_part(&self, part_name: &str) -> Option<&[u8]> {
        let key = deterministic_part_key(self.parts.keys(), part_name)?;
        self.parts.get(key).map(|data| data.as_slice())
    }

    /// Get shared raw part bytes by the same case-equivalent URI lookup as [`Self::get_part`].
    pub fn get_part_shared(&self, part_name: &str) -> Option<&Arc<Vec<u8>>> {
        let key = deterministic_part_key(self.parts.keys(), part_name)?;
        self.parts.get(key)
    }

    /// Return whether a case-equivalent normalized part name exists.
    pub fn contains_part(&self, part_name: &str) -> bool {
        deterministic_part_key(self.parts.keys(), part_name).is_some()
    }

    #[cfg(feature = "digital-signatures")]
    pub(crate) fn stored_part_name(&self, part_name: &str) -> Option<&str> {
        deterministic_part_key(self.parts.keys(), part_name).map(String::as_str)
    }

    /// Set (or replace) a part's raw bytes, owned or already shared.
    pub fn set_part(&mut self, part_name: &str, data: impl Into<Arc<Vec<u8>>>) {
        let key = deterministic_part_key(self.parts.keys(), part_name)
            .cloned()
            .unwrap_or_else(|| part_name.to_owned());
        self.record_part_write(&key);
        self.parts.insert(key, data.into());
    }

    /// Remove and return a case-equivalent normalized part, with the bytes
    /// it may still share with a clone of this package.
    pub fn remove_part(&mut self, part_name: &str) -> Option<Arc<Vec<u8>>> {
        let key = deterministic_part_key(self.parts.keys(), part_name)?.clone();
        self.record_part_write(&key);
        self.parts.remove(&key)
    }

    pub(crate) fn content_types_bytes(&self) -> Result<Vec<u8>> {
        self.content_types.validate_identities()?;
        if let Some(source) = &self.content_types_source
            && source.content_types == self.content_types
        {
            return Ok(source.xml.clone());
        }
        self.content_types.to_xml()
    }

    /// Verify every digital signature discovered through the OPC relationship graph.
    ///
    /// Cryptographic validity authenticates the embedded certificate's key. It does
    /// not establish that the certificate chains to a trusted root. Certificate
    /// trust remains caller policy.
    #[cfg(feature = "digital-signatures")]
    pub fn verify_signatures(&self) -> Result<Vec<crate::SignatureReport>> {
        crate::signature::verify_signatures(self)
    }

    /// Sign a cloned candidate package with the strict RSA-SHA256 profile.
    ///
    /// The private key must be PKCS#8 DER or one unencrypted PRIVATE KEY PEM
    /// block. The certificate must be X.509 DER or one CERTIFICATE PEM block. The live package changes only after the candidate verifies with
    /// complete declared coverage. Certificate-chain trust remains caller
    /// policy.
    #[cfg(feature = "digital-signatures")]
    pub fn sign(
        &mut self,
        private_key_pkcs8_der: &[u8],
        certificate_der: &[u8],
    ) -> Result<crate::SignatureReport> {
        let mut candidate = self.clone();
        let report = crate::signature::create_signature(
            &mut candidate,
            private_key_pkcs8_der,
            certificate_der,
        )?;
        *self = candidate;
        Ok(report)
    }

    /// Get the relationships for a specific part.
    pub fn get_part_rels(&self, part_name: &str) -> Option<&Relationships> {
        let key = deterministic_part_key(self.part_rels.keys(), part_name)?;
        self.part_rels
            .get(key)
            .map(|relationships| &**relationships)
    }

    /// Get mutable relationships for a case-equivalent normalized owner.
    pub fn get_part_rels_mut(&mut self, part_name: &str) -> Option<&mut Relationships> {
        let key = deterministic_part_key(self.part_rels.keys(), part_name)?.clone();
        self.part_rels
            .get_mut(&key)
            .map(|relationships| &mut **relationships)
    }

    #[cfg(feature = "digital-signatures")]
    pub(crate) fn stored_part_rels_owner(&self, part_name: &str) -> Option<&str> {
        deterministic_part_key(self.part_rels.keys(), part_name).map(String::as_str)
    }

    /// Get or create the relationships for a specific part.
    pub fn get_or_create_part_rels(&mut self, part_name: &str) -> &mut Relationships {
        let key = deterministic_part_key(self.part_rels.keys(), part_name)
            .cloned()
            .unwrap_or_else(|| part_name.to_owned());
        self.part_rels.entry(key).or_default()
    }

    /// Replaces the relationships for a part while preserving the package's
    /// existing spelling for a case-equivalent relationship owner.
    pub fn set_part_rels(&mut self, part_name: &str, relationships: Relationships) {
        let key = deterministic_part_key(self.part_rels.keys(), part_name)
            .cloned()
            .unwrap_or_else(|| part_name.to_owned());
        self.part_rels.insert(key, Shared::new(relationships));
    }

    /// Remove and return relationships for a case-equivalent normalized owner.
    pub fn remove_part_rels(&mut self, part_name: &str) -> Option<Relationships> {
        let key = deterministic_part_key(self.part_rels.keys(), part_name)?.clone();
        self.record_part_rels(&key);
        self.part_rels.remove(&key).map(Shared::into_inner)
    }

    /// Resolve the target URI of a relationship relative to its source part.
    ///
    /// `.` and `..` segments are collapsed, so a target such as
    /// `../media/image1.png` on `/word/charts/chart1.xml` resolves to
    /// `/media/image1.png` and matches the key it is stored under. Without
    /// this, parts referenced through a parent directory could never be found.
    pub fn resolve_rel_target(source_part: &str, rel_target: &str) -> String {
        let joined = if rel_target.starts_with('/') {
            rel_target.to_string()
        } else {
            // Directory of the source part, including the trailing slash.
            let dir = match source_part.rfind('/') {
                Some(pos) => &source_part[..=pos],
                None => "/",
            };
            format!("{dir}{rel_target}")
        };
        normalize_part_name(&joined)
    }

    /// Find the main document part URI by looking at package relationships.
    pub fn main_document_part(&self) -> Option<String> {
        self.package_rels
            .get_by_type(rel_types::DOCUMENT)
            .map(|rel| {
                if rel.target.starts_with('/') {
                    rel.target.clone()
                } else {
                    format!("/{}", rel.target)
                }
            })
    }

    /// Whether `part_name` is an item under `/[trash]/` that no relationship
    /// names. Word and Word for the web leave such items (`0000.dat`) in the
    /// files they save: space a former part held, kept and written back as
    /// it is, but no part of the document, so it needs no content type.
    pub fn is_unreferenced_trash(&self, part_name: &str) -> bool {
        const TRASH: &str = "/[trash]/";
        let in_trash = |name: &str| {
            name.get(..TRASH.len())
                .is_some_and(|folder| folder.eq_ignore_ascii_case(TRASH))
        };
        in_trash(part_name)
            && !std::iter::once(("/", &self.package_rels))
                .chain(
                    self.part_rels
                        .iter()
                        .map(|(owner, rels)| (owner.as_str(), &**rels)),
                )
                .flat_map(|(owner, rels)| rels.items.iter().map(move |rel| (owner, rel)))
                .filter(|(_, rel)| rel.target_mode.as_deref() != Some("External"))
                .any(|(owner, rel)| {
                    Self::resolve_rel_target(owner, &rel.target).eq_ignore_ascii_case(part_name)
                })
    }

    /// Create an empty package with the universal OPC content types.
    pub fn new() -> Self {
        OpcPackage {
            content_types: Shared::new(ContentTypes::minimal()),
            package_rels: Relationships::new(),
            part_rels: SharedMap::default(),
            parts: SharedMap::default(),
            content_types_source: None,
            trusted_baseline: false,
            part_journal: PartJournalSlot::default(),
        }
    }

    /// Create a package whose office document relationship targets a main part.
    pub fn with_main_part(part_name: &str, content_type: &str) -> Self {
        let mut package = Self::new();
        let part_name = part_name.strip_prefix('/').unwrap_or(part_name);
        package.package_rels.add(rel_types::DOCUMENT, part_name);
        package
            .content_types
            .add_override(&format!("/{part_name}"), content_type);
        package
    }

    fn serialize(&self) -> Result<SerializedPackage<'_>> {
        self.validate_graph()?;

        let content_types = self.content_types_bytes()?;
        let package_relationships = self.package_rels.to_xml()?;
        let mut part_relationships = Vec::with_capacity(self.part_rels.len());
        let mut relationship_owners = self.part_rels.iter().collect::<Vec<_>>();
        relationship_owners.sort_by_key(|(owner, _)| owner.as_str());
        for (owner, relationships) in relationship_owners {
            part_relationships.push((part_name_to_rels_path(owner), relationships.to_xml()?));
        }

        let mut parts = self
            .parts
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect::<Vec<_>>();
        parts.sort_by_key(|(name, _)| *name);
        validate_zip_entry_identities(&part_relationships, &parts)?;

        // No writer may publish a character XML 1.0 forbids, so every XML
        // entry is checked here, where every save of every format passes.
        self.reject_written_xml_characters("[Content_Types].xml", &content_types)?;
        self.reject_written_xml_characters("_rels/.rels", &package_relationships)?;
        for (rels_path, rels_xml) in &part_relationships {
            self.reject_written_xml_characters(rels_path, rels_xml)?;
        }
        for (name, data) in &parts {
            if is_xml_entry(&self.content_types, name) {
                self.reject_written_xml_characters(name, data)?;
            }
        }
        Ok(SerializedPackage {
            content_types,
            package_relationships,
            part_relationships,
            parts,
        })
    }

    pub(crate) fn validate_graph(&self) -> Result<()> {
        validate_part_map_identities(self.parts.keys())?;
        validate_part_map_identities(self.part_rels.keys())?;
        self.content_types.validate_identities()?;
        self.package_rels.validate_ids()?;
        for relationships in self.part_rels.values() {
            relationships.validate_ids()?;
        }
        Ok(())
    }
}

impl OpcPackage {
    /// Refuse the bytes of the XML part `part_name` when they hold a
    /// character XML 1.0 cannot carry, with the error a read or a save of
    /// that part gives.
    pub fn reject_part_xml_characters(part_name: &str, data: &[u8]) -> Result<()> {
        let Some((code_point, line, column)) = first_invalid_xml_character(data) else {
            return Ok(());
        };
        let name = part_name.strip_prefix('/').unwrap_or(part_name);
        Err(OpcError::InvalidXmlCharacter {
            part: format!("/{name}"),
            code_point,
            line,
            column,
        })
    }

    /// Refuse a forbidden literal XML character, including in unchanged parts.
    fn reject_written_xml_characters(&self, entry: &str, data: &[u8]) -> Result<()> {
        Self::reject_part_xml_characters(entry, data)
    }
}

/// Whether an entry is XML: a relationship or content types entry, or a part
/// whose content type ends in `xml`.
const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

fn is_xml_entry(content_types: &ContentTypes, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".rels")
        || part_identity(name) == part_identity("/[Content_Types].xml")
        || content_types
            .content_type_for(&format!("/{}", name.strip_prefix('/').unwrap_or(name)))
            .is_some_and(|content_type| content_type.to_ascii_lowercase().ends_with("xml"))
}

/// The offset and code point of the first invalid character of UTF-8 `data`. Blocks of 64 bytes are tested without a
/// branch per byte, which is several times faster than a test per byte on a part of many megabytes; only a block that
/// holds a control character other than tab, line feed and carriage return, or the byte `0xEF` (the lead of U+FFFE and
/// U+FFFF, and of the byte order mark), is read byte by byte.
fn first_invalid_utf8_character(data: &[u8]) -> Option<(usize, u32)> {
    let exact = |index: usize| match data[index] {
        byte @ (0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F) => Some((index, u32::from(byte))),
        0xEF if data.get(index + 1) == Some(&0xBF) => match data.get(index + 2) {
            Some(0xBE) => Some((index, 0xFFFE)),
            Some(0xBF) => Some((index, 0xFFFF)),
            _ => None,
        },
        _ => None,
    };
    let mut start = 0;
    for block in data.chunks(64) {
        let suspect = block.iter().fold(false, |found, &byte| {
            found | ((byte < 0x20) & !matches!(byte, b'\t' | b'\n' | b'\r')) | (byte == 0xEF)
        });
        if suspect && let Some(found) = (start..start + block.len()).find_map(exact) {
            return Some(found);
        }
        start += block.len();
    }
    None
}

/// The code point, line and column of the first character outside the XML
/// 1.0 `Char` production in a UTF-8 or UTF-16 entry. The byte scan keeps
/// producer XML available even when its decoder would reject that character.
fn first_invalid_xml_character(data: &[u8]) -> Option<(u32, usize, usize)> {
    if let Some(body) = data.strip_prefix(&[0xFF, 0xFE]) {
        return first_invalid_utf16_character(body, true);
    }
    if let Some(body) = data.strip_prefix(&[0xFE, 0xFF]) {
        return first_invalid_utf16_character(body, false);
    }
    if data.len() >= 4 && data[1] == 0 && data[3] == 0 {
        return first_invalid_utf16_character(data, true);
    }
    if data.len() >= 4 && data[0] == 0 && data[2] == 0 {
        return first_invalid_utf16_character(data, false);
    }
    let (offset, code_point) = first_invalid_utf8_character(data)?;
    let body_start = if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        3
    } else {
        0
    };
    let mut line = 1;
    let mut line_start = body_start;
    let mut index = body_start;
    while index < offset {
        match data[index] {
            b'\r' => {
                line += 1;
                if data.get(index + 1) == Some(&b'\n') {
                    index += 1;
                }
                line_start = index + 1;
            }
            b'\n' => {
                line += 1;
                line_start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    let column = data[line_start.min(offset)..offset]
        .iter()
        .filter(|byte| **byte & 0xC0 != 0x80)
        .count()
        + 1;
    Some((code_point, line, column))
}

fn first_invalid_utf16_character(data: &[u8], little_endian: bool) -> Option<(u32, usize, usize)> {
    let units = data.chunks_exact(2).map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    let mut line = 1;
    let mut column = 1;
    let mut after_cr = false;
    for decoded in char::decode_utf16(units) {
        let code_point = match decoded {
            Ok(character) => u32::from(character),
            Err(error) => u32::from(error.unpaired_surrogate()),
        };
        if matches!(code_point, 0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0xD800..=0xDFFF | 0xFFFE | 0xFFFF)
        {
            return Some((code_point, line, column));
        }
        match code_point {
            0x0D => {
                line += 1;
                column = 1;
                after_cr = true;
            }
            0x0A if after_cr => after_cr = false,
            0x0A => {
                line += 1;
                column = 1;
            }
            _ => {
                column += 1;
                after_cr = false;
            }
        }
    }
    None
}

pub(crate) fn part_identity(part_name: &str) -> String {
    normalize_part_name(part_name).to_ascii_lowercase()
}

fn deterministic_part_key<'a>(
    keys: impl Iterator<Item = &'a String>,
    part_name: &str,
) -> Option<&'a String> {
    let identity = part_identity(part_name);
    keys.filter(|candidate| has_part_identity(candidate, &identity))
        .min()
}

/// Whether a write stores the part or relationship owner `name` under a ZIP
/// entry that reading it back names `name` again: an absolute name with no
/// empty or dot segment and no trailing backslash, which the reader takes
/// for a directory. The ordinary entry name and the relationship entry name
/// must both pass `reject_zip_local_entry_name`. A failure there is not a
/// fast-path error. `reread` takes the ZIP fallback, and `write_to` keeps
/// its existing validation order.
fn written_as_is(name: &str) -> bool {
    let canonical = name.starts_with('/')
        && !name.ends_with('\\')
        && name
            .split('/')
            .skip(1)
            .all(|segment| !matches!(segment, "" | "." | ".."));
    canonical
        && reject_zip_local_entry_name(name.strip_prefix('/').unwrap_or(name)).is_ok()
        && reject_zip_local_entry_name(&part_name_to_rels_path(name)).is_ok()
}

/// Whether a write stores the part `name` under an entry that reading it
/// back does not name `name`: see [`written_as_is`], and a name that a
/// relationship or content types entry would take.
fn renamed_part(name: &str) -> bool {
    !written_as_is(name)
        || name
            .len()
            .checked_sub(".rels".len())
            .is_some_and(|start| name.as_bytes()[start..].eq_ignore_ascii_case(b".rels"))
        || name.eq_ignore_ascii_case("/[Content_Types].xml")
}

/// Whether `candidate` names the part `identity` names. A name that is its
/// own normalized form, as nearly every stored name is, is compared without
/// normalizing it, so a lookup allocates nothing per stored name.
fn has_part_identity(candidate: &str, identity: &str) -> bool {
    let normalized = candidate.starts_with('/')
        && !candidate.ends_with('/')
        && !candidate.contains("//")
        && !candidate.contains("/.");
    candidate.eq_ignore_ascii_case(identity) || !normalized && part_identity(candidate) == identity
}

fn validate_part_map_identities<'a>(keys: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut names = keys.collect::<Vec<_>>();
    let mut identities = HashSet::with_capacity(names.len());
    names.sort_unstable();
    for name in names {
        if !identities.insert(part_identity(name)) {
            return Err(OpcError::DuplicatePartName(name.clone()));
        }
    }
    Ok(())
}

fn validate_zip_entry_identities(
    part_relationships: &[(String, Vec<u8>)],
    parts: &[(&str, &[u8])],
) -> Result<()> {
    let mut identities = HashSet::from([
        part_identity("/[Content_Types].xml"),
        part_identity("/_rels/.rels"),
    ]);
    for (name, _) in part_relationships {
        if !identities.insert(part_identity(name)) {
            return Err(OpcError::DuplicatePartName(name.clone()));
        }
    }
    for (name, _) in parts {
        if !identities.insert(part_identity(name)) {
            return Err(OpcError::DuplicatePartName((*name).to_owned()));
        }
    }
    Ok(())
}

fn pre_index_entry_count<R: Read + Seek>(reader: &mut R) -> Result<u64> {
    let file_len = reader.seek(SeekFrom::End(0))?;
    if file_len < EOCD_LEN {
        return Err(invalid_zip("end of central directory not found"));
    }

    let tail_len = file_len.min(ZIP_TAIL_LEN);
    let tail_start = file_len - tail_len;
    reader.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0; tail_len as usize];
    reader.read_exact(&mut tail)?;

    let last_candidate = tail.len() - EOCD_LEN as usize;
    let entry_count = (0..=last_candidate)
        .rev()
        .filter(|&offset| tail[offset..].starts_with(&EOCD_SIGNATURE))
        .filter_map(|offset| eocd_entry_count(&tail, tail_start, file_len, offset))
        .max();

    entry_count.ok_or_else(|| invalid_zip("valid end of central directory not found"))
}

// File and Cursor readers share the same physical directory scan. Indexed
// metadata supplies zip's actual UTF-8/CP437 decoder for each raw name, so
// this guard adds no second name encoding policy.
fn physical_duplicate_part_name<R: Read + Seek>(
    reader: &mut R,
    directory_start: u64,
    count: u64,
    metadata: &zip::read::ZipArchiveMetadata,
) -> Result<Option<String>> {
    let mut decoded = HashMap::new();
    for index in 0..metadata.len() {
        let entry = metadata.entry(index)?;
        let name = if entry.is_dir() {
            None
        } else {
            Some(
                normalize_part_name(entry.name()?.as_ref())
                    .trim_start_matches('/')
                    .to_owned(),
            )
        };
        decoded.insert(entry.name_raw().to_vec(), name);
    }
    reader.seek(SeekFrom::Start(directory_start))?;
    let mut identities = HashSet::new();
    for _ in 0..count {
        let mut header = [0; 46];
        reader.read_exact(&mut header)?;
        if !header.starts_with(b"PK\x01\x02") {
            return Err(invalid_zip("invalid central directory entry"));
        }
        let name_length = usize::from(read_u16(&header, 28).expect("fixed central header"));
        let mut raw_name = vec![0; name_length];
        reader.read_exact(&mut raw_name)?;
        let name = decoded
            .get(&raw_name)
            .ok_or_else(|| invalid_zip("central directory name is not indexed"))?;
        if let Some(name) = name
            && !identities.insert(name.to_ascii_lowercase())
        {
            return Ok(Some(name.clone()));
        }
        let extra = u32::from(read_u16(&header, 30).expect("fixed central header"));
        let comment = u32::from(read_u16(&header, 32).expect("fixed central header"));
        reader.seek(SeekFrom::Current(i64::from(extra + comment)))?;
    }
    Ok(None)
}

fn eocd_entry_count(tail: &[u8], tail_start: u64, file_len: u64, offset: usize) -> Option<u64> {
    let eocd = tail.get(offset..offset.checked_add(EOCD_LEN as usize)?)?;
    let comment_len = u64::from(read_u16(eocd, 20)?);
    let absolute_offset = tail_start.checked_add(offset as u64)?;
    if absolute_offset
        .checked_add(EOCD_LEN)?
        .checked_add(comment_len)?
        > file_len
    {
        return None;
    }

    let disk_number = read_u16(eocd, 4)?;
    let central_directory_disk = read_u16(eocd, 6)?;
    if disk_number != 0 || central_directory_disk != 0 {
        return None;
    }

    let entries_on_disk = read_u16(eocd, 8)?;
    let total_entries = read_u16(eocd, 10)?;
    let central_directory_size = read_u32(eocd, 12)?;
    let central_directory_offset = read_u32(eocd, 16)?;
    let uses_zip64 = entries_on_disk == u16::MAX
        || total_entries == u16::MAX
        || central_directory_size == u32::MAX
        || central_directory_offset == u32::MAX;

    if uses_zip64 {
        return zip64_entry_count(tail, tail_start, absolute_offset);
    }
    if entries_on_disk != total_entries
        || !central_directory_bounds_are_plausible(
            absolute_offset,
            u64::from(central_directory_offset),
            u64::from(central_directory_size),
        )
    {
        return None;
    }

    Some(u64::from(total_entries))
}

fn zip64_entry_count(tail: &[u8], tail_start: u64, eocd_offset: u64) -> Option<u64> {
    let locator_offset = eocd_offset.checked_sub(ZIP64_EOCD_LOCATOR_LEN)?;
    let locator = tail_slice(tail, tail_start, locator_offset, ZIP64_EOCD_LOCATOR_LEN)?;
    if !locator.starts_with(&ZIP64_EOCD_LOCATOR_SIGNATURE)
        || read_u32(locator, 4)? != 0
        || read_u32(locator, 16)? != 1
    {
        return None;
    }

    let zip64_offset = read_u64(locator, 8)?;
    let zip64 = tail_slice(tail, tail_start, zip64_offset, MIN_ZIP64_EOCD_LEN)?;
    if !zip64.starts_with(&ZIP64_EOCD_SIGNATURE) {
        return None;
    }
    let record_size = read_u64(zip64, 4)?;
    if record_size < 44
        || zip64_offset.checked_add(12)?.checked_add(record_size)? != locator_offset
        || read_u32(zip64, 16)? != 0
        || read_u32(zip64, 20)? != 0
    {
        return None;
    }

    let entries_on_disk = read_u64(zip64, 24)?;
    let total_entries = read_u64(zip64, 32)?;
    if entries_on_disk != total_entries
        || !central_directory_bounds_are_plausible(
            zip64_offset,
            read_u64(zip64, 48)?,
            read_u64(zip64, 40)?,
        )
    {
        return None;
    }

    Some(total_entries)
}

fn central_directory_bounds_are_plausible(
    directory_end: u64,
    relative_directory_offset: u64,
    directory_size: u64,
) -> bool {
    directory_end
        .checked_sub(directory_size)
        .is_some_and(|actual_directory_offset| relative_directory_offset <= actual_directory_offset)
}

fn tail_slice(tail: &[u8], tail_start: u64, absolute_offset: u64, len: u64) -> Option<&[u8]> {
    let offset = usize::try_from(absolute_offset.checked_sub(tail_start)?).ok()?;
    let len = usize::try_from(len).ok()?;
    tail.get(offset..offset.checked_add(len)?)
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        bytes.get(offset..offset.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// The smallest a ZIP local file header can be, before its name and extra field.
const LOCAL_HEADER_MIN: u64 = 30;

/// Refuse from the central directory alone, before any entry is inflated:
/// the declared sizes over the limits, and entries whose stored bytes overlap
/// (a ZIP bomb has many entries read from the same bytes, so that a small
/// file inflates to many times its size).
fn refuse_before_inflating(
    metadata: &zip::read::ZipArchiveMetadata,
    limits: PackageReadLimits,
) -> Result<()> {
    let mut declared_total = 0_u64;
    let mut spans = Vec::with_capacity(metadata.len());
    for index in 0..metadata.len() {
        let entry = metadata.entry(index)?;
        if entry.is_dir() {
            continue;
        }
        if entry.size() > limits.max_part_uncompressed_bytes {
            return Err(OpcError::PackageLimitExceeded {
                kind: "part size",
                limit: limits.max_part_uncompressed_bytes,
            });
        }
        declared_total = declared_total.saturating_add(entry.size());
        spans.push((
            entry.header_start(),
            entry
                .header_start()
                .saturating_add(LOCAL_HEADER_MIN)
                .saturating_add(entry.compressed_size()),
        ));
    }
    if declared_total > limits.max_total_uncompressed_bytes {
        return Err(OpcError::PackageLimitExceeded {
            kind: "total uncompressed size",
            limit: limits.max_total_uncompressed_bytes,
        });
    }
    spans.sort_unstable();
    if spans.windows(2).any(|pair| pair[1].0 < pair[0].1) {
        return Err(invalid_zip(
            "ZIP entries overlap: the stored bytes of one entry are read as another's, refused before inflating",
        ));
    }
    Ok(())
}

fn invalid_zip(detail: &'static str) -> OpcError {
    OpcError::Zip(zip::result::ZipError::InvalidArchive(detail.into()))
}

impl Default for OpcPackage {
    fn default() -> Self {
        Self::new()
    }
}

/// Replace the file at `path` with `bytes` through a synced sibling file.
///
/// The bytes are written to `.{file name}.{staging_tag}-{process id}-{attempt}.tmp`
/// beside the file being replaced, synced, and renamed over it, so readers see
/// the old file or the new one and never a partial write. A file name too long
/// for that staging name is shortened in it. Any failure removes the staged
/// file and leaves the destination as it was. A symbolic link at `path` is
/// followed and kept, and the file it names is replaced. On Unix the
/// replacement keeps the permission bits of the file it replaces, from the
/// moment the staged file is created. The owner, extended attributes, and
/// other hard links of that file are not carried over. A file this process
/// cannot open for writing is refused and left as it was.
///
/// A path that names a device or a FIFO, such as `/dev/null`, has no file to
/// replace. It takes the bytes in place, as a plain write would.
///
/// `staging_tag` is a fragment of a file name and must not contain a path
/// separator.
///
/// # Errors
///
/// Returns `invalid_name_message` when `path` names no file, the error of
/// opening the file to replace for writing, such as
/// [`PermissionDenied`](std::io::ErrorKind::PermissionDenied) when it is
/// read-only, an
/// [`InvalidInput`](std::io::ErrorKind::InvalidInput) error when `path` goes
/// through more than 40 symbolic links, `exhausted_message` when every staging
/// name is taken, and the I/O error of a failed write, staging, sync, or
/// rename.
pub fn write_atomic_file(
    path: &Path,
    bytes: &[u8],
    staging_tag: &str,
    invalid_name_message: &'static str,
    exhausted_message: &'static str,
) -> std::io::Result<()> {
    // The error names the path as given, `path: reason`, with its kind kept.
    write_atomic_file_unnamed(
        path,
        bytes,
        staging_tag,
        invalid_name_message,
        exhausted_message,
    )
    .map_err(|error| {
        let kind = error.kind();
        std::io::Error::new(kind, format!("{}: {error}", path.display()))
    })
}

fn write_atomic_file_unnamed(
    path: &Path,
    bytes: &[u8],
    staging_tag: &str,
    invalid_name_message: &'static str,
    exhausted_message: &'static str,
) -> std::io::Result<()> {
    // Renaming over a device or a FIFO would put a regular file in its place.
    // The kernel follows every link here, including /dev/stdout.
    if std::fs::metadata(path).is_ok_and(|metadata| !metadata.is_file() && !metadata.is_dir()) {
        return std::fs::write(path, bytes);
    }
    let path = resolve_symbolic_links(path)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, invalid_name_message)
    })?;
    let existing = std::fs::metadata(&path).ok();
    // A rename needs write access to the directory, not to the file it
    // replaces. Opening the file for writing, without truncating it, refuses
    // the files the in-place write refused, such as a read-only file or
    // another user's file.
    if existing.as_ref().is_some_and(std::fs::Metadata::is_file) {
        std::fs::OpenOptions::new().write(true).open(&path)?;
    }
    // Only Unix mode bits carry over. On Windows the staged file keeps its
    // default attributes.
    let permissions = existing
        .filter(|_| cfg!(unix))
        .map(|metadata| metadata.permissions());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    // Creating the staged file with the kept mode means it is never more open
    // than the file it replaces. The umask can narrow that mode, so it is set
    // again once the file exists.
    #[cfg(unix)]
    if let Some(permissions) = &permissions {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        options.mode(permissions.mode());
    }
    // wasm targets have no process id, and std panics when asked for one. The
    // retry below covers two processes that share a staging name.
    let process_id = if cfg!(target_family = "wasm") {
        0
    } else {
        std::process::id()
    };
    for attempt in 0..128_u8 {
        let temporary = parent.join(staging_file_name(
            file_name,
            &format!(".{staging_tag}-{process_id}-{attempt}.tmp"),
        ));
        let mut file = match options.open(&temporary) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let result = permissions
            .clone()
            .map_or(Ok(()), |permissions| file.set_permissions(permissions))
            .and_then(|()| file.write_all(bytes))
            .and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| replace_file(&temporary, &path));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        return result;
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        exhausted_message,
    ))
}

/// How a facade's `save` treats its destination.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SaveOptions {
    /// Replace the file the document was opened from. Off by default: `save`
    /// refuses that file, so an edit never silently replaces its own input.
    /// Even then the save refuses, and writes nothing, when the file holds
    /// other bytes than the document was opened from (see [`OpenedSource`]).
    pub overwrite_source: bool,
}

/// The file a document was opened from, and the SHA-256 of the bytes it held
/// then, so a save over that file can tell that someone else changed it.
///
/// The digest is of the raw file (the ZIP, or the encrypted container of a
/// password-protected file), not of the package, and is compared by content:
/// a file that is touched or replaced by a rename with the same bytes is
/// unchanged. A save over the file records the bytes it wrote, so a second
/// save in the same session passes. A source deleted since the open is no
/// longer the source, and is again once a save has written it.
///
/// A clone carries a copy of the digest, not a shared one: once the clone has
/// saved over the source, the file holds bytes the original did not write,
/// and the original's next save over it is refused.
pub struct OpenedSource {
    path: PathBuf,
    digest: Mutex<[u8; 32]>,
    /// The password the file was opened with, which a save writes it back
    /// with unless the caller removes it.
    password: Mutex<Option<String>>,
}

impl std::fmt::Debug for OpenedSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenedSource")
            .field("path", &self.path)
            .field("password", &self.password().map(|_| "<set>"))
            .finish_non_exhaustive()
    }
}

impl Clone for OpenedSource {
    fn clone(&self) -> Self {
        Self {
            path: self.path.clone(),
            digest: Mutex::new(self.digest()),
            password: Mutex::new(self.password()),
        }
    }
}

impl OpenedSource {
    /// The source of a document read from `bytes` at `path`. A path that
    /// cannot be resolved records nothing.
    pub fn new(path: &Path, bytes: &[u8]) -> Option<Self> {
        Some(Self {
            path: std::fs::canonicalize(path).ok()?,
            digest: Mutex::new(Sha256::digest(bytes).into()),
            password: Mutex::new(None),
        })
    }

    /// The source of a document that was not read from a file: it names no
    /// file, so no save is a save over it, and it holds no password until
    /// [`Self::set_password`].
    pub fn detached() -> Self {
        Self {
            path: PathBuf::new(),
            digest: Mutex::new([0; 32]),
            password: Mutex::new(None),
        }
    }

    /// A detached source for a document opened from bytes with `password`.
    pub fn from_password(password: &str) -> Self {
        Self::detached().with_password(password)
    }

    /// This source, for a file opened with `password`.
    #[must_use]
    pub fn with_password(self, password: &str) -> Self {
        self.set_password(password);
        self
    }

    /// The password later saves write the file with: the one it was opened
    /// with, or the last one a `save_encrypted` wrote, until
    /// [`Self::remove_password`].
    pub fn password(&self) -> Option<String> {
        self.password
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Makes `password` the one later saves write the file with.
    pub fn set_password(&self, password: &str) {
        *self.password.lock().unwrap_or_else(PoisonError::into_inner) = Some(password.to_owned());
    }

    /// Forgets the password: a save then writes a plain file.
    pub fn remove_password(&self) {
        *self.password.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// The resolved path the document was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether `target` is the file this document was opened from.
    pub fn is_source(&self, target: &Path) -> bool {
        is_same_file(&self.path, target)
    }

    /// Whether `target` is the source and now holds other bytes than the
    /// document was opened from, or than the last save over it wrote.
    ///
    /// # Errors
    ///
    /// The I/O error of reading `target`.
    pub fn changed_since_open(&self, target: &Path) -> std::io::Result<bool> {
        if !self.is_source(target) {
            return Ok(false);
        }
        let bytes = std::fs::read(target).map_err(|error| {
            std::io::Error::new(error.kind(), format!("{}: {error}", target.display()))
        })?;
        Ok(<[u8; 32]>::from(Sha256::digest(bytes)) != self.digest())
    }

    /// Records that a save wrote `bytes` to `target`: when `target` is the
    /// source now (it was, or it was deleted and the save made it again),
    /// the source is what the save wrote. Any other target changes nothing.
    pub fn record_save(&self, target: &Path, bytes: &[u8]) {
        if !self.is_source(target) {
            return;
        }
        *self.digest.lock().unwrap_or_else(PoisonError::into_inner) = Sha256::digest(bytes).into();
    }

    fn digest(&self) -> [u8; 32] {
        *self.digest.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether `a` and `b` name the same existing file, whatever their spelling.
///
/// Unix compares the device and inode, so a symbolic link, a `..` spelling or
/// a hard link of a file is that file. Elsewhere the canonical paths are
/// compared, which resolves links and, on Windows, the case of each name. A
/// path that names no file is never the same file as another.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }
}

/// Name a staged file `.{file name}{suffix}`, keeping it within 255 bytes.
///
/// Common file systems refuse a longer name, so a long file name keeps only
/// the prefix that fits, cut on a character boundary.
fn staging_file_name(file_name: &std::ffi::OsStr, suffix: &str) -> std::ffi::OsString {
    let available = 255_usize.saturating_sub(1 + suffix.len());
    let mut name = std::ffi::OsString::from(".");
    if file_name.len() <= available {
        name.push(file_name);
    } else {
        let file_name = file_name.to_string_lossy();
        let mut end = available.min(file_name.len());
        while !file_name.is_char_boundary(end) {
            end -= 1;
        }
        name.push(&file_name[..end]);
    }
    name.push(suffix);
    name
}

/// Follow symbolic links from `path` to the file a save replaces.
///
/// A relative link target resolves against the directory holding the link,
/// and a dangling link resolves to the missing file it names.
fn resolve_symbolic_links(path: &Path) -> std::io::Result<PathBuf> {
    let mut resolved = path.to_path_buf();
    // Up to 40 links are followed, the Linux limit, so 41 paths are checked.
    // A longer chain is treated as a loop.
    for _ in 0..=40 {
        match std::fs::symlink_metadata(&resolved) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let target = std::fs::read_link(&resolved)?;
                resolved = match resolved.parent() {
                    Some(parent) => parent.join(target),
                    None => target,
                };
            }
            _ => return Ok(resolved),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "too many levels of symbolic links",
    ))
}

#[cfg(not(target_os = "windows"))]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

#[cfg(target_os = "windows")]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: both path buffers are NUL-terminated and remain alive for the call.
    let replaced = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Collapse `.` and `..` segments in an absolute part name.
///
/// A `..` that would escape the package root is dropped, matching how OPC
/// consumers treat over-long parent traversals.
fn normalize_part_name(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }

    let mut out = String::with_capacity(path.len());
    for segment in segments {
        out.push('/');
        out.push_str(segment);
    }
    if out.is_empty() { "/".to_string() } else { out }
}

/// Convert a .rels file path to the part name it belongs to.
/// e.g. "word/_rels/document.xml.rels" → "/word/document.xml"
fn rels_path_to_part_name(rels_path: &str) -> String {
    // Strip the ".rels" suffix once (`trim_end_matches` would strip repeats,
    // turning "a.rels.rels" into "a") and drop only the "_rels" path segment
    // that directly precedes the file name.
    let lowercase = rels_path.to_ascii_lowercase();
    let without_suffix = if lowercase.ends_with(".rels") {
        &rels_path[..rels_path.len() - ".rels".len()]
    } else {
        rels_path
    };
    let lowercase = without_suffix.to_ascii_lowercase();
    let path = match lowercase.rfind("_rels/") {
        Some(pos) => format!(
            "{}{}",
            &without_suffix[..pos],
            &without_suffix[pos + "_rels/".len()..]
        ),
        None => without_suffix.to_string(),
    };
    if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    }
}

/// Refuse a ZIP entry name that pinned `zip` 9.0.3 `ZipWriter::start_file`
/// rejects before it writes the payload.
///
/// The local-header types are private. `SimpleFileOptions::default` adds no
/// extra field, and the fixed local header is the 30-byte ZIP local file
/// header. Their sum with the file name must stay below `u16::MAX`. The
/// boundary is pinned by `zip_entries_and_write_to_share_pinned_zip_name_limit`
/// against that writer, not against this constant alone.
fn reject_zip_local_entry_name(name: &str) -> Result<()> {
    const LOCAL_HEADER_WITHOUT_NAME_OR_EXTRA: usize = 30;
    if LOCAL_HEADER_WITHOUT_NAME_OR_EXTRA.saturating_add(name.len()) >= usize::from(u16::MAX) {
        return Err(zip::result::ZipError::InvalidArchive(
            "ZipLocalBlock + filename + extra fields must be less than 64KiB when combined".into(),
        )
        .into());
    }
    Ok(())
}

/// Convert a part name to its .rels file path.
/// e.g. "/word/document.xml" → "word/_rels/document.xml.rels"
fn part_name_to_rels_path(part_name: &str) -> String {
    let name = part_name.strip_prefix('/').unwrap_or(part_name);
    if let Some(pos) = name.rfind('/') {
        let dir = &name[..pos];
        let file = &name[pos + 1..];
        format!("{dir}/_rels/{file}.rels")
    } else {
        format!("_rels/{name}.rels")
    }
}

/// A directory given as a package, named as a missing file is, whatever the
/// platform says on opening it (Windows: access denied).
fn refuse_directory(path: &Path) -> Result<()> {
    if std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(OpcError::at(path)(std::io::Error::other("Is a directory")));
    }
    Ok(())
}
