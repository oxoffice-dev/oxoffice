//! The 60 built-in table styles (Light 1 to 21, Medium 1 to 28, Dark 1 to 11).
//! A workbook does not carry them: Excel knows them by name. Their definitions
//! are the ones Excel writes for them (ECMA-376 Part 1's
//! `presetTableStyles.xml`, here Apache POI's copy, Apache-2.0, see NOTICE),
//! generated into `data/table_styles.tsv` by `data/table_styles.py`: for each
//! style the `dxf` of each part (whole table, header and totals row, first and
//! last column, row and column stripes) with its theme colours and tints.

use std::sync::OnceLock;

use oxoffice_xlsx_oxml::conditional::{Dxf, TableElement, TableStyleDef};
use oxoffice_xlsx_oxml::resolved_style::{BorderSide, Color, Fill};

use crate::style::StyleTable;

const TABLE: &str = include_str!("../data/table_styles.tsv");

/// One line of the table: a style's part and the properties of its `dxf`.
struct Line {
    style: &'static str,
    element: TableElement,
    properties: Vec<(&'static str, &'static str)>,
}

fn lines() -> &'static [Line] {
    static LINES: OnceLock<Vec<Line>> = OnceLock::new();
    LINES.get_or_init(|| {
        TABLE
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let style = fields.next()?;
                let element = match fields.next()? {
                    "wholeTable" => TableElement::WholeTable,
                    "headerRow" => TableElement::HeaderRow,
                    "totalRow" => TableElement::TotalRow,
                    "firstColumn" => TableElement::FirstColumn,
                    "lastColumn" => TableElement::LastColumn,
                    "firstRowStripe" => TableElement::FirstRowStripe,
                    "secondRowStripe" => TableElement::SecondRowStripe,
                    "firstColumnStripe" => TableElement::FirstColumnStripe,
                    "secondColumnStripe" => TableElement::SecondColumnStripe,
                    _ => return None,
                };
                let properties = fields
                    .next()?
                    .split(';')
                    .filter_map(|property| property.split_once('='))
                    .collect();
                Some(Line {
                    style,
                    element,
                    properties,
                })
            })
            .collect()
    })
}

/// `t4:0.4000` (theme colour 4, tint 0.4) as a colour of the workbook.
fn color(text: &str, table: &StyleTable) -> Option<Color> {
    let (theme, tint) = text.strip_prefix('t')?.split_once(':').map_or_else(
        || (text.strip_prefix('t').unwrap_or_default(), "0"),
        |(theme, tint)| (theme, tint),
    );
    table.theme_color(theme.parse().ok()?, tint.parse().ok()?)
}

fn dxf_of(properties: &[(&str, &str)], table: &StyleTable) -> Dxf {
    let mut dxf = Dxf::default();
    let line = |value: &str| -> Option<BorderSide> {
        let (style, rest) = value.split_once(':')?;
        Some(BorderSide {
            style: style.to_owned(),
            color: color(rest, table),
        })
    };
    for (key, value) in properties {
        match *key {
            "bold" => dxf.bold = Some(*value == "1"),
            "fc" => dxf.font_color = color(value, table),
            "fill" => {
                dxf.fill = color(value, table).map(|color| Fill::Pattern {
                    pattern: "solid".to_owned(),
                    foreground: Some(color),
                    background: None,
                });
            }
            "l" => dxf.left = line(value),
            "r" => dxf.right = line(value),
            "t" => dxf.top = line(value),
            "b" => dxf.bottom = line(value),
            "v" => dxf.vertical = line(value),
            "h" => dxf.horizontal = line(value),
            _ => {}
        }
    }
    dxf
}

