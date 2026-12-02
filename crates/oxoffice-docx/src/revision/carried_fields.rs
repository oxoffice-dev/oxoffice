//! Fields whose marks cross paragraphs, carried through a resolution.

use super::*;

#[derive(Default)]
struct CarriedField {
    markers: [Option<usize>; 3],
    edge_runs: [usize; 2],
    parent: Option<usize>,
    domain: usize,
    domain_end: usize,
    simple_fields: Vec<usize>,
    valid: bool,
}

type CarriedFieldSources = (Vec<CarriedField>, Vec<(usize, Option<usize>)>);

/// The coarse source events used to grow a comparison's paragraph range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FieldEvent {
    Begin,
    End,
    Owner,
}

pub(crate) fn paragraph_field_events(paragraph: &CT_P) -> Result<Vec<FieldEvent>> {
    let mut source = format!("<w:document xmlns:w=\"{WORD_NS}\"><w:body>").into_bytes();
    paragraph.to_xml(&mut quick_xml::Writer::new(&mut source))?;
    source.extend_from_slice(b"</w:body></w:document>");
    let tree = XmlTree::parse(&source)?;
    let body = tree.direct_word_child(tree.root, "body")?;
    let paragraph = tree.direct_word_child(body, "p")?;
    Ok(tree.paragraph_field_events(paragraph))
}

/// The actual paragraph source must establish carriage before its publisher may
/// leave simple/hyperlink shells outside the selected run wrappers.
pub(crate) fn validate_carried_paragraph_fields(paragraphs: &[&CT_P]) -> Result<()> {
    let mut source = format!("<w:document xmlns:w=\"{WORD_NS}\"><w:body>").into_bytes();
    for paragraph in paragraphs {
        paragraph.to_xml(&mut quick_xml::Writer::new(&mut source))?;
    }
    source.extend_from_slice(b"</w:body></w:document>");
    let tree = XmlTree::parse(&source)?;
    let body = tree.direct_word_child(tree.root, "body")?;
    let publication_frames = tree.paragraph_publication_frames(body);
    let (fields, owners) = tree.carried_field_sources()?;
    for (index, owner) in owners {
        if publication_frames[index]
            && owner.is_none_or(|index| {
                !fields[index].valid || fields[index].markers.iter().any(Option::is_none)
            })
        {
            return Err(Error::Other(
                "whole-paragraph field owner lacks a qualified complete source carrier".into(),
            ));
        }
    }
    Ok(())
}

pub(super) enum SnapshotFieldTransition {
    Keep,
    Pop(Option<usize>),
    Push(SnapshotField),
}

pub(super) fn snapshot_field_transition_from(
    current: Option<SnapshotField>,
    head: Option<usize>,
    node: SnapshotNode,
    marker: &str,
) -> SnapshotFieldTransition {
    match marker {
        "begin" => SnapshotFieldTransition::Push(SnapshotField {
            previous: head,
            domain: node.domain,
            end: node.domain_end,
            instructions: current.map_or(0, |field| field.instructions) + 1,
            result: false,
        }),
        "separate" => match current {
            Some(field) if field.domain == node.domain && !field.result => {
                SnapshotFieldTransition::Push(SnapshotField {
                    result: true,
                    instructions: field.instructions - 1,
                    ..field
                })
            }
            _ => SnapshotFieldTransition::Keep,
        },
        "end" => match current {
            Some(field) if field.domain == node.domain => {
                SnapshotFieldTransition::Pop(field.previous)
            }
            _ => SnapshotFieldTransition::Keep,
        },
        _ => SnapshotFieldTransition::Keep,
    }
}

impl<'a> XmlTree<'a> {
    fn field_marker_run(&self, index: usize) -> Option<usize> {
        let element = &self.elements[index];
        if !element.word || element.local != "fldChar" {
            return None;
        }
        element.parent.filter(|parent| {
            let parent = &self.elements[*parent];
            parent.modeled && parent.word && parent.local == "r"
        })
    }

