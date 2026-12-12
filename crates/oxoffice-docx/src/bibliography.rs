//! Bibliography source identity, ordered XML and native citation formatting.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use oxoffice_core::xml_reader::NsReader;
use oxoffice_opc::OpcPackage;
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;

use crate::{Document, Error, Result};

mod apa_language;
mod citation;
mod citation_anchor;
mod citation_grammar;
mod identity;
mod locale;
mod names;
#[cfg(test)]
mod oracle_tests;
mod paragraph_properties;
mod render;
mod render_rtl;
mod source;
mod update;

use apa_language::apa_bibliography_language;
use citation::{
    BibliographySortKey, apa_citation_member, apa_plain_patent_punctuation, bibliography_sort_key,
    has_equivalent_creator, ieee_bibliography_table, native_citation_run_properties,
    single_citation_creator, source_citation_runs,
};
use citation_grammar::{
    NativeCitationRun, apa_case_run_grammar, apa_creator_run_grammar, apa_patent_run_grammar,
    chicago_run_grammar, iso_author_date_run_grammar, other_style_citation_run_grammar,
    sist_run_grammar,
};
use locale::{
    BibliographyFormattingLocale, SOURCE_LOCALE_ENCODINGS, formatting_locale, source_locale_number,
    validate_locale_number,
};
pub(crate) use paragraph_properties::{
    bibliography_end_paragraph_properties, bibliography_first_paragraph_properties,
    bibliography_paragraph_property_ranges,
};
use render::{
    apa_bibliography_date, apa_bibliography_edition, apa_bibliography_names,
    apa_bibliography_volume, apa_semantic_creator_paragraph, append_apa_semantic_labeled_roles,
    append_apa_semantic_retrieval, append_apa_semantic_run, append_apa_semantic_secondary,
    append_apa_semantic_source_list, append_apa_semantic_title, bibliography_display_run,
    bibliography_display_runs, bibliography_paragraph_properties, source_bibliography_paragraph,
};
use render_rtl::{
    apa_rtl_art_bibliography_paragraph, apa_rtl_authored_bibliography_paragraph,
    apa_rtl_chapter_conference_bibliography_paragraph, apa_rtl_film_bibliography_paragraph,
    apa_rtl_general_bibliography_paragraph, apa_rtl_interview_bibliography_paragraph,
    apa_rtl_legal_bibliography_paragraph, apa_rtl_performance_bibliography_paragraph,
    apa_rtl_periodical_bibliography_paragraph, apa_rtl_site_bibliography_paragraph,
    apa_rtl_sound_bibliography_paragraph,
};
pub(crate) use source::add_custom_xml_store_in_place;
#[cfg(debug_assertions)]
pub(crate) use source::stage_custom_xml_store;
use source::{
    append_to_source_node, apply_source_edits, authored_source_xml, bibliography_collection,
    create_collection, internal_target, publish_source_collection, replace_source_xml,
    unique_collection_identities, validate_source,
};
use update::first_source_property;
pub(crate) use update::{BibliographyUpdateState, NUMERIC_CITATION_SWITCH_LIMIT};

const BIB_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
const CUSTOM_XML_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
const CUSTOM_XML_PROPS_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
const CUSTOM_XML_PROPS_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";

/// The seventeen standard bibliography source classifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BibliographySourceKind {
    ArticleInAPeriodical,
    Book,
    BookSection,
    JournalArticle,
    ConferenceProceedings,
    Report,
    SoundRecording,
    Performance,
    Art,
    DocumentFromInternetSite,
    InternetSite,
    Film,
    Interview,
    Patent,
    ElectronicSource,
    Case,
    Misc,
}

impl BibliographySourceKind {
    fn xml_name(self) -> &'static str {
        match self {
            Self::ArticleInAPeriodical => "ArticleInAPeriodical",
            Self::Book => "Book",
            Self::BookSection => "BookSection",
            Self::JournalArticle => "JournalArticle",
            Self::ConferenceProceedings => "ConferenceProceedings",
            Self::Report => "Report",
            Self::SoundRecording => "SoundRecording",
            Self::Performance => "Performance",
            Self::Art => "Art",
            Self::DocumentFromInternetSite => "DocumentFromInternetSite",
            Self::InternetSite => "InternetSite",
            Self::Film => "Film",
            Self::Interview => "Interview",
            Self::Patent => "Patent",
            Self::ElectronicSource => "ElectronicSource",
            Self::Case => "Case",
            Self::Misc => "Misc",
        }
    }

    fn from_xml_name(name: &str) -> Option<Self> {
        match name {
            "ArticleInAPeriodical" => Some(Self::ArticleInAPeriodical),
            "Book" => Some(Self::Book),
            "BookSection" => Some(Self::BookSection),
            "JournalArticle" => Some(Self::JournalArticle),
            "ConferenceProceedings" => Some(Self::ConferenceProceedings),
            "Report" => Some(Self::Report),
            "SoundRecording" => Some(Self::SoundRecording),
            "Performance" => Some(Self::Performance),
            "Art" => Some(Self::Art),
            "DocumentFromInternetSite" => Some(Self::DocumentFromInternetSite),
            "InternetSite" => Some(Self::InternetSite),
            "Film" => Some(Self::Film),
            "Interview" => Some(Self::Interview),
            "Patent" => Some(Self::Patent),
            "ElectronicSource" => Some(Self::ElectronicSource),
            "Case" => Some(Self::Case),
            "Misc" => Some(Self::Misc),
            _ => None,
        }
    }
}

/// A standard contributor role in the ordered author list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BibliographyContributorRole {
    Artist,
    Author,
    BookAuthor,
    Compiler,
    Composer,
    Conductor,
    Counsel,
    Director,
    Editor,
    Interviewee,
    Interviewer,
    Inventor,
    Performer,
    ProducerName,
    Translator,
    Writer,
}

