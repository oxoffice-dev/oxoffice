//! The calls that read and write the autofilter of a sheet or a table, and
//! apply it to the rows.

use oxoffice_xlsx_calc::number_to_text;
use oxoffice_xlsx_oxml::reference::{MAX_ROWS, column_letters, parse_column_span};
use oxoffice_xlsx_oxml::worksheet::filter_mode;
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element, Node, qualified};

use super::eval::{compile, kind_name, passes};
use super::xml::{self, Item};
use super::{AutoFilter, Col, ColumnFilter, Criterion, FilterOutcome, Target};
use crate::layout::{Axis, Lines};
use crate::tables::TablePart;
use crate::{Error, Result, SheetKind, Value, Worksheet, WorksheetMut};

/// Where a filter lives.
enum Place {
    Sheet,
    Table(TablePart),
}

/// A filter as the file has it (`filter`, none when the sheet or the table
/// has none) and where it lives.
struct Located {
    place: Place,
    filter: Option<Element>,
}

fn has_criterion(filter: &Element) -> bool {
    filter
        .elements_named("filterColumn")
        .any(|column| xml::criterion_element(column).is_some())
}

fn refused<T>(message: String) -> Result<T> {
    Err(Error::Refused(message))
}

/// The body rows of a range: under the header row, none for a header alone.
fn body(range: CellRange) -> Option<(u32, u32)> {
    (range.last.row > range.first.row).then_some((range.first.row + 1, range.last.row))
}

impl Located {
    /// The range the filter covers, header included: its `ref`, or what a
    /// table's filter would cover when it has none.
    fn range(&self, sheet: &str) -> Result<CellRange> {
        if let Some(filter) = &self.filter {
            return filter
                .tag
                .get("ref")
                .as_deref()
                .and_then(CellRange::parse)
                .ok_or_else(|| Error::InvalidArgument("the filter has no range".to_owned()));
        }
        match &self.place {
            Place::Sheet => refused(format!("{sheet:?} has no filter: set_autofilter first")),
            Place::Table(found) => {
                let table = &found.table;
                let range = table.range().ok_or_else(|| Error::MalformedPart {
                    part: found.part.clone(),
                    message: "the table has no range".to_owned(),
                })?;
                if table.header_row_count() == 0 {
                    return refused(format!(
                        "table {} has no header row, so no filter",
                        table.display_name()
                    ));
                }
                Ok(CellRange::new(
                    range.first,
                    CellRef::new(
                        range.last.row.saturating_sub(table.totals_row_count()),
                        range.last.column,
                    ),
                ))
            }
        }
    }
}

impl Worksheet<'_> {
    fn locate(&self, target: Target<'_>) -> Result<Located> {
        match target {
            Target::Range(_) => refused(
                "a range has no filter of its own: the sheet's is Target::Sheet, a table's Target::Table(name)"
                    .to_owned(),
            ),
            Target::Sheet => Ok(Located {
                place: Place::Sheet,
                filter: if self.kind() == SheetKind::Worksheet {
                    self.root_child("autoFilter")?
                } else {
                    None
                },
            }),
            Target::Table(name) => {
                let found = self
                    .workbook
                    .table_named(name)
                    .ok_or_else(|| Error::InvalidArgument(format!("no table is named {name:?}")))?;
                if found.position != self.position {
                    return Err(Error::InvalidArgument(format!(
                        "table {name:?} is on sheet {:?}, not on {:?}",
                        self.workbook.sheets[found.position].name,
                        self.name()
                    )));
                }
                Ok(Located {
                    filter: found.table.auto_filter().cloned(),
                    place: Place::Table(found),
                })
            }
        }
    }

    /// The autofilter of the sheet or of a table, with the criteria of its
    /// columns; `None` when there is none. A filter of another kind (top
    /// 10, average, colour, icon, date) reads as [`Criterion::Other`].
    pub fn autofilter(&self, target: Target<'_>) -> Result<Option<AutoFilter>> {
        let located = self.locate(target)?;
        let Some(filter) = &located.filter else {
            return Ok(None);
        };
        let range = located.range(self.name())?;
        let system = super::system_of(self.workbook);
        let mut columns = Vec::new();
        for column in filter.elements_named("filterColumn") {
            let Some(criterion) = xml::read(column, system) else {
                continue;
            };
            let column = range.first.column + column.tag.u32("colId").unwrap_or(0);
            let header = self
                .cell_at(range.first.row, column)
                .ok()
                .map(|cell| cell.text)
                .filter(|text| !text.is_empty());
            columns.push(ColumnFilter {
                column,
                header,
                criterion,
            });
        }
        Ok(Some(AutoFilter {
            range,
            columns,
            sort: crate::sort::read_sort_state(filter),
        }))
    }
}

