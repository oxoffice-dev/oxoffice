//! Document properties: the core properties (title, subject, creator,
//! keywords, description, dates), the application properties (company,
//! manager and what the producer wrote) and the custom properties (named,
//! typed values), as the PowerPoint facade has them.
//!
//! An edit changes the fields it is given in the part that holds them and
//! leaves every other byte of it; a part the workbook lacks is made, with its
//! relationship and content type, and only then. A save changes none of them:
//! `modified` and `lastModifiedBy` are the caller's to set, as in a
//! presentation. A part that does not read (its XML is malformed, its
//! relationship names a missing part) reads as no properties, and refuses an
//! edit with the reason. The custom properties of a Strict Open XML workbook
//! are in namespaces the model does not read: they read as none and are not
//! edited.

use std::sync::OnceLock;

use oxoffice_core::app_properties::AppProperties;
use oxoffice_core::core_properties::CoreProperties;
use oxoffice_core::custom_properties::{CustomProperties, CustomProperty};
use oxoffice_opc::OpcPackage;
use oxoffice_opc::content_types;
use oxoffice_opc::properties::{
    PropertiesError, prepare_application_properties, prepare_core_properties, property_part,
    remove_custom_property, set_custom_property, write_application_properties,
    write_core_properties,
};
use oxoffice_opc::relationship::rel_types;

use crate::open::is_external;
use crate::{Error, Lazy, Result, Workbook};

/// The part of a workbook's core properties when its package has none.
const DEFAULT_CORE_PART: &str = "/docProps/core.xml";

impl From<PropertiesError> for Error {
    fn from(error: PropertiesError) -> Self {
        match error {
            PropertiesError::Invalid { operation, message } => {
                Error::InvalidArgument(format!("{operation}: {message}"))
            }
            PropertiesError::MissingPart { part_name } => Error::MissingPart { part: part_name },
            error @ (PropertiesError::ExternalRelationship { .. }
            | PropertiesError::PartCollision { .. }) => Error::Refused(error.to_string()),
        }
    }
}

/// The properties of a package, each read the first time it is asked for and
/// kept as the edits made it.
#[derive(Clone, Debug, Default)]
pub(crate) struct PropertyParts {
    core: Lazy<Option<CoreProperties>>,
    app: Lazy<Option<AppProperties>>,
    custom: Lazy<Option<CustomProperties>>,
}

impl PropertyParts {
    /// Forgets the application properties read: a change of the sheet list
    /// wrote `app.xml` again, and the next read comes from the package.
    pub(crate) fn forget_application(&mut self) {
        self.app = Lazy::new();
    }
}

/// The core properties part the package names, when it names one.
fn core_part(package: &OpcPackage) -> std::result::Result<Option<String>, String> {
    let Some(relationship) = package.package_rels.get_by_type(rel_types::CORE_PROPERTIES) else {
        return Ok(None);
    };
    if is_external(relationship) {
        return Err("the core properties relationship names a target outside the package".into());
    }
    Ok(Some(OpcPackage::resolve_rel_target(
        "/",
        &relationship.target,
    )))
}

fn read_core(package: &OpcPackage) -> std::result::Result<Option<CoreProperties>, String> {
    let Some(name) = core_part(package)? else {
        return Ok(None);
    };
    let xml = package
        .get_part(&name)
        .ok_or_else(|| format!("package part is missing: {name}"))?;
    CoreProperties::from_xml(xml)
        .map(Some)
        .map_err(|error| format!("{name}: {error}"))
}

/// The part of an extended or custom properties relationship, read by `parse`.
fn read_part<T>(
    package: &OpcPackage,
    rel_type: &str,
    content_type: &str,
    parse: impl FnOnce(&[u8]) -> std::result::Result<T, String>,
) -> std::result::Result<Option<T>, String> {
    let Some(name) = property_part(package, rel_type, content_type).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let xml = package
        .get_part(&name)
        .ok_or_else(|| format!("package part is missing: {name}"))?;
    parse(xml)
        .map(Some)
        .map_err(|error| format!("{name}: {error}"))
}

impl Workbook {
    /// The core properties the workbook holds (`docProps/core.xml`), when
    /// it holds any.
    pub fn core_properties(&self) -> Option<&CoreProperties> {
        self.core_state().ok().flatten()
    }

    /// Changes the core properties, field by field: a field that differs from
    /// what the workbook holds is patched into its part, the others keep the
    /// bytes the file wrote. An empty value removes the property, and so does
    /// `None`. A character XML cannot hold is refused unless the file holds
    /// it already. A workbook without the part gets it.
    ///
    /// A save never changes `modified` or `lastModifiedBy`: they are the
    /// caller's to set.
    pub fn set_core_properties(&mut self, mut properties: CoreProperties) -> Result<()> {
        let held = self.core_state()?.cloned();
        prepare_core_properties(&mut properties, held.as_ref())?;
        if held.as_ref() == Some(&properties) {
            return Ok(());
        }
        let part = core_part(&self.package)
            .map_err(Error::Refused)?
            .unwrap_or_else(|| DEFAULT_CORE_PART.to_owned());
        write_core_properties(&mut self.package, &part, held.as_ref(), &properties)?;
        self.properties.core = OnceLock::from(Ok(Some(properties)));
        Ok(())
    }

