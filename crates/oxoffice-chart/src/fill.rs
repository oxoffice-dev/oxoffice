//! The references a chart part carries no cache for, filled from the cells
//! they name. The caches are optional in ChartML (openpyxl writes none): a
//! spreadsheet draws the values of its cells, so its render reads them there
//! and fills a copy of the chart. The copy is for drawing; the part itself is
//! never given the caches.

use super::*;

/// One cell a reference names, as the workbook that holds it shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum ReferencedCell {
    /// A number, with the text its format displays and that format's code.
    Number {
        value: f64,
        text: String,
        format_code: String,
    },
    /// A text, or a boolean shown as one.
    Text(String),
    /// An empty cell or an error: no point is drawn for it.
    Blank,
}

impl CT_ChartSpace {
    /// The formulas of the references whose values the part does not carry,
    /// each once, in the order of the series.
    pub fn uncached_formulas(&self) -> Vec<String> {
        let mut formulas = Vec::new();
        if let Ok(plots) = self.chart.plot_area.plots() {
            for plot in plots {
                for series in plot_series_of(plot) {
                    for formula in series.uncached_formulas() {
                        if !formulas.iter().any(|known| known == formula) {
                            formulas.push(formula.to_owned());
                        }
                    }
                }
            }
        }
        formulas
    }

    /// Gives every reference without a cache the values `cells` reads for its
    /// formula (`None` leaves the reference as it is). The result is for
    /// drawing: written back, it would carry caches the file did not.
    pub fn fill_uncached_references<F>(&mut self, mut cells: F)
    where
        F: FnMut(&str) -> Option<Vec<ReferencedCell>>,
    {
        let Ok(plots) = self.chart.plot_area.plots_mut() else {
            return;
        };
        for plot in plots {
            for series in plot_series_of_mut(plot) {
                if let Some(name) = series.name.as_mut().filter(|r| !r.has_cache())
                    && let Some(read) = cells(&name.formula)
                {
                    fill_string(name, &read);
                }
                let scatter = series.uses_scatter_wrappers;
                let labels = match series.categories.as_mut() {
                    Some(AxisData::String(data)) if !data.has_cache() => {
                        if let Some(read) = cells(&data.formula) {
                            fill_string(data, &read);
                        }
                        None
                    }
                    Some(AxisData::Numeric(data)) if !data.has_cache() => {
                        let read = cells(&data.formula);
                        match read {
                            // A reference over text cells is a list of labels, in
                            // whichever element the file wrote it (openpyxl writes
                            // `numRef` for every category).
                            Some(read)
                                if !scatter
                                    && read
                                        .iter()
                                        .any(|cell| matches!(cell, ReferencedCell::Text(_))) =>
                            {
                                let mut labels = StringRef {
                                    formula: data.formula.clone(),
                                    values: Vec::new(),
                                    markup: data.markup.clone(),
                                };
                                fill_string(&mut labels, &read);
                                Some(AxisData::String(labels))
                            }
                            Some(read) => {
                                fill_numeric(data, &read);
                                None
                            }
                            None => None,
                        }
                    }
                    _ => None,
                };
                if labels.is_some() {
                    series.categories = labels;
                }
                for data in std::iter::once(&mut series.values).chain(series.bubble_size.as_mut()) {
                    if !data.has_cache()
                        && let Some(read) = cells(&data.formula)
                    {
                        fill_numeric(data, &read);
                    }
                }
            }
        }
    }
}

fn plot_series_of(plot: &Plot) -> &[Series] {
    match plot {
        Plot::Bar { series, .. }
        | Plot::Line { series, .. }
        | Plot::Pie { series, .. }
        | Plot::Doughnut { series, .. }
        | Plot::Area { series, .. }
        | Plot::Scatter { series, .. }
        | Plot::Radar { series, .. } => series,
    }
}

fn plot_series_of_mut(plot: &mut Plot) -> &mut [Series] {
    match plot {
        Plot::Bar { series, .. }
        | Plot::Line { series, .. }
        | Plot::Pie { series, .. }
        | Plot::Doughnut { series, .. }
        | Plot::Area { series, .. }
        | Plot::Scatter { series, .. }
        | Plot::Radar { series, .. } => series,
    }
}

/// The cache layout of `count` cells with a point at each of `indexes`.
fn set_layout(markup: &mut ReferenceMarkup, count: usize, indexes: Vec<u32>) {
    markup.cache_absent = false;
    markup.declared_point_count = u32::try_from(count).ok();
    markup.point_indexes = indexes;
}

