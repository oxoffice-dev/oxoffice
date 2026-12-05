//! Search of the Python API for `oxoffice <format> api` and
//! `oxoffice.<format>.api()`.
//!
//! The index is a JSON array built from the Python stubs by
//! `scripts/gen_api_index.py` and embedded in each family's CLI crate; see
//! that script for its fields. Both entry points call [`search`], so the
//! command line and Python give the same hits in the same order.

use std::fmt::Write as _;
use std::io::{self, Write};

use serde_json::{Value, json};

/// Characters of text the default output stops at (one entry past it is
/// never started, and at least three are always shown).
pub const TEXT_BUDGET: usize = 2000;
const MIN_SHOWN: usize = 3;
const ARGS_LIMIT: usize = 100;

/// One public name of the API, read from the index.
#[derive(Debug, Clone)]
pub struct Entry {
    kind: String,
    class: String,
    name: String,
    args: Option<String>,
    ret: String,
    settable: bool,
    overloads: u64,
    summary: String,
    example: String,
    text: String,
}

impl Entry {
    fn from_value(value: &Value) -> Entry {
        let text = |key: &str| value[key].as_str().unwrap_or("").to_owned();
        Entry {
            kind: text("k"),
            class: text("c"),
            name: text("n"),
            args: value["a"].as_str().map(str::to_owned),
            ret: text("r"),
            settable: value["w"].as_bool().unwrap_or(false),
            overloads: value["o"].as_u64().unwrap_or(0),
            summary: text("d"),
            example: text("e"),
            text: text("t"),
        }
    }

    fn qualified(&self) -> String {
        if self.class.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.class, self.name)
        }
    }

    /// The name with its signature, complete.
    fn signature(&self, limit: usize) -> String {
        let args = |args: &str| {
            if limit == usize::MAX || args.len() <= limit {
                args.to_owned()
            } else {
                let cut = args[..limit]
                    .rfind(", ")
                    .or_else(|| args[..limit].rfind(' '))
                    .unwrap_or(limit);
                // Never cut inside a multi-byte character.
                let mut cut = cut;
                while !args.is_char_boundary(cut) {
                    cut -= 1;
                }
                format!("{}, ...", &args[..cut])
            }
        };
        let name = self.qualified();
        match self.kind.as_str() {
            "class" => match &self.args {
                Some(a) => format!("class {name}({})", args(a)),
                None => format!("class {name}"),
            },
            "property" | "attribute" => {
                if self.ret.is_empty() {
                    name
                } else {
                    format!("{name}: {}", self.ret)
                }
            }
            kind => {
                let prefix = if kind == "static" { "static " } else { "" };
                let a = self.args.as_deref().unwrap_or("");
                let ret = if self.ret.is_empty() {
                    String::new()
                } else {
                    format!(" -> {}", self.ret)
                };
                format!("{prefix}{name}({}){ret}", args(a))
            }
        }
    }

    /// The one-line form: signature, markers, then the summary.
    fn line(&self) -> String {
        let mut line = self.signature(ARGS_LIMIT);
        if self.settable {
            line.push_str(" [rw]");
        }
        if self.overloads > 0 {
            let _ = write!(line, " (+{} overloads)", self.overloads);
        }
        if !self.summary.is_empty() {
            let _ = write!(line, " -- {}", self.summary);
        }
        line
    }

    /// The printed form: the line, then the example when there is one.
    fn rendered(&self) -> String {
        let mut text = self.line();
        if !self.example.is_empty() {
            let _ = write!(text, "\n    e.g. {}", self.example);
        }
        text
    }

    fn to_json(&self) -> Value {
        let mut record = json!({
            "kind": self.kind,
            "class": if self.class.is_empty() { Value::Null } else { Value::from(self.class.clone()) },
            "name": self.name,
            "qualified_name": self.qualified(),
            "signature": self.signature(usize::MAX),
            "summary": self.summary,
            "settable": self.settable,
            "overloads": self.overloads,
            "text": self.rendered(),
        });
        if !self.example.is_empty() {
            record["example"] = Value::from(self.example.clone());
        }
        record
    }
}

/// The outcome of a search: the hits in rank order, how many of them the
/// default output prints, and names to try when there is no hit.
#[derive(Debug)]
pub struct Search {
    pub format: String,
    pub words: Vec<String>,
    pub entries: Vec<Entry>,
    pub shown: usize,
    pub suggestions: Vec<String>,
}

fn words_of(args: &[String]) -> Vec<String> {
    args.iter()
        .flat_map(|a| a.split_whitespace())
        .map(str::to_lowercase)
        .collect()
}

/// `word`, and `word` without a plural s, as the forms a haystack may hold.
fn forms(word: &str) -> [&str; 2] {
    let singular = match word.strip_suffix('s') {
        Some(rest) if rest.len() >= 3 => rest,
        _ => word,
    };
    [word, singular]
}

fn has(hay: &str, word: &str) -> bool {
    forms(word).iter().any(|form| hay.contains(form))
}

