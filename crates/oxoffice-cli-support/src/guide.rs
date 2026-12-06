//! The guide behind `oxoffice <format> guide` and `oxoffice.<format>.guide()`:
//! how to do a task with this version, where `api` says what a name is.
//!
//! A page is Markdown: a `# title` line, an introduction, then `## `
//! sections, the units a search returns. Each family's CLI crate embeds its
//! pages; [`SHARED`] holds the sections the three formats share, added to
//! every `start` with the list of pages. Both entry points call [`look_up`],
//! so the command line and Python give the same units in the same order.

use std::fmt::Write as _;
use std::io::{self, Write};

use serde_json::{Value, json};

use crate::api::has;

/// Characters the default output of a search or of a long page stops at.
/// At least one unit is always shown whole.
pub const TEXT_BUDGET: usize = 6000;
/// The page printed when no page is named. It is always printed whole.
pub const START: &str = "start";
/// The sections every `start` ends with, `{format}` standing for the format.
pub const SHARED: &str = include_str!("../guide/shared.md");

/// One embedded page: its name on the command line and its Markdown.
#[derive(Debug, Clone, Copy)]
pub struct Page<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

/// The page of the commands of `format`, built from its clap tree and the
/// titles of the other pages: each command with its one line and the Python
/// call that does the same, as the command declares it in its help (the last
/// paragraph of the doc comment, `Python: ...`). `guide`, `api` and `help`
/// describe themselves and are left out.
pub fn tasks_text(format: &str, root: &clap::Command, pages: &[Page<'_>]) -> String {
    let mut text = format!(
        "# Tasks with oxoffice {format}\n\n\
         Each command with what it does and the Python call that does the same; the tasks that \
         take code are under Examples and Recipes, by the title of their section in \
         `oxoffice {format} guide examples` and `guide recipes`. A command's options: \
         `oxoffice {format} CMD --help`; a call's arguments: `oxoffice {format} api NAME`.\n"
    );
    for command in root.get_subcommands() {
        let name = command.get_name();
        if matches!(name, "guide" | "api" | "help") {
            continue;
        }
        let _ = writeln!(text, "\n## {name}: {}\n", about(command));
        let path = format!("oxoffice {format} {name}");
        if command.has_subcommands() {
            leaves(&mut text, command, &path);
        } else {
            let _ = writeln!(text, "`{path}`. {}", python_of(command));
        }
    }
    for (name, heading) in [("examples", "Examples"), ("recipes", "Recipes")] {
        if let Some(page) = pages.iter().find(|p| p.name == name) {
            let _ = writeln!(text, "\n## {heading}\n");
            for unit in parse(name, page.text).units {
                let _ = writeln!(text, "- {}", unit.title);
            }
        }
    }
    text
}

fn about(command: &clap::Command) -> String {
    command
        .get_about()
        .map(ToString::to_string)
        .unwrap_or_default()
}

fn leaves(text: &mut String, group: &clap::Command, path: &str) {
    for command in group.get_subcommands() {
        if command.get_name() == "help" {
            continue;
        }
        let path = format!("{path} {}", command.get_name());
        if command.has_subcommands() {
            leaves(text, command, &path);
        } else {
            let _ = writeln!(
                text,
                "- `{path}`: {}. {}",
                about(command).trim_end_matches('.'),
                python_of(command)
            );
        }
    }
}

/// The `Python: ...` paragraphs of a command's help, each on one line.
pub fn python_paragraphs(command: &clap::Command) -> Vec<String> {
    command
        .get_long_about()
        .map(ToString::to_string)
        .unwrap_or_default()
        .split("\n\n")
        .filter(|p| p.starts_with("Python:"))
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

fn python_of(command: &clap::Command) -> String {
    python_paragraphs(command)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// The pages of `format` with `tasks`, built from its command tree, inserted
/// after `start`.
pub fn with_tasks(
    format: &str,
    root: &clap::Command,
    pages: &[Page<'static>],
) -> Vec<Page<'static>> {
    let text: &'static str = Box::leak(tasks_text(format, root, pages).into_boxed_str());
    let mut all = pages.to_vec();
    let at = all
        .iter()
        .position(|p| p.name == START)
        .map_or(0, |i| i + 1);
    all.insert(
        at,
        Page {
            name: "tasks",
            text,
        },
    );
    all
}

/// One `## ` section of a page, with its heading line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub page: String,
    pub title: String,
    pub text: String,
}

struct Parsed {
    name: String,
    title: String,
    intro: String,
    units: Vec<Unit>,
}

/// Split a page at its `## ` headings. A heading inside a code fence is
/// code, not a heading.
fn parse(name: &str, text: &str) -> Parsed {
    let mut title = String::new();
    let mut intro = String::new();
    let mut units: Vec<Unit> = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            if let Some(rest) = line.strip_prefix("# ")
                && title.is_empty()
                && units.is_empty()
            {
                title = rest.trim().to_owned();
                continue;
            }
            if let Some(rest) = line.strip_prefix("## ") {
                units.push(Unit {
                    page: name.to_owned(),
                    title: rest.trim().to_owned(),
                    text: String::new(),
                });
            }
        }
        let target = match units.last_mut() {
            Some(unit) => &mut unit.text,
            None => &mut intro,
        };
        target.push_str(line);
        target.push('\n');
    }
    let tidy = |text: &mut String| *text = format!("{}\n", text.trim());
    tidy(&mut intro);
    units.iter_mut().for_each(|unit| tidy(&mut unit.text));
    Parsed {
        name: name.to_owned(),
        title,
        intro,
        units,
    }
}

