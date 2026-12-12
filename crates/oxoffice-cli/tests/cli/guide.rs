//! `oxoffice <format> guide`: every page fits its budget, cites only commands,
//! flags and guide sections that exist, carries no skill plumbing, and the
//! help leads an agent to it.

use std::process::{Command, Output};

use oxoffice_cli_support::guide::{self, Page};

const FORMATS: [&str; 3] = ["docx", "pptx", "xlsx"];
/// What `oxoffice <format> guide` prints with no argument: the `start` page
/// with the shared sections and the list of pages.
const START_BUDGET: usize = 10 * 1024;
/// A section is printed whole, so one must never cost much more than the
/// default output.
const UNIT_BUDGET: usize = 4500;
/// The size cap of each written page, `start` measured as printed above.
const PAGE_BUDGETS: [(&str, usize); 5] = [
    ("python", 20_000),
    ("interop", 10_000),
    ("recipes", 8_000),
    ("examples", 50_000),
    ("output", 21_000),
];
/// What a page of the skills says that has no meaning here: their shell
/// functions, their files and the release they were checked with.
const PLUMBING: [&str; 8] = [
    "`ox`",
    "oxpy",
    "$O/",
    "references/",
    "SKILL.md",
    "python-api.md",
    "operations.md",
    "checked on",
];

fn pages(format: &str) -> &'static [Page<'static>] {
    match format {
        "docx" => oxoffice_docx_cli::guide_pages(),
        "pptx" => oxoffice_pptx_cli::guide_pages(),
        "xlsx" => oxoffice_xlsx_cli::guide_pages(),
        _ => unreachable!(),
    }
}

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn stdout(args: &[&str]) -> String {
    let output = oxoffice(args);
    assert!(
        output.status.success(),
        "oxoffice {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8")
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

/// Every page as the guide serves it: `start` with the shared sections.
fn served(format: &str) -> Vec<(String, String)> {
    pages(format)
        .iter()
        .map(|page| {
            let found = guide::look_up(format, pages(format), &strings(&[page.name]));
            (page.name.to_owned(), found.text(true, "--all"))
        })
        .collect()
}

#[test]
fn every_page_has_a_title_and_sections_within_their_budget() {
    for format in FORMATS {
        let all = pages(format);
        assert_eq!(all[0].name, guide::START, "{format}: start comes first");
        for page in all {
            assert!(
                page.name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'-'),
                "{format}: page name {:?}",
                page.name
            );
            assert!(
                page.text.starts_with("# "),
                "{format} {}: no `# title` line",
                page.name
            );
            let found = guide::look_up(format, all, &strings(&[page.name]));
            assert!(
                !found.units.is_empty(),
                "{format} {}: no section",
                page.name
            );
            for unit in &found.units {
                assert!(
                    unit.text.len() <= UNIT_BUDGET,
                    "{format} {} \"{}\": {} bytes, over {UNIT_BUDGET}",
                    page.name,
                    unit.title,
                    unit.text.len()
                );
            }
            if let Some((_, cap)) = PAGE_BUDGETS.iter().find(|(name, _)| *name == page.name) {
                assert!(
                    page.text.len() <= *cap,
                    "{format} {}: {} bytes, over its cap of {cap}",
                    page.name,
                    page.text.len()
                );
            }
        }
        let start = stdout(&[format, "guide"]);
        assert!(
            start.len() <= START_BUDGET,
            "oxoffice {format} guide prints {} bytes, over {START_BUDGET}",
            start.len()
        );
        for page in all.iter().filter(|p| p.name != guide::START) {
            assert!(
                start.contains(&format!("- `{}`: ", page.name)),
                "{format}: start does not list {}",
                page.name
            );
        }
    }
}

#[test]
fn no_page_carries_the_plumbing_of_a_skill() {
    for format in FORMATS {
        for (page, text) in served(format) {
            // `ox` as a word: the shell function of the skills, not "text box".
            let shell_function = text
                .match_indices("ox ")
                .any(|(i, _)| i == 0 || !text.as_bytes()[i - 1].is_ascii_alphanumeric());
            let found = PLUMBING
                .iter()
                .find(|w| text.contains(**w))
                .copied()
                .or(shell_function.then_some("ox "));
            assert!(
                found.is_none(),
                "{format} {page}: {found:?}; write `oxoffice ...`, plain Python and \
                 `oxoffice {format} guide PAGE WORD` instead"
            );
        }
    }
}

