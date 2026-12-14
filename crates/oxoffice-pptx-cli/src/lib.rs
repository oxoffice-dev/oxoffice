//! The `oxoffice pptx` command tree: command-line access to the public
//! `oxoffice-pptx` facade.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process;

use clap::{Parser, Subcommand};

mod commands;

/// The index `oxoffice pptx api` searches: a JSON array of the public names of
/// `oxoffice.pptx`, built from the Python stubs by `scripts/gen_api_index.py`.
pub const API_INDEX: &str = include_str!("../api-index.json");

/// The pages of `oxoffice pptx guide`, `start` first, in the order the guide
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
            "pptx",
            &<Cli as clap::CommandFactory>::command(),
            GUIDE,
        )
    })
}

#[derive(Parser)]
#[command(version, about = "CLI tool for PPTX files")]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum FontCommand {
    /// List native font records and faces
    ///
    /// Python: `Presentation.embedded_fonts`.
    List {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Embed one caller-owned font face with explicit license authorization
    ///
    /// Python: `Presentation.embed_font`.
    Embed {
        file: PathBuf,
        /// Exact font record/typeface name
        #[arg(long)]
        name: String,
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
        /// Name of the licence the font is embedded under; it must not be empty
        #[arg(long)]
        license_identity: String,
        #[arg(long, short = 'o')]
        output: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Remove a named font record, or only the selected embedded face
    ///
    /// Without `--kind` the whole record goes. With it only that face goes, and the record stays, with no face, when
    /// it was the last. A name or kind that is not embedded exits 1 and writes nothing.
    ///
    /// Python: `Presentation.remove_embedded_font`, `Presentation.remove_font`.
    Remove {
        file: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, value_parser = ["regular", "bold", "italic", "bold-italic"])]
        kind: Option<String>,
        #[arg(long, short = 'o')]
        output: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Read flags, or set explicitly named tri-state flags into a new output
    ///
    /// Without `--output` it only reads the flags. To change one, give `--output` and at least one flag. `none`
    /// removes the flag from the file, which is not the same as `false`.
    ///
    /// Python: `Presentation.embed_true_type_fonts`, `Presentation.save_subset_fonts`.
    Settings {
        file: PathBuf,
        #[arg(long, value_parser = ["true", "false", "none"])]
        embed_true_type_fonts: Option<String>,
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
    /// docstring. A class name alone lists its members; a name typed exactly, or a single match, prints
    /// its whole docstring
    Api {
        /// Words to match, in any order (`comment`, `bookmark range`, `Paragraph`)
        #[arg(required = true)]
        words: Vec<String>,
        /// Print every match, not the first few
        #[arg(long)]
        all: bool,
        /// Print the whole docstring of every hit shown
        #[arg(long)]
        doc: bool,
        /// Output the matches as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Sign current package content with a local PKCS#8 key and X.509 certificate
    ///
    /// Signs every part and relationship and writes `/_xmlsignatures/sig1.xml`. A package that is already signed,
    /// or has an external relationship (a hyperlink to a web address is one), is refused. Any edit afterwards makes
    /// the signature invalid.
    ///
    /// Python: `Presentation.sign`.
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
    /// Exits 0 only when the deck has a signature and every one is valid and complete. An invalid or partial
    /// signature, or no signature at all, exits 1. A file edited after it was signed keeps its signatures, marked
    /// invalid: they are reported invalid here.
    ///
    /// Python: `Presentation.verify_signatures`.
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
    /// Print presentation structure and metadata
    ///
    /// Python: `Presentation.slides`, `Presentation.core_properties`,
    /// `Presentation.app_properties`, `Presentation.slide_width`, `Presentation.slide_height`.
    Inspect {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Extract slide text in presentation order
    ///
    /// Python: `Shape.text`, `Slide.shapes`, `TextFrame.paragraphs`, `Slide.notes_text`.
    Text {
        file: PathBuf,
        /// Output paragraphs, runs, and speaker notes as schema-1 JSON
        #[arg(long)]
        json: bool,
        /// Print speaker notes after each slide's text (JSON always includes them)
        #[arg(long)]
        notes: bool,
    },
    /// Convert a presentation to PDF, images, semantic HTML, or Markdown
    ///
    /// `--notes`, `--skip-hidden` and `--embed-images` are for HTML and Markdown: with PDF or images they are
    /// refused.
    ///
    /// Python: `Presentation.to_pdf`, `Presentation.to_markdown`, `Presentation.to_html`,
    /// `Presentation.render_slides`.
    Convert {
        file: PathBuf,
        /// Directory containing caller font files (.ttf/.otf/.ttc); a folder that does not exist is an error
        #[arg(long)]
        font_dir: Option<PathBuf>,
        /// Use the embedded, caller and bundled fonts only, never a system
        /// font: the same output on every machine, characters they lack as
        /// empty boxes
        #[arg(long)]
        bundled_fonts_only: bool,
        #[arg(long, short = 't')]
        to: String,
        /// Output file. Image output of several slides writes `OUT_001.png`, `OUT_002.png` and so on beside it
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// Replace existing output files, but never the input file
        #[arg(long)]
        force: bool,
        /// Raster resolution, default 150
        #[arg(long)]
        dpi: Option<f64>,
        /// One-based slide range for image output, such as 1,3-5
        #[arg(long)]
        slides: Option<String>,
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
        /// Include speaker notes in semantic HTML or Markdown
        #[arg(long)]
        notes: bool,
        /// Omit hidden slides from semantic HTML or Markdown
        #[arg(long)]
        skip_hidden: bool,
        /// Embed semantic images (default true), or use --embed-images=false for adjacent assets
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true)]
        embed_images: Option<bool>,
        /// Output the files written as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Compare slide text using a longest-common-subsequence diff
    ///
    /// Prints nothing when the text of the two decks is the same.
    ///
    /// Python: none, no call compares two decks.
    Diff {
        file_a: PathBuf,
        file_b: PathBuf,
        /// Output the differences as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Replace literal presentation text while retaining run formatting
    ///
    /// Text in groups, tables and speaker notes is replaced too, and a match that spans several runs takes the
    /// formatting of the first one. Without `--expect` every pair must match at least once, else the command fails;
    /// `--expect 0` allows none. With `--expect`, or `expect` in a `--map` pair, nothing is written unless the count is
    /// exactly that. `--map` applies all the pairs or none, and the error names the pair that failed.
    ///
    /// Python: `Presentation.replace_all`, `Presentation.try_replace_text`.
    Replace {
        file: PathBuf,
        #[arg(
            long,
            short = 'p',
            required_unless_present = "map",
            requires = "value",
            conflicts_with = "map"
        )]
        placeholder: Option<String>,
        #[arg(long, short = 'v', requires = "placeholder", conflicts_with = "map")]
        value: Option<String>,
        /// JSON file holding an array of pairs, applied in order, such as
        /// [{"placeholder": "{{name}}", "value": "Ada", "expect": 2}]
        #[arg(long, value_name = "PAIRS_JSON")]
        map: Option<PathBuf>,
        /// Require exactly this many slide and speaker-note replacements
        #[arg(long, conflicts_with = "map")]
        expect: Option<usize>,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the count of each pair as JSON
        #[arg(long)]
        json: bool,
    },
    /// Validate a stored presentation package through its original XML
    ///
    /// Checks a finite stored subset: XML 1.0 lexical and character faults,
    /// one complete root per XML part including package metadata, the
    /// p:presentation root child sequence, unknown direct shape-tree
    /// children, required unqualified cNvPr id and name on physical owners,
    /// table row against grid column equality, PowerPoint role content-type
    /// overrides, and the existing parsed-model issues. This is not a full
    /// schema validator.
    ///
    /// Each issue is one sentence on stdout, and any issue exits 1.
    ///
    /// With `--fix -o OUT`, writes OUT with the faults of form a closed list
    /// of rewrites fixes without changing what the deck shows: a repeated
    /// property element that is an identical copy of the first in its parent
    /// is dropped (`a:pPr`, `a:endParaRPr`, `p:spPr`, `p:style`, `a:avLst`,
    /// `p:clrMapOvr`), a notes master on a slide master's theme part gets its
    /// own copy of it, and the children of `p:presentation` are put in the
    /// schema's order. Every other byte is kept; OUT is never the input. It
    /// prints one `Fixed` line per fix and one `Left` line per issue
    /// `validate` still reports on OUT, with why it was left; the exit status
    /// is 1 when anything is left.
    ///
    /// Python: `Presentation.validate`, `oxoffice.pptx.fix_file`.
    Validate {
        file: PathBuf,
        /// Output the verdict and the issues as schema-1 JSON
        #[arg(long)]
        json: bool,
        /// Write the deck with the faults of form fixed to `-o OUT`
        #[arg(long, requires = "output")]
        fix: bool,
        /// The fixed deck, a new file (with `--fix`)
        #[arg(long, short = 'o', requires = "fix")]
        output: Option<PathBuf>,
    },
    /// Render selected slides to image files
    ///
    /// Python: `Presentation.render_slides`, `Presentation.render_all_slides`.
    Render {
        file: PathBuf,
        /// Directory containing caller font files (.ttf/.otf/.ttc)
        #[arg(long)]
        font_dir: Option<PathBuf>,
        /// Use the embedded, caller and bundled fonts only, never a system
        /// font: the same output on every machine, characters they lack as
        /// empty boxes
        #[arg(long)]
        bundled_fonts_only: bool,
        /// Directory the images go to, created when absent; each is `<name>_slide<N>.png`
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// Replace existing slide images, but never the input file
        #[arg(long)]
        force: bool,
        #[arg(long, default_value = "150")]
        dpi: f64,
        #[arg(long)]
        slide: Option<String>,
        /// Output format: png, jpeg, tiff
        #[arg(long, default_value = "png")]
        format: String,
        /// JPEG quality from 1 through 100
        #[arg(long, default_value = "90")]
        quality: u8,
        /// Preserve unpainted PNG pixels as transparent
        #[arg(long)]
        transparent: bool,
        /// Exit with code 3, after writing the images, when the render left
        /// content out (a picture it could not draw); a font substitution
        /// does not count. The `--json` record lists every note as `diagnostics`
        #[arg(long)]
        strict: bool,
        /// Render only the slides that differ from this other version of the
        /// deck (the check after an edit); slides are compared by position,
        /// by what they draw
        #[arg(long, conflicts_with = "slide")]
        changed_from: Option<PathBuf>,
        /// The most slides --changed-from draws as separate images
        #[arg(long, default_value = "6")]
        max_slides: usize,
        /// Draw the selected slides (all by default) as numbered thumbnails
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
    /// Render slide one as a proportional 320-pixel-wide PNG
    ///
    /// Python: `Presentation.render_slide_to_png`.
    Thumbnail {
        file: PathBuf,
        /// Directory containing caller font files (.ttf/.otf/.ttc)
        #[arg(long)]
        font_dir: Option<PathBuf>,
        /// Use the embedded, caller and bundled fonts only, never a system
        /// font: the same output on every machine, characters they lack as
        /// empty boxes
        #[arg(long)]
        bundled_fonts_only: bool,
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// Replace an existing output file, but never the input file
        #[arg(long)]
        force: bool,
        /// Output the file written as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// List the shapes of each slide, those inside groups included, in z-order
    ///
    /// Python: `Slide.shapes`, `ShapeCollection.walk`.
    Shapes {
        file: PathBuf,
        /// One-based slide number, every slide when absent
        #[arg(long)]
        slide: Option<usize>,
        /// Output the shapes with their paths as schema-1 JSON
        #[arg(long)]
        json: bool,
    },
    /// Print each slide title and recursive paragraph outline
    ///
    /// Every shape other than the title lists its paragraph tree, the members of groups and the cells of tables
    /// included.
    ///
    /// Python: `ShapeCollection.title`, `TextFrame.paragraphs`, `Paragraph.level`, `Slide.notes_text`.
    Outline {
        file: PathBuf,
        /// Output titles, outline items, and speaker notes as schema-1 JSON
        #[arg(long)]
        json: bool,
        /// Print speaker notes after each slide's outline (JSON always includes them)
        #[arg(long)]
        notes: bool,
    },
    /// Apply slide-owned footer fields to the presentation
    ///
    /// The defaults are those of the Python call: the slide number is shown
    /// and the slides on a title layout are left without any field; with
    /// no `--footer` there is no footer and with no `--date` no date.
    /// `--slide-number=false` and `--skip-title=false` turn the first two off.
    ///
    /// Python: `Presentation.set_header_footer`.
    Footer {
        file: PathBuf,
        /// Show the slide number (default true; `--slide-number=false` for none)
        #[arg(long, num_args = 0..=1, require_equals = true, default_value_t = true, default_missing_value = "true")]
        slide_number: bool,
        /// The footer text (default: no footer)
        #[arg(long)]
        footer: Option<String>,
        /// off (default), auto for an uncached automatic field, or fixed text
        #[arg(long, default_value = "off")]
        date: String,
        /// The field type of an automatic date
        #[arg(long, default_value = "datetime1")]
        date_format: String,
        /// Explicit automatic date cache, without consulting the clock
        #[arg(long)]
        date_cache: Option<String>,
        /// Leave the slides on a title layout without any field (default true;
        /// `--skip-title=false` gives them the fields too)
        #[arg(long, num_args = 0..=1, require_equals = true, default_value_t = true, default_missing_value = "true")]
        skip_title: bool,
        #[arg(long, short = 'o')]
        output: Option<PathBuf>,
        /// Replace an existing output file, but never the input file
        #[arg(long)]
        force: bool,
        #[arg(long)]
        json: bool,
    },
    /// List what another application drops or shows differently in a deck
    ///
    /// Only what was checked in that application is listed: for Google
    /// Slides, modern comments, equations, soft edges, glow and artistic
    /// effects.
    ///
    /// Python: `Presentation.compatibility_report`.
    Check {
        file: PathBuf,
        /// The application the deck is for
        #[arg(long, value_parser = ["google-slides"])]
        target: String,
        /// Output the items as JSON
        #[arg(long)]
        json: bool,
    },
    /// Inspect and mutate PowerPoint comment threads
    Comment {
        #[command(subcommand)]
        command: CommentCommand,
    },
    /// Add, duplicate, remove, move, hide and show slides
    Slide {
        #[command(subcommand)]
        command: SlideCommand,
    },
    /// Write speaker notes without trimming or newline conversion
    Notes {
        #[command(subcommand)]
        command: NotesCommand,
    },
    /// Report every admitted text owner through the shared native fit solver
    ///
    /// The whole deck is always covered. Exits 0 when every frame fits, 1 when one overflows or cannot be assessed
    /// (reason `cannot-assess` in `--json`), and 2 when the file cannot be read.
    ///
    /// Python: `Presentation.fit_report`, `Presentation.text_layout`.
    Fit {
        file: PathBuf,
        #[arg(long)]
        json: bool,
        /// Directory containing caller fonts, otherwise deterministic bundled fonts
        #[arg(long)]
        font_dir: Option<PathBuf>,
    },
    /// Read and write core document properties
    Meta {
        #[command(subcommand)]
        command: MetaCommand,
    },
}

#[derive(Subcommand)]
enum SlideCommand {
    /// Import selected slides from another deck into a new output file
    ///
    /// Speaker notes and comments come with the slides. A jump to a slide that was not imported is dropped and
    /// reported. Without `--keep-source-formatting` each copy takes the layout of the destination that has the name
    /// of its source layout.
    ///
    /// Python: `SlideCollection.import_slides`.
    Import {
        destination: PathBuf,
        source: PathBuf,
        /// One-based source selection in caller order, such as 1,3-5
        #[arg(long)]
        slides: Option<String>,
        /// One-based insertion position, append when absent
        #[arg(long)]
        at: Option<usize>,
        /// Destination layout for every imported slide: its name, or its
        /// one-based number in master order; default the layout of the
        /// destination named like the slide's source layout
        #[arg(long, conflicts_with = "keep_source_formatting")]
        layout: Option<String>,
        /// Keep each slide's source layout, master and theme; speaker notes
        /// keep their look, except script fonts left automatic by the source
        #[arg(long)]
        keep_source_formatting: bool,
        #[arg(long, short = 'o')]
        output: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Add a slide from a layout, at the end or at a one-based position
    ///
    /// Python: `SlideCollection.add_slide`, `SlideCollection.add_slide_at`.
    Add {
        file: PathBuf,
        /// Layout name, or its one-based number in master order; an unknown name lists the layouts
        #[arg(long)]
        layout: String,
        /// One-based position of the new slide, the end when absent
        #[arg(long)]
        at: Option<usize>,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Duplicate one slide, inserting the copy right after it
    ///
    /// Python: `SlideCollection.duplicate`.
    Duplicate {
        file: PathBuf,
        /// One-based slide number
        slide: usize,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove one slide with its notes and comments
    ///
    /// Python: `SlideCollection.remove`.
    Remove {
        file: PathBuf,
        /// One-based slide number
        slide: usize,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Move one slide to another one-based position
    ///
    /// Python: `SlideCollection.move`.
    Move {
        file: PathBuf,
        /// One-based slide number
        slide: usize,
        /// One-based final position
        #[arg(long)]
        to: usize,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Hide one slide from the slide show
    ///
    /// The output is written even when the slide was hidden already; `--json` then says `changed: false`.
    ///
    /// Python: `Slide.hidden`.
    Hide {
        file: PathBuf,
        /// One-based slide number
        slide: usize,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show one hidden slide in the slide show again
    ///
    /// The output is written even when the slide was shown already; `--json` then says `changed: false`.
    ///
    /// Python: `Slide.hidden`.
    Show {
        file: PathBuf,
        /// One-based slide number
        slide: usize,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum NotesCommand {
    /// Replace the speaker notes of one slide, creating them when absent
    ///
    /// Python: `Slide.notes_text`.
    Set {
        file: PathBuf,
        /// One-based slide number
        slide: usize,
        /// Notes text, one paragraph per line
        #[arg(
            long,
            required_unless_present = "from_file",
            conflicts_with = "from_file"
        )]
        text: Option<String>,
        /// Read the notes text from a UTF-8 file
        #[arg(long, value_name = "PATH")]
        from_file: Option<PathBuf>,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum MetaCommand {
    /// Print the core properties
    ///
    /// Python: `Presentation.core_properties`.
    Get {
        file: PathBuf,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Set core properties
    ///
    /// Python: `Presentation.core_properties`.
    Set {
        file: PathBuf,
        #[arg(long)]
        title: Option<String>,
        /// Author (dc:creator)
        #[arg(long)]
        author: Option<String>,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        keywords: Option<String>,
        /// Description (comments)
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        category: Option<String>,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the properties written as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum CommentCommand {
    /// List comments and their replies in slide order, modern then classic
    ///
    /// Python: `Slide.comments`, `Slide.classic_comments`.
    List {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Add a comment to one slide
    ///
    /// The comment is anchored on the slide only, not on a shape or a text. Its id is a GUID, the one `comment list
    /// --json` shows.
    ///
    /// Python: `Slide.add_comment`, `Presentation.add_comment_author`.
    Add {
        file: PathBuf,
        /// One-based slide number
        #[arg(long)]
        slide: usize,
        /// Comment author, reused by name or added to the author list
        #[arg(long)]
        author: String,
        /// Initials recorded when the author is added
        #[arg(long)]
        initials: Option<String>,
        #[arg(long)]
        text: String,
        /// Creation date and time, such as 2026-11-21T10:00:00Z (the zone may be omitted)
        #[arg(long)]
        date: String,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Reply to an existing comment thread
    ///
    /// Python: `Slide.reply_to_comment`.
    Reply {
        file: PathBuf,
        /// Comment id of the thread (the GUID `comment list --json` shows)
        #[arg(long)]
        id: String,
        /// Reply author, reused by name or added to the author list
        #[arg(long)]
        author: String,
        #[arg(long)]
        text: String,
        /// Creation date and time, such as 2026-11-21T10:00:00Z (the zone may be omitted)
        #[arg(long)]
        date: String,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Mark one comment thread resolved
    ///
    /// Python: `Slide.resolve_comment`.
    Resolve {
        file: PathBuf,
        /// Comment id of the thread (the GUID `comment list --json` shows)
        #[arg(long)]
        id: String,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Convert every modern comment to a classic one (the format PowerPoint
    /// 2007 to 2019 wrote), for Google Slides, which shows classic comments only
    ///
    /// Replies become classic comments that name their thread. A resolved
    /// thread becomes open, and an anchor on a shape or on text becomes a
    /// position: each loss is listed.
    ///
    /// Python: `Presentation.convert_comments`.
    Convert {
        file: PathBuf,
        /// Convert to classic comments (the one conversion there is)
        #[arg(long, required = true)]
        classic: bool,
        #[arg(long, short = 'o')]
        output: PathBuf,
        /// Output the operation record as JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove one comment with its replies, or one reply
    ///
    /// Python: `Slide.remove_comment`.
    Remove {
        file: PathBuf,
        /// Comment or reply id (the GUID `comment list --json` shows)
        #[arg(long)]
        id: String,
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
        oxoffice_cli_support::guide::run("pptx", guide_pages(), args, *all, *json);
        return;
    }
    if let Command::Api {
        words,
        all,
        doc,
        json,
    } = &cli.command
    {
        oxoffice_cli_support::api::run(API_INDEX, "pptx", words, *all, *doc, *json);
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

    if let Command::Validate {
        file, json, output, ..
    } = &cli.command
    {
        let verdict = match output {
            Some(output) => commands::validate_fix(file, output, *json),
            None => commands::validate(file, *json),
        };
        match verdict {
            Ok(true) => return,
            Ok(false) => process::exit(1),
            Err(error) => {
                eprintln!("Error: {error}");
                process::exit(1);
            }
        }
    }

    if let Command::Fit {
        file,
        json,
        font_dir,
    } = &cli.command
    {
        match commands::fit(file, *json, font_dir.as_deref()) {
            Ok(false) => return,
            Ok(true) => process::exit(1),
            Err(error) => {
                eprintln!("Error: {error}");
                process::exit(2);
            }
        }
    }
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
                font,
                kind,
                license_authorized,
                license_overrides_font_restriction,
                license_identity,
                output,
                json,
            } => commands::font_embed(
                &file,
                &commands::FontEmbedOptions {
                    name: &name,
                    font: &font,
                    kind: &kind,
                    license_authorized,
                    license_overrides_font_restriction,
                    license_identity: &license_identity,
                    output: &output,
                    json,
                },
            ),
            FontCommand::Remove {
                file,
                name,
                kind,
                output,
                json,
            } => commands::font_remove(&file, &name, kind.as_deref(), &output, json),
            FontCommand::Settings {
                file,
                embed_true_type_fonts,
                save_subset_fonts,
                output,
                json,
            } => commands::font_settings(
                &file,
                embed_true_type_fonts.as_deref(),
                save_subset_fonts.as_deref(),
                output.as_deref(),
                json,
            ),
        },

        Command::Inspect { file, json } => commands::inspect(&file, json),
        Command::Text { file, json, notes } => commands::text(&file, json, notes),
        Command::Convert {
            file,
            font_dir,
            bundled_fonts_only,
            to,
            output,
            force,
            dpi,
            slides,
            quality,
            transparent,
            strict,
            notes,
            skip_hidden,
            embed_images,
            json,
        } => {
            if matches!(to.as_str(), "html" | "md") {
                if font_dir.is_some()
                    || bundled_fonts_only
                    || dpi.is_some()
                    || slides.is_some()
                    || quality.is_some()
                    || transparent
                    || strict
                {
                    Err("semantic HTML and Markdown do not accept rendering options".into())
                } else {
                    commands::convert_semantic(
                        &file,
                        &to,
                        output.as_deref(),
                        force,
                        oxoffice_pptx::PresentationTextExportOptions {
                            include_notes: notes,
                            skip_hidden,
                            inline_images: embed_images.unwrap_or(true),
                        },
                        json,
                    )
                }
            } else if notes || skip_hidden || embed_images.is_some() {
                Err(
                    "--notes, --skip-hidden, and --embed-images require --to html or --to md"
                        .into(),
                )
            } else {
                commands::convert(
                    &file,
                    &to,
                    output.as_deref(),
                    force,
                    dpi.unwrap_or(150.0),
                    commands::ImageOptions {
                        font_dir: font_dir.as_deref(),
                        bundled_fonts_only,
                        slides: slides.as_deref(),
                        quality: quality.unwrap_or(90),
                        transparent,
                        strict,
                    },
                    json,
                )
            }
        }
        Command::Diff {
            file_a,
            file_b,
            json,
        } => commands::diff(&file_a, &file_b, json),
        Command::Replace {
            file,
            placeholder,
            value,
            map,
            expect,
            output,
            json,
        } => commands::replace(
            &file,
            placeholder.zip(value),
            map.as_deref(),
            expect,
            &output,
            json,
        ),
        Command::Validate { .. } => unreachable!("validate is dispatched above"),
        Command::Render {
            file,
            font_dir,
            bundled_fonts_only,
            output,
            force,
            dpi,
            slide,
            format,
            quality,
            transparent,
            strict,
            changed_from,
            max_slides,
            contact_sheet,
            columns,
            max_size,
            json,
        } => commands::render(
            &file,
            output.as_deref(),
            force,
            dpi,
            &format,
            commands::ImageOptions {
                font_dir: font_dir.as_deref(),
                bundled_fonts_only,
                slides: slide.as_deref(),
                quality,
                transparent,
                strict,
            },
            commands::SlideView {
                changed_from: changed_from.as_deref(),
                max_slides,
                contact_sheet,
                columns,
                max_size,
            },
            json,
        ),
        Command::Thumbnail {
            file,
            font_dir,
            bundled_fonts_only,
            output,
            force,
            json,
        } => commands::thumbnail(
            &file,
            output.as_deref(),
            force,
            font_dir.as_deref(),
            bundled_fonts_only,
            json,
        ),
        Command::Shapes { file, slide, json } => commands::shapes(&file, slide, json),
        Command::Outline { file, json, notes } => commands::outline(&file, json, notes),
        Command::Footer {
            file,
            slide_number,
            footer,
            date,
            date_format,
            date_cache,
            skip_title,
            output,
            force,
            json,
        } => commands::footer(
            &file,
            commands::FooterInput {
                slide_number,
                footer: footer.as_deref(),
                date: &date,
                date_format: &date_format,
                date_cache: date_cache.as_deref(),
                skip_title,
            },
            output.as_deref(),
            force,
            json,
        ),
        Command::Check { file, target, json } => commands::check(&file, &target, json),
        Command::Comment { command } => match command {
            CommentCommand::List { file, json } => commands::comment_list(&file, json),
            CommentCommand::Add {
                file,
                slide,
                author,
                initials,
                text,
                date,
                output,
                json,
            } => commands::comment_add(
                &file,
                slide,
                commands::CommentInput {
                    author: &author,
                    initials: initials.as_deref(),
                    text: &text,
                    date: &date,
                },
                &output,
                json,
            ),
            CommentCommand::Reply {
                file,
                id,
                author,
                text,
                date,
                output,
                json,
            } => commands::comment_reply(
                &file,
                &id,
                commands::CommentInput {
                    author: &author,
                    initials: None,
                    text: &text,
                    date: &date,
                },
                &output,
                json,
            ),
            CommentCommand::Resolve {
                file,
                id,
                output,
                json,
            } => commands::comment_resolve(&file, &id, &output, json),
            CommentCommand::Remove {
                file,
                id,
                output,
                json,
            } => commands::comment_remove(&file, &id, &output, json),
            CommentCommand::Convert {
                file,
                classic: _,
                output,
                json,
            } => commands::comment_convert_classic(&file, &output, json),
        },
        Command::Slide { command } => match command {
            SlideCommand::Import {
                destination,
                source,
                slides,
                at,
                layout,
                keep_source_formatting,
                output,
                json,
            } => commands::slide_import(
                &destination,
                &source,
                slides.as_deref(),
                at,
                layout.as_deref(),
                keep_source_formatting,
                &output,
                json,
            ),
            SlideCommand::Add {
                file,
                layout,
                at,
                output,
                json,
            } => commands::slide_add(&file, &layout, at, &output, json),
            SlideCommand::Duplicate {
                file,
                slide,
                output,
                json,
            } => commands::slide_edit(&file, commands::SlideEdit::Duplicate(slide), &output, json),
            SlideCommand::Remove {
                file,
                slide,
                output,
                json,
            } => commands::slide_edit(&file, commands::SlideEdit::Remove(slide), &output, json),
            SlideCommand::Move {
                file,
                slide,
                to,
                output,
                json,
            } => commands::slide_edit(&file, commands::SlideEdit::Move(slide, to), &output, json),
            SlideCommand::Hide {
                file,
                slide,
                output,
                json,
            } => commands::slide_edit(
                &file,
                commands::SlideEdit::Hidden(slide, true),
                &output,
                json,
            ),
            SlideCommand::Show {
                file,
                slide,
                output,
                json,
            } => commands::slide_edit(
                &file,
                commands::SlideEdit::Hidden(slide, false),
                &output,
                json,
            ),
        },
        Command::Notes { command } => match command {
            NotesCommand::Set {
                file,
                slide,
                text,
                from_file,
                output,
                json,
            } => commands::notes_set(
                &file,
                slide,
                text.as_deref(),
                from_file.as_deref(),
                &output,
                json,
            ),
        },
        Command::Meta { command } => match command {
            MetaCommand::Get { file, json } => commands::meta_get(&file, json),
            MetaCommand::Set {
                file,
                title,
                author,
                subject,
                keywords,
                description,
                category,
                output,
                json,
            } => commands::meta_set(
                &file,
                [title, author, subject, keywords, description, category],
                &output,
                json,
            ),
        },
        Command::Fit { .. } => unreachable!("fit verdict dispatched above"),
    };
    // Standard output is line buffered, so a last line without a newline is
    // only written, and can only fail, when it is flushed.
    let result = result.and_then(|()| io::stdout().flush().map_err(Into::into));
    if let Err(error) = result {
        // A reader that closes standard output early, as `| head` does, ends
        // the output. That is not a failure of the command.
        let closed_stdout = error
            .downcast_ref::<io::Error>()
            .is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe);
        if !closed_stdout || signing_command {
            eprintln!("Error: {error}");
            process::exit(oxoffice_cli_support::exit_code(&*error));
        }
    }
}