impl BibliographyContributorRole {
    fn xml_name(self) -> &'static str {
        match self {
            Self::Artist => "Artist",
            Self::Author => "Author",
            Self::BookAuthor => "BookAuthor",
            Self::Compiler => "Compiler",
            Self::Composer => "Composer",
            Self::Conductor => "Conductor",
            Self::Counsel => "Counsel",
            Self::Director => "Director",
            Self::Editor => "Editor",
            Self::Interviewee => "Interviewee",
            Self::Interviewer => "Interviewer",
            Self::Inventor => "Inventor",
            Self::Performer => "Performer",
            Self::ProducerName => "ProducerName",
            Self::Translator => "Translator",
            Self::Writer => "Writer",
        }
    }

    fn from_xml_name(name: &str) -> Option<Self> {
        match name {
            "Artist" => Some(Self::Artist),
            "Author" => Some(Self::Author),
            "BookAuthor" => Some(Self::BookAuthor),
            "Compiler" => Some(Self::Compiler),
            "Composer" => Some(Self::Composer),
            "Conductor" => Some(Self::Conductor),
            "Counsel" => Some(Self::Counsel),
            "Director" => Some(Self::Director),
            "Editor" => Some(Self::Editor),
            "Interviewee" => Some(Self::Interviewee),
            "Interviewer" => Some(Self::Interviewer),
            "Inventor" => Some(Self::Inventor),
            "Performer" => Some(Self::Performer),
            "ProducerName" => Some(Self::ProducerName),
            "Translator" => Some(Self::Translator),
            "Writer" => Some(Self::Writer),
            _ => None,
        }
    }
}

/// A standard textual source property, including repeated occurrences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BibliographySourceField {
    AbbreviatedCaseNumber,
    AlbumTitle,
    BookTitle,
    Broadcaster,
    BroadcastTitle,
    CaseNumber,
    ChapterNumber,
    City,
    Comments,
    ConferenceName,
    CountryRegion,
    Court,
    Day,
    DayAccessed,
    Department,
    Distributor,
    Edition,
    Institution,
    InternetSiteTitle,
    Issue,
    JournalName,
    Medium,
    Month,
    MonthAccessed,
    NumberVolumes,
    Pages,
    PatentNumber,
    PeriodicalTitle,
    ProductionCompany,
    PublicationTitle,
    Publisher,
    RecordingNumber,
    ReferenceOrder,
    Reporter,
    ShortTitle,
    StandardNumber,
    StateProvince,
    Station,
    Theater,
    ThesisType,
    Title,
    PatentType,
    Url,
    Version,
    Volume,
    Year,
    YearAccessed,
}

impl BibliographySourceField {
    fn xml_name(self) -> &'static str {
        match self {
            Self::AbbreviatedCaseNumber => "AbbreviatedCaseNumber",
            Self::AlbumTitle => "AlbumTitle",
            Self::BookTitle => "BookTitle",
            Self::Broadcaster => "Broadcaster",
            Self::BroadcastTitle => "BroadcastTitle",
            Self::CaseNumber => "CaseNumber",
            Self::ChapterNumber => "ChapterNumber",
            Self::City => "City",
            Self::Comments => "Comments",
            Self::ConferenceName => "ConferenceName",
            Self::CountryRegion => "CountryRegion",
            Self::Court => "Court",
            Self::Day => "Day",
            Self::DayAccessed => "DayAccessed",
            Self::Department => "Department",
            Self::Distributor => "Distributor",
            Self::Edition => "Edition",
            Self::Institution => "Institution",
            Self::InternetSiteTitle => "InternetSiteTitle",
            Self::Issue => "Issue",
            Self::JournalName => "JournalName",
            Self::Medium => "Medium",
            Self::Month => "Month",
            Self::MonthAccessed => "MonthAccessed",
            Self::NumberVolumes => "NumberVolumes",
            Self::Pages => "Pages",
            Self::PatentNumber => "PatentNumber",
            Self::PeriodicalTitle => "PeriodicalTitle",
            Self::ProductionCompany => "ProductionCompany",
            Self::PublicationTitle => "PublicationTitle",
            Self::Publisher => "Publisher",
            Self::RecordingNumber => "RecordingNumber",
            Self::ReferenceOrder => "RefOrder",
            Self::Reporter => "Reporter",
            Self::ShortTitle => "ShortTitle",
            Self::StandardNumber => "StandardNumber",
            Self::StateProvince => "StateProvince",
            Self::Station => "Station",
            Self::Theater => "Theater",
            Self::ThesisType => "ThesisType",
            Self::Title => "Title",
            Self::PatentType => "Type",
            Self::Url => "URL",
            Self::Version => "Version",
            Self::Volume => "Volume",
            Self::Year => "Year",
            Self::YearAccessed => "YearAccessed",
        }
    }

    fn from_xml_name(name: &str) -> Option<Self> {
        match name {
            "AbbreviatedCaseNumber" => Some(Self::AbbreviatedCaseNumber),
            "AlbumTitle" => Some(Self::AlbumTitle),
            "BookTitle" => Some(Self::BookTitle),
            "Broadcaster" => Some(Self::Broadcaster),
            "BroadcastTitle" => Some(Self::BroadcastTitle),
            "CaseNumber" => Some(Self::CaseNumber),
            "ChapterNumber" => Some(Self::ChapterNumber),
            "City" => Some(Self::City),
            "Comments" => Some(Self::Comments),
            "ConferenceName" => Some(Self::ConferenceName),
            "CountryRegion" => Some(Self::CountryRegion),
            "Court" => Some(Self::Court),
            "Day" => Some(Self::Day),
            "DayAccessed" => Some(Self::DayAccessed),
            "Department" => Some(Self::Department),
            "Distributor" => Some(Self::Distributor),
            "Edition" => Some(Self::Edition),
            "Institution" => Some(Self::Institution),
            "InternetSiteTitle" => Some(Self::InternetSiteTitle),
            "Issue" => Some(Self::Issue),
            "JournalName" => Some(Self::JournalName),
            "Medium" => Some(Self::Medium),
            "Month" => Some(Self::Month),
            "MonthAccessed" => Some(Self::MonthAccessed),
            "NumberVolumes" => Some(Self::NumberVolumes),
            "Pages" => Some(Self::Pages),
            "PatentNumber" => Some(Self::PatentNumber),
            "PeriodicalTitle" => Some(Self::PeriodicalTitle),
            "ProductionCompany" => Some(Self::ProductionCompany),
            "PublicationTitle" => Some(Self::PublicationTitle),
            "Publisher" => Some(Self::Publisher),
            "RecordingNumber" => Some(Self::RecordingNumber),
            "RefOrder" => Some(Self::ReferenceOrder),
            "Reporter" => Some(Self::Reporter),
            "ShortTitle" => Some(Self::ShortTitle),
            "StandardNumber" => Some(Self::StandardNumber),
            "StateProvince" => Some(Self::StateProvince),
            "Station" => Some(Self::Station),
            "Theater" => Some(Self::Theater),
            "ThesisType" => Some(Self::ThesisType),
            "Title" => Some(Self::Title),
            "Type" => Some(Self::PatentType),
            "URL" => Some(Self::Url),
            "Version" => Some(Self::Version),
            "Volume" => Some(Self::Volume),
            "Year" => Some(Self::Year),
            "YearAccessed" => Some(Self::YearAccessed),
            _ => None,
        }
    }
}

