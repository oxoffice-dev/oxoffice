//! The style of a cell, resolved: its `cellXfs` record with the font, fill,
//! border and number format it points to, colours resolved to RGB. The
//! plain data types only; `oxoffice-xlsx` fills them from the styles part
//! and the theme.

/// A colour of a style, resolved to RGB, with where it comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Color {
    /// The colour shown, `RRGGBB`; `None` for an automatic colour (the
    /// application's own) or one that cannot be resolved.
    pub rgb: Option<String>,
    pub source: ColorSource,
    /// `tint`, -1.0 (black) to 1.0 (white), already applied to `rgb`.
    pub tint: f64,
}

impl Color {
    /// The colour `hex` writes, `RRGGBB` with a leading `#` or not.
    pub fn from_hex(hex: &str) -> Color {
        Color {
            rgb: Some(hex.strip_prefix('#').unwrap_or(hex).to_ascii_uppercase()),
            source: ColorSource::Rgb,
            tint: 0.0,
        }
    }
}

/// Where a colour comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorSource {
    /// `rgb`: the colour itself (its alpha byte is ignored).
    Rgb,
    /// `theme`: a colour of the workbook's theme, by Excel's index: 0
    /// `lt1`, 1 `dk1`, 2 `lt2`, 3 `dk2`, 4 to 9 `accent1` to `accent6`, 10
    /// `hlink`, 11 `folHlink`.
    Theme(u32),
    /// `indexed`: a colour of the palette, the file's `indexedColors` or
    /// the default one; 64 is the system foreground, 65 the background.
    Indexed(u32),
    /// `auto`: the application's own colour.
    Auto,
}

impl ColorSource {
    /// `rgb`, `theme`, `indexed` or `auto`.
    pub fn kind(self) -> &'static str {
        match self {
            ColorSource::Rgb => "rgb",
            ColorSource::Theme(_) => "theme",
            ColorSource::Indexed(_) => "indexed",
            ColorSource::Auto => "auto",
        }
    }

    /// The theme or palette index.
    pub fn index(self) -> Option<u32> {
        match self {
            ColorSource::Theme(index) | ColorSource::Indexed(index) => Some(index),
            _ => None,
        }
    }
}

/// The font of a style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Font {
    pub name: Option<String>,
    /// In points.
    pub size: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    /// `single`, `double`, `singleAccounting` or `doubleAccounting`.
    pub underline: Option<String>,
    pub strike: bool,
    /// `superscript` or `subscript`.
    pub vertical_align: Option<String>,
    pub color: Option<Color>,
}

/// A stop of a gradient fill.
#[derive(Clone, Debug, PartialEq)]
pub struct GradientStop {
    /// 0.0 to 1.0.
    pub position: f64,
    pub color: Option<Color>,
}

/// The fill of a style.
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    /// A pattern (`none`, `solid`, `gray125`...) in its foreground colour
    /// over its background colour.
    Pattern {
        pattern: String,
        foreground: Option<Color>,
        background: Option<Color>,
    },
    /// A gradient: `linear` at `degree`, or `path` from the rectangle the
    /// four edges (0.0 to 1.0) give.
    Gradient {
        kind: String,
        degree: f64,
        left: f64,
        right: f64,
        top: f64,
        bottom: f64,
        stops: Vec<GradientStop>,
    },
}

/// A side of a border.
#[derive(Clone, Debug, PartialEq)]
pub struct BorderSide {
    /// `none`, `thin`, `medium`, `thick`, `double`, `dashed`...
    pub style: String,
    pub color: Option<Color>,
}

/// The borders of a style.
#[derive(Clone, Debug, PartialEq)]
pub struct Border {
    pub left: BorderSide,
    pub right: BorderSide,
    pub top: BorderSide,
    pub bottom: BorderSide,
    pub diagonal: BorderSide,
    pub diagonal_up: bool,
    pub diagonal_down: bool,
}

/// The alignment of a style.
#[derive(Clone, Debug, PartialEq)]
pub struct Alignment {
    /// `general`, `left`, `center`, `right`, `fill`, `justify`,
    /// `centerContinuous` or `distributed`.
    pub horizontal: String,
    /// `top`, `center`, `bottom`, `justify` or `distributed`.
    pub vertical: String,
    pub wrap_text: bool,
    pub shrink_to_fit: bool,
    pub indent: u32,
    /// Degrees: 0 to 90 counterclockwise, 91 to 180 clockwise (90 less),
    /// 255 for vertical text.
    pub text_rotation: u32,
    /// 0 from the content, 1 left to right, 2 right to left.
    pub reading_order: u32,
}

/// The protection of a style, which applies when the sheet is protected.
#[derive(Clone, Debug, PartialEq)]
pub struct Protection {
    pub locked: bool,
    pub hidden: bool,
}

/// The style of a cell, resolved. See the [module](self).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedStyle {
    /// The number format code, a built-in id resolved.
    pub number_format: String,
    /// The built-in id `number_format` was resolved from, when the file
    /// writes no code for it. The ids that follow the system's locale (the
    /// short date, 14) show another code in another locale: a render in one
    /// takes the code of this id, and leaves a code the file writes alone.
    pub built_in_format: Option<u32>,
    pub font: Font,
    /// Whether `font.size` comes from the workbook's first font because the
    /// cell's own font writes no `sz` (Google's fonts without one). `false`
    /// when the font writes its size, or no font gives one.
    pub font_size_inherited: bool,
    pub fill: Fill,
    pub border: Border,
    pub alignment: Alignment,
    pub protection: Protection,
    /// The name of the cell style the record follows (`Normal`).
    pub style_name: Option<String>,
    /// Whether that cell style is the workbook's default one (the
    /// `cellStyle` with `builtinId` 0, `Normal` or its local name).
    pub style_name_is_default: bool,
}

impl Default for Fill {
    /// No fill: the pattern `none`.
    fn default() -> Self {
        Fill::Pattern {
            pattern: "none".to_owned(),
            foreground: None,
            background: None,
        }
    }
}

impl Default for BorderSide {
    /// No line.
    fn default() -> Self {
        BorderSide {
            style: "none".to_owned(),
            color: None,
        }
    }
}

impl Default for Border {
    /// No line on any side, no diagonal.
    fn default() -> Self {
        Border {
            left: BorderSide::default(),
            right: BorderSide::default(),
            top: BorderSide::default(),
            bottom: BorderSide::default(),
            diagonal: BorderSide::default(),
            diagonal_up: false,
            diagonal_down: false,
        }
    }
}

impl Default for Alignment {
    /// General, bottom, no wrap, no indent, no rotation.
    fn default() -> Self {
        Alignment {
            horizontal: "general".to_owned(),
            vertical: "bottom".to_owned(),
            wrap_text: false,
            shrink_to_fit: false,
            indent: 0,
            text_rotation: 0,
            reading_order: 0,
        }
    }
}

impl Default for Protection {
    /// Locked, not hidden.
    fn default() -> Self {
        Protection {
            locked: true,
            hidden: false,
        }
    }
}

impl Default for ResolvedStyle {
    /// The style of a cell that says nothing: General, no font properties, no
    /// fill, no border.
    fn default() -> Self {
        ResolvedStyle {
            number_format: "General".to_owned(),
            built_in_format: None,
            font: Font::default(),
            font_size_inherited: false,
            fill: Fill::default(),
            border: Border::default(),
            alignment: Alignment::default(),
            protection: Protection::default(),
            style_name: None,
            style_name_is_default: false,
        }
    }
}
