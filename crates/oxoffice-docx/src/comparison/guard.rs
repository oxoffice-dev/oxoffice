//! The guard projection: what both inputs hold, read independently of the engine.

use super::*;

impl GuardField {
    fn of(field: &oxoffice_docx_oxml::text::Field) -> Self {
        Self {
            graphs: Vec::new(),
            instruction: field.effective_instruction(),
            complex: field.is_complex(),
            cached: field.cached_result.clone(),
            dirty: field.dirty,
            locked: field.locked(),
            legacy: field.legacy_form.clone(),
            // Runs of one format read as one: a result a redline holds as the
            // text kept and the text added is the one the edited version holds.
            segments: field.effective_display_field_segments().into_iter().fold(
                Vec::<(String, Option<_>)>::new(),
                |mut segments, (text, properties, _)| {
                    match segments.last_mut() {
                        Some((last, last_properties))
                            if *last_properties == properties.cloned() =>
                        {
                            last.push_str(&text);
                        }
                        _ => segments.push((text.into_owned(), properties.cloned())),
                    }
                    segments
                },
            ),
            instruction_fields: field
                .nested_fields_in_source_order()
                .into_iter()
                .map(Self::of)
                .collect(),
            result_fields: field
                .cached_fields_in_source_order()
                .into_iter()
                .map(Self::of)
                .collect(),
        }
    }
}

impl PartialEq for GuardItem {
    fn eq(&self, other: &Self) -> bool {
        self.content == other.content
            && self.hosts == other.hosts
            && self.fields == other.fields
            && self.content_metadata == other.content_metadata
    }
}

struct GuardProjection<'a> {
    document: &'a Document,
    owner: &'a str,
    options: &'a ComparisonOptions,
    sources: &'a SourceSnapshots,
    hosts: Vec<GuardHost>,
    fields: Vec<GuardField>,
    field_keys: Vec<(usize, Vec<usize>, usize)>,
}