/// A pinned installed Word bibliography style edition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BibliographyStyle {
    ApaSixthEdition,
    Chicago,
    Gb7714,
    GostName,
    GostTitle,
    HarvardAnglia,
    Ieee,
    Iso690AuthorDate,
    Iso690Numeric,
    MlaSeventhEdition,
    Sist02,
    Turabian,
}

/// Ordered components of a person's bibliography name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographyPerson {
    pub first: Vec<String>,
    pub middle: Vec<String>,
    pub last: Vec<String>,
}

/// Personal or corporate authorship. Corporate is legal only for Author and Performer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BibliographyAuthor {
    People(Vec<BibliographyPerson>),
    Corporate(String),
}

/// One contributor occurrence in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographyContributor {
    pub role: BibliographyContributorRole,
    pub value: BibliographyAuthor,
}

/// One textual property occurrence in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographyProperty {
    pub field: BibliographySourceField,
    pub value: String,
}

/// Editable standard source data. Unmodelled imported XML remains package-owned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographySource {
    pub tag: String,
    pub guid: String,
    pub kind: BibliographySourceKind,
    /// Numeric source locale. Zero contributes no formatting override.
    /// Imported lexical spellings remain unchanged by inspection or a no-op replacement.
    pub locale: Option<u32>,
    pub contributors: Vec<BibliographyContributor>,
    pub properties: Vec<BibliographyProperty>,
}

/// Per-source citation switches, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitationSourceOptions {
    pub tag: String,
    pub pages: Option<String>,
    pub volume: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub suppress_author: bool,
    pub suppress_year: bool,
    pub suppress_title: bool,
}

/// Citation members and the field-wide formatting locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitationOptions {
    pub sources: Vec<CitationSourceOptions>,
    /// Field-wide formatting locale. Sources with an explicit nonzero locale override it.
    /// An omitted or zero locale needs caller-provided application context when no source overrides it.
    pub locale: Option<u32>,
}

/// Formatting style, formatting locale and independent source selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographyOptions {
    pub style: BibliographyStyle,
    pub locale: Option<u32>,
    pub locale_filter: Option<u32>,
    pub tags: Vec<String>,
}

/// Preserved collection metadata and its recognized style, when present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographyStyleInfo {
    pub style_key: Option<String>,
    pub style_path: Option<String>,
    /// Standard Sources style metadata has no formatting locale, so this is absent.
    /// Formatting locale selectors belong to individual field instructions.
    pub locale: Option<u32>,
    pub supported_style: Option<BibliographyStyle>,
}

/// Source identity and the editable supported projection, when unambiguous.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographySourceInfo {
    pub tag: String,
    pub guid: Option<String>,
    pub source_type: Option<String>,
    /// Editable data when identity and modeled members have an unambiguous projection.
    pub supported: Option<BibliographySource>,
    /// Inspection limitations, including unknown or ambiguous imported locale identities.
    /// Absence of a numeric locale alone does not distinguish omitted data from a projection limit.
    pub diagnostics: Vec<String>,
}

/// Explicit update results. Unsupported producers retain their complete caches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibliographyUpdateReport {
    pub updated_citations: usize,
    pub rebuilt_bibliographies: usize,
    pub diagnostics: Vec<String>,
}

// Exact ranges retain repeated members, unknown attributes and producer prefixes.
#[derive(Debug)]
struct SourceXmlNode {
    namespace: String,
    local: String,
    name: String,
    full: Range<usize>,
    content: Range<usize>,
    attributes: Vec<(String, String, String)>,
    children: Vec<usize>,
    text: String,
    opaque_scalar: bool,
    empty: bool,
}

#[derive(Debug)]
struct SourceXml {
    nodes: Vec<SourceXmlNode>,
}

fn bibliography_error(message: impl Into<String>) -> Error {
    Error::Other(format!("bibliography: {}", message.into()))
}

// A case the formatter does not render yet; the whole update is refused.
fn not_covered(case: impl std::fmt::Display) -> Error {
    bibliography_error(format!("{case} is not covered yet"))
}

// The formatter has no entry or citation for this source in this style and locale.
fn source_not_covered(
    style: BibliographyStyle,
    part: &str,
    source: &BibliographySource,
    locale: &BibliographyFormattingLocale,
) -> Error {
    bibliography_error(format!(
        "{} has no {part} yet for the {} source \"{}\" in locale {}",
        style.metadata().1,
        source.kind.xml_name(),
        source.tag,
        locale_label(locale)
    ))
}

fn locale_label(locale: &BibliographyFormattingLocale) -> String {
    match locale {
        BibliographyFormattingLocale::Numeric(number) => number.to_string(),
        BibliographyFormattingLocale::Lexical(value) => value.clone(),
    }
}

fn namespace_value(value: ResolveResult<'_>) -> Result<String> {
    match value {
        ResolveResult::Bound(value) => String::from_utf8(value.as_ref().to_vec())
            .map_err(|_| bibliography_error("namespace is not UTF-8")),
        ResolveResult::Unbound => Ok(String::new()),
        ResolveResult::Unknown(prefix) => Err(bibliography_error(format!(
            "unbound namespace prefix {}",
            String::from_utf8_lossy(&prefix)
        ))),
    }
}

struct BibliographyCollection {
    part: String,
    xml: Vec<u8>,
    parsed: SourceXml,
    sources: Vec<(usize, BibliographySourceInfo)>,
}

