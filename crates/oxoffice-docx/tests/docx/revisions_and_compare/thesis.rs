//! Redlines of two versions of a long document, resolved and printed.

use super::*;

// ---- The redline of two versions of a long document ----
// A tool keeps each version of a thesis, edits the next one, then hands the
// reader a redline: by words, fields and formatting left out, accepted to the
// new version or rejected to the old one, and printed in the colours of
// legal comparison tools.

/// A thesis copy as its producer saved it, and its next version: a section
/// added before the last one, the first paragraph of the discussion moved
/// below the second, the running header retitled and a footnote added. With `rebuild_toc`,
/// both versions carry the contents oxoffice rebuilt, as a tool leaves them
/// after each pass.
fn thesis_versions(path: &str, rebuild_toc: bool) -> (Document, Document) {
    let mut original = Document::from_bytes(&crate::support::workflow_source(path)).unwrap();
    if rebuild_toc {
        original.rebuild_toc().unwrap();
        original = reopen(&mut original);
    }
    let mut edited = reopen(&mut original);
    let body_paragraph = |doc: &Document, text: &str| {
        let paragraphs = doc.story_paragraphs().unwrap();
        let at = paragraphs
            .iter()
            .position(|p| p.kind == StoryKind::Body && p.text == text && p.style.is_some())
            .unwrap_or_else(|| panic!("{path}: a heading reads {text:?}"));
        (paragraphs, at)
    };
    // The discussion's first paragraph goes below its second.
    let (paragraphs, discussion) = body_paragraph(&edited, "Discussion");
    let [first, second] = [&paragraphs[discussion + 1], &paragraphs[discussion + 2]];
    assert!(
        first.style == second.style && !first.text.is_empty() && !second.text.is_empty(),
        "{path}: two body paragraphs follow the discussion heading"
    );
    edited
        .move_content(&first.location, &paragraphs[discussion + 3].location)
        .unwrap();
    // A section heading before the last section, in its heading style.
    let (paragraphs, future) = body_paragraph(&edited, "Future work");
    let style = paragraphs[future].style.clone().unwrap();
    let index = (0..edited.paragraph_count())
        .rfind(|&index| edited.paragraph(index).unwrap().text() == "Future work")
        .and_then(|index| edited.content_index_of_paragraph(index))
        .unwrap_or_else(|| panic!("{path}: the last section heading is a body paragraph"));
    edited.insert_paragraph(index, "Limitations").style(&style);
    let (paragraphs, future) = body_paragraph(&edited, "Future work");
    assert_eq!(paragraphs[future - 1].text, "Limitations", "{path}");
    let retitled = edited
        .replace_all(&HashMap::from([("MSc thesis", "MSc dissertation")]))
        .unwrap();
    assert!(retitled > 0, "{path}: the header names the degree");
    // A footnote on the paragraph that opens the last section.
    let note = edited.add_footnote("Agreed with the site managers.");
    let opening = (0..edited.paragraph_count())
        .rfind(|&index| edited.paragraph(index).unwrap().text() == "Future work")
        .unwrap()
        + 1;
    edited
        .paragraph_mut(opening)
        .unwrap()
        .add_footnote_ref(note);
    if rebuild_toc {
        edited.rebuild_toc().unwrap();
    }
    (original, reopen(&mut edited))
}