impl GuardProjection<'_> {
    fn paragraph(&mut self, original: &CT_P, projected: &mut CT_P) -> Result<()> {
        for boundary in 0..=original.runs.len() {
            for (index, (_, _, _, control)) in original
                .content_controls
                .iter()
                .enumerate()
                .filter(|(_, (at, _, _, _))| *at == boundary)
            {
                self.control(control, &mut projected.content_controls[index].3)?;
            }
            if let Some(run) = original.runs.get(boundary) {
                self.run(run, &mut projected.runs[boundary])?;
            }
        }
        for link in &mut projected.hyperlinks {
            if let Some(id) = &mut link.rel_id {
                normalize_relationship_id(id, self.document, self.owner)?;
            }
        }
        Ok(())
    }

    fn body(&mut self, original: &BodyContent, projected: &mut BodyContent) -> Result<()> {
        match (original, projected) {
            (BodyContent::Paragraph(left), BodyContent::Paragraph(right)) => {
                self.paragraph(left, right)
            }
            (BodyContent::Table(left), BodyContent::Table(right)) => self.table(left, right),
            (BodyContent::ContentControl(left), BodyContent::ContentControl(right)) => {
                self.control(left, right)
            }
            (BodyContent::RawXml(_), BodyContent::RawXml(_)) => Ok(()),
            _ => Err(Error::Other("guard body clone changed kind".into())),
        }
    }

    fn table(&mut self, original: &CT_Tbl, projected: &mut CT_Tbl) -> Result<()> {
        for boundary in 0..=original.rows.len() {
            for (index, (_, _, control)) in original
                .content_controls
                .iter()
                .enumerate()
                .filter(|(_, (at, _, _))| *at == boundary)
            {
                self.control(control, &mut projected.content_controls[index].2)?;
            }
            if let Some(row) = original.rows.get(boundary) {
                self.row(row, &mut projected.rows[boundary])?;
            }
        }
        Ok(())
    }

    fn row(&mut self, original: &CT_Row, projected: &mut CT_Row) -> Result<()> {
        for boundary in 0..=original.cells.len() {
            for (index, (_, _, control)) in original
                .content_controls
                .iter()
                .enumerate()
                .filter(|(_, (at, _, _))| *at == boundary)
            {
                self.control(control, &mut projected.content_controls[index].2)?;
            }
            if let Some(cell) = original.cells.get(boundary) {
                self.cell(cell, &mut projected.cells[boundary])?;
            }
        }
        Ok(())
    }

    fn cell(&mut self, original: &CT_Tc, projected: &mut CT_Tc) -> Result<()> {
        for (left, right) in original.content.iter().zip(&mut projected.content) {
            match (left, right) {
                (CellContent::Paragraph(left), CellContent::Paragraph(right)) => {
                    self.paragraph(left, right)?
                }
                (CellContent::Table(left), CellContent::Table(right)) => self.table(left, right)?,
                (CellContent::ContentControl(left), CellContent::ContentControl(right)) => {
                    self.control(left, right)?
                }
                _ => return Err(Error::Other("guard cell clone changed kind".into())),
            }
        }
        Ok(())
    }

    fn control(&mut self, original: &CT_Sdt, projected: &mut CT_Sdt) -> Result<()> {
        for (left, right) in original.content.iter().zip(&mut projected.content) {
            match (left, right) {
                (SdtContent::Paragraph(left), SdtContent::Paragraph(right)) => {
                    self.paragraph(left, right)?
                }
                (SdtContent::Table(left), SdtContent::Table(right)) => self.table(left, right)?,
                (SdtContent::Row(left), SdtContent::Row(right)) => self.row(left, right)?,
                (SdtContent::Cell(left), SdtContent::Cell(right)) => self.cell(left, right)?,
                (SdtContent::Run(left), SdtContent::Run(right)) => self.run(left, right)?,
                (SdtContent::ContentControl(left), SdtContent::ContentControl(right)) => {
                    self.control(left, right)?
                }
                (SdtContent::RawXml(_), SdtContent::RawXml(_)) => {}
                _ => return Err(Error::Other("guard control clone changed kind".into())),
            }
        }
        Ok(())
    }

    fn host(
        &mut self,
        source: &RunSource,
        span: Range<usize>,
        typed: bool,
        drawing: Option<&oxoffice_docx_oxml::drawing::CT_Drawing>,
    ) -> Result<Option<GuardHost>> {
        let actual = &source.scoped[span.clone()];
        let mut reader = Reader::from_str(actual);
        if !matches!(reader.read_event(), Ok(Event::Start(_) | Event::Empty(_))) {
            return Ok(None);
        }
        let closed = source_child(&source.scoped, span)?;
        let boxes = policy_textbox_intervals(&closed)?;
        if boxes.is_empty() {
            return Ok(None);
        }
        let added = element_opening(&closed)?
            .0
            .checked_sub(element_opening(actual)?.0)
            .ok_or_else(|| Error::Other("guard source closure changed its opening".into()))?;
        if closed[element_opening(&closed)?.0..] != actual[element_opening(actual)?.0..] {
            return Err(Error::Other(
                "guard source closure changed descendant bytes".into(),
            ));
        }
        // The other copies of a box (an alternate content's fallback) are
        // read as bodies too, so that two writings of one copy compare alike.
        let admitted = boxes
            .iter()
            .map(|(span, ..)| span.clone())
            .collect::<Vec<_>>();
        let copies = text_box_copies(&closed, &admitted)?;
        let piece = |range: Range<usize>| {
            let mut piece = String::new();
            let mut cursor = range.start;
            for (inner, _) in &copies {
                let inner = inner.start - added..inner.end - added;
                if range.start <= inner.start && inner.end <= range.end {
                    piece.push_str(&actual[cursor..inner.start]);
                    cursor = inner.end;
                }
            }
            piece.push_str(&actual[cursor..range.end]);
            piece
        };
        let mut outside = Vec::new();
        let mut bodies = Vec::new();
        let mut cursor = 0;
        // Every box of a drawing (one box, or the boxes of a group) is read
        // as a body; the drawing around them is compared once.
        let drawing_span = if drawing.is_some() {
            let span = boxes[0].3.clone();
            if span.is_none() || boxes.iter().any(|(.., drawing)| *drawing != span) {
                return Err(Error::Other(
                    "selected modeled drawing has ambiguous body source".into(),
                ));
            }
            span
        } else {
            None
        };
        for (box_span, bindings, _, _) in boxes {
            let box_xml = &closed[box_span.clone()];
            let inner = element_inner_range_any_prefix(box_xml, "txbxContent")?;
            let start = box_span.start + inner.start - added;
            let end = box_span.start + inner.end - added;
            if !typed && drawing.is_none() {
                outside.push(piece(cursor..start));
            }
            if typed {
                let box_start = box_span.start - added;
                let box_end = box_span.end - added;
                outside.push(piece(box_start..start));
                outside.push(piece(end..box_end));
            }
            let inner_xml = &actual[start..end];
            let model = story_document(inner_xml, &bindings)?;
            bodies.push(guard_source_body(
                &model,
                inner_xml,
                &bindings,
                self.document,
                self.owner,
                self.options,
            )?);
            cursor = end;
        }
        if !typed && drawing.is_none() {
            outside.push(piece(cursor..actual.len()));
        }
        if let Some(span) = drawing_span {
            let start = span.start - added;
            let end = span.end - added;
            let inner = element_inner_range_any_prefix(&actual[start..end], "drawing")?;
            outside.push(piece(0..start + inner.start));
            outside.push(piece(start + inner.end..actual.len()));
        }
        for (inner, bindings) in &copies {
            let inner_xml = &closed[inner.clone()];
            let model = story_document(inner_xml, bindings)?;
            bodies.push(guard_source_body(
                &model,
                inner_xml,
                bindings,
                self.document,
                self.owner,
                self.options,
            )?);
        }
        let drawing = drawing
            .map(|drawing| -> Result<_> {
                let mut drawing = drawing_signature(drawing);
                normalize_drawing_identity(&mut drawing, self.document, self.owner)?;
                if let Some(shape) = drawing
                    .anchor
                    .as_mut()
                    .and_then(|anchor| anchor.shape.as_mut())
                {
                    shape.text_body = None;
                    shape.text.clear();
                    shape.source_text_box_owner = None;
                }
                Ok(drawing)
            })
            .transpose()?;
        let outside = outside
            .into_iter()
            .map(|raw| String::from_utf8(without_drawing_ids(raw.as_bytes())).unwrap_or(raw))
            .collect();
        Ok(Some(GuardHost {
            outside,
            bodies,
            drawing,
        }))
    }

    fn run(&mut self, original: &CT_R, projected: &mut CT_R) -> Result<()> {
        if !self.options.ignore_fields {
            for content in &original.content {
                if let RunContent::Field(field) = content {
                    fn keys(
                        field: &oxoffice_docx_oxml::text::Field,
                        root: usize,
                        path: Vec<usize>,
                        output: &mut Vec<(usize, Vec<usize>, usize)>,
                    ) {
                        output.push((
                            root,
                            path.clone(),
                            std::ptr::from_ref::<oxoffice_docx_oxml::text::Field>(field) as usize,
                        ));
                        for (slot, child) in field
                            .cached_fields_in_source_order()
                            .into_iter()
                            .enumerate()
                        {
                            let mut child_path = path.clone();
                            child_path.push(slot);
                            keys(child, root, child_path, output);
                        }
                    }
                    fn graph_identity(
                        identity: &mut GuardField,
                        field: &oxoffice_docx_oxml::text::Field,
                        sources: &SourceSnapshots,
                        document: &Document,
                        owner: &str,
                    ) -> Result<()> {
                        let key =
                            std::ptr::from_ref::<oxoffice_docx_oxml::text::Field>(field) as usize;
                        if let Some(graphs) = sources.field_graphs.get(&key) {
                            identity.graphs = graphs.clone();
                            for (_, id) in &mut identity.graphs {
                                normalize_relationship_id(id, document, owner)?;
                            }
                        }
                        for (identity, child) in identity
                            .instruction_fields
                            .iter_mut()
                            .zip(field.nested_fields_in_source_order())
                        {
                            graph_identity(identity, child, sources, document, owner)?;
                        }
                        for (identity, child) in identity
                            .result_fields
                            .iter_mut()
                            .zip(field.cached_fields_in_source_order())
                        {
                            graph_identity(identity, child, sources, document, owner)?;
                        }
                        Ok(())
                    }
                    let root = self.fields.len();
                    let mut identity = GuardField::of(field);
                    graph_identity(
                        &mut identity,
                        field,
                        self.sources,
                        self.document,
                        self.owner,
                    )?;
                    self.fields.push(identity);
                    keys(field, root, Vec::new(), &mut self.field_keys);
                }
            }
        }
        let Some(source) = self.sources.runs.get(&(original as *const CT_R as usize)) else {
            return Ok(());
        };
        let mut slots = Vec::new();
        for (ordinal, slot) in source.raw_slots.iter().enumerate() {
            if let Some((span, _, _)) = slot {
                slots.push((span.start, RunHostRole::Raw(ordinal, ordinal), span.clone()));
            }
        }
        for (ordinal, slot) in source.typed_slots.iter().enumerate() {
            if let Some(span) = slot {
                slots.push((
                    span.start,
                    RunHostRole::Typed(ordinal, ordinal),
                    span.clone(),
                ));
            }
        }
        slots.sort_by_key(|(start, _, _)| *start);
        for (_, role, span) in slots {
            match role {
                RunHostRole::Raw(local, _) => {
                    // A selected modeled compatibility drawing is represented
                    // once by its physical raw slot, never again by alt_drawings.
                    let alternate = CT_R::raw_child_has_alternate_content_drawing(
                        original.extra_xml_positions[local],
                    );
                    let selected = if alternate {
                        let index = original.extra_xml_positions[..local]
                            .iter()
                            .filter(|encoded| {
                                CT_R::raw_child_has_alternate_content_drawing(**encoded)
                            })
                            .count();
                        let selected = original.alt_drawings.get(index);
                        let modeled_box = selected.is_some_and(|drawing| {
                            drawing
                                .anchor
                                .as_ref()
                                .and_then(|anchor| anchor.shape.as_ref())
                                .or_else(|| {
                                    drawing
                                        .inline
                                        .as_ref()
                                        .and_then(|inline| inline.shape.as_ref())
                                })
                                .is_some_and(|shape| shape.text_body.is_some())
                        });
                        // An inline frame is read from its bytes outside the
                        // box: its model leaves out the wrap distances. So is
                        // a drawing whose model holds no box, as a group of
                        // boxes: each box is read from its source.
                        selected.filter(|drawing| modeled_box && drawing.anchor.is_some())
                    } else {
                        None
                    };
                    if let Some(identity) = self.host(source, span, false, selected)? {
                        projected.extra_xml[local].clear();
                        self.hosts.push(identity);
                    }
                }
                RunHostRole::Typed(local, _) => {
                    let Some(RunContent::Drawing(drawing)) = original.content.get(local) else {
                        continue;
                    };
                    let holds_box = |shape: Option<&oxoffice_docx_oxml::drawing::CT_Shape>| {
                        shape.is_some_and(|shape| {
                            shape.text_body.is_some() || !shape.text.is_empty()
                        })
                    };
                    let anchored = holds_box(
                        drawing
                            .anchor
                            .as_ref()
                            .and_then(|anchor| anchor.shape.as_ref()),
                    );
                    if !anchored
                        && !holds_box(
                            drawing
                                .inline
                                .as_ref()
                                .and_then(|inline| inline.shape.as_ref()),
                        )
                    {
                        continue;
                    }
                    // An inline frame is read from its bytes outside the box,
                    // as an alternate content's: its model leaves out the
                    // wrap distances, and its raw bytes hold the box.
                    let Some(identity) = self.host(source, span, anchored, None)? else {
                        continue;
                    };
                    let RunContent::Drawing(drawing) = &mut projected.content[local] else {
                        unreachable!()
                    };
                    if let Some(shape) = drawing
                        .anchor
                        .as_mut()
                        .and_then(|anchor| anchor.shape.as_mut())
                    {
                        shape.text_body = None;
                        shape.text.clear();
                        shape.source_text_box_owner = None;
                    }
                    if let Some(inline) = drawing.inline.as_mut() {
                        inline.raw_xml = None;
                        if let Some(shape) = inline.shape.as_mut() {
                            shape.text_body = None;
                            shape.text.clear();
                            shape.source_text_box_owner = None;
                        }
                    }
                    self.hosts.push(identity);
                }
            }
        }
        Ok(())
    }
}

