//! The conditional formats and tables of a sheet, read for the render: the
//! rules with their `dxf`s, the x14 extension (the settings of a data bar or
//! an icon set, and the rules only it holds), and the tables with their
//! style.

use std::collections::{HashMap, HashSet};

use oxoffice_xlsx_oxml::conditional::{
    BarAxis, CfKind, CfRule, CfValue, Cfvo, ColorScale, ConditionalFormat, DataBar, FormulaRule,
    IconSet, Operand, TableInput,
};
use oxoffice_xlsx_oxml::resolved_style::Color;
use oxoffice_xlsx_oxml::table::Table;
use oxoffice_xlsx_oxml::{CellRange, Element};

use crate::style::StyleTable;
use crate::{Result, Worksheet};

fn cfvo(element: &Element) -> Cfvo {
    // The x14 extension writes the value in an `f` child.
    let text = element
        .tag
        .get("val")
        .or_else(|| element.child("f").map(Element::text))
        .unwrap_or_default();
    let number = || oxoffice_xlsx_oxml::parse_f64(&text);
    let value = match element.tag.get("type").unwrap_or_default().as_str() {
        "min" | "autoMin" => CfValue::Min,
        "max" | "autoMax" => CfValue::Max,
        // A percent with no value is 0; one that is not a number is a formula.
        "percent" => number().map_or_else(
            || percent(&text, CfValue::Percent, CfValue::PercentFormula),
            CfValue::Percent,
        ),
        "percentile" => number().map_or_else(
            || percent(&text, CfValue::Percentile, CfValue::PercentileFormula),
            CfValue::Percentile,
        ),
        "formula" => number().map_or_else(|| CfValue::Formula(text.clone()), CfValue::Number),
        _ => number().map_or_else(|| CfValue::Formula(text.clone()), CfValue::Number),
    };
    Cfvo {
        value,
        gte: element.tag.bool("gte").unwrap_or(true),
    }
}

fn percent(text: &str, number: fn(f64) -> CfValue, formula: fn(String) -> CfValue) -> CfValue {
    if text.trim().is_empty() {
        number(0.0)
    } else {
        formula(text.to_owned())
    }
}

fn operand(formula: &str) -> Option<Operand> {
    let formula = formula.trim();
    if let Some(inner) = formula
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return Some(Operand::Text(inner.replace("\"\"", "\"")));
    }
    oxoffice_xlsx_oxml::parse_f64(formula).map(Operand::Number)
}

fn bar_color(table: &StyleTable, element: Option<&Element>) -> Option<Color> {
    table.color(element)
}

