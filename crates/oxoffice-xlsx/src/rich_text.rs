//! Rich text: the runs of a cell, read from its shared string or its inline
//! string, and written as a shared string with runs.

use std::collections::HashMap;

use oxoffice_xlsx_oxml::resolved_style::{Color, ColorSource, Font};
use oxoffice_xlsx_oxml::shared_strings::{CT_Rst, SharedStrings};
use oxoffice_xlsx_oxml::worksheet::CT_Cell;
use oxoffice_xlsx_oxml::{Element, Node, format_f64, qualified, xstring};

use crate::format::argb;
use crate::read::SheetReader;
use crate::write::{CellInput, checked_cell};
use crate::{Error, Result, Workbook, WorksheetMut};

/// The underlines a run takes (`single` is `<u/>`).
const UNDERLINES: [&str; 4] = ["single", "double", "singleAccounting", "doubleAccounting"];
/// The alignments of a run (`baseline` is none).
const VERTICAL_ALIGNS: [&str; 2] = ["superscript", "subscript"];

/// The schemes a run's font follows (`major` and `minor` the theme's fonts).
const SCHEMES: [&str; 3] = ["major", "minor", "none"];

/// A run of a rich text cell: its text and the font parts its `rPr` names.
/// A part the run leaves out is not set (`false`, `None`): the cell's own
/// font shows.
#[derive(Clone, Debug, PartialEq)]
pub struct RichRun {
    pub text: String,
    pub font: Font,
    /// The font family (`family`), 0 to 14: 2 for a sans serif font such as
    /// Calibri.
    pub family: Option<u32>,
    /// The character set (`charset`), 0 to 255: 1 for the default one.
    pub charset: Option<u32>,
    /// `major`, `minor` or `none` (`scheme`): the run follows the theme's
    /// heading or body font, whatever its name says.
    pub scheme: Option<String>,
}

impl RichRun {
    /// A run of `text` in the cell's font.
    pub fn new(text: impl Into<String>) -> Self {
        RichRun {
            text: text.into(),
            font: Font::default(),
            family: None,
            charset: None,
            scheme: None,
        }
    }

    /// The run with `font` for its font parts.
    #[must_use]
    pub fn with_font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }
}

/// The runs of an item, each with the font parts it names.
fn runs_of(item: &CT_Rst, table: &crate::style::StyleTable) -> Vec<RichRun> {
    item.0
        .elements_named("r")
        .map(|run| {
            // The escapes of each `t` are read on their own, as Excel does.
            let text: String = run
                .elements_named("t")
                .map(|part| xstring::decode(&part.text()).into_owned())
                .collect();
            let properties = run.child("rPr");
            let value = |name: &str| properties?.child(name)?.tag.get("val");
            RichRun {
                text,
                font: match properties {
                    Some(properties) => table.run_font(properties, &Font::default()),
                    None => Font::default(),
                },
                family: value("family").and_then(|family| family.trim().parse().ok()),
                charset: value("charset").and_then(|charset| charset.trim().parse().ok()),
                scheme: value("scheme"),
            }
        })
        .collect()
}

/// The item `index` of the shared strings when it has runs: a plain one is
/// never parsed.
fn rich_item(strings: &SharedStrings, index: usize) -> Option<CT_Rst> {
    match strings.items().get(index) {
        Some(item) if !item.rich => None,
        _ => strings.item(index)?.ok().filter(CT_Rst::is_rich),
    }
}

impl SheetReader<'_> {
    /// The runs of `cell`, a shared string or an inline string with runs;
    /// none for any other cell.
    pub(crate) fn runs(&self, cell: Option<&CT_Cell>) -> Result<Vec<RichRun>> {
        let Some(cell) = cell else {
            return Ok(Vec::new());
        };
        let workbook = self.sheet.workbook;
        match cell.tag.get("t").as_deref() {
            Some("inlineStr") => match cell.inline_string().filter(|item| item.is_rich()) {
                Some(item) => Ok(runs_of(item, workbook.style_table()?)),
                None => Ok(Vec::new()),
            },
            Some("s") => {
                let index = cell
                    .value()
                    .and_then(|stored| stored.trim().parse::<usize>().ok());
                let item = match (workbook.shared_strings()?, index) {
                    (Some(strings), Some(index)) => rich_item(strings, index),
                    _ => None,
                };
                match item {
                    Some(item) => Ok(runs_of(&item, workbook.style_table()?)),
                    None => Ok(Vec::new()),
                }
            }
            _ => Ok(Vec::new()),
        }
    }
}