impl Document {
    /// Inspect the qualified source collection without changing producer XML.
    pub fn bibliography_sources(&self) -> Result<Vec<BibliographySourceInfo>> {
        Ok(bibliography_collection(&self.package, &self.doc_part_name)?
            .map(|collection| {
                collection
                    .sources
                    .into_iter()
                    .map(|(_, source)| source)
                    .collect()
            })
            .unwrap_or_default())
    }
}

impl Document {
    /// Append one validated source while retaining all existing producer records,
    /// and return its GUID. An empty `guid` is derived from the source (see
    /// `identity::derived_source_guid`), skipping values the collection holds.
    pub fn add_bibliography_source(&mut self, source: &BibliographySource) -> Result<String> {
        let derived = source.guid.is_empty();
        let mut source = source.clone();
        if derived {
            source.guid = identity::derived_source_guid(&source, 0);
        }
        validate_source(&source)?;
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_in_place(&[crate::EditUnit::Parts], |document| {
            let guid = add_source_to(document, source.clone(), derived, true)?;
            settle_source_collection(document)?;
            Ok(guid)
        });
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged(before, &result, |staged| {
            let mut candidate = staged.clone_for_staging();
            candidate.prepare_staged_package()?;
            let guid = add_source_to(&mut candidate, source.clone(), derived, false)?;
            publish_source_collection(staged, candidate)?;
            Ok(guid)
        });
        result
    }

    /// Replace modeled members of one source, preserving its GUID and raw metadata.
    pub fn replace_bibliography_source(&mut self, source: &BibliographySource) -> Result<()> {
        validate_source(source)?;
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_in_place(&[crate::EditUnit::Parts], |document| {
            if replace_source_in(document, source)? {
                settle_source_collection(document)?;
            }
            Ok(())
        });
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged(before, &result, |staged| {
            let mut candidate = staged.clone_for_staging();
            candidate.prepare_staged_package()?;
            if replace_source_in(&mut candidate, source)? {
                publish_source_collection(staged, candidate)?;
            }
            Ok(())
        });
        result
    }

    /// Remove an unreferenced source without deleting its collection or properties.
    pub fn remove_bibliography_source(&mut self, tag: &str) -> Result<()> {
        if tag.trim().is_empty() {
            return Err(bibliography_error("empty source tag"));
        }
        let mut candidate = self.clone_for_staging();
        candidate.prepare_staged_package()?;
        let collection = bibliography_collection(&candidate.package, &candidate.doc_part_name)?
            .ok_or_else(|| bibliography_error("source collection does not exist"))?;
        unique_collection_identities(&collection)?;
        let (index, _) = collection
            .sources
            .iter()
            .find(|(_, source)| source.tag == tag)
            .ok_or_else(|| bibliography_error("source tag does not exist"))?;
        for instruction in crate::field::bibliography_reference_instructions(&candidate)? {
            if !instruction.quotes_are_balanced() {
                return Err(bibliography_error("ambiguous citation reference"));
            }
            let mut tags = Vec::new();
            for argument in &instruction.arguments {
                let oxoffice_docx_oxml::text::FieldArgument::Text(value) = argument else {
                    return Err(bibliography_error("nested citation reference"));
                };
                tags.push(value.as_str());
            }
            for switch in instruction
                .switches
                .iter()
                .filter(|switch| switch.name == "m")
            {
                let Some(oxoffice_docx_oxml::text::FieldArgument::Text(value)) = &switch.argument
                else {
                    return Err(bibliography_error("ambiguous citation member"));
                };
                tags.push(value.as_str());
            }
            if tags.is_empty() {
                return Err(bibliography_error("citation has no source identity"));
            }
            if tags.contains(&tag) {
                return Err(bibliography_error("source is referenced by a citation"));
            }
        }
        candidate.package.set_part(
            &collection.part,
            apply_source_edits(
                &collection.xml,
                vec![(collection.parsed.nodes[*index].full.clone(), Vec::new())],
            )?,
        );
        publish_source_collection(self, candidate)
    }
}

impl BibliographyStyle {
    fn metadata(self) -> (&'static str, &'static str) {
        match self {
            Self::ApaSixthEdition => ("APASixthEditionOfficeOnline.xsl", "APA"),
            Self::Chicago => ("CHICAGO.XSL", "Chicago"),
            Self::Gb7714 => ("GB.XSL", "GB7714"),
            Self::GostName => ("GostName.XSL", "GOST - Name Sort"),
            Self::GostTitle => ("GostTitle.XSL", "GOST - Title Sort"),
            Self::HarvardAnglia => ("HarvardAnglia2008OfficeOnline.xsl", "Harvard - Anglia"),
            Self::Ieee => ("IEEE2006OfficeOnline.xsl", "IEEE"),
            Self::Iso690AuthorDate => ("ISO690.XSL", "ISO 690 - First Element and Date"),
            Self::Iso690Numeric => ("ISO690Nmerical.XSL", "ISO 690 - Numerical Reference"),
            Self::MlaSeventhEdition => ("MLASeventhEditionOfficeOnline.xsl", "MLA"),
            Self::Sist02 => ("SIST02.XSL", "SIST02"),
            Self::Turabian => ("TURABIAN.XSL", "Turabian"),
        }
    }

    fn from_metadata(path: Option<&str>, key: Option<&str>) -> Option<Self> {
        let styles = [
            Self::ApaSixthEdition,
            Self::Chicago,
            Self::Gb7714,
            Self::GostName,
            Self::GostTitle,
            Self::HarvardAnglia,
            Self::Ieee,
            Self::Iso690AuthorDate,
            Self::Iso690Numeric,
            Self::MlaSeventhEdition,
            Self::Sist02,
            Self::Turabian,
        ];
        styles.into_iter().find(|style| {
            let (filename, name) = style.metadata();
            path.is_none_or(|path| {
                path.trim_start_matches(['\\', '/'])
                    .eq_ignore_ascii_case(filename)
            }) && key.is_none_or(|key| key == name)
        })
    }
}

