//! Comments and comment authors: reading, adding, anchoring, replying, moving, resolving and removing them.

use super::*;

const DEFAULT_POWERPOINT_AUTHORS_PART: &str = "/ppt/authors.xml";

impl Presentation {
    /// Returns modern PowerPoint comment authors in producer order.
    pub fn comment_authors(&self) -> &[CommentAuthor] {
        &self.comment_authors.authors
    }

    /// Relates the default authors part to the presentation when it has none.
    pub(super) fn ensure_comment_authors_part(&mut self) -> Result<()> {
        if self.comment_authors_part.is_some() {
            return Ok(());
        }
        if self.package.contains_part(DEFAULT_POWERPOINT_AUTHORS_PART) {
            return Err(Error::CollaborationPartCollision {
                part_name: DEFAULT_POWERPOINT_AUTHORS_PART.to_owned(),
            });
        }
        self.comment_authors_part = Some(DEFAULT_POWERPOINT_AUTHORS_PART.to_owned());
        let target = relative_part_target(&self.presentation_part, DEFAULT_POWERPOINT_AUTHORS_PART);
        self.package
            .get_or_create_part_rels(&self.presentation_part)
            .add(rel_types::POWERPOINT_AUTHORS, &target);
        Ok(())
    }

    /// Adds a caller-identified modern comment author atomically.
    pub fn add_comment_author(&mut self, author: CommentAuthor) -> Result<()> {
        if self
            .comment_authors
            .authors
            .iter()
            .any(|existing| existing.id == author.id)
        {
            return Err(invalid_presentation_mutation(
                "add comment author",
                format!("duplicate author id {}", author.id),
            ));
        }
        let mut staged = self.clone();
        staged.ensure_comment_authors_part()?;
        staged.comment_authors.authors.push(author);
        staged.comment_authors_dirty = true;
        self.commit_candidate(staged)
    }

    /// Returns modern comments on one slide in producer order.
    pub fn comments(&self, slide_index: usize) -> Option<&[Comment]> {
        self.slides
            .get(slide_index)
            .and_then(|slide| slide.comments.as_ref())
            .map(|comments| comments.comments.comments.as_slice())
    }

    /// Adds one caller-identified modern comment atomically.
    pub fn add_comment(&mut self, slide_index: usize, comment: Comment) -> Result<()> {
        self.require_slide_index(slide_index)?;
        self.validate_comment_identity(&comment.id, &comment.author_id)?;
        let mut staged = self.clone();
        if staged.slides[slide_index].comments.is_none() {
            // A free name, so legacy comment parts (PowerPoint 2007 to 2019
            // wrote them as `/ppt/comments/commentN.xml`) stay as they are.
            let comment_part = MediaNamer::scan(
                "/ppt/comments",
                "comment",
                staged.package.parts.keys().map(String::as_str),
            )
            .next_part_name("xml");
            let slide_part = staged.slides[slide_index].part_name.clone();
            let relationship_id = staged.package.get_or_create_part_rels(&slide_part).add(
                rel_types::POWERPOINT_COMMENTS,
                &relative_part_target(&slide_part, &comment_part),
            );
            Arc::make_mut(&mut staged.slides[slide_index])
                .slide
                .ensure_modern_comment_relationship(&relationship_id)
                .map_err(|error| Error::MalformedPart {
                    part_name: slide_part,
                    message: error.to_string(),
                })?;
            Arc::make_mut(&mut staged.slides[slide_index]).comments = Some(CommentRecord {
                part_name: comment_part,
                comments: CommentList::new(),
                dirty: true,
            });
        }
        let comments = Arc::make_mut(&mut staged.slides[slide_index])
            .comments
            .as_mut()
            .expect("comment record was materialized");
        comments.dirty = true;
        comments.comments.comments.push(comment);
        self.commit_candidate(staged)
    }

