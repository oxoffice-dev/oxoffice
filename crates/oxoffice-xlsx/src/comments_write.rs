//! Notes and threaded comments written (piece 6 of #724): `add_note`,
//! `add_thread`, `reply`, `edit_comment`, `resolve`, `remove_comment` and
//! `remove_reply` of a sheet.
//!
//! A note is an entry of the sheet's `comments` part and a shape of its
//! legacy drawing; a thread is entries of `threadedComments`, a person of
//! `persons`, and the copy of the thread among the notes (its author
//! `tc={thread id}`) that Excel writes for older versions. Excel ties a thread
//! to its copy by that author alone; the copy's text is in the form Google
//! Sheets reads a thread from (`comments_google`), which shows Excel's own
//! notice as it is. A thread that Google saved as a note becomes a thread
//! again when it is answered, edited or resolved. An operation loads
//! the parts it may change, changes them in memory and writes the ones that
//! differ, so a refusal writes nothing and an edit touches only the entries
//! it changes (the shape of a note whose text changes is not even read).
//! The legacy drawing is edited by ranges of its text, as the rows and
//! columns of piece 5 do: shapes of other kinds stay.
//!
//! What Excel writes that no file of the corpus shows is as the spec
//! proposes it until Q37 and Q38 answer: a note's text has no author prefix,
//! a person stays when its comments go.

use std::collections::{HashMap, HashSet};

use oxoffice_opc::OpcPackage;
use oxoffice_xlsx_oxml::namespaces::{rel_types, strict};
use oxoffice_xlsx_oxml::reference::MAX_COLUMNS;
use oxoffice_xlsx_oxml::shared_strings::CT_Rst;
use oxoffice_xlsx_oxml::vml;
use oxoffice_xlsx_oxml::worksheet::{SheetIndex, replace_children, splice_ranges};
use oxoffice_xlsx_oxml::{CellRef, Element, Node, qualified, xstring};
use sha1::{Digest, Sha1};

use crate::comments_google::{self, Entry};
use crate::read::related_parts;
use crate::{DateTime, Error, Result, SheetKind, Workbook, Worksheet, WorksheetMut};

const COMMENTS_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const THREADED_TYPE: &str = "application/vnd.ms-excel.threadedcomments+xml";
const PERSON_TYPE: &str = "application/vnd.ms-excel.person+xml";
const VML_TYPE: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
pub(crate) const VML_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
const THREADED_NAMESPACE: &str =
    "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";
const REVISION_NAMESPACE: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";
const MARKUP_NAMESPACE: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
/// What the namespace of the GUIDs derived for threads and people is.
const GUID_NAMESPACE: [u8; 16] = [
    0x6f, 0x78, 0x6f, 0x66, 0x66, 0x69, 0x63, 0x65, 0x2d, 0x63, 0x6f, 0x6d, 0x6d, 0x65, 0x6e, 0x74,
];
/// The most characters Excel keeps in a comment.
const MAX_TEXT: usize = 32_767;
/// What the author of a thread's copy among the notes starts with; the id of
/// the thread follows.
const COPY_AUTHOR: &str = "tc=";
/// The person of a comment whose author the file does not say, as Excel
/// writes it: no person has this id. An entry without a `personId` makes
/// Excel drop every thread of the sheet.
const NOBODY: &str = "{00000000-0000-0000-0000-000000000000}";

/// An XML part of the comments, as read or as made.
struct Xml {
    part: String,
    /// What comes before the root: the XML declaration.
    head: Vec<u8>,
    root: Element,
    /// The root as read; `None` for a part made now.
    before: Option<Element>,
}

impl Xml {
    fn read(package: &OpcPackage, part: &str) -> Result<Xml> {
        let bytes = package.get_part(part).ok_or_else(|| Error::MissingPart {
            part: part.to_owned(),
        })?;
        let root = Element::parse(bytes).map_err(|error| Error::MalformedPart {
            part: part.to_owned(),
            message: error.to_string(),
        })?;
        let mut head = 0;
        while bytes.get(head).is_some_and(u8::is_ascii_whitespace) {
            head += 1;
        }
        while bytes[head..].starts_with(b"<?") {
            let Some(end) = bytes[head..].windows(2).position(|pair| pair == b"?>") else {
                break;
            };
            head += end + 2;
            while bytes.get(head).is_some_and(u8::is_ascii_whitespace) {
                head += 1;
            }
        }
        Ok(Xml {
            part: part.to_owned(),
            head: bytes[..head].to_vec(),
            before: Some(root.clone()),
            root,
        })
    }

    fn made(part: String, root: Element) -> Xml {
        Xml {
            part,
            head: DECLARATION.as_bytes().to_vec(),
            root,
            before: None,
        }
    }

    fn changed(&self) -> bool {
        self.before.as_ref() != Some(&self.root)
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = self.head.clone();
        self.root.write(&mut bytes);
        bytes
    }
}

/// The legacy drawing of the sheet, as text.
struct Drawing {
    part: String,
    bytes: Vec<u8>,
    /// The bytes as read; `None` for a drawing made now.
    before: Option<Vec<u8>>,
    /// A note's shape went: the drawing goes when no shape is left.
    shrunk: bool,
}

/// What an operation may change.
struct Parts {
    comments: Option<Xml>,
    threads: Option<Xml>,
    persons: Option<Xml>,
    drawing: Option<Drawing>,
}

/// Refuses a note box size [`WorksheetMut::set_note_size`] would refuse:
/// a width or a height, in points, not above 0 or above 4000. A caller
/// that writes a note and then sizes it checks first, so that a refused
/// size leaves nothing written.
pub fn check_note_size(width: f64, height: f64) -> Result<()> {
    for (name, value) in [("width", width), ("height", height)] {
        if !(value > 0.0 && value <= 4000.0) {
            return Err(Error::InvalidArgument(format!(
                "a note's {name} is from above 0 to 4000 points, not {value}"
            )));
        }
    }
    Ok(())
}

/// The pixel sizes of the columns and rows of a sheet, at 96 dpi, that a
/// note's box is measured on.
struct NoteGrid {
    /// The pixels of each column of the grid, as the first `col` run that
    /// names it says (the readers of column widths take the first too).
    columns: Vec<i64>,
    rows: Vec<crate::RowDimension>,
    default_row: i64,
    zero_height: bool,
}

impl NoteGrid {
    fn of(sheet: &WorksheetMut<'_>) -> Result<Self> {
        let read = sheet.read();
        let format = read.sheet_format()?;
        let digit = sheet.workbook.digit_pixels();
        let default_column = character_pixels(format.default_column_width, digit);
        let mut columns = vec![default_column; MAX_COLUMNS as usize];
        // The runs in file order, each column taken by the first run that
        // names it, as the readers of column widths do. `next[c]` leads to the
        // first column from `c` no run has taken yet (path halving), so each
        // column is written once however many runs a file repeats.
        let size = MAX_COLUMNS as usize;
        let mut next: Vec<usize> = (0..=size).collect();
        let find = |next: &mut Vec<usize>, mut at: usize| {
            while next[at] != at {
                next[at] = next[next[at]];
                at = next[at];
            }
            at
        };
        for run in read.column_dimensions()? {
            let pixels = if run.hidden {
                0
            } else {
                run.stored_width
                    .map_or(default_column, |stored| (stored * digit).round() as i64)
            };
            let last = (run.last as usize).min(size - 1);
            let mut column = find(&mut next, run.first as usize);
            while column <= last {
                columns[column] = pixels;
                next[column] = column + 1;
                column = find(&mut next, column + 1);
            }
        }
        // Sorted (one run per row), so that a box crossing many rows (a sheet
        // whose unwritten rows are hidden) looks each one up by a binary search.
        let mut rows = read.row_dimensions()?;
        rows.sort_by_key(|run| run.row);
        Ok(NoteGrid {
            columns,
            default_row: point_pixels(format.default_row_height),
            rows,
            zero_height: format.zero_height,
        })
    }

    fn column_pixels(&self, column: i64) -> i64 {
        usize::try_from(column)
            .ok()
            .and_then(|column| self.columns.get(column))
            .copied()
            .unwrap_or(0)
    }