    fn paragraph_field_events(&self, paragraph: usize) -> Vec<FieldEvent> {
        let (stories, _) = self.paragraph_source_domains();
        let mut events = Vec::new();
        for (index, element) in self.elements.iter().enumerate() {
            if stories[index] != stories[paragraph] {
                continue;
            }
            if element.parent == Some(paragraph)
                && element.modeled
                && element.word
                && matches!(element.local.as_str(), "fldSimple" | "hyperlink")
            {
                events.push(FieldEvent::Owner);
            } else if self.field_marker_run(index).is_some() {
                match element.field_marker.as_deref() {
                    Some("begin") => events.push(FieldEvent::Begin),
                    Some("end") => events.push(FieldEvent::End),
                    _ => {}
                }
            }
        }
        events
    }

    /// Inventory actual qualified marker occurrences once. Inline owners can
    /// establish marker domains inside the same structural paragraph domain.
    fn carried_field_sources(&self) -> Result<CarriedFieldSources> {
        let count = self.elements.len();
        let (stories, mut domain_ends) = self.paragraph_source_domains();
        let mut domains = vec![None; count];
        let mut fields = Vec::<CarriedField>::new();
        let mut story_fields = HashMap::<usize, Vec<usize>>::new();
        let mut owners = Vec::new();
        for (index, element) in self.elements.iter().enumerate() {
            domains[index] = if element.modeled && element.word && element.local == "p" {
                stories[index]
            } else {
                element.parent.and_then(|parent| domains[parent])
            };
            let Some(story) = stories[index] else {
                continue;
            };
            let active = story_fields.entry(story).or_default();
            while active
                .last()
                .is_some_and(|field| fields[*field].domain_end <= element.start)
            {
                fields[active.pop().expect("active field")].valid = false;
            }
            if element.modeled
                && element.word
                && matches!(element.local.as_str(), "fldSimple" | "hyperlink")
            {
                let owner = active.last().copied();
                owners.push((index, owner));
                if element.local == "fldSimple"
                    && let Some(owner) = owner
                {
                    fields[owner].simple_fields.push(index);
                }
                domains[index] = Some(index);
                domain_ends.insert(index, element.end);
            } else if element.modeled
                && element.word
                && element.local == "sdtContent"
                && inline_field_control_owner(&self.elements, index)
            {
                domains[index] = Some(index);
                domain_ends.insert(index, element.end);
            }
            let Some(run) = self.field_marker_run(index) else {
                continue;
            };
            let Some(domain) = domains[run] else {
                continue;
            };
            match element.field_marker.as_deref() {
                Some("begin") => {
                    let field = fields.len();
                    fields.push(CarriedField {
                        markers: [Some(index), None, None],
                        edge_runs: [run, run],
                        parent: active.last().copied(),
                        domain,
                        domain_end: domain_ends[&domain],
                        simple_fields: Vec::new(),
                        valid: true,
                    });
                    active.push(field);
                }
                Some("separate") => {
                    if let Some(field) = active.last().copied()
                        && fields[field].domain == domain
                        && fields[field].markers[1].replace(index).is_some()
                    {
                        fields[field].valid = false;
                    }
                }
                Some("end") => {
                    if let Some(field) = active.last().copied() {
                        if fields[field].domain == domain {
                            fields[field].markers[2] = Some(index);
                            fields[field].edge_runs[1] = run;
                            active.pop();
                        } else {
                            for field in active.drain(..) {
                                fields[field].valid = false;
                            }
                        }
                    }
                }
                _ => {
                    for field in active.drain(..) {
                        fields[field].valid = false;
                    }
                }
            }
        }
        for active in story_fields.values() {
            for field in active {
                fields[*field].valid = false;
            }
        }
        for field in &mut fields {
            field.valid &= field.markers.iter().all(Option::is_some);
        }
        for index in 0..fields.len() {
            if let Some(parent) = fields[index].parent
                && !fields[parent].valid
            {
                fields[index].valid = false;
            }
        }
        Ok((fields, owners))
    }