/// Refuses a font Excel would not write.
fn check_font(run: &RichRun) -> Result<()> {
    let font = &run.font;
    let invalid = |message: String| Err(Error::InvalidArgument(message));
    if let Some(family) = run.family
        && family > 14
    {
        return invalid(format!("a font family is from 0 to 14, not {family}"));
    }
    if let Some(charset) = run.charset
        && charset > 255
    {
        return invalid(format!("a character set is from 0 to 255, not {charset}"));
    }
    if let Some(scheme) = &run.scheme
        && !SCHEMES.contains(&scheme.as_str())
    {
        return invalid(format!(
            "{scheme:?} is not a font scheme: write one of {}",
            SCHEMES.join(", ")
        ));
    }
    if let Some(size) = font.size
        && !(size.is_finite() && (1.0..=409.0).contains(&size))
    {
        return invalid(format!("a font size is from 1 to 409 points, not {size}"));
    }
    if let Some(name) = &font.name
        && (name.is_empty() || name.chars().count() > 31)
    {
        return invalid(format!("a font name has 1 to 31 characters, not {name:?}"));
    }
    if let Some(underline) = &font.underline
        && !UNDERLINES.contains(&underline.as_str())
    {
        return invalid(format!(
            "{underline:?} is not an underline: write one of {}",
            UNDERLINES.join(", ")
        ));
    }
    if let Some(align) = &font.vertical_align
        && !VERTICAL_ALIGNS.contains(&align.as_str())
    {
        return invalid(format!(
            "{align:?} is not a vertical alignment of a run: write superscript or subscript"
        ));
    }
    if let Some(color) = &font.color {
        match color.source {
            ColorSource::Rgb => {
                let hex = color.rgb.as_deref().unwrap_or_default();
                argb(hex, "font_color")?;
            }
            ColorSource::Theme(index) if index > 11 => {
                return invalid(format!("a theme colour is from 0 to 11, not {index}"));
            }
            ColorSource::Indexed(index) if index > 65 => {
                return invalid(format!("an indexed colour is from 0 to 65, not {index}"));
            }
            _ => {}
        }
        if !(-1.0..=1.0).contains(&color.tint) {
            return invalid(format!("a tint is from -1 to 1, not {}", color.tint));
        }
    }
    Ok(())
}

/// The runs a write gives a cell, checked, the runs without text dropped;
/// none when the text is empty (the content is cleared).
pub(crate) fn checked_runs(runs: Vec<RichRun>, max_length: usize) -> Result<Vec<RichRun>> {
    let mut length = 0;
    for run in &runs {
        check_font(run)?;
        length += run.text.encode_utf16().count();
    }
    if length > max_length {
        return Err(Error::InvalidArgument(format!(
            "a cell holds at most 32,767 characters, and these runs have {length}"
        )));
    }
    Ok(runs
        .into_iter()
        .filter(|run| !run.text.is_empty())
        .collect())
}

