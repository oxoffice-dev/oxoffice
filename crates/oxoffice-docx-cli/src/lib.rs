//! The `oxoffice docx` command tree: inspect, convert, diff, and manipulate
//! DOCX files from the command line.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process;

use clap::{Args, Parser, Subcommand};

mod bibliography;
mod commands;
mod layout_items;

/// The index `oxoffice docx api` searches: a JSON array of the public names of
/// `oxoffice.docx`, built from the Python stubs by `scripts/gen_api_index.py`.
pub const API_INDEX: &str = include_str!("../api-index.json");

/// The pages of `oxoffice docx guide`, `start` first, in the order the guide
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
            "docx",
            &<Cli as clap::CommandFactory>::command(),
            GUIDE,
        )
    })
}

#[derive(Parser)]
#[command(version, about = "CLI tool for DOCX files")]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum FontCommand {
    /// List native font records and faces
    ///
    /// Python: `Document.fonts`.
    List {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Embed one caller-owned font face with explicit license authorization
    ///
    /// Python: `Document.embed_font`.
    Embed {
        file: PathBuf,
        /// Exact font record/typeface name
        #[arg(long, required_unless_present = "index", conflicts_with = "index")]
        name: Option<String>,
        /// The record at this index of `font list`: one of several records
        /// with the same name
        #[arg(long)]
        index: Option<usize>,
        /// Local TrueType or OpenType font file
        #[arg(long)]
        font: PathBuf,
        #[arg(long, default_value = "regular", value_parser = ["regular", "bold", "italic", "bold-italic"])]
        kind: String,
        /// Explicitly authorize embedding under the identified license
        #[arg(long, required = true)]
        license_authorized: bool,
        /// A separate licence allows embedding a face whose own fsType forbids it (Restricted License, or bitmap embedding only)
        #[arg(long)]
        license_overrides_font_restriction: bool,
        #[arg(long)]
        license_identity: String,
        /// Explicit OOXML font key, otherwise derived from checked font bytes
        #[arg(long)]
        font_key: Option<String>,
        /// Mark this Word face as subsetted
        #[arg(long)]
        subsetted: bool,
        #[arg(long, short = 'o')]
        output: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Remove a font record, by name or by index, or only the selected embedded face
    ///
    /// Python: `Document.remove_embedded_font`, `Document.remove_font`.
    Remove {
        file: PathBuf,
        #[arg(long, required_unless_present = "index", conflicts_with = "index")]
        name: Option<String>,
        /// The record at this index of `font list`: one of several records
        /// with the same name
        #[arg(long)]
        index: Option<usize>,
        #[arg(long, value_parser = ["regular", "bold", "italic", "bold-italic"])]
        kind: Option<String>,
        #[arg(long, short = 'o')]
        output: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Read flags, or set explicitly named tri-state flags into a new output
    ///
    /// Python: `Document.embed_true_type_fonts`, `Document.embed_system_fonts`,
    /// `Document.save_subset_fonts`.
    Settings {
        file: PathBuf,
        #[arg(long, value_parser = ["true", "false", "none"])]
        embed_true_type_fonts: Option<String>,
        /// Include system fonts: true, false or none (remove setting)
        #[arg(long, value_parser = ["true", "false", "none"])]
        embed_system_fonts: Option<String>,
        #[arg(long, value_parser = ["true", "false", "none"])]
        save_subset_fonts: Option<String>,
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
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
    /// Sign current package content with a local PKCS#8 key and X.509 certificate
    ///
    /// Python: `Document.sign`.
    Sign {
        file: PathBuf,
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        cert: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Verify signatures and complete coverage, without asserting chain trust
    ///
    /// Python: `Document.verify_signatures`.
    VerifySignatures {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// List, embed, remove and configure explicitly licensed fonts
    Font {
        #[command(subcommand)]
        command: FontCommand,
    },
    /// Print document structure: paragraph/table count, styles, images, metadata
    ///
    /// Python: `Document.paragraphs`, `Document.tables`, `Document.styles`, `Document.pictures`,
    /// `Document.core_properties`, `Document.word_count`, `Document.page_count`.
    Inspect {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Extract plain text from a DOCX file, all of it or a part
    ///
    /// Without a filter the text of the whole document, the body then the
    /// other stories. `--range`, `--section` and `--grep` read a part of the
    /// body instead (the other stories are left out) and combine: a search
    /// inside a section inside a range. They count body indexes as the rest
    /// of the CLI does, a table or a block content control being one index.
    /// `--outline` lists the headings alone, with their page.
    ///
    /// Python: `Document.paragraphs`, `Document.story_paragraphs`, `Document.select_text`,
    /// `Document.text_report`, `Document.outline`.
    Text {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output accepted-view rich text as schema-1 JSON
        #[arg(long)]
        json: bool,
        /// Body indexes `A-B`, inclusive (`A` alone, `A-` and `-B` also read)
        #[arg(long, value_name = "A-B", allow_hyphen_values = true)]
        range: Option<String>,
        /// A heading and what it holds, down to the next heading of its level
        /// or higher; matched exactly, then without regard to case
        #[arg(long, value_name = "HEADING")]
        section: Option<String>,
        /// Only the body indexes that contain this literal text, with
        /// `--context` around each
        #[arg(long, value_name = "TEXT")]
        grep: Option<String>,
        /// Match `--grep` without regard to case
        #[arg(short = 'i', long, requires = "grep")]
        ignore_case: bool,
        /// Body indexes read around each `--grep` match; stretches that touch
        /// are merged, the others are separated by `--`
        #[arg(long, value_name = "N", requires = "grep", conflicts_with = "outline")]
        context: Option<usize>,
        /// Prefix each line with its body index and style id,
        /// `[104 Heading1] Introduction` (`[12 table]` for a table, JSON
        /// always carries both)
        #[arg(long, conflicts_with_all = ["json", "outline"])]
        numbered: bool,
        /// Only the headings, each with its body index, level, style and
        /// page (a layout is made for it, with the bundled fonts)
        #[arg(long)]
        outline: bool,
    },
    /// Count a literal text in every story, by story kind
    ///
    /// Counts what `text --json` reads, paragraph by paragraph, in the
    /// accepted view: the body with its table cells, text boxes and content
    /// controls, each header and footer part, the footnotes, the endnotes and
    /// the comments. Occurrences do not overlap and never cross the end of a
    /// paragraph, so a count above what `replace` replaces names text that
    /// replacement cannot reach, such as a match across the edge of a
    /// content control.
    ///
    /// Python: `Document.count_text`.
    Count {
        /// Path to the DOCX file
        file: PathBuf,
        /// Literal, case-sensitive text to count
        text: String,
        /// Output the counts as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Inspect top-level body layout geometry
    ///
    /// Python: `Document.layout`, `Document.page_of`.
    Layout {
        /// Path to the DOCX file
        file: PathBuf,
        /// Directory of caller fonts used before bundled fallback
        #[arg(long)]
        font_dir: Option<PathBuf>,
        /// Resolve font families in the system fonts first, the bundled
        /// fonts as fallback
        #[arg(long)]
        system_fonts: bool,
        /// Use the bundled fonts only, never a system font: the same output
        /// on every machine (by default a system font draws only what the
        /// bundled fonts cannot)
        #[arg(long, conflicts_with = "system_fonts")]
        bundled_fonts_only: bool,
        /// Output point-space body fragments as schema-1 JSON
        #[arg(long)]
        json: bool,
        /// Only the paragraphs and tables whose text contains TEXT, each
        /// with its text and pages: direct body items and those inside a
        /// block content control at any depth (a table of contents), a
        /// table by the text of its cells. An empty TEXT is refused
        #[arg(long, value_name = "TEXT")]
        find: Option<String>,
        /// Only body item N (the `body_index` of `docx text --json`) and,
        /// for a block content control, the paragraphs and tables it holds
        #[arg(long, value_name = "N")]
        body_index: Option<usize>,
        /// With --body-index: the one paragraph or table inside that block
        /// content control at these content indexes, from the control down
        /// (the `index` of each `path` segment of `docx text --json`)
        #[arg(
            long,
            value_name = "I,J",
            requires = "body_index",
            value_delimiter = ','
        )]
        path: Vec<usize>,
    },
    /// Convert DOCX to another format (pdf, html, md, png, jpeg, tiff)
    ///
    /// Python: `Document.to_pdf`, `Document.to_markdown`, `Document.to_html`,
    /// `Document.render_pages`, `Document.from_markdown`, `Document.from_html`.
    Convert {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output format: pdf, html, md, png, jpeg, tiff
        #[arg(long, short = 't')]
        to: Option<String>,
        /// Output file path (defaults to input with new extension)
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// DOCX template for HTML or Markdown input
        #[arg(long)]
        template: Option<PathBuf>,
        /// Replace existing output files, but never the input file
        #[arg(long)]
        force: bool,
        /// DPI for image rendering (default: 150)
        #[arg(long)]
        dpi: Option<u32>,
        /// Directory containing caller font files (.ttf/.otf/.ttc)
        #[arg(long)]
        font_dir: Option<PathBuf>,
        /// Resolve font families in the system fonts first, the bundled
        /// fonts as fallback
        #[arg(long)]
        system_fonts: bool,
        /// Use the bundled fonts only, never a system font: the same output
        /// on every machine (by default a system font draws only what the
        /// bundled fonts cannot)
        #[arg(long, conflicts_with = "system_fonts")]
        bundled_fonts_only: bool,
        /// Revision view for PDF and image output
        #[arg(long, value_parser = commands::parse_revision_view)]
        revision_view: Option<oxoffice_docx::RevisionView>,
        /// Paint tracked changes using plain or legal styling
        #[arg(long, value_parser = commands::parse_revision_style)]
        revision_style: Option<oxoffice_docx::RevisionStyle>,
        /// One-based page range for image output, such as 1,3-5
        #[arg(long)]
        pages: Option<String>,
        /// JPEG quality from 1 through 100
        #[arg(long)]
        quality: Option<u8>,
        /// Preserve unpainted PNG pixels as transparent
        #[arg(long)]
        transparent: bool,
        /// Exit with code 3, after writing the output, when the render left
        /// content out (a picture it could not draw); a font substitution
        /// does not count. The `--json` record lists every note as `diagnostics`
        #[arg(long)]
        strict: bool,
        /// Export the content controls and legacy form fields of the body, its
        /// text boxes, the headers and footers and the notes as fillable PDF form fields (PDF only, accepted view). A control tagged `signature` or
        /// `signature:<name>` becomes an empty signature field.
        #[arg(long)]
        fillable_forms: bool,
        /// Output the files written as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Compare the paragraph text of every story of two DOCX files
    ///
    /// Compares the body paragraphs, the table cells of the body, the text
    /// boxes, the headers and footers of each section, the footnotes, the
    /// endnotes, and the comments. A changed paragraph prints a `-` and a `+`
    /// line, each located between brackets: `[2]` for the second body
    /// paragraph, or a story location such as `[table 1, row 1, cell 2,
    /// paragraph 1]` or `[header default, section 1, paragraph 1]`. A story
    /// that cannot be read is named as not compared. Comments pair by author
    /// and text, then by author and anchor text, not by their order in the
    /// file, so comments a producer only reordered show no difference.
    ///
    /// `--form` also compares, where the text did not change, the resolved
    /// run formatting (bold, italic, underline, strike, highlight, colour,
    /// size, font, superscript and subscript, caps, hidden and more), the
    /// paragraph style, numbering (format, text, level), alignment,
    /// indentation and spacing. A run change prints on character ranges of the
    /// paragraph text (`[12] chars 4-10  bold false -> true`, from zero, end
    /// excluded); `--json` adds a `form` list and `form_changes`, and
    /// `--exit-code` counts them.
    ///
    /// Python: `diff`.
    Diff {
        /// First DOCX file
        file_a: PathBuf,
        /// Second DOCX file
        file_b: PathBuf,
        /// Output the differences as schema-1 JSON
        #[arg(long)]
        json: bool,
        /// Also compare the form where the text did not change
        #[arg(long)]
        form: bool,
        /// Exit with 1 when the files differ and 2 on an error, as `diff` does
        #[arg(long)]
        exit_code: bool,
    },
    /// Replace placeholders in a DOCX file
    ///
    /// Give one pair with -p and -v, or many with --map. Nothing is written
    /// unless every pair with an expected count replaced exactly that count,
    /// and, without --regex or --allow-unreached, unless no placeholder is
    /// left after its replacement, out of its reach. A tab or a positional tab
    /// reads as a tab character, a non-breaking hyphen as "-" and a break as a
    /// line feed, as `text` prints them (in --map JSON, write them "\t" and
    /// "\n"): a placeholder holding one matches it, and a value holding one
    /// writes it. A carriage return or a Windows line ending in a value writes
    /// one line break; a page or column break matched and written back becomes
    /// a line break, a positional tab an ordinary tab and a non-breaking hyphen
    /// a plain one. With --track-author, the replacements are written as
    /// tracked changes by that author, as Word's tracked Replace All writes
    /// them: each whole match deleted and its whole value inserted; a value
    /// equal to its match writes nothing. A later --map pair does not match
    /// across the edge of an earlier pair's insertion, so a pair that
    /// searches an earlier value finds fewer. A match in a text box, or an
    /// edit the tracked changes cannot record, is refused and nothing is
    /// written.
    ///
    /// Python: `Document.replace_all`, `Document.replace_all_regex_expected`.
    Replace {
        /// Path to the DOCX file
        file: PathBuf,
        /// Placeholder string, a regular expression with --regex
        #[arg(
            long,
            short = 'p',
            required_unless_present = "map",
            requires = "value",
            conflicts_with = "map"
        )]
        placeholder: Option<String>,
        /// Replacement value, where $1 names a capture group with --regex
        #[arg(long, short = 'v', requires = "placeholder")]
        value: Option<String>,
        /// JSON file holding an array of pairs, applied in order, such as
        /// [{"placeholder": "{{name}}", "value": "Ada", "expect": 2}]
        #[arg(long, value_name = "PAIRS_JSON")]
        map: Option<PathBuf>,
        /// Read each placeholder as a regular expression
        #[arg(long)]
        regex: bool,
        /// Output file path
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Require exactly this many replacements before publishing output
        #[arg(long, conflicts_with = "map")]
        expect: Option<usize>,
        /// Publish even when a placeholder is still in the document after its
        /// replacement, out of its reach
        #[arg(long, conflicts_with = "regex")]
        allow_unreached: bool,
        /// Write the replacements as tracked changes by this author
        #[arg(long, value_name = "NAME")]
        track_author: Option<String>,
        /// RFC 3339 date of the tracked changes, the current time when absent
        #[arg(long, value_name = "RFC3339", requires = "track_author")]
        track_timestamp: Option<String>,
        /// Write the tracked changes without a date
        #[arg(long, requires = "track_author", conflicts_with = "track_timestamp")]
        track_undated: bool,
        /// Output the count of each pair as JSON
        #[arg(long)]
        json: bool,
    },
    /// Validate the package and a documented WordprocessingML subset
    ///
    /// Checks package relationships, well-formed XML 1.0, style ids, body/p/r
    /// children and order, text placement, jc and color, tracked-change id and
    /// author, extents, m:rad required children, relationship ids, note references
    /// and deleted text. Repeated bookmark ids are warnings, and so is each
    /// paragraph numbered by a numbering instance or level the document does
    /// not define, which Word shows without a number. A bookmark start with no
    /// end, or an end with no start, is a warning too (a start that shares its
    /// name with a bookmark that has an end, as LibreOffice writes for a form
    /// field, is not). This is not a full schema validator.
    ///
    /// Python: `Document.validate`.
    Validate {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output the verdict, the errors and the warnings as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Render pages to image files
    ///
    /// Python: `Document.render_pages`.
    Render {
        /// Path to the DOCX file
        file: PathBuf,
        /// Directory of caller fonts used before bundled fallback
        #[arg(long)]
        font_dir: Option<PathBuf>,
        /// Resolve font families in the system fonts first, the bundled
        /// fonts as fallback
        #[arg(long)]
        system_fonts: bool,
        /// Use the bundled fonts only, never a system font: the same output
        /// on every machine (by default a system font draws only what the
        /// bundled fonts cannot)
        #[arg(long, conflicts_with = "system_fonts")]
        bundled_fonts_only: bool,
        /// Output directory (defaults to current directory)
        #[arg(long, short = 'o')]
        output_dir: Option<PathBuf>,
        /// Replace existing page images, but never the input file
        #[arg(long)]
        force: bool,
        /// DPI resolution (default: 150)
        #[arg(long, default_value = "150")]
        dpi: f64,
        /// Render only a specific page (0-based index)
        #[arg(long, conflicts_with = "pages")]
        page: Option<usize>,
        /// One-based page range, such as 1,3-5
        #[arg(long)]
        pages: Option<String>,
        /// Output format: png, jpeg, tiff
        #[arg(long, default_value = "png")]
        format: String,
        /// Revision view to render
        #[arg(long, default_value = "accepted", value_parser = commands::parse_revision_view)]
        revision_view: oxoffice_docx::RevisionView,
        /// How the tracked view marks revisions: plain, or legal for blue
        /// insertions, red deletions and green moves
        #[arg(long, default_value = "plain", value_parser = commands::parse_revision_style)]
        revision_style: oxoffice_docx::RevisionStyle,
        /// JPEG quality from 1 through 100
        #[arg(long, default_value = "90")]
        quality: u8,
        /// Preserve unpainted PNG pixels as transparent
        #[arg(long)]
        transparent: bool,
        /// Exit with code 3, after writing the output, when the render left
        /// content out (a picture it could not draw); a font substitution
        /// does not count. The `--json` record lists every note as `diagnostics`
        #[arg(long)]
        strict: bool,
        /// Render only the pages that hold this text in the body (not in
        /// headers, footers, text boxes or notes): every match, see
        /// --max-pages; in a table the pages of the matching cells, in a
        /// block content control those of the matching paragraphs. Page
        /// numbers are one-based and those of this render (system fonts
        /// unless --bundled-fonts-only)
        #[arg(long, conflicts_with_all = ["page", "pages", "body_index", "changed_from"])]
        around: Option<String>,
        /// Match --around without regard to case
        #[arg(long, short = 'i', requires = "around")]
        ignore_case: bool,
        /// Render only the pages that hold this body item (the index
        /// `layout` and `text --numbered` give; every page of a table)
        #[arg(long, conflicts_with_all = ["page", "pages", "changed_from"])]
        body_index: Option<usize>,
        /// Render only the pages that differ from this other version of the
        /// document (the check after an edit); pages are compared by
        /// position, by what they draw
        #[arg(long, conflicts_with_all = ["page", "pages"])]
        changed_from: Option<PathBuf>,
        /// The most pages --around, --body-index and --changed-from draw as
        /// separate images
        #[arg(long, default_value = "6")]
        max_pages: usize,
        /// Draw the selected pages (all by default) as numbered thumbnails
        /// in one PNG, `<name>_contact.png`; --dpi is the most it uses
        #[arg(long)]
        contact_sheet: bool,
        /// Thumbnails a row of the contact sheet (by default the number that
        /// makes them largest)
        #[arg(long, default_value = "0", requires = "contact_sheet")]
        columns: usize,
        /// Longest side of the contact sheet in pixels
        #[arg(long, default_value = "1600", requires = "contact_sheet")]
        max_size: u32,
        /// Output the files written as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Inspect and mutate Word comment threads
    Comment {
        #[command(subcommand)]
        command: CommentCommand,
    },
    /// Inspect and resolve tracked Word revisions
    Revision {
        #[command(subcommand)]
        command: RevisionCommand,
    },
    /// Create a tracked-changes document from an original and edited file
    ///
    /// The original may already hold tracked changes, such as the redline of
    /// an earlier comparison. A paragraph, table or content control that
    /// holds one is kept byte for byte when the edited file holds it
    /// unchanged. Any other change to it fails with its location and creates
    /// no output. Section properties holding revisions must also remain
    /// unchanged in both inputs. Changing them fails without creating output.
    ///
    /// Bookmark ids, which Word renumbers on every save, and the `_Toc` names
    /// a rebuilt table of contents gives its heading bookmarks are no change:
    /// a body bookmark both files hold keeps the original's id, a heading
    /// paired with one of the original's takes its `_Toc` name, a new heading
    /// takes a fresh one where the original uses its own, and the links and
    /// page references of the edited file follow them. Footnote and endnote
    /// ids, which Word also renumbers, take the original's, the notes of each
    /// kind paired in reference order. A footnote or an endnote added or
    /// removed is inserted or deleted whole with its reference, and one whose
    /// reference moved is deleted with its old reference and inserted again,
    /// under a new id, with the new one, as Word shows it.
    ///
    /// No tracked change records a bookmark: a paragraph whose bookmarks
    /// differ is deleted and inserted whole, the insertion first, and a
    /// bookmark both files hold is written once, outside the revision marks,
    /// its start in the insertion and its end in the deletion, as Word
    /// resolves them. Accepting leaves such an end just after the inserted
    /// paragraph, and rejecting such a start at the restored paragraph's
    /// start, over the same text. Such a paragraph is still refused when a
    /// bookmark both files hold starts or ends inside its text, or sits under
    /// another id or inside a hyperlink or control, or when it holds a complex
    /// field or a comment range both files hold.
    ///
    /// Python: `Document.compare`.
    Compare {
        /// Original DOCX file
        original: PathBuf,
        /// Edited DOCX file
        edited: PathBuf,
        /// Revision author recorded in the comparison
        #[arg(long)]
        author: String,
        /// RFC 3339 revision timestamp
        #[arg(long)]
        timestamp: String,
        /// Unit of a text change: run, word, or character
        #[arg(
            long,
            value_name = "UNIT",
            default_value = "run",
            value_parser = commands::parse_comparison_granularity
        )]
        granularity: oxoffice_docx::ComparisonGranularity,
        /// Keep the original formatting and record no formatting change
        #[arg(long)]
        ignore_formatting: bool,
        /// Keep the original whitespace and record no whitespace-only change
        #[arg(long)]
        ignore_whitespace: bool,
        /// Keep the original field results and record no field change
        #[arg(long)]
        ignore_fields: bool,
        /// Keep the original comments and anchors, dropping the edited ones
        #[arg(long)]
        ignore_comments: bool,
        /// Keep one story of the original, repeatable: body, header, footer,
        /// comment, text_box, footnote, or endnote
        #[arg(
            long = "ignore-story",
            value_name = "KIND",
            value_parser = commands::parse_comparison_story
        )]
        ignore_stories: Vec<oxoffice_docx::ComparisonStoryKind>,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Rebuild supported fields
    Toc {
        #[command(subcommand)]
        command: TocCommand,
    },
    /// Bibliography sources, style, citations and bibliographies
    Bibliography {
        #[command(subcommand)]
        command: bibliography::BibliographyCommand,
    },
    /// Update field results
    Fields {
        #[command(subcommand)]
        command: FieldsCommand,
    },
    /// Extract physical pictures from supported story owners
    Images {
        #[command(subcommand)]
        command: ImagesCommand,
    },
    /// Read and write core and custom document properties
    Meta {
        #[command(subcommand)]
        command: MetaCommand,
    },
    /// Set the value of content controls by tag
    ///
    /// Every --tag must name at least one control, in the body, a header, a
    /// footer, a note, a comment or a text box, or nothing is written. A
    /// control bound to custom XML gets the value in its bound part too.
    ///
    /// Python: `Document.bind_content_controls`, `Document.fill_content_control_tags`.
    Fill {
        /// Path to the DOCX file
        file: PathBuf,
        /// Set every control whose tag is NAME, repeatable
        #[arg(long = "tag", value_name = "NAME=VALUE", conflicts_with = "values", value_parser = commands::parse_assignment)]
        tags: Vec<(String, String)>,
        /// Fill exact content-control tags, aliases and legacy names from flat JSON
        #[arg(long, value_name = "VALUES.json", conflicts_with = "tags")]
        values: Option<PathBuf>,
        /// Language whose month and day names a date control in a language
        /// oxoffice has no names for takes (en, fr, de, es, it, pt or nl)
        ///
        /// Without it such a control is refused when its format shows names.
        /// Short names (MMM, ddd) need en, the day period (AM/PM) en-US. A
        /// control in a shipped language keeps its own names.
        #[arg(long, value_name = "LANG")]
        date_names_fallback: Option<String>,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the count of each assignment as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum FieldsCommand {
    /// List the fields of every story with their place
    ///
    /// One line per field: its number, simple or complex, where it begins
    /// (story, owner, paragraph path and run) and, for a field that spans
    /// paragraphs, where it ends, its instruction and its stored result.
    /// Nested fields come after the field that holds them. `--json` adds the
    /// anchor in the shape of `comments list`.
    ///
    /// Python: `Document.fields`.
    List {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output the listing as JSON
        #[arg(long)]
        json: bool,
    },
    /// Update PAGE, NUMPAGES, PAGEREF, SECTIONPAGES, DATE, TIME, SEQ, REF and
    /// the other supported field results
    ///
    /// Field results that need a value the document does not hold, such as a
    /// mail-merge field, keep their cached result. Page numbers come from
    /// oxoffice's own pagination.
    ///
    /// Python: `Document.update_fields`, `Document.update_page_fields`.
    Update {
        /// Path to the DOCX file
        file: PathBuf,
        /// Civil date and time for DATE and TIME fields, exactly
        /// YYYY-MM-DDTHH:MM:SS, unresolved when absent
        #[arg(long, value_parser = commands::parse_field_date_time)]
        now: Option<oxoffice_docx::FieldDateTime>,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ImagesCommand {
    /// Write each internal media part of supported physical pictures into a directory and list them
    ///
    /// Story ownership is reported. External links are listed without fetching.
    ///
    /// Python: `Document.pictures`, `Document.image_data`.
    Extract {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output directory, created when absent
        dir: PathBuf,
        /// Output the listing as JSON
        #[arg(long)]
        json: bool,
    },
}

// Parsed once per run, so the size of the `set` variant costs nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
enum MetaCommand {
    /// Print the core and custom properties
    ///
    /// Python: `Document.core_properties`, `Document.custom_properties`.
    Get {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Set core properties and add, replace or remove custom properties
    ///
    /// Python: `Document.core_properties`, `Document.custom_properties`.
    Set {
        /// Path to the DOCX file
        file: PathBuf,
        #[command(flatten)]
        core: CoreArgs,
        /// Add or replace a custom property, repeatable. An existing number,
        /// integer or Boolean property keeps its type
        #[arg(long = "custom", value_name = "NAME=TYPE:VALUE", value_parser = commands::parse_assignment)]
        custom: Vec<(String, String)>,
        /// Remove a custom property, repeatable
        #[arg(long = "remove-custom", value_name = "NAME")]
        remove_custom: Vec<String>,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the properties written as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct CoreArgs {
    /// Title
    #[arg(long)]
    title: Option<String>,
    /// Author (dc:creator)
    #[arg(long)]
    author: Option<String>,
    /// Subject
    #[arg(long)]
    subject: Option<String>,
    /// Keywords
    #[arg(long)]
    keywords: Option<String>,
    /// Description (comments)
    #[arg(long)]
    description: Option<String>,
    /// Category
    #[arg(long)]
    category: Option<String>,
}

#[derive(Subcommand)]
enum CommentCommand {
    /// List comments in package order
    ///
    /// Python: `Document.comments`.
    List {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Add a comment over a zero-based half-open body run range, or on a
    /// piece of text with --anchor
    ///
    /// Python: `Document.add_comment_on_text`, `Document.add_comment`.
    Add {
        /// Path to the DOCX file
        file: PathBuf,
        #[command(flatten)]
        range: CommentRangeArgs,
        /// Anchor the comment on this literal, case-sensitive text of the
        /// main story instead of a run range
        #[arg(
            long,
            conflicts_with_all = ["start_paragraph", "start_run", "end_paragraph", "end_run"]
        )]
        anchor: Option<String>,
        /// Zero-based occurrence of the --anchor text in document order,
        /// 0 when absent
        #[arg(
            long,
            requires = "anchor",
            conflicts_with_all = ["start_paragraph", "start_run", "end_paragraph", "end_run"]
        )]
        occurrence: Option<usize>,
        /// Count only the --anchor matches in table cells, nested tables
        /// included
        #[arg(
            long,
            requires = "anchor",
            conflicts_with_all = ["start_paragraph", "start_run", "end_paragraph", "end_run"]
        )]
        tables_only: bool,
        /// Comment author
        #[arg(long)]
        author: String,
        /// Optional comment author initials
        #[arg(long)]
        initials: Option<String>,
        /// Comment text, one paragraph per line
        #[arg(long)]
        text: String,
        /// RFC 3339 comment timestamp, the current time when absent
        #[arg(long)]
        date: Option<String>,
        /// Write the comment without a date, as Word's Document Inspector does
        #[arg(long, conflicts_with = "date")]
        undated: bool,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Move an existing root comment and its replies onto literal main-story text
    ///
    /// Python: `Document.move_comment_to_text`, `Document.move_comment`.
    Move {
        /// Path to the DOCX file
        file: PathBuf,
        /// Existing root comment id
        id: i32,
        /// Literal case-sensitive destination text
        #[arg(long)]
        text: String,
        /// Zero-based destination occurrence
        #[arg(long, default_value_t = 0)]
        occurrence: usize,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Reply to an existing comment
    ///
    /// Python: `Document.reply_to`.
    Reply {
        /// Path to the DOCX file
        file: PathBuf,
        /// Parent comment id
        #[arg(long)]
        id: i32,
        /// Reply author
        #[arg(long)]
        author: String,
        /// Reply text, one paragraph per line
        #[arg(long)]
        text: String,
        /// Optional reply author initials
        #[arg(long)]
        initials: Option<String>,
        /// RFC 3339 reply timestamp, the current time when absent
        #[arg(long)]
        date: Option<String>,
        /// Write the reply without a date, as Word's Document Inspector does
        #[arg(long, conflicts_with = "date")]
        undated: bool,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Mark one comment thread resolved
    ///
    /// Python: `Document.resolve_comment`.
    Resolve {
        /// Path to the DOCX file
        file: PathBuf,
        /// Comment id
        #[arg(long)]
        id: i32,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove one comment and its replies
    ///
    /// Python: `Document.remove_comment`.
    Remove {
        /// Path to the DOCX file
        file: PathBuf,
        /// Comment id
        #[arg(long)]
        id: i32,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct CommentRangeArgs {
    /// Zero-based body paragraph index at the inclusive start
    #[arg(long, required_unless_present = "anchor")]
    start_paragraph: Option<usize>,
    /// Zero-based run boundary at the inclusive start, counting the runs that
    /// `text --json` lists
    #[arg(long, required_unless_present = "anchor")]
    start_run: Option<usize>,
    /// Zero-based body paragraph index at the exclusive end
    #[arg(long, required_unless_present = "anchor")]
    end_paragraph: Option<usize>,
    /// Zero-based run boundary at the exclusive end, counting the runs that
    /// `text --json` lists
    #[arg(long, required_unless_present = "anchor")]
    end_run: Option<usize>,
}

#[derive(Subcommand)]
enum RevisionCommand {
    /// List modeled revisions from every supported story
    ///
    /// Python: `Document.revisions`.
    List {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Accept revisions from every supported story
    ///
    /// Python: `Document.accept_all`, `Document.accept_revision_id`,
    /// `Document.accept_revisions_by_author`, `Document.accept_revisions_in_date_range`.
    Accept {
        /// Path to the DOCX file
        file: PathBuf,
        #[command(flatten)]
        selector: RevisionSelectorArgs,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Reject revisions from every supported story
    ///
    /// Python: `Document.reject_all`, `Document.reject_revision_id`,
    /// `Document.reject_revisions_by_author`, `Document.reject_revisions_in_date_range`.
    Reject {
        /// Path to the DOCX file
        file: PathBuf,
        #[command(flatten)]
        selector: RevisionSelectorArgs,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
struct RevisionSelectorArgs {
    /// Select one shared revision id
    #[arg(long, conflicts_with_all = ["author", "start_date", "end_date"])]
    id: Option<i32>,
    /// Select revisions by exact case-sensitive author
    #[arg(long, conflicts_with_all = ["id", "start_date", "end_date"])]
    author: Option<String>,
    /// Inclusive RFC 3339 lower date bound
    #[arg(long, requires = "end_date", conflicts_with_all = ["id", "author"])]
    start_date: Option<String>,
    /// Inclusive RFC 3339 upper date bound
    #[arg(long, requires = "start_date", conflicts_with_all = ["id", "author"])]
    end_date: Option<String>,
}

#[derive(Subcommand)]
enum TocCommand {
    /// Rebuild supported existing table-of-contents fields
    ///
    /// Python: `Document.rebuild_toc`.
    Rebuild {
        /// Path to the DOCX file
        file: PathBuf,
        /// Output DOCX file
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
}

impl Cli {
    /// Whether the command only prints help for an agent (`api`, `guide`)
    /// and writes no document, so that `--encrypt` means nothing to it.
    pub fn writes_nothing(&self) -> bool {
        matches!(self.command, Command::Api { .. } | Command::Guide { .. })
    }
}

/// Run one parsed command. Errors are printed to standard error and end
/// the process with the documented exit status.
pub fn run(cli: Cli) {
    if let Command::Guide { args, all, json } = &cli.command {
        oxoffice_cli_support::guide::run("docx", guide_pages(), args, *all, *json);
        return;
    }
    if let Command::Api { words, all, json } = &cli.command {
        oxoffice_cli_support::api::run(API_INDEX, "docx", words, *all, *json);
        return;
    }
    let signing_command = matches!(&cli.command, Command::Sign { .. });
    if let Command::VerifySignatures { file, json } = &cli.command {
        let result = commands::verify_signatures(file, *json);
        let flushed = io::stdout().flush();
        match (result, flushed) {
            (Ok(true), Ok(())) => return,
            (Ok(false), Ok(())) => process::exit(1),
            (Err(error), _) => {
                eprintln!("Error: {error}");
                process::exit(1);
            }
            (_, Err(error)) => {
                eprintln!("Error: {error}");
                process::exit(1);
            }
        }
    }

    // `validate` always carries a verdict in its exit status, so it is
    // dispatched separately from the commands that only report errors.
    if let Command::Validate { file, json } = &cli.command {
        match commands::validate(file, *json) {
            Ok(true) => return,
            Ok(false) => process::exit(1),
            Err(e) => {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        }
    }

    // `diff --exit-code` carries a verdict too: 1 for files that differ, which
    // survives a closed standard output, and 2 for an error.
    let diff_exit_code = matches!(
        cli.command,
        Command::Diff {
            exit_code: true,
            ..
        }
    );
    let mut diff_status = 0;

    let result = match cli.command {
        Command::VerifySignatures { .. } => unreachable!("verification is dispatched above"),
        Command::Api { .. } => unreachable!("the API search is dispatched above"),
        Command::Guide { .. } => unreachable!("the guide is dispatched above"),
        Command::Sign {
            file,
            key,
            cert,
            output,
            json,
        } => commands::sign(&file, &key, &cert, &output, json),
        Command::Font { command } => match command {
            FontCommand::List { file, json } => commands::font_list(&file, json),
            FontCommand::Embed {
                file,
                name,
                index,
                font,
                kind,
                license_authorized,
                license_overrides_font_restriction,
                license_identity,
                font_key,
                subsetted,
                output,
                json,
            } => commands::font_embed(
                &file,
                &commands::FontEmbedOptions {
                    record: commands::font_record(name.as_deref(), index),
                    font: &font,
                    kind: &kind,
                    license_authorized,
                    license_overrides_font_restriction,
                    license_identity: &license_identity,
                    font_key: font_key.as_deref(),
                    subsetted,
                    output: &output,
                    json,
                },
            ),
            FontCommand::Remove {
                file,
                name,
                index,
                kind,
                output,
                json,
            } => commands::font_remove(
                &file,
                commands::font_record(name.as_deref(), index),
                kind.as_deref(),
                &output,
                json,
            ),
            FontCommand::Settings {
                file,
                embed_true_type_fonts,
                embed_system_fonts,
                save_subset_fonts,
                output,
                json,
            } => commands::font_settings(
                &file,
                embed_true_type_fonts.as_deref(),
                embed_system_fonts.as_deref(),
                save_subset_fonts.as_deref(),
                output.as_deref(),
                json,
            ),
        },

        Command::Inspect { file, json } => commands::inspect(&file, json),
        Command::Text {
            file,
            json,
            range,
            section,
            grep,
            ignore_case,
            context,
            numbered,
            outline,
        } => commands::text(
            &file,
            json,
            &commands::TextParts {
                range,
                section,
                grep,
                ignore_case,
                context: context.unwrap_or(0),
                numbered,
                outline,
            },
        ),
        Command::Count { file, text, json } => commands::count(&file, &text, json),
        Command::Layout {
            file,
            json,
            font_dir,
            system_fonts,
            bundled_fonts_only,
            find,
            body_index,
            path,
        } => commands::layout(
            &file,
            json,
            font_dir.as_deref(),
            commands::font_switches(system_fonts, bundled_fonts_only),
            &layout_items::LayoutSelection {
                find,
                body_index,
                path,
            },
        ),
        Command::Convert {
            file,
            to,
            output,
            template,
            force,
            dpi,
            font_dir,
            system_fonts,
            bundled_fonts_only,
            revision_view,
            revision_style,
            pages,
            quality,
            transparent,
            strict,
            fillable_forms,
            json,
        } => commands::convert_input(
            &file,
            to.as_deref(),
            template.as_deref(),
            dpi.is_some()
                || revision_view.is_some()
                || revision_style.is_some()
                || quality.is_some()
                || pages.is_some()
                || transparent
                || font_dir.is_some()
                || system_fonts
                || bundled_fonts_only
                || strict
                || fillable_forms,
            output.as_deref(),
            force,
            dpi.unwrap_or(150),
            font_dir.as_deref(),
            commands::font_switches(system_fonts, bundled_fonts_only),
            revision_view.unwrap_or(oxoffice_docx::RevisionView::Accepted),
            revision_style.unwrap_or(oxoffice_docx::RevisionStyle::Plain),
            commands::ImageOptions {
                pages: pages.as_deref(),
                quality: quality.unwrap_or(90),
                transparent,
                strict,
            },
            fillable_forms,
            json,
        ),
        Command::Diff {
            file_a,
            file_b,
            json,
            form,
            exit_code: _,
        } => commands::diff(&file_a, &file_b, json, form, &mut diff_status),
        Command::Replace {
            file,
            placeholder,
            value,
            map,
            regex,
            output,
            expect,
            allow_unreached,
            track_author,
            track_timestamp,
            track_undated,
            json,
        } => commands::replace(
            &file,
            commands::ReplaceInput {
                pair: placeholder.zip(value),
                map: map.as_deref(),
                expect,
                regex,
                allow_unreached,
                track: track_author.map(|author| (author, track_timestamp, track_undated)),
            },
            &output,
            json,
        ),
        // Handled above so its exit code can reflect the verdict.
        Command::Validate { .. } => unreachable!(),
        Command::Render {
            file,
            font_dir,
            system_fonts,
            bundled_fonts_only,
            output_dir,
            force,
            dpi,
            page,
            pages,
            format,
            revision_view,
            revision_style,
            quality,
            transparent,
            strict,
            around,
            ignore_case,
            body_index,
            changed_from,
            max_pages,
            contact_sheet,
            columns,
            max_size,
            json,
        } => commands::render(
            &file,
            output_dir.as_deref(),
            force,
            dpi,
            commands::RenderOptions {
                font_dir: font_dir.as_deref(),
                fonts: commands::font_switches(system_fonts, bundled_fonts_only),
                page,
                pages: pages.as_deref(),
                format: &format,
                revision_view,
                revision_style,
                quality,
                transparent,
                strict,
            },
            commands::RenderView {
                around: around.as_deref(),
                ignore_case,
                body_index,
                changed_from: changed_from.as_deref(),
                max_pages,
                contact_sheet,
                columns,
                max_size,
            },
            json,
        ),
        Command::Comment { command } => match command {
            CommentCommand::List { file, json } => commands::comment_list(&file, json),
            CommentCommand::Add {
                file,
                range,
                anchor,
                occurrence,
                tables_only,
                author,
                initials,
                text,
                date,
                undated,
                output,
                json,
            } => commands::comment_add(
                &file,
                match (
                    anchor.as_deref(),
                    range.start_paragraph,
                    range.start_run,
                    range.end_paragraph,
                    range.end_run,
                ) {
                    (Some(anchor), ..) => commands::CommentAnchor::Text {
                        text: anchor,
                        occurrence: occurrence.unwrap_or(0),
                        tables_only,
                    },
                    (
                        None,
                        Some(start_paragraph),
                        Some(start_run),
                        Some(end_paragraph),
                        Some(end_run),
                    ) => commands::CommentAnchor::Range(oxoffice_docx::RunRange {
                        start: oxoffice_docx::RunPosition {
                            body_index: start_paragraph,
                            run_index: start_run,
                        },
                        end: oxoffice_docx::RunPosition {
                            body_index: end_paragraph,
                            run_index: end_run,
                        },
                    }),
                    (None, ..) => unreachable!("clap requires the range without --anchor"),
                },
                &author,
                initials.as_deref(),
                &text,
                comment_date(date.as_deref(), undated),
                &output,
                json,
            ),
            CommentCommand::Move {
                file,
                id,
                text,
                occurrence,
                output,
                json,
            } => commands::comment_move(&file, id, &text, occurrence, &output, json),
            CommentCommand::Reply {
                file,
                id,
                author,
                text,
                date,
                undated,
                initials,
                output,
                json,
            } => commands::comment_reply(
                &file,
                id,
                &author,
                initials.as_deref(),
                &text,
                comment_date(date.as_deref(), undated),
                &output,
                json,
            ),
            CommentCommand::Resolve {
                file,
                id,
                output,
                json,
            } => commands::comment_resolve(&file, id, &output, json),
            CommentCommand::Remove {
                file,
                id,
                output,
                json,
            } => commands::comment_remove(&file, id, &output, json),
        },
        Command::Revision { command } => match command {
            RevisionCommand::List { file, json } => commands::revision_list(&file, json),
            RevisionCommand::Accept {
                file,
                selector,
                output,
                json,
            } => commands::resolve_revisions(
                &file,
                commands::RevisionAction::Accept,
                commands::RevisionSelector {
                    id: selector.id,
                    author: selector.author.as_deref(),
                    start_date: selector.start_date.as_deref(),
                    end_date: selector.end_date.as_deref(),
                },
                &output,
                json,
            ),
            RevisionCommand::Reject {
                file,
                selector,
                output,
                json,
            } => commands::resolve_revisions(
                &file,
                commands::RevisionAction::Reject,
                commands::RevisionSelector {
                    id: selector.id,
                    author: selector.author.as_deref(),
                    start_date: selector.start_date.as_deref(),
                    end_date: selector.end_date.as_deref(),
                },
                &output,
                json,
            ),
        },
        Command::Compare {
            original,
            edited,
            author,
            timestamp,
            granularity,
            ignore_formatting,
            ignore_whitespace,
            ignore_fields,
            ignore_comments,
            ignore_stories,
            output,
            json,
        } => commands::compare(
            &original,
            &edited,
            &author,
            &timestamp,
            &oxoffice_docx::ComparisonOptions {
                granularity,
                ignore_formatting,
                ignore_whitespace,
                ignore_fields,
                ignore_comments,
                ignored_stories: ignore_stories,
            },
            &output,
            json,
        ),
        Command::Bibliography { command } => bibliography::run(command),
        Command::Fields { command } => match command {
            FieldsCommand::List { file, json } => commands::fields_list(&file, json),
            FieldsCommand::Update {
                file,
                now,
                output,
                json,
            } => commands::fields_update(&file, now, &output, json),
        },
        Command::Images { command } => match command {
            ImagesCommand::Extract { file, dir, json } => {
                commands::images_extract(&file, &dir, json)
            }
        },
        Command::Meta { command } => match command {
            MetaCommand::Get { file, json } => commands::meta_get(&file, json),
            MetaCommand::Set {
                file,
                core,
                custom,
                remove_custom,
                output,
                json,
            } => commands::meta_set(
                &file,
                &commands::MetaChanges {
                    title: core.title,
                    author: core.author,
                    subject: core.subject,
                    keywords: core.keywords,
                    description: core.description,
                    category: core.category,
                    custom,
                    remove_custom,
                },
                &output,
                json,
            ),
        },
        Command::Fill {
            file,
            tags,
            values,
            date_names_fallback,
            output,
            json,
        } => {
            let options = commands::value_options(date_names_fallback);
            match values {
                Some(values) => commands::fill_values(&file, &values, &options, &output, json),
                None => commands::fill(&file, &tags, &options, &output, json),
            }
        }
        Command::Toc { command } => match command {
            TocCommand::Rebuild { file, output, json } => {
                commands::toc_rebuild(&file, &output, json)
            }
        },
    };

    // Standard output is line buffered, so a last line without a newline is
    // only written, and can only fail, when it is flushed.
    let result = result.and_then(|()| io::stdout().flush().map_err(Into::into));
    if let Err(e) = result {
        // A reader that closes standard output early, as `| head` does, ends
        // the output. That is not a failure of the command.
        let closed_stdout = e
            .downcast_ref::<io::Error>()
            .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe);
        if !closed_stdout || signing_command {
            eprintln!("Error: {e}");
            let code = oxoffice_cli_support::exit_code(&*e);
            process::exit(if code != 1 {
                code
            } else if diff_exit_code {
                2
            } else {
                1
            });
        }
    }
    if diff_exit_code && diff_status != 0 {
        process::exit(diff_status);
    }
}

/// The date `--date` and `--undated` give a new comment or reply: the
/// current time when neither is given.
fn comment_date(date: Option<&str>, undated: bool) -> oxoffice_docx::CommentDate<'_> {
    match (date, undated) {
        (Some(date), _) => oxoffice_docx::CommentDate::At(date),
        (None, true) => oxoffice_docx::CommentDate::Undated,
        (None, false) => oxoffice_docx::CommentDate::Now,
    }
}