    pub(super) fn carried_simple_field_retirements(
        &self,
        state: &RenderState<'_>,
    ) -> Result<HashSet<usize>> {
        let (fields, _) = self.carried_field_sources()?;
        let mut has_simple = fields
            .iter()
            .map(|field| !field.simple_fields.is_empty())
            .collect::<Vec<_>>();
        for index in (0..fields.len()).rev() {
            if has_simple[index]
                && let Some(parent) = fields[index].parent
            {
                has_simple[parent] = true;
            }
        }
        let mut watched = vec![false; fields.len()];
        for (index, field) in fields.iter().enumerate() {
            watched[index] = field.valid
                && field.markers.iter().all(Option::is_some)
                && (has_simple[index] || field.parent.is_some_and(|parent| watched[parent]));
        }
        let mut removed = vec![false; self.elements.len()];
        let mut unclaimed_gaps = vec![false; self.elements.len() + 1];
        for element in &self.elements {
            if element.modeled
                && element.word
                && matches!(
                    element.local.as_str(),
                    "p" | "fldSimple" | "hyperlink" | "sdtContent"
                )
            {
                let mut cursor = element.open_end;
                for child in &element.children {
                    let current = &self.elements[*child];
                    unclaimed_gaps[*child] = !self.source[cursor..current.start]
                        .iter()
                        .all(u8::is_ascii_whitespace);
                    cursor = current.end;
                }
                let end = self
                    .elements
                    .partition_point(|child| child.start < element.end);
                unclaimed_gaps[end] |= !self.source[cursor..element.close_start]
                    .iter()
                    .all(u8::is_ascii_whitespace);
            }
        }
        let mut bad = Vec::with_capacity(self.elements.len() + 1);
        bad.push(0usize);
        for (index, element) in self.elements.iter().enumerate() {
            removed[index] = element.parent.is_some_and(|parent| removed[parent])
                || element.revision.as_ref().is_some_and(|metadata| {
                    state.chosen(index, metadata)
                        && removes_content(state.resolution, metadata.kind)
                })
                || self
                    .selected_owner_markers(index, state)
                    .iter()
                    .any(|marker| {
                        removes_content(
                            state.resolution,
                            self.elements[*marker]
                                .revision
                                .as_ref()
                                .expect("actual marker")
                                .kind,
                        )
                    });
            let unselected_revision = element
                .revision
                .as_ref()
                .is_some_and(|metadata| !state.chosen(index, metadata));
            let live_run =
                element.modeled && element.word && element.local == "r" && !removed[index];
            let unclaimed = !removed[index]
                && !element.modeled
                && element.parent.is_some_and(|parent| {
                    let parent = &self.elements[parent];
                    parent.modeled
                        && parent.word
                        && matches!(
                            parent.local.as_str(),
                            "p" | "fldSimple" | "hyperlink" | "sdtContent"
                        )
                        && !(element.word
                            && element.local == "fldData"
                            && parent.local == "fldSimple")
                });
            bad.push(
                bad[index]
                    .checked_add(usize::from(
                        unselected_revision
                            || live_run
                            || unclaimed
                            || unclaimed_gaps[index] && !removed[index],
                    ))
                    .ok_or_else(|| Error::Other("carrier source budget overflow".into()))?,
            );
        }
        // One bottom-up source-material proof per actual XML owner. Prefix
        // budgets separately cover the physical cross-paragraph carrier interval.
        let mut surviving_material = bad
            .windows(2)
            .map(|pair| pair[0] != pair[1])
            .collect::<Vec<_>>();
        for index in (0..self.elements.len()).rev() {
            if surviving_material[index]
                && let Some(parent) = self.elements[index].parent
            {
                surviving_material[parent] = true;
            }
        }
        let mut retiring = HashSet::new();
        let mut removes_field = vec![false; fields.len()];
        for (index, field) in fields.iter().enumerate() {
            if !watched[index] {
                continue;
            }
            let markers = field
                .markers
                .map(|marker| marker.expect("proved complete carrier"));
            let survival = markers.map(|marker| !removed[marker]);
            if survival == [true; 3] {
                continue;
            }
            let end = self
                .elements
                .partition_point(|element| element.start < self.elements[field.edge_runs[1]].end);
            if survival != [false; 3]
                || bad[end] != bad[field.edge_runs[0]]
                || field
                    .simple_fields
                    .iter()
                    .any(|simple| surviving_material[*simple])
            {
                return Err(Error::Other(format!(
                    "selected revision would break complete field carriage at byte {} or leave surviving payload",
                    self.elements[markers[0]].start
                )));
            }
            removes_field[index] = true;
        }
        for (index, field) in fields.iter().enumerate() {
            if field.parent.is_some_and(|parent| removes_field[parent]) {
                removes_field[index] = true;
            }
            if removes_field[index] {
                retiring.extend(field.simple_fields.iter().copied());
            }
        }
        Ok(retiring)
    }
}