/// The text of `runs`, joined.
pub(crate) fn joined(runs: &[RichRun]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

/// The `rPr` of a font, its children in the order Excel writes them; none
/// for a font that sets nothing.
fn properties(prefix: &str, run: &RichRun) -> Option<Element> {
    let font = &run.font;
    let leaf = |name: &str, attributes: &[(&str, String)]| {
        let mut element = Element::new(&qualified(prefix, name));
        for (key, value) in attributes {
            element.tag.set(key, Some(value));
        }
        Node::Element(element)
    };
    let mut children = Vec::new();
    for (set, name) in [
        (font.bold, "b"),
        (font.italic, "i"),
        (font.strike, "strike"),
    ] {
        if set {
            children.push(leaf(name, &[]));
        }
    }
    match font.underline.as_deref() {
        None => {}
        Some("single") => children.push(leaf("u", &[])),
        Some(other) => children.push(leaf("u", &[("val", other.to_owned())])),
    }
    if let Some(align) = &font.vertical_align {
        children.push(leaf("vertAlign", &[("val", align.clone())]));
    }
    if let Some(size) = font.size {
        children.push(leaf("sz", &[("val", format_f64(size))]));
    }
    if let Some(color) = &font.color {
        children.push(leaf("color", &color_attributes(color)));
    }
    if let Some(name) = &font.name {
        children.push(leaf("rFont", &[("val", name.clone())]));
    }
    if let Some(family) = run.family {
        children.push(leaf("family", &[("val", family.to_string())]));
    }
    if let Some(charset) = run.charset {
        children.push(leaf("charset", &[("val", charset.to_string())]));
    }
    if let Some(scheme) = &run.scheme {
        children.push(leaf("scheme", &[("val", scheme.clone())]));
    }
    if children.is_empty() {
        return None;
    }
    let mut element = Element::new(&qualified(prefix, "rPr"));
    element.children = children;
    Some(element)
}

/// The attributes of a `color`: the colour as its source names it.
fn color_attributes(color: &Color) -> Vec<(&'static str, String)> {
    let tint = |attributes: &mut Vec<(&'static str, String)>| {
        if color.tint != 0.0 {
            attributes.push(("tint", format_f64(color.tint)));
        }
    };
    let mut attributes = Vec::new();
    match color.source {
        ColorSource::Rgb => {
            let hex = color.rgb.as_deref().unwrap_or_default();
            attributes.push(("rgb", argb(hex, "font_color").expect("a checked colour")));
        }
        ColorSource::Theme(index) => {
            attributes.push(("theme", index.to_string()));
            tint(&mut attributes);
        }
        ColorSource::Indexed(index) => {
            attributes.push(("indexed", index.to_string()));
            tint(&mut attributes);
        }
        ColorSource::Auto => attributes.push(("auto", "1".to_owned())),
    }
    attributes
}

/// The `si` item of `runs`, under `prefix`, with `phonetic` (`rPh` and
/// `phoneticPr`) after its runs.
fn item(prefix: &str, runs: &[RichRun], phonetic: &[Element]) -> CT_Rst {
    let mut item = Element::new(&qualified(prefix, "si"));
    for run in runs {
        let mut written = Element::new(&qualified(prefix, "r"));
        if let Some(properties) = properties(prefix, run) {
            written.children.push(Node::Element(properties));
        }
        written
            .children
            .push(Node::Element(CT_Rst::text_element(prefix, &run.text)));
        item.children.push(Node::Element(written));
    }
    item.children
        .extend(phonetic.iter().cloned().map(Node::Element));
    CT_Rst(item)
}

/// The phonetic runs and properties of `old`, when it reads `text`: they
/// index into the text, so they follow only the same one.
pub(crate) fn phonetics(old: &CT_Rst, text: &str) -> Vec<Element> {
    if old.plain_text() != text {
        return Vec::new();
    }
    old.0
        .elements()
        .filter(|child| child.tag.is("rPh") || child.tag.is("phoneticPr"))
        .cloned()
        .collect()
}

/// The rich items by what they say, the first of each.
pub(crate) type RichStrings = HashMap<Vec<u8>, usize>;

impl Workbook {
    /// The index of a shared string holding `runs`: an identical item the
    /// workbook has, else a new one. The shared strings part is created when
    /// the workbook has none.
    pub(crate) fn rich_string(&mut self, runs: &[RichRun], phonetic: &[Element]) -> Result<usize> {
        self.ensure_shared_strings()?;
        let Some(Ok(Some(strings))) = self.read.shared_strings.get_mut() else {
            unreachable!("the shared strings were just read");
        };
        let known = self.edit.rich_strings.get_or_insert_with(|| {
            let mut known = HashMap::new();
            for (index, read) in strings.items().iter().enumerate() {
                if read.rich
                    && let Some(Ok(rich)) = strings.item(index)
                {
                    known.entry(rich.0.to_xml()).or_insert(index);
                }
            }
            known
        });
        let new = item(strings.prefix(), runs, phonetic);
        let key = new.0.to_xml();
        if let Some(&index) = known.get(&key) {
            return Ok(index);
        }
        let index = strings.push_item(new);
        known.insert(key, index);
        Ok(index)
    }
}

impl WorksheetMut<'_> {
    /// Writes `runs` into `cell` (`B3`): rich text, each run its text in the
    /// font parts it names (a run of a bare [`RichRun::new`] shows in the
    /// cell's font). The cell keeps its style. The text goes to the shared
    /// strings as one item with runs, reusing an identical one; a run
    /// without text is dropped, and no text at all clears the cell, as an
    /// empty text does. The phonetic runs of the shared string the cell held
    /// stay when the text is the same. [`WorksheetMut::set_value`] over a
    /// rich cell writes plain text. Refused as `set_value` refuses a cell, and
    /// a font Excel would not write (a size outside 1 to 409, an underline or
    /// a colour it does not know).
    pub fn set_rich_text(&mut self, cell: &str, runs: Vec<RichRun>) -> Result<()> {
        let at = checked_cell(cell)?;
        self.write_inputs(vec![(at, CellInput::RichText(runs))])
    }
}
