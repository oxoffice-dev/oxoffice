//! Document properties: core, application and custom properties, and the application properties (slide count, titles) that a slide edit refreshes.

use super::*;
use oxoffice_opc::properties::{
    EXTENDED_PROPERTIES_NS, PropertiesError, changed_application_properties,
    patch_application_properties, prepare_application_properties, prepare_core_properties,
    property_child_ranges, property_part, remove_custom_property, set_custom_property,
    write_application_properties, write_core_properties,
};

/// What a slide edit changed, for the package metadata that counts slides.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MetadataEdit {
    /// Slides were added: counts and title lists follow.
    Addition,
    /// A slide was removed: counts, title lists and the thumbnail follow.
    Removal,
    /// A slide was hidden or shown: the hidden-slide count follows.
    Visibility,
}
impl From<PropertiesError> for Error {
    fn from(error: PropertiesError) -> Self {
        match error {
            PropertiesError::Invalid { operation, message } => {
                invalid_shape_mutation(operation, message)
            }
            PropertiesError::ExternalRelationship { relationship_id } => {
                Error::ExternalRelationship {
                    source_part: "/".to_owned(),
                    relationship_id,
                }
            }
            PropertiesError::MissingPart { part_name } => Error::MissingPart { part_name },
            PropertiesError::PartCollision { part_name } => {
                Error::CorePropertiesPartCollision { part_name }
            }
        }
    }
}

impl Presentation {
    /// Returns shared package core properties without dirtying their source part.
    pub fn core_properties(&self) -> Option<&CoreProperties> {
        self.core_properties.as_ref()
    }

    /// Returns mutable shared core properties, materializing the package model.
    pub fn core_properties_mut(&mut self) -> &mut CoreProperties {
        self.core_properties_dirty = true;
        self.core_properties
            .get_or_insert_with(CoreProperties::default)
    }

    /// Changes known core fields while retaining every unowned imported byte.
    ///
    /// The core title (`dc:title`) is the user's: a slide edit never changes
    /// it, while a save after a slide edit refreshes `docProps/app.xml` (see
    /// [`Self::application_properties`]).
    pub fn set_core_properties(&mut self, mut properties: CoreProperties) -> Result<()> {
        // An unchanged field keeps the bytes the file wrote, so only a value
        // the file does not hold is refused.
        let held = self
            .package
            .package_rels
            .get_by_type(rel_types::CORE_PROPERTIES)
            .and_then(|_| self.package.get_part(&self.core_properties_part_name))
            .and_then(|source| CoreProperties::from_xml(source).ok());
        prepare_core_properties(&mut properties, held.as_ref())?;
        if self.core_properties.as_ref() == Some(&properties) {
            return Ok(());
        }
        let mut candidate = self.clone();
        // The patch starts from what the part holds, not from a model the
        // mutable accessor may have changed since.
        write_core_properties(
            &mut candidate.package,
            &self.core_properties_part_name,
            held.as_ref().or(self.core_properties.as_ref()),
            &properties,
        )?;
        candidate.core_properties = Some(properties);
        candidate.core_properties_dirty = false;
        self.commit_candidate(candidate)
    }

    /// Removes the owned core bundle without changing any other source part.
    pub fn remove_core_properties(&mut self) -> Result<Option<CoreProperties>> {
        let Some(old) = self.core_properties.clone() else {
            return Ok(None);
        };
        let mut candidate = self.clone();
        candidate
            .package
            .remove_part(&self.core_properties_part_name);
        candidate
            .package
            .content_types
            .remove_override(&self.core_properties_part_name);
        candidate
            .package
            .package_rels
            .items
            .retain(|rel| rel.rel_type != rel_types::CORE_PROPERTIES);
        candidate.core_properties = None;
        candidate.core_properties_dirty = false;
        self.commit_candidate(candidate)?;
        Ok(Some(old))
    }

    /// Returns cached application properties without dirtying retained XML.
    ///
    /// A save after a slide edit refreshes the slide, notes and hidden-slide
    /// counts of `docProps/app.xml`. After any edit of a slide's content but
    /// a hide or a show, or a change of the slide list, it also drops what
    /// oxoffice does not recount: the title lists (`HeadingPairs`,
    /// `TitlesOfParts`) and the `Words` and `Paragraphs` counts, which
    /// PowerPoint writes again on its next save. So does an edit of a
    /// layout, a master or a theme, which the lists name. A hide or a show
    /// alone keeps them.
    pub fn application_properties(&self) -> Option<&AppProperties> {
        self.application_properties.as_ref()
    }