fn fill_string(reference: &mut StringRef, cells: &[ReferencedCell]) {
    if u32::try_from(cells.len()).is_err() {
        return;
    }
    let mut values = Vec::new();
    let mut indexes = Vec::new();
    for (index, cell) in cells.iter().enumerate() {
        if let ReferencedCell::Number { text, .. } | ReferencedCell::Text(text) = cell {
            values.push(text.clone());
            indexes.push(index as u32);
        }
    }
    reference.values = values;
    set_layout(&mut reference.markup, cells.len(), indexes);
}

/// A text where a number is read is a zero, as Excel plots it.
fn fill_numeric(data: &mut NumericData, cells: &[ReferencedCell]) {
    if u32::try_from(cells.len()).is_err() {
        return;
    }
    let mut values = Vec::new();
    let mut indexes = Vec::new();
    let mut format_code = None;
    for (index, cell) in cells.iter().enumerate() {
        match cell {
            ReferencedCell::Number {
                value,
                format_code: code,
                ..
            } if value.is_finite() => {
                format_code.get_or_insert(code);
                values.push(*value);
            }
            ReferencedCell::Number { .. } | ReferencedCell::Blank => continue,
            ReferencedCell::Text(_) => values.push(0.0),
        }
        indexes.push(index as u32);
    }
    if let Some(code) = format_code {
        data.format_code.clone_from(code);
    }
    data.values = values;
    set_layout(&mut data.markup, cells.len(), indexes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxoffice_drawing::color::ColorMap;
    use oxoffice_drawing::theme::CT_OfficeStyleSheet;

    /// The chart `kind` makes for two series over three categories, written as
    /// openpyxl writes it: references without caches.
    fn uncached(kind: ChartKind) -> String {
        let data = ChartData {
            categories: vec!["10".into(), "20".into(), "30".into()],
            series: vec![
                ("Low".into(), vec![1.0, 2.0, 3.0]),
                ("High".into(), vec![4.0, 5.0, 6.0]),
            ],
            ..ChartData::default()
        };
        let (xml, _) = authored_chart_parts(kind, &data, "rId1").unwrap();
        let mut xml = String::from_utf8(xml).unwrap();
        for cache in ["strCache", "numCache"] {
            while let Some(start) = xml.find(&format!("<c:{cache}>")) {
                let end = xml[start..].find(&format!("</c:{cache}>")).unwrap();
                xml.replace_range(start..start + end + cache.len() + 5, "");
            }
        }
        xml
    }

    fn texts(space: &CT_ChartSpace) -> BTreeSet<String> {
        let mut fonts = FontManager::new_deterministic().unwrap();
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
        };
        let drawn = render_chart(
            space,
            bounds,
            &CT_OfficeStyleSheet::office_default(),
            &ColorMap::default(),
            &mut fonts,
        );
        let mut texts = BTreeSet::new();
        let mut stack = vec![drawn.unwrap()];
        while let Some(group) = stack.pop() {
            for child in group.children {
                match child {
                    PositionedElement::Text(run) => {
                        texts.insert(run.text);
                    }
                    PositionedElement::Group(inner) => stack.push(inner),
                    _ => {}
                }
            }
        }
        texts
    }

    fn number(value: f64) -> ReferencedCell {
        ReferencedCell::Number {
            value,
            text: value.to_string(),
            format_code: "0.0".to_owned(),
        }
    }

    /// What the cells of the three references of `uncached` hold.
    fn cells(formula: &str) -> Option<Vec<ReferencedCell>> {
        let text = |text: &str| ReferencedCell::Text(text.to_owned());
        Some(match formula {
            "Sheet1!$A$2:$A$4" => vec![text("One"), text("Two"), text("Three")],
            "Sheet1!$B$1" => vec![text("Low")],
            "Sheet1!$C$1" => vec![text("High")],
            "Sheet1!$B$2:$B$4" => vec![number(1.0), number(2.0), number(3.0)],
            "Sheet1!$C$2:$C$4" => vec![number(4.0), number(5.0), number(6.0)],
            _ => return None,
        })
    }

    #[test]
    fn a_reference_without_a_cache_keeps_its_formula_and_is_written_back_without_one() {
        for kind in [ChartKind::Bar, ChartKind::Line, ChartKind::Scatter] {
            let xml = uncached(kind);
            let space = CT_ChartSpace::from_xml(xml.as_bytes()).unwrap();
            assert_eq!(space.to_xml().unwrap(), xml.as_bytes(), "{kind:?}");
            let formulas = space.uncached_formulas();
            assert_eq!(formulas.len(), 5, "{kind:?}: {formulas:?}");
            assert!(
                formulas
                    .iter()
                    .all(|formula| formula.starts_with("Sheet1!"))
            );
        }
    }

    #[test]
    fn a_chart_whose_values_are_not_cached_is_refused_with_the_reference_it_misses() {
        let space = CT_ChartSpace::from_xml(uncached(ChartKind::Bar).as_bytes()).unwrap();
        let mut fonts = FontManager::new_deterministic().unwrap();
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
        };
        let error = render_chart(
            &space,
            bounds,
            &CT_OfficeStyleSheet::office_default(),
            &ColorMap::default(),
            &mut fonts,
        )
        .unwrap_err();
        assert!(
            matches!(&error, ChartError::UncachedReference(formula) if formula.starts_with("Sheet1!")),
            "{error}"
        );
        let error = read_chart_data(uncached(ChartKind::Bar).as_bytes()).unwrap_err();
        assert!(matches!(error, ChartError::UncachedReference(_)), "{error}");
    }

    #[test]
    fn a_chart_is_drawn_from_the_cells_its_references_name() {
        for kind in [ChartKind::Bar, ChartKind::Line, ChartKind::Area] {
            let mut space = CT_ChartSpace::from_xml(uncached(kind).as_bytes()).unwrap();
            space.fill_uncached_references(cells);
            assert!(space.uncached_formulas().is_empty(), "{kind:?}");
            let drawn = texts(&space);
            for text in ["One", "Two", "Three"] {
                assert!(drawn.contains(text), "{kind:?} {text}: {drawn:?}");
            }
            assert!(drawn.contains("Low") && drawn.contains("High"), "{drawn:?}");
        }
    }

    #[test]
    fn a_numeric_reference_over_text_cells_is_a_list_of_labels() {
        // openpyxl writes `numRef` for every category, text ones included.
        let xml = uncached(ChartKind::Bar)
            .replace("<c:cat><c:strRef>", "<c:cat><c:numRef>")
            .replace("</c:strRef></c:cat>", "</c:numRef></c:cat>");
        let mut space = CT_ChartSpace::from_xml(xml.as_bytes()).unwrap();
        assert!(matches!(
            space.chart.plot_area.series().unwrap()[0].categories,
            Some(AxisData::Numeric(_))
        ));
        space.fill_uncached_references(cells);
        assert!(matches!(
            space.chart.plot_area.series().unwrap()[0].categories,
            Some(AxisData::String(_))
        ));
        let drawn = texts(&space);
        for text in ["One", "Two", "Three"] {
            assert!(drawn.contains(text), "{text}: {drawn:?}");
        }
    }

    #[test]
    fn the_cells_of_a_reference_become_points_by_what_they_hold() {
        let mut space = CT_ChartSpace::from_xml(uncached(ChartKind::Bar).as_bytes()).unwrap();
        let blank_in_the_middle = |formula: &str| match formula {
            "Sheet1!$A$2:$A$4" => Some(vec![
                number(10.0),
                ReferencedCell::Blank,
                ReferencedCell::Text("x".to_owned()),
            ]),
            "Sheet1!$B$2:$B$4" => Some(vec![
                number(1.0),
                ReferencedCell::Blank,
                ReferencedCell::Text("n/a".to_owned()),
            ]),
            _ => None,
        };
        space.fill_uncached_references(blank_in_the_middle);
        let series = space.chart.plot_area.series().unwrap();
        let (categories, values) = (series[0].categories.as_ref().unwrap(), &series[0].values);
        // A string reference keeps the text a number cell displays and skips an empty cell.
        let AxisData::String(categories) = categories else {
            panic!("string categories");
        };
        assert_eq!(categories.values, ["10", "x"]);
        // A numeric reference skips an empty cell and reads a text as zero, as Excel plots it.
        assert_eq!(values.values, [1.0, 0.0]);
        assert_eq!(values.format_code, "0.0");
        // The cells that are no points still count, so the points keep their places.
        let written = String::from_utf8(space.to_xml().unwrap()).unwrap();
        assert!(written.contains("<c:ptCount val=\"3\"/>"), "{written}");
        assert!(
            written.contains("<c:pt idx=\"2\"><c:v>0</c:v></c:pt>"),
            "{written}"
        );
        assert!(!written.contains("<c:pt idx=\"1\">"), "{written}");
    }
}
