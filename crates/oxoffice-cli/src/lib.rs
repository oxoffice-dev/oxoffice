//! The `oxoffice` command line. `oxoffice docx`, `oxoffice pptx` and
//! `oxoffice xlsx` carry the command trees of the three document families,
//! `oxoffice limitations` lists what this build cannot do yet, and
//! `oxoffice python` prints the Python interpreter that runs it, if any.
//!
//! The native binary and the Python console script both enter through
//! [`main`], so they share parsing, exit statuses and output behaviour.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};

/// The known limitations of this build, with their workarounds, as a JSON
/// array. Each entry has `id`, `format` (`docx`, `pptx`, `xlsx` or `all`),
/// `area`, `title`, `symptom`, `workaround` and `issue`, the number of the
/// GitHub issue that tracks it. The source is `limitations/<id>.json` next to
/// this crate's manifest, one file per entry, joined in file name order by
/// the build script.
pub const LIMITATIONS_JSON: &str = include_str!(concat!(env!("OUT_DIR"), "/limitations.json"));

/// The Python interpreter that runs this command line, set by the Python
/// package before it calls [`main`]; the standalone binary has none.
static PYTHON: OnceLock<PathBuf> = OnceLock::new();

/// Record the Python interpreter that runs this command line, for
/// `oxoffice python`. The Python package calls it with `sys.executable`
/// before [`main`]; the first call wins. It lives in this process only, so a
/// command the Python one starts does not inherit it.
pub fn set_python(path: PathBuf) {
    let _ = PYTHON.set(path);
}

/// The embedded pages of a format's guide; `None` for a format that is not
/// `docx`, `pptx` or `xlsx`.
fn guide_pages(format: &str) -> Option<&'static [oxoffice_cli_support::guide::Page<'static>]> {
    match format {
        "docx" => Some(oxoffice_docx_cli::guide_pages()),
        "pptx" => Some(oxoffice_pptx_cli::guide_pages()),
        "xlsx" => Some(oxoffice_xlsx_cli::guide_pages()),
        _ => None,
    }
}

/// The schema-1 JSON of a guide look-up (`oxoffice <format> guide ARG...
/// --json`, every unit with `all`), for `oxoffice.<format>.guide()`.
/// `format` is `docx`, `pptx` or `xlsx`; any other value is `None`.
pub fn guide_json(format: &str, args: &[String], all: bool) -> Option<String> {
    let found = oxoffice_cli_support::guide::look_up(format, guide_pages(format)?, args);
    Some(found.to_json(all).to_string())
}

/// The text `oxoffice <format> guide ARG...` prints, with `--all` when
/// `all`, for `print(oxoffice.<format>.guide(...))`; `all_hint` names the way
/// to ask for everything (`--all` on the command line, `all=True` in Python).
pub fn guide_text(format: &str, args: &[String], all: bool, all_hint: &str) -> Option<String> {
    let found = oxoffice_cli_support::guide::look_up(format, guide_pages(format)?, args);
    Some(found.text(all, all_hint))
}

/// The schema-1 JSON of an API search (`oxoffice <format> api WORD... --all
/// --json`, plus `--doc` when `doc`), for `oxoffice.<format>.api()`. `format`
/// is `docx`, `pptx` or `xlsx`; any other value is `None`.
pub fn api_search_json(format: &str, words: &[String], doc: bool) -> Option<String> {
    let index = match format {
        "docx" => oxoffice_docx_cli::API_INDEX,
        "pptx" => oxoffice_pptx_cli::API_INDEX,
        "xlsx" => oxoffice_xlsx_cli::API_INDEX,
        _ => return None,
    };
    let found = oxoffice_cli_support::api::search(index, format, words);
    Some(found.to_json(true, doc).to_string())
}