fn style_info(collection: &BibliographyCollection) -> Option<BibliographyStyleInfo> {
    let attributes = &collection.parsed.nodes[0].attributes;
    let get = |name| {
        attributes
            .iter()
            .find(|(namespace, local, _)| namespace.is_empty() && local == name)
            .map(|(_, _, value)| value.clone())
    };
    let style_path = get("SelectedStyle");
    let style_key = get("StyleName");
    if style_path.is_none() && style_key.is_none() {
        return None;
    }
    let supported_style =
        BibliographyStyle::from_metadata(style_path.as_deref(), style_key.as_deref());
    Some(BibliographyStyleInfo {
        style_key,
        style_path,
        locale: None,
        supported_style,
    })
}

fn attach_style_metadata(candidate: &mut Document, style: BibliographyStyle) -> Result<()> {
    attach_style_metadata_inner(candidate, style, false)
}

fn attach_style_metadata_inner(
    candidate: &mut Document,
    style: BibliographyStyle,
    in_place: bool,
) -> Result<()> {
    if bibliography_collection(&candidate.package, &candidate.doc_part_name)?.is_none() {
        if in_place {
            add_custom_xml_store_in_place(
                candidate,
                format!("<b:Sources xmlns:b=\"{BIB_NS}\"></b:Sources>").as_bytes(),
                &[],
            )?;
        } else {
            create_collection(candidate)?;
        }
    }
    let collection = bibliography_collection(&candidate.package, &candidate.doc_part_name)?
        .ok_or_else(|| bibliography_error("source collection creation failed"))?;
    unique_collection_identities(&collection)?;
    let root = &collection.parsed.nodes[0];
    let start_end = if root.empty {
        root.full.end
    } else {
        root.content.start
    };
    let start = &collection.xml[root.full.start..start_end];
    let (filename, key) = style.metadata();
    let path = format!("\\{filename}");
    let mut edits = Vec::new();
    let mut appended = String::new();
    for (name, value) in [("SelectedStyle", path.as_str()), ("StyleName", key)] {
        if let Some((_, _, previous)) = root
            .attributes
            .iter()
            .find(|(namespace, local, _)| namespace.is_empty() && local == name)
        {
            if previous == value {
                continue;
            }
            let (begin, end) = crate::field::attribute_value_span(start, name.as_bytes())
                .ok_or_else(|| bibliography_error("style attribute source range disappeared"))?;
            edits.push((
                root.full.start + begin..root.full.start + end,
                quick_xml::escape::escape(value).as_bytes().to_vec(),
            ));
        } else {
            appended.push_str(&format!(" {name}=\"{}\"", quick_xml::escape::escape(value)));
        }
    }
    if !appended.is_empty() {
        let insertion = root.full.start
            + oxoffice_core::xml_element::start_tag(&collection.xml[root.full.start..])?
                .attributes_end;
        edits.push((insertion..insertion, appended.into_bytes()));
    }
    if !edits.is_empty() {
        candidate.package.set_part(
            &collection.part,
            apply_source_edits(&collection.xml, edits)?,
        );
    }
    Ok(())
}

fn option_switch(name: &str, value: Option<String>) -> oxoffice_docx_oxml::text::FieldSwitch {
    oxoffice_docx_oxml::text::FieldSwitch {
        name: name.to_owned(),
        argument: value.map(oxoffice_docx_oxml::text::FieldArgument::Text),
    }
}

fn bibliography_option_switches(
    options: &BibliographyOptions,
) -> Result<Vec<oxoffice_docx_oxml::text::FieldSwitch>> {
    for locale in [options.locale, options.locale_filter]
        .into_iter()
        .flatten()
    {
        validate_locale_number(locale)?;
    }
    let mut switches = Vec::new();
    if let Some(locale) = options.locale {
        switches.push(option_switch("l", Some(locale.to_string())));
    }
    if let Some(locale) = options.locale_filter {
        switches.push(option_switch("f", Some(locale.to_string())));
    }
    for tag in &options.tags {
        if tag.trim().is_empty() {
            return Err(bibliography_error("empty selected source tag"));
        }
        switches.push(option_switch("m", Some(tag.clone())));
    }
    oxoffice_docx_oxml::text::FieldInstruction::new("BIBLIOGRAPHY", Vec::new(), switches.clone())?;
    Ok(switches)
}

/// The CITATION instruction of `options`: the first source as the argument,
/// the others as `\m` switches, each followed by its own switches.
fn citation_instruction(
    options: &CitationOptions,
) -> Result<oxoffice_docx_oxml::text::FieldInstruction> {
    if let Some(locale) = options.locale {
        validate_locale_number(locale)?;
    }
    let Some(first) = options.sources.first() else {
        return Err(bibliography_error("citation requires at least one source"));
    };
    let mut switches = Vec::new();
    if let Some(locale) = options.locale {
        switches.push(option_switch("l", Some(locale.to_string())));
    }
    for (index, source) in options.sources.iter().enumerate() {
        if source.tag.trim().is_empty() {
            return Err(bibliography_error("empty citation source tag"));
        }
        if index != 0 {
            switches.push(option_switch("m", Some(source.tag.clone())));
        }
        for (name, value) in [
            ("p", &source.pages),
            ("v", &source.volume),
            ("f", &source.prefix),
            ("s", &source.suffix),
        ] {
            if let Some(value) = value {
                switches.push(option_switch(name, Some(value.clone())));
            }
        }
        for (name, enabled) in [
            ("n", source.suppress_author),
            ("y", source.suppress_year),
            ("t", source.suppress_title),
        ] {
            if enabled {
                switches.push(option_switch(name, None));
            }
        }
    }
    oxoffice_docx_oxml::text::FieldInstruction::new(
        "CITATION",
        vec![oxoffice_docx_oxml::text::FieldArgument::Text(
            first.tag.clone(),
        )],
        switches,
    )
    .map_err(Into::into)
}

impl Document {
    /// Inspect saved standard style metadata without inventing a root locale.
    pub fn bibliography_style(&self) -> Result<Option<BibliographyStyleInfo>> {
        Ok(bibliography_collection(&self.package, &self.doc_part_name)?
            .as_ref()
            .and_then(style_info))
    }

