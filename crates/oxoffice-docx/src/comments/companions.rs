//! The parts beside the comments part: extended, ids, extensible and people.

use super::*;

impl CommentMetadataLookup {
    pub(super) fn of(&self, comment: &CT_Comment) -> CommentMetadata {
        let durable_id = last_para_id(comment)
            .and_then(|para_id| self.durable_ids.get(&para_id.to_ascii_uppercase()))
            .cloned();
        let date_utc = durable_id
            .as_ref()
            .and_then(|durable_id| self.dates.get(&durable_id.to_ascii_uppercase()))
            .cloned();
        CommentMetadata {
            durable_id,
            date_utc,
        }
    }
}

impl Document {
    /// The part `companion` names from the main part, and its entries.
    pub(super) fn comment_companion(
        &self,
        companion: &Companion,
    ) -> Result<Option<(String, Vec<CommentPartEntry>)>> {
        let Some(part) =
            self.comment_relationship_part_at(&self.doc_part_name, companion.relationship)?
        else {
            return Ok(None);
        };
        let entries = comment_part_entries(
            self.package.get_part(&part).expect("checked part"),
            companion.namespace,
            companion.root.as_bytes(),
            companion.item.as_bytes(),
        )?;
        Ok(Some((part, entries)))
    }

    /// The durable id and UTC date of every comment, by id, each part read
    /// once; a comment the parts hold nothing for is absent.
    pub fn comment_metadata(&self) -> HashMap<i32, CommentMetadata> {
        let lookup = self.comment_metadata_lookup();
        self.comments
            .iter()
            .flat_map(|comments| &comments.comments)
            .map(|comment| (comment.id, lookup.of(comment)))
            .filter(|(_, metadata)| metadata != &CommentMetadata::default())
            .collect()
    }

    pub(super) fn comment_metadata_lookup(&self) -> CommentMetadataLookup {
        let map = |companion: &Companion, key: &str, value: &str| {
            let entries = self.comment_companion(companion).ok().flatten();
            entries
                .into_iter()
                .flat_map(|(_, entries)| entries)
                .filter_map(|mut entry| {
                    let key = entry.attributes.remove(key)?.to_ascii_uppercase();
                    Some((key, entry.attributes.remove(value)?))
                })
                .collect()
        };
        CommentMetadataLookup {
            durable_ids: map(&COMMENT_IDS, "paraId", "durableId"),
            dates: map(&COMMENT_EXTENSIBLE, "durableId", "dateUtc"),
        }
    }