/// The `oxoffice ...` commands a page cites: in its code spans, and each
/// line of a code block that starts with `oxoffice`.
fn cited_commands(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            let line = line.split(" #").next().unwrap_or("").trim();
            if line.starts_with("oxoffice ") {
                found.push(line.to_owned());
            }
            continue;
        }
        for (i, span) in line.split('`').enumerate() {
            if i % 2 == 1 && span.starts_with("oxoffice ") {
                found.push(span.to_owned());
            }
        }
    }
    found
}

fn subcommand<'a>(command: &'a clap::Command, name: &str) -> Option<&'a clap::Command> {
    command
        .get_subcommands()
        .find(|c| c.get_name() == name && name != "help")
}

/// What is wrong with a cited command line: a command that does not exist,
/// or a flag its command does not take.
fn command_problem(root: &clap::Command, line: &str) -> Option<String> {
    let tokens: Vec<&str> = line
        .split_whitespace()
        .map(|t| t.trim_matches(|c| c == '[' || c == ']'))
        .take_while(|t| !matches!(*t, "|" | "||" | "&&" | ">" | ";"))
        .collect();
    let mut command = root;
    let mut i = 1;
    while i < tokens.len() && command.has_subcommands() && !tokens[i].starts_with('-') {
        // `oxoffice docx CMD --help`: a placeholder stands for any command.
        if tokens[i].bytes().all(|b| b.is_ascii_uppercase()) {
            return None;
        }
        if let Some(next) = subcommand(command, tokens[i]) {
            command = next;
            i += 1;
            continue;
        }
        // `xlsx comment F thread`: the file may come before the subcommand.
        match (i + 1..tokens.len().min(i + 3)).find(|&k| subcommand(command, tokens[k]).is_some()) {
            Some(k) => i = k,
            None => {
                return Some(format!(
                    "no command `{}` under `{}`",
                    tokens[i],
                    command.get_name()
                ));
            }
        }
    }
    let takes = |flag: &str| {
        command
            .get_arguments()
            .chain(root.get_arguments())
            .any(|arg| {
                flag.strip_prefix("--")
                    .map(|long| arg.get_long() == Some(long))
                    .or_else(|| {
                        flag.strip_prefix('-').map(|short| {
                            arg.get_short().map(String::from).as_deref() == Some(short)
                        })
                    })
                    .unwrap_or(false)
            })
            || matches!(flag, "--help" | "-h" | "--version" | "-V")
    };
    for token in &tokens[i..] {
        for flag in token.split('/') {
            let flag = flag.split('=').next().unwrap_or("");
            let is_flag = flag.len() > 1
                && flag.starts_with('-')
                && flag[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '-')
                && flag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            if is_flag && !takes(flag) {
                return Some(format!("`{}` takes no {flag}", command.get_name()));
            }
        }
    }
    None
}

#[test]
fn every_command_and_flag_a_page_cites_exists() {
    let root = oxoffice_cli::command();
    let mut checked = 0;
    for format in FORMATS {
        for (page, text) in served(format) {
            for line in cited_commands(&text) {
                checked += 1;
                if let Some(problem) = command_problem(&root, &line) {
                    panic!("{format} {page}: {problem}: `{line}`");
                }
            }
        }
    }
    assert!(
        checked > 100,
        "only {checked} commands found: is the scan broken?"
    );
}

#[test]
fn every_guide_look_up_a_page_cites_finds_a_section() {
    for format in FORMATS {
        for (page, text) in served(format) {
            for line in cited_commands(&text) {
                let tokens: Vec<&str> = line.split_whitespace().collect();
                let [_, cited_format, "guide", args @ ..] = tokens.as_slice() else {
                    continue;
                };
                // The list of pages names the shapes of a call, not a call.
                if args
                    .iter()
                    .any(|a| *a == "PAGE" || a.ends_with("...") || a.starts_with('-'))
                {
                    continue;
                }
                let found = guide::look_up(cited_format, pages(cited_format), &strings(args));
                assert!(
                    !found.units.is_empty(),
                    "{format} {page}: `{line}` finds no section"
                );
            }
        }
    }
}