fn compare_versions(original: &mut Document, edited: &Document) {
    let options = ComparisonOptions {
        granularity: ComparisonGranularity::Word,
        ignore_formatting: true,
        ignore_fields: true,
        ..Default::default()
    };
    let diagnostics = original
        .compare_with_options(edited, AUTHOR, DATE, &options)
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

/// Every paragraph text of every story, as a reader sees it.
pub(super) fn story_texts(doc: &Document) -> Vec<(StoryKind, String)> {
    doc.story_paragraphs()
        .unwrap()
        .into_iter()
        .map(|paragraph| (paragraph.kind, paragraph.text))
        .collect()
}

/// One render of a document: the PDF, for where text is drawn, and every
/// page image at 72 DPI, from one layout.
struct View {
    pdf: oxoffice_render_test::pdf::Pdf,
    images: Vec<oxoffice_render_test::fingerprint::Pixels>,
}

impl View {
    fn of(doc: &Document, options: RenderOptions) -> Self {
        let pdf = oxoffice_render_test::pdf::Pdf::read(
            &doc.to_pdf_deterministic_with_options(options).unwrap(),
        );
        let images = doc
            .render_all_pages_with_options(72.0, options)
            .unwrap()
            .iter()
            .map(|png| oxoffice_render_test::fingerprint::Pixels::decode(png))
            .collect::<Vec<_>>();
        assert_eq!(images.len(), pdf.page_count());
        Self { pdf, images }
    }

    /// The pages whose drawn text holds `text`.
    fn pages_drawing(&self, text: &str) -> Vec<usize> {
        (0..self.pdf.page_count())
            .filter(|&page| {
                self.pdf
                    .drawn(page)
                    .iter()
                    .any(|piece| piece.text.contains(text))
            })
            .collect()
    }

    /// The page and the first piece drawn holding `text`.
    fn piece(&self, text: &str) -> (usize, oxoffice_render_test::pdf::Drawn) {
        let page = *self
            .pages_drawing(text)
            .first()
            .unwrap_or_else(|| panic!("{text} is drawn"));
        let piece = self
            .pdf
            .drawn(page)
            .into_iter()
            .find(|piece| piece.text.contains(text));
        (page, piece.unwrap())
    }

    /// The first piece drawn on `page` holding `text`.
    fn piece_on(
        &self,
        page: usize,
        text: &str,
    ) -> Option<(usize, oxoffice_render_test::pdf::Drawn)> {
        let piece = self
            .pdf
            .drawn(page)
            .into_iter()
            .find(|piece| piece.text.contains(text));
        piece.map(|piece| (page, piece))
    }

    /// The piece holding `text` drawn on the line of `anchor`, the first
    /// piece drawn holding that.
    fn piece_beside(&self, anchor: &str, text: &str) -> (usize, oxoffice_render_test::pdf::Drawn) {
        let (page, anchor) = self.piece(anchor);
        let piece = self
            .pdf
            .drawn(page)
            .into_iter()
            .find(|piece| piece.text.contains(text) && (piece.y - anchor.y).abs() < 1.0)
            .unwrap_or_else(|| panic!("{text} is drawn beside {}", anchor.text));
        (page, piece)
    }

    /// How many pixels inside the box of `piece` on `page`, from a little
    /// under its baseline to its font size above it, pass `colour`.
    fn pixels_in(
        &self,
        (page, piece): (usize, oxoffice_render_test::pdf::Drawn),
        colour: impl Fn([u8; 3]) -> bool,
    ) -> usize {
        let image = &self.images[page];
        let height = f64::from(image.height);
        let rows = (height - piece.y - piece.size).max(0.0) as u32
            ..((height - piece.y + piece.size * 0.4) as u32).min(image.height);
        let mut count = 0;
        for y in rows {
            for x in piece.x as u32..(piece.end as u32).min(image.width) {
                let at = ((y * image.width + x) * 4) as usize;
                if colour([image.rgba[at], image.rgba[at + 1], image.rgba[at + 2]]) {
                    count += 1;
                }
            }
        }
        count
    }

    /// How many pixels of page `page` pass `colour`.
    fn page_pixels(&self, page: usize, colour: impl Fn([u8; 3]) -> bool) -> usize {
        self.images[page]
            .rgba
            .chunks_exact(4)
            .filter(|pixel| colour([pixel[0], pixel[1], pixel[2]]))
            .count()
    }
}

#[test]
fn a_redline_of_two_thesis_versions_resolves_to_either_and_prints_in_legal_colours() {
    let copies = crate::support::thesis_copies();
    crate::support::run_workflow("redline", &copies, |path| {
        let (mut doc, edited) = thesis_versions(path, false);
        let original = story_texts(&doc);
        compare_versions(&mut doc, &edited);
        let mut doc = reopen(&mut doc);

        assert!(
            doc.revisions()
                .iter()
                .all(|r| r.author() == AUTHOR && r.timestamp() == Some(DATE)),
            "{path}"
        );
        let changes = doc.story_revisions().unwrap();
        let covers = |kind: RevisionKind, story: StoryKind, text: &str| {
            changes.iter().any(|revision| {
                revision.kind() == kind
                    && revision.story().kind() == story
                    && revision.text().contains(text)
            })
        };
        assert!(
            covers(RevisionKind::Insertion, StoryKind::Body, "Limitations"),
            "{path}"
        );
        assert!(
            covers(RevisionKind::Deletion, StoryKind::Header, "thesis"),
            "{path}"
        );
        assert!(
            covers(RevisionKind::Insertion, StoryKind::Header, "dissertation"),
            "{path}"
        );
        assert!(
            covers(
                RevisionKind::Insertion,
                StoryKind::Footnote,
                "site managers"
            ),
            "{path}"
        );
        assert!(
            kinds(&doc).contains(&RevisionKind::MoveFrom)
                && kinds(&doc).contains(&RevisionKind::MoveTo),
            "{path}: the paragraph is recorded as moved, {:?}",
            kinds(&doc)
        );
        assert_eq!(
            story_texts(&accepted(&mut doc)),
            story_texts(&edited),
            "{path}"
        );
        assert_eq!(story_texts(&rejected(&mut doc)), original, "{path}");

        // Printed in the legal style, on the copies the walks render:
        // insertions blue, deletions red, the moved paragraph green, in the
        // body and in the header alike, and the text around in its own colour.
        if !crate::support::walk_renders(path) {
            return;
        }
        let legal = View::of(
            &doc,
            RenderOptions::default()
                .with_revision_view(RevisionView::Tracked)
                .with_revision_style(RevisionStyle::Legal),
        );
        let blue = |[r, g, b]: [u8; 3]| b > 180 && r < 90 && g < 90;
        let red = |[r, g, b]: [u8; 3]| r > 180 && g < 90 && b < 90;
        let green = |[r, g, b]: [u8; 3]| g > 120 && r < 60 && b < 60;
        let (page, inserted) = legal.piece("Limitations");
        assert!(legal.pixels_in((page, inserted), blue) > 10, "{path}");
        let next = legal
            .piece_on(page, "Future")
            .expect("the last section heading follows the new one");
        assert_eq!(
            legal.pixels_in(next.clone(), blue) + legal.pixels_in(next, red),
            0,
            "{path}: the heading after the insertion keeps its colour"
        );
        assert!(
            legal.pixels_in(legal.piece("dissertation"), blue) > 10,
            "{path}"
        );
        let deleted = legal.piece_beside("dissertation", "thesis");
        assert!(legal.pixels_in(deleted, red) > 10, "{path}");
        let kept = legal.piece_beside("dissertation", "Laurent");
        assert_eq!(
            legal.pixels_in(kept.clone(), blue) + legal.pixels_in(kept, red),
            0,
            "{path}"
        );
        // The moved paragraph sits below the discussion heading (drawn last,
        // after its TOC entries): its text is green where it left and where
        // it went, and green shows nowhere else, change bars included.
        let heading = *legal.pages_drawing("Discussion").last().unwrap();
        let paragraphs = edited.story_paragraphs().unwrap();
        let discussion = paragraphs
            .iter()
            .rposition(|p| p.text == "Discussion")
            .unwrap();
        let moved = &paragraphs[discussion + 2].text;
        let word = moved
            .split(|c: char| !c.is_alphanumeric())
            .max_by_key(|word| word.len())
            .unwrap();
        // Where the moved word is drawn on those pages, in reading order
        // (page, then top to bottom), and whether it is green: green above
        // the kept paragraph, where the text left, and below it, where it went.
        let on_pages = |text: &str| {
            [heading, heading + 1]
                .into_iter()
                .filter(|&page| page < legal.images.len())
                .flat_map(|page| {
                    legal
                        .pdf
                        .drawn(page)
                        .into_iter()
                        .filter(|piece| piece.text.contains(text))
                        .map(move |piece| (page, piece))
                })
                .collect::<Vec<_>>()
        };
        let drawn = on_pages(word)
            .into_iter()
            .map(|(page, piece)| {
                let is_green = legal.pixels_in((page, piece.clone()), green) > 5;
                (page, -piece.y, is_green)
            })
            .collect::<Vec<_>>();
        // The kept paragraph's own longest word, drawn in the text colour.
        let kept_word = paragraphs[discussion + 1]
            .text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|kept| !moved.contains(kept))
            .max_by_key(|kept| kept.len())
            .unwrap_or_else(|| panic!("{path}: the kept paragraph has a word of its own"));
        let (page, piece) = on_pages(kept_word)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("{path}: {kept_word} is drawn"));
        let kept_at = (page, -piece.y);
        let green_before = drawn
            .iter()
            .any(|&(page, y, is_green)| is_green && (page, y) < kept_at);
        let green_after = drawn
            .iter()
            .any(|&(page, y, is_green)| is_green && (page, y) > kept_at);
        assert!(
            green_before && green_after,
            "{path}: {word} is green where it left and where it went, {drawn:?} around {kept_at:?}"
        );
        let pages = (0..legal.images.len())
            .filter(|&page| legal.page_pixels(page, green) > 0)
            .collect::<Vec<_>>();
        assert!(
            pages
                .iter()
                .all(|&page| page == heading || page == heading + 1),
            "{path}: green on {pages:?}, the discussion starts on {heading}"
        );
    });
}

/// The same redline once both versions carry the contents oxoffice rebuilt,
/// as a tool that rebuilds them on each pass compares its versions. The
/// rebuild writes page references as simple fields, which the new heading's
/// entry carries as one complex field in its tracked paragraph. In Google's
/// copy the heading after the new one gains a contents bookmark beside its
/// own, which a bookmark both versions hold lets the comparison replace.
#[test]
fn a_redline_of_two_thesis_versions_with_rebuilt_contents_resolves_to_either() {
    let copies = crate::support::thesis_copies();
    crate::support::run_workflow("redline-rebuilt-toc", &copies, |path| {
        let (mut doc, edited) = thesis_versions(path, true);
        let original = story_texts(&doc);
        compare_versions(&mut doc, &edited);
        let mut doc = reopen(&mut doc);
        assert_eq!(
            story_texts(&accepted(&mut doc)),
            story_texts(&edited),
            "{path}"
        );
        assert_eq!(story_texts(&rejected(&mut doc)), original, "{path}");
    });
}