    /// Adds a modern comment anchored to a shape or its UTF-16 text range.
    pub fn add_comment_at_shape(
        &mut self,
        slide_index: usize,
        mut comment: Comment,
        shape_id: u32,
        text_range: Option<(usize, usize)>,
    ) -> Result<()> {
        self.require_slide_index(slide_index)?;
        let record = &self.slides[slide_index];
        if shape_id_count(
            &record.slide.common_slide_data.shape_tree.children,
            shape_id,
        ) != 1
        {
            return Err(invalid_shape_mutation(
                "comment anchor",
                format!("shape id {shape_id} is missing or ambiguous"),
            ));
        }
        let mut monikers = Vec::new();
        let target = find_comment_anchor_shape(
            &record.slide.common_slide_data.shape_tree.children,
            shape_id,
            &mut monikers,
        )
        .expect("unique shape id was checked");
        let text_context = if let Some((start, length)) = text_range {
            let ShapeTreeChild::Shape(shape) = target else {
                return Err(invalid_shape_mutation(
                    "comment anchor",
                    "text range requires an ordinary text shape",
                ));
            };
            let text = shape
                .text_body
                .as_ref()
                .map_or_else(String::new, office_art_comment_text);
            let text_length = text.encode_utf16().count();
            if start > text_length || length > text_length - start {
                return Err(invalid_shape_mutation(
                    "comment anchor",
                    "text range exceeds shape text",
                ));
            }
            if comment_text_context_count(
                &record.slide.common_slide_data.shape_tree.children,
                &text,
            ) != 1
            {
                return Err(invalid_shape_mutation(
                    "comment anchor",
                    "text context is ambiguous on the slide",
                ));
            }
            Some(text)
        } else {
            None
        };
        comment
            .set_drawing_anchor(record.id, &monikers, text_range, text_context.as_deref())
            .map_err(|error| invalid_shape_mutation("comment anchor", error.to_string()))?;
        self.add_comment(slide_index, comment)
    }

    /// Appends one caller-identified reply to an existing comment atomically.
    pub fn reply_to_comment(
        &mut self,
        slide_index: usize,
        comment_id: &str,
        reply: CommentReply,
    ) -> Result<()> {
        self.require_slide_index(slide_index)?;
        self.validate_comment_identity(&reply.id, &reply.author_id)?;
        let mut staged = self.clone();
        let comments = Arc::make_mut(&mut staged.slides[slide_index])
            .comments
            .as_mut()
            .ok_or_else(|| {
                invalid_presentation_mutation(
                    "reply to comment",
                    format!("unknown comment id {comment_id}"),
                )
            })?;
        let comment = comments
            .comments
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
            .ok_or_else(|| {
                invalid_presentation_mutation(
                    "reply to comment",
                    format!("unknown comment id {comment_id}"),
                )
            })?;
        comment.add_reply(reply).map_err(|error| {
            invalid_presentation_mutation("reply to comment", error.to_string())
        })?;
        comments.dirty = true;
        self.commit_candidate(staged)
    }

    /// Moves one modern comment to a final zero-based position.
    pub fn move_comment(&mut self, slide_index: usize, from: usize, to: usize) -> Result<()> {
        self.require_slide_index(slide_index)?;
        let mut staged = self.clone();
        let comments = Arc::make_mut(&mut staged.slides[slide_index])
            .comments
            .as_mut()
            .ok_or_else(|| {
                invalid_presentation_mutation(
                    "move comment",
                    "slide has no modern comments".to_owned(),
                )
            })?;
        comments
            .comments
            .move_comment(from, to)
            .map_err(|error| invalid_presentation_mutation("move comment", error.to_string()))?;
        comments.dirty = true;
        self.commit_candidate(staged)
    }

    /// Moves one reply within an existing comment to a final zero-based position.
    pub fn move_reply(
        &mut self,
        slide_index: usize,
        comment_id: &str,
        from: usize,
        to: usize,
    ) -> Result<()> {
        self.require_slide_index(slide_index)?;
        let mut staged = self.clone();
        let comments = Arc::make_mut(&mut staged.slides[slide_index])
            .comments
            .as_mut()
            .ok_or_else(|| {
                invalid_presentation_mutation(
                    "move comment reply",
                    format!("unknown comment id {comment_id}"),
                )
            })?;
        let comment = comments
            .comments
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
            .ok_or_else(|| {
                invalid_presentation_mutation(
                    "move comment reply",
                    format!("unknown comment id {comment_id}"),
                )
            })?;
        comment.move_reply(from, to).map_err(|error| {
            invalid_presentation_mutation("move comment reply", error.to_string())
        })?;
        comments.dirty = true;
        self.commit_candidate(staged)
    }