    /// Publishes application properties after staged validation and source preservation.
    ///
    /// A field equal to what [`Self::application_properties`] gave is left
    /// as the part has it: after a slide edit not yet committed, the refresh
    /// of the counts wins over a stale copy, and a field set to a new value
    /// wins over the refresh.
    pub fn set_application_properties(&mut self, properties: AppProperties) -> Result<()> {
        prepare_application_properties(&properties)?;
        // A slide edit still pending refreshes app.xml when it is committed:
        // commit it first, then apply only the fields the caller changed, so
        // that neither the refresh nor a stale copy undoes the other.
        let before = self.application_properties.clone();
        let pending = self.clone();
        self.commit_candidate(pending)?;
        let properties = match (&before, &self.application_properties) {
            (Some(before), Some(current)) if before != current => {
                changed_application_properties(before, &properties, current)
            }
            _ => properties,
        };
        if self.application_properties.as_ref() == Some(&properties) {
            return Ok(());
        }
        let mut candidate = self.clone();
        write_application_properties(
            &mut candidate.package,
            self.application_properties.as_ref(),
            &properties,
        )?;
        candidate.application_properties = Some(properties);
        self.commit_candidate(candidate)
    }

    /// Removes the owned application part and relationship together.
    pub fn remove_application_properties(&mut self) -> Result<Option<AppProperties>> {
        let Some(old) = self.application_properties.clone() else {
            return Ok(None);
        };
        let mut candidate = self.clone();
        if let Some(name) = property_part(
            &candidate.package,
            rel_types::EXTENDED_PROPERTIES,
            content_types::EXTENDED_PROPERTIES,
        )? {
            candidate.package.remove_part(&name);
            candidate.package.content_types.remove_override(&name);
            candidate
                .package
                .package_rels
                .items
                .retain(|rel| rel.rel_type != rel_types::EXTENDED_PROPERTIES);
        }
        candidate.application_properties = None;
        self.commit_candidate(candidate)?;
        Ok(Some(old))
    }

    /// Returns custom properties in retained package order.
    pub fn custom_properties(&self) -> &[CustomProperty] {
        self.custom_properties
            .as_ref()
            .map(|p| p.properties.as_slice())
            .unwrap_or_default()
    }
    /// Finds a case-sensitive custom property name.
    pub fn custom_property(&self, name: &str) -> Option<&CustomProperty> {
        self.custom_properties()
            .iter()
            .find(|p| p.name.as_deref() == Some(name))
    }
    /// Changes one named value while retaining its existing identity and source order.
    pub fn set_custom_property(&mut self, property: CustomProperty) -> Result<()> {
        // A value the property already has changes nothing, and costs no copy.
        if let Some(old) = property
            .name
            .as_deref()
            .filter(|name| !name.is_empty())
            .and_then(|name| self.custom_property(name))
            && old.value.is_same_value(&property.value)
        {
            return Ok(());
        }
        let mut candidate = self.clone();
        set_custom_property(
            &mut candidate.package,
            &mut candidate.custom_properties,
            property,
        )?;
        self.commit_candidate(candidate)
    }
    /// Removes one property without changing other values or order.
    pub fn remove_custom_property(&mut self, name: &str) -> Result<Option<CustomProperty>> {
        if self.custom_property(name).is_none() {
            return Ok(None);
        }
        let mut candidate = self.clone();
        let old = remove_custom_property(
            &mut candidate.package,
            &mut candidate.custom_properties,
            name,
        )?;
        self.commit_candidate(candidate)?;
        Ok(old)
    }
}

/// Drops the package thumbnail: its part, its package relationship and its
/// content type entry together. An external thumbnail relationship stays.
///
/// The thumbnail pictures the first slide as it was last saved. Rendering a
/// new one would need a JPEG encoder at PowerPoint's size, and a missing
/// thumbnail is valid (viewers draw the file icon), so a stale picture goes
/// and none is written.
pub(super) fn drop_thumbnail(package: &mut OpcPackage) {
    let parts = package
        .package_rels
        .items
        .iter()
        .filter(|relationship| {
            relationship.rel_type == rel_types::THUMBNAIL && !relationship_is_external(relationship)
        })
        .map(|relationship| OpcPackage::resolve_rel_target("/", &relationship.target))
        .collect::<Vec<_>>();
    for part in &parts {
        package.remove_part(part);
        package.content_types.remove_override(part);
    }
    package.package_rels.items.retain(|relationship| {
        relationship.rel_type != rel_types::THUMBNAIL || relationship_is_external(relationship)
    });
}