/// The pages of a format as the guide serves them: `start` gains the shared
/// sections and the list of the other pages.
fn parse_all(format: &str, pages: &[Page<'_>]) -> Vec<Parsed> {
    let mut parsed: Vec<Parsed> = pages.iter().map(|p| parse(p.name, p.text)).collect();
    let mut list = format!(
        "## Pages\n\n`oxoffice {format} guide PAGE` prints a page (its titles when it is long), \
         `guide PAGE WORD...` the sections of the page that match every word, \
         `guide WORD...` those of every page.\n\n"
    );
    for page in parsed.iter().filter(|p| p.name != START) {
        let _ = writeln!(
            list,
            "- `{}`: {} ({} sections)",
            page.name,
            page.title,
            page.units.len()
        );
    }
    if let Some(start) = parsed.iter_mut().find(|p| p.name == START) {
        let shared = parse(START, &SHARED.replace("{format}", format));
        start.units.extend(shared.units);
        start.units.push(Unit {
            page: START.to_owned(),
            title: "Pages".to_owned(),
            text: list,
        });
    }
    parsed
}

/// What a call of the guide found: a page in its own order, or the units
/// that match the words, best first.
#[derive(Debug)]
pub struct Outcome {
    pub format: String,
    /// The page that was asked for; `None` for a search over every page.
    pub page: Option<String>,
    pub words: Vec<String>,
    /// The title and the introduction of the page, for a page without words.
    heading: String,
    pub units: Vec<Unit>,
    /// How many of `units` the default output prints whole.
    pub shown: usize,
}

/// The rank of a unit for the words: `None` when a word is in neither its
/// title nor its text; a word in the title counts three times one in the text.
fn score(unit: &Unit, words: &[String]) -> Option<u32> {
    let title = unit.title.to_lowercase();
    let text = unit.text.to_lowercase();
    let mut total = 0;
    for word in words {
        total += if has(&title, word) {
            3
        } else if has(&text, word) {
            1
        } else {
            return None;
        };
    }
    Some(total)
}

/// Look `args` up in the pages of `format`. No argument is the `start` page.
/// A first argument that names a page keeps to that page: alone it gives the
/// page, with words the units of the page that match all of them. Any other
/// arguments are words searched in every page. A word matches as in `api`:
/// case ignored, with or without a plural s.
pub fn look_up(format: &str, pages: &[Page<'_>], args: &[String]) -> Outcome {
    let parsed = parse_all(format, pages);
    let raw: Vec<&str> = args.iter().flat_map(|a| a.split_whitespace()).collect();
    let (page, words) = match raw.split_first() {
        None => (Some(START), &raw[..]),
        Some((first, rest)) if parsed.iter().any(|p| p.name == *first) => (Some(*first), rest),
        Some(_) => (None, &raw[..]),
    };
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let scope = || parsed.iter().filter(|p| page.is_none_or(|n| p.name == n));

    let mut heading = String::new();
    let units: Vec<Unit>;
    let shown;
    if words.is_empty() {
        let found = scope().next().expect("a page without words was found");
        heading = format!("# {}\n", found.title);
        if found.intro.trim().is_empty() {
            heading.push('\n');
        } else {
            let _ = write!(heading, "\n{}\n", found.intro);
        }
        units = found.units.clone();
        let size: usize = heading.len() + units.iter().map(|u| u.text.len() + 1).sum::<usize>();
        shown = if found.name == START || size <= TEXT_BUDGET {
            units.len()
        } else {
            0
        };
    } else {
        let mut ranked: Vec<(u32, usize, &Unit)> = scope()
            .flat_map(|p| p.units.iter())
            .enumerate()
            .filter_map(|(i, unit)| score(unit, &words).map(|total| (total, i, unit)))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        units = ranked
            .into_iter()
            .map(|(_, _, unit)| unit.clone())
            .collect();
        let mut count = 0;
        let mut chars = 0;
        for unit in &units {
            let size = unit.text.len() + 1;
            if count >= 1 && chars + size > TEXT_BUDGET {
                break;
            }
            count += 1;
            chars += size;
        }
        shown = count;
    }
    Outcome {
        format: format.to_owned(),
        page: page.map(str::to_owned),
        words,
        heading,
        units,
        shown,
    }
}

impl Outcome {
    /// The sentence printed when no unit matches the words.
    fn no_match(&self) -> Option<String> {
        if self.words.is_empty() || !self.units.is_empty() {
            return None;
        }
        let query = self.words.join(" ");
        let format = &self.format;
        let place = match &self.page {
            Some(page) => format!("the `{page}` page of the {format} guide"),
            None => format!("the {format} guide"),
        };
        Some(format!(
            "No section of {place} matches \"{query}\". Try fewer or other words; \
             `oxoffice {format} guide` lists the pages, and `oxoffice {format} api WORD...` \
             searches the Python names."
        ))
    }

    /// The text of the default output, or of every unit with `all`.
    /// `all_hint` names the way to ask for all of them (`--all` on the
    /// command line).
    pub fn text(&self, all: bool, all_hint: &str) -> String {
        if let Some(message) = self.no_match() {
            return format!("{message}\n");
        }
        let format = &self.format;
        let count = if all { self.units.len() } else { self.shown };
        let mut text = self.heading.clone();
        if self.words.is_empty() {
            let page = self.page.as_deref().unwrap_or(START);
            if count == self.units.len() {
                for unit in &self.units {
                    text.push_str(&unit.text);
                    text.push('\n');
                }
                text.truncate(text.trim_end().len());
                text.push('\n');
            } else {
                for unit in &self.units {
                    let _ = writeln!(text, "- {}", unit.title);
                }
                let chars: usize = self.units.iter().map(|u| u.text.len()).sum();
                let _ = writeln!(
                    text,
                    "\n{} sections, {chars} characters. `oxoffice {format} guide {page} WORD...` \
                     prints the sections that match every word, {all_hint} the whole page.",
                    self.units.len()
                );
            }
            return text;
        }
        for unit in &self.units[..count] {
            // Over every page, a unit says which page it is from.
            match (&self.page, unit.text.split_once('\n')) {
                (None, Some((first, rest))) => {
                    let _ = writeln!(text, "{first} [{}]\n{rest}", unit.page);
                }
                _ => {
                    text.push_str(&unit.text);
                    text.push('\n');
                }
            }
        }
        if count < self.units.len() {
            let _ = writeln!(text, "{} more, use {all_hint}:", self.units.len() - count);
            for unit in &self.units[count..] {
                let _ = writeln!(text, "- {}: {}", unit.page, unit.title);
            }
        } else {
            text.truncate(text.trim_end().len());
            text.push('\n');
        }
        text
    }

    /// The schema-1 record of `--json`: the units the text prints whole (every
    /// one with `all`) under `units`, the titles of the others under `more`.
    pub fn to_json(&self, all: bool) -> Value {
        let count = if all { self.units.len() } else { self.shown };
        json!({
            "schema": 1,
            "format": self.format,
            "page": self.page,
            "words": self.words,
            "total": self.units.len(),
            "shown": count,
            "units": self.units[..count]
                .iter()
                .map(|u| json!({"page": u.page, "title": u.title, "text": u.text}))
                .collect::<Vec<_>>(),
            "more": self.units[count..]
                .iter()
                .map(|u| json!({"page": u.page, "title": u.title}))
                .collect::<Vec<_>>(),
            "message": self.no_match(),
        })
    }
}

/// Run `oxoffice <format> guide`: print the outcome on stdout. A closed pipe
/// ends the output quietly.
pub fn run(format: &str, pages: &[Page<'_>], args: &[String], all: bool, json: bool) {
    let found = look_up(format, pages, args);
    let mut out = io::stdout().lock();
    let text = if json {
        let mut text =
            serde_json::to_string_pretty(&found.to_json(all)).expect("the record serialises");
        text.push('\n');
        text
    } else {
        found.text(all, "--all")
    };
    let _ = out.write_all(text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    const START_PAGE: &str = "# Word with oxoffice\n\nRead this first.\n\n## Rules\n\nNever write over the input.\n\n## Core calls\n\n```bash\n## not a heading\noxoffice docx text F\n```\n";
    const EXAMPLES: &str = "# docx examples\n\nTested code.\n\n## Comments on exact text\n\nAdd a comment.\n\n## Tables\n\nA table holds comments too.\n\n## Replace\n\nCounted.\n";

    fn pages() -> [Page<'static>; 2] {
        [
            Page {
                name: "start",
                text: START_PAGE,
            },
            Page {
                name: "examples",
                text: EXAMPLES,
            },
        ]
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn no_argument_prints_the_start_page_with_the_shared_sections_and_the_pages() {
        let found = look_up("docx", &pages(), &[]);
        let text = found.text(false, "--all");
        assert!(text.starts_with("# Word with oxoffice\n\nRead this first.\n\n## Rules\n"));
        assert!(text.contains("## Reporting a bug or a missing feature"));
        assert!(text.contains("oxoffice limitations docx"), "{text}");
        assert!(!text.contains("{format}"));
        assert!(text.contains("- `examples`: docx examples (3 sections)"));
        assert!(!text.contains("- `start`"));
    }

    #[test]
    fn a_heading_inside_a_code_fence_does_not_start_a_unit() {
        let found = look_up("docx", &pages(), &args(&["start", "core"]));
        assert_eq!(found.units.len(), 1);
        assert!(found.units[0].text.contains("## not a heading"));
    }

    #[test]
    fn a_word_in_the_title_ranks_before_a_word_in_the_text() {
        let found = look_up("docx", &pages(), &args(&["examples", "comment"]));
        let titles: Vec<&str> = found.units.iter().map(|u| u.title.as_str()).collect();
        assert_eq!(titles, ["Comments on exact text", "Tables"]);
    }

    #[test]
    fn words_alone_search_every_page_and_say_where_a_unit_is_from() {
        let found = look_up("docx", &pages(), &args(&["over", "input"]));
        assert_eq!(found.page, None);
        assert_eq!(found.units.len(), 1);
        assert!(found.text(false, "--all").starts_with("## Rules [start]\n"));
    }

    #[test]
    fn every_word_must_match_and_no_match_says_what_to_try() {
        let found = look_up("docx", &pages(), &args(&["comment", "zebra"]));
        assert!(found.units.is_empty());
        let text = found.text(false, "--all");
        assert!(text.starts_with("No section of the docx guide matches \"comment zebra\"."));
        assert_eq!(found.to_json(false)["message"], text.trim_end());
    }

    #[test]
    fn a_long_page_lists_its_titles_and_all_prints_it() {
        let long = format!(
            "# Long\n\n## One\n\n{}\n\n## Two\n\n{}\n",
            "a".repeat(TEXT_BUDGET),
            "b".repeat(10)
        );
        let pages = [
            Page {
                name: "start",
                text: START_PAGE,
            },
            Page {
                name: "long",
                text: &long,
            },
        ];
        let found = look_up("docx", &pages, &args(&["long"]));
        assert_eq!(found.shown, 0);
        let text = found.text(false, "--all");
        assert!(text.contains("- One\n- Two\n"));
        assert!(text.contains("`oxoffice docx guide long WORD...`"));
        assert!(found.text(true, "--all").contains(&"a".repeat(TEXT_BUDGET)));
        // A search always shows its best unit whole, even over the budget.
        let found = look_up("docx", &pages, &args(&["long", "one"]));
        assert_eq!(found.shown, 1);
    }

    #[test]
    fn the_record_holds_the_shown_units_and_the_titles_of_the_others() {
        let long = format!(
            "# Long\n\n## One word\n\n{}\n\n## Two word\n\nb\n",
            "a".repeat(TEXT_BUDGET)
        );
        let pages = [Page {
            name: "long",
            text: &long,
        }];
        let record = look_up("docx", &pages, &args(&["word"])).to_json(false);
        assert_eq!(record["schema"], 1);
        assert_eq!(record["total"], 2);
        assert_eq!(record["shown"], 1);
        assert_eq!(record["units"][0]["title"], "One word");
        assert_eq!(record["more"][0]["title"], "Two word");
        assert_eq!(record["more"][0]["page"], "long");
    }
}