    /// Atomically set document style and existing bibliography selectors.
    /// Citation instructions and every stored result cache retain their bytes.
    pub fn set_bibliography_options(&mut self, options: &BibliographyOptions) -> Result<()> {
        let switches = bibliography_option_switches(options)?;
        let mut candidate = self.clone_for_staging();
        candidate.prepare_staged_package()?;
        let before = candidate.package.clone();
        attach_style_metadata(&mut candidate, options.style)?;
        crate::field::patch_bibliography_instruction_options(&mut candidate, &switches)?;
        if candidate.package.parts == before.parts
            && candidate.package.part_rels.len() == before.part_rels.len()
            && candidate
                .package
                .part_rels
                .iter()
                .all(|(part, relationships)| {
                    before
                        .part_rels
                        .get(part)
                        .is_some_and(|previous| previous.items == relationships.items)
                })
            && candidate.package.content_types == before.content_types
        {
            return Ok(());
        }
        publish_source_collection(self, candidate)
    }

    /// Insert a complex citation at one checked paragraph run boundary.
    pub fn insert_citation(
        &mut self,
        position: &crate::StoryRunPosition,
        options: &CitationOptions,
    ) -> Result<()> {
        // A citation brings its source with it, which a session does not
        // record yet, now that the field alone could be written as tracked.
        self.refuse_under_tracked_changes("Document.insert_citation")?;
        self.insert_field(position, Self::citation_field(options)?)
    }

    /// The complex citation field [`Self::insert_citation`] inserts.
    fn citation_field(options: &CitationOptions) -> Result<oxoffice_docx_oxml::text::Field> {
        Ok(oxoffice_docx_oxml::text::Field::from_instruction(
            citation_instruction(options)?,
            oxoffice_docx_oxml::text::FieldForm::Complex,
            Vec::new(),
        )?)
    }

    /// Insert one bibliography owner with its own selectors and document style.
    /// Existing bibliography instructions and caches remain unchanged.
    pub fn insert_bibliography(
        &mut self,
        position: &crate::ContentLocation,
        options: &BibliographyOptions,
    ) -> Result<()> {
        let switches = bibliography_option_switches(options)?;
        let instruction =
            oxoffice_docx_oxml::text::FieldInstruction::new("BIBLIOGRAPHY", Vec::new(), switches)?;
        let mut candidate = self.clone_for_staging();
        candidate.prepare_staged_package()?;
        attach_style_metadata(&mut candidate, options.style)?;
        let mut paragraph = oxoffice_docx_oxml::text::CT_P::new();
        let mut run = oxoffice_docx_oxml::text::CT_R::new("");
        run.content = vec![oxoffice_docx_oxml::text::RunContent::Field(Box::new(
            oxoffice_docx_oxml::text::Field::from_instruction(
                instruction,
                oxoffice_docx_oxml::text::FieldForm::Complex,
                Vec::new(),
            )?,
        ))];
        paragraph.runs.push(run);
        candidate.insert_content(position, crate::ContentFragment::paragraph(paragraph)?)?;
        candidate.prepare_staged_package()?;
        publish_source_collection(self, candidate)
    }

    /// Insert a bibliography paragraph before direct body block `dest_slot`
    /// (or at the end when `dest_slot == content.len()`) in place under
    /// `BodyBlocks` + `Parts`. Returns `Ok(None)` without changing anything
    /// when the staged route is required.
    #[doc(hidden)]
    pub fn insert_bibliography_in_body(
        &mut self,
        dest_slot: usize,
        options: &BibliographyOptions,
    ) -> Result<Option<()>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.insert_bibliography_in_body_unchecked(dest_slot, options);
        #[cfg(debug_assertions)]
        if !matches!(result, Ok(None)) {
            let dest_loc = before.direct_body_dest_location(dest_slot);
            let oracle_result = match &result {
                Ok(_) => Ok(()),
                Err(error) => Err(Error::Other(error.to_string())),
            };
            self.assert_in_place_matches_staged_declarations_aside(
                before,
                &oracle_result,
                |staged| staged.insert_bibliography(&dest_loc, options),
            );
        }
        result
    }

    fn insert_bibliography_in_body_unchecked(
        &mut self,
        dest_slot: usize,
        options: &BibliographyOptions,
    ) -> Result<Option<()>> {
        let switches = bibliography_option_switches(options)?;
        let instruction =
            oxoffice_docx_oxml::text::FieldInstruction::new("BIBLIOGRAPHY", Vec::new(), switches)?;
        let mut paragraph = oxoffice_docx_oxml::text::CT_P::new();
        let mut run = oxoffice_docx_oxml::text::CT_R::new("");
        run.content = vec![oxoffice_docx_oxml::text::RunContent::Field(Box::new(
            oxoffice_docx_oxml::text::Field::from_instruction(
                instruction,
                oxoffice_docx_oxml::text::FieldForm::Complex,
                Vec::new(),
            )?,
        ))];
        paragraph.runs.push(run);

        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let len = self.document.body.content.len();
        if dest_slot > len {
            return Ok(None);
        }
        if dest_slot < len
            && !matches!(
                self.document.body.content[dest_slot],
                oxoffice_docx_oxml::document::BodyContent::Paragraph(_)
                    | oxoffice_docx_oxml::document::BodyContent::Table(_)
                    | oxoffice_docx_oxml::document::BodyContent::ContentControl(_)
            )
        {
            return Ok(None);
        }

        let insert_slot = if dest_slot == len {
            len
        } else {
            self.block_insertion_index(dest_slot)
        };
        let savable_before = self.body_known_savable();

        let block = oxoffice_docx_oxml::document::BodyContent::Paragraph(Box::new(paragraph));
        if self.block_holds_custom_nested_namespace_owner(&block)? {
            return Ok(None);
        }
        self.edit_in_place(
            &[
                crate::EditUnit::BodyBlocks {
                    slot: insert_slot,
                    count: 0,
                },
                crate::EditUnit::Parts,
            ],
            |document| {
                attach_style_metadata_inner(document, options.style, true)?;
                settle_source_collection(document)?;
                document.document.body.content.insert(insert_slot, block);
                document.record_body_unit_after(0, 1);
                Ok(())
            },
        )?;
        self.keep_body_savable_after_splice(insert_slot, 1, savable_before, true);
        Ok(Some(()))
    }
}

