//! The `oxoffice xlsx` command tree: command-line access to the public
//! `oxoffice-xlsx` facade. Sheets, rows and columns are numbered from 1,
//! like every number of the command line; cells are A1 references.

mod comment;
mod copy_rows;
mod json;
mod rich_text;

mod edit;
mod filter;
mod hyperlink;
mod layout;
mod objects;
mod properties;
mod render;
mod sheet_setup;
mod sort;
mod style_copy;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;

use clap::{Args, Parser, Subcommand};
use oxoffice_cli_support::{
    StagedOutputSet, ensure_new_output_allowed, ensure_output_paths_allowed, json_envelope,
};
use oxoffice_xlsx::DateTime;
use oxoffice_xlsx::{
    CalcOptions, Calculation, CellChangeKind, CellInput, CellRange, CsvImport, CsvOptions,
    DateSystem, DiffOptions, FormulaOptions, SaveOptions, SheetKind, SheetState, Spill, Value,
    Workbook, WorkbookClass, Worksheet,
};
use serde_json::json;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Opens a workbook, with the password of `OXOFFICE_PASSWORD` when the file
/// is password-protected.
pub(crate) fn open_workbook<P: AsRef<Path>>(path: P) -> Result<Workbook> {
    match oxoffice_cli_support::input_password(path.as_ref())? {
        Some(password) => Ok(Workbook::open_encrypted(path, &password)?),
        None => Ok(Workbook::open(path)?),
    }
}

/// Saves `workbook` to `path`, password-protected when `--encrypt` is given.
pub(crate) fn save_workbook(workbook: &Workbook, path: &Path, options: SaveOptions) -> Result<()> {
    match oxoffice_cli_support::output_password()? {
        Some(password) => workbook.save_encrypted_with_options(path, &password, options)?,
        None => workbook.save_with_options(path, options)?,
    }
    Ok(())
}

/// The index `oxoffice xlsx api` searches: a JSON array of the public names of
/// `oxoffice.xlsx`, built from the Python stubs by `scripts/gen_api_index.py`.
pub const API_INDEX: &str = include_str!("../api-index.json");

/// The pages of `oxoffice xlsx guide`, `start` first, in the order the guide
/// lists them. A page is Markdown: a `# title`, an introduction, then `## `
/// sections.
pub const GUIDE: &[oxoffice_cli_support::guide::Page<'static>] = &[
    oxoffice_cli_support::guide::Page {
        name: "start",
        text: include_str!("../guide/start.md"),
    },
    oxoffice_cli_support::guide::Page {
        name: "python",
        text: include_str!("../guide/python.md"),
    },
    oxoffice_cli_support::guide::Page {
        name: "interop",
        text: include_str!("../guide/interop.md"),
    },
    oxoffice_cli_support::guide::Page {
        name: "recipes",
        text: include_str!("../guide/recipes.md"),
    },
    oxoffice_cli_support::guide::Page {
        name: "examples",
        text: include_str!("../guide/examples.md"),
    },
    oxoffice_cli_support::guide::Page {
        name: "output",
        text: include_str!("../guide/output.md"),
    },
];

/// [`GUIDE`] with the `tasks` page, built once from the command tree.
pub fn guide_pages() -> &'static [oxoffice_cli_support::guide::Page<'static>] {
    static PAGES: std::sync::OnceLock<Vec<oxoffice_cli_support::guide::Page<'static>>> =
        std::sync::OnceLock::new();
    PAGES.get_or_init(|| {
        oxoffice_cli_support::guide::with_tasks(
            "xlsx",
            &<Cli as clap::CommandFactory>::command(),
            GUIDE,
        )
    })
}

#[derive(Parser)]
#[command(version, about = "CLI tool for XLSX files")]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// Where the workbook an edit made is written.
#[derive(Args)]
struct OutputArgs {
    /// The file to write, never the input and never replaced unless --force
    ///
    /// The extension names the class that is written (.xlsx, .xlsm, .xltx, .xltm); it is not checked against the
    /// input, and one that names another format (.xls, .ods, .csv, .pdf...) is refused. An existing output is
    /// refused with exit status 1 and a note to pass --force.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Replace the output when it exists
    #[arg(long)]
    force: bool,
    /// Drop every formula's cached value, so that LibreOffice computes them on open
    ///
    /// A function LibreOffice lacks then shows an error; Excel and Google Sheets calculate an edited workbook anyway.
    #[arg(long)]
    drop_cached_values: bool,
    /// Output the result as schema-1 JSON
    #[arg(long)]
    json: bool,
}

impl From<OutputArgs> for Output {
    fn from(args: OutputArgs) -> Self {
        Output {
            path: args.output,
            force: args.force,
            drop_cached_values: args.drop_cached_values,
            // The sheet commands change no value.
            no_calc: false,
            json: args.json,
        }
    }
}

