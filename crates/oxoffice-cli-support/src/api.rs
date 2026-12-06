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
/// The classes a caller starts from: their members rank before a namesake on
/// another class (`Document.text` before `Bookmark.text`).
const MAIN_CLASSES: [&str; 7] = [
    "Document",
    "Presentation",
    "Workbook",
    "Worksheet",
    "Slide",
    "Paragraph",
    "Table",
];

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
    whole: String,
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
            whole: text("f"),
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

    /// The signature with its markers, without the summary.
    fn head(&self) -> String {
        let mut line = self.signature(ARGS_LIMIT);
        if self.settable {
            line.push_str(" [rw]");
        }
        if self.overloads > 0 {
            let _ = write!(line, " (+{} overloads)", self.overloads);
        }
        line
    }

    /// The one-line form: signature, markers, then the summary.
    fn line(&self) -> String {
        let mut line = self.head();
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

    /// The whole docstring: the indexed text, else the summary, else nothing.
    fn doc(&self) -> &str {
        if self.whole.is_empty() {
            &self.summary
        } else {
            &self.whole
        }
    }

    /// The full form: the signature with its markers, then the whole
    /// docstring indented four spaces (the example is inside it).
    fn full_text(&self) -> String {
        let mut text = self.head();
        for line in self.doc().lines() {
            text.push('\n');
            if !line.trim().is_empty() {
                text.push_str("    ");
                text.push_str(line.trim_end());
            }
        }
        text
    }

    fn printed(&self, full: bool) -> String {
        if full {
            self.full_text()
        } else {
            self.rendered()
        }
    }

    fn to_json(&self, full: bool) -> Value {
        let mut record = json!({
            "kind": self.kind,
            "class": if self.class.is_empty() { Value::Null } else { Value::from(self.class.clone()) },
            "name": self.name,
            "qualified_name": self.qualified(),
            "signature": self.signature(usize::MAX),
            "summary": self.summary,
            "settable": self.settable,
            "overloads": self.overloads,
            "doc": self.doc(),
            "full": full,
            "text": self.printed(full),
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
    /// The qualified name typed as it is, when the query is that one word.
    exact: Option<String>,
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

pub(crate) fn has(hay: &str, word: &str) -> bool {
    forms(word).iter().any(|form| hay.contains(form))
}

/// The rank of an entry for the words, `None` when a word matches nowhere.
/// The name counts most, then the class, the summary, the rest of the
/// docstring, and the types of the signature; the whole docstring counts
/// last, so a word that only sits past the indexed text still finds its entry.
fn score(entry: &Entry, words: &[String]) -> Option<(bool, u32)> {
    let name = entry.name.to_lowercase();
    let class = entry.class.to_lowercase();
    let summary = entry.summary.to_lowercase();
    let text = entry.text.to_lowercase();
    let whole = entry.whole.to_lowercase();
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
        } else if has(&whole, word) {
            2
        } else {
            return None;
        };
        all_in_name &= in_name || in_class;
    }
    // Among equal hits, the one that says what it does comes first, and the
    // one on a class the caller starts from before a namesake on a minor one.
    let documented = if summary.is_empty() { 0 } else { 4 };
    let main = if MAIN_CLASSES.contains(&entry.class.as_str()) {
        8
    } else {
        0
    };
    Some((all_in_name, total + documented + main))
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
/// class name lists the class and its members. A name typed exactly, or a
/// single hit, prints its whole docstring (see [`Search::is_full`]).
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
        exact: match raw.as_slice() {
            [word] => Some((*word).to_owned()),
            _ => None,
        },
    }
}

impl Search {
    /// Whether hit `index` prints in full: with `doc`, when it is the only
    /// hit, or when the query is its qualified name as typed.
    fn is_full(&self, index: usize, doc: bool) -> bool {
        doc || self.entries.len() == 1
            || self.exact.as_deref().is_some_and(|word| {
                let qualified = self.entries[index].qualified();
                // A word with a dot cannot be a plain search word: any case.
                word == qualified || (word.contains('.') && word.eq_ignore_ascii_case(&qualified))
            })
    }

    /// The text of the default output, or of every hit with `all`.
    /// `all_hint` names the way to ask for all of them (`--all` on the
    /// command line).
    pub fn text(&self, all: bool, doc: bool, all_hint: &str) -> String {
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
        for (i, entry) in self.entries[..count].iter().enumerate() {
            text.push_str(&entry.printed(self.is_full(i, doc)));
            text.push('\n');
        }
        if count < self.entries.len() {
            let _ = writeln!(text, "{} more, use {all_hint}", self.entries.len() - count);
        }
        text
    }

    /// The schema-1 record of `--json`: every hit, or the default ones.
    pub fn to_json(&self, all: bool, doc: bool) -> Value {
        let count = if all { self.entries.len() } else { self.shown };
        json!({
            "schema": 1,
            "format": self.format,
            "words": self.words,
            "total": self.entries.len(),
            "shown": self.shown,
            "entries": self.entries[..count].iter().enumerate().map(|(i, e)| e.to_json(self.is_full(i, doc))).collect::<Vec<_>>(),
            "suggestions": self.suggestions,
            // The sentence printed when nothing matches, for callers that print it as is.
            "message": if self.entries.is_empty() { Value::from(self.text(true, false, "").trim_end()) } else { Value::Null },
        })
    }
}

/// Run `oxoffice <format> api`: print the search on stdout. A closed pipe
/// ends the output quietly.
pub fn run(index: &str, format: &str, words: &[String], all: bool, doc: bool, json: bool) {
    let found = search(index, format, words);
    let mut out = io::stdout().lock();
    let text = if json {
        let mut text =
            serde_json::to_string_pretty(&found.to_json(all, doc)).expect("the record serialises");
        text.push('\n');
        text
    } else {
        found.text(all, doc, "--all")
    };
    let _ = out.write_all(text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small index: namesakes in a minor class before the main class, one
    /// documented and one not, and an example.
    const INDEX: &str = r#"[
        {"k":"class","c":"","n":"Document","d":"A document.","f":"A document.\n\nIt holds paragraphs.\n\n>>> Document()"},
        {"k":"class","c":"","n":"Bookmark"},
        {"k":"property","c":"Bookmark","n":"tables","r":"int"},
        {"k":"property","c":"Bookmark","n":"bookmarks","r":"int"},
        {"k":"property","c":"Document","n":"tables","r":"int"},
        {"k":"property","c":"HeaderFooter","n":"tables","r":"int","d":"The tables of the header."},
        {"k":"method","c":"Document","n":"save","a":"path: str","r":"None","d":"Save it.","e":"doc.save('a.docx')"},
        {"k":"method","c":"Document","n":"save_as","a":"path: str","d":"Save it under a name."},
        {"k":"method","c":"Document","n":"remove","a":"id: int","d":"Remove a bookmark.","t":"More words.","f":"Remove a bookmark.\n\nMore words.\n\nA zebra at the end.\n\n>>> doc.remove(1)"},
        {"k":"method","c":"Document","n":"rebuild_toc","d":"Table des mati\u00e8res","f":"Table des mati\u00e8res \u2014 \u65e5\u672c\u8a9e\n\nSecond \u00e9l\u00e9ment."},
        {"k":"method","c":"Document","n":"add_bookmark","a":"name: str"}
    ]"#;

    fn first(words: &[&str]) -> String {
        let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
        search(INDEX, "docx", &words).entries[0].qualified()
    }

    #[test]
    fn a_documented_member_ranks_before_an_undocumented_namesake() {
        // Bookmark.tables comes first in the index and has no summary.
        let found = search(INDEX, "docx", &["tables".to_owned()]);
        let order: Vec<String> = found.entries.iter().map(Entry::qualified).collect();
        let documented = order
            .iter()
            .position(|q| q == "HeaderFooter.tables")
            .unwrap();
        let undocumented = order.iter().position(|q| q == "Bookmark.tables").unwrap();
        assert!(documented < undocumented, "{order:?}");
    }

    #[test]
    fn a_member_of_the_main_class_ranks_before_a_namesake_on_a_minor_class() {
        assert_eq!(first(&["tables"]), "Document.tables");
    }

    #[test]
    fn a_plural_matches_its_singular_name_but_the_exact_name_wins() {
        // `add_bookmark` holds no "bookmarks"; the plural of the word reaches `bookmark`.
        let found = search(INDEX, "docx", &["bookmarks".to_owned()]);
        let names: Vec<String> = found.entries.iter().map(Entry::qualified).collect();
        assert!(
            names.contains(&"Document.add_bookmark".to_owned()),
            "{names:?}"
        );
        assert_eq!(names[0], "Bookmark.bookmarks");
    }

    #[test]
    fn an_example_prints_on_its_own_line_and_is_in_the_json() {
        let found = search(INDEX, "docx", &["save".to_owned()]);
        let text = found.text(true, false, "--all");
        assert!(
            text.contains(
                "Document.save(path: str) -> None -- Save it.\n    e.g. doc.save('a.docx')\n"
            ),
            "{text}"
        );
        assert_eq!(
            found.to_json(true, false)["entries"][0]["example"],
            "doc.save('a.docx')"
        );
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn an_exact_qualified_name_prints_its_whole_docstring_and_the_other_hits_as_lines() {
        // `save_as` is a second hit: only the exact name prints in full.
        let found = search(INDEX, "docx", &words(&["Document.save"]));
        assert!(found.entries.len() > 1);
        let text = found.text(true, false, "--all");
        assert!(
            text.starts_with("Document.save(path: str) -> None\n    Save it.\n"),
            "{text}"
        );
        assert!(
            text.contains("Document.save_as(path: str) -- Save it under a name.\n"),
            "{text}"
        );
    }

    #[test]
    fn a_qualified_name_typed_in_another_case_is_an_exact_name() {
        let found = search(INDEX, "docx", &words(&["document.SAVE"]));
        assert!(found.entries.len() > 1);
        let text = found.text(true, false, "--all");
        assert!(
            text.starts_with("Document.save(path: str) -> None\n    Save it.\n"),
            "{text}"
        );
    }

    #[test]
    fn a_word_only_past_the_indexed_text_finds_its_entry_after_the_others() {
        let found = search(INDEX, "docx", &words(&["zebra"]));
        let order: Vec<String> = found.entries.iter().map(Entry::qualified).collect();
        assert_eq!(order, ["Document.remove"]);
        // A word the indexed text holds still ranks above a whole-docstring match.
        let found = search(INDEX, "docx", &words(&["words"]));
        assert_eq!(found.entries[0].qualified(), "Document.remove");
    }

    #[test]
    fn a_name_with_no_docstring_prints_its_signature_alone() {
        let found = search(INDEX, "docx", &words(&["Document.add_bookmark"]));
        assert_eq!(
            found.text(true, false, "--all"),
            "Document.add_bookmark(name: str)\n"
        );
    }

    #[test]
    fn a_multi_byte_docstring_prints_whole_in_the_full_form() {
        let found = search(INDEX, "docx", &words(&["Document.rebuild_toc"]));
        let text = found.text(true, false, "--all");
        assert!(
            text.contains("    Table des mati\u{e8}res \u{2014} \u{65e5}\u{672c}\u{8a9e}\n"),
            "{text}"
        );
        assert!(
            text.contains("\n\n    Second \u{e9}l\u{e9}ment.\n"),
            "{text}"
        );
    }

    #[test]
    fn doc_prints_every_hit_past_the_budget() {
        let long = "x".repeat(900);
        let items: Vec<String> = (0..6)
            .map(|i| format!(r#"{{"k":"method","c":"Document","n":"item{i}","d":"Item {i}.","f":"Item {i}.\n\n{long}"}}"#))
            .collect();
        let index = format!("[{}]", items.join(","));
        let found = search(&index, "docx", &words(&["item"]));
        let full = found.text(true, true, "--all");
        assert_eq!(found.entries.len(), 6);
        assert_eq!(full.matches(&long).count(), 6);
        assert!(found.text(false, true, "--all").matches(&long).count() == found.shown);
    }

    #[test]
    fn a_single_hit_prints_in_full_and_a_summary_stands_for_a_missing_docstring() {
        let found = search(INDEX, "docx", &words(&["save_as"]));
        assert_eq!(found.entries.len(), 1);
        assert_eq!(
            found.text(false, false, "--all"),
            "Document.save_as(path: str)\n    Save it under a name.\n"
        );
    }

    #[test]
    fn doc_prints_every_hit_shown_in_full_and_shows_as_many_as_without_it() {
        let found = search(INDEX, "docx", &words(&["bookmark"]));
        assert!(found.entries.len() > 1);
        let plain = found.text(false, false, "--all");
        let full = found.text(false, true, "--all");
        assert!(full.contains("\n    More words.\n"), "{full}");
        assert!(!plain.contains("\n    More words.\n"), "{plain}");
        let shown = |t: &str| {
            t.lines()
                .filter(|l| !l.starts_with(' ') && !l.is_empty() && !l.contains(" more, use "))
                .count()
        };
        assert_eq!(shown(&plain), found.shown.min(found.entries.len()));
        assert_eq!(shown(&full), shown(&plain));
        assert!(!full.contains("  \n"), "no trailing spaces");
    }

    #[test]
    fn a_class_name_typed_as_is_prints_the_class_docstring_in_full_then_its_members_as_lines() {
        let found = search(INDEX, "docx", &words(&["Document"]));
        let text = found.text(true, false, "--all");
        assert!(
            text.starts_with(
                "class Document\n    A document.\n\n    It holds paragraphs.\n\n    >>> Document()\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("Document.save(path: str) -> None -- Save it.\n"),
            "{text}"
        );
    }

    #[test]
    fn json_carries_the_whole_docstring_and_whether_it_printed_in_full() {
        let found = search(INDEX, "docx", &words(&["Document"]));
        let record = found.to_json(true, false);
        let entries = record["entries"].as_array().unwrap();
        assert_eq!(entries[0]["full"], true);
        assert_eq!(
            entries[0]["doc"],
            "A document.\n\nIt holds paragraphs.\n\n>>> Document()"
        );
        assert_eq!(entries[1]["full"], false);
        assert_eq!(entries[1]["doc"], entries[1]["summary"]);
        assert_eq!(entries[1]["text"], found.entries[1].rendered());
        let bare = entries
            .iter()
            .find(|e| e["name"] == "add_bookmark")
            .unwrap();
        assert_eq!(bare["doc"], "");
    }
}