/// The inner range and scope of each `txbxContent` of `host` outside the
/// `admitted` boxes and outside one another: the copies an alternate
/// content's fallback holds of its boxes.
fn text_box_copies(
    host: &str,
    admitted: &[Range<usize>],
) -> Result<Vec<(Range<usize>, NamespaceBindings)>> {
    let mut reader = NsReader::from_str(host);
    let mut copies: Vec<(Range<usize>, NamespaceBindings)> = Vec::new();
    let mut open: Option<(usize, NamespaceBindings, usize)> = None;
    let mut depth = 0usize;
    loop {
        let before = reader.buffer_position() as usize;
        let (namespace, event) = reader
            .read_resolved_event()
            .map_err(|error| Error::Other(error.to_string()))?;
        let text_box =
            matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == W_NS.as_bytes());
        match event {
            Event::Start(element) => {
                depth += 1;
                if open.is_none()
                    && text_box
                    && element.local_name().as_ref() == b"txbxContent"
                    && !admitted.iter().any(|span| span.contains(&before))
                {
                    let start = reader.buffer_position() as usize;
                    open = Some((start, resolved_source_bindings(&reader)?, depth));
                }
            }
            Event::End(_) => {
                if let Some((start, bindings, at)) = open.take() {
                    if at == depth {
                        copies.push((start..before, bindings));
                    } else {
                        open = Some((start, bindings, at));
                    }
                }
                depth -= 1;
            }
            Event::Eof => return Ok(copies),
            _ => {}
        }
    }
}