/// The rank of an entry for the words, `None` when a word matches nowhere.
/// The name counts most, then the class, the summary, the rest of the
/// docstring, and the types of the signature.
fn score(entry: &Entry, words: &[String]) -> Option<(bool, u32)> {
    let name = entry.name.to_lowercase();
    let class = entry.class.to_lowercase();
    let summary = entry.summary.to_lowercase();
    let text = entry.text.to_lowercase();
    let types = format!("{} {}", entry.args.as_deref().unwrap_or(""), entry.ret).to_lowercase();
    let mut total = 0;
    let mut all_in_name = true;
    for word in words {
        let in_name = has(&name, word);
        let in_class = has(&class, word)
            || (word.contains('.') && has(&entry.qualified().to_lowercase(), word));
        total += if *word == name || *word == entry.qualified().to_lowercase() {
            100
        } else if forms(word)[1] == name {
            90
        } else if in_name {
            60 + u32::from(name.starts_with(word.as_str())) * 10
        } else if in_class {
            40
        } else if has(&summary, word) {
            20
        } else if has(&text, word) {
            10
        } else if has(&types, word) {
            5
        } else {
            return None;
        };
        all_in_name &= in_name || in_class;
    }
    // Among equal hits, the one that says what it does comes first.
    Some((all_in_name, total + if summary.is_empty() { 0 } else { 4 }))
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != *cb))
                .min(up + 1)
                .min(row[j] + 1);
            diagonal = up;
        }
    }
    row[b.len()]
}

fn suggest(entries: &[Entry], words: &[String]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut scored: Vec<(usize, String)> = Vec::new();
    for entry in entries {
        let name = entry.name.as_str();
        if !seen.insert(name.to_owned()) {
            continue;
        }
        let lower = name.to_lowercase();
        let best = words
            .iter()
            .map(|w| {
                let limit = (w.len() / 3).max(2);
                let d = distance(w, &lower);
                // A name that starts with the word or holds it is close too.
                if lower.starts_with(w.as_str()) || (w.len() >= 4 && lower.contains(w.as_str())) {
                    0
                } else if d <= limit {
                    d
                } else {
                    usize::MAX
                }
            })
            .min()
            .unwrap_or(usize::MAX);
        if best != usize::MAX {
            scored.push((best, name.to_owned()));
        }
    }
    scored.sort();
    scored.into_iter().map(|(_, name)| name).take(5).collect()
}

/// Search `index` (the JSON array of one format) for the words: every word
/// must match, in the name first, then the docstring. A single word that is a
/// class name lists the class and its members.
pub fn search(index: &str, format: &str, args: &[String]) -> Search {
    let value: Value = serde_json::from_str(index).expect("the API index is a JSON array");
    let entries: Vec<Entry> = value
        .as_array()
        .expect("the API index is a JSON array")
        .iter()
        .map(Entry::from_value)
        .collect();
    let words = words_of(args);
    let mut hits: Vec<Entry> = Vec::new();
    // A class name written as it is (`Paragraph`) lists the class; the same
    // word in lower case (`comment`) is a search, as any other word.
    let raw: Vec<&str> = args.iter().flat_map(|a| a.split_whitespace()).collect();
    let class = match raw.as_slice() {
        [word] => entries
            .iter()
            .find(|e| e.kind == "class" && e.name == *word),
        _ => None,
    };
    if let Some(class) = class {
        hits = entries
            .iter()
            .filter(|e| (e.kind == "class" && e.name == class.name) || e.class == class.name)
            .cloned()
            .collect();
    }
    if hits.is_empty() {
        let mut ranked: Vec<(bool, u32, usize)> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| score(e, &words).map(|(name, total)| (name, total, i)))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        hits = ranked
            .into_iter()
            .map(|(_, _, i)| entries[i].clone())
            .collect();
    }
    let mut shown = 0;
    let mut chars = 0;
    for hit in &hits {
        let size = hit.rendered().len() + 1;
        if shown >= MIN_SHOWN && chars + size > TEXT_BUDGET {
            break;
        }
        shown += 1;
        chars += size;
    }
    let suggestions = if hits.is_empty() {
        suggest(&entries, &words)
    } else {
        Vec::new()
    };
    Search {
        format: format.to_owned(),
        words,
        entries: hits,
        shown,
        suggestions,
    }
}

impl Search {
    /// The text of the default output, or of every hit with `all`.
    /// `all_hint` names the way to ask for all of them (`--all` on the
    /// command line).
    pub fn text(&self, all: bool, all_hint: &str) -> String {
        let query = self.words.join(" ");
        if self.entries.is_empty() {
            let mut text = format!("No {} API name matches \"{query}\".", self.format);
            if self.suggestions.is_empty() {
                text.push_str(" Try fewer or shorter words, or a class name.");
            } else {
                let _ = write!(text, " Closest names: {}.", self.suggestions.join(", "));
            }
            text.push('\n');
            return text;
        }
        let count = if all { self.entries.len() } else { self.shown };
        let mut text = String::new();
        for entry in &self.entries[..count] {
            text.push_str(&entry.rendered());
            text.push('\n');
        }
        if count < self.entries.len() {
            let _ = writeln!(text, "{} more, use {all_hint}", self.entries.len() - count);
        }
        text
    }

    /// The schema-1 record of `--json`: every hit, or the default ones.
    pub fn to_json(&self, all: bool) -> Value {
        let count = if all { self.entries.len() } else { self.shown };
        json!({
            "schema": 1,
            "format": self.format,
            "words": self.words,
            "total": self.entries.len(),
            "shown": self.shown,
            "entries": self.entries[..count].iter().map(Entry::to_json).collect::<Vec<_>>(),
            "suggestions": self.suggestions,
            // The sentence printed when nothing matches, for callers that print it as is.
            "message": if self.entries.is_empty() { Value::from(self.text(true, "").trim_end()) } else { Value::Null },
        })
    }
}

/// Run `oxoffice <format> api`: print the search on stdout. A closed pipe
/// ends the output quietly.
pub fn run(index: &str, format: &str, words: &[String], all: bool, json: bool) {
    let found = search(index, format, words);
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