#[cfg(debug_assertions)]
impl Document {
    /// Debug proof that a citation inserted in place, whose outcome was
    /// `result` (the error's text on a refusal), made what
    /// [`Self::insert_citation`] at `position` makes on `before`, a copy taken
    /// before the edit: the same parts, read without their namespace
    /// declarations (the staged route declares the part's namespaces again on
    /// the paragraph it splices), or the same error and unchanged bytes.
    #[doc(hidden)]
    pub fn assert_citation_matches_staged(
        &self,
        mut before: Self,
        position: &crate::StoryRunPosition,
        options: &CitationOptions,
        result: std::result::Result<(), String>,
    ) {
        let unchanged = before.to_bytes().map_err(|error| error.to_string());
        let staged = before.insert_citation(position, options);
        match (result, staged) {
            (Ok(()), Ok(())) => assert_eq!(
                self.parts_without_namespace_declarations(),
                before.parts_without_namespace_declarations(),
                "an in-place citation saves other parts than the staged one"
            ),
            (Err(direct), Err(staged)) => {
                assert!(
                    direct.contains(&staged.to_string()),
                    "an in-place citation refused with {direct}, the staged one with {staged}"
                );
                assert_eq!(
                    self.clone_for_staging()
                        .to_bytes()
                        .map_err(|error| error.to_string()),
                    unchanged,
                    "a refused in-place citation changed the document"
                );
            }
            (Ok(()), Err(staged)) => panic!("an in-place citation hid the staged error {staged}"),
            (Err(direct), Ok(())) => panic!("an in-place citation refused with {direct}"),
        }
    }

    /// The parts a save writes, their namespace declarations set aside as
    /// [`Document::assert_in_place_matches_staged_declarations_aside`] does.
    fn parts_without_namespace_declarations(&self) -> Vec<(String, Vec<u8>)> {
        let package = self
            .clone_for_staging()
            .staged_output_package()
            .expect("the document saves");
        let entries = package.zip_entries().expect("the package serializes");
        entries
            .into_iter()
            .map(|(name, data)| (name, crate::document::without_namespace_declarations(&data)))
            .collect()
    }
}

impl crate::Paragraph<'_> {
    /// Insert a complex citation at accepted run boundary `run_index` of this
    /// paragraph: the field [`Document::insert_citation`] inserts at a
    /// [`crate::StoryRunPosition`] naming this paragraph, with the same
    /// errors. The citation writes this paragraph alone. On error the
    /// paragraph is unchanged.
    #[doc(hidden)]
    pub fn insert_citation(&mut self, run_index: usize, options: &CitationOptions) -> Result<()> {
        self.insert_field_at(run_index, Document::citation_field(options)?)
    }
}

// Shared source-driven APA vocabulary. These fields are consumed by authored
// entries and by the existing secondary-contributor/retrieval callers.
#[derive(Clone, Copy)]
struct ApaBibliographyLanguage {
    initial_mark: char,
    rtl_cs_font: Option<&'static str>,
    day_first: bool,
    publication_month_first: bool,
    calendar_day_year: &'static str,
    author_pair: bool,
    missing_year: Option<&'static str>,
    contributor_separator: &'static str,
    conjunction: &'static str,
    date_prefix: &'static str,
    retrieval_date_after: bool,
    retrieval_after_prefix: &'static str,
    day_month: &'static str,
    retrieval_date_separator: &'static str,
    in_before_separator: &'static str,
    on_before_separator: &'static str,
    recorded_before_separator: &'static str,
    month_day: &'static str,

    month_year: &'static str,
    year_month: &'static str,
    date_suffix: &'static str,
    calendar_year_first: bool,
    year_day_first: bool,
    volume_before: bool,
    volume_separator: &'static str,
    volume_suffix: &'static str,
    volume: &'static str,
    pages: &'static str,
    language: Option<&'static str>,
    language_east_asia: Option<&'static str>,
    joined_names: bool,
    semantic_rtl: bool,
    numeric_cs_font: Option<&'static str>,
    literal_font: Option<&'static str>,
    literal_script: Option<(char, char)>,
    no_italic: bool,
    full_names: bool,
    rtl_labels: bool,
    location_separator: &'static str,
    language_bidi: Option<&'static str>,
    patent: &'static str,
    patent_suffix: &'static str,
    compiler: &'static str,
    interviewer: &'static str,
    in_label: &'static str,
    in_after: bool,
    in_separator: &'static str,
    producer: &'static str,
    writer: &'static str,
    director: &'static str,
    performer: &'static str,
    site_editor: &'static str,
    motion_picture: &'static str,
    recorded_by: &'static str,
    recorded_after: bool,
    recorded_separator: &'static str,
    recorded_prefix: &'static str,
    on_label: &'static str,
    on_after: bool,
    on_separator: &'static str,
    quote_album: bool,
    curly_titles: bool,
    editor: &'static str,
    editors: &'static str,
    translator: &'static str,
    translators: &'static str,
    edition: &'static str,
    edition_separator: &'static str,
    edition_before: bool,
    edition_suffix: &'static str,
    retrieved: &'static str,
    retrieved_without_date: Option<&'static str>,
    from_without_date: &'static str,
    from_with_date: &'static str,
    retrieval_suffix: &'static str,
}