    /// Marks one modern comment thread resolved atomically.
    ///
    /// The status is stored on the thread's top-level comment, so a reply id
    /// is rejected as unknown.
    pub fn resolve_comment(&mut self, slide_index: usize, comment_id: &str) -> Result<()> {
        self.require_slide_index(slide_index)?;
        let mut staged = self.clone();
        let unknown = || {
            invalid_presentation_mutation(
                "resolve comment",
                format!("unknown comment id {comment_id}"),
            )
        };
        let comments = Arc::make_mut(&mut staged.slides[slide_index])
            .comments
            .as_mut()
            .ok_or_else(unknown)?;
        let comment = comments
            .comments
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
            .ok_or_else(unknown)?;
        comment.status = Some("resolved".to_owned());
        comments.dirty = true;
        self.commit_candidate(staged)
    }

    /// Removes one modern comment with its replies, or one reply, atomically.
    ///
    /// The slide keeps its comment part when its last comment is removed.
    pub fn remove_comment(&mut self, slide_index: usize, comment_id: &str) -> Result<()> {
        self.require_slide_index(slide_index)?;
        let mut staged = self.clone();
        let unknown = || {
            invalid_presentation_mutation(
                "remove comment",
                format!("unknown comment id {comment_id}"),
            )
        };
        let comments = Arc::make_mut(&mut staged.slides[slide_index])
            .comments
            .as_mut()
            .ok_or_else(unknown)?;
        let list = &mut comments.comments.comments;
        if let Some(index) = list.iter().position(|comment| comment.id == comment_id) {
            list.remove(index);
        } else if !list
            .iter_mut()
            .any(|comment| comment.remove_reply(comment_id))
        {
            return Err(unknown());
        }
        comments.dirty = true;
        self.commit_candidate(staged)
    }
}

impl Presentation {
    fn validate_comment_identity(&self, id: &str, author_id: &str) -> Result<()> {
        if !self
            .comment_authors
            .authors
            .iter()
            .any(|author| author.id == author_id)
        {
            return Err(invalid_presentation_mutation(
                "mutate comments",
                format!("unknown comment author id {author_id}"),
            ));
        }
        if self.slides.iter().any(|slide| {
            slide.comments.as_ref().is_some_and(|comments| {
                comments.comments.comments.iter().any(|comment| {
                    comment.id == id || comment.replies().iter().any(|reply| reply.id == id)
                })
            })
        }) {
            return Err(invalid_presentation_mutation(
                "mutate comments",
                format!("duplicate modern comment id {id}"),
            ));
        }
        Ok(())
    }
}

fn find_comment_anchor_shape<'a>(
    children: &'a [ShapeTreeChild],
    shape_id: u32,
    monikers: &mut Vec<(&'static str, u32)>,
) -> Option<&'a ShapeTreeChild> {
    for child in children {
        let id = child.non_visual_id();
        let kind = match child {
            ShapeTreeChild::Shape(_) => Some("spMk"),
            ShapeTreeChild::Picture(_) => Some("picMk"),
            ShapeTreeChild::GraphicFrame(_) => Some("graphicFrameMk"),
            ShapeTreeChild::GroupShape(_) => Some("grpSpMk"),
            ShapeTreeChild::Connector(_) => Some("cxnSpMk"),
            ShapeTreeChild::AlternateContent(_) => None,
        };
        if id == Some(shape_id) {
            monikers.push((kind?, shape_id));
            return Some(child);
        }
        if let ShapeTreeChild::GroupShape(group) = child
            && let Some(group_id) = id
        {
            monikers.push(("grpSpMk", group_id));
            if let Some(found) = find_comment_anchor_shape(&group.children, shape_id, monikers) {
                return Some(found);
            }
            monikers.pop();
        }
    }
    None
}