impl Presentation {
    /// Keeps the package metadata in step with a slide edit.
    ///
    /// `docProps/app.xml` gets the deck's counts where it has them: after a
    /// slide is added or removed, the slide, notes and hidden-slide counts,
    /// and what the edit makes stale goes (see
    /// [`Self::refreshed_application_properties`]). After a hide or a show,
    /// only the hidden-slide count. A save refreshes them again whenever a
    /// slide, its notes or the slide list changed, so text edits, notes and
    /// moves are covered too. An app.xml with a count the source-preserving
    /// patch cannot edit (a foreign or doubled spelling) keeps its counts but
    /// loses the stale lists; one outside the extended-properties namespace
    /// is no app.xml anything reads, and is left as it was rather than
    /// refusing the edit.
    ///
    /// After a removal the package thumbnail goes too (see
    /// [`drop_thumbnail`]), as it does on any save after an edit of the
    /// package outside `docProps/`.
    pub(super) fn refresh_document_metadata(&mut self, edit: MetadataEdit) -> Result<()> {
        let thumbnail = edit == MetadataEdit::Removal;
        let structure = edit != MetadataEdit::Visibility;
        if thumbnail {
            drop_thumbnail(&mut self.package);
        }
        let Some((part, xml, properties)) =
            self.refreshed_application_properties(structure, structure)?
        else {
            return Ok(());
        };
        self.package.set_part(&part, xml);
        self.application_properties = Some(properties);
        Ok(())
    }

    /// `docProps/app.xml` with the deck's counts, or `None` when there is
    /// none, or the source-preserving patch cannot edit it. `counts` refreshes
    /// the slide and notes counts (the hidden-slide count always follows);
    /// `stale` drops what an edit of slide text, order or structure makes
    /// stale and oxoffice does not recount: the title lists
    /// (`HeadingPairs`, `TitlesOfParts`, whose group names are localised) and
    /// the `Words` and `Paragraphs` counts. PowerPoint writes them again on
    /// its next save. The core title (`dc:title`) is the user's and is kept.
    pub(super) fn refreshed_application_properties(
        &self,
        counts: bool,
        stale: bool,
    ) -> Result<Option<(String, Vec<u8>, AppProperties)>> {
        let (Some(old), Some(part)) = (
            self.application_properties.clone(),
            property_part(
                &self.package,
                rel_types::EXTENDED_PROPERTIES,
                content_types::EXTENDED_PROPERTIES,
            )?,
        ) else {
            return Ok(None);
        };
        let count = |keep: fn(&SlideRecord) -> bool| {
            i32::try_from(self.slides.iter().filter(|record| keep(record)).count())
                .unwrap_or(i32::MAX)
        };
        let mut new = old.clone();
        if counts {
            new.slides = old.slides.map(|_| count(|_| true));
            // `Notes` counts slides containing notes, not empty notes pages.
            new.notes = old.notes.map(|_| {
                count(|record| {
                    record
                        .notes
                        .as_ref()
                        .is_some_and(|notes| !notes.notes.notes_text().trim().is_empty())
                })
            });
        }
        new.hidden_slides = old
            .hidden_slides
            .map(|_| count(|record| record.slide.hidden()));
        let source = required_part(&self.package, &part)?;
        let patch = |bytes: Vec<u8>| {
            property_child_ranges(&bytes, EXTENDED_PROPERTIES_NS, "Properties")
                .map(|ranges| (bytes, ranges))
        };
        let patched = patch_application_properties(source, &old, &new).and_then(patch);
        let mut unpatched = false;
        let (patched, (children, _)) = match patched {
            Ok(patched) => patched,
            // A count the patch cannot edit (a foreign or doubled spelling)
            // stays as it was, but the lists that went stale still go: they
            // are found by their namespace alone.
            Err(_) if stale => match patch(source.to_vec()) {
                Ok(patched) => {
                    unpatched = true;
                    patched
                }
                Err(_) => return Ok(None),
            },
            Err(_) => return Ok(None),
        };
        let mut xml = Vec::with_capacity(patched.len());
        let mut cursor = 0;
        for (_, _, start, end) in children.iter().filter(|(uri, local, _, _)| {
            stale
                && uri.as_deref() == Some(EXTENDED_PROPERTIES_NS)
                && matches!(
                    local.as_str(),
                    "HeadingPairs" | "TitlesOfParts" | "Words" | "Paragraphs"
                )
        }) {
            xml.extend_from_slice(&patched[cursor..*start]);
            cursor = *end;
        }
        xml.extend_from_slice(&patched[cursor..]);
        if xml.as_slice() == source {
            return Ok(None);
        }
        let properties = match AppProperties::from_xml(&xml) {
            Ok(properties) => properties,
            // A file the properties reader refuses is left as it was.
            Err(_) if unpatched => return Ok(None),
            Err(error) => return Err(footer_malformed(&part, error.to_string())),
        };
        Ok(Some((part, xml, properties)))
    }
}