#[test]
fn the_help_leads_an_agent_to_the_guide() {
    for flag in ["--help", "-h"] {
        let help = stdout(&[flag]);
        assert!(
            help.lines()
                .take(3)
                .any(|l| l.contains("oxoffice docx guide")),
            "oxoffice {flag}: no pointer to the guide near the top:\n{help}"
        );
    }
    for format in FORMATS {
        for flag in ["--help", "-h"] {
            let help = stdout(&[format, flag]);
            let first = help
                .split("Commands:\n")
                .nth(1)
                .and_then(|commands| commands.lines().next())
                .unwrap_or("");
            assert!(
                first.trim_start().starts_with("guide") && first.contains("Start here"),
                "oxoffice {format} {flag}: guide is not the first command: {first:?}"
            );
        }
    }
}

#[test]
fn a_search_prints_the_matching_sections_and_names_their_page() {
    let text = stdout(&["docx", "guide", "handles"]);
    assert!(text.starts_with("## Handles [python]\n"), "{text}");
    let text = stdout(&["docx", "guide", "python", "handles"]);
    assert!(text.starts_with("## Handles\n"), "{text}");
    // A long page lists its sections and says how to narrow it.
    let text = stdout(&["docx", "guide", "python"]);
    assert!(text.contains("- Handles\n"), "{text}");
    assert!(text.contains("--all"), "{text}");
    let output = oxoffice(&["docx", "guide", "zebra", "unicorn"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("No section of the docx guide"));
}

#[test]
fn the_record_holds_the_sections_and_the_titles_of_the_others() {
    let record: serde_json::Value =
        serde_json::from_str(&stdout(&["docx", "guide", "python", "--json"])).expect("JSON");
    assert_eq!(record["schema"], 1);
    assert_eq!(record["format"], "docx");
    assert_eq!(record["page"], "python");
    assert_eq!(record["shown"], 0, "the page is over the budget");
    assert!(
        record["more"]
            .as_array()
            .expect("more")
            .iter()
            .any(|u| u["title"] == "Handles")
    );
    let record: serde_json::Value =
        serde_json::from_str(&stdout(&["docx", "guide", "python", "--json", "--all"]))
            .expect("JSON");
    assert_eq!(record["shown"], record["total"]);
    assert!(
        record["units"][0]["text"]
            .as_str()
            .expect("text")
            .starts_with("## ")
    );
}

#[test]
fn encrypt_is_refused_by_a_command_that_writes_nothing() {
    let mut commands = vec![vec!["python"], vec!["limitations"]];
    for format in FORMATS {
        commands.push(vec![format, "guide"]);
        commands.push(vec![format, "api", "comment"]);
    }
    for command in commands {
        let refused = [&["--encrypt"][..], &command].concat();
        let output = oxoffice(&refused);
        assert_eq!(
            output.status.code(),
            Some(2),
            "oxoffice {}",
            refused.join(" ")
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("writes none"));
        let help = [&command[..command.len().min(2)], &["--help"][..]].concat();
        assert!(
            !stdout(&help).contains("--encrypt"),
            "oxoffice {}",
            help.join(" ")
        );
    }
}

/// Every command of a format that has no subcommand of its own, with its
/// path, except the ones that describe themselves.
fn leaves<'a>(
    command: &'a clap::Command,
    path: &str,
    found: &mut Vec<(String, &'a clap::Command)>,
) {
    for sub in command.get_subcommands() {
        let name = sub.get_name();
        if matches!(name, "guide" | "api" | "help") {
            continue;
        }
        let path = format!("{path} {name}");
        if sub.has_subcommands() {
            leaves(sub, &path, found);
        } else {
            found.push((path, sub));
        }
    }
}

#[test]
fn every_leaf_command_declares_its_python_call_and_the_call_exists() {
    let root = oxoffice_cli::command();
    for format in FORMATS {
        let command = subcommand(&root, format).expect("the format");
        let mut found = Vec::new();
        leaves(command, format, &mut found);
        assert!(found.len() > 30, "{format}: only {} leaves", found.len());
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../oxoffice-{format}-cli/api-index.json"));
        let index: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(folder).expect("the API index"))
                .expect("JSON");
        let names: std::collections::HashSet<String> = index
            .iter()
            .map(|entry| match entry["c"].as_str().unwrap_or("") {
                "" => entry["n"].as_str().unwrap_or("").to_owned(),
                class => format!("{class}.{}", entry["n"].as_str().unwrap_or("")),
            })
            .collect();
        for (path, leaf) in found {
            let declared = oxoffice_cli_support::guide::python_paragraphs(leaf);
            assert_eq!(
                declared.len(),
                1,
                "oxoffice {path}: needs one `Python: ...` paragraph at the end of its doc \
                 comment (calls in backticks, or `Python: none.`), has {declared:?}"
            );
            let line = &declared[0];
            let calls: Vec<&str> = line.split('`').skip(1).step_by(2).collect();
            if calls.is_empty() {
                assert!(line.starts_with("Python: none"), "oxoffice {path}: {line}");
            }
            for call in calls {
                assert!(
                    names.contains(call),
                    "oxoffice {path}: `{call}` is not in the {format} API index"
                );
            }
        }
    }
}