impl Worksheet<'_> {
    /// The conditional formats of the sheet, with the x14 extension of its
    /// data bars merged in.
    pub(crate) fn render_conditional_formats(&self) -> Result<Vec<ConditionalFormat>> {
        let (xml, index) = self.index()?;
        let table = self.workbook.style_table()?;
        // The x14 rules by id, and every one with its ranges: a rule no main
        // rule points to is a rule of the x14 extension alone.
        let mut x14: HashMap<String, Element> = HashMap::new();
        let mut x14_rules: Vec<(Option<String>, Vec<CellRange>, Element)> = Vec::new();
        if let Some(extensions) = index.child("extLst")
            && let Ok(list) = Element::parse(&xml[extensions.range.clone()])
        {
            for ext in list.elements_named("ext") {
                for group in ext.elements_named("conditionalFormattings") {
                    for format in group.elements_named("conditionalFormatting") {
                        let ranges = format
                            .child("sqref")
                            .map(Element::text)
                            .unwrap_or_default()
                            .split_whitespace()
                            .filter_map(CellRange::parse)
                            .collect::<Vec<_>>();
                        for rule in format.elements_named("cfRule") {
                            let id = rule.tag.get("id");
                            if let Some(id) = &id {
                                x14.insert(id.clone(), rule.clone());
                            }
                            x14_rules.push((id, ranges.clone(), rule.clone()));
                        }
                    }
                }
            }
        }
        let mut used: HashSet<String> = HashSet::new();
        let mut formats = Vec::new();
        for child in index
            .children
            .iter()
            .filter(|child| child.name == "conditionalFormatting")
        {
            let Ok(element) = Element::parse(&xml[child.range.clone()]) else {
                continue;
            };
            let ranges: Vec<CellRange> = element
                .tag
                .get("sqref")
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(CellRange::parse)
                .collect();
            let mut rules = Vec::new();
            for rule in element.elements_named("cfRule") {
                let id = rule
                    .child("extLst")
                    .and_then(|list| list.child("ext"))
                    .and_then(|ext| ext.child("id"))
                    .map(Element::text);
                let extension = id.as_ref().and_then(|id| x14.get(id));
                used.extend(id.filter(|_| extension.is_some()));
                rules.push(read_rule(table, rule, extension));
            }
            if !ranges.is_empty() {
                formats.push(ConditionalFormat { ranges, rules });
            }
        }
        // A rule only the extension holds (Excel writes a rule over another
        // sheet so) comes after the main ones and is read like them. Its
        // priority shares the numbering of the main rules, so the layout
        // orders both together; at the same number the main rule goes first.
        for (id, ranges, rule) in x14_rules {
            if ranges.is_empty() || id.is_some_and(|id| used.contains(&id)) {
                continue;
            }
            formats.push(ConditionalFormat {
                ranges,
                rules: vec![read_x14_rule(table, &rule)],
            });
        }
        Ok(formats)
    }

    /// The tables of the sheet with a style.
    pub(crate) fn render_tables(&self) -> Result<Vec<TableInput>> {
        let Some(parts) = self.render_child("tableParts")? else {
            return Ok(Vec::new());
        };
        let relationships = self.workbook.package.get_part_rels(&self.entry().part);
        let mut tables = Vec::new();
        for part in parts.elements_named("tablePart") {
            let Some(id) = part.tag.get_prefixed("id") else {
                continue;
            };
            let Some(relationship) = relationships.and_then(|rels| rels.get_by_id(&id)) else {
                continue;
            };
            let target = oxoffice_opc::OpcPackage::resolve_rel_target(
                &self.entry().part,
                &relationship.target,
            );
            let Some(bytes) = self.workbook.package.get_part_shared(&target) else {
                continue;
            };
            let Ok(table) = Table::parse(bytes.clone()) else {
                continue;
            };
            if let (Some(range), Some(style)) = (table.range(), table.style_info()) {
                tables.push(TableInput {
                    range,
                    style,
                    header_rows: table.header_row_count(),
                    totals_rows: table.totals_row_count(),
                });
            }
        }
        Ok(tables)
    }
}

/// A rule only the x14 extension holds: the same attributes and settings as a
/// main rule, the formulas in `xm:f`, the format in place (`x14:dxf`).
fn read_x14_rule(table: &StyleTable, rule: &Element) -> CfRule {
    let kind_name = rule.tag.get("type").unwrap_or_default();
    let mut read = read_rule(table, rule, None);
    match (kind_name.as_str(), &read.kind) {
        // Excel writes the test of these as a formula (over another sheet it
        // is the only place the text is), and the formula is what it applies.
        (
            "containsText" | "notContainsText" | "beginsWith" | "endsWith" | "containsBlanks"
            | "notContainsBlanks" | "containsErrors" | "notContainsErrors",
            _,
        ) => {
            if let Some(test) = rule.child("f") {
                read.kind = CfKind::Formula(FormulaRule {
                    kind: kind_name,
                    operator: None,
                    formulas: vec![test.text()],
                });
            }
        }
        // The fill colour of a bar is in the main rule, which this one has not.
        ("dataBar", CfKind::NeedsFormulas(_)) => {
            read.kind = CfKind::NeedsFormulas(
                "dataBar: it is only in the x14 extension, which holds no fill colour".to_owned(),
            );
        }
        _ => {}
    }
    read
}