#[derive(Parser)]
#[command(
    name = "oxoffice",
    version,
    about = "Read, write, edit, compare, convert and render Word, PowerPoint and Excel files.\n\
New here, or an agent: start with `oxoffice docx guide` (or pptx, xlsx).",
    after_help = "Passwords: a password-protected input is opened with the password in the \
OXOFFICE_PASSWORD environment variable. With --encrypt, a document or workbook the command \
writes is password-protected with the password in OXOFFICE_NEW_PASSWORD, else OXOFFICE_PASSWORD. \
A document or workbook opened with a password is written with the same password; --decrypt \
writes it plain. A password is never taken from an argument, where it would land in the shell history."
)]
struct Cli {
    /// Password-protect the document or workbook the command writes, with the
    /// password in OXOFFICE_NEW_PASSWORD (else OXOFFICE_PASSWORD)
    #[arg(long, global = true)]
    encrypt: bool,
    /// Write the document or workbook plain when the input was opened with a
    /// password (it is otherwise written with the same password)
    #[arg(long, global = true, conflicts_with = "encrypt")]
    decrypt: bool,
    #[command(subcommand)]
    family: Family,
}

#[derive(Subcommand)]
enum Family {
    /// Word documents (.docx, .dotx)
    Docx(oxoffice_docx_cli::Cli),
    /// PowerPoint presentations (.pptx, .potx)
    Pptx(oxoffice_pptx_cli::Cli),
    /// Excel workbooks (.xlsx, .xlsm, .xltx, .xltm)
    Xlsx(oxoffice_xlsx_cli::Cli),
    /// List the known limitations of this build, with their workarounds
    Limitations(LimitationsArgs),
    /// Print the path of the Python interpreter that imports this oxoffice, for `"$(oxoffice python)"
    /// script.py`
    #[command(
        long_about = "Print the path of the Python interpreter that imports this oxoffice, and nothing \
else, for `\"$(oxoffice python)\" script.py` where only the command is on PATH (a uv tool, a pixi global \
tool). The standalone binary (the installer, a release archive) runs without Python: it says so and exits \
with status 1."
    )]
    Python,
}

#[derive(Args)]
struct LimitationsArgs {
    /// Only the limitations of this format
    #[arg(value_parser = ["docx", "pptx", "xlsx"])]
    format: Option<String>,
    /// Output the limitations as schema-1 JSON, under `limitations`
    #[arg(long)]
    json: bool,
}

/// Run the command line on `args`, the program name first.
///
/// A command that succeeds returns. A failure or a verdict ends the process
/// with its exit status, exactly as the native binary does. On Windows the
/// command runs on a thread with an 8 MiB stack, because a full comparison or
/// validation can exceed the one MiB main-thread stack.
pub fn main(args: Vec<OsString>) {
    #[cfg(windows)]
    {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(move || run(args))
            .expect("start oxoffice CLI thread")
            .join()
            .expect("oxoffice CLI thread panicked");
    }
    #[cfg(not(windows))]
    run(args);
}

/// `command` with a hidden `--encrypt` of its own. It has the id of the
/// global flag: clap keeps this hidden one and does not propagate its own,
/// so the help of a command that writes nothing does not list it.
fn hide_encrypt(command: clap::Command) -> clap::Command {
    command
        .arg(
            clap::Arg::new("encrypt")
                .long("encrypt")
                .hide(true)
                .action(clap::ArgAction::SetTrue),
        )
        .arg(
            clap::Arg::new("decrypt")
                .long("decrypt")
                .hide(true)
                .action(clap::ArgAction::SetTrue),
        )
}

/// The whole command tree of `oxoffice`, as it parses: what `--help` shows,
/// for tests that check the commands and flags a text cites. `--encrypt` is
/// global, so every command lists it; `api`, `guide`, `limitations` and
/// `python` write nothing, so their help hides it, and they refuse it.
pub fn command() -> clap::Command {
    let mut command = Cli::command()
        .mut_subcommand("python", hide_encrypt)
        .mut_subcommand("limitations", hide_encrypt);
    for family in ["docx", "pptx", "xlsx"] {
        command = command.mut_subcommand(family, |family| {
            family
                .mut_subcommand("api", hide_encrypt)
                .mut_subcommand("guide", hide_encrypt)
        });
    }
    command
}

/// Parse the arguments with [`command`], and say whether the command
/// written takes an output (`-o`): one that does writes a document or a
/// workbook, the only kind `--encrypt` and `--decrypt` apply to.
fn parse(args: Vec<OsString>) -> (Cli, bool) {
    let mut matches = command().get_matches_from(args);
    let takes_output = takes_output(&matches);
    let cli = Cli::from_arg_matches_mut(&mut matches).unwrap_or_else(|error| error.exit());
    (cli, takes_output)
}

