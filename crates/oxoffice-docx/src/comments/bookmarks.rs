//! Bookmarks of the body: reading and adding them.

use super::*;

impl Document {
    /// Return bookmarks and malformed marker reports in main-story paragraph order.
    ///
    /// Reported body indexes count typed paragraphs recursively through tables and
    /// block content controls. Reported run indexes use accepted-view run boundaries.
    /// `BookmarkRef::direct_range` also reports the direct body child index when
    /// both markers sit in direct body paragraphs.
    pub fn bookmarks(&self) -> Vec<BookmarkRef> {
        #[derive(Clone)]
        struct Marker {
            position: RunPosition,
            direct_position: Option<RunPosition>,
            start: bool,
            id: Option<i32>,
            name: Option<String>,
        }

        // One walk of the paragraphs, which allocates for the markers it
        // finds and nothing for a paragraph without any.
        let mut markers = Vec::new();
        // A marker between blocks belongs to the paragraph it wraps.
        let block_markers =
            oxoffice_docx_oxml::text::BlockBookmarks::of_blocks(&self.document.body.content);
        let mut body_index = 0;
        for (direct_index, item) in self.document.body.content.iter().enumerate() {
            let direct_index = matches!(item, BodyContent::Paragraph(_)).then_some(direct_index);
            collect_main_story_paragraphs(
                std::slice::from_ref(item),
                &mut EachParagraph(|paragraph| {
                    for marker in block_markers.paragraph_projection(paragraph) {
                        let run_index = marker.projected_run_index();
                        markers.push(Marker {
                            position: RunPosition {
                                body_index,
                                run_index,
                            },
                            direct_position: direct_index.map(|body_index| RunPosition {
                                body_index,
                                run_index,
                            }),
                            start: marker.is_start(),
                            id: marker.id(),
                            name: marker.name().map(str::to_owned),
                        });
                    }
                    body_index += 1;
                }),
            );
        }

        let mut by_id: HashMap<i32, Vec<usize>> = HashMap::new();
        let mut results = Vec::new();
        for (index, marker) in markers.iter().enumerate() {
            if let Some(id) = marker.id {
                by_id.entry(id).or_default().push(index);
            } else {
                results.push((
                    index,
                    BookmarkRef {
                        id: None,
                        name: marker.name.clone(),
                        range: None,
                        direct_range: None,
                        text: String::new(),
                        issue: Some("bookmark marker has a malformed or missing id".to_owned()),
                    },
                ));
            }
        }

        for (id, indices) in by_id {
            let starts = indices
                .iter()
                .copied()
                .filter(|index| markers[*index].start)
                .collect::<Vec<_>>();
            let ends = indices
                .iter()
                .copied()
                .filter(|index| !markers[*index].start)
                .collect::<Vec<_>>();
            let first = indices.iter().copied().min().unwrap_or(0);
            let name = starts
                .first()
                .and_then(|index| markers[*index].name.clone());
            let (range, issue) = if starts.len() != 1 || ends.len() != 1 {
                (
                    None,
                    Some(format!(
                        "bookmark id {id} has {} start markers and {} end markers",
                        starts.len(),
                        ends.len()
                    )),
                )
            } else if name.is_none() {
                (None, Some(format!("bookmark id {id} has a missing name")))
            } else {
                let candidate = RunRange {
                    start: markers[starts[0]].position,
                    end: markers[ends[0]].position,
                };
                if candidate.start > candidate.end
                    || (candidate.start == candidate.end && starts[0] > ends[0])
                {
                    (
                        None,
                        Some(format!("bookmark id {id} ends before it starts")),
                    )
                } else {
                    (Some(candidate), None)
                }
            };
            let direct_range = range.and_then(|_| {
                Some(RunRange {
                    start: markers[starts[0]].direct_position?,
                    end: markers[ends[0]].direct_position?,
                })
            });
            let text = range
                .map(|_| {
                    bookmark_range_text(
                        &self.document.body.content,
                        markers[starts[0]].position.body_index,
                        markers[starts[0]].position.run_index,
                        markers[ends[0]].position.body_index,
                        markers[ends[0]].position.run_index,
                    )
                })
                .unwrap_or_default();
            results.push((
                first,
                BookmarkRef {
                    id: Some(id),
                    name,
                    range,
                    direct_range,
                    text,
                    issue,
                },
            ));
        }

        let mut name_counts = HashMap::new();
        for (_, bookmark) in &results {
            if bookmark.range.is_some()
                && let Some(name) = bookmark.name.as_deref()
            {
                *name_counts.entry(name.to_owned()).or_insert(0usize) += 1;
            }
        }
        for (_, bookmark) in &mut results {
            if bookmark
                .name
                .as_ref()
                .is_some_and(|name| name_counts.get(name).copied().unwrap_or(0) > 1)
            {
                bookmark.issue = Some(format!(
                    "bookmark name {} is duplicated",
                    bookmark.name.as_deref().unwrap_or("")
                ));
                bookmark.range = None;
                bookmark.direct_range = None;
                bookmark.text.clear();
            }
        }
        results.sort_by_key(|(index, _)| *index);
        results.into_iter().map(|(_, bookmark)| bookmark).collect()
    }