/// The built-in style `name` (`TableStyleMedium2`), with the theme colours of
/// the workbook; `None` for a name that is not one of the 60.
pub(crate) fn builtin(name: &str, table: &StyleTable) -> Option<TableStyleDef> {
    let elements: Vec<(TableElement, Dxf)> = lines()
        .iter()
        .filter(|line| line.style == name)
        .map(|line| (line.element.clone(), dxf_of(&line.properties, table)))
        .collect();
    (!elements.is_empty()).then(|| TableStyleDef {
        name: name.to_owned(),
        elements,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_the_sixty_styles_with_the_parts_excel_defines() {
        let mut names: Vec<&str> = lines().iter().map(|line| line.style).collect();
        names.dedup();
        assert_eq!(names.len(), 60);
        let count = |prefix: &str| names.iter().filter(|name| name.starts_with(prefix)).count();
        assert_eq!(
            (
                count("TableStyleLight"),
                count("TableStyleMedium"),
                count("TableStyleDark")
            ),
            (21, 28, 11)
        );
        // Every style has a whole table, a header and a totals row.
        for name in names {
            for kind in [
                TableElement::WholeTable,
                TableElement::HeaderRow,
                TableElement::TotalRow,
            ] {
                assert!(
                    lines()
                        .iter()
                        .any(|line| line.style == name && line.element == kind),
                    "{name} {kind:?}"
                );
            }
        }
    }

    /// The styles as `budget`'s own export shows them: TableStyleMedium2 is
    /// a header of the first accent (4F81BD), stripes at 80 % tint (DCE6F1),
    /// thin lines at 40 % (95B3D7) and a double line over the totals; the
    /// default of openpyxl and XlsxWriter, Medium 9, has no lines but white
    /// ones between the cells and a thick one under the header.
    #[test]
    fn medium_2_and_medium_9_have_the_colours_and_lines_of_their_definitions() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/files/");
        let workbook = crate::Workbook::from_bytes(
            &std::fs::read(format!("{root}authored/budget.xlsx")).unwrap(),
        )
        .unwrap();
        let styles = workbook.style_table().unwrap();
        let rgb = |color: &Option<Color>| color.as_ref().and_then(|color| color.rgb.clone());
        let part = |style: &TableStyleDef, kind: TableElement| -> Dxf {
            style
                .elements
                .iter()
                .find(|(element, _)| *element == kind)
                .map(|(_, dxf)| dxf.clone())
                .unwrap()
        };
        // Colours within a unit of a channel: Excel rounds a tint in integers.
        let near = |got: Option<String>, want: &str| {
            let got = got.expect("a colour");
            (0..3).all(|at| {
                let channel = |hex: &str| {
                    i32::from(u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).unwrap())
                };
                (channel(&got) - channel(want)).abs() <= 1
            })
        };
        let fill = |dxf: &Dxf| match &dxf.fill {
            Some(Fill::Pattern { foreground, .. }) => rgb(foreground),
            _ => None,
        };
        let medium_2 = builtin("TableStyleMedium2", styles).unwrap();
        assert!(near(
            fill(&part(&medium_2, TableElement::HeaderRow)),
            "4F81BD"
        ));
        assert!(near(
            fill(&part(&medium_2, TableElement::FirstRowStripe)),
            "DCE6F1"
        ));
        let whole = part(&medium_2, TableElement::WholeTable);
        assert!(near(rgb(&whole.top.as_ref().unwrap().color), "95B3D7"));
        assert!(whole.vertical.is_none() && whole.horizontal.is_some());
        let total = part(&medium_2, TableElement::TotalRow);
        assert_eq!(total.top.as_ref().unwrap().style, "double");
        assert!(near(rgb(&total.top.unwrap().color), "4F81BD"));
        let medium_9 = builtin("TableStyleMedium9", styles).unwrap();
        let whole = part(&medium_9, TableElement::WholeTable);
        assert!(near(fill(&whole), "DCE6F1"));
        assert!(whole.vertical.is_some() && whole.horizontal.is_some() && whole.left.is_none());
        let header = part(&medium_9, TableElement::HeaderRow);
        assert_eq!(header.bottom.as_ref().unwrap().style, "thick");
        assert_eq!(header.bold, Some(true));
        assert!(builtin("TableStyleNoSuch", styles).is_none());
    }
}