/// Puts `child` as the content of the `filterColumn` for `column_id`, a new
/// one in column order when there is none.
fn put_column(filter: &mut Element, column_id: u32, child: Element) {
    let id = |node: &Node| match node {
        Node::Element(element) if element.tag.is("filterColumn") => {
            Some(element.tag.u32("colId").unwrap_or(0))
        }
        _ => None,
    };
    if let Some(Node::Element(column)) = filter
        .children
        .iter_mut()
        .find(|node| id(node) == Some(column_id))
    {
        column.children = vec![Node::Element(child)];
        return;
    }
    let mut column = Element::new(&qualified(&xml::prefix_of(filter), "filterColumn"));
    column.tag.set("colId", Some(&column_id.to_string()));
    column.children = vec![Node::Element(child)];
    let at = filter
        .children
        .iter()
        .position(|node| id(node).is_some_and(|other| other > column_id))
        .or_else(|| {
            filter
                .children
                .iter()
                .rposition(|node| id(node).is_some())
                .map(|last| last + 1)
        })
        .unwrap_or(0);
    filter.children.insert(at, Node::Element(column));
}

/// Takes the criterion out of the `filterColumn` of `column_id` (every
/// column with `None`); a column that keeps nothing else goes.
fn clear_column(filter: &mut Element, column_id: Option<u32>) {
    filter.children.retain_mut(|node| {
        let Node::Element(column) = node else {
            return true;
        };
        if !column.tag.is("filterColumn")
            || column_id.is_some_and(|id| column.tag.u32("colId").unwrap_or(0) != id)
        {
            return true;
        }
        column
            .children
            .retain(|child| !matches!(child, Node::Element(_)));
        !column.tag.attributes_except(&["colId"]).is_empty()
    });
}