    /// Insert a bookmark over a half-open range of body paragraph runs.
    ///
    /// Run indexes count the runs that `Paragraph::runs` lists. The markers
    /// go inside an inline content control when the range starts or ends
    /// between two of its runs, and around the control when the range covers
    /// it. A range that cannot be anchored exactly, such as one that crosses
    /// the edge of a control or ends between two runs of a tracked insertion,
    /// is an error and leaves the document unchanged.
    pub fn add_bookmark(&mut self, name: &str, range: RunRange) -> Result<i32> {
        self.insert_bookmark(name, range)
    }

    fn insert_bookmark(&mut self, name: &str, range: RunRange) -> Result<i32> {
        validate_bookmark_name(name)?;
        validate_bookmark_range(&self.document.body.content, range)?;
        if self.main_story_bookmark_name_taken(name) {
            return Err(Error::Other(format!("bookmark name {name} already exists")));
        }
        let savable_before = self.body_known_savable();
        // The id is given back if the range cannot be anchored: no copy of
        // the registry, which holds every id of the document.
        let id = self.identifiers.reserve_bookmark_id()?;
        if let Err(error) = anchor_body_range(
            &mut self.document.body.content,
            range,
            RangeAnchor::Bookmark { id, name },
            "bookmark",
        ) {
            self.identifiers.release_bookmark_id(id);
            return Err(error);
        }
        self.invalidate_layout();
        if savable_before {
            if range.start.body_index == range.end.body_index {
                self.keep_body_savable_after_typed_insert(range.start.body_index, savable_before);
            } else {
                self.keep_body_savable_after_typed_edits(
                    [range.start.body_index, range.end.body_index],
                    savable_before,
                );
            }
        }
        Ok(id)
    }
}

impl Document {
    /// Whether a bookmark start of the main story already has `name`, in
    /// any case: the names [`Self::bookmarks`] lists (and a start between
    /// blocks no paragraph takes), read without their ranges and text, and
    /// without allocating for a paragraph.
    fn main_story_bookmark_name_taken(&self, name: &str) -> bool {
        let same = |existing: &str| oxoffice_docx_oxml::text::same_bookmark_name(existing, name);
        let content = &self.document.body.content;
        if oxoffice_docx_oxml::text::BlockBookmarks::any_start_name(content, same) {
            return true;
        }
        let mut taken = false;
        collect_main_story_paragraphs(
            content,
            &mut EachParagraph(|paragraph: &CT_P| {
                taken = taken
                    || paragraph
                        .bookmark_markers
                        .iter()
                        .any(|marker| marker.is_start() && marker.name().is_some_and(same));
            }),
        );
        taken
    }
}

pub(crate) fn validate_bookmark_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(Error::Other("bookmark name must not be empty".to_owned()));
    }
    if name.starts_with('_') {
        return Err(Error::Other(format!(
            "bookmark name {name} is reserved for producer use"
        )));
    }
    if name.len() > 40
        || !name
            .chars()
            .next()
            .is_some_and(|character| character == '_' || character.is_ascii_alphabetic())
        || name
            .chars()
            .any(|character| !(character == '_' || character.is_ascii_alphanumeric()))
    {
        return Err(Error::Other(format!(
            "bookmark name {name} is not a valid Word bookmark name"
        )));
    }
    Ok(())
}

fn validate_bookmark_range(content: &[BodyContent], range: RunRange) -> Result<()> {
    if range.start > range.end {
        return Err(Error::Other(
            "bookmark range start must not follow its end".to_owned(),
        ));
    }
    for (label, position) in [("start", range.start), ("end", range.end)] {
        let paragraph = body_paragraph(content, position.body_index).ok_or_else(|| {
            Error::Other(format!(
                "bookmark range {label} body index {} is not a paragraph",
                position.body_index
            ))
        })?;
        let run_count = paragraph.accepted_run_paths().len();
        if position.run_index > run_count {
            return Err(Error::Other(format!(
                "bookmark range {label} run index {} exceeds paragraph run count {run_count}",
                position.run_index,
            )));
        }
    }
    Ok(())
}

fn bookmark_range_text(
    content: &[BodyContent],
    start_body_index: usize,
    start_run_index: usize,
    end_body_index: usize,
    end_run_index: usize,
) -> String {
    let mut paragraphs = Vec::<String>::new();
    for body_index in start_body_index..=end_body_index {
        let Some(paragraph) = story_paragraph(content, body_index) else {
            continue;
        };
        let runs = paragraph.accepted_bookmark_runs();
        let start = if body_index == start_body_index {
            start_run_index
        } else {
            0
        };
        let end = if body_index == end_body_index {
            end_run_index
        } else {
            runs.len()
        };
        let start = start.min(runs.len());
        let end = end.min(runs.len());
        paragraphs.push(
            runs[start..end]
                .iter()
                .map(|run| run.accepted_text())
                .collect(),
        );
    }
    paragraphs.join("\n")
}