    fn row_pixels(&self, row: i64) -> i64 {
        let Ok(row) = u32::try_from(row) else {
            return 0;
        };
        let at = self.rows.partition_point(|run| run.row <= row);
        match at
            .checked_sub(1)
            .map(|at| &self.rows[at])
            .filter(|run| row <= run.last)
        {
            Some(run) if run.hidden => 0,
            Some(run) => run.height.map_or(self.default_row, point_pixels),
            None if self.zero_height => 0,
            None => self.default_row,
        }
    }
}

/// The pixels of a column `characters` wide, with Excel's five of padding.
fn character_pixels(characters: f64, digit: f64) -> i64 {
    if characters < 1.0 {
        (characters * (digit + 5.0)).round() as i64
    } else {
        (characters * digit).round() as i64 + 5
    }
}

/// The pixels of `points` at 96 dpi.
fn point_pixels(points: f64) -> i64 {
    (points * 4.0 / 3.0).round() as i64
}

struct Operation<'a> {
    workbook: &'a Workbook,
    sheet_part: String,
    parts: Parts,
    /// The author numbers notes have and the list does not, found at the first
    /// author added.
    missing_authors: Option<HashSet<usize>>,
}

fn same_cell(entry: &Element, cell: CellRef) -> bool {
    entry
        .tag
        .get("ref")
        .and_then(|reference| CellRef::parse(&reference))
        == Some(cell)
}

/// An id as the indexes hold it: the case of a GUID says nothing.
fn id_key(id: &str) -> String {
    id.to_ascii_uppercase()
}

/// Where the comments of a sheet's threads are, read once for all of them.
struct ThreadIndex {
    /// The replies of each thread, by date, as positions among the children of
    /// the threads' root.
    replies: HashMap<String, Vec<usize>>,
    /// The copy of each thread, as a position in `commentList`.
    copies: HashMap<String, usize>,
    /// The name of each person that has one.
    names: HashMap<String, String>,
}

fn element(name: &str, attributes: &[(&str, &str)], children: Vec<Node>) -> Element {
    let mut element = Element::new(name);
    for (key, value) in attributes {
        element.tag.set(key, Some(value));
    }
    element.children = children;
    element
}

fn text_element(name: &str, text: &str) -> Element {
    let stored = xstring::encode(text).into_owned();
    let mut element = element(name, &[], vec![Node::Text(stored)]);
    if text != text.trim() {
        element.tag.set("xml:space", Some("preserve"));
    }
    element
}

fn prefix_of(root: &Element) -> String {
    oxoffice_xlsx_oxml::prefix_of_name(&root.tag.name()).to_owned()
}

fn child_mut<'a>(root: &'a mut Element, local: &str) -> Option<&'a mut Element> {
    root.children.iter_mut().find_map(|node| match node {
        Node::Element(child) if child.tag.is(local) => Some(child),
        _ => None,
    })
}

/// The id of a thread or a person: a GUID derived from what names it, so
/// that the same call writes the same bytes.
fn guid(name: &str) -> String {
    let mut data = GUID_NAMESPACE.to_vec();
    data.extend_from_slice(name.as_bytes());
    let digest = Sha1::digest(&data);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: Vec<String> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!(
        "{{{}-{}-{}-{}-{}}}",
        hex[..4].concat(),
        hex[4..6].concat(),
        hex[6..8].concat(),
        hex[8..10].concat(),
        hex[10..].concat()
    )
}

/// The days of a month.
pub(crate) fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `dT` as Excel writes it: `2026-11-23T09:10:00.00`.
fn date_text(at: DateTime) -> Result<String> {
    let valid = (1..=9999).contains(&at.year)
        && (1..=12).contains(&at.month)
        && (1..=days_in(at.year, at.month)).contains(&at.day)
        && at.hour < 24
        && at.minute < 60
        && at.second < 60
        && at.millisecond < 1000;
    if !valid {
        return Err(Error::Refused(format!(
            "{at:?} is not a date and time a comment can carry"
        )));
    }
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:02}",
        at.year,
        at.month,
        at.day,
        at.hour,
        at.minute,
        at.second,
        at.millisecond / 10
    ))
}

/// A [`guid`] that is not in `taken`, which it joins.
fn free_guid(name: &str, taken: &mut HashSet<String>) -> String {
    let mut name = name.to_owned();
    loop {
        let id = guid(&name);
        if taken.insert(id_key(&id)) {
            return id;
        }
        name.push('\0');
    }
}

fn check_text(text: &str) -> Result<()> {
    if text.is_empty() {
        return Err(Error::Refused("the text of a comment is empty".to_owned()));
    }
    if text.chars().count() > MAX_TEXT {
        return Err(Error::Refused(format!(
            "the text of a comment is at most {MAX_TEXT} characters"
        )));
    }
    Ok(())
}