fn office_art_comment_text(body: &CT_TextBody) -> String {
    body.paragraphs()
        .iter()
        .map(|paragraph| {
            paragraph
                .runs
                .iter()
                .map(|run| match run {
                    TextRun::Run(run) => run.text.value.as_str(),
                    TextRun::Break(_) => "\u{000b}",
                    TextRun::Field(field) => {
                        field.text.as_ref().map_or("", |text| text.value.as_str())
                    }
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\r")
}

fn comment_text_context_count(children: &[ShapeTreeChild], text: &str) -> usize {
    children
        .iter()
        .map(|child| match child {
            ShapeTreeChild::Shape(shape) => usize::from(
                shape
                    .text_body
                    .as_ref()
                    .is_some_and(|body| office_art_comment_text(body) == text),
            ),
            ShapeTreeChild::GroupShape(group) => comment_text_context_count(&group.children, text),
            _ => 0,
        })
        .sum()
}

/// What a modern comment loses when it becomes a classic one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CommentConversionLoss {
    /// The thread was resolved; classic comments have no resolved state, so
    /// it is converted as open.
    ResolvedState,
    /// The comment was anchored to a shape; a classic comment has only a
    /// position on the slide.
    ShapeAnchor,
    /// The comment was anchored to a range of a shape's text; a classic
    /// comment has only a position on the slide.
    TextRangeAnchor,
}

impl CommentConversionLoss {
    /// The snake_case name, as Python and the CLI give it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::ResolvedState => "resolved_state",
            Self::ShapeAnchor => "shape_anchor",
            Self::TextRangeAnchor => "text_range_anchor",
        }
    }
}

impl std::fmt::Display for CommentConversionLoss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ResolvedState => {
                "the thread was resolved; classic comments have no resolved state, so it is open"
            }
            Self::ShapeAnchor => {
                "the anchor on a shape is dropped; a classic comment has a position only"
            }
            Self::TextRangeAnchor => {
                "the anchor on a range of text is dropped; a classic comment has a position only"
            }
        })
    }
}

/// One modern comment or reply converted to a classic comment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConvertedComment {
    /// Zero-based slide index.
    pub slide: usize,
    /// The modern comment or reply id.
    pub id: String,
    /// The modern thread id, for a reply.
    pub parent_id: Option<String>,
    /// The classic author id the comment took.
    pub author_id: u32,
    /// The classic `idx` the comment took.
    pub idx: u32,
    pub losses: Vec<CommentConversionLoss>,
}

