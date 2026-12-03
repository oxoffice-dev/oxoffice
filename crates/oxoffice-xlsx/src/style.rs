//! The style of a cell, resolved: its `cellXfs` record with the font, fill,
//! border and number format it points to, colours resolved to RGB through
//! the theme and the indexed palette.
//!
//! The record gives everything (Excel writes complete records); its
//! `apply*` attributes are not read. A missing `s` or one out of range is
//! record 0. A font that leaves out its name, size or colour (Google's
//! fonts without `sz`) takes it from font 0.
//!
//! The theme is read by `oxoffice-drawing`, Strict ones included; a colour
//! of its scheme is its `srgbClr`, transforms applied, or the `lastClr` of
//! its `sysClr`.

use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_drawing::color::{
    ColorChoice, RgbColor, ThemeColorSlot, apply_color_transforms, apply_hls_tint,
};
use oxoffice_drawing::theme::CT_OfficeStyleSheet;
use oxoffice_numfmt::{DateKind, Locale, NumberFormat, builtin_code, follows_locale};
use oxoffice_xlsx_oxml::Element;
use oxoffice_xlsx_oxml::conditional::{Dxf, TableElement, TableStyleDef};
use oxoffice_xlsx_oxml::resolved_style::{
    Alignment, Border, BorderSide, Color, ColorSource, Fill, Font, GradientStop, Protection,
    ResolvedStyle,
};
use oxoffice_xlsx_oxml::styles::{StyleList, StylesXml, Xf};
use oxoffice_xlsx_oxml::xstring;

/// The cell formats of a workbook, each resolved once, and what resolves
/// the ones an edit appends.
#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "render"), allow(dead_code))]
pub(crate) struct StyleTable {
    formats: Vec<CellFormat>,
    palette: Option<Palette>,
    /// The differential formats of the file, by index.
    dxfs: Vec<Dxf>,
    /// The table styles the file defines.
    table_styles: Vec<TableStyleDef>,
}

/// A cell format: its style and its number format read.
#[derive(Clone, Debug)]
pub(crate) struct CellFormat {
    pub style: Arc<ResolvedStyle>,
    pub format: NumberFormat,
    pub date_kind: Option<DateKind>,
}