fn read_rule(table: &StyleTable, rule: &Element, extension: Option<&Element>) -> CfRule {
    let tag = &rule.tag;
    let kind_name = tag.get("type").unwrap_or_default();
    // A main rule writes its formulas in `formula`, an x14 rule in `xm:f`.
    let formulas: Vec<String> = rule
        .elements_named("formula")
        .chain(rule.elements_named("f"))
        .map(Element::text)
        .collect();
    let needs = || CfKind::NeedsFormulas(kind_name.clone());
    let kind = match kind_name.as_str() {
        "cellIs" => {
            let operator = tag.get("operator").unwrap_or_default();
            let operands: Vec<Operand> = formulas.iter().filter_map(|f| operand(f)).collect();
            if operands.len() == formulas.len() && !operands.is_empty() {
                CfKind::CellIs { operator, operands }
            } else if formulas.is_empty() {
                needs()
            } else {
                // A reference or a calculation for an operand: the facade
                // calculates the rule.
                CfKind::Formula(FormulaRule {
                    kind: kind_name.clone(),
                    operator: Some(operator),
                    formulas,
                })
            }
        }
        "expression" | "timePeriod" if !formulas.is_empty() => CfKind::Formula(FormulaRule {
            kind: kind_name.clone(),
            operator: None,
            formulas,
        }),
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" => CfKind::Text {
            operator: kind_name.clone(),
            text: tag.get("text").unwrap_or_default(),
        },
        "containsBlanks" => CfKind::Blanks(true),
        "notContainsBlanks" => CfKind::Blanks(false),
        "containsErrors" => CfKind::Errors(true),
        "notContainsErrors" => CfKind::Errors(false),
        "duplicateValues" => CfKind::Duplicates(true),
        "uniqueValues" => CfKind::Duplicates(false),
        "top10" => CfKind::Top {
            rank: tag.u32("rank").unwrap_or(10),
            bottom: tag.bool("bottom").unwrap_or(false),
            percent: tag.bool("percent").unwrap_or(false),
        },
        "aboveAverage" => CfKind::Average {
            above: tag.bool("aboveAverage").unwrap_or(true),
            equal: tag.bool("equalAverage").unwrap_or(false),
            std_dev: tag.u32("stdDev").unwrap_or(0),
        },
        "colorScale" => {
            let scale = rule.child("colorScale");
            let values: Vec<Cfvo> = scale
                .map(|scale| scale.elements_named("cfvo").map(cfvo).collect())
                .unwrap_or_default();
            let colors: Vec<Color> = scale
                .map(|scale| {
                    scale
                        .elements_named("color")
                        .filter_map(|color| table.color(Some(color)))
                        .collect()
                })
                .unwrap_or_default();
            if values.len() == colors.len() && (2..=3).contains(&values.len()) {
                CfKind::ColorScale(ColorScale { values, colors })
            } else {
                needs()
            }
        }
        "dataBar" => match rule.child("dataBar") {
            Some(bar) => read_bar(table, bar, extension),
            None => needs(),
        },
        "iconSet" => match rule.child("iconSet") {
            Some(set) => icon_set(set, extension.and_then(|rule| rule.child("iconSet"))),
            None => needs(),
        },
        _ => needs(),
    };
    CfRule {
        kind,
        priority: i64::from(tag.u32("priority").unwrap_or(u32::MAX)),
        stop_if_true: tag.bool("stopIfTrue").unwrap_or(false),
        // An x14 rule may carry its format in place, as an `x14:dxf`.
        dxf: tag
            .u32("dxfId")
            .and_then(|id| table.dxf(id))
            .cloned()
            .or_else(|| rule.child("dxf").and_then(|dxf| table.dxf_of(dxf))),
    }
}

/// An icon set, with the thresholds of its x14 pair when it has one.
fn icon_set(set: &Element, pair: Option<&Element>) -> CfKind {
    // Icons chosen one by one (`custom`, in the rule or in its x14 pair, which
    // is where Excel writes them) are not drawn: said.
    if [Some(set), pair]
        .into_iter()
        .flatten()
        .any(|set| set.tag.bool("custom").unwrap_or(false))
    {
        return CfKind::NeedsFormulas(
            "iconSet: its icons are chosen one by one, which the render does not draw".to_owned(),
        );
    }
    let mut values: Vec<Cfvo> = set.elements_named("cfvo").map(cfvo).collect();
    // The thresholds the extension holds (a cell of another sheet is one) are
    // the ones Excel applies, when they are as many.
    let pair_values: Vec<Cfvo> = pair
        .map(|pair| pair.elements_named("cfvo").map(cfvo).collect())
        .unwrap_or_default();
    if !pair_values.is_empty() && pair_values.len() == values.len() {
        values = pair_values;
    }
    CfKind::IconSet(IconSet {
        name: set
            .tag
            .get("iconSet")
            .unwrap_or_else(|| "3TrafficLights1".to_owned()),
        values,
        reverse: set.tag.bool("reverse").unwrap_or(false),
        show_value: set.tag.bool("showValue").unwrap_or(true),
    })
}