fn ensure_bibliography_style(document: &mut Document) -> Result<()> {
    let style_relationship =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
    let style_content_type =
        "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
    let edges = document
        .package
        .get_part_rels(&document.doc_part_name)
        .into_iter()
        .flat_map(|relationships| &relationships.items)
        .filter(|edge| edge.rel_type == style_relationship)
        .collect::<Vec<_>>();
    if edges.len() > 1 {
        return Err(bibliography_error("ambiguous bibliography style part"));
    }
    let existing = edges
        .first()
        .map(|edge| internal_target(&document.package, &document.doc_part_name, edge))
        .transpose()?;
    let part = document.reserve_document_part_bundle(
        existing.as_deref(),
        "/word/styles.xml",
        style_relationship,
        style_content_type,
    )?;
    let mut xml = document.package.get_part(&part).map(<[u8]>::to_vec)
        .unwrap_or_else(|| b"<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"></w:styles>".to_vec());
    let parsed = SourceXml::parse(&xml)?;
    let root = &parsed.nodes[0];
    if root.namespace != "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        || root.local != "styles"
    {
        return Err(bibliography_error(
            "bibliography styles root has wrong namespace",
        ));
    }
    let existing_definitions = root
        .children
        .iter()
        .filter(|&&index| {
            let node = &parsed.nodes[index];
            node.namespace == root.namespace
                && node.local == "style"
                && node.attributes.iter().any(|(namespace, local, value)| {
                    namespace == &root.namespace && local == "styleId" && value == "Bibliography"
                })
        })
        .count();
    if existing_definitions > 1 {
        return Err(bibliography_error("ambiguous Bibliography style identity"));
    }
    if existing_definitions == 1 {
        return Ok(());
    }
    if document.styles.get_by_id("Bibliography").is_some() {
        return Err(bibliography_error(
            "unsupported namespace binding in projected Bibliography style",
        ));
    }
    let style = b"<w:style xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" w:type=\"paragraph\" w:styleId=\"Bibliography\"><w:name w:val=\"Bibliography\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"37\"/><w:unhideWhenUsed/></w:style>";
    if root.empty {
        let (replacement, _) =
            oxoffice_core::xml_element::replace_content(&xml[root.full.clone()], style)?;
        xml.splice(root.full.clone(), replacement);
    } else {
        xml.splice(root.content.end..root.content.end, style.iter().copied());
    }
    SourceXml::parse(&xml)?;
    document.package.set_part(&part, xml);
    Ok(())
}

impl Document {
    /// Atomically update citation and bibliography caches from saved source and field context.
    /// Imported source XML, including LCID spelling and RefOrder occurrences, retains its bytes.
    /// A field with no effective locale requires [`Self::update_bibliography_with_default_locale`].
    pub fn update_bibliography(&mut self) -> Result<BibliographyUpdateReport> {
        self.update_bibliography_transaction(None)
    }

    /// Atomically update caches with the caller's actual application default locale.
    /// This context applies only when source and field selectors do not specify a nonzero locale.
    /// It does not persist a document default or rewrite source metadata.
    pub fn update_bibliography_with_default_locale(
        &mut self,
        locale: u32,
    ) -> Result<BibliographyUpdateReport> {
        self.update_bibliography_transaction(Some(locale))
    }

    fn update_bibliography_transaction(
        &mut self,
        locale: Option<u32>,
    ) -> Result<BibliographyUpdateReport> {
        let mut candidate = self.clone_for_staging();
        candidate.prepare_staged_package()?;
        let state = BibliographyUpdateState::new(&candidate, locale)?;
        let report = crate::field::update_bibliography_caches(&mut candidate, &state)?;
        if report.updated_citations == 0 && report.rebuilt_bibliographies == 0 {
            return Ok(report);
        }
        if report.rebuilt_bibliographies > 0 {
            ensure_bibliography_style(&mut candidate)?;
        }
        publish_source_collection(self, candidate)?;
        Ok(report)
    }
}

/// Append `source` to the document's source collection, made when it has
/// none (by the journaled store helper when `in_place`), and answer its
/// GUID: [`Document::add_bibliography_source`] on `document`, left
/// half-done on an error.
fn add_source_to(
    document: &mut Document,
    mut source: BibliographySource,
    derived: bool,
    in_place: bool,
) -> Result<String> {
    if bibliography_collection(&document.package, &document.doc_part_name)?.is_none() {
        if in_place {
            add_custom_xml_store_in_place(
                document,
                format!("<b:Sources xmlns:b=\"{BIB_NS}\"></b:Sources>").as_bytes(),
                &[],
            )?;
        } else {
            create_collection(document)?;
        }
    }
    let collection = bibliography_collection(&document.package, &document.doc_part_name)?
        .ok_or_else(|| bibliography_error("source collection creation failed"))?;
    unique_collection_identities(&collection)?;
    let guid_taken = |guid: &str| {
        collection.sources.iter().any(|(_, existing)| {
            existing.guid.as_ref().is_some_and(|existing| {
                crate::content_control::normalize_store_item_id(existing)
                    == crate::content_control::normalize_store_item_id(guid)
            })
        })
    };
    let mut attempt = 0;
    while derived && guid_taken(&source.guid) {
        attempt += 1;
        source.guid = identity::derived_source_guid(&source, attempt);
    }
    if guid_taken(&source.guid)
        || collection
            .sources
            .iter()
            .any(|(_, existing)| existing.tag == source.tag)
    {
        return Err(bibliography_error("source identity already exists"));
    }
    let edit = append_to_source_node(
        &collection.xml,
        &collection.parsed.nodes[0],
        authored_source_xml(&source).as_bytes(),
    )?;
    document.package.set_part(
        &collection.part,
        apply_source_edits(&collection.xml, vec![edit])?,
    );
    Ok(source.guid)
}

/// Replace the modeled members of `source` in the collection, and answer
/// whether its part changed: [`Document::replace_bibliography_source`] on
/// `document`, left half-done on an error.
fn replace_source_in(document: &mut Document, source: &BibliographySource) -> Result<bool> {
    let collection = bibliography_collection(&document.package, &document.doc_part_name)?
        .ok_or_else(|| bibliography_error("source collection does not exist"))?;
    unique_collection_identities(&collection)?;
    let (index, existing) = collection
        .sources
        .iter()
        .find(|(_, existing)| existing.tag == source.tag)
        .ok_or_else(|| bibliography_error("source tag does not exist"))?;
    // GUIDs compare as `add_bibliography_source` compares them; the saved
    // spelling is kept.
    let Some(guid) = existing.guid.as_ref().filter(|guid| {
        crate::content_control::normalize_store_item_id(guid)
            == crate::content_control::normalize_store_item_id(&source.guid)
    }) else {
        return Err(bibliography_error("source GUID cannot change"));
    };
    let source = &BibliographySource {
        guid: guid.clone(),
        ..source.clone()
    };
    let xml = replace_source_xml(&collection, *index, source)?;
    if xml == collection.xml {
        return Ok(false);
    }
    document.package.set_part(&collection.part, xml);
    Ok(true)
}

/// The checks the staged publication of a source collection makes, on the
/// live document: the collection reads back with unique identities.
fn settle_source_collection(document: &mut Document) -> Result<()> {
    let collection = bibliography_collection(&document.package, &document.doc_part_name)?
        .ok_or_else(|| bibliography_error("staged collection disappeared"))?;
    unique_collection_identities(&collection)?;
    document.invalidate_layout();
    Ok(())
}
