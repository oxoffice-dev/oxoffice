//! The plain data the layout reads, built from a worksheet: its column and
//! row records, its page setup, and the cells of the printed ranges.

use std::sync::Arc;

use oxoffice_xlsx_layout::{
    CellInput, ColumnRecord, DrawingContent, DrawingInput, RowRecord, SheetFormat, SheetInput,
    SheetKind, ValueKind,
};
use oxoffice_xlsx_oxml::drawing::{ObjectKind, parse_drawing};
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element};

use crate::cell::Value;
use crate::read::{MAX_BULK_CELLS, columns};
use crate::{Error, Result, Worksheet};

/// Rows read at a time: a sheet of a million rows is never held whole.
const CHUNK: u32 = 10_000;

impl Worksheet<'_> {
    /// A child of the sheet's root as it now stands (an edit's, else the
    /// file's).
    fn render_child(&self, name: &str) -> Result<Option<Element>> {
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
    pub(crate) fn render_drawings(&self, chartsheet: bool) -> Result<Vec<DrawingInput>> {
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
                                .map(|chart| DrawingContent::Chart(Arc::new(chart)))
                                .map_err(|error| error.to_string())
                        })
                        .unwrap_or_else(DrawingContent::Unavailable),
                    ObjectKind::Other(kind) => DrawingContent::Other(kind.clone()),
                };
                DrawingInput { anchor, content }
            })
            .collect())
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
    pub(crate) fn render_records(&self) -> Result<SheetInput> {
        let table = self.workbook.style_table()?;
        let setup = self.page_setup()?;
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
            drawings: self.render_drawings(false)?,
            ..SheetInput::default()
        })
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

    /// The cells the sheet writes inside `ranges` (every cell when there are
    /// none), with their displayed text and style, row by row; a cell that
    /// holds nothing and has the default style is left out. `budget` is the
    /// number of cells still allowed.
    pub(crate) fn render_cells(
        &self,
        ranges: &[CellRange],
        budget: &mut u64,
    ) -> Result<Vec<CellInput>> {
        let reader = self.reader()?;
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
                    let read = reader.cell(address, Some(&row), Some(cell), lookup.find(column))?;
                    *budget = budget.checked_sub(1).ok_or_else(|| {
                        Error::Refused(format!(
                            "the printed ranges hold more than {MAX_BULK_CELLS} cells (sheet {} went over): render fewer sheets (CLI --sheet) or set a print area",
                            self.name()
                        ))
                    })?;
                    cells.push(CellInput {
                        row: number,
                        column,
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
                    });
                }
            }
        }
        Ok(cells)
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
