//! The `oxoffice` command line. `oxoffice docx`, `oxoffice pptx` and
//! `oxoffice xlsx` carry the command trees of the three document families,
//! and `oxoffice limitations` lists what this build cannot do yet.
//!
//! The native binary and the Python console script both enter through
//! [`main`], so they share parsing, exit statuses and output behaviour.

use std::ffi::OsString;
use std::io::Write;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};

/// The known limitations of this build, with their workarounds, as a JSON
/// array. Each entry has `id`, `format` (`docx`, `pptx`, `xlsx` or `all`),
/// `area`, `title`, `symptom`, `workaround` and `issue`, the number of the
/// GitHub issue that tracks it. The source is `limitations/<id>.json` next to
/// this crate's manifest, one file per entry, joined in file name order by
/// the build script.
pub const LIMITATIONS_JSON: &str = include_str!(concat!(env!("OUT_DIR"), "/limitations.json"));

/// The schema-1 JSON of an API search (`oxoffice <format> api WORD... --all
/// --json`), for `oxoffice.<format>.api()`. `format` is `docx`, `pptx` or
/// `xlsx`; any other value is `None`.
pub fn api_search_json(format: &str, words: &[String]) -> Option<String> {
    let index = match format {
        "docx" => oxoffice_docx_cli::API_INDEX,
        "pptx" => oxoffice_pptx_cli::API_INDEX,
        "xlsx" => oxoffice_xlsx_cli::API_INDEX,
        _ => return None,
    };
    let found = oxoffice_cli_support::api::search(index, format, words);
    Some(found.to_json(true).to_string())
}

#[derive(Parser)]
#[command(
    name = "oxoffice",
    version,
    about = "Inspect, convert, edit and render Word and PowerPoint files, inspect Excel workbooks",
    after_help = "Passwords: a password-protected input is opened with the password in the \
OXOFFICE_PASSWORD environment variable. With --encrypt, a document or workbook the command \
writes is password-protected with the password in OXOFFICE_NEW_PASSWORD, else OXOFFICE_PASSWORD. \
A password is never taken from an argument, where it would land in the shell history."
)]
struct Cli {
    /// Password-protect the document or workbook the command writes, with the
    /// password in OXOFFICE_NEW_PASSWORD (else OXOFFICE_PASSWORD)
    #[arg(long, global = true)]
    encrypt: bool,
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

/// Parse the arguments. `--encrypt` is global, so every command lists it;
/// `api` writes nothing, so its help hides it.
fn parse(args: Vec<OsString>) -> Cli {
    let mut command = Cli::command();
    for family in ["docx", "pptx", "xlsx"] {
        command = command.mut_subcommand(family, |family| {
            // The same id as the global flag: clap keeps this hidden one and
            // does not propagate its own, so help does not list it.
            family.mut_subcommand("api", |api| {
                api.arg(
                    clap::Arg::new("encrypt")
                        .long("encrypt")
                        .hide(true)
                        .action(clap::ArgAction::SetTrue),
                )
            })
        });
    }
    let mut matches = command.get_matches_from(args);
    Cli::from_arg_matches_mut(&mut matches).unwrap_or_else(|error| error.exit())
}

fn run(args: Vec<OsString>) {
    let cli = parse(args);
    oxoffice_cli_support::set_encrypt_output(cli.encrypt);
    match cli.family {
        Family::Docx(cli) => oxoffice_docx_cli::run(cli),
        Family::Pptx(cli) => oxoffice_pptx_cli::run(cli),
        Family::Xlsx(cli) => oxoffice_xlsx_cli::run(cli),
        Family::Limitations(args) => limitations(&args),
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