#[test]
fn the_tasks_page_lists_every_command_and_a_search_finds_its_section() {
    for format in FORMATS {
        let page = pages(format)
            .iter()
            .find(|p| p.name == "tasks")
            .expect("a tasks page");
        assert_eq!(pages(format)[1].name, "tasks", "{format}: after start");
        assert!(
            page.text
                .starts_with(&format!("# Tasks with oxoffice {format}\n"))
        );
        // Every command is there, with the calls it declares.
        let root = oxoffice_cli::command();
        let mut found = Vec::new();
        leaves(
            subcommand(&root, format).expect("the format"),
            format,
            &mut found,
        );
        for (path, leaf) in found {
            let line = page
                .text
                .lines()
                .find(|l| l.contains(&format!("`oxoffice {path}`")))
                .unwrap_or_else(|| panic!("{format}: no row for `oxoffice {path}` in tasks"));
            for declared in oxoffice_cli_support::guide::python_paragraphs(leaf) {
                assert!(
                    line.contains(&declared),
                    "{format} {path}: {line:?} lacks {declared:?}"
                );
            }
        }
        // Every section title of examples and recipes is listed under its heading.
        for (page_name, heading) in [("examples", "Examples"), ("recipes", "Recipes")] {
            let listed = page
                .text
                .split("\n## ")
                .find_map(|s| s.strip_prefix(&format!("{heading}\n")))
                .unwrap_or_else(|| panic!("{format}: no {heading} section in tasks"));
            let source = pages(format)
                .iter()
                .find(|p| p.name == page_name)
                .expect("the page");
            let titles = guide::look_up(format, pages(format), &strings(&[source.name]));
            assert!(!titles.units.is_empty());
            for unit in &titles.units {
                assert!(
                    listed.contains(&format!("\n- {}\n", unit.title)),
                    "{format}: tasks does not list the {page_name} section {:?}",
                    unit.title
                );
            }
        }
    }
    let text = stdout(&["docx", "guide", "tasks", "replace"]);
    assert!(text.starts_with("## replace: "), "{text}");
    assert!(
        text.contains("`oxoffice docx replace`. Python: `Document.replace_all`"),
        "{text}"
    );
    let text = stdout(&["xlsx", "guide", "tasks", "filter"]);
    assert!(text.contains("`oxoffice xlsx filter where`"), "{text}");
    // Over the output budget, the titles of the sections are the index.
    let text = stdout(&["docx", "guide", "tasks"]);
    assert!(text.contains("- comment: "), "{text}");
}

mod system {
    use super::*;

    #[test]
    fn python_says_the_standalone_binary_has_none() {
        let output = oxoffice(&["python"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("runs without Python"), "{stderr}");
        assert!(
            stderr.contains(&format!("oxoffice=={}", env!("CARGO_PKG_VERSION"))),
            "{stderr}"
        );
    }
}