/// Whether the command `matches` names has an output argument.
fn takes_output(matches: &clap::ArgMatches) -> bool {
    let mut command = command();
    let mut matches = matches;
    while let Some((name, sub)) = matches.subcommand() {
        let Some(found) = command.find_subcommand(name).cloned() else {
            return false;
        };
        command = found;
        matches = sub;
    }
    command
        .get_arguments()
        .any(|arg| arg.get_id() == "output" || arg.get_long() == Some("output"))
}

fn run(args: Vec<OsString>) {
    let (cli, takes_output) = parse(args);
    let writes_nothing = |family: &Family| writes_nothing(family) || !takes_output;
    if cli.encrypt && writes_nothing(&cli.family) {
        clap::Error::raw(
            clap::error::ErrorKind::ArgumentConflict,
            "--encrypt applies to a command that writes a document or a workbook; this one writes none\n",
        )
        .exit();
    }
    if cli.decrypt && writes_nothing(&cli.family) {
        clap::Error::raw(
            clap::error::ErrorKind::ArgumentConflict,
            "--decrypt applies to a command that writes a document or a workbook; this one writes none\n",
        )
        .exit();
    }
    oxoffice_cli_support::set_encrypt_output(cli.encrypt);
    oxoffice_cli_support::set_decrypt_output(cli.decrypt);
    match cli.family {
        Family::Docx(cli) => oxoffice_docx_cli::run(cli),
        Family::Pptx(cli) => oxoffice_pptx_cli::run(cli),
        Family::Xlsx(cli) => oxoffice_xlsx_cli::run(cli),
        Family::Limitations(args) => limitations(&args),
        Family::Python => python(),
    }
}

/// Whether the command is one of those that hide `--encrypt`.
fn writes_nothing(family: &Family) -> bool {
    match family {
        Family::Docx(cli) => cli.writes_nothing(),
        Family::Pptx(cli) => cli.writes_nothing(),
        Family::Xlsx(cli) => cli.writes_nothing(),
        Family::Limitations(_) => true,
        Family::Python => true,
    }
}

/// Print the interpreter `set_python` recorded, or say there is none and
/// exit with status 1.
fn python() {
    match PYTHON.get() {
        Some(path) => {
            let _ = writeln!(std::io::stdout().lock(), "{}", path.display());
        }
        None => {
            eprintln!(
                "oxoffice {}: this oxoffice is the standalone binary and runs without Python. \
For the Python API, install the package of the same version (`pip install oxoffice=={}`, or \
`uv tool install oxoffice=={}`) and use the Python it installs into.",
                env!("CARGO_PKG_VERSION"),
                env!("CARGO_PKG_VERSION"),
                env!("CARGO_PKG_VERSION"),
            );
            std::process::exit(1);
        }
    }
}

/// Print the limitations of one format, or of all of them. A closed output
/// pipe ends the listing quietly.
fn limitations(args: &LimitationsArgs) {
    let all: Vec<serde_json::Value> =
        serde_json::from_str(LIMITATIONS_JSON).expect("the build script writes a JSON array");
    let selected: Vec<&serde_json::Value> = all
        .iter()
        .filter(|entry| match args.format.as_deref() {
            Some(format) => entry["format"] == format || entry["format"] == "all",
            None => true,
        })
        .collect();
    let mut out = std::io::stdout().lock();
    if args.json {
        let record = oxoffice_cli_support::json_envelope(serde_json::json!({
            "limitations": selected,
        }))
        .expect("the record is an object without a schema key");
        let json = serde_json::to_string_pretty(&record).expect("entries serialise");
        let _ = writeln!(out, "{json}");
        return;
    }
    if selected.is_empty() {
        let _ = writeln!(out, "No known limitation.");
        return;
    }
    let text = |entry: &serde_json::Value, key: &str| entry[key].as_str().unwrap_or("").to_owned();
    for entry in selected {
        let lines = [
            format!(
                "{} [{}] {}",
                text(entry, "format"),
                text(entry, "area"),
                text(entry, "title")
            ),
            format!("  symptom:    {}", text(entry, "symptom")),
            format!("  workaround: {}", text(entry, "workaround")),
            format!(
                "  tracked in: https://github.com/oxoffice-dev/oxoffice/issues/{}",
                entry["issue"]
            ),
            String::new(),
        ];
        for line in lines {
            if writeln!(out, "{line}").is_err() {
                return;
            }
        }
    }
}