fn guard_source_body(
    model: &CT_Document,
    source: &str,
    bindings: &[(String, String)],
    document: &Document,
    owner: &str,
    options: &ComparisonOptions,
) -> Result<Vec<GuardItem>> {
    guard_source_body_at(
        model, source, bindings, document, owner, options, owner, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn guard_source_body_at(
    model: &CT_Document,
    source: &str,
    bindings: &[(String, String)],
    document: &Document,
    owner: &str,
    options: &ComparisonOptions,
    location: &str,
    coordinates: Option<SourceCoordinates>,
) -> Result<Vec<GuardItem>> {
    let ordinary_part = coordinates.is_some();
    let part = document.package.get_part(owner);
    let mut placement = coordinates.or_else(|| {
        let part = part?;
        let start = (source.as_ptr() as usize).checked_sub(part.as_ptr() as usize)?;
        start
            .checked_add(source.len())
            .is_some_and(|end| end <= part.len())
            .then_some((start, Vec::new()))
    });
    // A container holding nothing reads as holding one empty paragraph, as
    // the comparison reads it, so that the empty version and the one the
    // resolution gives back with that paragraph read alike.
    let filled = filled_empty_containers(model, source, bindings)?;
    let filled_model;
    let (model, source) = match &filled {
        Some((filled, edits)) => {
            if let Some((base, projection)) = &mut placement {
                *projection = projection_with_edits(*base, std::mem::take(projection), edits);
            }
            filled_model = story_document(filled, bindings)?;
            (&filled_model, filled.as_str())
        }
        None => (model, source),
    };
    let spans = story_content_spans(source, bindings)?;
    let mut snapshots = SourceSnapshots {
        guard_graphs: true,
        story: location.to_owned(),
        ..SourceSnapshots::default()
    };
    if let Some(part) = part {
        snapshots.part_hash = Some(Sha256::digest(part).into());
        snapshots.part_len = Some(part.len());
        if let Some((base, projection)) = placement {
            snapshots.part_base = Some(base);
            snapshots.part_projection = projection;
        }
    }
    snapshots.body(model, (source, &spans, bindings), &HeldRevisions::default())?;
    let mut cleaned = model.clone();
    // The snapshots refer to the still-live, source-faithful model. Only its
    // explicitly corresponding analysis clone receives canonical graph values.
    normalize_relationship_identities(&mut cleaned, document, owner)?;
    let mut identities = Vec::new();
    let mut state = GuardProjection {
        document,
        owner,
        options,
        sources: &snapshots,
        hosts: Vec::new(),
        fields: Vec::new(),
        field_keys: Vec::new(),
    };
    let mut inspection = cleaned.clone();
    for (original, projected) in model.body.content.iter().zip(&mut inspection.body.content) {
        state.body(original, projected)?;
        let metadata = SourceMetadata::body(original, &snapshots, options)?;
        let observations = std::mem::take(&mut state.field_keys)
            .into_iter()
            .filter_map(|(field_index, result_path, key)| {
                snapshots
                    .field_occurrences
                    .get(&key)
                    .cloned()
                    .map(|occurrence| {
                        let metadata_record = metadata
                            .field_records
                            .get(&key)
                            .copied()
                            .unwrap_or((0, 1, None));
                        GuardFieldObservation {
                            field_index,
                            result_path,
                            occurrence,
                            metadata_record,
                        }
                    })
            })
            .collect::<Vec<_>>();
        identities.push((
            std::mem::take(&mut state.hosts),
            std::mem::take(&mut state.fields),
            metadata.facts,
            observations,
        ));
    }
    // A run holding a text box is read without its box: the host carries
    // each copy of the box as a body, so that the box compares as a story.
    cleaned = inspection;
    let projection = if ordinary_part {
        coalesced_postcondition_body
    } else {
        postcondition_body
    };
    let content = project_source_body(&cleaned, source, bindings, options, projection)?;
    Ok(content
        .into_iter()
        .enumerate()
        .map(|(index, content)| {
            let (hosts, fields, content_metadata, field_observations) = identities
                .get_mut(index)
                .map(std::mem::take)
                .unwrap_or_default();
            GuardItem {
                content,
                hosts,
                fields,
                content_metadata,
                field_observations,
            }
        })
        .collect())
}

/// A story read with pieces replaced, and each piece: its range in the
/// story read and the length written in its place.
type FilledSource = (String, Vec<(Range<usize>, usize)>);

/// `source`, a story read in `bindings` and modeled as `model`, with one
/// empty paragraph in each container it holds that holds nothing: the
/// story itself (see `holds_block`), a text box, or a block content control
/// (one in the story, a cell, a text box or another block control). `None`
/// when no container is empty.
fn filled_empty_containers(
    model: &CT_Document,
    source: &str,
    bindings: &[(String, String)],
) -> Result<Option<FilledSource>> {
    if !holds_block(model) {
        let (filled, at) = with_empty_paragraph(source, bindings)?;
        let written = filled.len() - source.len();
        return Ok(Some((filled, vec![(at..at, written)])));
    }
    // Most stories hold neither a content control nor a text box.
    if !source.contains("sdtContent") && !source.contains("txbxContent") {
        return Ok(None);
    }
    // Each open element: whether its children are blocks, whether it is a
    // block control, and for a text box or a block control's content,
    // whether it holds an element yet.
    struct Open {
        blocks: bool,
        block_control: bool,
        content: Option<bool>,
        name: Vec<u8>,
    }
    let (wrapped, offset) = story_wrapper(source, bindings)?;
    let mut reader = NsReader::from_reader(wrapped.as_slice());
    reader.config_mut().trim_text(false);
    let mut open: Vec<Open> = Vec::new();
    let mut pieces = Vec::new();
    let paragraph = |name: &[u8]| -> Result<String> {
        let name = std::str::from_utf8(name).map_err(utf8_error)?;
        Ok(match name.split_once(':') {
            Some((prefix, _)) => format!("<{prefix}:p/>"),
            None => "<p/>".to_owned(),
        })
    };
    let mut buffer = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let (namespace, event) = reader
            .read_resolved_event_into(&mut buffer)
            .map_err(|error| Error::Other(format!("comparison XML scan failed: {error}")))?;
        let word = matches!(
            namespace,
            ResolveResult::Bound(Namespace(uri)) if uri == W_NS.as_bytes()
        );
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let parent_blocks = open.last().is_some_and(|parent| parent.blocks);
                let in_block_control = open.last().is_some_and(|parent| parent.block_control);
                if let Some(parent) = open.last_mut()
                    && let Some(holds) = &mut parent.content
                {
                    *holds = true;
                }
                let local = element.local_name();
                let content = word
                    && (in_block_control && local.as_ref() == b"sdtContent"
                        || local.as_ref() == b"txbxContent");
                if matches!(event, Event::Start(_)) {
                    open.push(Open {
                        blocks: open.len() == 1 || content || (word && local.as_ref() == b"tc"),
                        block_control: word && parent_blocks && local.as_ref() == b"sdt",
                        content: content.then_some(false),
                        name: element.name().as_ref().to_vec(),
                    });
                } else if content {
                    // Written self-closing, or `<x></x>`, which the reader
                    // reads alike.
                    let range = before - offset..after - offset;
                    let written = oxoffice_core::xml_element::append_content(
                        &source[range.clone()],
                        &paragraph(element.name().as_ref())?,
                    )?;
                    pieces.push((range, written));
                }
            }
            Event::End(_) => {
                if let Some(closed) = open.pop()
                    && closed.content == Some(false)
                {
                    let at = before - offset;
                    pieces.push((at..at, paragraph(&closed.name)?));
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    if pieces.is_empty() {
        return Ok(None);
    }
    let mut filled = String::with_capacity(source.len() + pieces.len() * 16);
    let mut cursor = 0;
    let mut edits = Vec::with_capacity(pieces.len());
    for (range, written) in pieces {
        filled.push_str(&source[cursor..range.start]);
        filled.push_str(&written);
        cursor = range.end;
        edits.push((range, written.len()));
    }
    filled.push_str(&source[cursor..]);
    Ok(Some((filled, edits)))
}

/// `projection`, the part ranges a story read at `base` maps to the ranges
/// it reads, with the `edits` of [`filled_empty_containers`] (ranges in the
/// story read, each with the length written in its place) read after it.
fn projection_with_edits(
    base: usize,
    projection: Vec<(Range<usize>, Range<usize>)>,
    edits: &[(Range<usize>, usize)],
) -> Vec<(Range<usize>, Range<usize>)> {
    let growth = |position: usize| {
        edits
            .iter()
            .filter(|(range, _)| base + range.end <= position)
            .map(|(range, written)| written - range.len())
            .sum::<usize>()
    };
    let mut shifted = projection
        .into_iter()
        .map(|(physical, projected)| {
            let by = growth(projected.start);
            (physical, projected.start + by..projected.end + by)
        })
        .collect::<Vec<_>>();
    let mut grown = 0;
    for (range, written) in edits {
        let start = base + range.start + grown;
        shifted.push((base + range.start..base + range.end, start..start + written));
        grown += written - range.len();
    }
    shifted
}

pub(super) fn guard_mask_coordinates(
    original: &str,
    masked: &str,
    prefix: &str,
    marker: &str,
) -> Result<Vec<(Range<usize>, Range<usize>)>> {
    let original = text_box_host_spans(original, &text_box_spans(original, prefix)?)?;
    let masked = private_text_box_host_spans(masked, prefix, marker)?;
    if original.len() != masked.len() {
        return Err(Error::Other(
            "ignored host coordinate projection lost an actual owner".into(),
        ));
    }
    Ok(original.into_iter().zip(masked).collect())
}

pub(super) fn guard_story_part(
    document: &Document,
    owner: &str,
    xml: &[u8],
    kind: ComparisonStoryKind,
    options: &ComparisonOptions,
    marker: Option<&str>,
) -> Result<Vec<GuardItem>> {
    Ok(
        guard_story_owners(document, owner, xml, kind, options, marker, false)?
            .into_iter()
            .flatten()
            .collect(),
    )
}

pub(super) fn guard_story_owners(
    document: &Document,
    owner: &str,
    xml: &[u8],
    kind: ComparisonStoryKind,
    options: &ComparisonOptions,
    marker: Option<&str>,
    note_id_locations: bool,
) -> Result<Vec<Vec<GuardItem>>> {
    let source = std::str::from_utf8(xml).map_err(utf8_error)?;
    let masked;
    let original_source = source;
    let mut coordinates = Vec::new();
    let source = if story_ignored(options, ComparisonStoryKind::TextBox) {
        let prefix = root_prefix(source, kind.root_local())?;
        masked = mask_text_box_subtrees(
            source,
            &prefix,
            marker.ok_or_else(|| Error::Other("missing guard textbox marker".into()))?,
            &[],
        )?
        .0;
        coordinates = guard_mask_coordinates(
            original_source,
            &masked,
            &prefix,
            marker.ok_or_else(|| Error::Other("missing ignored host coordinate marker".into()))?,
        )?;
        masked.as_str()
    } else {
        source
    };
    let root = root_inner_range(source, kind.root_local())?;
    let root_bindings = root_namespace_bindings(source, kind.root_local(), &[])?;
    let mut output = Vec::new();
    if let Some(local) = kind.owner_local() {
        let spans = if note_id_locations {
            let note = NoteKind::of_story(kind)
                .ok_or_else(|| Error::Other("note guard needs a notes story".into()))?;
            NotePart::parse(owner.to_owned(), source.to_owned(), note)?
                .owners
                .into_iter()
                .filter(|record| {
                    record.id.is_some()
                        && matches!(
                            record.kind,
                            RawNoteType::Omitted | RawNoteType::ExplicitNormal
                        )
                })
                .map(|record| record.span)
                .collect()
        } else {
            direct_word_element_spans(source, local)?
        };
        for (index, span) in spans.into_iter().enumerate() {
            let owner_start = span.start;
            let actual = &source[span];
            if matches!(
                kind,
                ComparisonStoryKind::Footnote | ComparisonStoryKind::Endnote
            ) && !normal_note_owner(actual, &root_bindings)?
            {
                continue;
            }
            let inner = element_inner_range_any_prefix(actual, local)?;
            let bindings = root_namespace_bindings(actual, local, &root_bindings)?;
            let model = story_document(&actual[inner.clone()], &bindings)?;
            let location = if note_id_locations {
                let Some(id) = raw_note_attribute_in_scope(actual, &root_bindings, "id")?
                    .and_then(|value| value.parse::<i32>().ok())
                else {
                    return Err(Error::Other(
                        "normal note guard lost its qualified owner identity".into(),
                    ));
                };
                format!("{}:{owner}/{local}-id[{id}]", kind.label())
            } else {
                format!("{}:{owner}/{local}[{index}]", kind.label())
            };
            output.push(guard_source_body_at(
                &model,
                &actual[inner.clone()],
                &bindings,
                document,
                owner,
                options,
                &location,
                Some((owner_start + inner.start, coordinates.clone())),
            )?);
        }
    } else {
        let model = story_document(&source[root.clone()], &root_bindings)?;
        output = vec![guard_source_body_at(
            &model,
            &source[root.clone()],
            &root_bindings,
            document,
            owner,
            options,
            &format!("{}:{owner}", kind.label()),
            Some((root.start, coordinates)),
        )?];
    }
    Ok(output)
}

pub(super) fn normalized_story_part(
    document: &Document,
    physical_owner: &str,
    xml: &[u8],
    kind: ComparisonStoryKind,
    options: &ComparisonOptions,
    text_box_marker: Option<&str>,
    story_projection: fn(&CT_Document, &ComparisonOptions) -> Vec<String>,
) -> Result<Vec<String>> {
    let masked;
    let xml = if story_ignored(options, ComparisonStoryKind::TextBox) {
        let source = std::str::from_utf8(xml).map_err(utf8_error)?;
        let prefix = root_prefix(source, kind.root_local())?;
        let marker = text_box_marker
            .ok_or_else(|| Error::Other("missing shared comparison text-box marker".to_owned()))?;
        masked = mask_text_box_subtrees(source, &prefix, marker, &[])?.0;
        &masked
    } else {
        std::str::from_utf8(xml).map_err(utf8_error)?
    };
    let root = root_inner_range(xml, kind.root_local())?;
    let root_bindings = root_namespace_bindings(xml, kind.root_local(), &[])?;
    if let Some(owner_local) = kind.owner_local() {
        let mut normalized = Vec::new();
        for owner in direct_word_element_spans(xml, owner_local)? {
            let owner_xml = &xml[owner];
            if matches!(
                kind,
                ComparisonStoryKind::Footnote | ComparisonStoryKind::Endnote
            ) && !normal_note_owner(owner_xml, &root_bindings)?
            {
                continue;
            }
            let inner = element_inner_range_any_prefix(owner_xml, owner_local)?;
            let root_bindings = root_namespace_bindings(xml, kind.root_local(), &[])?;
            let owner_bindings = root_namespace_bindings(owner_xml, owner_local, &root_bindings)?;
            let mut model = story_document(&owner_xml[inner.clone()], &owner_bindings)?;
            normalize_relationship_identities(&mut model, document, physical_owner)?;
            normalized.extend(project_source_body(
                &model,
                &owner_xml[inner],
                &owner_bindings,
                options,
                story_projection,
            )?);
        }
        Ok(normalized)
    } else {
        let bindings = root_namespace_bindings(xml, kind.root_local(), &[])?;
        let mut model = story_document(&xml[root.clone()], &bindings)?;
        normalize_relationship_identities(&mut model, document, physical_owner)?;
        project_source_body(&model, &xml[root], &bindings, options, story_projection)
    }
}

/// A metadata-bearing default pPr is a source property owner in both Empty
/// and paired forms. The parser otherwise exposes only the Empty form as a
/// paragraph raw boundary. Reconcile that container representation only after
/// positively checking its source QName, opaque attributes and namespace scope.
fn empty_property_source(xml: &str) -> Result<Option<(String, String)>> {
    let spans = direct_word_element_spans(xml, "pPr")?;
    let Some(span) = spans.first() else {
        return Ok(None);
    };
    let raw = &xml[span.clone()];
    let scoped = source_child(xml, span.clone())?;
    let mut reader = NsReader::from_str(&scoped);
    let (_, event) = reader
        .read_resolved_event()
        .map_err(|error| Error::Other(error.to_string()))?;
    let (Event::Start(root) | Event::Empty(root)) = event else {
        return Ok(None);
    };
    let name = String::from_utf8(root.name().as_ref().to_vec()).map_err(utf8_error)?;
    let mut attributes = Vec::new();
    for attribute in root.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        if attribute.key.as_ref() == b"xmlns" || attribute.key.as_ref().starts_with(b"xmlns:") {
            continue;
        }
        let (namespace, _) = reader.resolver().resolve_attribute(attribute.key);
        let namespace = match namespace {
            ResolveResult::Bound(uri) => Some(uri.as_ref().to_vec()),
            ResolveResult::Unbound => None,
            ResolveResult::Unknown(prefix) => {
                return Err(Error::Other(format!(
                    "unbound property attribute prefix {prefix:?}"
                )));
            }
        };
        attributes.push((
            attribute.key.as_ref().to_vec(),
            namespace,
            attribute.value.as_ref().to_vec(),
            attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, root.decoder())
                .map_err(|error| Error::Other(error.to_string()))?
                .into_owned(),
        ));
    }
    if attributes.is_empty() {
        return Ok(None);
    }
    let scope = reader
        .resolver()
        .bindings()
        .map(|(prefix, uri)| (format!("{prefix:?}"), uri.as_ref().to_vec()))
        .collect::<BTreeMap<_, _>>();
    let word = word_element_starts(&scoped)?;
    let mut opaque_events = Vec::new();
    let mut cursor = element_opening(&scoped)?.0;
    for child in direct_element_spans(&scoped)? {
        collect_property_source_events(&scoped[cursor..child.start], &mut opaque_events)?;
        cursor = child.end;
        // A resolved generated mark may leave an otherwise default rPr shell.
        // Attributes other than declarations or any child/content are opaque
        // source state and cannot be reconciled as an empty representation.
        if !word.contains(&child.start) || element_local_name(&scoped[child.clone()]) != "rPr" {
            return Ok(None);
        }
        let mut child_reader = Reader::from_str(&scoped[child]);
        let child_event = child_reader
            .read_event()
            .map_err(|error| Error::Other(error.to_string()))?;
        let empty = matches!(child_event, Event::Empty(_));
        let (Event::Start(element) | Event::Empty(element)) = child_event else {
            return Ok(None);
        };
        for attribute in element.attributes() {
            let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
            if attribute.key.as_ref() != b"xmlns" && !attribute.key.as_ref().starts_with(b"xmlns:")
            {
                return Ok(None);
            }
        }
        if !empty && !matches!(child_reader.read_event(), Ok(Event::End(_))) {
            return Ok(None);
        }
    }
    let end = if element_opening(&scoped)?.1 {
        cursor
    } else {
        paragraph_close_start(&scoped)?
    };
    collect_property_source_events(&scoped[cursor..end], &mut opaque_events)?;
    Ok(Some((
        raw.to_owned(),
        format!("{name:?}:{attributes:?}:{scope:?}:{opaque_events:?}"),
    )))
}

fn collect_property_source_events(xml: &str, events: &mut Vec<String>) -> Result<()> {
    let mut reader = Reader::from_str(xml);
    loop {
        let before = reader.buffer_position() as usize;
        match reader
            .read_event()
            .map_err(|error| Error::Other(error.to_string()))?
        {
            Event::Eof => return Ok(()),
            Event::Text(_)
            | Event::CData(_)
            | Event::Comment(_)
            | Event::PI(_)
            | Event::GeneralRef(_) => {
                events.push(xml[before..reader.buffer_position() as usize].to_owned());
            }
            _ => return Err(Error::Other("unexpected property-source event".into())),
        }
    }
}

fn project_source_body(
    model: &CT_Document,
    source: &str,
    bindings: &[(String, String)],
    options: &ComparisonOptions,
    projection: fn(&CT_Document, &ComparisonOptions) -> Vec<String>,
) -> Result<Vec<String>> {
    let spans = story_content_spans(source, bindings)?;
    let mut snapshots = SourceSnapshots {
        properties_only: true,
        ..Default::default()
    };
    snapshots.body(model, (source, &spans, bindings), &HeldRevisions::default())?;
    let mut source_properties = Vec::new();
    crate::document::visit_body_paragraphs(&model.body.content, false, &mut |paragraph| {
        source_properties.push(
            snapshots
                .paragraphs
                .get(&(paragraph as *const CT_P as usize))
                .map(|xml| empty_property_source(xml))
                .transpose()
                .map(Option::flatten),
        );
    });
    let source_properties = source_properties.into_iter().collect::<Result<Vec<_>>>()?;
    let mut cleaned = model.clone();
    let mut index = 0;
    crate::document::visit_body_paragraphs_mut(&mut cleaned.body.content, &mut |paragraph| {
        if let Some((raw, _)) = &source_properties[index] {
            super::signatures::retain_raw_children(paragraph, |payload| {
                payload.as_slice() != raw.as_bytes()
            });
        }
        index += 1;
    });
    let mut output = projection(&cleaned, options);
    if source_properties.iter().any(Option::is_some) {
        output.push(format!(
            "empty-property-source:{:?}",
            source_properties
                .iter()
                .map(|value| value.as_ref().map(|(_, identity)| identity))
                .collect::<Vec<_>>()
        ));
    }
    Ok(output)
}

/// `raw` with the `id` of every `docPr` it holds written `0`. A drawing's id
/// is its identity: the redline renumbers the ids it repeats (a drawing both
/// deleted and inserted, or one the source already repeats), so a drawing
/// kept as raw XML, as an `mc:AlternateContent` is, forgets it here as a
/// modeled one does in [`normalize_drawing_identity`].
pub(super) fn without_drawing_ids(raw: &[u8]) -> Vec<u8> {
    if !raw.windows(b"docPr".len()).any(|window| window == b"docPr") {
        return raw.to_vec();
    }
    let mut reader = Reader::from_reader(raw);
    // A piece of a host between its text boxes closes elements it does not open.
    reader.config_mut().trim_text(false);
    reader.config_mut().allow_unmatched_ends = true;
    let mut values = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"docPr" =>
            {
                let after = reader.buffer_position() as usize;
                if let Some(value) = unprefixed_id_value(&raw[before..after]) {
                    values.push(before + value.start..before + value.end);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let mut written = Vec::with_capacity(raw.len());
    let mut at = 0;
    for value in values {
        written.extend_from_slice(&raw[at..value.start]);
        written.push(b'0');
        at = value.end;
    }
    written.extend_from_slice(&raw[at..]);
    written
}

/// The value of a start tag's unprefixed `id` attribute, between its quotes.
fn unprefixed_id_value(tag: &[u8]) -> Option<Range<usize>> {
    let name = (1..tag.len()).find(|&at| {
        tag[at - 1].is_ascii_whitespace()
            && tag[at..].starts_with(b"id")
            && tag[at + 2..]
                .iter()
                .find(|byte| !byte.is_ascii_whitespace())
                .is_some_and(|byte| *byte == b'=')
    })?;
    let equals = name + 2 + tag[name + 2..].iter().position(|byte| *byte == b'=')?;
    let quote = equals
        + 1
        + tag[equals + 1..]
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())?;
    let mark = tag[quote];
    if !matches!(mark, b'"' | b'\'') {
        return None;
    }
    let end = quote + 1 + tag[quote + 1..].iter().position(|byte| *byte == mark)?;
    Some(quote + 1..end)
}

fn normalize_drawing_identity(
    drawing: &mut oxoffice_docx_oxml::drawing::CT_Drawing,
    document: &Document,
    owner: &str,
) -> Result<()> {
    if let Some(inline) = &mut drawing.inline {
        inline.doc_pr_id = 0;
        normalize_relationship_id(&mut inline.embed_id, document, owner)?;
        if let Some(id) = &mut inline.link_id {
            normalize_relationship_id(id, document, owner)?;
        }
        if let Some(id) = &mut inline.chart_rel_id {
            normalize_relationship_id(id, document, owner)?;
        }
    }
    if let Some(anchor) = &mut drawing.anchor {
        anchor.doc_pr_id = 0;
        normalize_relationship_id(&mut anchor.embed_id, document, owner)?;
        if let Some(id) = &mut anchor.link_id {
            normalize_relationship_id(id, document, owner)?;
        }
        if let Some(id) = &mut anchor.chart_rel_id {
            normalize_relationship_id(id, document, owner)?;
        }
    }
    Ok(())
}

/// Every picture, chart and hyperlink of `model` names its relationship by
/// what it names, so another relationship to the same payload is no change.
fn normalize_relationship_identities(
    model: &mut CT_Document,
    document: &Document,
    owner: &str,
) -> Result<()> {
    let mut result = Ok(());
    crate::document::visit_all_drawings_mut(&mut model.body.content, &mut |drawing| {
        if result.is_ok() {
            result = normalize_drawing_identity(drawing, document, owner);
        }
    });
    crate::document::visit_body_paragraphs_mut(&mut model.body.content, &mut |paragraph| {
        for run in &mut paragraph.runs {
            for raw in &mut run.extra_xml {
                *raw = without_drawing_ids(raw);
            }
        }
        for id in paragraph
            .hyperlinks
            .iter_mut()
            .filter_map(|link| link.rel_id.as_mut())
        {
            if result.is_ok() {
                result = normalize_relationship_id(id, document, owner);
            }
        }
    });
    result
}

fn normalize_relationship_id(id: &mut String, document: &Document, owner: &str) -> Result<()> {
    let Some(relationship) = document
        .package
        .get_part_rels(owner)
        .and_then(|relationships| relationships.get_by_id(id))
    else {
        return Ok(());
    };
    let signature = if relationship.rel_type == rel_types::CHART {
        format!(
            "internal:{}:{}",
            rel_types::CHART,
            chart_relationship_signature(document, owner, relationship)?.0
        )
    } else if crate::document::relationship_is_internal(relationship) {
        let target = OpcPackage::resolve_rel_target(owner, &relationship.target);
        let Some(bytes) = document.package.get_part(&target) else {
            return Ok(());
        };
        let digest = Sha256::digest(bytes);
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
        }
        format!("internal:{}:{hex}", relationship.rel_type)
    } else {
        format!(
            "external:{}:{}:{}",
            relationship.rel_type,
            relationship.target_mode.as_deref().unwrap_or(""),
            relationship.target
        )
    };
    *id = signature;
    Ok(())
}