    /// Write what Word keeps beside a new comment or reply whose last
    /// paragraph is `para_id` (W10): a durable id in `commentsIds`, and under
    /// it the comment's instant in UTC in `commentsExtensible`, each part
    /// made with its first entry; and its author in `people.xml`, only when
    /// the file has that part and does not list the author yet (Q8).
    pub(super) fn push_comment_companions(
        &mut self,
        para_id: &str,
        author: &str,
        date: Option<&str>,
    ) -> Result<()> {
        // Parts that do not read, or two of a kind, take no entry: the
        // comment needs none, and Word gives it one on its next save.
        let (Ok(ids), Ok(extensible), Ok(people)) = (
            self.comment_companion(&COMMENT_IDS),
            self.comment_companion(&COMMENT_EXTENSIBLE),
            self.comment_companion(&PEOPLE),
        ) else {
            return Ok(());
        };
        let mut occupied = ids
            .iter()
            .chain(&extensible)
            .flat_map(|(_, entries)| entries)
            .filter_map(|entry| entry.attributes.get("durableId"))
            .filter_map(|value| parse_para_id(value))
            .collect();
        let durable_id = allocate_hex_id(&mut occupied, DURABLE_ID_LIMIT)?;
        self.append_comment_companion_entry(
            &COMMENT_IDS,
            ids.map(|(part, _)| part),
            |p, declaration| {
                format!(
                    r#"<{p}:commentId{declaration} {p}:paraId="{para_id}" {p}:durableId="{durable_id}"/>"#
                )
            },
        )?;
        let date_utc = date.and_then(crate::revision::utc_rfc3339);
        self.append_comment_companion_entry(
            &COMMENT_EXTENSIBLE,
            extensible.map(|(part, _)| part),
            |p, declaration| {
                let date = date_utc
                    .as_ref()
                    .map_or(String::new(), |date| format!(r#" {p}:dateUtc="{date}""#));
                format!(
                    r#"<{p}:commentExtensible{declaration} {p}:durableId="{durable_id}"{date}/>"#
                )
            },
        )?;
        self.add_person_to(people, author).map(|_| ())
    }

    /// Add `author` to `people.xml`, as Q8 has it: only when the file has
    /// that part and does not list the author yet, with Word's `providerId`
    /// for an author it knows no account of. Also for the authors of the
    /// revisions oxoffice writes. Whether the author was added.
    pub(crate) fn add_person(&mut self, author: &str) -> Result<bool> {
        match self.comment_companion(&PEOPLE) {
            Ok(people) => self.add_person_to(people, author),
            // A part that does not read takes no entry.
            Err(_) => Ok(false),
        }
    }

    fn add_person_to(
        &mut self,
        people: Option<(String, Vec<CommentPartEntry>)>,
        author: &str,
    ) -> Result<bool> {
        if let Some((part, people)) = people
            && !people
                .iter()
                .any(|person| person.attributes.get("author").map(String::as_str) == Some(author))
        {
            let author = oxoffice_core::xml::escape_attribute_value(author);
            self.append_comment_companion_entry(&PEOPLE, Some(part), |p, declaration| {
                format!(
                    r#"<{p}:person{declaration} {p}:author="{author}"><{p}:presenceInfo {p}:providerId="None" {p}:userId="{author}"/></{p}:person>"#
                )
            })?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Append to the root of `part`, a part of `companion` (made when
    /// `None`), the entry `entry` writes with a prefix and the declaration
    /// that prefix needs, empty when the root binds it.
    fn append_comment_companion_entry(
        &mut self,
        companion: &Companion,
        part: Option<String>,
        entry: impl Fn(&str, &str) -> String,
    ) -> Result<()> {
        let (part, xml) = match part {
            Some(part) => {
                let xml = self.package.get_part(&part).expect("checked part").to_vec();
                (part, xml)
            }
            None => {
                let part = self.reserve_document_part_bundle(
                    None,
                    companion.part,
                    companion.relationship,
                    companion.content_type,
                )?;
                let p = companion.prefix;
                let xml = format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<{p}:{} xmlns:mc=\"{}\" xmlns:{p}=\"{}\" mc:Ignorable=\"{p}\"/>",
                    companion.root,
                    oxoffice_docx_oxml::namespace::MC_NS,
                    companion.namespace
                );
                (part, xml.into_bytes())
            }
        };
        let root = oxoffice_core::xml_element::root_element_span(&xml)?;
        let declarations = crate::document::root_namespace_declarations(&xml)?;
        let prefix = declarations.iter().find_map(|(name, uri)| {
            (uri == companion.namespace)
                .then(|| name.strip_prefix("xmlns:"))
                .flatten()
        });
        let addition = match prefix {
            Some(prefix) => entry(prefix, ""),
            None => entry(
                companion.prefix,
                &format!(" xmlns:{}=\"{}\"", companion.prefix, companion.namespace),
            ),
        };
        let mut updated = xml[..root.start_tag.start].to_vec();
        updated.extend(oxoffice_core::xml_element::append_content(
            &xml[root.start_tag.start..],
            &addition,
        )?);
        self.package.set_part(&part, updated);
        Ok(())
    }

    /// Prepare only the part being authored. Imported parts remain unchanged
    /// until an add or reply actually needs these Word conventions.
    ///
    /// Returns the ids of the comment text and comment reference styles: Word's
    /// built-in "annotation text" and "annotation reference", found by name
    /// whatever their localised id (`Commentaire` in French), else by the ids
    /// `CommentText` and `CommentReference`, else created under those ids with
    /// the built-in names and formatting, based on the file's default
    /// paragraph style and default paragraph font (else `Normal` and
    /// `DefaultParagraphFont`, when they are a paragraph and a character
    /// style).
    pub(super) fn prepare_comment_authoring(&mut self) -> Result<(String, String)> {
        use oxoffice_docx_oxml::styles::StyleType;
        let definitions = [
            ("CommentText", "annotation text", StyleType::Paragraph),
            (
                "CommentReference",
                "annotation reference",
                StyleType::Character,
            ),
        ];
        let mut ids = Vec::with_capacity(definitions.len());
        for (id, built_in, kind) in definitions {
            let by_name = self
                .styles
                .styles
                .iter()
                .find(|style| {
                    style.style_type == kind
                        && style
                            .name
                            .as_deref()
                            .is_some_and(|name| name.eq_ignore_ascii_case(built_in))
                })
                .map(|style| style.style_id.clone());
            if let Some(found) = by_name {
                ids.push(found);
                continue;
            }
            if let Some(existing) = self.styles.get_by_id(id) {
                if existing.style_type != kind {
                    return Err(Error::Other(format!(
                        "comment style {id} has the wrong type"
                    )));
                }
                ids.push(id.to_owned());
                continue;
            }
            // The file's default style of that kind, else Word's usual id
            // when it names a style of that kind.
            let fallback = if kind == StyleType::Paragraph {
                "Normal"
            } else {
                "DefaultParagraphFont"
            };
            let base = self
                .styles
                .get_default(kind)
                .or_else(|| {
                    self.styles
                        .get_by_id(fallback)
                        .filter(|style| style.style_type == kind)
                })
                .map(|style| style.style_id.clone());
            // Word's built-in definitions: comment text is 10 pt on single
            // lines, the comment mark 8 pt, both kept out of the style gallery
            // until used.
            let mut builder = if kind == StyleType::Paragraph {
                crate::StyleBuilder::paragraph(id, built_in)
                    .paragraph_properties(oxoffice_docx_oxml::properties::CT_PPr {
                        line_spacing: Some(crate::Twips(240)),
                        line_rule: Some("auto".to_owned()),
                        ..Default::default()
                    })
                    .size(10.0)
            } else {
                crate::StyleBuilder::character(id, built_in).size(8.0)
            }
            .priority(99)
            .semi_hidden(true)
            .unhide_when_used(true);
            if let Some(base) = base {
                builder = builder.based_on(&base);
            }
            self.add_style(builder)?;
            ids.push(id.to_owned());
        }
        let attributes = &mut self
            .comments
            .as_mut()
            .expect("comment model exists")
            .root_attributes;
        const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
        let namespace = |prefix: &str| {
            attributes
                .iter()
                .find(|(name, _)| name == &format!("xmlns:{prefix}"))
                .map(|(_, value)| value.as_str())
        };
        let existing = attributes.iter().position(|(name, _)| {
            name.split_once(':').is_some_and(|(prefix, local)| {
                local == "Ignorable" && namespace(prefix) == Some(MC)
            })
        });
        if let Some(index) = existing {
            let tokens = &mut attributes[index].1;
            if !tokens.split_whitespace().any(|token| token == "w14") {
                if !tokens.is_empty() {
                    tokens.push(' ');
                }
                tokens.push_str("w14");
            }
        } else {
            let prefix = attributes
                .iter()
                .find_map(|(name, uri)| {
                    name.strip_prefix("xmlns:")
                        .filter(|_| uri == MC)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| {
                    (0usize..)
                        .map(|index| {
                            if index == 0 {
                                "mc".to_owned()
                            } else {
                                format!("mc{index}")
                            }
                        })
                        .find(|prefix| namespace(prefix).is_none())
                        .expect("finite attribute list")
                });
            if namespace(&prefix).is_none() {
                attributes.push((format!("xmlns:{prefix}"), MC.to_owned()));
            }
            attributes.push((format!("{prefix}:Ignorable"), "w14".to_owned()));
        }
        if !attributes.iter().any(|(name, _)| name == "xmlns:w14") {
            attributes.push((
                "xmlns:w14".to_owned(),
                "http://schemas.microsoft.com/office/word/2010/wordml".to_owned(),
            ));
        }
        let reference = ids.pop().expect("two comment styles");
        let text = ids.pop().expect("two comment styles");
        Ok((text, reference))
    }

    /// Give the reference run that anchoring a story range wrote for comment
    /// `id` in the owner of `written` the comment reference style `style`,
    /// as Word styles a comment mark. Anchoring rewrote that owner, so its
    /// current identity is taken first.
    pub(super) fn style_written_comment_reference(
        &mut self,
        written: &crate::StoryId,
        id: i32,
        style: &str,
    ) -> Result<()> {
        let story = self
            .stories()?
            .into_iter()
            .find(|story| {
                story.kind() == written.kind()
                    && story.part_name() == written.part_name()
                    && story.owner_index() == written.owner_index()
            })
            .ok_or_else(|| Error::Other("comment story disappeared".into()))?;
        let reference = format!(
            r#"<w:r><w:rPr><w:rStyle w:val="{}"/></w:rPr><w:commentReference w:id="{id}"/></w:r>"#,
            oxoffice_core::xml::escape_attribute_value(style)
        );
        self.splice_comment_reference_run(&story, id, reference.into_bytes())
    }

    pub(super) fn ensure_comment_models(&mut self) -> Result<()> {
        self.identifiers.observe_package_graph(&self.package)?;
        if self.comments.is_none() {
            self.comments = Some(CT_Comments::new());
        }
        if self.comments_part_name.is_none() {
            self.comments_part_name = Some(
                self.identifiers
                    .reserve_preferred_part_name(DEFAULT_COMMENTS_PART)?,
            );
            self.comments_owned = true;
        }
        if self.comments_extended.is_none() {
            self.comments_extended = Some(CT_CommentsEx::new());
        }
        if self.comments_extended_part_name.is_none() {
            self.comments_extended_part_name = Some(
                self.identifiers
                    .reserve_preferred_part_name(DEFAULT_COMMENTS_EXTENDED_PART)?,
            );
            self.comments_extended_owned = true;
        }
        Ok(())
    }

    pub(super) fn ensure_comment_relationships(&mut self) -> Result<()> {
        let comments_part = self
            .comments_part_name
            .clone()
            .ok_or_else(|| Error::Other("comments part name is missing".to_owned()))?;
        let comments_extended_part = self
            .comments_extended_part_name
            .clone()
            .ok_or_else(|| Error::Other("comments-extended part name is missing".to_owned()))?;
        self.ensure_part_relationship_checked(
            &comments_part,
            oxoffice_opc::relationship::rel_types::COMMENTS,
            COMMENTS_CONTENT_TYPE,
        )
        .map_err(|error| {
            Error::Other(format!("comments relationship allocation failed: {error}"))
        })?;
        self.ensure_part_relationship_checked(
            &comments_extended_part,
            COMMENTS_EXTENDED_REL_TYPE,
            COMMENTS_EXTENDED_CONTENT_TYPE,
        )
        .map_err(|error| {
            Error::Other(format!(
                "comments-extended relationship allocation failed: {error}"
            ))
        })?;
        Ok(())
    }

    pub(super) fn remove_owned_empty_comment_parts(&mut self) {
        if self.comments.as_ref().is_some_and(|comments| {
            comments.comments.is_empty()
                && comments.extra_xml.is_empty()
                && only_authored_comment_root_attributes(&comments.root_attributes)
        }) && self.comments_owned
        {
            if let Some(part) = self.comments_part_name.take() {
                remove_owned_part(self, &part, oxoffice_opc::relationship::rel_types::COMMENTS);
            }
            self.comments = None;
            self.comments_owned = false;
        }
        // The durable ids and UTC dates parts this session made, left empty.
        for companion in [&COMMENT_IDS, &COMMENT_EXTENSIBLE] {
            if let Ok(Some((part, entries))) = self.comment_companion(companion)
                && entries.is_empty()
                && !self.identifiers.part_is_preserved(&part)
            {
                remove_owned_part(self, &part, companion.relationship);
            }
        }
        if self.comments_extended.as_ref().is_some_and(|extended| {
            extended.comments.is_empty()
                && extended.extra_xml.is_empty()
                && extended
                    .root_attributes
                    .iter()
                    .all(|(key, _)| key == "xmlns" || key.starts_with("xmlns:"))
        }) && self.comments_extended_owned
        {
            if let Some(part) = self.comments_extended_part_name.take() {
                remove_owned_part(self, &part, COMMENTS_EXTENDED_REL_TYPE);
            }
            self.comments_extended = None;
            self.comments_extended_owned = false;
        }
    }
}

fn remove_owned_part(document: &mut Document, part: &str, relationship_type: &str) {
    document.package.remove_part(part);
    document.package.remove_part_rels(part);
    document.package.content_types.remove_override(part);
    document.identifiers.retire_authored_part(part);
    let owner = document.doc_part_name.clone();
    let mut removed_relationship_ids = Vec::new();
    if let Some(relationships) = document.package.get_part_rels_mut(&owner) {
        relationships.items.retain(|relationship| {
            let targets_part = relationship.rel_type == relationship_type
                && crate::document::relationship_is_internal(relationship)
                && OpcPackage::resolve_rel_target(&owner, &relationship.target) == part;
            let remove = targets_part
                && !document
                    .identifiers
                    .relationship_is_preserved(&owner, &relationship.id);
            if remove {
                removed_relationship_ids.push(relationship.id.clone());
            }
            !remove
        });
        if relationships.items.is_empty() {
            document.package.remove_part_rels(&owner);
        }
    }
    document
        .identifiers
        .retire_authored_story_relationships(&owner, removed_relationship_ids);
}