impl StyleTable {
    /// The cell formats of `styles` (none for a workbook without a styles
    /// part), colours resolved through `theme`.
    pub(crate) fn build(styles: Option<&StylesXml>, theme: &ThemeColors) -> Self {
        let Some(styles) = styles else {
            return StyleTable {
                formats: vec![CellFormat::new(default_style())],
                palette: None,
                dxfs: Vec::new(),
                table_styles: Vec::new(),
            };
        };
        let palette = Palette::new(styles, theme);
        let resolver = Resolver::new(styles, &palette);
        let mut formats: Vec<CellFormat> = styles
            .cell_xfs()
            .map(|xf| CellFormat::new(resolver.style(xf)))
            .collect();
        if formats.is_empty() {
            formats.push(CellFormat::new(default_style()));
        }
        let dxfs: Vec<Dxf> = styles.dxfs().map(|dxf| palette.dxf(dxf)).collect();
        let table_styles = styles
            .table_styles()
            .map(|list| {
                list.elements_named("tableStyle")
                    .map(|style| TableStyleDef {
                        name: style.tag.get("name").unwrap_or_default(),
                        elements: style
                            .elements_named("tableStyleElement")
                            .filter_map(|element| {
                                let kind = match element.tag.get("type")?.as_str() {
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
                                let dxf = dxfs.get(element.tag.u32("dxfId")? as usize)?.clone();
                                Some((kind, dxf))
                            })
                            .collect(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        StyleTable {
            formats,
            palette: Some(palette),
            dxfs,
            table_styles,
        }
    }

    /// A `CT_Color` element, resolved.
    pub(crate) fn color(&self, element: Option<&Element>) -> Option<Color> {
        self.palette.as_ref()?.color(element)
    }

    /// A theme colour of the workbook with a tint, as a style colour.
    #[cfg_attr(not(feature = "render"), allow(dead_code))]
    pub(crate) fn theme_color(&self, index: u32, tint: f64) -> Option<Color> {
        let palette = self.palette.as_ref()?;
        let base = palette.theme.get(index as usize).copied().flatten()?;
        Some(Color {
            rgb: Some(apply_hls_tint(base, tint).to_string()),
            source: ColorSource::Theme(index),
            tint,
        })
    }

    /// The differential format `index`.
    #[cfg_attr(not(feature = "render"), allow(dead_code))]
    pub(crate) fn dxf(&self, index: u32) -> Option<&Dxf> {
        self.dxfs.get(index as usize)
    }

    /// A `dxf` written in place, as the x14 conditional formats do (`x14:dxf`).
    #[cfg_attr(not(feature = "render"), allow(dead_code))]
    pub(crate) fn dxf_of(&self, element: &Element) -> Option<Dxf> {
        Some(self.palette.as_ref()?.dxf(element))
    }

    /// The table styles the file defines.
    #[cfg_attr(not(feature = "render"), allow(dead_code))]
    pub(crate) fn table_styles(&self) -> &[TableStyleDef] {
        &self.table_styles
    }

    /// The cell format of record `s`: record 0 when out of range.
    pub(crate) fn get(&self, s: u32) -> &CellFormat {
        self.formats.get(s as usize).unwrap_or(&self.formats[0])
    }

    /// The font of a rich text run: the cell's `base` font, the properties
    /// the run's `rPr` names over it. A run's `rPr` is a font of its own
    /// (what it leaves out is not set), except its name, size and colour.
    #[cfg_attr(not(feature = "render"), allow(dead_code))]
    pub(crate) fn run_font(&self, properties: &Element, base: &Font) -> Font {
        let flag = |name: &str| {
            properties
                .child(name)
                .is_some_and(|element| element.tag.bool("val").unwrap_or(true))
        };
        let value = |name: &str| properties.child(name)?.tag.get("val");
        Font {
            name: value("rFont").or_else(|| base.name.clone()),
            size: value("sz")
                .as_deref()
                .and_then(oxoffice_xlsx_oxml::parse_f64)
                .or(base.size),
            bold: flag("b"),
            italic: flag("i"),
            underline: properties
                .child("u")
                .map(|u| u.tag.get("val").unwrap_or_else(|| "single".to_owned()))
                .filter(|underline| underline != "none"),
            strike: flag("strike"),
            vertical_align: value("vertAlign").filter(|align| align != "baseline"),
            color: properties
                .child("color")
                .and_then(|color| self.palette.as_ref()?.color(Some(color)))
                .or_else(|| base.color.clone()),
        }
    }

    /// The workbook's indexed colours as `RRGGBB`, the file's own or the
    /// default ones.
    #[cfg_attr(not(feature = "render"), allow(dead_code))]
    pub(crate) fn indexed_colors(&self) -> Vec<String> {
        match &self.palette {
            Some(palette) => palette.indexed.iter().map(ToString::to_string).collect(),
            None => INDEXED_COLORS.iter().map(|hex| (*hex).to_owned()).collect(),
        }
    }

    /// Reads the number format `id` an edit appended with `code`.
    pub(crate) fn add_number_format(&mut self, id: u32, code: &str) {
        if let Some(palette) = &mut self.palette {
            palette
                .number_formats
                .entry(id)
                .or_insert_with(|| code.to_owned());
        }
    }

    /// Resolves cell format `index`, which an edit appended to `styles`.
    pub(crate) fn add_format(&mut self, styles: &StylesXml, index: usize) {
        let Some(palette) = &self.palette else {
            return;
        };
        let Some(xf) = styles.list(StyleList::CellXfs).get(index).map(Xf) else {
            return;
        };
        let format = CellFormat::new(Resolver::new(styles, palette).style(xf));
        match self.formats.get_mut(index) {
            // A part without cell formats read as record 0 the default one.
            Some(slot) => *slot = format,
            None => self.formats.push(format),
        }
    }
}

impl CellFormat {
    fn new(style: ResolvedStyle) -> Self {
        // Excel shows a code it cannot read as General.
        let format =
            NumberFormat::parse(&style.number_format).unwrap_or_else(|_| NumberFormat::general());
        CellFormat {
            date_kind: format.date_kind(),
            format,
            style: Arc::new(style),
        }
    }
}

/// The style of a workbook without styles.
fn default_style() -> ResolvedStyle {
    ResolvedStyle::default()
}

/// The default indexed palette (ECMA-376 Part 1, 18.8.27), indexes 0 to 63.
const INDEXED_COLORS: [&str; 64] = [
    "000000", "FFFFFF", "FF0000", "00FF00", "0000FF", "FFFF00", "FF00FF", "00FFFF", "000000",
    "FFFFFF", "FF0000", "00FF00", "0000FF", "FFFF00", "FF00FF", "00FFFF", "800000", "008000",
    "000080", "808000", "800080", "008080", "C0C0C0", "808080", "9999FF", "993366", "FFFFCC",
    "CCFFFF", "660066", "FF8080", "0066CC", "CCCCFF", "000080", "FF00FF", "FFFF00", "00FFFF",
    "800080", "800000", "008080", "0000FF", "00CCFF", "CCFFFF", "CCFFCC", "FFFF99", "99CCFF",
    "FF99CC", "CC99FF", "FFCC99", "3366FF", "33CCCC", "99CC00", "FFCC00", "FF9900", "FF6600",
    "666699", "969696", "003366", "339966", "003300", "333300", "993300", "993366", "333399",
    "333333",
];

/// The colours of a theme's colour scheme, by Excel's theme index: light 1
/// first, then dark 1, light 2, dark 2, the six accents and the two links.
pub(crate) type ThemeColors = [Option<RgbColor>; 12];

const THEME_SLOTS: [ThemeColorSlot; 12] = [
    ThemeColorSlot::Light1,
    ThemeColorSlot::Dark1,
    ThemeColorSlot::Light2,
    ThemeColorSlot::Dark2,
    ThemeColorSlot::Accent1,
    ThemeColorSlot::Accent2,
    ThemeColorSlot::Accent3,
    ThemeColorSlot::Accent4,
    ThemeColorSlot::Accent5,
    ThemeColorSlot::Accent6,
    ThemeColorSlot::Hyperlink,
    ThemeColorSlot::FollowedHyperlink,
];

/// The colour scheme of a theme part; a colour it gives otherwise than as
/// RGB or a system colour with its last value stays unresolved.
pub(crate) fn theme_colors(xml: &[u8]) -> Result<ThemeColors, String> {
    let theme = CT_OfficeStyleSheet::from_xml(xml).map_err(|error| error.to_string())?;
    let scheme = &theme.theme_elements.color_scheme;
    Ok(THEME_SLOTS.map(|slot| match scheme.color(slot) {
        ColorChoice::Srgb {
            value, transforms, ..
        } => {
            let resolved = apply_color_transforms(*value, transforms);
            Some(RgbColor::new(resolved.red, resolved.green, resolved.blue))
        }
        ColorChoice::System { last_color, .. } => *last_color,
        _ => None,
    }))
}

/// What resolves colours, style names and number format codes in one
/// styles part: read once, kept to resolve the records an edit appends.
#[derive(Clone, Debug)]
struct Palette {
    theme: ThemeColors,
    indexed: Vec<RgbColor>,
    /// The name of the first cell style of each cell style format.
    style_names: HashMap<u32, String>,
    /// The cell style format of the default cell style (`builtinId` 0, else
    /// the first), whatever its name says.
    default_style_xf: u32,
    /// The file's own number format codes, the first of each id.
    number_formats: HashMap<u32, String>,
}

impl Palette {
    fn new(styles: &StylesXml, theme: &ThemeColors) -> Self {
        let own: Vec<RgbColor> = styles
            .colors()
            .and_then(|colors| colors.child("indexedColors"))
            .map(|indexed| {
                indexed
                    .elements_named("rgbColor")
                    .filter_map(|color| parse_rgb(&color.tag.get("rgb")?))
                    .collect()
            })
            .unwrap_or_default();
        let indexed = if own.is_empty() {
            INDEXED_COLORS
                .iter()
                .map(|hex| RgbColor::parse(hex).expect("a palette colour"))
                .collect()
        } else {
            own
        };
        let mut style_names = HashMap::new();
        for style in styles.cell_styles() {
            style_names
                .entry(style.xf_id())
                .or_insert_with(|| xstring::decode(&style.name()).into_owned());
        }
        let default_style_xf = styles
            .cell_styles()
            .find(|style| style.builtin_id() == Some(0))
            .map_or(0, |style| style.xf_id());
        let mut number_formats = HashMap::new();
        for format in styles.num_fmts() {
            if let Some(id) = format.id() {
                number_formats
                    .entry(id)
                    .or_insert_with(|| xstring::decode(&format.code()).into_owned());
            }
        }
        Palette {
            theme: *theme,
            indexed,
            style_names,
            default_style_xf,
            number_formats,
        }
    }
}

impl Palette {
    /// A `dxf`: what it sets of the font, number format, fill and borders. A
    /// solid pattern in a `dxf` is its `bgColor` (the quirk of Excel).
    fn dxf(&self, element: &Element) -> Dxf {
        let mut dxf = Dxf::default();
        if let Some(font) = element.child("font") {
            let flag = |name: &str| {
                font.child(name)
                    .map(|child| child.tag.bool("val").unwrap_or(true))
            };
            dxf.bold = flag("b");
            dxf.italic = flag("i");
            dxf.strike = flag("strike");
            dxf.underline = font.child("u").map(|u| {
                Some(u.tag.get("val").unwrap_or_else(|| "single".to_owned()))
                    .filter(|value| value != "none")
            });
            dxf.font_color = self.color(font.child("color"));
        }
        if let Some(format) = element.child("numFmt") {
            dxf.number_format = format
                .tag
                .get("formatCode")
                .map(|code| xstring::decode(&code).into_owned())
                .or_else(|| {
                    builtin_code(format.tag.u32("numFmtId")?, Locale::EnUs).map(str::to_owned)
                });
        }
        if let Some(pattern) = element
            .child("fill")
            .and_then(|fill| fill.child("patternFill"))
        {
            let kind = pattern
                .tag
                .get("patternType")
                .unwrap_or_else(|| "solid".to_owned());
            let foreground = self.color(pattern.child("fgColor"));
            let background = self.color(pattern.child("bgColor"));
            dxf.fill = Some(if kind == "solid" {
                Fill::Pattern {
                    pattern: kind,
                    foreground: background.or(foreground),
                    background: None,
                }
            } else {
                Fill::Pattern {
                    pattern: kind,
                    foreground,
                    background,
                }
            });
        }
        if let Some(border) = element.child("border") {
            let side = |names: &[&str]| {
                let element = names.iter().find_map(|name| border.child(name))?;
                let style = element.tag.get("style")?;
                Some(BorderSide {
                    style,
                    color: self.color(element.child("color")),
                })
            };
            dxf.left = side(&["left", "start"]);
            dxf.right = side(&["right", "end"]);
            dxf.top = side(&["top"]);
            dxf.bottom = side(&["bottom"]);
            dxf.vertical = side(&["vertical"]);
            dxf.horizontal = side(&["horizontal"]);
        }
        dxf
    }

    /// A `CT_Color` element.
    fn color(&self, element: Option<&Element>) -> Option<Color> {
        let tag = &element?.tag;
        let tint = tag.f64("tint").unwrap_or(0.0);
        let (source, base) = if let Some(rgb) = tag.get("rgb") {
            (ColorSource::Rgb, parse_rgb(&rgb))
        } else if let Some(index) = tag.u32("theme") {
            (
                ColorSource::Theme(index),
                self.theme.get(index as usize).copied().flatten(),
            )
        } else if let Some(index) = tag.u32("indexed") {
            let base = match index {
                64 => Some(RgbColor::new(0, 0, 0)),
                65 => Some(RgbColor::new(0xFF, 0xFF, 0xFF)),
                _ => self.indexed.get(index as usize).copied(),
            };
            (ColorSource::Indexed(index), base)
        } else if tag.bool("auto") == Some(true) {
            (ColorSource::Auto, None)
        } else {
            return None;
        };
        Some(Color {
            rgb: base.map(|base| apply_hls_tint(base, tint).to_string()),
            source,
            tint,
        })
    }
}

/// What resolves the records of one styles part.
struct Resolver<'a> {
    styles: &'a StylesXml,
    palette: &'a Palette,
}

impl<'a> Resolver<'a> {
    fn new(styles: &'a StylesXml, palette: &'a Palette) -> Self {
        Resolver { styles, palette }
    }

    fn record(&self, list: StyleList, index: u32) -> Option<&'a Element> {
        self.styles.list(list).get(index as usize)
    }

    /// A `CT_Color` element.
    fn color(&self, element: Option<&Element>) -> Option<Color> {
        self.palette.color(element)
    }

    fn style(&self, xf: Xf<'_>) -> ResolvedStyle {
        let color = |element: Option<&Element>| self.color(element);
        ResolvedStyle {
            number_format: self.number_format(xf.num_fmt_id()),
            built_in_format: self.built_in_format(xf.num_fmt_id()),
            font: self.font(xf.font_id()),
            font_size_inherited: self.font_size_inherited(xf.font_id()),
            fill: self.fill(xf.fill_id()),
            border: border_from_element(self.record(StyleList::Borders, xf.border_id()), &color),
            alignment: alignment_from_element(xf.alignment()),
            protection: Protection {
                locked: flag(xf.protection(), "locked", true),
                hidden: flag(xf.protection(), "hidden", false),
            },
            style_name: xf
                .xf_id()
                .and_then(|xf_id| self.palette.style_names.get(&xf_id).cloned()),
            style_name_is_default: xf.xf_id() == Some(self.palette.default_style_xf),
        }
    }

    /// The code of format `id`: the file's own `numFmt` first, which may
    /// redefine a built-in id, then the built-in code, else General.
    fn number_format(&self, id: u32) -> String {
        self.palette
            .number_formats
            .get(&id)
            .cloned()
            .or_else(|| builtin_code(id, Locale::EnUs).map(str::to_owned))
            .unwrap_or_else(|| "General".to_owned())
    }

    /// `id`, when the file writes no code for it and the code follows the
    /// system's locale.
    fn built_in_format(&self, id: u32) -> Option<u32> {
        (!self.palette.number_formats.contains_key(&id) && follows_locale(id)).then_some(id)
    }

    /// Whether font `index` leaves out `sz` and takes its size from font 0,
    /// as [`Self::font`] reads it: a `sz` of its own that does not parse is
    /// no size, not font 0's.
    fn font_size_inherited(&self, index: u32) -> bool {
        let value = |element: Option<&Element>| element?.child("sz")?.tag.get("val");
        value(self.record(StyleList::Fonts, index)).is_none()
            && value(self.record(StyleList::Fonts, 0))
                .as_deref()
                .and_then(oxoffice_xlsx_oxml::parse_f64)
                .is_some()
    }

    fn font(&self, index: u32) -> Font {
        let font = self.record(StyleList::Fonts, index);
        let first = self.record(StyleList::Fonts, 0);
        let value = |element: Option<&Element>, local: &str| element?.child(local)?.tag.get("val");
        let inherited = |local: &str| value(font, local).or_else(|| value(first, local));
        let set = |local: &str| {
            font.and_then(|font| font.child(local))
                .is_some_and(|element| element.tag.bool("val").unwrap_or(true))
        };
        let color = font
            .and_then(|font| font.child("color"))
            .or_else(|| first.and_then(|first| first.child("color")));
        Font {
            name: inherited("name"),
            size: inherited("sz")
                .as_deref()
                .and_then(oxoffice_xlsx_oxml::parse_f64),
            bold: set("b"),
            italic: set("i"),
            underline: font
                .and_then(|font| font.child("u"))
                .map(|u| u.tag.get("val").unwrap_or_else(|| "single".to_owned()))
                .filter(|underline| underline != "none"),
            strike: set("strike"),
            vertical_align: value(font, "vertAlign").filter(|align| align != "baseline"),
            color: self.color(color),
        }
    }

    fn fill(&self, index: u32) -> Fill {
        let fill = self.record(StyleList::Fills, index);
        if let Some(gradient) = fill.and_then(|fill| fill.child("gradientFill")) {
            let tag = &gradient.tag;
            let edge = |name: &str| tag.f64(name).unwrap_or(0.0);
            return Fill::Gradient {
                kind: tag.get("type").unwrap_or_else(|| "linear".to_owned()),
                degree: edge("degree"),
                left: edge("left"),
                right: edge("right"),
                top: edge("top"),
                bottom: edge("bottom"),
                stops: gradient
                    .elements_named("stop")
                    .map(|stop| GradientStop {
                        position: stop.tag.f64("position").unwrap_or(0.0),
                        color: self.color(stop.child("color")),
                    })
                    .collect(),
            };
        }
        let pattern = fill.and_then(|fill| fill.child("patternFill"));
        Fill::Pattern {
            pattern: pattern
                .and_then(|pattern| pattern.tag.get("patternType"))
                .unwrap_or_else(|| "none".to_owned()),
            foreground: self.color(pattern.and_then(|pattern| pattern.child("fgColor"))),
            background: self.color(pattern.and_then(|pattern| pattern.child("bgColor"))),
        }
    }
}

fn border_from_element(
    border: Option<&Element>,
    color: &dyn Fn(Option<&Element>) -> Option<Color>,
) -> Border {
    // Strict and later Transitional writers say `start` and `end` for
    // left and right.
    let side = |names: &[&str]| {
        let element = names
            .iter()
            .find_map(|name| border.and_then(|border| border.child(name)));
        BorderSide {
            style: element
                .and_then(|element| element.tag.get("style"))
                .unwrap_or_else(|| "none".to_owned()),
            color: color(element.and_then(|element| element.child("color"))),
        }
    };
    Border {
        left: side(&["left", "start"]),
        right: side(&["right", "end"]),
        top: side(&["top"]),
        bottom: side(&["bottom"]),
        diagonal: side(&["diagonal"]),
        diagonal_up: flag(border, "diagonalUp", false),
        diagonal_down: flag(border, "diagonalDown", false),
    }
}

fn alignment_from_element(alignment: Option<&Element>) -> Alignment {
    let text = |name: &str, default: &str| {
        alignment
            .and_then(|alignment| alignment.tag.get(name))
            .unwrap_or_else(|| default.to_owned())
    };
    let number = |name: &str| {
        alignment
            .and_then(|alignment| alignment.tag.u32(name))
            .unwrap_or(0)
    };
    Alignment {
        horizontal: text("horizontal", "general"),
        vertical: text("vertical", "bottom"),
        wrap_text: flag(alignment, "wrapText", false),
        shrink_to_fit: flag(alignment, "shrinkToFit", false),
        indent: number("indent"),
        text_rotation: number("textRotation"),
        reading_order: number("readingOrder"),
    }
}

fn flag(element: Option<&Element>, name: &str, default: bool) -> bool {
    element
        .and_then(|element| element.tag.bool(name))
        .unwrap_or(default)
}

/// `AARRGGBB` or `RRGGBB`, the alpha byte ignored.
fn parse_rgb(text: &str) -> Option<RgbColor> {
    if !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let hex = match text.len() {
        8 => text.get(2..)?,
        6 => text,
        _ => return None,
    };
    RgbColor::parse(hex).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_resolve_through_the_theme_and_the_palette() {
        let styles = |colors: &str| {
            let xml = format!(
                r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{colors}</styleSheet>"#
            );
            StylesXml::parse(Arc::new(xml.into_bytes())).unwrap()
        };
        // dk1 and lt1 system colours, dk2 0E2841, lt2 E8E8E8, accent1 156082.
        let theme = theme_colors(oxoffice_drawing::theme::OFFICE_DEFAULT_XML.as_bytes()).unwrap();
        let default = styles("");
        let own = styles(
            r#"<colors><indexedColors><rgbColor rgb="FF112233"/><rgbColor rgb="FF445566"/></indexedColors></colors>"#,
        );
        for (palette, color, rgb, source) in [
            (
                &default,
                r#"<color theme="0"/>"#,
                Some("FFFFFF"),
                ColorSource::Theme(0),
            ),
            (
                &default,
                r#"<color theme="1"/>"#,
                Some("000000"),
                ColorSource::Theme(1),
            ),
            (
                &default,
                r#"<color theme="2"/>"#,
                Some("E8E8E8"),
                ColorSource::Theme(2),
            ),
            (
                &default,
                r#"<color theme="3"/>"#,
                Some("0E2841"),
                ColorSource::Theme(3),
            ),
            (
                &default,
                r#"<color theme="4" tint="0.5"/>"#,
                Some("64BEE6"),
                ColorSource::Theme(4),
            ),
            (
                &default,
                r#"<color theme="12"/>"#,
                None,
                ColorSource::Theme(12),
            ),
            (
                &default,
                r#"<color rgb="800F766E"/>"#,
                Some("0F766E"),
                ColorSource::Rgb,
            ),
            (
                &default,
                r#"<color indexed="10"/>"#,
                Some("FF0000"),
                ColorSource::Indexed(10),
            ),
            (
                &default,
                r#"<color indexed="64"/>"#,
                Some("000000"),
                ColorSource::Indexed(64),
            ),
            (
                &default,
                r#"<color indexed="65"/>"#,
                Some("FFFFFF"),
                ColorSource::Indexed(65),
            ),
            (
                &default,
                r#"<color indexed="81"/>"#,
                None,
                ColorSource::Indexed(81),
            ),
            (
                &own,
                r#"<color indexed="1"/>"#,
                Some("445566"),
                ColorSource::Indexed(1),
            ),
            (&default, r#"<color auto="1"/>"#, None, ColorSource::Auto),
        ] {
            let palette = Palette::new(palette, &theme);
            let resolver = Resolver::new(&default, &palette);
            let element = Element::parse(color.as_bytes()).unwrap();
            let resolved = resolver.color(Some(&element)).unwrap();
            assert_eq!(
                (resolved.rgb.as_deref(), resolved.source),
                (rgb, source),
                "{color}"
            );
        }
        let palette = Palette::new(&default, &theme);
        let resolver = Resolver::new(&default, &palette);
        assert_eq!(
            resolver.color(Some(&Element::parse(b"<color/>").unwrap())),
            None
        );
    }

    #[test]
    fn an_rgb_value_reads_without_its_alpha_and_refuses_what_is_not_hex() {
        for (text, rgb) in [
            ("FF0F766E", Some("0F766E")),
            ("0F766E", Some("0F766E")),
            ("zz0F766E", None),
            ("\u{20ac}FFFFF", None),
            ("\u{e9}\u{e9}0F766E", None),
            ("FFF", None),
        ] {
            assert_eq!(
                parse_rgb(text).map(|rgb| rgb.to_string()).as_deref(),
                rgb,
                "{text}"
            );
        }
    }

    #[test]
    fn a_file_number_format_overrides_the_built_in_id() {
        let styles = StylesXml::parse(Arc::new(
            concat!(
                r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
                r#"<numFmts count="2"><numFmt numFmtId="14" formatCode="dd/mm/yyyy"/>"#,
                r#"<numFmt numFmtId="164" formatCode="0.0&quot; kg&quot;"/></numFmts></styleSheet>"#
            )
            .as_bytes()
            .to_vec(),
        ))
        .unwrap();
        let palette = Palette::new(&styles, &[None; 12]);
        let resolver = Resolver::new(&styles, &palette);
        for (id, code) in [
            (14, "dd/mm/yyyy"),
            (164, "0.0\" kg\""),
            (4, "#,##0.00"),
            (23, "General"),
            (300, "General"),
        ] {
            assert_eq!(resolver.number_format(id), code, "{id}");
        }
    }

    #[test]
    fn only_a_built_in_id_the_file_writes_no_code_for_follows_the_locale() {
        let styles = StylesXml::parse(Arc::new(
            concat!(
                r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
                r#"<numFmts count="1"><numFmt numFmtId="22" formatCode="dd-mm-yy"/></numFmts></styleSheet>"#
            )
            .as_bytes()
            .to_vec(),
        ))
        .unwrap();
        let palette = Palette::new(&styles, &[None; 12]);
        let resolver = Resolver::new(&styles, &palette);
        // 14 follows the system's short date; 22 is the file's own code; 4 and
        // 164 are the same in every locale.
        for (id, follows) in [(14, Some(14)), (22, None), (4, None), (164, None)] {
            assert_eq!(resolver.built_in_format(id), follows, "{id}");
        }
    }
}