/// The path of the part `to` as a relationship of `from` names it.
fn relative_target(from: &str, to: &str) -> String {
    let from: Vec<&str> = from.trim_start_matches('/').split('/').collect();
    let to: Vec<&str> = to.trim_start_matches('/').split('/').collect();
    let directory = &from[..from.len() - 1];
    let common = directory
        .iter()
        .zip(&to[..to.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let mut path = vec![".."; directory.len() - common];
    path.extend(&to[common..]);
    path.join("/")
}

fn add_relationship(package: &mut OpcPackage, owner: &str, rel_type: &str, part: &str) -> String {
    let target = relative_target(owner, part);
    let relationships = package.get_or_create_part_rels(owner);
    // A relationships part made now starts its ids at `rId0`.
    if relationships.items.is_empty() {
        relationships.add_with_id("rId1", rel_type, &target);
        "rId1".to_owned()
    } else {
        relationships.add(rel_type, &target)
    }
}

/// Removes `part`, the relationship of `owner` to it, and the parts nothing
/// else relates to (what Google Sheets hangs on the comments).
fn remove_part(package: &mut OpcPackage, owner: &str, part: &str) {
    let targets = |owner: &str, relationships: &oxoffice_opc::Relationships| -> Vec<String> {
        (relationships.items.iter())
            .filter(|relationship| !crate::open::is_external(relationship))
            .map(|relationship| OpcPackage::resolve_rel_target(owner, &relationship.target))
            .collect()
    };
    let own = package
        .get_part_rels(part)
        .map(|relationships| targets(part, relationships))
        .unwrap_or_default();
    package.remove_relationships_where(owner, |relationship| {
        OpcPackage::resolve_rel_target(owner, &relationship.target).eq_ignore_ascii_case(part)
    });
    package.remove_part(part);
    package.remove_part_rels(part);
    package.remove_content_type_override(part);
    for target in own {
        let related = (package.part_rels.iter())
            .flat_map(|(owner, relationships)| targets(owner, relationships))
            .any(|other| other.eq_ignore_ascii_case(&target));
        if !related {
            package.remove_part(&target);
            package.remove_part_rels(&target);
            package.remove_content_type_override(&target);
        }
    }
}

/// Declares the revision namespace Excel's `xr:uid` is in, and the markup
/// compatibility attribute that lets older readers ignore it; its prefix.
fn revision_prefix(root: &mut Element) -> String {
    let declared = root.tag.namespace_declarations();
    if let Some((prefix, _)) = declared.iter().find(|(_, uri)| uri == REVISION_NAMESPACE) {
        return prefix.clone();
    }
    let mc = declared
        .iter()
        .find(|(_, uri)| uri == MARKUP_NAMESPACE)
        .map_or_else(
            || {
                root.tag.set("xmlns:mc", Some(MARKUP_NAMESPACE));
                "mc".to_owned()
            },
            |(prefix, _)| prefix.clone(),
        );
    root.tag.set("xmlns:xr", Some(REVISION_NAMESPACE));
    let key = format!("{mc}:Ignorable");
    let ignorable = root.tag.get(&key).unwrap_or_default();
    if !ignorable.split_whitespace().any(|name| name == "xr") {
        let joined = format!("{ignorable} xr");
        root.tag.set(&key, Some(joined.trim()));
    }
    "xr".to_owned()
}

impl Operation<'_> {
    // The parts ----------------------------------------------------------

    fn directory(&self) -> &str {
        self.workbook.part_directory()
    }

    fn free_part(&self, folder: &str, stem: &str, extension: &str) -> String {
        let directory = self.directory();
        (1..)
            .map(|number| format!("{directory}/{folder}{stem}{number}.{extension}"))
            .find(|part| !self.workbook.package.contains_part(part))
            .expect("a free part name")
    }

    fn comments_mut(&mut self) -> &mut Xml {
        if self.parts.comments.is_none() {
            let namespace = self.workbook.main_namespace();
            let mut root = Element::new("comments");
            root.tag.set("xmlns", Some(namespace));
            revision_prefix(&mut root);
            root.children = vec![
                Node::Element(Element::new("authors")),
                Node::Element(Element::new("commentList")),
            ];
            let part = self.free_part("", "comments", "xml");
            self.parts.comments = Some(Xml::made(part, root));
        }
        self.parts.comments.as_mut().expect("comments just made")
    }

    fn threads_mut(&mut self) -> &mut Xml {
        if self.parts.threads.is_none() {
            let mut root = Element::new("ThreadedComments");
            root.tag.set("xmlns", Some(THREADED_NAMESPACE));
            root.tag
                .set("xmlns:x", Some(self.workbook.main_namespace()));
            let part = self.free_part("threadedComments/", "threadedComment", "xml");
            self.parts.threads = Some(Xml::made(part, root));
        }
        self.parts.threads.as_mut().expect("threads just made")
    }

    fn persons_mut(&mut self) -> &mut Xml {
        if self.parts.persons.is_none() {
            let mut root = Element::new("personList");
            root.tag.set("xmlns", Some(THREADED_NAMESPACE));
            root.tag
                .set("xmlns:x", Some(self.workbook.main_namespace()));
            let part = format!("{}/persons/person.xml", self.directory());
            self.parts.persons = Some(Xml::made(part, root));
        }
        self.parts.persons.as_mut().expect("persons just made")
    }

    // What a cell holds ----------------------------------------------------

    /// The thread on `cell`: the position of its first comment among the
    /// children of the root, and its id.
    fn thread_at(&self, cell: CellRef) -> Option<(usize, String)> {
        let threads = &self.parts.threads.as_ref()?.root;
        threads.children.iter().enumerate().find_map(|(at, node)| {
            let Node::Element(entry) = node else {
                return None;
            };
            (entry.tag.is("threadedComment")
                && entry.tag.get("parentId").is_none()
                && same_cell(entry, cell))
            .then(|| (at, entry.tag.get("id").unwrap_or_default()))
        })
    }

    /// The replies of the thread `id`, by date, as positions among the
    /// children of the root (the order a read lists them in).
    fn replies_of(&self, id: &str) -> Vec<usize> {
        self.replies().remove(&id_key(id)).unwrap_or_default()
    }

    /// The replies of every thread, as [`replies_of`](Self::replies_of).
    fn replies(&self) -> HashMap<String, Vec<usize>> {
        let mut dated: HashMap<String, Vec<(Option<String>, usize)>> = HashMap::new();
        let nodes = self.parts.threads.iter().flat_map(|it| &it.root.children);
        for (at, node) in nodes.enumerate() {
            if let Node::Element(entry) = node
                && entry.tag.is("threadedComment")
                && let Some(parent) = entry.tag.get("parentId")
            {
                let replies = dated.entry(id_key(&parent)).or_default();
                replies.push((entry.tag.get("dT"), at));
            }
        }
        dated
            .into_iter()
            .map(|(id, mut replies)| {
                replies.sort_by(|a, b| a.0.cmp(&b.0));
                (id, replies.into_iter().map(|(_, at)| at).collect())
            })
            .collect()
    }

    /// The position of the note on `cell` among the children of `commentList`.
    fn note_at(&self, cell: CellRef) -> Option<usize> {
        let list = self.parts.comments.as_ref()?.root.child("commentList")?;
        list.children.iter().position(|node| {
            matches!(node, Node::Element(entry) if entry.tag.is("comment") && same_cell(entry, cell))
        })
    }

    fn require_thread(&self, cell: CellRef) -> Result<(usize, String)> {
        self.thread_at(cell).ok_or_else(|| {
            if self.note_at(cell).is_some() {
                Error::Refused(format!("{cell} holds a note, which has no replies"))
            } else {
                Error::Refused(format!("{cell} holds no comment thread"))
            }
        })
    }

    fn require_comment(&self, cell: CellRef) -> Result<()> {
        if self.thread_at(cell).is_some() || self.note_at(cell).is_some() {
            Ok(())
        } else {
            Err(Error::Refused(format!("{cell} holds no comment")))
        }
    }

    // Notes ----------------------------------------------------------------

    fn author_index(&mut self, name: &str) -> usize {
        let missing = self.missing_authors.take();
        let comments = self.comments_mut();
        let prefix = prefix_of(&comments.root);
        // The schema asks for the element; a file without it gets it.
        if child_mut(&mut comments.root, "authors").is_none() {
            let authors = Element::new(&qualified(&prefix, "authors"));
            comments.root.children.insert(0, Node::Element(authors));
        }
        let known = (comments.root.child("authors").into_iter())
            .flat_map(|authors| authors.elements_named("author"))
            .position(|author| xstring::decode(&author.text()) == name);
        if let Some(known) = known {
            self.missing_authors = missing;
            return known;
        }
        let used = || {
            (comments.root.child("commentList").into_iter())
                .flat_map(|list| list.elements_named("comment"))
                .filter_map(|comment| Some(comment.tag.u32("authorId")? as usize))
                .collect()
        };
        let mut missing: HashSet<usize> = missing.unwrap_or_else(used);
        let authors = child_mut(&mut comments.root, "authors").expect("authors just made");
        let mut count = authors.elements_named("author").count();
        missing.retain(|number| *number >= count);
        let mut push = |name: &str| {
            let author = text_element(&qualified(&prefix, "author"), name);
            authors.children.push(Node::Element(author));
        };
        // A note whose number no author has is nobody's, and stays so.
        while missing.contains(&count) {
            push("");
            count += 1;
        }
        push(name);
        self.missing_authors = Some(missing);
        count
    }

    /// The text of a note: one run in Excel's default font, or in the font
    /// of the last run of the text it replaces.
    fn note_text(prefix: &str, old: Option<&Element>, text: &str) -> Element {
        let name = |local: &str| qualified(prefix, local);
        let run = |properties: Option<Element>| {
            let mut children = Vec::new();
            children.extend(properties.map(Node::Element));
            children.push(Node::Element(text_element(&name("t"), text)));
            Node::Element(element(&name("r"), &[], children))
        };
        let last_run = old.and_then(|old| old.elements_named("r").last());
        let node = match (last_run, old) {
            (Some(run_before), _) => run(run_before.child("rPr").cloned()),
            // The copy of a thread: its names and dates are four spaces apart.
            (None, Some(_)) => {
                let mut bare = text_element(&name("t"), text);
                bare.tag.set("xml:space", Some("preserve"));
                Node::Element(bare)
            }
            (None, None) => run(Some(element(
                &name("rPr"),
                &[],
                vec![
                    Node::Element(element(&name("sz"), &[("val", "8")], Vec::new())),
                    Node::Element(element(&name("color"), &[("indexed", "81")], Vec::new())),
                    Node::Element(element(&name("rFont"), &[("val", "Tahoma")], Vec::new())),
                    Node::Element(element(&name("family"), &[("val", "2")], Vec::new())),
                ],
            ))),
        };
        element(&name("text"), &[], vec![node])
    }

    /// Puts a comment on `cell` among the others, in row-major order.
    fn insert_comment(&mut self, cell: CellRef, author: &str, text: &str, uid: Option<&str>) {
        // A thread's copy is a bare `<t>`, as Excel writes it; a note has a run.
        let bare = Element::new("text");
        let old = uid.map(|_| &bare);
        let author_id = self.author_index(author).to_string();
        let comments = self.comments_mut();
        let prefix = prefix_of(&comments.root);
        let revision = uid.map(|_| revision_prefix(&mut comments.root));
        let reference = cell.to_string();
        let mut comment = element(
            &qualified(&prefix, "comment"),
            &[
                ("ref", &reference),
                ("authorId", &author_id),
                ("shapeId", "0"),
            ],
            vec![Node::Element(Self::note_text(&prefix, old, text))],
        );
        if let (Some(uid), Some(revision)) = (uid, revision) {
            comment.tag.set(&format!("{revision}:uid"), Some(uid));
        }
        if child_mut(&mut comments.root, "commentList").is_none() {
            comments
                .root
                .children
                .push(Node::Element(Element::new(&qualified(
                    &prefix,
                    "commentList",
                ))));
        }
        let list = child_mut(&mut comments.root, "commentList").expect("a list just made");
        let at = list.children.iter().position(|node| {
            matches!(node, Node::Element(entry) if entry.tag.is("comment")
                && entry.tag.get("ref").and_then(|r| CellRef::parse(&r)).is_some_and(|other| other > cell))
        });
        match at {
            Some(at) => list.children.insert(at, Node::Element(comment)),
            None => list.children.push(Node::Element(comment)),
        }
    }

    /// Replaces the text of the comment at `at` in the list.
    fn set_comment_text(&mut self, at: usize, text: &str) {
        let comments = self.comments_mut();
        let prefix = prefix_of(&comments.root);
        let list = child_mut(&mut comments.root, "commentList").expect("a list that has a comment");
        let Node::Element(comment) = &mut list.children[at] else {
            return;
        };
        let old = comment.child("text").cloned();
        let new = Self::note_text(&prefix, old.as_ref(), text);
        match comment.children.iter_mut().find_map(|node| match node {
            Node::Element(child) if child.tag.is("text") => Some(child),
            _ => None,
        }) {
            Some(slot) => *slot = new,
            None => comment.children.insert(0, Node::Element(new)),
        }
    }

    fn remove_comment_at(&mut self, at: usize) {
        let comments = self.comments_mut();
        let list = child_mut(&mut comments.root, "commentList").expect("a list that has a comment");
        list.children.remove(at);
    }

    // The legacy drawing ----------------------------------------------------

    /// The blocks of shape ids the drawings of the workbook (and the one
    /// being changed) own.
    fn used_blocks(&self) -> HashSet<u32> {
        let own = self.parts.drawing.iter().map(|drawing| &drawing.bytes);
        self.workbook
            .package
            .parts
            .iter()
            .filter(|(name, _)| name.to_ascii_lowercase().ends_with(".vml"))
            .map(|(_, bytes)| bytes.as_slice())
            .chain(own.map(|bytes| bytes.as_slice()))
            .flat_map(vml::idmap_data)
            .collect()
    }

    fn ensure_drawing(&mut self) -> Result<()> {
        if self.parts.drawing.is_some() {
            return Ok(());
        }
        let used = self.used_blocks();
        let data = (1..)
            .find(|number| !used.contains(number))
            .expect("a free block");
        let part = self.free_part("drawings/", "vmlDrawing", "vml");
        let bytes = vml::new_drawing(data).into_bytes();
        self.parts.drawing = Some(Drawing {
            part,
            bytes,
            before: None,
            shrunk: false,
        });
        // The notes the sheet already has get their shape too: a drawing made
        // now must not leave one without.
        let cells: Vec<CellRef> = self
            .parts
            .comments
            .iter()
            .filter_map(|comments| comments.root.child("commentList"))
            .flat_map(|list| list.elements_named("comment"))
            .filter_map(|comment| comment.tag.get("ref").and_then(|r| CellRef::parse(&r)))
            .collect();
        for cell in cells {
            self.add_shape(cell)?;
        }
        Ok(())
    }

    /// Draws the note on `cell`, when its shape is not there.
    fn add_shape(&mut self, cell: CellRef) -> Result<()> {
        self.ensure_drawing()?;
        let self_used = self.used_blocks();
        let drawing = self.parts.drawing.as_mut().expect("a drawing just made");
        let shapes = vml::shapes(&drawing.bytes);
        let at_cell = |shape: &vml::Shape| {
            shape.is_note()
                && shape.row.as_ref().map(|(_, row)| *row) == Some(cell.row)
                && shape.column.as_ref().map(|(_, column)| *column) == Some(cell.column)
        };
        if shapes.iter().any(at_cell) {
            return Ok(());
        }
        let (bytes, number) =
            vml::allocate_shape_number(&drawing.bytes, &self_used).ok_or_else(|| {
                Error::MalformedPart {
                    part: drawing.part.clone(),
                    message: "the legacy drawing has no `o:idmap` to number a shape from"
                        .to_owned(),
                }
            })?;
        drawing.bytes = bytes;
        let z = shapes.iter().filter(|shape| shape.is_note()).count() as u32 + 1;
        let shape = vml::note_shape(number, z, cell.row, cell.column);
        drawing.bytes =
            vml::append_shape(&drawing.bytes, &shape).ok_or_else(|| Error::MalformedPart {
                part: drawing.part.clone(),
                message: "the legacy drawing is not UTF-8 text with a closing `xml` tag".to_owned(),
            })?;
        Ok(())
    }

    fn remove_shape(&mut self, cell: CellRef) {
        let Some(drawing) = self.parts.drawing.as_mut() else {
            return;
        };
        let edits: Vec<_> = vml::shapes(&drawing.bytes)
            .into_iter()
            .filter(|shape| {
                shape.is_note()
                    && shape.row.as_ref().map(|(_, row)| *row) == Some(cell.row)
                    && shape.column.as_ref().map(|(_, column)| *column) == Some(cell.column)
            })
            .map(|shape| (shape.range, Vec::new()))
            .collect();
        if !edits.is_empty() {
            drawing.bytes = splice_ranges(&drawing.bytes, edits);
            drawing.shrunk = true;
        }
    }

    // Threads ----------------------------------------------------------------

    /// The person called `name`, made when there is none.
    fn person(&mut self, name: &str) -> String {
        let persons = self.persons_mut();
        let prefix = prefix_of(&persons.root);
        let known = persons
            .root
            .elements_named("person")
            .find(|person| person.tag.get("displayName").as_deref() == Some(name));
        if let Some(person) = known {
            return person.tag.get("id").unwrap_or_default();
        }
        let id = guid(&format!("person\0{name}"));
        persons.root.children.push(Node::Element(element(
            &qualified(&prefix, "person"),
            &[
                ("displayName", name),
                ("id", &id),
                ("userId", name),
                ("providerId", "None"),
            ],
            Vec::new(),
        )));
        id
    }

    /// The ids the entries of the threads have.
    fn entry_ids(&self) -> HashSet<String> {
        (self.parts.threads.iter())
            .flat_map(|threads| threads.root.elements())
            .filter_map(|entry| Some(id_key(&entry.tag.get("id")?)))
            .collect()
    }

    fn push_thread_entry(
        &mut self,
        cell: CellRef,
        person: &str,
        at: Option<&str>,
        id: &str,
        parent: Option<&str>,
        text: &str,
    ) {
        let threads = self.threads_mut();
        let prefix = prefix_of(&threads.root);
        let reference = cell.to_string();
        let mut attributes = vec![("ref", reference.as_str())];
        attributes.extend(at.map(|at| ("dT", at)));
        attributes.extend([("personId", person), ("id", id)]);
        match parent {
            Some(parent) => attributes.push(("parentId", parent)),
            None => attributes.push(("done", "0")),
        }
        let entry = element(
            &qualified(&prefix, "threadedComment"),
            &attributes,
            vec![Node::Element(text_element(
                &qualified(&prefix, "text"),
                text,
            ))],
        );
        // A reply goes after the last entry of its thread, a thread at the end.
        let last = parent.and_then(|_| {
            (threads.root.children.iter())
                .rposition(|node| matches!(node, Node::Element(other) if same_cell(other, cell)))
        });
        match last {
            Some(last) => threads.root.children.insert(last + 1, Node::Element(entry)),
            None => threads.root.children.push(Node::Element(entry)),
        }
    }

    /// The names of the people, by their ids.
    fn names(&self) -> HashMap<String, String> {
        let mut names = HashMap::new();
        for person in
            (self.parts.persons.iter()).flat_map(|persons| persons.root.elements_named("person"))
        {
            if let Some(id) = person.tag.get("id") {
                let name = person.tag.get("displayName").unwrap_or_default();
                names.entry(id_key(&id)).or_insert(name);
            }
        }
        names.retain(|_, name| !name.is_empty());
        names
    }

    fn thread_index(&self) -> ThreadIndex {
        ThreadIndex {
            replies: self.replies(),
            copies: self.copies(),
            names: self.names(),
        }
    }

    /// The comments of the thread `id`, the first one first, then its replies
    /// by date, with the names of their people.
    fn thread_entries(&self, root: usize, id: &str, index: &ThreadIndex) -> Vec<Entry> {
        let threads = &self.parts.threads.as_ref().expect("a thread").root;
        let replies = index.replies.get(&id_key(id)).into_iter().flatten();
        std::iter::once(&root)
            .chain(replies)
            .filter_map(|at| match &threads.children[*at] {
                Node::Element(entry) => Some(Entry {
                    id: None,
                    author: (entry.tag.get("personId"))
                        .and_then(|person| index.names.get(&id_key(&person)).cloned()),
                    date: entry.tag.get("dT"),
                    text: entry
                        .child("text")
                        .map(|text| xstring::decode(&text.text()).into_owned())
                        .unwrap_or_default(),
                }),
                _ => None,
            })
            .collect()
    }

    /// The cell of the comment at `at` in the list.
    fn note_cell(&self, at: usize) -> Option<CellRef> {
        let list = self.parts.comments.as_ref()?.root.child("commentList")?;
        match list.children.get(at)? {
            Node::Element(entry) if entry.tag.is("comment") => {
                CellRef::parse(&entry.tag.get("ref")?)
            }
            _ => None,
        }
    }

    /// The text of the comment at `at` in the list.
    fn note_text_at(&self, at: usize) -> Option<String> {
        let list = self.parts.comments.as_ref()?.root.child("commentList")?;
        match list.children.get(at)? {
            Node::Element(entry) => Some(CT_Rst(entry.child("text")?.clone()).plain_text()),
            _ => None,
        }
    }

    /// The thread on `cell` when Google Sheets saved it as a note.
    fn google_thread_at(&self, cell: CellRef) -> Option<(usize, Vec<Entry>)> {
        let at = self.note_at(cell)?;
        Some((at, comments_google::thread(&self.note_text_at(at)?)?))
    }

    /// Makes the thread that Google Sheets saved as a note on `cell` a thread
    /// again: its entries, its people, and the note as its copy. The caller
    /// writes the text of the copy. A cell that holds a thread, an ordinary
    /// note or nothing is left as it is.
    fn take_up_google_thread(&mut self, cell: CellRef) {
        if self.thread_at(cell).is_some() {
            return;
        }
        if let Some((at, entries)) = self.google_thread_at(cell) {
            self.take_up(cell, at, &entries, &mut self.entry_ids());
        }
    }

    /// Makes the note at `at` in the list, on `cell`, the copy of a thread of
    /// these entries, whose ids are not in `taken`.
    fn take_up(
        &mut self,
        cell: CellRef,
        at: usize,
        entries: &[Entry],
        taken: &mut HashSet<String>,
    ) {
        let part = self.comments_mut().part.clone();
        let ids: Vec<String> = entries
            .iter()
            .enumerate()
            .map(|(number, entry)| {
                let (author, date) = (&entry.author, &entry.date);
                let name = format!(
                    "google\0{part}\0{cell}\0{number}\0{author:?}\0{date:?}\0{}",
                    entry.text
                );
                free_guid(&name, taken)
            })
            .collect();
        for (number, (entry, id)) in entries.iter().zip(&ids).enumerate() {
            let person = match &entry.author {
                Some(name) => self.person(name),
                None => NOBODY.to_owned(),
            };
            let parent = (number > 0).then(|| ids[0].as_str());
            self.push_thread_entry(
                cell,
                &person,
                entry.date.as_deref(),
                id,
                parent,
                &entry.text,
            );
        }
        let author = self
            .author_index(&format!("{COPY_AUTHOR}{}", ids[0]))
            .to_string();
        let comments = self.comments_mut();
        let revision = revision_prefix(&mut comments.root);
        let prefix = prefix_of(&comments.root);
        let list = child_mut(&mut comments.root, "commentList").expect("a list that has a comment");
        let Node::Element(comment) = &mut list.children[at] else {
            unreachable!("the note is an element");
        };
        comment.tag.set("authorId", Some(&author));
        comment.tag.set(&format!("{revision}:uid"), Some(&ids[0]));
        // Its text without its runs, as the copy of a thread is written.
        if let Some(text) = child_mut(comment, "text") {
            let plain = CT_Rst(text.clone()).plain_text();
            *text = Self::note_text(&prefix, Some(&Element::new("text")), &plain);
        }
    }

    /// The position of the copy of the thread `id` among the notes.
    fn copy_of(&self, id: &str) -> Option<usize> {
        self.copies().remove(&id_key(id))
    }

    /// The copy of every thread: the first note that has its id, or whose
    /// author is it.
    fn copies(&self) -> HashMap<String, usize> {
        let mut copies = HashMap::new();
        let Some(comments) = &self.parts.comments else {
            return copies;
        };
        let Some(list) = comments.root.child("commentList") else {
            return copies;
        };
        let authors: Vec<Option<String>> = (comments.root.child("authors").into_iter())
            .flat_map(|authors| authors.elements_named("author"))
            .map(|author| {
                let name = xstring::decode(&author.text()).into_owned();
                name.strip_prefix(COPY_AUTHOR).map(id_key)
            })
            .collect();
        for (at, node) in list.children.iter().enumerate() {
            let Node::Element(entry) = node else {
                continue;
            };
            if !entry.tag.is("comment") {
                continue;
            }
            let author = (entry.tag.u32("authorId"))
                .and_then(|author| authors.get(author as usize)?.clone());
            let uid = entry.tag.get_prefixed("uid").map(|uid| id_key(&uid));
            for id in uid.into_iter().chain(author) {
                copies.entry(id).or_insert(at);
            }
        }
        copies
    }

    /// Writes the copy of the thread among the notes as the thread now is;
    /// whether it was not so already.
    fn refresh_copy(
        &mut self,
        cell: CellRef,
        root: usize,
        id: &str,
        index: &ThreadIndex,
    ) -> Result<bool> {
        let mut entries = self.thread_entries(root, id, index);
        let copy = index.copies.get(&id_key(id)).copied();
        let before = copy.and_then(|at| self.note_text_at(at));
        if let Some(before) = &before {
            comments_google::keep_ids(&mut entries, before);
        }
        let text = comments_google::write(id, &entries);
        if before.as_ref() == Some(&text) {
            return Ok(false);
        }
        match copy {
            Some(at) => self.set_comment_text(at, &text),
            None => {
                self.insert_comment(cell, &format!("{COPY_AUTHOR}{id}"), &text, Some(id));
                self.add_shape(cell)?;
            }
        }
        Ok(true)
    }

    /// Makes every thread of the sheet one that Excel and Google Sheets both
    /// show: a note that Google saved a thread in is a thread again, and a copy
    /// that does not say its thread in Google's form is written. The number of
    /// threads changed.
    fn repair_threads(&mut self) -> Result<usize> {
        let held: HashSet<CellRef> = (self.parts.threads.iter())
            .flat_map(|threads| threads.root.elements_named("threadedComment"))
            .filter(|entry| entry.tag.get("parentId").is_none())
            .filter_map(|entry| CellRef::parse(&entry.tag.get("ref")?))
            .collect();
        let notes = (self.parts.comments.as_ref())
            .and_then(|comments| comments.root.child("commentList"))
            .map_or(0, |list| list.children.len());
        let mut noted = HashSet::new();
        let mut taken_up = HashSet::new();
        let mut taken = self.entry_ids();
        for at in 0..notes {
            let Some(cell) = self.note_cell(at) else {
                continue;
            };
            // A cell has one note: what a second one says is not shown.
            if !noted.insert(cell) || held.contains(&cell) {
                continue;
            }
            let text = self.note_text_at(at).unwrap_or_default();
            if let Some(entries) = comments_google::thread(&text) {
                self.take_up(cell, at, &entries, &mut taken);
                taken_up.insert(cell);
            }
        }
        let threads: Vec<(usize, CellRef, String)> = (self.parts.threads.iter())
            .flat_map(|threads| threads.root.children.iter().enumerate())
            .filter_map(|(at, node)| match node {
                Node::Element(entry)
                    if entry.tag.is("threadedComment") && entry.tag.get("parentId").is_none() =>
                {
                    let cell = CellRef::parse(&entry.tag.get("ref")?)?;
                    Some((at, cell, entry.tag.get("id")?))
                }
                _ => None,
            })
            .collect();
        let mut index = self.thread_index();
        let mut repaired = 0;
        let mut seen = HashSet::new();
        for (root, cell, id) in threads {
            // A second thread of the same id has no copy of its own to write.
            if !seen.insert(id_key(&id)) {
                continue;
            }
            let copied = index.copies.contains_key(&id_key(&id));
            // A note that is not the copy of the thread on its cell: no copy
            // can be added beside it, and nothing says which of them is meant.
            if !copied && !noted.insert(cell) {
                continue;
            }
            let written = self.refresh_copy(cell, root, &id, &index)?;
            repaired += usize::from(written || taken_up.contains(&cell));
            if !copied {
                // The new copy moved those after it.
                index.copies = self.copies();
            }
        }
        Ok(repaired)
    }

    /// Gives the box of the note on `cell` (a note or a thread's copy) this
    /// size: `width` and `height` in points in its style, and an anchor
    /// from its top-left corner that covers as many pixels of the grid.
    fn resize_note(&mut self, cell: CellRef, size: (f64, f64), grid: &NoteGrid) -> Result<()> {
        if self.note_at(cell).is_none() {
            return Err(Error::Refused(format!("{cell} holds no note")));
        }
        self.add_shape(cell)?;
        let drawing = self.parts.drawing.as_mut().expect("a drawing just made");
        let Some(shape) = vml::shapes(&drawing.bytes).into_iter().find(|shape| {
            shape.is_note()
                && shape.row.as_ref().map(|(_, row)| *row) == Some(cell.row)
                && shape.column.as_ref().map(|(_, column)| *column) == Some(cell.column)
        }) else {
            unreachable!("the shape was just drawn");
        };
        let (width, height) = size;
        let mut edits = Vec::new();
        // A shape another producer wrote without a style or an anchor gets
        // them: Excel draws the box from the anchor, others from the style.
        let (style_at, anchor_at) = vml::insertion_points(&drawing.bytes, &shape);
        match vml::shape_style(&drawing.bytes, &shape) {
            Some((range, style)) => {
                edits.push((range, vml::sized_style(&style, width, height).into_bytes()));
            }
            None => {
                let at = style_at.expect("a shape has a start tag");
                let style = format!(" style='{}'", vml::sized_style("", width, height));
                edits.push((at..at, style.into_bytes()));
            }
        }
        let start = shape.anchor.as_ref().map_or_else(
            || {
                let numbers = vml::note_anchor(cell.row, cell.column);
                (numbers[0], numbers[1], numbers[2], numbers[3])
            },
            |(_, numbers)| (numbers[0], numbers[1], numbers[2], numbers[3]),
        );
        let pixels = |points: f64| (points * 4.0 / 3.0).round() as i64;
        let anchor = vml::write_anchor(&vml::span_anchor(
            start,
            (pixels(width), pixels(height)),
            |column| grid.column_pixels(column),
            |row| grid.row_pixels(row),
        ));
        match (&shape.anchor, anchor_at) {
            (Some((range, _)), _) => edits.push((range.clone(), anchor.into_bytes())),
            (None, Some((at, prefix))) => {
                let name = if prefix.is_empty() {
                    "Anchor".to_owned()
                } else {
                    format!("{prefix}:Anchor")
                };
                edits.push((at..at, format!("<{name}>{anchor}</{name}>").into_bytes()));
            }
            (None, None) => {
                return Err(Error::Refused(format!(
                    "the shape of the note on {cell} has an anchor that is not eight numbers, or no client data to hold one"
                )));
            }
        }
        drawing.bytes = splice_ranges(&drawing.bytes, edits);
        Ok(())
    }

    // The operations ---------------------------------------------------------

    fn add_note(&mut self, cell: CellRef, author: &str, text: &str) -> Result<()> {
        check_text(text)?;
        if author.is_empty() {
            return Err(Error::Refused(
                "a note needs the name of its author".to_owned(),
            ));
        }
        if self.thread_at(cell).is_some() || self.google_thread_at(cell).is_some() {
            return Err(Error::Refused(format!(
                "{cell} holds a threaded comment: a cell has one note or one thread, remove it first"
            )));
        }
        match self.note_at(cell) {
            Some(at) => self.set_comment_text(at, text),
            None => {
                self.insert_comment(cell, author, text, None);
                self.add_shape(cell)?;
            }
        }
        Ok(())
    }

    fn add_thread(&mut self, cell: CellRef, author: &str, text: &str, at: DateTime) -> Result<()> {
        check_text(text)?;
        if author.is_empty() {
            return Err(Error::Refused(
                "a thread needs the name of its author".to_owned(),
            ));
        }
        if self.note_at(cell).is_some() || self.thread_at(cell).is_some() {
            return Err(Error::Refused(format!(
                "{cell} already holds a comment: a cell has one note or one thread (reply to a thread, or remove the comment first)"
            )));
        }
        let when = date_text(at)?;
        let person = self.person(author);
        let count = self
            .parts
            .threads
            .as_ref()
            .map_or(0, |threads| threads.root.elements().count());
        let id = free_guid(
            &format!("thread\0{author}\0{cell}\0{when}\0{text}\0{count}"),
            &mut self.entry_ids(),
        );
        self.push_thread_entry(cell, &person, Some(&when), &id, None, text);
        let (root, _) = self.require_thread(cell)?;
        self.refresh_copy(cell, root, &id, &self.thread_index())?;
        Ok(())
    }

    fn reply(&mut self, cell: CellRef, author: &str, text: &str, at: DateTime) -> Result<()> {
        check_text(text)?;
        if author.is_empty() {
            return Err(Error::Refused(
                "a reply needs the name of its author".to_owned(),
            ));
        }
        let when = date_text(at)?;
        self.take_up_google_thread(cell);
        let (root, id) = self.require_thread(cell)?;
        let person = self.person(author);
        let count = self
            .parts
            .threads
            .as_ref()
            .map_or(0, |threads| threads.root.elements().count());
        let reply = free_guid(
            &format!("reply\0{author}\0{cell}\0{when}\0{text}\0{count}"),
            &mut self.entry_ids(),
        );
        self.push_thread_entry(cell, &person, Some(&when), &reply, Some(&id), text);
        self.refresh_copy(cell, root, &id, &self.thread_index())?;
        Ok(())
    }

    fn edit_comment(&mut self, cell: CellRef, text: &str) -> Result<()> {
        check_text(text)?;
        self.require_comment(cell)?;
        self.take_up_google_thread(cell);
        if let Some((root, id)) = self.thread_at(cell) {
            let threads = &mut self.parts.threads.as_mut().expect("a thread").root;
            let Node::Element(entry) = &mut threads.children[root] else {
                unreachable!("a thread's first comment is an element");
            };
            let prefix = oxoffice_xlsx_oxml::prefix_of_name(&entry.tag.name()).to_owned();
            let new = text_element(&qualified(&prefix, "text"), text);
            match entry.children.iter_mut().find_map(|node| match node {
                Node::Element(child) if child.tag.is("text") => Some(child),
                _ => None,
            }) {
                Some(slot) => *slot = new,
                None => entry.children.push(Node::Element(new)),
            }
            self.refresh_copy(cell, root, &id, &self.thread_index())?;
            return Ok(());
        }
        let at = self
            .note_at(cell)
            .expect("a note: the cell holds a comment");
        self.set_comment_text(at, text);
        Ok(())
    }

    fn resolve(&mut self, cell: CellRef, resolved: bool) -> Result<()> {
        let taken_up = self.google_thread_at(cell).is_some() && self.thread_at(cell).is_none();
        self.take_up_google_thread(cell);
        let (root, id) = self.require_thread(cell)?;
        if taken_up {
            self.refresh_copy(cell, root, &id, &self.thread_index())?;
        }
        let threads = &mut self.parts.threads.as_mut().expect("a thread").root;
        let Node::Element(entry) = &mut threads.children[root] else {
            unreachable!("a thread's first comment is an element");
        };
        if entry.tag.bool("done").unwrap_or(false) != resolved {
            entry
                .tag
                .set("done", Some(if resolved { "1" } else { "0" }));
        }
        Ok(())
    }

    fn remove_comment(&mut self, cell: CellRef) -> Result<()> {
        self.require_comment(cell)?;
        if let Some((root, id)) = self.thread_at(cell) {
            let mut gone = self.replies_of(&id);
            gone.push(root);
            gone.sort_unstable_by(|a, b| b.cmp(a));
            let threads = &mut self.parts.threads.as_mut().expect("a thread").root;
            for at in gone {
                threads.children.remove(at);
            }
            if let Some(at) = self.copy_of(&id) {
                self.remove_comment_at(at);
            }
        } else if let Some(at) = self.note_at(cell) {
            self.remove_comment_at(at);
        }
        self.remove_shape(cell);
        Ok(())
    }

    fn remove_reply(&mut self, cell: CellRef, index: usize) -> Result<()> {
        self.take_up_google_thread(cell);
        let (root, id) = self.require_thread(cell)?;
        let replies = self.replies_of(&id);
        let Some(at) = replies.get(index) else {
            return Err(Error::Refused(format!(
                "the thread on {cell} has {} replies, numbered from 0: there is no reply {index}",
                replies.len()
            )));
        };
        self.parts
            .threads
            .as_mut()
            .expect("a thread")
            .root
            .children
            .remove(*at);
        // The root comes before its replies in the file: its position holds.
        self.refresh_copy(cell, root, &id, &self.thread_index())?;
        Ok(())
    }
}

impl Workbook {
    /// The part named by `rel_type` from the sheet, read.
    fn comment_part(&self, sheet_part: &str, rel_type: &str) -> Result<Option<Xml>> {
        related_parts(&self.package, sheet_part, rel_type)
            .into_iter()
            .next()
            .map(|part| Xml::read(&self.package, &part))
            .transpose()
    }

    /// Makes every comment thread of the workbook one that Excel and Google
    /// Sheets both show, after a save by either: a thread that Google saved as
    /// a note is a thread of Excel again, and a note copy in which Excel put
    /// its notice is written in the form Google reads. Returns the number of
    /// threads changed; the texts, authors, dates and resolved states stay, as
    /// do the notes and the threads that need nothing. What the other
    /// application lost (the authors of a thread typed in Excel and saved by
    /// Google, a thread resolved in Google Sheets) is not in the file and does
    /// not come back. A refusal changes nothing.
    pub fn repair_threads(&mut self) -> Result<usize> {
        let positions: Vec<usize> = (self.sheets())
            .filter(|sheet| sheet.kind() == SheetKind::Worksheet)
            .map(|sheet| sheet.position())
            .collect();
        let before = self.clone();
        let mut repaired = 0;
        for position in positions {
            let mut sheet = self.sheet_at_mut(position).expect("a sheet just listed");
            match sheet.sheet_comments(|operation| operation.repair_threads()) {
                Ok(count) => repaired += count,
                Err(error) => {
                    *self = before;
                    return Err(error);
                }
            }
        }
        Ok(repaired)
    }
}

impl Workbook {
    /// How many comment threads [`Workbook::repair_threads`] would change,
    /// changing nothing: the same detection, run on the comment parts it
    /// reads. Only a sheet with a comments or threaded comments part is
    /// looked at, so the cost is that of those parts. Excel and Google
    /// Sheets each write only their own form of a thread when they save; a
    /// count above 0 says a thread shows in the other as a note full of
    /// `======`, or without its authors.
    pub fn threads_needing_repair(&self) -> Result<usize> {
        let mut count = 0;
        for sheet in self.sheets() {
            if sheet.kind() != SheetKind::Worksheet {
                continue;
            }
            let part = sheet.entry().part.clone();
            let holds_comments = self.package.get_part_rels(&part).is_some_and(|rels| {
                rels.items.iter().any(|rel| {
                    rel.rel_type == rel_types::THREADED_COMMENT
                        || rel.rel_type == rel_types::COMMENTS
                        || rel.rel_type == strict(rel_types::COMMENTS)
                })
            });
            if !holds_comments {
                continue;
            }
            let (sheet_part, parts) = comment_parts(&sheet)?;
            let mut operation = Operation {
                workbook: self,
                sheet_part,
                parts,
                missing_authors: None,
            };
            count += operation.repair_threads()?;
        }
        Ok(count)
    }
}

/// The part of `sheet` and the comment parts it holds, as an operation reads
/// them: nothing is changed.
fn comment_parts(sheet: &Worksheet<'_>) -> Result<(String, Parts)> {
    let sheet_part = sheet.entry().part.clone();
    let relationship = sheet
        .child("legacyDrawing")?
        .and_then(|drawing| drawing.tag.get_prefixed("id"));
    let workbook: &Workbook = sheet.workbook;
    let drawing = match &relationship {
        Some(id) => {
            let relationships = workbook.package.get_part_rels(&sheet_part);
            let target = relationships
                .and_then(|relationships| relationships.get_by_id(id))
                .ok_or_else(|| Error::MissingRelationship {
                    source_part: sheet_part.clone(),
                    relationship_id: id.clone(),
                })?;
            let part = OpcPackage::resolve_rel_target(&sheet_part, &target.target);
            let bytes = workbook
                .package
                .get_part(&part)
                .ok_or_else(|| Error::MissingPart { part: part.clone() })?
                .to_vec();
            Some(Drawing {
                part,
                before: Some(bytes.clone()),
                bytes,
                shrunk: false,
            })
        }
        None => None,
    };
    let parts = Parts {
        comments: workbook.comment_part(&sheet_part, rel_types::COMMENTS)?,
        threads: workbook.comment_part(&sheet_part, rel_types::THREADED_COMMENT)?,
        persons: match workbook.related_part(rel_types::PERSON) {
            Some(part) => Some(Xml::read(&workbook.package, &part)?),
            None => None,
        },
        drawing,
    };
    Ok((sheet_part, parts))
}

impl WorksheetMut<'_> {
    fn comments_operation(
        &mut self,
        cell: &str,
        change: impl FnOnce(&mut Operation<'_>, CellRef) -> Result<()>,
    ) -> Result<()> {
        self.require_worksheet("comments")?;
        let cell = CellRef::parse(cell).ok_or_else(|| Error::InvalidReference {
            reference: cell.to_owned(),
        })?;
        self.sheet_comments(|operation| change(operation, cell))
    }

    /// Reads the comment parts of the sheet, changes them and writes those
    /// that differ.
    fn sheet_comments<T>(
        &mut self,
        change: impl FnOnce(&mut Operation<'_>) -> Result<T>,
    ) -> Result<T> {
        self.sheet_comments_writing(true, change)
    }

    /// As [`Self::sheet_comments`]; with `write` false the change is made on
    /// the parts read and dropped, so that it only says what it would do.
    fn sheet_comments_writing<T>(
        &mut self,
        write: bool,
        change: impl FnOnce(&mut Operation<'_>) -> Result<T>,
    ) -> Result<T> {
        let workbook: &Workbook = self.workbook;
        let (sheet_part, parts) = comment_parts(&self.read())?;
        let mut operation = Operation {
            workbook,
            sheet_part,
            parts,
            missing_authors: None,
        };
        let done = change(&mut operation)?;
        let Operation {
            sheet_part, parts, ..
        } = operation;
        if write {
            self.write_comment_parts(&sheet_part, parts)?;
        }
        Ok(done)
    }

    /// Writes the parts an operation changed.
    fn write_comment_parts(&mut self, sheet_part: &str, parts: Parts) -> Result<()> {
        let strict_types = self.workbook.workbook.is_strict();
        let rel = |rel_type: &'static str| {
            if strict_types {
                strict(rel_type)
            } else {
                rel_type
            }
        };
        let workbook_part = self.workbook.workbook_part.clone();
        let package = &mut self.workbook.package;
        let mut changed = false;
        let empty = |xml: &Xml, list: Option<&str>, item: &str| {
            let holder = match list {
                Some(list) => xml.root.child(list),
                None => Some(&xml.root),
            };
            holder.is_none_or(|holder| holder.elements_named(item).next().is_none())
        };
        for (xml, list, item, rel_type, content_type) in [
            (
                parts.comments,
                Some("commentList"),
                "comment",
                rel(rel_types::COMMENTS),
                COMMENTS_TYPE,
            ),
            (
                parts.threads,
                None,
                "threadedComment",
                rel_types::THREADED_COMMENT,
                THREADED_TYPE,
            ),
        ] {
            let Some(xml) = xml else { continue };
            if !xml.changed() {
                continue;
            }
            changed = true;
            if empty(&xml, list, item) {
                if xml.before.is_some() {
                    remove_part(package, sheet_part, &xml.part);
                }
                continue;
            }
            package.set_part(&xml.part, xml.bytes());
            if xml.before.is_none() {
                add_relationship(package, sheet_part, rel_type, &xml.part);
                package.content_types.add_override(&xml.part, content_type);
            }
        }
        if let Some(persons) = parts.persons.filter(Xml::changed) {
            changed = true;
            package.set_part(&persons.part, persons.bytes());
            if persons.before.is_none() {
                add_relationship(package, &workbook_part, rel_types::PERSON, &persons.part);
                package
                    .content_types
                    .add_override(&persons.part, PERSON_TYPE);
            }
            self.workbook.forget_persons();
        }
        let Some(drawing) = parts
            .drawing
            .filter(|drawing| Some(&drawing.bytes) != drawing.before.as_ref())
        else {
            if changed {
                self.workbook.mark_edited();
            }
            return Ok(());
        };
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let package = &mut self.workbook.package;
        let index = SheetIndex::build(&bytes).map_err(|error| Error::MalformedPart {
            part: sheet_part.to_owned(),
            message: error.to_string(),
        })?;
        let malformed = |error: oxoffice_xlsx_oxml::OxmlError| Error::MalformedPart {
            part: sheet_part.to_owned(),
            message: error.to_string(),
        };
        let updated = if drawing.shrunk && vml::shapes(&drawing.bytes).is_empty() {
            remove_part(package, sheet_part, &drawing.part);
            replace_children(&bytes, &index, "legacyDrawing", &[]).map_err(malformed)?
        } else {
            package.set_part(&drawing.part, drawing.bytes.clone());
            if drawing.before.is_some() {
                self.workbook.mark_edited();
                return Ok(());
            }
            package.content_types.add_default("vml", VML_TYPE);
            let id = add_relationship(package, sheet_part, rel(VML_REL), &drawing.part);
            let block = legacy_drawing(&bytes, &index, &id)?;
            replace_children(&bytes, &index, "legacyDrawing", &[block]).map_err(malformed)?
        };
        self.workbook.put_sheet_bytes(self.position, updated);
        Ok(())
    }

    /// Puts a note on `cell`, written by `author`: its text, one run in the
    /// font Excel gives notes, and its hidden shape. A cell that holds a note
    /// has its text replaced (its author stays); a cell that holds a thread
    /// is refused. Text only: the runs of a note are not written.
    pub fn add_note(&mut self, cell: &str, author: &str, text: &str) -> Result<()> {
        self.comments_operation(cell, |operation, cell| {
            operation.add_note(cell, author, text)
        })
    }

    /// Sizes the box of the note on `cell` (a note, or the note copy of a
    /// thread): `width` and `height` in points, from above 0 to 4000. The
    /// box keeps its top-left corner; its shape's style and its anchor (what
    /// Excel draws it from) are measured on the sheet's column widths and
    /// row heights, so a later change of those changes the box as in Excel.
    /// A cell with no note is refused.
    pub fn set_note_size(&mut self, cell: &str, width: f64, height: f64) -> Result<()> {
        check_note_size(width, height)?;
        self.require_worksheet("comments")?;
        let grid = NoteGrid::of(self)?;
        self.comments_operation(cell, |operation, cell| {
            operation.resize_note(cell, (width, height), &grid)
        })
    }

    /// Starts a comment thread on `cell`, by `author`, at `at` (the clock
    /// when `None`: only a call that passes `at` writes the same bytes
    /// twice), in UTC. The thread's note copy is written with it, and a person
    /// for the author when the workbook has none of that name. Older versions
    /// of Excel read the copy, and so does Google Sheets on an `.xlsx` it did
    /// not convert: its text is in the form Google reads the authors, the
    /// dates and the replies from.
    pub fn add_thread(
        &mut self,
        cell: &str,
        author: &str,
        text: &str,
        at: Option<DateTime>,
    ) -> Result<()> {
        let at = at.unwrap_or_else(|| oxoffice_xlsx_calc::system_time(0));
        self.comments_operation(cell, |operation, cell| {
            operation.add_thread(cell, author, text, at)
        })
    }

    /// Adds a reply to the thread on `cell`; `at` as in
    /// [`add_thread`](Self::add_thread). A thread that Google Sheets saved as a
    /// note becomes a thread again, its copy kept in Google's form, as it does
    /// when it is edited, resolved or loses a reply; a comment whose author the
    /// note does not say stays without one.
    pub fn reply(
        &mut self,
        cell: &str,
        author: &str,
        text: &str,
        at: Option<DateTime>,
    ) -> Result<()> {
        let at = at.unwrap_or_else(|| oxoffice_xlsx_calc::system_time(0));
        self.comments_operation(cell, |operation, cell| {
            operation.reply(cell, author, text, at)
        })
    }

    /// Changes the text of the note on `cell`, or of the first comment of the
    /// thread on it (its replies stay).
    pub fn edit_comment(&mut self, cell: &str, text: &str) -> Result<()> {
        self.comments_operation(cell, |operation, cell| operation.edit_comment(cell, text))
    }

    /// Resolves the thread on `cell`, or reopens it.
    pub fn resolve(&mut self, cell: &str, resolved: bool) -> Result<()> {
        self.comments_operation(cell, |operation, cell| operation.resolve(cell, resolved))
    }

    /// Removes the note on `cell`, or the whole thread: its replies, its copy
    /// among the notes and its shape. The comments part and the legacy drawing
    /// go when nothing is left in them; a person stays.
    pub fn remove_comment(&mut self, cell: &str) -> Result<()> {
        self.comments_operation(cell, |operation, cell| operation.remove_comment(cell))
    }

    /// Removes reply `index` (from 0, by date) of the thread on `cell`.
    pub fn remove_reply(&mut self, cell: &str, index: usize) -> Result<()> {
        self.comments_operation(cell, |operation, cell| operation.remove_reply(cell, index))
    }
}

/// The `legacyDrawing` element naming the relationship `id`.
fn legacy_drawing(xml: &[u8], index: &SheetIndex, id: &str) -> Result<Vec<u8>> {
    let prefix = index.prefix.clone().unwrap_or_default();
    let declared = index
        .root_tag
        .namespace_declarations()
        .into_iter()
        .find(|(_, uri)| oxoffice_xlsx_oxml::namespaces::is_relationships_namespace(uri))
        .map(|(declared, _)| declared);
    let r = declared.clone().unwrap_or_else(|| "r".to_owned());
    let mut drawing = Element::new(&qualified(&prefix, "legacyDrawing"));
    if declared.is_none() {
        drawing.tag.set(
            "xmlns:r",
            Some(oxoffice_xlsx_oxml::namespaces::RELATIONSHIPS),
        );
    }
    drawing.tag.set(&format!("{r}:id"), Some(id));
    let _ = xml;
    Ok(drawing.to_xml())
}