impl WorksheetMut<'_> {
    /// The autofilter of the sheet or of a table; see
    /// [`Worksheet::autofilter`].
    pub fn autofilter(&self, target: Target<'_>) -> Result<Option<AutoFilter>> {
        self.read().autofilter(target)
    }

    /// The 0-based column `column` names in `range`.
    pub(crate) fn column_of(&self, range: CellRange, column: Col<'_>) -> Result<u32> {
        let (first, last) = (range.first.column, range.last.column);
        match column {
            Col::Letter(letter) => {
                let found = parse_column_span(letter)
                    .filter(|(a, b)| a == b)
                    .map(|(a, _)| a)
                    .ok_or_else(|| {
                        Error::InvalidArgument(format!("{letter:?} is not a column such as C"))
                    })?;
                if !(first..=last).contains(&found) {
                    return refused(format!(
                        "column {} is outside {range}",
                        column_letters(found)
                    ));
                }
                Ok(found)
            }
            Col::Header(text) => {
                let header = CellRange::new(
                    CellRef::new(range.first.row, first),
                    CellRef::new(range.first.row, last),
                );
                let found: Vec<u32> = self
                    .read()
                    .cells_in(header)?
                    .into_iter()
                    .filter(|cell| {
                        cell.text.eq_ignore_ascii_case(text)
                            || cell.text.to_lowercase() == text.to_lowercase()
                    })
                    .map(|cell| cell.address.column)
                    .collect();
                match found.as_slice() {
                    [one] => Ok(*one),
                    [] => Err(Error::InvalidArgument(format!(
                        "no column of {range} has the header {text:?}"
                    ))),
                    several => refused(format!(
                        "the header {text:?} is in columns {}: name the column by its letter",
                        several
                            .iter()
                            .map(|column| column_letters(*column))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                }
            }
        }
    }

    /// The items a `Values` criterion writes: a text as it is, a number as
    /// its cell displays it, or its day in a column of dates.
    fn items(&self, criterion: &Criterion, range: CellRange, column: u32) -> Result<Vec<Item>> {
        let Criterion::Values { values, .. } = criterion else {
            return Ok(Vec::new());
        };
        let cells = match body(range) {
            Some((first, last)) if values.iter().any(|value| matches!(value, Value::Number(_))) => {
                self.read().cells_in(CellRange::new(
                    CellRef::new(first, column),
                    CellRef::new(last, column),
                ))?
            }
            _ => Vec::new(),
        };
        let dates = cells.iter().any(|cell| cell.datetime.is_some());
        let system = super::system_of(self.workbook);
        values
            .iter()
            .map(|value| match value {
                Value::Text(text) => Ok(Item::Text(text.clone())),
                Value::Boolean(boolean) => Ok(Item::Text(
                    if *boolean { "TRUE" } else { "FALSE" }.to_owned(),
                )),
                Value::Number(number) if dates => system
                    .to_datetime(number.floor())
                    .map(Item::Day)
                    .ok_or_else(|| {
                        Error::InvalidArgument(format!("{number} is not a date of the calendar"))
                    }),
                Value::Number(number) => Ok(Item::Text(
                    cells
                        .iter()
                        .find(|cell| matches!(cell.value, Value::Number(x) if x == *number))
                        .map_or_else(|| number_to_text(*number), |cell| cell.text.clone()),
                )),
                other => Err(Error::InvalidArgument(format!(
                    "a value of a filter is a text, a number or a boolean, not {other:?}"
                ))),
            })
            .collect()
    }

    /// For each body row of `range`, whether `filter` hides it. A column
    /// that holds a criterion this version does not apply, or a formula
    /// whose value is skipped (or not current in manual mode: an automatic
    /// workbook is calculated first), refuses the call.
    fn failing_rows(&self, filter: &Element, range: CellRange) -> Result<Vec<bool>> {
        let system = super::system_of(self.workbook);
        let Some((first, last)) = body(range) else {
            return Ok(Vec::new());
        };
        // The values of formulas are current once an edit calculated them
        // (automatic mode); a file that asks to be calculated on open, or a
        // manual calculation not run, leaves them stale.
        let workbook = &*self.workbook;
        let current =
            !workbook.recalculation_needed() || (workbook.calculates && !workbook.calc.pending);
        let mut fail = vec![false; (last - first + 1) as usize];
        for column in filter.elements_named("filterColumn") {
            let Some(criterion) = xml::read(column, system) else {
                continue;
            };
            let at = range.first.column + column.tag.u32("colId").unwrap_or(0);
            if let Criterion::Other { kind } = &criterion {
                return refused(format!(
                    "column {letter} has a {name} filter: clear it from Excel, or clear_filter({letter})",
                    letter = column_letters(at),
                    name = kind_name(kind)
                ));
            }
            let compiled = compile(&criterion, system)?;
            let mut keeps = vec![passes(&compiled, None); fail.len()];
            let cells = self.read().cells_in(CellRange::new(
                CellRef::new(first, at),
                CellRef::new(last, at),
            ))?;
            for cell in &cells {
                let formula = cell.formula.is_some() || cell.formula_kind.is_some();
                if formula && (!current || self.workbook.is_skipped(self.position, cell.address)) {
                    return refused(format!(
                        "{}!{} holds a formula whose value is not current: calculate the workbook first",
                        self.name(),
                        cell.address
                    ));
                }
                keeps[(cell.address.row - first) as usize] = passes(&compiled, Some(cell));
            }
            for (fail, keeps) in fail.iter_mut().zip(keeps) {
                *fail |= !keeps;
            }
        }
        Ok(fail)
    }

    /// Writes the filter element where it lives (`None` removes it).
    fn stage_filter(&mut self, place: Place, filter: Option<Element>) -> Result<()> {
        match place {
            Place::Sheet => {
                let before = self.child("autoFilter")?;
                self.stage_child("autoFilter", &before, filter);
            }
            Place::Table(mut found) => {
                found.table.set_auto_filter(filter);
                self.workbook
                    .package
                    .set_part(&found.part, found.table.to_xml());
                self.workbook.forget_guards();
                self.workbook.mark_edited();
            }
        }
        Ok(())
    }

    /// `filterMode` of the sheet says whether a filter, the sheet's or a
    /// table's, holds a criterion.
    fn sync_filter_mode(&mut self) -> Result<()> {
        let applied = self
            .child("autoFilter")?
            .as_ref()
            .is_some_and(has_criterion)
            || self.workbook.table_parts().iter().any(|found| {
                found.position == self.position
                    && found.table.auto_filter().is_some_and(has_criterion)
            });
        let prefix = self.prefix()?;
        let before = self.child("sheetPr")?;
        let after = filter_mode(before.clone(), &prefix, applied);
        self.stage_child("sheetPr", &before, after);
        Ok(())
    }

    /// Shows or hides the body rows of `range` as `fail` says (shows all
    /// without it) and gives the counts. A row a collapsed group keeps
    /// hidden stays hidden; no level and no `collapsed` flag changes.
    fn apply_rows(
        &mut self,
        range: CellRange,
        fail: Option<&[bool]>,
        touch: bool,
    ) -> Result<FilterOutcome> {
        let Some((first, last)) = body(range) else {
            return Ok(FilterOutcome {
                shown: 0,
                hidden: 0,
            });
        };
        let before = self.lines(Axis::Rows, 0, MAX_ROWS - 1)?;
        let mut after = before.clone();
        if touch {
            for row in first..=last {
                if !before.kept_by_collapse(row) {
                    let hide = fail.is_some_and(|fail| fail[(row - first) as usize]);
                    after.set_hidden(row, hide);
                }
            }
            self.store(Axis::Rows, &before, &after)?;
            let changed = before.changed(&after);
            if !changed.is_empty() {
                self.workbook.rows_hidden_changed(self.position, &changed)?;
            }
        }
        let hidden = (first..=last).filter(|row| after.get(*row).hidden).count() as u32;
        Ok(FilterOutcome {
            shown: last - first + 1 - hidden,
            hidden,
        })
    }

    /// Hides again, in `after`, the rows an expand just showed that a filter
    /// of the sheet hides: a group shows what the filter lets through only.
    /// A filter that cannot be evaluated (a stale value, a criterion of
    /// another kind) leaves its rows as the expand made them.
    pub(crate) fn rehide_filtered(&self, before: &Lines, after: &mut Lines) {
        let shown: Vec<u32> = before
            .changed(after)
            .into_iter()
            .filter(|row| before.get(*row).hidden && !after.get(*row).hidden)
            .collect();
        if shown.is_empty() {
            return;
        }
        let mut filters: Vec<Element> = self
            .child("autoFilter")
            .ok()
            .flatten()
            .into_iter()
            .collect();
        filters.extend(
            self.workbook
                .table_parts()
                .iter()
                .filter(|found| found.position == self.position)
                .filter_map(|found| found.table.auto_filter().cloned()),
        );
        for filter in filters.iter().filter(|filter| has_criterion(filter)) {
            let Some(range) = filter.tag.get("ref").as_deref().and_then(CellRange::parse) else {
                continue;
            };
            let (Some((first, last)), Ok(fail)) = (body(range), self.failing_rows(filter, range))
            else {
                continue;
            };
            for row in shown.iter().filter(|row| (first..=last).contains(row)) {
                if fail[(row - first) as usize] {
                    after.set_hidden(*row, true);
                }
            }
        }
    }

    /// Stages `filter` and applies it to the rows.
    fn finish(
        &mut self,
        located: Located,
        filter: Element,
        range: CellRange,
    ) -> Result<FilterOutcome> {
        self.workbook.calculate_for_values();
        let fail = self.failing_rows(&filter, range)?;
        self.stage_filter(located.place, Some(filter))?;
        self.sync_filter_mode()?;
        self.apply_rows(range, Some(&fail), true)
    }

    /// Puts an autofilter on `range` (`"A1:F20"`): its first row is the
    /// header, the buttons show and no row is hidden. Writes the range and
    /// the hidden name `_xlnm._FilterDatabase`, as Excel does.
    ///
    /// Refused, with nothing changed: a sheet that has a filter already, a
    /// range that meets a table (a table has its own filter, see
    /// [`WorksheetMut::set_filter`]), a merge that covers several rows of its
    /// body, a sheet that is not a worksheet.
    pub fn set_autofilter(&mut self, range: &str) -> Result<()> {
        self.require_worksheet("filter")?;
        let range = CellRange::parse(range).ok_or_else(|| Error::InvalidReference {
            reference: range.to_owned(),
        })?;
        if let Some(existing) = self.child("autoFilter")? {
            return refused(format!(
                "{}!{} has a filter: remove it first",
                self.name(),
                existing.tag.get("ref").unwrap_or_default()
            ));
        }
        for found in self.workbook.table_parts() {
            if found.position == self.position
                && found
                    .table
                    .range()
                    .is_some_and(|table| table.intersects(&range))
            {
                return refused(format!(
                    "{range} meets table {}: a table has its own filter, use the table",
                    found.table.display_name()
                ));
            }
        }
        for merge in self.read().merged_ranges()? {
            let rows =
                merge.first.row.max(range.first.row + 1)..=merge.last.row.min(range.last.row);
            let columns =
                merge.first.column <= range.last.column && range.first.column <= merge.last.column;
            if columns && rows.clone().count() > 1 {
                return refused(format!(
                    "{merge} spans several rows of {range}, which a filter would hide part of: unmerge it first"
                ));
            }
        }
        let mut filter = Element::new(&qualified(&self.prefix()?, "autoFilter"));
        filter.tag.set("ref", Some(&range.to_string()));
        self.stage_filter(Place::Sheet, Some(filter))?;
        self.workbook
            .set_filter_database(self.position, Some(range));
        Ok(())
    }

    /// Takes the filter away: its criteria, its buttons, the hidden name
    /// and every hidden row of its body (hidden by hand too: the file does
    /// not tell them apart), but the rows a collapsed group keeps hidden.
    pub fn remove_autofilter(&mut self, target: Target<'_>) -> Result<FilterOutcome> {
        self.require_worksheet("filter")?;
        let located = self.read().locate(target)?;
        if located.filter.is_none() {
            return refused(match target {
                Target::Table(name) => format!("table {name} has no filter"),
                _ => format!("{:?} has no filter", self.name()),
            });
        }
        let range = located.range(self.name())?;
        let sheet = matches!(located.place, Place::Sheet);
        self.stage_filter(located.place, None)?;
        if sheet {
            self.workbook.set_filter_database(self.position, None);
        }
        self.sync_filter_mode()?;
        self.apply_rows(range, None, true)
    }

    /// Sets the criterion of a column of the filter and applies the filter:
    /// each body row that passes every criterion shows, the others hide
    /// (a row a collapsed group keeps hidden stays hidden). A table whose
    /// filter buttons are off gets its filter. Refused, with nothing
    /// changed: a column outside the range, a criterion of kind
    /// [`Criterion::Other`], a filter that holds a criterion this version
    /// does not apply, a formula in a criterion column whose value is not
    /// current.
    pub fn set_filter(
        &mut self,
        target: Target<'_>,
        column: Col<'_>,
        criterion: Criterion,
    ) -> Result<FilterOutcome> {
        self.require_worksheet("filter")?;
        let mut located = self.read().locate(target)?;
        let range = located.range(self.name())?;
        let at = self.column_of(range, column)?;
        let items = self.items(&criterion, range, at)?;
        if let Criterion::Values { blanks: false, .. } = &criterion
            && items.is_empty()
        {
            return refused(
                "a filter on no value hides every row: give a value, or blanks".to_owned(),
            );
        }
        let mut filter = located.filter.take().unwrap_or_else(|| {
            let mut filter = Element::new("autoFilter");
            filter.tag.set("ref", Some(&range.to_string()));
            filter
        });
        let child = xml::write(&criterion, &xml::prefix_of(&filter), items)?;
        put_column(&mut filter, at - range.first.column, child);
        self.finish(located, filter, range)
    }

    /// Takes the criterion off a column, or off every column, and applies
    /// what remains. Works on a column that holds a criterion this version
    /// does not apply: that is how it goes.
    pub fn clear_filter(
        &mut self,
        target: Target<'_>,
        column: Option<Col<'_>>,
    ) -> Result<FilterOutcome> {
        self.require_worksheet("filter")?;
        let mut located = self.read().locate(target)?;
        let range = located.range(self.name())?;
        let Some(mut filter) = located.filter.take() else {
            return refused(match target {
                Target::Table(name) => format!("table {name} has no filter"),
                _ => format!("{:?} has no filter", self.name()),
            });
        };
        let id = match column {
            Some(column) => Some(self.column_of(range, column)? - range.first.column),
            None => None,
        };
        clear_column(&mut filter, id);
        self.finish(located, filter, range)
    }

    /// Applies the filter again: the rows that pass show, the others hide.
    /// Excel does that on Reapply; an edit of a cell does not.
    pub fn reapply_filter(&mut self, target: Target<'_>) -> Result<FilterOutcome> {
        self.require_worksheet("filter")?;
        let mut located = self.read().locate(target)?;
        let range = located.range(self.name())?;
        let Some(filter) = located.filter.take() else {
            return refused(match target {
                Target::Table(name) => format!("table {name} has no filter"),
                _ => format!("{:?} has no filter", self.name()),
            });
        };
        self.finish(located, filter, range)
    }
}