fn read_bar(table: &StyleTable, bar: &Element, extension: Option<&Element>) -> CfKind {
    let values: Vec<Cfvo> = bar.elements_named("cfvo").map(cfvo).collect();
    let (Some(min), Some(max)) = (values.first().cloned(), values.get(1).cloned()) else {
        return CfKind::NeedsFormulas("dataBar".to_owned());
    };
    let Some(color) = table.color(bar.child("color")) else {
        return CfKind::NeedsFormulas("dataBar".to_owned());
    };
    let x = extension.and_then(|rule| rule.child("dataBar"));
    let attribute = |name: &str| x.and_then(|x| x.tag.f64(name));
    let flag = |name: &str, default: bool| x.and_then(|x| x.tag.bool(name)).unwrap_or(default);
    let paint = |name: &str| bar_color(table, x.and_then(|x| x.child(name)));
    // The x14 extension has the better values of the range when it has them.
    let x_values: Vec<Cfvo> = x
        .map(|x| x.elements_named("cfvo").map(cfvo).collect())
        .unwrap_or_default();
    let (min, max) = match (x_values.first(), x_values.get(1)) {
        (Some(min), Some(max)) => (min.clone(), max.clone()),
        _ => (min, max),
    };
    let border =
        flag("border", false).then(|| paint("borderColor").unwrap_or_else(|| color.clone()));
    let same_negative = flag("negativeBarColorSameAsPositive", false);
    let negative_fill = if same_negative {
        None
    } else {
        paint("negativeFillColor")
    };
    let negative_border = if flag("negativeBarBorderColorSameAsPositive", true) {
        border.clone()
    } else {
        paint("negativeBorderColor")
    };
    let axis = match x.and_then(|x| x.tag.get("axisPosition")).as_deref() {
        Some("middle") => BarAxis::Middle,
        Some("none") => BarAxis::None,
        _ => BarAxis::Automatic,
    };
    CfKind::DataBar(Box::new(DataBar {
        min,
        max,
        color,
        min_length: attribute("minLength")
            .or_else(|| bar.tag.f64("minLength"))
            .unwrap_or(10.0),
        max_length: attribute("maxLength")
            .or_else(|| bar.tag.f64("maxLength"))
            .unwrap_or(90.0),
        show_value: bar.tag.bool("showValue").unwrap_or(true),
        gradient: flag("gradient", true),
        border,
        negative_fill,
        negative_border,
        axis,
        axis_color: paint("axisColor"),
        right_to_left: x
            .and_then(|x| x.tag.get("direction"))
            .is_some_and(|direction| direction == "rightToLeft"),
    }))
}

#[cfg(test)]
mod tests {
    use crate::Workbook;
    use oxoffice_xlsx_oxml::conditional::{CfKind, CfValue};

    fn corpus(path: &str) -> Workbook {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/files/");
        Workbook::from_bytes(&std::fs::read(format!("{root}{path}")).unwrap()).unwrap()
    }

    #[test]
    fn rules_bars_icon_sets_and_the_tables_of_a_sheet_are_read_with_their_extensions() {
        let formats = corpus("authored/render-formats.xlsx");
        let rules = formats
            .sheet("Rules")
            .unwrap()
            .render_conditional_formats()
            .unwrap();
        // Five of the ranges have rules; A2:A21 holds three.
        let first = rules
            .iter()
            .find(|format| format.ranges[0].to_string() == "A2:A21")
            .unwrap();
        assert_eq!(first.rules.len(), 3);
        assert!(first.rules.iter().all(|rule| rule.dxf.is_some()));
        assert!(first.rules.iter().any(|rule| rule.stop_if_true));
        assert!(matches!(
            &first.rules[0].kind,
            CfKind::CellIs { operator, .. } if operator == "greaterThan"
        ));
        let bars = formats
            .sheet("Scales and bars")
            .unwrap()
            .render_conditional_formats()
            .unwrap();
        // The bar of E1:E12 is solid, bordered, with its negative colour and axis from x14.
        let solid = bars
            .iter()
            .flat_map(|format| &format.rules)
            .find_map(|rule| match &rule.kind {
                CfKind::DataBar(bar) if !bar.gradient && !bar.show_value => Some(bar),
                _ => None,
            })
            .expect("the solid bar without its value");
        assert!(solid.negative_fill.is_some() && solid.border.is_some());
        let right_to_left = bars
            .iter()
            .flat_map(|format| &format.rules)
            .any(|rule| matches!(&rule.kind, CfKind::DataBar(bar) if bar.right_to_left && bar.max.value == CfValue::Number(200.0)));
        assert!(right_to_left);
        // Each bar's x14 rule is the settings of a main rule, not a rule of its own.
        assert!(
            bars.iter()
                .flat_map(|format| &format.rules)
                .all(|rule| !matches!(rule.kind, CfKind::NeedsFormulas(_)))
        );
        assert_eq!(bars.iter().flat_map(|format| &format.rules).count(), 6);
        let budget = corpus("authored/budget.xlsx");
        let tables = budget.sheet("Ledger").map_or_else(
            || {
                budget
                    .sheets()
                    .flat_map(|sheet| sheet.render_tables().unwrap())
                    .collect()
            },
            |sheet| sheet.render_tables().unwrap(),
        );
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].style.name, "TableStyleMedium2");
        assert_eq!((tables[0].header_rows, tables[0].totals_rows), (1, 1));
    }
}