/// What `oxoffice xlsx sheet FILE` does to the sheets of a workbook. A sheet
/// is named by its name or its number from 1; positions count from 1.
#[derive(Subcommand)]
enum SheetCommand {
    /// Add an empty sheet, after the others or at a position
    ///
    /// Python: `Workbook.add_sheet`.
    Add {
        name: String,
        /// The position the sheet takes, from 1 (after the others by default)
        #[arg(long)]
        at: Option<usize>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Rename a sheet; formulas, names, charts and links that read it follow
    ///
    /// Python: `Workbook.rename_sheet`.
    Rename {
        old: String,
        new: String,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Remove a sheet and the parts only it used; references to it become #REF!
    ///
    /// Python: `Workbook.remove_sheet`.
    Remove {
        name: String,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Move a sheet to a position, from 1
    ///
    /// Python: `Workbook.move_sheet`.
    Move {
        name: String,
        /// The position the sheet has once moved, from 1
        #[arg(long)]
        to: usize,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Hide a sheet (--very: not even listed by Excel's Unhide)
    ///
    /// Python: `Workbook.set_sheet_state`.
    Hide {
        name: String,
        #[arg(long)]
        very: bool,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Show a hidden sheet
    ///
    /// Python: `Workbook.set_sheet_state`.
    Show {
        name: String,
        #[command(flatten)]
        output: OutputArgs,
    },
}

/// `--align` of `diff`.
#[derive(Clone, Copy, clap::ValueEnum)]
enum AlignArg {
    Auto,
    None,
}

#[derive(Subcommand)]
enum Command {
    /// Start here: how to do a task with this version. The rules, the core calls and the pages of the
    /// guide; words search every page
    Guide {
        /// A page of the guide, then words to keep its sections that match them all; or words alone, to
        /// search every page. Nothing prints the `start` page, which lists the pages
        #[arg(value_name = "PAGE|WORD")]
        args: Vec<String>,
        /// Print every match, or the whole of a long page
        #[arg(long)]
        all: bool,
        /// Output the sections as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Search the Python API: the public names that match all the words, in the name first, then the
    /// docstring. A class name alone lists its members
    Api {
        /// Words to match, in any order (`comment`, `bookmark range`, `Paragraph`)
        #[arg(required = true)]
        words: Vec<String>,
        /// Print every match, not the first few
        #[arg(long)]
        all: bool,
        /// Output the matches as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Print the sheets of a workbook, their used ranges, the date system and class
    ///
    /// Python: `Workbook.sheets`, `Workbook.date1904`, `Worksheet.used_range`.
    Inspect {
        file: PathBuf,
        /// Output the workbook as schema-1 JSON, each sheet's page setup included
        #[arg(long)]
        json: bool,
    },
    /// Print the defined names of a workbook, with the sheet each belongs to
    ///
    /// Python: `Workbook.names`.
    Names {
        file: PathBuf,
        /// Output schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Print the tables of a workbook: name, range and columns
    ///
    /// Python: `Worksheet.tables`.
    Tables {
        file: PathBuf,
        /// Output schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Print the cells of each sheet as Excel displays them
    ///
    /// The values are the cached ones: a formula that is not computed shows its old value (`calc` lists them).
    /// Empty rows are left out, so the rows carry no address: `--markdown` and `cells` give it.
    ///
    /// Python: `Workbook.to_markdown`, `Worksheet.values`.
    Text {
        file: PathBuf,
        /// Output schema-1 JSON: values, formulas, merges and comments
        #[arg(long, conflicts_with = "markdown")]
        json: bool,
        /// Output a Markdown table per sheet, headed by the column letters
        #[arg(long)]
        markdown: bool,
        /// A sheet to print, by name or number from 1 (repeatable; every
        /// sheet by default)
        #[arg(long)]
        sheet: Vec<String>,
    },
    /// Write one sheet as CSV: displayed texts from A1 to the end of the used range
    ///
    /// Lines end with CRLF and fields are quoted as RFC 4180 says. With --raw a number is the shortest text that
    /// reads back, a date its serial, a boolean TRUE or FALSE and an error its code (#DIV/0!).
    ///
    /// Python: `Worksheet.to_csv`.
    Csv {
        file: PathBuf,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        /// Stored values rather than displayed texts (numbers, dates as serials)
        #[arg(long)]
        raw: bool,
        /// The field separator: one character, or `tab`
        #[arg(long, default_value = ",")]
        delimiter: String,
        /// Start with a UTF-8 byte order mark
        #[arg(long)]
        bom: bool,
        /// Write to this file rather than the standard output
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
        /// Replace an existing output file
        #[arg(long)]
        force: bool,
    },
    /// Print the cells of a range: values, formulas, number formats and styles
    ///
    /// Python: `Worksheet.cells`, `Worksheet.cell`, `Worksheet.values`.
    Cells {
        file: PathBuf,
        /// A1 reference: B3, A1:C10, A:C or 2:5, with a sheet prefix or not ('Q1 data'!B3)
        range: String,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        /// Output schema-1 JSON, each cell with its stored formula and resolved style
        #[arg(long)]
        json: bool,
        /// With --json: only the keys that say something, the style one flat object of the parts
        /// that differ from the default (the keywords of set_style), one cell per line
        #[arg(long, requires = "json")]
        compact: bool,
        /// List the cells the sheet writes with a style and no value too (a bordered empty
        /// table body); whole rows and columns are clipped to the used range with them.
        /// A styled row or column is not a cell: `grid` lists it
        #[arg(long)]
        styled: bool,
    },
    /// Print the notes and comment threads of each sheet
    ///
    /// A note in the text form Google Sheets saves a thread in (an .xlsx it
    /// did not convert) is printed as that thread.
    ///
    /// Python: `Worksheet.comments`.
    Comments {
        file: PathBuf,
        /// A sheet, by name or number from 1 (repeatable; every sheet by default)
        #[arg(long)]
        sheet: Vec<String>,
        /// Output schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Write a note or a comment thread, or change one
    ///
    /// ACTION is add (a note), thread, reply, edit (a note's text, or a
    /// thread's first comment), resolve, reopen or remove (a note, or the
    /// whole thread). A thread or a reply is dated with --at, else by the
    /// clock: only a call that gives --at writes the same bytes twice.
    ///
    /// Excel shows a thread; Google Sheets, on an .xlsx it did not convert,
    /// shows the note copy of it, written so that the authors, the dates and
    /// the replies are there. A thread that Google saved as a note becomes a
    /// thread of Excel again when it is answered, edited or resolved
    /// (repair-threads does it for every thread). See `oxoffice limitations
    /// xlsx` for what each of them loses when it saves.
    ///
    /// Python: `Worksheet.add_note`, `Worksheet.add_thread`, `Worksheet.edit_comment`,
    /// `Worksheet.reply`, `Worksheet.resolve`, `Worksheet.remove_comment`,
    /// `Worksheet.remove_reply`.
    Comment {
        file: PathBuf,
        action: String,
        /// The cell, such as B2
        cell: String,
        /// The text of add, thread, reply and edit
        text: Option<String>,
        /// Who writes it
        #[arg(long, default_value = comment::DEFAULT_AUTHOR)]
        author: String,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        /// When a thread or reply was written, UTC: YYYY-MM-DD HH:MM[:SS]
        #[arg(long)]
        at: Option<String>,
        /// The width of the note's box, in points, with --height (add and thread)
        #[arg(long)]
        width: Option<f64>,
        /// The height of the note's box, in points, with --width (add and thread)
        #[arg(long)]
        height: Option<f64>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Make every comment thread one that Excel and Google Sheets both show
    ///
    /// For an .xlsx that went through both without conversion. Google Sheets
    /// saves each thread as a note, which Excel shows as a block of text: it
    /// is a thread of Excel again. Excel puts its own notice in the note copy
    /// of each thread, which is what Google Sheets shows: the copy says the
    /// authors, the dates and the replies again. Texts, authors, dates and
    /// resolved states stay, as do the notes and the threads that need
    /// nothing. What was lost in the file (see `oxoffice limitations xlsx`)
    /// does not come back.
    ///
    /// The output is written even when nothing needed repair, with `"repaired": 0` in the JSON.
    ///
    /// Python: `Workbook.repair_threads`.
    RepairThreads {
        file: PathBuf,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Print the column widths and row heights of each sheet as the file stores them
    ///
    /// Widths in characters, heights in points; a column or row the file
    /// does not name has the sheet's default. A hidden row says whether a
    /// filter hid it (what SUBTOTAL 1 to 11 leave out) or the user did.
    /// A width in characters assumes 5 pixels of padding on the digit of the
    /// Normal font on Windows (7 pixels for Calibri 11 or Arial 10, 9 for
    /// Arial 12): exact for a file Windows Excel or oxoffice wrote, about 0.2
    /// character off for one Excel for Mac wrote; stored_width and
    /// stored_default_column_width are the file's values. The digit of a
    /// Normal font other than Calibri, Cambria, Arial, Times New Roman or
    /// Courier New (whose metrics are bundled) is the fallback face's, an
    /// estimate. Nothing is measured: the rendered size
    /// is not computed.
    /// The rows of `--json` count from 1 (`Worksheet.row_dimensions` counts from 0).
    ///
    /// Python: `Worksheet.column_dimensions`, `Worksheet.row_dimensions`.
    Grid {
        file: PathBuf,
        /// A sheet, by name or number from 1 (repeatable; every worksheet by default)
        #[arg(long)]
        sheet: Vec<String>,
        /// Output schema-1 JSON: the sheet's defaults, its column runs and its rows
        #[arg(long)]
        json: bool,
    },
    /// Print what changed between two versions of a workbook: sheets, cells, formulas, comments and merged ranges
    ///
    /// Sheets match by name, then by sheet id (a rename); cells by address,
    /// formulas by what they mean at that address, values as cached (numbers
    /// to 15 significant digits). A value that differs under an equal formula
    /// is marked recalculated: another producer cached it, or the cache is
    /// stale. At most 100,000 changes are listed; the summary counts all.
    ///
    /// `--form` also compares the form of the sheets: cell styles resolved
    /// (the keys of `cells --compact`, a restyled block one range), column
    /// widths, row heights, hidden and outlined columns and rows, the default
    /// sizes, validations, conditional formats and note boxes, one line per
    /// change: `B2:D6  style changed  bold false -> true`. Columns are compared
    /// at their address: a column inserted or deleted shows the columns after
    /// it as changed.
    ///
    /// Python: `diff`.
    Diff {
        old: PathBuf,
        new: PathBuf,
        /// Compare only this sheet, by name or number from 1 in each workbook (repeatable; every sheet by default)
        #[arg(long)]
        sheet: Vec<String>,
        /// How rows inserted or deleted between the versions are read: `auto`
        /// aligns the rows (they are listed as rows, the cells below them are
        /// not all changed, the old formulas are read with the rows moved),
        /// `none` compares each cell with the cell at its address
        #[arg(long, value_enum, default_value = "auto")]
        align: AlignArg,
        /// Also compare the form: cell, column and row styles, widths, heights,
        /// hidden and outlined columns and rows, default sizes, validations,
        /// conditional formats and note boxes (rows aligned as the values,
        /// columns at their address: an inserted column shifts the ones after)
        #[arg(long)]
        form: bool,
        /// Output schema-1 JSON
        #[arg(long)]
        json: bool,
        /// Exit with status 1 when the workbooks differ (0 when equal, 2 on an error)
        #[arg(long)]
        exit_code: bool,
    },
    /// Convert a workbook to PDF or page images
    ///
    /// Every visible sheet prints, one after the other, as Excel's own
    /// export does. Each sheet prints its print area, else its used range, on
    /// its own paper and margins, at its scale or fit to pages, with its
    /// print titles and the manual page breaks Excel keeps (those on an axis
    /// whose fit is automatic).
    ///
    /// A workbook that asks for a calculation, or whose formulas hold no cached value, is calculated on a copy
    /// first; the file is not changed. Several images are `OUT_001.png`, `OUT_002.png`...: the page number is
    /// added to the name of `-o` (one page takes `-o` as given). What the render approximated or left out (a data
    /// bar or an icon set it cannot draw, a picture) is written on stderr. `--locale` changes the render only:
    /// `text`, `csv` and `cells` stay en-US.
    ///
    /// Python: `Workbook.to_pdf`, `Workbook.render_pages`.
    Convert {
        file: PathBuf,
        /// The format: pdf, png, jpeg or tiff
        #[arg(long, short = 't')]
        to: String,
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// Replace existing output files, but never the input file
        #[arg(long)]
        force: bool,
        /// A sheet to print, by name or number from 1 (repeatable; every
        /// visible sheet by default)
        #[arg(long)]
        sheet: Vec<String>,
        /// Directory containing caller font files (.ttf/.otf/.ttc)
        #[arg(long)]
        font_dir: Option<PathBuf>,
        /// Use the caller and bundled fonts only, never a system font
        #[arg(long, conflicts_with = "system_fonts")]
        bundled_fonts_only: bool,
        /// Resolve font families in the system fonts first
        #[arg(long)]
        system_fonts: bool,
        /// Raster resolution, default 150
        #[arg(long, default_value = "150")]
        dpi: f64,
        /// One-based pages for image output, such as 1,3-5
        #[arg(long)]
        pages: Option<String>,
        /// JPEG quality from 1 through 100
        #[arg(long, default_value = "90")]
        quality: u8,
        /// Preserve unpainted PNG pixels as transparent
        #[arg(long)]
        transparent: bool,
        /// The date `&D` and `&T` print in a header or footer, ISO 8601
        /// (2026-11-28 or 2026-11-28T15:27); the workbook's last-modified
        /// date by default: a render never reads the clock
        ///
        /// It is also what `TODAY` and `NOW` read when the workbook is calculated for the render.
        #[arg(long)]
        date: Option<String>,
        /// The locale the numbers and dates are written in, as a machine
        /// set to it shows them: en-US (default), en-GB, fr-FR, de-DE,
        /// es-ES, it-IT, nl-NL, pt-PT or pt-BR
        #[arg(long)]
        locale: Option<String>,
        /// Exit with code 3, after writing the output, when the render left
        /// content out (a picture it could not draw); a font substitution
        /// does not count. The `--json` record lists every note as `diagnostics`
        #[arg(long)]
        strict: bool,
        /// Write the files made as schema-1 JSON on standard output
        #[arg(long)]
        json: bool,
    },
    /// Render selected pages to image files in a folder
    ///
    /// The files are `DIR/NAME_page1.png`, `NAME_page2.png`... with the name of the workbook, or `NAME.tiff` for
    /// one multi-page TIFF. A workbook that asks for a calculation, or whose formulas hold no cached value, is
    /// calculated on a copy first. What the render left out is written on stderr, as for `convert`.
    ///
    /// Python: `Workbook.render_pages`.
    Render {
        file: PathBuf,
        /// The folder of the images, the current one by default
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// Replace existing images, but never the input file
        #[arg(long)]
        force: bool,
        /// A sheet to print, by name or number from 1 (repeatable)
        #[arg(long)]
        sheet: Vec<String>,
        #[arg(long)]
        font_dir: Option<PathBuf>,
        #[arg(long, conflicts_with = "system_fonts")]
        bundled_fonts_only: bool,
        #[arg(long)]
        system_fonts: bool,
        #[arg(long, default_value = "150")]
        dpi: f64,
        /// One-based pages, such as 1,3-5 (every page by default)
        #[arg(long)]
        pages: Option<String>,
        /// Output format: png, jpeg, tiff
        #[arg(long, default_value = "png")]
        format: String,
        #[arg(long, default_value = "90")]
        quality: u8,
        #[arg(long)]
        transparent: bool,
        /// The date `&D` and `&T` print in a header or footer, ISO 8601
        /// (2026-11-28 or 2026-11-28T15:27); the workbook's last-modified
        /// date by default: a render never reads the clock
        ///
        /// It is also what `TODAY` and `NOW` read when the workbook is calculated for the render.
        #[arg(long)]
        date: Option<String>,
        /// The locale the numbers and dates are written in, as a machine
        /// set to it shows them: en-US (default), en-GB, fr-FR, de-DE,
        /// es-ES, it-IT, nl-NL, pt-PT or pt-BR
        #[arg(long)]
        locale: Option<String>,
        /// Exit with code 3, after writing the output, when the render left
        /// content out (a picture it could not draw); a font substitution
        /// does not count. The `--json` record lists every note as `diagnostics`
        #[arg(long)]
        strict: bool,
        /// Write the files made as schema-1 JSON on standard output
        #[arg(long)]
        json: bool,
    },
    /// Make a workbook with one empty sheet, or one for each --sheet
    ///
    /// Calibri 11 under the Office 2013-2022 theme. The same command gives
    /// the same bytes. A .xltx, .xlsm or .xltm extension makes a template or
    /// a macro-enabled workbook.
    ///
    /// Python: `Workbook`.
    New {
        /// The name of a sheet, once for each sheet; `Sheet1` when none
        #[arg(long = "sheet", value_name = "NAME")]
        sheets: Vec<String>,
        /// The file to write, never replaced unless --force
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Replace the output when it exists
        #[arg(long)]
        force: bool,
        /// Output the result as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Edit a workbook from a JSON map of the edits, in order
    ///
    /// The map is an array of objects, applied in order, all or nothing; a
    /// refusal names the entry, counted from 0. Each entry does one thing:
    /// {"cell": "B2", "value": 3} writes a number, a string, true, false or
    /// null (the content cleared); {"cell": "D2", "formula": "B2*C2"} a
    /// formula, with "stored": true for the stored form and "spill": true for
    /// a spilling one; {"cell": "E2", "date": "2026-01-05"} a date, a date and
    /// time or a time; {"cell": "B3", "rich_text": ["plain ", {"text": "bold
    /// red", "bold": true, "font_color": "C00000"}]} rich text, each run a
    /// string or its text with the parts of a run's font (bold, italic,
    /// underline, strike, vertical_align, font_name, font_size, font_color,
    /// family, charset, scheme);
    /// {"range": "A1:F1", "style": {"bold": true, "fill":
    /// "FFFF00"}} changes parts of the style (bold, italic, underline,
    /// strike, font_name, font_size, font_color, fill, border, border_color,
    /// border_left, border_right, border_top, border_bottom, border_diagonal
    /// (each with _color; border_diagonal_up, border_diagonal_down),
    /// horizontal, vertical, wrap_text, shrink_to_fit, indent, text_rotation,
    /// reading_order, number_format, font_vertical_align (superscript,
    /// subscript, baseline), locked, hidden; "fill": "none" takes the fill
    /// away, "font_color": "auto" puts the automatic colour back, and "reset":
    /// ["alignment", "border"] puts whole parts back to their default before
    /// the other keys are written: font, fill, border, alignment, protection,
    /// number_format); {"range": "C2:C8",
    /// "number_format": "0.00"} sets the number format; {"range": "A20:B30",
    /// "clear": "contents"} clears contents, formats or all; {"copy_style":
    /// "Template!A1", "to": "B2:B10"} gives the cells of "to" the whole style of
    /// a cell of this workbook (a sheet other than the entry's with its name
    /// before "!"), the same record, no value touched; a range as the source
    /// ("A5:H5") needs a target of the same shape or a whole multiple of it
    /// ("A20:H22"), each cell taking the style at its offset. A style of a
    /// range of cells writes at most 1,000,000 of them, of whole rows at most
    /// 100,000 rows; a clear of formats writes at most 1,000,000 cells under a
    /// styled row or column.
    /// {"add_sheet": "Summary"} adds a sheet after the others (at a position
    /// from 1 with "at") and makes it the sheet of the entries after it;
    /// {"rename_sheet": {"from": "Old", "to": "New"}}, {"remove_sheet": "Old"},
    /// {"insert_rows": "5:6"}, {"delete_rows": "5"}, {"insert_columns":
    /// "C:D"} and {"delete_columns": "C"} change the grid of the sheet of
    /// the entry, every reference following; {"copy_rows": "5:9", "to":
    /// "20"} copies rows as a block, inserted before row 20 ("insert": false
    /// writes them over the rows from it, "contents": false copies formats
    /// only);
    /// {"move_sheet": "Old", "to": 1} and {"sheet_state": "Old", "state":
    /// "hidden"} (visible, hidden or veryHidden) name a sheet by its name or
    /// its number from 1; {"columns": "A:C", "width": 20}
    /// sets column widths, in characters; {"rows": "2:5", "height": 30} sets
    /// row heights, in points; {"freeze": "B2"} freezes the rows above and
    /// the columns left of a cell, {"freeze": null} removes the frozen
    /// panes; {"rows": "3:5", "hidden": true} hides rows (with "height" in
    /// one entry), and "group", "collapse" (false ungroups, expands),
    /// "level" and "reset" group, collapse, set the outline level of, or
    /// reset the size of rows or columns; {"merge": "A1:C2"} (with "across")
    /// and {"unmerge": "A1:C2"}; {"panes": "split", "x": 120, "y": 40} and
    /// {"panes": null}. Names: {"define_name": "Rate", "refers_to": "Budget!$B$15",
    /// "scope": "Budget", "hidden": false, "comment": "..."} (a workbook name
    /// without "scope"), {"remove_name": "Rate"}, {"rename_name": "Rate",
    /// "to": "Tax"} (formulas follow). Tables: {"add_table": "Expenses",
    /// "range": "A4:F16", "style": "TableStyleMedium2", "totals_row": true}
    /// (the first row holds the column names), {"resize_table": "Expenses",
    /// "range": "A4:F20"}, {"rename_table": "Expenses", "to": "Costs"},
    /// {"rename_table_column": "Expenses", "from": "Qty", "to": "Quantity"},
    /// {"table_style": "Expenses", "style": null}, {"set_totals_row": "Expenses",
    /// "on": false}, {"table_total": "Expenses", "column": "Qty",
    /// "function": "average"} (none, sum, average, count, countNums, max,
    /// min, stdDev, var, or a formula that starts with "="), {"remove_table": "Expenses"} (the cells stay).
    /// Validation: {"validation": "I4:I11", "type": "whole", "between": [0,
    /// 500]}; "type" is whole, decimal, list ("value": "a,b,c" or
    /// "=$D$1:$D$5"), date, time, textLength or custom, with "operator",
    /// "value", "value2", "allow_blank", "dropdown", "error_style", "input_title",
    /// "input_message", "error_title" and "error_message"; {"remove_validation":
    /// "I4:I11"}. Conditional formats: {"conditional_format": "F4:F11",
    /// "rule": "cellIs", "operator": "lessThan", "value": "0", "style":
    /// {"bold": true, "fill": "FFC7CE"}}; "rule" is cellIs, expression
    /// ("formula"), containsText, notContainsText, beginsWith, endsWith
    /// ("text"), duplicateValues, uniqueValues, top10 ("rank", "percent",
    /// "bottom"), aboveAverage ("below"), colorScale ("colors", and
    /// "thresholds": ["min", 0, "max"] one per colour with "threshold_type":
    /// "num"), dataBar ("color", two "thresholds" as for a colour scale) or
    /// iconSet ("icons": "3Arrows", "thresholds": [33, 67],
    /// "threshold_type": "percent", "reverse", "show_value"); "stop_if_true":
    /// true makes a rule stop the rules after it where it holds (not for a
    /// colour scale, a data bar or an icon set); {"remove_conditional_format":
    /// "F4:F11", "priority": 2}.
    /// Filters: {"autofilter": "A1:F20"}; {"filter": "C", "values": ["a",
    /// "b"], "blanks": false}, {"filter": "C", "gt": 100, "and_lt": 500}
    /// ("eq", "ne", "gt", "ge", "lt", "le", "begins", "ends", "contains",
    /// "not_contains", the second with "and_" or "or_"), {"filter": "C",
    /// "blanks_only": true} or "non_blanks"; {"filter": "C", "clear": true};
    /// {"filter": null} removes the filter; each with "table" for a table's.
    /// Comments: {"comment": "B2", "text": "Check", "author": "Ann"} writes a
    /// note, with "thread": true (and "at": "2026-11-23 09:10") a thread,
    /// with "width" and "height" (points) the size of its box;
    /// {"reply": "B2", "text": "...", "author": "Bob"}, {"edit_comment": "B2",
    /// "text": "..."}, {"resolve": "B2", "resolved": false}, {"remove_comment":
    /// "B2"} and {"remove_reply": "B2", "index": 0}.
    /// The sheet's look: {"show_gridlines": false} hides the grid lines;
    /// {"tab_color": "1F77B4"} colours the tab ({"tab_color": null} removes
    /// it); {"page_setup": {"paper_size": 9, "orientation": "landscape",
    /// "scale": 80}} sets the paper (an id: 1 Letter, 9 A4), the
    /// orientation and the scale in percent, or {"page_setup": {"fit_to_width":
    /// 1, "fit_to_height": 0}} fits the sheet to that many pages across and
    /// down (0 for as many as it takes); a sheet is scaled or fitted, not both.
    /// {"page_setup": {"odd_header": "&CReport", "odd_footer": "&RPage &P of
    /// &N"}} writes the headers and footers (odd_header, odd_footer,
    /// even_header, even_footer, first_header, first_footer: Excel's &L &C &R
    /// sections and codes as given, at most 255 characters each, "" removes
    /// one) and "different_odd_even", "different_first", "scale_with_doc" and
    /// "align_with_margins" their flags; {"print_area": "A1:B10"} (or a list
    /// of ranges, null clears it) and {"print_titles": {"rows": "1:2",
    /// "columns": "A:B"}} (null clears them) set what prints and what repeats
    /// on every page; {"active_sheet": "Summary"} (a name, or its number
    /// from 1) is the tab the workbook opens on, a visible sheet.
    /// Hyperlinks: {"hyperlink": "B2", "target": "mailto:ann@example.org",
    /// "tooltip": "Write to Ann"} (an address outside the workbook, as the
    /// file stores it), {"hyperlink": "B2:C2", "location": "Sheet2!A1",
    /// "display": "Totals"} (a place of the workbook), or both for a place of
    /// another file; {"remove_hyperlink": "B2"}. A link on exactly the same
    /// cells is replaced; the text and the look of the cell stay as they are.
    /// Sort: {"sort": "A1:F20", "by": [{"column": "C", "descending": true},
    /// {"header": "Name"}], "header": true, "case_sensitive": false}, or
    /// {"sort": true, "table": "Expenses", ...} and {"sort": true, "filter":
    /// true, ...} in place of the range.
    /// Document properties, the workbook's own (no "sheet"): {"core_properties":
    /// {"title": "Q3", "author": "Ada", "keywords": null}} sets the fields it
    /// names and removes one set to null (title, creator or author, subject,
    /// description, keywords, last_modified_by, category, content_status,
    /// identifier, language, revision, version, and the dates created,
    /// modified and last_printed in UTC); {"app_properties": {"company":
    /// "Acme", "manager": "Ada"}}; {"custom_property": "Project", "value":
    /// "Falcon"} (a string, a number or true or false) or {"custom_property":
    /// "Due", "date": "2026-12-01"}; {"remove_custom_property": "Project"}.
    /// A save never changes modified or last_modified_by.
    /// An entry names its sheet with "sheet" (a name, or a number
    /// from 1); without it, it takes the sheet of the entry before it, and
    /// the first entry the first visible worksheet.
    ///
    /// More on the entries. A "value" string is text, never a formula: "formula" writes one. In "rich_text" a part a
    /// run leaves out is not set, and a "value" entry over a rich cell makes it plain. A "style" takes "indent" 0
    /// to 250, "text_rotation" 0 to 180 or 255 (vertical) and "reading_order" 0, 1 or 2. "copy_style" copies no
    /// merged range and no conditional format, reads its source in this workbook only (a cell of another workbook
    /// is refused) and takes "to" as cells, whole columns ("C:E") or whole rows ("2:5"). A column "width" is above
    /// 0 and at most 255, a row "height" above 0 and at most 409.5. {"columns": "A:C", "autofit": true} sets the
    /// widths the cells need (with "min", "max" and "autofit_rows": "2:100", the rows read), {"rows": "2:40",
    /// "autofit": true} the heights. An "add_table" needs plain, unique, non-empty header cells; with "totals_row"
    /// the row under the range (Total in the first column, a SUBTOTAL in the last) must be free. A conditional
    /// format's "style" has no font name, font size, alignment or diagonal border, and a border names one side
    /// with its colour ("border_bottom", "border_bottom_color"). A hyperlink "target" is written as given, no
    /// scheme added. In "page_setup", "orientation" is portrait, landscape or default (the printer's), "scale" is
    /// 10 to 400, margins and breaks cannot be changed, and the even and first headers and footers print only with
    /// "different_odd_even" and "different_first". A "print_titles" entry clears the rows or the columns it does
    /// not give. "define_name" refuses the built-in "_xlnm." names. A Strict Open XML workbook reads its custom
    /// properties as none and refuses an edit of them. What Excel would repair is refused, as for `set`.
    ///
    /// Python: none, each kind of edit has its own call.
    Edit {
        file: PathBuf,
        /// The JSON file of the edits
        #[arg(long, value_name = "EDITS.json")]
        map: PathBuf,
        /// The file to write, never the input and never replaced unless --force
        ///
        /// The extension names the class that is written (.xlsx, .xlsm, .xltx, .xltm); it is not checked against the
        /// input, and one that names another format (.xls, .ods, .csv, .pdf...) is refused. An existing output is
        /// refused with exit status 1 and a note to pass --force.
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Replace the output when it exists
        #[arg(long)]
        force: bool,
        /// Do not calculate the formulas: their cached values stay as they were and Excel calculates them on open
        ///
        /// Without it, the formulas the command changed, and those that read them, are calculated.
        #[arg(long)]
        no_calc: bool,
        /// Drop every formula's cached value, so that LibreOffice computes them on open
        ///
        /// A function LibreOffice lacks then shows an error; Excel and Google Sheets calculate an edited workbook anyway.
        #[arg(long)]
        drop_cached_values: bool,
        /// Output the result as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    #[command(flatten)]
    Layout(layout::LayoutCommand),
    /// The autofilter of a sheet or a table: put, list, filter a column, clear, reapply, remove
    ///
    /// A filter hides the rows that do not pass in the same call; editing a
    /// cell does not change them until `filter reapply`.
    Filter {
        file: PathBuf,
        #[command(subcommand)]
        command: Box<filter::FilterCommand>,
    },
    /// Sort the rows of a range, a table or the sheet's filter by one or more columns
    ///
    /// Numbers, then text, then FALSE and TRUE, then errors, blanks last
    /// (the reverse but the blanks when descending); equal rows keep their
    /// order. The cells of each row move with their formulas written as if
    /// copied, notes and links; a row keeps its height and visibility. A
    /// range is sorted exactly as given, never widened. Rows a filter hides
    /// do not move. A sort that cannot be made whole (a merge, an array
    /// formula, a range that cuts a table) is refused and writes nothing.
    /// Values not known to be current are calculated first; only a key formula that cannot be calculated (a
    /// function not computed yet, calculation set to manual) is refused, so a key that holds no formula is fine
    /// after any edit.
    ///
    /// Python: `Worksheet.sort`.
    Sort(sort::SortArgs),
    /// Add, rename, remove, move, hide or show a sheet
    ///
    /// Everything that follows a sheet follows it: the formulas, names,
    /// conditional formats, validations, charts and links that read it, and
    /// the parts only it used. A change that cannot be made whole (the last
    /// sheet, a form control linked to the sheet) is refused and writes
    /// nothing.
    Sheet {
        file: PathBuf,
        #[command(subcommand)]
        command: SheetCommand,
    },
    /// Insert rows before the rows ROWS names (`5:6` inserts two)
    ///
    /// Every reference follows: formulas, names, tables, merges, validations,
    /// conditional formats, links, shapes, notes, the filter, panes and
    /// breaks. The new rows take the formats of the row above. A change that
    /// cannot be made whole (rows through an array formula, a table's header
    /// cut, content pushed off the sheet) is refused and writes nothing.
    ///
    /// Python: `Worksheet.insert_rows`.
    InsertRows {
        file: PathBuf,
        /// The rows, as Excel's selection reads: `5`, `5:6`
        rows: String,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Copy the rows ROWS names (`5:9`) as a block to the row --to
    ///
    /// The copy is inserted before that row as `insert-rows` inserts rows
    /// (every reference follows), or written over the rows from it with
    /// --overwrite. Each copied row takes its height, style and outline level,
    /// its cells with their formats, values and formulas (written as copies:
    /// a relative reference shifts, an absolute one stays); a hidden row is
    /// copied shown. Merges inside the rows are copied, and the validations
    /// and conditional formats that cover them cover the copy. Notes, links,
    /// pictures, shapes and charts are not copied, and a table is not
    /// duplicated. --formats-only copies the formats and no value: inserted
    /// rows are empty, rows written over (--overwrite) keep their values and
    /// formulas and take the formats, as Paste Formats does. A copy that
    /// cannot be made whole (a merge or an array formula cut, a data table or
    /// a pivot table in the rows, the header of a table overwritten) is
    /// refused and writes nothing.
    ///
    /// Python: `Worksheet.copy_rows`.
    CopyRows(copy_rows::CopyRowsArgs),
    /// Delete the rows ROWS names (`5:6`); references to them become #REF!
    ///
    /// Python: `Worksheet.delete_rows`.
    DeleteRows {
        file: PathBuf,
        /// The rows, as Excel's selection reads: `5`, `5:6`
        rows: String,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Insert columns before the columns COLUMNS names (`C:D` inserts two)
    ///
    /// Python: `Worksheet.insert_columns`.
    InsertColumns {
        file: PathBuf,
        /// The columns, as Excel's selection reads: `C`, `C:D`
        columns: String,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Delete the columns COLUMNS names (`C:D`); references to them become #REF!
    ///
    /// Python: `Worksheet.delete_columns`.
    DeleteColumns {
        file: PathBuf,
        /// The columns, as Excel's selection reads: `C`, `C:D`
        columns: String,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Write a value or a formula into a cell
    ///
    /// VALUE is read as a CSV import reads a field: a number (no leading
    /// zero, at most 15 significant digits), TRUE or FALSE, a date
    /// YYYY-MM-DD with a time or not, an empty text clearing the cell, any
    /// other text as it is; a text that starts with `=` and reads as a formula
    /// is stored as text, with a note on stderr. --text keeps it text without
    /// the note, --formula makes it a formula.
    /// Options go before or after CELL and VALUE; a VALUE that starts with `-`
    /// and is not a number goes last, after `--`.
    ///
    /// What Excel would repair is refused: a value in a merged range other than in its first cell, one cell of an
    /// array formula, a table header that is not plain unique text, a cell of a pivot table, a sheet name Excel
    /// rejects, and a formula whose syntax or number of arguments is wrong. A sheet name with a space is quoted in a
    /// formula (`'Q1 data'!B3`).
    ///
    /// Python: `Worksheet.set_value`, `Worksheet.set_formula`.
    Set {
        file: PathBuf,
        /// A1 reference of the cell, with a sheet prefix or not ('Q1 data'!B3)
        cell: String,
        /// The value, or the formula with --formula. A negative number is a
        /// value; any other text that starts with `-` goes after `--`, the
        /// options before it (`set FILE A1 --formula -o OUT -- -A1*2`)
        #[arg(allow_negative_numbers = true)]
        value: String,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        /// Write VALUE as text, whatever it looks like
        #[arg(long, conflicts_with = "formula")]
        text: bool,
        /// VALUE is a formula, as Excel displays it (an `=` is accepted)
        #[arg(long)]
        formula: bool,
        /// The formula is in the form the file stores (`_xlfn.XLOOKUP(...)`)
        #[arg(long, requires = "formula")]
        stored: bool,
        /// A dynamic array formula that spills from the cell (Excel 365), over
        /// its result's range, or the most the data can fill, when the formula
        /// gives it or the calculation sizes it; one that is not calculated
        /// and gives no size is stored on its cell alone (Google Sheets then
        /// shows its first value alone) and a note on stderr says so: give the
        /// range with --spill-range
        #[arg(long, requires = "formula")]
        spill: bool,
        /// A dynamic array formula that spills over this range, from the cell
        /// (`J2:J5`): Google Sheets spills it too
        #[arg(
            long,
            requires = "formula",
            conflicts_with = "spill",
            value_name = "RANGE"
        )]
        spill_range: Option<String>,
        /// The file to write, never the input and never replaced unless --force
        ///
        /// The extension names the class that is written (.xlsx, .xlsm, .xltx, .xltm); it is not checked against the
        /// input, and one that names another format (.xls, .ods, .csv, .pdf...) is refused. An existing output is
        /// refused with exit status 1 and a note to pass --force.
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Replace the output when it exists
        #[arg(long)]
        force: bool,
        /// Do not calculate the formulas: their cached values stay as they were and Excel calculates them on open
        ///
        /// Without it, the formulas the command changed, and those that read them, are calculated.
        #[arg(long)]
        no_calc: bool,
        /// Drop every formula's cached value, so that LibreOffice computes them on open
        ///
        /// A function LibreOffice lacks then shows an error; Excel and Google Sheets calculate an edited workbook anyway.
        #[arg(long)]
        drop_cached_values: bool,
        /// Output the result as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Calculate the formulas of a workbook: check its cached values, or write the computed ones
    ///
    /// Without -o, every formula is calculated again and the ones whose
    /// cached value differs are listed (volatile ones, which Excel
    /// calculates on every open, only with --all); a number is the same
    /// when the computed one, rounded to the digits the cache is written
    /// with (10 at least), is the cache. With -o, the workbook is
    /// written with the computed values. A formula the evaluator does not
    /// compute yet keeps its old value and is listed as skipped.
    ///
    /// Python: `Workbook.recalculate`.
    Calc {
        file: PathBuf,
        /// List the volatile formulas (TODAY, RAND...) among the differences
        #[arg(long)]
        all: bool,
        /// The time TODAY and NOW read, `2026-11-28T10:00:00` (the clock by default)
        #[arg(long, value_name = "TIME")]
        now: Option<String>,
        /// Exit with status 1 when a cached value differs
        #[arg(long)]
        exit_code: bool,
        /// The file to write with the computed values, never the input and never replaced unless --force
        ///
        /// The extension names the class that is written (.xlsx, .xlsm, .xltx, .xltm); it is not checked against the
        /// input, and one that names another format (.xls, .ods, .csv, .pdf...) is refused. An existing output is
        /// refused with exit status 1 and a note to pass --force.
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
        /// Replace the output when it exists
        #[arg(long)]
        force: bool,
        /// Output the result as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Write a CSV file into a sheet, from a cell
    ///
    /// The rectangle the CSV covers is written, an empty field clearing its
    /// cell. UTF-8, a byte order mark skipped. Fields are typed strictly: a
    /// number (no leading zero, at most 15 significant digits), TRUE or
    /// FALSE, a date YYYY-MM-DD with a time or not, the rest text (a leading
    /// = included: a CSV holds no formula).
    ///
    /// Python: `Worksheet.import_csv`.
    ImportCsv {
        file: PathBuf,
        /// The CSV file
        csv: PathBuf,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        /// The cell of the first field
        #[arg(long, default_value = "A1")]
        at: String,
        /// Keep every field text
        #[arg(long)]
        text: bool,
        /// The file to write, never the input and never replaced unless --force
        ///
        /// The extension names the class that is written (.xlsx, .xlsm, .xltx, .xltm); it is not checked against the
        /// input, and one that names another format (.xls, .ods, .csv, .pdf...) is refused. An existing output is
        /// refused with exit status 1 and a note to pass --force.
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Replace the output when it exists
        #[arg(long)]
        force: bool,
        /// Do not calculate the formulas: their cached values stay as they were and Excel calculates them on open
        ///
        /// Without it, the formulas the command changed, and those that read them, are calculated.
        #[arg(long)]
        no_calc: bool,
        /// Drop every formula's cached value, so that LibreOffice computes them on open
        ///
        /// A function LibreOffice lacks then shows an error; Excel and Google Sheets calculate an edited workbook anyway.
        #[arg(long)]
        drop_cached_values: bool,
        /// Output the result as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
}

impl Cli {
    /// Whether the command only prints help for an agent (`api`, `guide`)
    /// and writes no workbook, so that `--encrypt` means nothing to it.
    pub fn writes_nothing(&self) -> bool {
        matches!(self.command, Command::Api { .. } | Command::Guide { .. })
    }
}

/// Runs a parsed `oxoffice xlsx` command. A failure prints its error and
/// ends the process with status 1.
pub fn run(cli: Cli) {
    if let Command::Guide { args, all, json } = &cli.command {
        oxoffice_cli_support::guide::run("xlsx", guide_pages(), args, *all, *json);
        return;
    }
    if let Command::Api { words, all, json } = &cli.command {
        oxoffice_cli_support::api::run(API_INDEX, "xlsx", words, *all, *json);
        return;
    }
    let mut differs = false;
    let exit_code = matches!(
        cli.command,
        Command::Diff {
            exit_code: true,
            ..
        }
    );
    let result = match cli.command {
        Command::Diff {
            old,
            new,
            sheet,
            align,
            form,
            json,
            exit_code: _,
        } => diff(&old, &new, &sheet, align, form, json).map(|found| differs = found),
        Command::Inspect { file, json } => inspect(&file, json),
        Command::Convert {
            file,
            to,
            output,
            force,
            sheet,
            font_dir,
            bundled_fonts_only,
            system_fonts,
            dpi,
            pages,
            quality,
            transparent,
            date,
            locale,
            strict,
            json,
        } => render::convert(
            &file,
            &to,
            output.as_deref(),
            force,
            &render::Render {
                sheets: &sheet,
                font_dir: font_dir.as_deref(),
                bundled_fonts_only,
                system_fonts,
                date: date.as_deref(),
                locale: locale.as_deref(),
                strict,
                json,
            },
            &render::Images {
                dpi,
                pages: pages.as_deref(),
                quality,
                transparent,
            },
        ),
        Command::Render {
            file,
            output,
            force,
            sheet,
            font_dir,
            bundled_fonts_only,
            system_fonts,
            dpi,
            pages,
            format,
            quality,
            transparent,
            date,
            locale,
            strict,
            json,
        } => render::render_pages(
            &file,
            output.as_deref(),
            force,
            &format,
            &render::Render {
                sheets: &sheet,
                font_dir: font_dir.as_deref(),
                bundled_fonts_only,
                system_fonts,
                date: date.as_deref(),
                locale: locale.as_deref(),
                strict,
                json,
            },
            &render::Images {
                dpi,
                pages: pages.as_deref(),
                quality,
                transparent,
            },
        ),
        Command::New {
            sheets,
            output,
            force,
            json,
        } => new(&sheets, &output, force, json),
        Command::Edit {
            file,
            map,
            output,
            force,
            drop_cached_values,
            no_calc,
            json,
        } => edit_workbook(
            &file,
            &map,
            &Output {
                path: output,
                force,
                drop_cached_values,
                no_calc,
                json,
            },
        ),
        Command::Sheet { file, command } => sheet_command(&file, command),
        Command::Layout(command) => layout::run(command),
        Command::Filter { file, command } => filter::run(file, *command),
        Command::Comment {
            file,
            action,
            cell,
            text,
            author,
            sheet,
            at,
            width,
            height,
            output,
        } => comment::run(
            file,
            &action,
            &cell,
            text,
            &author,
            sheet.as_deref(),
            at.as_deref(),
            (width, height),
            output,
        ),
        Command::RepairThreads { file, output } => comment::repair(&file, output),
        Command::Sort(args) => sort::run(args),
        Command::CopyRows(args) => copy_rows::run(args),
        Command::InsertRows {
            file,
            rows,
            sheet,
            output,
        } => grid_change(&file, sheet.as_deref(), "insert-rows", &rows, output.into()),
        Command::DeleteRows {
            file,
            rows,
            sheet,
            output,
        } => grid_change(&file, sheet.as_deref(), "delete-rows", &rows, output.into()),
        Command::InsertColumns {
            file,
            columns,
            sheet,
            output,
        } => grid_change(
            &file,
            sheet.as_deref(),
            "insert-columns",
            &columns,
            output.into(),
        ),
        Command::DeleteColumns {
            file,
            columns,
            sheet,
            output,
        } => grid_change(
            &file,
            sheet.as_deref(),
            "delete-columns",
            &columns,
            output.into(),
        ),
        Command::Set {
            file,
            cell,
            value,
            sheet,
            text,
            formula,
            stored,
            spill,
            spill_range,
            output,
            force,
            drop_cached_values,
            no_calc,
            json,
        } => (|| -> Result<()> {
            let input = if formula {
                let spill = match spill_range {
                    Some(range) => Some(spill_option(&range)?),
                    None => spill.then_some(Spill::Anchor),
                };
                CellInput::Formula(value, FormulaOptions { stored, spill })
            } else if text {
                CellInput::Value(if value.is_empty() {
                    Value::Empty
                } else {
                    Value::Text(value)
                })
            } else {
                CellInput::infer(&value)
            };
            set(
                &file,
                &cell,
                sheet.as_deref(),
                input,
                text,
                &Output {
                    path: output,
                    force,
                    drop_cached_values,
                    no_calc,
                    json,
                },
            )
        })(),
        Command::ImportCsv {
            file,
            csv,
            sheet,
            at,
            text,
            output,
            force,
            drop_cached_values,
            no_calc,
            json,
        } => import_csv(
            &file,
            &csv,
            sheet.as_deref(),
            &at,
            !text,
            &Output {
                path: output,
                force,
                drop_cached_values,
                no_calc,
                json,
            },
        ),
        Command::Calc {
            file,
            all,
            now,
            exit_code,
            output,
            force,
            json,
        } => calc(
            &file,
            all,
            now.as_deref(),
            exit_code,
            output.as_deref(),
            force,
            json,
        ),
        Command::Text {
            file,
            json,
            markdown,
            sheet,
        } => text(&file, json, markdown, &sheet),
        Command::Csv {
            file,
            sheet,
            raw,
            delimiter,
            bom,
            output,
            force,
        } => csv(
            &file,
            sheet.as_deref(),
            raw,
            &delimiter,
            bom,
            output.as_deref(),
            force,
        ),
        Command::Cells {
            file,
            range,
            sheet,
            json,
            compact,
            styled,
        } => cells(&file, &range, sheet.as_deref(), json, compact, styled),
        Command::Comments { file, sheet, json } => comments(&file, &sheet, json),
        Command::Grid { file, sheet, json } => grid(&file, &sheet, json),
        Command::Names { file, json } => objects::names_command(&file, json),
        Command::Tables { file, json } => objects::tables_command(&file, json),
        Command::Api { .. } => unreachable!("the API search is dispatched above"),
        Command::Guide { .. } => unreachable!("the guide is dispatched above"),
    };
    let flushed = io::stdout().flush();
    if let Err(error) = result.and(flushed.map_err(Into::into)) {
        eprintln!("Error: {error}");
        let code = oxoffice_cli_support::exit_code(&*error);
        process::exit(if code != 1 {
            code
        } else if exit_code {
            2
        } else {
            1
        });
    }
    if exit_code && differs {
        process::exit(1);
    }
}

fn class_name(class: WorkbookClass) -> &'static str {
    match class {
        WorkbookClass::Workbook => "workbook",
        WorkbookClass::MacroEnabledWorkbook => "macro-enabled workbook",
        WorkbookClass::Template => "template",
        WorkbookClass::MacroEnabledTemplate => "macro-enabled template",
    }
}

/// The sheet `spec` names: a name (exact, then in any case), else a number
/// from 1.
fn sheet<'a>(workbook: &'a Workbook, spec: &str) -> Result<Worksheet<'a>> {
    workbook
        .sheet(spec)
        .or_else(|| {
            spec.parse::<usize>()
                .ok()
                .and_then(|number| number.checked_sub(1))
                .and_then(|position| workbook.sheet_at(position))
        })
        .ok_or_else(|| format!("no sheet is named or numbered {spec}").into())
}

/// The sheets `specs` name, or every sheet when they name none.
fn sheets<'a>(workbook: &'a Workbook, specs: &[String]) -> Result<Vec<Worksheet<'a>>> {
    if specs.is_empty() {
        return Ok(workbook.sheets().collect());
    }
    specs.iter().map(|spec| sheet(workbook, spec)).collect()
}

/// The sheet `spec` names, or the first visible worksheet.
fn sheet_or_first<'a>(workbook: &'a Workbook, spec: Option<&str>) -> Result<Worksheet<'a>> {
    match spec {
        Some(spec) => sheet(workbook, spec),
        None => workbook
            .sheets()
            .find(|sheet| {
                sheet.kind() == SheetKind::Worksheet && sheet.state() == SheetState::Visible
            })
            .ok_or_else(|| "the workbook has no visible worksheet: name one with --sheet".into()),
    }
}

fn inspect(file: &Path, as_json: bool) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let date1904 = workbook.date_system() == DateSystem::Date1904;
    let mut out = io::stdout().lock();
    if as_json {
        let mut sheets = Vec::new();
        for sheet in workbook.sheets() {
            let worksheet = sheet.kind() == SheetKind::Worksheet;
            let page_setup = if worksheet {
                json::page_setup(&sheet.page_setup()?)
            } else {
                serde_json::Value::Null
            };
            let used_range = sheet.used_range()?;
            let used_range_including_styled = sheet.used_range_including_styled()?;
            sheets.push(json!({
                "sheet": sheet.position() + 1,
                "name": sheet.name(),
                "state": sheet.state().as_str(),
                "kind": sheet.kind().as_str(),
                "used_range": used_range.map(|range| range.to_string()),
                "used_range_including_styled": used_range_including_styled.map(|range| range.to_string()),
                "show_gridlines": if worksheet { json!(sheet.show_gridlines()?) } else { serde_json::Value::Null },
                "tab_color": if worksheet { json!(sheet.tab_color()?) } else { serde_json::Value::Null },
                "page_setup": page_setup,
                "objects": if worksheet { objects::sheet_objects(&sheet) } else { serde_json::Value::Null },
            }));
        }
        let record = json_envelope(json!({
            "file": file.display().to_string(),
            "class": class_name(workbook.class()),
            "date1904": date1904,
            "active_sheet": workbook.active_sheet().map(|sheet| sheet.name().to_owned()),
            "recalculation_needed": workbook.recalculation_needed(),
            "metadata": properties::metadata(workbook.core_properties()),
            "app_properties": properties::application(workbook.application_properties()),
            "custom_properties": properties::custom(workbook.custom_properties()),
            "names": workbook.names().iter().map(objects::name).collect::<Vec<_>>(),
            "sheets": sheets,
        }))?;
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    writeln!(out, "File: {}", file.display())?;
    writeln!(out, "Class: {}", class_name(workbook.class()))?;
    writeln!(
        out,
        "Date system: {}",
        if date1904 { "1904" } else { "1900" }
    )?;
    if workbook.recalculation_needed() {
        writeln!(
            out,
            "Recalculation: asked on open, cached values may be stale"
        )?;
    }
    writeln!(out, "Sheets: {}", workbook.sheets().len())?;
    for sheet in workbook.sheets() {
        let mut details = vec![sheet.kind().as_str().to_owned()];
        if sheet.state() != SheetState::Visible {
            details.push(sheet.state().as_str().to_owned());
        }
        if let Some(used) = sheet.used_range()? {
            details.push(used.to_string());
        }
        writeln!(
            out,
            "  {}. {} ({})",
            sheet.position() + 1,
            sheet.name(),
            details.join(", ")
        )?;
    }
    Ok(())
}

fn new(sheets: &[String], output: &Path, force: bool, as_json: bool) -> Result<()> {
    ensure_new_output_allowed(output, force)?;
    let workbook = if sheets.is_empty() {
        Workbook::new()
    } else {
        Workbook::with_sheet_names(sheets)?
    };
    save_workbook(&workbook, output, SaveOptions::default())?;
    written(
        "new",
        json!({"sheets": workbook.sheets().map(|sheet| sheet.name().to_owned()).collect::<Vec<_>>()}),
        output,
        as_json,
    )
}

/// The range `--spill-range` gives a spilling formula.
fn spill_option(range: &str) -> Result<Spill> {
    CellRange::parse(range)
        .map(Spill::Range)
        .ok_or_else(|| format!("--spill-range takes a range such as J2:J5, not {range:?}").into())
}

/// Where an edited workbook is written, and how.
struct Output {
    path: PathBuf,
    force: bool,
    drop_cached_values: bool,
    no_calc: bool,
    json: bool,
}

impl Output {
    /// Saves `workbook` with the options asked, and reports it.
    fn save(
        &self,
        workbook: &mut Workbook,
        operation: &str,
        detail: serde_json::Value,
    ) -> Result<()> {
        report_notes(workbook);
        report_skipped(workbook);
        report_threads(workbook);
        let options = SaveOptions {
            drop_cached_values: self.drop_cached_values,
            ..SaveOptions::default()
        };
        save_workbook(workbook, &self.path, options)?;
        written(operation, detail, &self.path, self.json)
    }
}

/// A position counted from 1 as a 0-based one, in a workbook of `count`
/// sheets (`at_end`: the place after the last counts): the facade's messages
/// count from 0, the command line's from 1.
fn from_one(position: usize, what: &str, count: usize, at_end: bool) -> Result<usize> {
    let last = count + usize::from(at_end);
    if position == 0 {
        return Err(format!("{what} is a position, a number from 1").into());
    }
    if position > last {
        return Err(format!(
            "{what} {position} is past the end: the workbook has {count} sheets, numbered from 1"
        )
        .into());
    }
    Ok(position - 1)
}

fn sheet_command(file: &Path, command: SheetCommand) -> Result<()> {
    match command {
        SheetCommand::Add { name, at, output } => sheet_edit(file, output.into(), |workbook| {
            let count = workbook.sheets().len();
            let at = match at {
                Some(at) => from_one(at, "--at", count, true)?,
                None => count,
            };
            workbook.insert_sheet(&name, at)?;
            Ok(json!({"action": "add", "sheet": at + 1, "name": name}))
        }),
        SheetCommand::Rename { old, new, output } => sheet_edit(file, output.into(), |workbook| {
            let old = sheet(workbook, &old)?.name().to_owned();
            workbook.rename_sheet(&old, &new)?;
            Ok(json!({"action": "rename", "from": old, "to": new}))
        }),
        SheetCommand::Remove { name, output } => sheet_edit(file, output.into(), |workbook| {
            let name = sheet(workbook, &name)?.name().to_owned();
            workbook.remove_sheet(&name)?;
            Ok(json!({"action": "remove", "name": name}))
        }),
        SheetCommand::Move { name, to, output } => sheet_edit(file, output.into(), |workbook| {
            let to = from_one(to, "--to", workbook.sheets().len(), false)?;
            let name = sheet(workbook, &name)?.name().to_owned();
            workbook.move_sheet(&name, to)?;
            Ok(json!({"action": "move", "name": name, "sheet": to + 1}))
        }),
        SheetCommand::Hide { name, very, output } => sheet_edit(file, output.into(), |workbook| {
            let name = sheet(workbook, &name)?.name().to_owned();
            let state = if very {
                SheetState::VeryHidden
            } else {
                SheetState::Hidden
            };
            workbook.set_sheet_state(&name, state)?;
            Ok(json!({"action": "hide", "name": name, "state": state.as_str()}))
        }),
        SheetCommand::Show { name, output } => sheet_edit(file, output.into(), |workbook| {
            let name = sheet(workbook, &name)?.name().to_owned();
            workbook.set_sheet_state(&name, SheetState::Visible)?;
            Ok(json!({"action": "show", "name": name}))
        }),
    }
}

/// `insert-rows`, `delete-rows`, `insert-columns`, `delete-columns`: one
/// change of the grid of a sheet.
fn grid_change(
    file: &Path,
    spec: Option<&str>,
    action: &str,
    span: &str,
    output: Output,
) -> Result<()> {
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let mut workbook = crate::open_workbook(file)?;
    let position = sheet_or_first(&workbook, spec)?.position();
    let mut sheet = workbook
        .sheet_at_mut(position)
        .expect("a position just found");
    match action {
        "insert-rows" => sheet.insert_rows(span)?,
        "delete-rows" => sheet.delete_rows(span)?,
        "insert-columns" => sheet.insert_columns(span)?,
        _ => sheet.delete_columns(span)?,
    }
    let name = sheet.name().to_owned();
    output.save(
        &mut workbook,
        action,
        json!({"sheet": position + 1, "name": name, "span": span}),
    )
}

/// Opens `file`, makes the change `edit` makes, and writes the result.
fn sheet_edit(
    file: &Path,
    output: Output,
    edit: impl FnOnce(&mut Workbook) -> Result<serde_json::Value>,
) -> Result<()> {
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let mut workbook = crate::open_workbook(file)?;
    let detail = edit(&mut workbook)?;
    output.save(&mut workbook, "sheet", detail)
}

fn edit_workbook(file: &Path, map: &Path, output: &Output) -> Result<()> {
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let edits =
        edit::parse(&std::fs::read_to_string(map).map_err(oxoffice_cli_support::io_at(map))?)?;
    let mut workbook = crate::open_workbook(file)?;
    // The map is one call: the formulas are calculated once, at its end.
    workbook.set_calculation(Calculation::Manual)?;
    edit::apply(&mut workbook, &edits)?;
    if !output.no_calc {
        workbook.set_calculation(Calculation::Automatic)?;
    }
    output.save(&mut workbook, "edit", json!({"edits": edits.len()}))
}

/// The position of the sheet a cell's prefix or `--sheet` names, or of the
/// first visible worksheet, and the reference without its prefix.
fn sheet_position<'r>(
    workbook: &Workbook,
    reference: &'r str,
    spec: Option<&str>,
) -> Result<(usize, &'r str)> {
    let (prefix, reference) = split_sheet(reference);
    let position = match (prefix, spec) {
        (Some(_), Some(_)) => {
            return Err("the cell names its sheet: drop --sheet, or the sheet prefix".into());
        }
        (Some(name), None) => workbook
            .sheet(&name)
            .ok_or_else(|| format!("no sheet is named {name}"))?
            .position(),
        (None, spec) => sheet_or_first(workbook, spec)?.position(),
    };
    Ok((position, reference))
}

fn set(
    file: &Path,
    cell: &str,
    spec: Option<&str>,
    input: CellInput,
    forced_text: bool,
    output: &Output,
) -> Result<()> {
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let mut workbook = crate::open_workbook(file)?;
    if output.no_calc {
        workbook.set_calculation(Calculation::Manual)?;
    }
    let (position, reference) = sheet_position(&workbook, cell, spec)?;
    let mut sheet = workbook
        .sheet_at_mut(position)
        .expect("a position just found");
    sheet.set_value(reference, input)?;
    let name = sheet.name().to_owned();
    if forced_text {
        // `--text` is the caller's word that the text is meant.
        workbook.take_notes();
    }
    output.save(
        &mut workbook,
        "set",
        json!({"sheet": position + 1, "name": name, "cell": reference}),
    )
}

fn import_csv(
    file: &Path,
    csv: &Path,
    spec: Option<&str>,
    at: &str,
    infer: bool,
    output: &Output,
) -> Result<()> {
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let text = std::fs::read(csv).map_err(oxoffice_cli_support::io_at(csv))?;
    let mut workbook = crate::open_workbook(file)?;
    if output.no_calc {
        workbook.set_calculation(Calculation::Manual)?;
    }
    let (position, reference) = sheet_position(&workbook, at, spec)?;
    let mut sheet = workbook
        .sheet_at_mut(position)
        .expect("a position just found");
    sheet.import_csv(reference, &text, CsvImport { infer })?;
    let name = sheet.name().to_owned();
    output.save(
        &mut workbook,
        "import-csv",
        json!({"sheet": position + 1, "name": name, "at": reference}),
    )
}

/// Tells on stderr the formulas that keep their old value.
fn report_skipped(workbook: &Workbook) {
    if let Some(summary) = oxoffice_xlsx::Skipped::summary(&workbook.skipped_formulas(), 5) {
        eprintln!("{summary}; Excel recalculates them on open");
    }
}

/// Tells on stderr the comment threads that only one of Excel and Google
/// Sheets shows well.
fn report_threads(workbook: &mut Workbook) {
    if let Ok(count) = workbook.threads_needing_repair()
        && count > 0
    {
        let (noun, verb) = if count == 1 {
            ("thread is", "it")
        } else {
            ("threads are", "them")
        };
        eprintln!(
            "note: {count} comment {noun} in the form of only one of Excel and Google Sheets, so the other shows {verb} spoilt; `oxoffice xlsx repair-threads` makes {verb} show in both"
        );
    }
}

/// Tells on stderr what the edits did that a caller may not have meant.
fn report_notes(workbook: &mut Workbook) {
    for note in workbook.take_notes() {
        match note {
            oxoffice_xlsx::EditNote::TextReadsAsFormula { sheet, cell, text } => eprintln!(
                "note: {sheet}!{cell} holds the text {text:?}, stored as text, not a formula; write a formula with set --formula or an edit entry \"formula\" (set --text keeps text without this note)"
            ),
            oxoffice_xlsx::EditNote::SpillWithoutRange { sheet, cell } => eprintln!(
                "note: {sheet}!{cell} spills, but its text gives no range and it is not calculated: it is stored on its cell alone and Google Sheets shows one value; give the range with --spill-range (\"spill\": \"J2:J5\" in an edit entry)"
            ),
        }
    }
}

/// `2026-11-28T10:00:00` as a time.
fn parse_time(text: &str) -> Result<DateTime> {
    let bad = || format!("--now is a time like 2026-11-28T10:00:00, not {text:?}");
    let (date, time) = text.split_once(['T', ' ']).unwrap_or((text, "00:00:00"));
    let number = |part: Option<&str>| -> Result<u32> {
        Ok(part.ok_or_else(bad)?.parse().map_err(|_| bad())?)
    };
    let mut date = date.split('-');
    let mut time = time.split(':');
    Ok(DateTime {
        year: number(date.next())? as i32,
        month: number(date.next())?,
        day: number(date.next())?,
        hour: number(time.next())?,
        minute: number(time.next())?,
        second: time.next().map_or(Ok(0), |s| number(Some(s)))?,
        millisecond: 0,
    })
}

/// A formula cell with its cached value.
struct FormulaCell {
    sheet: String,
    cell: String,
    formula: String,
    value: Value,
    stale: bool,
}

/// The formula cells of a workbook with their cached value.
fn formula_values(workbook: &Workbook) -> Result<Vec<FormulaCell>> {
    let mut found = Vec::new();
    for sheet in workbook.sheets() {
        let Some(used) = sheet.used_range()? else {
            continue;
        };
        for cell in sheet.cells(&used.to_string())? {
            if let Some(formula) = cell.formula {
                found.push(FormulaCell {
                    sheet: sheet.name().to_owned(),
                    cell: cell.address.to_string(),
                    formula,
                    value: cell.value,
                    stale: cell.stale,
                });
            }
        }
    }
    Ok(found)
}

/// Whether `computed` is the number a file caches: equal to the last bits,
/// or equal once rounded to the significant digits the cache is written with
/// (its shortest decimal form, never fewer than 10: some producers write 10,
/// and a short cache such as `2` is as likely an exact one, so `2.4` differs).
fn same_number(cached: f64, computed: f64) -> bool {
    if (cached - computed).abs() <= 1e-15 * cached.abs().max(computed.abs()) {
        return true;
    }
    let shortest = format!("{cached:e}");
    let written = shortest.split('e').next().map_or(0, |mantissa| {
        mantissa.chars().filter(char::is_ascii_digit).count()
    });
    let digits = written.clamp(10, 17);
    format!("{computed:.*e}", digits - 1)
        .parse::<f64>()
        .is_ok_and(|rounded| rounded == cached)
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => same_number(*a, *b),
        (Value::Empty, Value::Number(n)) | (Value::Number(n), Value::Empty) => *n == 0.0,
        (a, b) => a == b,
    }
}

fn calc(
    file: &Path,
    all: bool,
    now: Option<&str>,
    exit_code: bool,
    output: Option<&Path>,
    force: bool,
    as_json: bool,
) -> Result<()> {
    if let Some(output) = output {
        ensure_output_paths_allowed(std::slice::from_ref(&output.to_path_buf()), file, force)?;
    }
    let mut workbook = crate::open_workbook(file)?;
    // A workbook that asks to be calculated on open marks every formula stale:
    // only in the others does stale tell a volatile formula.
    let asks = workbook.recalculation_needed();
    let before = formula_values(&workbook)?;
    let options = CalcOptions {
        now: now.map(parse_time).transpose()?,
        everything: true,
        ..CalcOptions::default()
    };
    let result = workbook.recalculate_with(options)?;
    let after = formula_values(&workbook)?;
    let skipped: Vec<(&str, String)> = result
        .skipped
        .iter()
        .map(|item| (item.sheet.as_str(), item.cell.to_string()))
        .collect();
    let mut differences = Vec::new();
    for (old, new) in before.iter().zip(&after) {
        let is_skipped = skipped
            .iter()
            .any(|(sheet, cell)| *sheet == old.sheet && *cell == old.cell);
        if !is_skipped && !same_value(&old.value, &new.value) && (all || asks || !old.stale) {
            differences.push((old, new));
        }
    }
    let show = |value: &Value| match value {
        Value::Empty => String::new(),
        Value::Number(number) => number.to_string(),
        Value::Text(text) => format!("{text:?}"),
        Value::Boolean(boolean) => boolean.to_string().to_uppercase(),
        Value::Error(error) => error.code().to_owned(),
    };
    if let Some(output) = output {
        report_skipped(&workbook);
        save_workbook(&workbook, output, SaveOptions::default())?;
    }
    let mut out = io::stdout().lock();
    if as_json {
        let payload = json!({
            "checked": before.len(),
            "computed": result.computed,
            "differences": differences.iter().map(|(old, new)| json!({
                "sheet": old.sheet, "cell": old.cell, "formula": old.formula,
                "cached": show(&old.value), "computed": show(&new.value),
            })).collect::<Vec<_>>(),
            "skipped": result.skipped.iter().map(|item| json!({
                "sheet": item.sheet, "cell": item.cell.to_string(), "reason": item.reason.to_string(),
            })).collect::<Vec<_>>(),
            "cycles": result.cycles.iter().map(|cycle| cycle.iter().map(|c| format!("{}!{}", c.sheet, c.cell)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "output": output.map(|path| path.display().to_string()),
        });
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&json_envelope(payload)?)?
        )?;
    } else {
        for (old, new) in &differences {
            writeln!(
                out,
                "{}!{}  {}  cached {}, computed {}",
                old.sheet,
                old.cell,
                old.formula,
                show(&old.value),
                show(&new.value)
            )?;
        }
        for item in &result.skipped {
            writeln!(
                out,
                "{}!{}  skipped: {}",
                item.sheet, item.cell, item.reason
            )?;
        }
        for cycle in &result.cycles {
            let cells: Vec<String> = cycle
                .iter()
                .map(|c| format!("{}!{}", c.sheet, c.cell))
                .collect();
            writeln!(out, "circular reference: {}", cells.join(" -> "))?;
        }
        writeln!(
            out,
            "{} formulas checked, {} differ, {} skipped",
            before.len(),
            differences.len(),
            result.skipped.len()
        )?;
        if let Some(output) = output {
            writeln!(out, "Written to {}", output.display())?;
        }
    }
    out.flush()?;
    if exit_code && !differences.is_empty() {
        process::exit(1);
    }
    Ok(())
}

/// Reports a file written: a schema-1 record, or a line.
fn written(operation: &str, detail: serde_json::Value, output: &Path, as_json: bool) -> Result<()> {
    let mut out = io::stdout().lock();
    if as_json {
        let mut payload = json!({
            "operation": operation,
            "output": output.display().to_string(),
        });
        let object = payload.as_object_mut().expect("literal is an object");
        if let serde_json::Value::Object(detail) = detail {
            object.extend(detail);
        }
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&json_envelope(payload)?)?
        )?;
    } else {
        writeln!(out, "Written to {}", output.display())?;
    }
    Ok(())
}

/// A sheet as tab-separated displayed texts: `# <name>`, then each row that
/// holds a value, from the first column of the used range; a sheet that
/// holds no cells is `# <name> (chartsheet)`, its kind named.
fn plain_text(sheet: &Worksheet<'_>) -> Result<String> {
    let mut out = match sheet.kind() {
        SheetKind::Worksheet => format!("# {}\n", sheet.name()),
        kind => format!("# {} ({})\n", sheet.name(), kind.as_str()),
    };
    let Some(used) = sheet.used_range()? else {
        return Ok(out);
    };
    let cells = sheet.cells(&used.to_string())?;
    let mut at = 0;
    while at < cells.len() {
        let row = cells[at].row();
        let end = at
            + cells[at..]
                .iter()
                .take_while(|cell| cell.row() == row)
                .count();
        let last = cells[end - 1].column();
        let mut fields = vec![""; (last - used.first.column + 1) as usize];
        for cell in &cells[at..end] {
            fields[(cell.column() - used.first.column) as usize] = &cell.text;
        }
        out.push_str(&fields.join("\t"));
        out.push('\n');
        at = end;
    }
    Ok(out)
}

fn text(file: &Path, as_json: bool, markdown: bool, specs: &[String]) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let sheets = sheets(&workbook, specs)?;
    let mut out = io::stdout().lock();
    if as_json {
        let mut records = Vec::new();
        for sheet in &sheets {
            let used = sheet.used_range()?;
            let cells = match used {
                Some(used) => sheet.cells(&used.to_string())?,
                None => Vec::new(),
            };
            records.push(json!({
                "sheet": sheet.position() + 1,
                "name": sheet.name(),
                "state": sheet.state().as_str(),
                "kind": sheet.kind().as_str(),
                "used_range": used.map(|range| range.to_string()),
                "cells": cells.iter().map(json::text_cell).collect::<Vec<_>>(),
                "merged": sheet.merged_ranges()?.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "comments": sheet.comments()?.iter().map(json::comment).collect::<Vec<_>>(),
            }));
        }
        let record = json_envelope(json!({
            "date1904": workbook.date_system() == DateSystem::Date1904,
            "recalculation_needed": workbook.recalculation_needed(),
            "sheets": records,
        }))?;
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    let sections = sheets
        .iter()
        .map(|sheet| {
            if markdown {
                Ok(sheet.to_markdown()?)
            } else {
                plain_text(sheet)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    write!(out, "{}", sections.join("\n"))?;
    Ok(())
}

fn csv(
    file: &Path,
    spec: Option<&str>,
    raw: bool,
    delimiter: &str,
    bom: bool,
    output: Option<&Path>,
    force: bool,
) -> Result<()> {
    let delimiter = match delimiter {
        "tab" => '\t',
        other => {
            let mut characters = other.chars();
            match (characters.next(), characters.next()) {
                (Some(character), None) if !matches!(character, '"' | '\r' | '\n') => character,
                _ => {
                    return Err(format!(
                        "--delimiter takes one character other than a quote or a line break, or `tab`, not {other:?}"
                    )
                    .into());
                }
            }
        }
    };
    let workbook = crate::open_workbook(file)?;
    let sheet = sheet_or_first(&workbook, spec)?;
    let text = sheet.to_csv(&CsvOptions {
        delimiter,
        raw,
        bom,
    })?;
    match output {
        Some(output) => {
            ensure_output_paths_allowed(&[output.to_path_buf()], file, force)?;
            let mut staged = StagedOutputSet::with_replace_existing(force);
            staged.stage_bytes(output, text.as_bytes())?;
            staged.publish()?;
        }
        None => io::stdout().lock().write_all(text.as_bytes())?,
    }
    Ok(())
}

/// A range with its sheet prefix, if any: `'Q1 data'!B3` gives `Q1 data`
/// and `B3`.
fn split_sheet(range: &str) -> (Option<String>, &str) {
    let Some((prefix, reference)) = range.rsplit_once('!') else {
        return (None, range);
    };
    let name = match prefix
        .strip_prefix('\'')
        .and_then(|quoted| quoted.strip_suffix('\''))
    {
        Some(quoted) => quoted.replace("''", "'"),
        None => prefix.to_owned(),
    };
    (Some(name), reference)
}

fn cells(
    file: &Path,
    range: &str,
    spec: Option<&str>,
    as_json: bool,
    compact: bool,
    styled: bool,
) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let (prefix, reference) = split_sheet(range);
    let sheet = match (prefix, spec) {
        (Some(_), Some(_)) => {
            return Err("the range names its sheet: drop --sheet, or the sheet prefix".into());
        }
        (Some(name), None) => workbook
            .sheet(&name)
            .ok_or_else(|| format!("no sheet is named {name}"))?,
        (None, spec) => sheet_or_first(&workbook, spec)?,
    };
    let (cells, rectangle) = if styled {
        (
            sheet.cells_including_styled(reference)?,
            sheet.range_including_styled(reference)?,
        )
    } else {
        (sheet.cells(reference)?, sheet.range(reference)?)
    };
    let mut out = io::stdout().lock();
    if as_json {
        let merged: Vec<String> = sheet
            .merged_ranges()?
            .iter()
            .filter(|merge| rectangle.is_some_and(|range| range.intersects(merge)))
            .map(ToString::to_string)
            .collect();
        let mut record = json_envelope(json!({
            "sheet": sheet.position() + 1,
            "name": sheet.name(),
            "range": reference,
            "cells": cells
                .iter()
                .map(|cell| {
                    let record = if compact {
                        json::compact_cell(cell)
                    } else {
                        json::full_cell(cell)
                    };
                    rich_text::with_runs(cell, record, compact)
                })
                .collect::<Vec<_>>(),
            "merged": merged,
        }))?;
        if compact {
            // One cell a line, inside the same pretty envelope.
            let cells = record
                .as_object_mut()
                .and_then(|object| object.remove("cells"))
                .unwrap_or_default();
            let lines = cells
                .as_array()
                .into_iter()
                .flatten()
                .map(|cell| Ok(format!("    {}", serde_json::to_string(cell)?)))
                .collect::<Result<Vec<_>>>()?;
            let list = if lines.is_empty() {
                "[]".to_owned()
            } else {
                format!("[\n{}\n  ]", lines.join(",\n"))
            };
            let rest = serde_json::to_string_pretty(&record)?;
            let rest = rest.strip_prefix("{\n").unwrap_or(&rest);
            writeln!(out, "{{\n  \"cells\": {list},\n{rest}")?;
            return Ok(());
        }
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    for cell in &cells {
        match &cell.formula {
            Some(formula) => writeln!(out, "{}\t{}\t={formula}", cell.address, cell.text)?,
            None => writeln!(out, "{}\t{}", cell.address, cell.text)?,
        }
    }
    Ok(())
}

fn grid(file: &Path, specs: &[String], as_json: bool) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let sheets: Vec<_> = sheets(&workbook, specs)?
        .into_iter()
        .filter(|sheet| !specs.is_empty() || sheet.kind() == SheetKind::Worksheet)
        .collect();
    let mut out = io::stdout().lock();
    if as_json {
        let mut records = Vec::new();
        for sheet in &sheets {
            records.push(json!({
                "sheet": sheet.position() + 1,
                "name": sheet.name(),
                "format": json::sheet_format(&sheet.sheet_format()?),
                "panes": json::panes(sheet.panes()?),
                "columns": sheet.column_dimensions()?.iter().map(json::column_dimension).collect::<Vec<_>>(),
                "rows": sheet.row_dimensions()?.iter().map(json::row_dimension).collect::<Vec<_>>(),
            }));
        }
        let record = json_envelope(json!({ "sheets": records }))?;
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    for sheet in &sheets {
        let format = sheet.sheet_format()?;
        writeln!(
            out,
            "{}: default column width {}, default row height {}{}",
            sheet.name(),
            format.default_column_width,
            format.default_row_height,
            if format.zero_height {
                ", unwritten rows hidden"
            } else {
                ""
            }
        )?;
        for column in sheet.column_dimensions()? {
            let span = if column.first == column.last {
                json::column_letters(column.first)
            } else {
                format!(
                    "{}:{}",
                    json::column_letters(column.first),
                    json::column_letters(column.last)
                )
            };
            let mut notes = Vec::new();
            if column.hidden {
                notes.push("hidden".to_owned());
            }
            if column.outline_level > 0 {
                notes.push(format!("level {}", column.outline_level));
            }
            let width = column
                .width
                .map_or("default".to_owned(), |width| width.to_string());
            writeln!(out, "  column {span}\twidth {width}\t{}", notes.join(", "))?;
        }
        for row in sheet.row_dimensions()? {
            let mut notes = Vec::new();
            if let Some(by) = row.hidden_by {
                notes.push(format!("hidden by {}", by.as_str()));
            }
            if row.outline_level > 0 {
                notes.push(format!("level {}", row.outline_level));
            }
            let height = row
                .height
                .map_or("default".to_owned(), |height| height.to_string());
            writeln!(
                out,
                "  row {}\theight {height}\t{}",
                row.row + 1,
                notes.join(", ")
            )?;
        }
    }
    Ok(())
}

fn comments(file: &Path, specs: &[String], as_json: bool) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let sheets = sheets(&workbook, specs)?;
    let mut out = io::stdout().lock();
    if as_json {
        let mut records = Vec::new();
        for sheet in &sheets {
            records.push(json!({
                "sheet": sheet.position() + 1,
                "name": sheet.name(),
                "comments": sheet.comments()?.iter().map(json::comment).collect::<Vec<_>>(),
            }));
        }
        let record = json_envelope(json!({ "sheets": records }))?;
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    for sheet in &sheets {
        for comment in sheet.comments()? {
            let resolved = if comment.resolved { ", resolved" } else { "" };
            writeln!(
                out,
                "{}!{} ({}{resolved}) {}: {}",
                sheet.name(),
                comment.address,
                comment.kind.as_str(),
                comment.author.as_deref().unwrap_or("unknown"),
                comment.text
            )?;
            for reply in &comment.replies {
                writeln!(
                    out,
                    "  reply {}: {}",
                    reply.author.as_deref().unwrap_or("unknown"),
                    reply.text
                )?;
            }
        }
    }
    Ok(())
}

/// How a value reads in a `diff` line.
fn diff_value(value: &Option<Value>) -> String {
    match value {
        None | Some(Value::Empty) => "(empty)".to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Text(text)) => format!("{text:?}"),
        Some(Value::Boolean(true)) => "TRUE".to_owned(),
        Some(Value::Boolean(false)) => "FALSE".to_owned(),
        Some(Value::Error(error)) => error.code().to_owned(),
    }
}

/// What a change of form says, in a `diff` line: `key old -> new` for a
/// change, `key value` for a rule added or removed, values as JSON.
fn form_detail(change: &oxoffice_xlsx::FormChange) -> String {
    change
        .changes
        .iter()
        .map(|(key, (old, new))| match change.kind {
            oxoffice_xlsx::FormChangeKind::Added => format!("{key} {new}"),
            oxoffice_xlsx::FormChangeKind::Removed => format!("{key} {old}"),
            oxoffice_xlsx::FormChangeKind::Changed => format!("{key} {old} -> {new}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The `diff` of two workbooks, printed; whether they differ.
fn diff(
    old: &Path,
    new: &Path,
    specs: &[String],
    align: AlignArg,
    form: bool,
    as_json: bool,
) -> Result<bool> {
    let (before, after) = (crate::open_workbook(old)?, crate::open_workbook(new)?);
    // A name, or a number from 1: each workbook names the sheet it has.
    let mut names: Vec<String> = Vec::new();
    for spec in specs {
        let found: Vec<String> = [&before, &after]
            .into_iter()
            .filter_map(|workbook| sheet(workbook, spec).ok())
            .map(|sheet| sheet.name().to_owned())
            .collect();
        if found.is_empty() {
            return Err(format!("no sheet is named or numbered {spec} in either workbook").into());
        }
        for name in found {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let options = DiffOptions {
        sheets: (!names.is_empty()).then_some(names),
        align: match align {
            AlignArg::Auto => oxoffice_xlsx::Align::Auto,
            AlignArg::None => oxoffice_xlsx::Align::None,
        },
        form,
    };
    let changes = oxoffice_xlsx::diff(&before, &after, &options)?;
    let mut out = io::stdout().lock();
    if as_json {
        writeln!(out, "{}", changes.to_json())?;
        return Ok(!changes.is_empty());
    }
    let mut order: Vec<&str> = Vec::new();
    let named = changes
        .sheets
        .iter()
        .map(|change| &change.sheet)
        .chain(changes.cells.iter().map(|change| &change.sheet))
        .chain(changes.comments.iter().map(|change| &change.sheet))
        .chain(changes.merges.iter().map(|change| &change.sheet))
        .chain(changes.rows.iter().map(|change| &change.sheet))
        .chain(changes.form.iter().map(|change| &change.sheet));
    for name in named {
        if !order.contains(&name.as_str()) {
            order.push(name);
        }
    }
    for name in order {
        writeln!(out, "## {name}")?;
        for change in changes.sheets.iter().filter(|change| change.sheet == name) {
            let detail = match (&change.old, &change.new) {
                (Some(old), Some(new)) => format!("{old} -> {new}"),
                _ => String::new(),
            };
            writeln!(out, "sheet  {}  {detail}", change.kind.as_str())?;
        }
        for change in changes.cells.iter().filter(|change| change.sheet == name) {
            let formula =
                |formula: &Option<String>| formula.clone().unwrap_or_else(|| "(none)".into());
            let detail = match change.kind {
                CellChangeKind::Formula => format!(
                    "{} -> {}",
                    formula(&change.old_formula),
                    formula(&change.new_formula)
                ),
                kind => {
                    let side =
                        |value: &Option<Value>, formula: &Option<String>, present: bool| match (
                            present, formula,
                        ) {
                            (false, _) => String::new(),
                            (true, Some(formula)) => format!("{} (={formula})", diff_value(value)),
                            (true, None) => diff_value(value),
                        };
                    let removed = side(&change.old, &change.old_formula, change.old.is_some());
                    let added = side(&change.new, &change.new_formula, change.new.is_some());
                    let mark = if change.recalculated {
                        "  (recalculated)"
                    } else {
                        ""
                    };
                    match kind {
                        CellChangeKind::Added => added,
                        CellChangeKind::Removed => removed,
                        _ => format!("{removed} -> {added}{mark}"),
                    }
                }
            };
            writeln!(
                out,
                "{}  {}  {detail}",
                change.address,
                change.kind.as_str()
            )?;
        }
        for change in changes
            .comments
            .iter()
            .filter(|change| change.sheet == name)
        {
            let text = |text: &Option<String>| text.clone().unwrap_or_default();
            let who = change
                .author
                .as_deref()
                .map(|a| format!(" [{a}]"))
                .unwrap_or_default();
            let detail = match (&change.old, &change.new) {
                (Some(old), Some(new)) => format!("{old:?} -> {new:?}"),
                (Some(_), None) => format!("{:?}", text(&change.old)),
                (None, Some(_)) => format!("{:?}", text(&change.new)),
                (None, None) => String::new(),
            };
            writeln!(
                out,
                "{}  comment {}{who}  {detail}",
                change.address,
                change.kind.as_str()
            )?;
        }
        for change in changes.merges.iter().filter(|change| change.sheet == name) {
            writeln!(out, "{}  merge {}", change.range, change.kind.as_str())?;
        }
        for change in changes.rows.iter().filter(|change| change.sheet == name) {
            let last = change.first + change.count;
            let rows = if change.count == 1 {
                format!("{last}")
            } else {
                format!("{}:{last}", change.first + 1)
            };
            writeln!(out, "{rows}  {}", change.kind.as_str())?;
        }
        for change in changes.form.iter().filter(|change| change.sheet == name) {
            writeln!(
                out,
                "{}  {} {}  {}",
                change.range.as_deref().unwrap_or("sheet"),
                change.part.as_str(),
                change.kind.as_str(),
                form_detail(change)
            )?;
        }
    }
    let summary = &changes.summary;
    let counts = match summary.form {
        None => format!(
            "{} sheet, {} cell, {} comment, {} merge and {} row changes",
            summary.sheets, summary.cells, summary.comments, summary.merges, summary.rows,
        ),
        Some(form) => format!(
            "{} sheet, {} cell, {} comment, {} merge, {} row and {form} form changes",
            summary.sheets, summary.cells, summary.comments, summary.merges, summary.rows,
        ),
    };
    writeln!(
        out,
        "{counts}{}{}",
        if summary.recalculated > 0 {
            format!(" ({} cells recalculated)", summary.recalculated)
        } else {
            String::new()
        },
        if summary.truncated {
            ", the list is cut at 100,000"
        } else {
            ""
        },
    )?;
    Ok(!changes.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cache_is_the_computed_number_at_the_digits_it_was_written_with() {
        // (cached, computed, same)
        let cases: [(f64, f64, bool); 12] = [
            // 10 significant digits, as some producers write them
            (1.666666667, 5.0 / 3.0, true),
            (-1.666666667, -5.0 / 3.0, true),
            (1234567890.0, 1234567890.4, true),
            (0.0003333333333, 1.0 / 3000.0, true),
            // 15 digits, and the full 17 of Excel
            (0.333333333333333, 1.0 / 3.0, true),
            (0.30000000000000004, 0.1 + 0.2, true),
            // a real difference is kept, whatever the digits of the cache
            (1.666666667, 1.66666667, false),
            (1.666666667, 1.666666668, false),
            (2.0, 2.4, false),
            (0.0, 1e-12, false),
            (0.30000000000000004, 0.3000000000000005, false),
            (100.0, 100.001, false),
        ];
        let failures: Vec<String> = cases
            .iter()
            .filter(|(cached, computed, same)| {
                same_value(&Value::Number(*cached), &Value::Number(*computed)) != *same
            })
            .map(|(cached, computed, same)| format!("{cached} and {computed}: same is {}", !same))
            .collect();
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }
}