/// Initials for a classic author whose modern record has none: the first
/// letter of each word of the name.
fn initials_of(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

/// The slide, id, thread id and losses of one converted comment.
type ConversionReport = (usize, String, Option<String>, Vec<CommentConversionLoss>);

fn classic_position(comment: &Comment) -> (i64, i64) {
    comment.position_emu().map_or((0, 0), |(x, y)| {
        (
            (x as f64 / EMU_PER_CLASSIC_POSITION_UNIT).round() as i64,
            (y as f64 / EMU_PER_CLASSIC_POSITION_UNIT).round() as i64,
        )
    })
}

impl Presentation {
    /// Returns the classic comment authors (`commentAuthors.xml`, PowerPoint
    /// 2007 to 2019), empty when the deck has none.
    pub fn classic_comment_authors(&self) -> Result<Vec<ClassicAuthor>> {
        let Some(part) = related_internal_part(
            &self.package,
            &self.presentation_part,
            CLASSIC_COMMENT_AUTHORS_RELATIONSHIP,
        )?
        else {
            return Ok(Vec::new());
        };
        read_classic_authors(required_part(&self.package, &part)?).map_err(|error| {
            Error::MalformedPart {
                part_name: part,
                message: error.to_string(),
            }
        })
    }

    /// Returns the classic comments of one slide in document order, empty
    /// when it has none. A reply names its thread in `parent`.
    pub fn classic_comments(&self, slide_index: usize) -> Result<Vec<ClassicComment>> {
        self.require_slide_index(slide_index)?;
        let slide = &self.slides[slide_index].part_name;
        let Some(part) = related_internal_part(&self.package, slide, rel_types::COMMENTS)? else {
            return Ok(Vec::new());
        };
        read_classic_comments(required_part(&self.package, &part)?).map_err(|error| {
            Error::MalformedPart {
                part_name: part,
                message: error.to_string(),
            }
        })
    }

    /// Converts every modern comment of the deck to a classic one (the format
    /// PowerPoint 2007 to 2019 wrote), for Google Slides, which shows classic
    /// comments only, atomically.
    ///
    /// A reply becomes a classic comment that names its thread
    /// (`p15:threadingInfo`). Each author becomes the classic author with the
    /// same name and initials. A slide that already has classic comments
    /// keeps them, the converted ones after. The modern comment parts and
    /// `authors.xml` go. Returns each converted comment, with what it lost.
    pub fn convert_comments_to_classic(&mut self) -> Result<Vec<ConvertedComment>> {
        let has_modern = self.slides.iter().any(|slide| slide.comments.is_some());
        if !has_modern && self.comment_authors_part.is_none() {
            return Ok(Vec::new());
        }
        let mut staged = self.clone();
        let authors = staged
            .comment_authors
            .authors
            .iter()
            .map(|author| {
                (
                    author.id.clone(),
                    (
                        author.name.clone(),
                        author
                            .initials
                            .clone()
                            .unwrap_or_else(|| initials_of(&author.name)),
                    ),
                )
            })
            .collect::<HashMap<_, _>>();
        let author_of = |id: &str| {
            authors.get(id).cloned().ok_or_else(|| {
                invalid_presentation_mutation(
                    "convert comments",
                    format!("unknown comment author id {id}"),
                )
            })
        };
        // Every classic part of the deck, for each author's next idx.
        let mut classic_parts = Vec::new();
        for record in &staged.slides {
            if let Some(part) =
                related_internal_part(&staged.package, &record.part_name, rel_types::COMMENTS)?
            {
                classic_parts.push((record.part_name.clone(), part));
            }
        }
        // Per classic part: the slide of its first comment, the part when the
        // slide has one, and the comments to append, with what each reports.
        let mut batches: Vec<(usize, Option<String>, Vec<NewClassicComment>)> = Vec::new();
        let mut reports: Vec<Vec<ConversionReport>> = Vec::new();
        for (slide_index, record) in staged.slides.iter().enumerate() {
            let Some(comments) = &record.comments else {
                continue;
            };
            let mut batch = Vec::new();
            let mut report = Vec::new();
            for comment in &comments.comments.comments {
                let (name, initials) = author_of(&comment.author_id)?;
                let position = classic_position(comment);
                let mut losses = Vec::new();
                if comment.status.as_deref() == Some("resolved") {
                    losses.push(CommentConversionLoss::ResolvedState);
                }
                match comment.anchor_kind() {
                    CommentAnchorKind::Shape => losses.push(CommentConversionLoss::ShapeAnchor),
                    CommentAnchorKind::TextRange => {
                        losses.push(CommentConversionLoss::TextRangeAnchor);
                    }
                    _ => {}
                }
                let thread = batch.len();
                batch.push(NewClassicComment {
                    author_name: name,
                    author_initials: initials,
                    date: comment.created.clone(),
                    text: comment.text(),
                    position,
                    parent: None,
                });
                report.push((slide_index, comment.id.clone(), None, losses));
                for reply in comment.replies() {
                    let (name, initials) = author_of(&reply.author_id)?;
                    batch.push(NewClassicComment {
                        author_name: name,
                        author_initials: initials,
                        date: reply.created.clone(),
                        text: reply.text(),
                        position,
                        parent: Some(thread),
                    });
                    report.push((
                        slide_index,
                        reply.id.clone(),
                        Some(comment.id.clone()),
                        Vec::new(),
                    ));
                }
            }
            if batch.is_empty() {
                continue;
            }
            let classic = classic_parts
                .iter()
                .find(|(slide, _)| *slide == record.part_name)
                .map(|(_, part)| part.clone());
            // Slides that share one classic part (decks copied relationship
            // by relationship do) append to it in one batch, so that no
            // slide's comments overwrite another's.
            if let Some(index) = classic.as_ref().and_then(|classic| {
                batches.iter().position(
                    |(_, part, _): &(usize, Option<String>, Vec<NewClassicComment>)| {
                        part.as_ref() == Some(classic)
                    },
                )
            }) {
                let offset = batches[index].2.len();
                batches[index]
                    .2
                    .extend(batch.into_iter().map(|mut comment| {
                        comment.parent = comment.parent.map(|parent| parent + offset);
                        comment
                    }));
                reports[index].extend(report);
                continue;
            }
            batches.push((slide_index, classic, batch));
            reports.push(report);
        }
        let authors_part = related_internal_part(
            &staged.package,
            &staged.presentation_part,
            CLASSIC_COMMENT_AUTHORS_RELATIONSHIP,
        )?;
        let mut distinct_parts = classic_parts
            .iter()
            .map(|(_, part)| part.as_str())
            .collect::<Vec<_>>();
        distinct_parts.sort_unstable();
        distinct_parts.dedup();
        let deck_parts = distinct_parts
            .into_iter()
            .map(|part| required_part(&staged.package, part))
            .collect::<Result<Vec<_>>>()?;
        let inputs = batches
            .iter()
            .map(|(_, part, batch)| {
                Ok((
                    part.as_deref()
                        .map(|part| required_part(&staged.package, part))
                        .transpose()?,
                    batch.clone(),
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let appended = append_classic_comments(
            authors_part
                .as_deref()
                .map(|part| required_part(&staged.package, part))
                .transpose()?,
            &deck_parts,
            &inputs,
        )
        .map_err(|error| invalid_presentation_mutation("convert comments", error.to_string()))?;

        // The classic authors, when there is a comment to convert.
        let authors_part = match authors_part {
            _ if batches.is_empty() => None,
            Some(part) => Some(part),
            None => {
                // PowerPoint's name, when it is free.
                let part = if staged.package.contains_part("/ppt/commentAuthors.xml") {
                    fresh_related_part_name(&staged.package, "/ppt/commentAuthors.xml")
                } else {
                    "/ppt/commentAuthors.xml".to_owned()
                };
                let target = relative_part_target(&staged.presentation_part, &part);
                staged
                    .package
                    .get_or_create_part_rels(&staged.presentation_part)
                    .add(CLASSIC_COMMENT_AUTHORS_RELATIONSHIP, &target);
                Some(part)
            }
        };
        if let Some(authors_part) = authors_part {
            staged.package.set_part(&authors_part, appended.authors_xml);
            staged
                .package
                .content_types
                .add_override(&authors_part, CLASSIC_COMMENT_AUTHORS_CONTENT_TYPE);
        }

        // The classic comment parts, named before the modern ones go so that
        // no name is reused.
        let mut converted = Vec::new();
        for (((slide_index, part, _), xml), (report, identities)) in batches
            .iter()
            .zip(appended.comment_parts)
            .zip(reports.into_iter().zip(appended.identities))
        {
            let slide_part = staged.slides[*slide_index].part_name.clone();
            let part = match part {
                Some(part) => part.clone(),
                None => {
                    let part = MediaNamer::scan(
                        "/ppt/comments",
                        "comment",
                        staged.package.parts.keys().map(String::as_str),
                    )
                    .next_part_name("xml");
                    staged.package.get_or_create_part_rels(&slide_part).add(
                        rel_types::COMMENTS,
                        &relative_part_target(&slide_part, &part),
                    );
                    part
                }
            };
            staged.package.set_part(&part, xml);
            staged
                .package
                .content_types
                .add_override(&part, CLASSIC_COMMENTS_CONTENT_TYPE);
            for ((slide, id, parent_id, losses), (author_id, idx)) in
                report.into_iter().zip(identities)
            {
                converted.push(ConvertedComment {
                    slide,
                    id,
                    parent_id,
                    author_id,
                    idx,
                    losses,
                });
            }
        }

        // The modern parts go.
        for index in 0..staged.slides.len() {
            let Some(comments) = staged.slides[index].comments.clone() else {
                continue;
            };
            let slide_part = staged.slides[index].part_name.clone();
            staged.package.remove_part(&comments.part_name);
            staged.package.remove_part_rels(&comments.part_name);
            staged
                .package
                .remove_content_type_override(&comments.part_name);
            staged
                .package
                .remove_relationships_where(&slide_part, |relationship| {
                    relationship.rel_type == rel_types::POWERPOINT_COMMENTS
                });
            let record = Arc::make_mut(&mut staged.slides[index]);
            record
                .slide
                .remove_modern_comment_relationship()
                .map_err(|error| Error::MalformedPart {
                    part_name: slide_part.clone(),
                    message: error.to_string(),
                })?;
            record.comments = None;
        }
        if let Some(part) = staged.comment_authors_part.take() {
            staged.package.remove_part(&part);
            staged.package.remove_part_rels(&part);
            staged.package.remove_content_type_override(&part);
            let presentation_part = staged.presentation_part.clone();
            staged
                .package
                .remove_relationships_where(&presentation_part, |relationship| {
                    relationship.rel_type == rel_types::POWERPOINT_AUTHORS
                });
        }
        staged.comment_authors = CommentAuthorList::default();
        staged.comment_authors_dirty = false;
        self.commit_candidate(staged)?;
        Ok(converted)
    }
}