    /// The application properties the workbook holds (`docProps/app.xml`):
    /// the producer, its version, the company and the manager, when it holds
    /// any. A save leaves them as they were.
    pub fn application_properties(&self) -> Option<&AppProperties> {
        self.app_state().ok().flatten()
    }

    /// Changes the application properties, field by field, as
    /// [`Workbook::set_core_properties`] does. An application version that is
    /// not `XX.YYYY` is refused. A workbook without the part gets it.
    pub fn set_application_properties(&mut self, properties: AppProperties) -> Result<()> {
        prepare_application_properties(&properties)?;
        let held = self.app_state()?.cloned();
        if held.as_ref() == Some(&properties) {
            return Ok(());
        }
        write_application_properties(&mut self.package, held.as_ref(), &properties)?;
        self.properties.app = OnceLock::from(Ok(Some(properties)));
        Ok(())
    }

    /// The custom properties the workbook holds (`docProps/custom.xml`), in
    /// the order the file has them.
    pub fn custom_properties(&self) -> &[CustomProperty] {
        self.custom_state()
            .ok()
            .flatten()
            .map_or(&[], |properties| properties.properties.as_slice())
    }

    /// The custom property named `name`, case-sensitive.
    pub fn custom_property(&self, name: &str) -> Option<&CustomProperty> {
        self.custom_properties()
            .iter()
            .find(|property| property.name.as_deref() == Some(name))
    }

    /// Sets a custom property by its name: one that exists keeps its place and
    /// its identity (`pid`, `fmtid`), a new one is appended with the `pid` of
    /// `property`, unique and at least 2. A workbook without the part gets
    /// `docProps/custom.xml`, with its relationship and content type.
    pub fn set_custom_property(&mut self, property: CustomProperty) -> Result<()> {
        self.refuse_strict_custom()?;
        let mut held = self.custom_state()?.cloned();
        if set_custom_property(&mut self.package, &mut held, property)? {
            self.properties.custom = OnceLock::from(Ok(held));
        }
        Ok(())
    }

    /// Removes the custom property named `name`, and gives what it held. The
    /// others keep their values and their order.
    pub fn remove_custom_property(&mut self, name: &str) -> Result<Option<CustomProperty>> {
        let mut held = self.custom_state()?.cloned();
        let removed = remove_custom_property(&mut self.package, &mut held, name)?;
        if removed.is_some() {
            self.properties.custom = OnceLock::from(Ok(held));
        }
        Ok(removed)
    }

    fn core_state(&self) -> Result<Option<&CoreProperties>> {
        self.properties
            .core
            .get_or_init(|| read_core(&self.package))
            .as_ref()
            .map(Option::as_ref)
            .map_err(|message| self.unreadable(message))
    }

    fn app_state(&self) -> Result<Option<&AppProperties>> {
        self.properties
            .app
            .get_or_init(|| {
                read_part(
                    &self.package,
                    rel_types::EXTENDED_PROPERTIES,
                    content_types::EXTENDED_PROPERTIES,
                    |xml| AppProperties::from_xml(xml).map_err(|error| error.to_string()),
                )
            })
            .as_ref()
            .map(Option::as_ref)
            .map_err(|message| self.unreadable(message))
    }

    fn custom_state(&self) -> Result<Option<&CustomProperties>> {
        self.properties
            .custom
            .get_or_init(|| {
                read_part(
                    &self.package,
                    rel_types::CUSTOM_PROPERTIES,
                    content_types::CUSTOM_PROPERTIES,
                    |xml| CustomProperties::from_xml(xml).map_err(|error| error.to_string()),
                )
            })
            .as_ref()
            .map(Option::as_ref)
            .map_err(|message| self.unreadable(message))
    }

    /// Refuses an edit of the custom properties of a Strict Open XML
    /// workbook: its part is in Strict namespaces the model does not read, and
    /// a Transitional part beside it would double what it holds.
    fn refuse_strict_custom(&self) -> Result<()> {
        if self.workbook.is_strict() {
            return Err(Error::Refused(
                "the custom properties of a Strict Open XML workbook are not edited: save the workbook as a Transitional one first".to_owned(),
            ));
        }
        Ok(())
    }

    /// The refusal of an edit to properties that do not read.
    fn unreadable(&self, message: &str) -> Error {
        Error::Refused(format!("the document properties do not read: {message}"))
    }
}
