//! The plain data the layout reads, built from a worksheet: its column and
//! row records, its page setup, and the cells of the printed ranges.

use std::sync::Arc;

use oxoffice_numfmt::Locale;

use oxoffice_xlsx_layout::{
    CellInput, ColumnRecord, DrawingContent, DrawingInput, HyperlinkInput, LinkTarget, NoteInput,
    RowRecord, SheetFormat, SheetInput, SheetKind, TextRun, ValueKind,
};
use oxoffice_xlsx_oxml::drawing::{ObjectKind, parse_drawing};
use oxoffice_xlsx_oxml::page_setup::CellComments;
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;
use oxoffice_xlsx_oxml::vml;
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element};

use crate::cell::Value;
use crate::comments::CommentKind;
use crate::comments_write::VML_REL;
use crate::read::{MAX_BULK_CELLS, columns, related_parts};
use crate::{Error, Result, Worksheet};

/// Rows read at a time: a sheet of a million rows is never held whole.
const CHUNK: u32 = 10_000;

impl Worksheet<'_> {
    /// A child of the sheet's root as it now stands (an edit's, else the
    /// file's).
    pub(super) fn render_child(&self, name: &str) -> Result<Option<Element>> {
        let (xml, index) = self.index()?;
        let malformed = |error: oxoffice_xlsx_oxml::OxmlError| Error::MalformedPart {
            part: self.entry().part.clone(),
            message: error.to_string(),
        };
        match self.entry().edits.children.get(name) {
            Some(Some(staged)) => Element::parse(staged).map(Some).map_err(malformed),
            Some(None) => Ok(None),
            None => index
                .child(name)
                .map(|child| Element::parse(&xml[child.range.clone()]).map_err(malformed))
                .transpose(),
        }
    }

    /// The pictures, charts and shapes the sheet's drawing anchors, with what
    /// each names read from its parts. A drawing that does not read is left
    /// out, with the reason in a diagnostic of the first object.
    pub(crate) fn render_drawings(
        &self,
        chartsheet: bool,
        locale: Locale,
    ) -> Result<Vec<DrawingInput>> {
        let package = &self.workbook.package;
        let part = &self.entry().part;
        let drawing_rid = if chartsheet {
            package
                .get_part(part)
                .and_then(|xml| Element::parse(xml).ok())
                .and_then(|root| {
                    root.child("drawing")
                        .and_then(|drawing| drawing.tag.get_prefixed("id"))
                })
        } else {
            self.render_child("drawing")?
                .and_then(|drawing| drawing.tag.get_prefixed("id"))
        };
        let Some(drawing_rid) = drawing_rid else {
            return Ok(Vec::new());
        };
        let Some(relationship) = package
            .get_part_rels(part)
            .and_then(|rels| rels.get_by_id(&drawing_rid))
            .filter(|relationship| relationship.target_mode.as_deref() != Some("External"))
        else {
            return Ok(Vec::new());
        };
        let drawing_part = oxoffice_opc::OpcPackage::resolve_rel_target(part, &relationship.target);
        let Some(xml) = package.get_part(&drawing_part) else {
            return Ok(Vec::new());
        };
        let anchors = parse_drawing(xml).map_err(|error| Error::MalformedPart {
            part: drawing_part.clone(),
            message: error.to_string(),
        })?;
        let rels = package.get_part_rels(&drawing_part);
        let target_of = |id: &str| -> std::result::Result<String, String> {
            let relationship = rels
                .and_then(|rels| rels.get_by_id(id))
                .ok_or_else(|| format!("relationship {id} is not in the drawing"))?;
            if relationship.target_mode.as_deref() == Some("External") {
                return Err("it is linked, not embedded".to_owned());
            }
            Ok(oxoffice_opc::OpcPackage::resolve_rel_target(
                &drawing_part,
                &relationship.target,
            ))
        };
        Ok(anchors
            .into_iter()
            .map(|anchor| {
                let content = match &anchor.kind {
                    ObjectKind::Picture { embed } => target_of(embed)
                        .and_then(|target| {
                            let data = package
                                .get_part_shared(&target)
                                .ok_or_else(|| format!("{target} is not in the package"))?;
                            let format = oxoffice_media::resolve(data, &target);
                            Ok(DrawingContent::Picture {
                                data: Arc::clone(data),
                                content_type: format.content_type().to_owned(),
                            })
                        })
                        .unwrap_or_else(DrawingContent::Unavailable),
                    ObjectKind::Chart { relationship } => target_of(relationship)
                        .and_then(|target| {
                            let xml = package
                                .get_part(&target)
                                .ok_or_else(|| format!("{target} is not in the package"))?;
                            oxoffice_chart::CT_ChartSpace::from_xml(xml)
                                .map(|mut chart| {
                                    // The caches are optional: the cells hold the values.
                                    self.fill_chart_values(&mut chart, locale);
                                    DrawingContent::Chart(Arc::new(chart))
                                })
                                .map_err(|error| error.to_string())
                        })
                        .unwrap_or_else(DrawingContent::Unavailable),
                    ObjectKind::Other(kind) => DrawingContent::Other(kind.clone()),
                };
                DrawingInput { anchor, content }
            })
            .collect())
    }

    /// Whether a formula of the sheet holds no cached value: one a producer
    /// wrote empty (openpyxl) or left out.
    pub(crate) fn holds_formula_without_value(&self) -> Result<bool> {
        let reader = self.reader()?;
        for chunk in self.row_numbers()?.chunks(CHUNK as usize) {
            for (number, row) in reader.rows(chunk[0], chunk[chunk.len() - 1])? {
                for (column, cell) in columns(&row) {
                    if cell.formula().is_some()
                        && self.cached_value(cell, CellRef::new(number, column))? == Value::Empty
                    {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// The numbers of the rows the sheet holds, ascending.
    fn row_numbers(&self) -> Result<Vec<u32>> {
        let (_, index) = self.index()?;
        let mut numbers: Vec<u32> = index.rows.iter().map(|span| span.row).collect();
        numbers.extend(self.entry().edits.rows.keys());
        numbers.sort_unstable();
        numbers.dedup();
        Ok(numbers)
    }

    /// The sheet as the layout reads it, without its cells: the column and
    /// row records, the format, the page setup and the merges.
    pub(crate) fn render_records(&self, locale: Locale) -> Result<SheetInput> {
        let table = self.workbook.style_table()?;
        let setup = self.page_setup()?;
        let notes = self.render_notes(setup.cell_comments)?;
        let print_ranges = setup
            .print_area
            .as_deref()
            .map(oxoffice_xlsx_layout::print_areas)
            .unwrap_or_default();
        let columns_element = self.render_child("cols")?;
        let columns: Vec<ColumnRecord> = columns_element
            .iter()
            .flat_map(|cols| cols.elements_named("col"))
            .filter_map(|col| {
                let first = col.tag.u32("min")?.checked_sub(1)?;
                let last = col.tag.u32("max")?.checked_sub(1)?;
                let style = col.tag.u32("style").filter(|style| *style != 0);
                Some(ColumnRecord {
                    first,
                    last,
                    width: col.tag.f64("width"),
                    hidden: col.tag.bool("hidden").unwrap_or(false),
                    style: style.map(|style| Arc::clone(&table.get(style).style)),
                })
            })
            .collect();
        let format =
            self.render_child("sheetFormatPr")?
                .map_or_else(SheetFormat::default, |format| SheetFormat {
                    default_column_width: format.tag.f64("defaultColWidth"),
                    base_column_width: format.tag.u32("baseColWidth"),
                    default_row_height: format.tag.f64("defaultRowHeight"),
                    custom_height: format.tag.bool("customHeight").unwrap_or(false),
                    zero_height: format.tag.bool("zeroHeight").unwrap_or(false),
                });
        let mut rows = Vec::new();
        let numbers = self.row_numbers()?;
        for chunk in numbers.chunks(CHUNK as usize) {
            let (first, last) = (chunk[0], chunk[chunk.len() - 1]);
            for (number, row) in self.rows_in(first, last)? {
                let style = row
                    .custom_format()
                    .then(|| row.s())
                    .flatten()
                    .filter(|style| *style != 0)
                    .map(|style| Arc::clone(&table.get(style).style));
                // Under `zeroHeight` the rows the file lists are the ones that
                // show, so every listed row is a record.
                if row.ht().is_some() || row.hidden() || style.is_some() || format.zero_height {
                    rows.push(RowRecord {
                        row: number,
                        height: row.ht(),
                        custom_height: row.custom_height(),
                        hidden: row.hidden(),
                        style,
                    });
                }
            }
        }
        Ok(SheetInput {
            name: self.name().to_owned(),
            kind: SheetKind::Worksheet,
            page_setup: setup,
            format,
            columns,
            rows,
            merges: self.merged_ranges()?,
            print_ranges,
            drawings: self.render_drawings(false, locale)?,
            hyperlinks: self.render_hyperlinks()?,
            conditional_formats: self.render_conditional_formats()?,
            tables: self.render_tables()?,
            notes,
            right_to_left: self
                .render_child("sheetViews")?
                .is_some_and(|views| oxoffice_xlsx_oxml::worksheet::read_right_to_left(&views)),
            ..SheetInput::default()
        })
    }

    /// The notes and comment threads the page setup prints (`cellComments`),
    /// by cell, row by row; none when it prints none. Which of them show on
    /// the sheet is read from the shapes of its legacy drawing only for
    /// `asDisplayed`, the setup that prints them where they sit.
    fn render_notes(&self, printed: CellComments) -> Result<Vec<NoteInput>> {
        if printed == CellComments::None {
            return Ok(Vec::new());
        }
        let mut shown = std::collections::HashSet::new();
        if printed == CellComments::AsDisplayed {
            let package = &self.workbook.package;
            for part in related_parts(package, &self.entry().part, VML_REL) {
                for shape in vml::shapes(self.workbook.part_bytes(&part)?) {
                    if let (true, true, Some((_, row)), Some((_, column))) =
                        (shape.is_note(), shape.visible, &shape.row, &shape.column)
                    {
                        shown.insert((*row, *column));
                    }
                }
            }
        }
        Ok(self
            .comments_in_excel()?
            .into_iter()
            .map(|comment| NoteInput {
                row: comment.address.row,
                column: comment.address.column,
                shown: comment.kind == CommentKind::Note
                    && shown.contains(&(comment.address.row, comment.address.column)),
                author: comment.author,
                text: comment.text,
                replies: comment
                    .replies
                    .into_iter()
                    .map(|reply| (reply.author, reply.text))
                    .collect(),
            })
            .collect())
    }

    /// The sheet's hyperlinks: an address through the relationship that holds
    /// it, or a location of the workbook.
    fn render_hyperlinks(&self) -> Result<Vec<HyperlinkInput>> {
        let Some(links) = self.render_child("hyperlinks")? else {
            return Ok(Vec::new());
        };
        let relationships = self.workbook.package.get_part_rels(&self.entry().part);
        Ok(links
            .elements_named("hyperlink")
            .filter_map(|link| {
                let range = CellRange::parse(&link.tag.get("ref")?)?;
                let target = match link.tag.get_prefixed("id") {
                    Some(id) => {
                        let relationship = relationships
                            .as_ref()?
                            .items
                            .iter()
                            .find(|relationship| relationship.id == id)?;
                        LinkTarget::External(relationship.target.clone())
                    }
                    None => LinkTarget::Location(link.tag.get("location")?),
                };
                Some(HyperlinkInput { range, target })
            })
            .collect())
    }

    /// The runs of a rich text cell: a shared string item or an inline string
    /// with runs, each with the font it is drawn in.
    fn render_runs(
        &self,
        cell: &oxoffice_xlsx_oxml::worksheet::CT_Cell,
        base: &ResolvedStyle,
    ) -> Result<Vec<TextRun>> {
        let item = if cell.t() == "inlineStr" {
            cell.inline_string().cloned()
        } else if cell.t() == "s" {
            let index = cell
                .value()
                .and_then(|stored| stored.trim().parse::<usize>().ok());
            match (self.workbook.shared_strings()?, index) {
                (Some(strings), Some(index)) => {
                    strings.item(index).and_then(std::result::Result::ok)
                }
                _ => None,
            }
        } else {
            None
        };
        let Some(item) = item.filter(|item| item.is_rich()) else {
            return Ok(Vec::new());
        };
        let table = self.workbook.style_table()?;
        Ok(item
            .0
            .elements_named("r")
            .map(|run| {
                let text: String = run.elements_named("t").map(Element::text).collect();
                let font = match run.child("rPr") {
                    Some(properties) => table.run_font(properties, &base.font),
                    None => base.font.clone(),
                };
                TextRun {
                    text: oxoffice_xlsx_oxml::xstring::decode(&text).into_owned(),
                    font,
                }
            })
            .collect())
    }

    /// A lower bound of what a sheet without a print area prints, read before
    /// any cell: from A1 to the last row the sheet lists, and the last column
    /// its `dimension` says. It cuts a render that would only stop at the
    /// page cap after reading every cell.
    pub(crate) fn render_extent(&self) -> Result<Option<CellRange>> {
        let last_row = self.row_numbers()?.last().copied();
        let Some(last_row) = last_row else {
            return Ok(None);
        };
        let last_column = self
            .render_child("dimension")?
            .and_then(|dimension| dimension.tag.get("ref"))
            .and_then(|reference| CellRange::parse(&reference))
            .map_or(0, |range| range.last.column);
        Ok(Some(CellRange::new(
            CellRef::new(0, 0),
            CellRef::new(last_row, last_column),
        )))
    }

    /// The layout input of the one cell `at`, read from its row alone: the
    /// cost does not depend on the size of the sheet. `None` when the sheet
    /// writes nothing there.
    pub(crate) fn render_cell_at(&self, at: CellRef) -> Result<Option<CellInput>> {
        let reader = self.reader()?.for_render();
        let Some((_, row)) = reader.rows(at.row, at.row)?.into_iter().next() else {
            return Ok(None);
        };
        let Some((_, cell)) = columns(&row)
            .into_iter()
            .find(|(column, _)| *column == at.column)
        else {
            return Ok(None);
        };
        let lookup = reader.ranges.in_row(at.row);
        self.render_cell_input(&reader, at, &row, cell, lookup.find(at.column))
            .map(Some)
    }

    /// The layout input of a cell the sheet writes.
    fn render_cell_input(
        &self,
        reader: &crate::read::SheetReader<'_>,
        address: CellRef,
        row: &oxoffice_xlsx_oxml::worksheet::CT_Row,
        cell: &oxoffice_xlsx_oxml::worksheet::CT_Cell,
        range: Option<crate::ranges::RangeEntry>,
    ) -> Result<CellInput> {
        let read = reader.cell(address, Some(row), Some(cell), range)?;
        let runs = self.render_runs(cell, &read.style)?;
        Ok(CellInput {
            row: address.row,
            column: address.column,
            number: match read.value {
                Value::Number(number) => Some(number),
                _ => None,
            },
            runs,
            kind: match read.value {
                Value::Empty => ValueKind::Empty,
                Value::Number(_) => ValueKind::Number,
                Value::Text(_) => ValueKind::Text,
                Value::Boolean(_) => ValueKind::Boolean,
                Value::Error(_) => ValueKind::Error,
            },
            text: read.text,
            style: read.style,
            stale: read.stale,
        })
    }

    /// The cells the sheet writes inside `ranges` (every cell when there are
    /// none), with their displayed text and style, row by row; a cell that
    /// holds nothing and has the default style is left out. `budget` is the
    /// number of cells still allowed.
    pub(crate) fn render_cells(
        &self,
        ranges: &[CellRange],
        budget: &mut u64,
    ) -> Result<Vec<CellInput>> {
        let reader = self.reader()?.for_render();
        let mut cells = Vec::new();
        for chunk in self.row_numbers()?.chunks(CHUNK as usize) {
            let (first, last) = (chunk[0], chunk[chunk.len() - 1]);
            for (number, row) in reader.rows(first, last)? {
                if !ranges.is_empty()
                    && !ranges
                        .iter()
                        .any(|range| (range.first.row..=range.last.row).contains(&number))
                {
                    continue;
                }
                let mut written = columns(&row);
                written.sort_by_key(|(column, _)| *column);
                let lookup = reader.ranges.in_row(number);
                for (column, cell) in written {
                    let address = CellRef::new(number, column);
                    if !ranges.is_empty() && !ranges.iter().any(|range| range.contains(address)) {
                        continue;
                    }
                    if cell.s() == 0 && !crate::read::holds_content(cell) {
                        continue;
                    }
                    *budget = budget.checked_sub(1).ok_or_else(|| {
                        Error::Refused(format!(
                            "the printed ranges hold more than {MAX_BULK_CELLS} cells (sheet {} went over): render fewer sheets (CLI --sheet) or set a print area",
                            self.name()
                        ))
                    })?;
                    cells.push(self.render_cell_input(
                        &reader,
                        address,
                        &row,
                        cell,
                        lookup.find(column),
                    )?);
                }
            }
        }
        Ok(cells)
    }
}

#[cfg(test)]
mod corpus_tests {
    use crate::Workbook;

    fn corpus(path: &str) -> Workbook {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/files/");
        Workbook::from_bytes(&std::fs::read(format!("{root}{path}")).unwrap()).unwrap()
    }

    #[test]
    fn rich_text_runs_numbers_and_hyperlinks_reach_the_layout_input() {
        let stream = corpus("authored/stream.xlsx");
        let sheet = stream
            .sheet("Log")
            .or_else(|| stream.sheets().next())
            .unwrap();
        let mut budget = 1_000;
        let cells = sheet.render_cells(&[], &mut budget).unwrap();
        // D2 is "Started ", a bold "the nightly import", then plain runs.
        let rich = cells
            .iter()
            .find(|cell| cell.row == 1 && cell.column == 3)
            .unwrap();
        assert!(rich.runs.len() >= 3);
        assert!(!rich.runs[0].font.bold && rich.runs[1].font.bold);
        assert_eq!(
            rich.runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            rich.text
        );
        // A number cell keeps its value for the layout to format.
        assert!(cells.iter().any(|cell| cell.number.is_some()));
        // An internal link of multi, an external one of review (through its relationship).
        let links = |path: &str| -> Vec<oxoffice_xlsx_layout::HyperlinkInput> {
            corpus(path)
                .sheets()
                .flat_map(|sheet| {
                    sheet
                        .render_records(oxoffice_numfmt::Locale::default())
                        .unwrap()
                        .hyperlinks
                })
                .collect()
        };
        assert!(matches!(
            links("authored/multi.xlsx")[0].target,
            oxoffice_xlsx_layout::LinkTarget::Location(_)
        ));
        assert!(matches!(
            &links("authored/review.xlsx")[0].target,
            oxoffice_xlsx_layout::LinkTarget::External(url) if url.starts_with("http")
        ));
    }
}
#[cfg(test)]
mod tests {
    use crate::{Error, Workbook};

    #[test]
    fn more_cells_than_the_cap_are_refused_naming_the_way_out() {
        let mut workbook = Workbook::new();
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        for cell in ["A1", "A2", "B1", "B2", "C1"] {
            sheet.set_value(cell, 1.0).unwrap();
        }
        let sheet = workbook.sheet("Sheet1").unwrap();
        let mut budget = 5;
        assert_eq!(sheet.render_cells(&[], &mut budget).unwrap().len(), 5);
        let mut budget = 4;
        let error = sheet.render_cells(&[], &mut budget).unwrap_err();
        assert!(
            matches!(&error, Error::Refused(message)
                if message.contains("render fewer sheets (CLI --sheet) or set a print area")),
            "{error}"
        );
        // Only the cells of a print range count.
        let mut budget = 2;
        let range = oxoffice_xlsx_oxml::CellRange::parse("A1:A2").unwrap();
        assert_eq!(sheet.render_cells(&[range], &mut budget).unwrap().len(), 2);
    }
}
