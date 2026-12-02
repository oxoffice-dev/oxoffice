//! Parsing a story into its element tree, and the namespaces in scope of an element.

use super::*;

impl<'a> XmlTree<'a> {
    pub(crate) fn parse(source: &'a [u8]) -> Result<Self> {
        Self::parse_in_scope(source, &NamespaceScope::new())
    }

    pub(super) fn parse_in_scope(source: &'a [u8], inherited: &NamespaceScope) -> Result<Self> {
        let mut reader = Reader::from_reader(source);
        reader.config_mut().trim_text(false);
        let mut elements: Vec<XmlElement> = Vec::new();
        let mut stack = Vec::new();
        let mut scopes = vec![inherited.clone()];
        let mut root = None;
        let mut buffer = Vec::new();

        loop {
            let before = reader.buffer_position() as usize;
            let event = reader.read_event_into(&mut buffer).map_err(xml_error)?;
            let after = reader.buffer_position() as usize;
            match event {
                Event::Start(start) => {
                    let (scope, declarations) =
                        element_scope(&start, scopes.last().expect("scope exists"))?;
                    let index = push_element(
                        &mut elements,
                        &stack,
                        &start,
                        &scope,
                        declarations,
                        before,
                        after,
                        false,
                    )?;
                    root.get_or_insert(index);
                    stack.push(index);
                    scopes.push(scope);
                }
                Event::Empty(start) => {
                    let (scope, declarations) =
                        element_scope(&start, scopes.last().expect("scope exists"))?;
                    let index = push_element(
                        &mut elements,
                        &stack,
                        &start,
                        &scope,
                        declarations,
                        before,
                        after,
                        true,
                    )?;
                    root.get_or_insert(index);
                }
                Event::End(_) => {
                    let index = stack.pop().ok_or_else(|| {
                        Error::Other("XML end element has no matching start".to_owned())
                    })?;
                    scopes.pop();
                    elements[index].close_start = before;
                    elements[index].end = after;
                }
                Event::Text(ref text) => {
                    if let Some(index) = stack.last().copied()
                        && elements[index].word
                        && matches!(elements[index].local.as_str(), "t" | "delText")
                    {
                        elements[index]
                            .snapshot_scalar
                            .push_str(&oxoffice_core::xml_text::decode_plain(text));
                    }
                }
                Event::GeneralRef(ref entity) => {
                    if let Some(index) = stack.last().copied()
                        && elements[index].word
                        && matches!(elements[index].local.as_str(), "t" | "delText")
                    {
                        elements[index]
                            .snapshot_scalar
                            .push_str(&oxoffice_core::xml_text::resolve_entity(entity));
                    }
                }
                Event::CData(ref data) => {
                    if let Some(index) = stack.last().copied()
                        && elements[index].word
                        && matches!(elements[index].local.as_str(), "t" | "delText")
                        && let Ok(text) = data.decode()
                    {
                        elements[index]
                            .snapshot_scalar
                            .push_str(&oxoffice_core::xml_text::normalize_line_ends(&text));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
            buffer.clear();
        }

        if !stack.is_empty() {
            return Err(Error::Other("XML has unclosed elements".to_owned()));
        }
        Ok(Self {
            source,
            elements,
            root: root.ok_or_else(|| Error::Other("XML has no root element".to_owned()))?,
            note_admission: None,
        })
    }

    /// The paragraph whose mark the revision at `index` marks: it sits in
    /// that paragraph's `w:pPr/w:rPr`.
    pub(super) fn paragraph_of_mark(&self, index: usize) -> Option<usize> {
        let word_parent = |at: usize, local: &str| {
            self.elements[at].parent.filter(|&parent| {
                self.elements[parent].word && self.elements[parent].local == local
            })
        };
        let properties = word_parent(index, "rPr")?;
        word_parent(word_parent(properties, "pPr")?, "p")
    }

    pub(crate) fn word_attribute(&self, index: usize, wanted: &str) -> Result<Option<String>> {
        let mut ancestors = Vec::new();
        let mut current = Some(index);
        while let Some(at) = current {
            ancestors.push(at);
            current = self.elements[at].parent;
        }
        let mut scope = NamespaceScope::new();
        for at in ancestors.into_iter().rev() {
            scope.extend(self.elements[at].namespace_declarations.iter().cloned());
        }
        let element = &self.elements[index];
        let mut reader = Reader::from_reader(&self.source[element.start..element.open_end]);
        let (Event::Start(start) | Event::Empty(start)) = reader
            .read_event()
            .map_err(|error| Error::Other(error.to_string()))?
        else {
            return Err(Error::Other("note custody element has no start".into()));
        };
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
            let key = std::str::from_utf8(attribute.key.as_ref())
                .map_err(|error| Error::Other(error.to_string()))?;
            let Some((prefix, local)) = key.split_once(':') else {
                continue;
            };
            if local == wanted && scope.get(prefix).map(String::as_str) == Some(WORD_NS) {
                return Ok(Some(
                    attribute
                        .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
                        .map_err(|error| Error::Other(error.to_string()))?
                        .into_owned(),
                ));
            }
        }
        Ok(None)
    }

    pub(super) fn direct_word_child(&self, index: usize, local: &str) -> Result<usize> {
        self.elements[index]
            .children
            .iter()
            .copied()
            .find(|child| self.elements[*child].word && self.elements[*child].local == local)
            .ok_or_else(|| Error::Other(format!("rendered properties have no direct Word {local}")))
    }

    pub(crate) fn source_scope(&self, index: usize) -> NamespaceDeclarations {
        let mut ancestors = Vec::new();
        let mut current = Some(index);
        while let Some(index) = current {
            ancestors.push(index);
            current = self.elements[index].parent;
        }
        ancestors
            .into_iter()
            .rev()
            .fold(Vec::new(), |scope, index| {
                merged_namespaces(&scope, &self.elements[index].namespace_declarations)
            })
    }

    /// Relocation preserves the source's prefixed context, including prefixes
    /// used only in opaque values. A child-local declaration wins over
    /// inherited context. Identical source and destination bindings need no
    /// extra declaration. The source's default namespace (`xmlns="X"` or
    /// `xmlns=""`) is copied, and a default the destination declares and the
    /// source lacks is undeclared, only when an unprefixed element of the
    /// subtree takes the default from above it: an element that declares its
    /// own default does not.
    pub(super) fn relocation_namespaces(
        &self,
        index: usize,
        destination: &[(String, String)],
    ) -> NamespaceDeclarations {
        let element = &self.elements[index];
        let source = element
            .parent
            .map(|parent| self.source_scope(parent))
            .unwrap_or_default();
        let mut changed = source
            .into_iter()
            .filter(|(prefix, value)| {
                prefix != "xml"
                    && !element
                        .namespace_declarations
                        .iter()
                        .any(|(name, _)| name == prefix)
                    && !(prefix.is_empty()
                        && value.is_empty()
                        && !destination.iter().any(|(name, _)| name.is_empty()))
                    && !destination
                        .iter()
                        .any(|(name, target)| name == prefix && target == value)
                    // A default namespace binds only the unprefixed
                    // elements that take it from above the subtree.
                    && !(prefix.is_empty() && !self.uses_inherited_default(index))
            })
            .collect::<Vec<_>>();
        if !self
            .source_scope(index)
            .iter()
            .any(|(prefix, _)| prefix.is_empty())
            && destination
                .iter()
                .any(|(prefix, value)| prefix.is_empty() && !value.is_empty())
            && self.uses_inherited_default(index)
        {
            changed.push((String::new(), String::new()));
        }
        changed.sort();
        changed
    }

    /// Whether an element of this subtree has no prefix and takes the
    /// default namespace in scope above the subtree: neither it nor an
    /// ancestor within the subtree declares a default namespace of its own.
    fn uses_inherited_default(&self, index: usize) -> bool {
        let mut pending = vec![index];
        while let Some(at) = pending.pop() {
            let element = &self.elements[at];
            if element
                .namespace_declarations
                .iter()
                .any(|(prefix, _)| prefix.is_empty())
            {
                continue;
            }
            if !element.name.contains(':') {
                return true;
            }
            pending.extend(element.children.iter().copied());
        }
        false
    }

    /// The `id` attribute of an element's start tag.
    pub(super) fn element_id(&self, index: usize) -> Option<String> {
        let element = &self.elements[index];
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(
            &self.source[element.start..element.open_end],
        );
        let start = match reader.read_event().ok()? {
            Event::Start(start) | Event::Empty(start) => start,
            _ => return None,
        };
        start.attributes().flatten().find_map(|attribute| {
            let key = attribute.key.as_ref();
            (key.rsplit(|byte| *byte == b':').next() == Some(b"id".as_slice())
                && !key.starts_with(b"xmlns"))
            .then(|| oxoffice_core::xml::attribute_text(&attribute).ok())
            .flatten()
            .map(std::borrow::Cow::into_owned)
        })
    }
}

pub(super) fn rendered_namespace_scope(
    xml: &[u8],
    destination: &[(String, String)],
    local: Option<&str>,
) -> Result<NamespaceDeclarations> {
    if xml.is_empty() {
        return Ok(destination.to_vec());
    }
    let tree = XmlTree::parse_in_scope(xml, &destination.iter().cloned().collect())?;
    let index = match local {
        Some(local) => tree.direct_word_child(tree.root, local)?,
        None => tree.root,
    };
    Ok(merged_namespaces(destination, &tree.source_scope(index)))
}

fn push_element(
    elements: &mut Vec<XmlElement>,
    stack: &[usize],
    start: &BytesStart<'_>,
    scope: &NamespaceScope,
    namespace_declarations: NamespaceDeclarations,
    offset: usize,
    end: usize,
    empty: bool,
) -> Result<usize> {
    let name = std::str::from_utf8(start.name().as_ref())
        .map_err(|error| Error::Other(error.to_string()))?
        .to_owned();
    let local = std::str::from_utf8(start.local_name().as_ref())
        .map_err(|error| Error::Other(error.to_string()))?
        .to_owned();
    let word = element_namespace(&name, scope) == Some(WORD_NS);
    let parent = stack.last().copied();
    let mut modeled = (word && local == "txbxContent")
        || parent.map_or(
            word && matches!(
                local.as_str(),
                "document" | "hdr" | "ftr" | "comments" | "footnotes" | "endnotes"
            ),
            |parent| modeled_child(&elements[parent], word, &local),
        );
    if word && local == "fldSimple" {
        modeled = parent.is_some_and(|index| {
            let parent = &elements[index];
            parent.modeled
                && parent.word
                && match parent.local.as_str() {
                    "p" | "fldSimple" | "hyperlink" => true,
                    "sdtContent" => inline_field_control_owner(elements, index),
                    _ => false,
                }
        });
    }
    let revision = modeled
        .then(|| revision_metadata(start, &local, scope))
        .transpose()?
        .flatten();
    if modeled && is_revision_local(&local) && revision.is_none() {
        modeled = false;
    }
    let mut snapshot_field_marker = None;
    if word
        && local == "fldChar"
        && parent.is_some_and(|parent| elements[parent].word && elements[parent].local == "r")
    {
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
            let key = std::str::from_utf8(attribute.key.as_ref())
                .map_err(|error| Error::Other(error.to_string()))?;
            if let Some((prefix, "fldCharType")) = key.split_once(':')
                && scope.get(prefix).is_some_and(|uri| uri == WORD_NS)
            {
                if snapshot_field_marker.is_some() {
                    snapshot_field_marker = Some(String::new());
                    break;
                }
                snapshot_field_marker = match attribute
                    .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
                {
                    Ok(value) => Some(value.into_owned()),
                    Err(error) if parent.is_some_and(|parent| elements[parent].modeled) => {
                        return Err(xml_error(error));
                    }
                    // Read-only observations do not add resolver errors for an
                    // otherwise opaque run. Its existing admission stays intact.
                    Err(_) => None,
                };
            }
        }
    }
    let index = elements.len();
    elements.push(XmlElement {
        start: offset,
        open_end: end,
        close_start: end,
        end,
        name,
        local,
        word,
        modeled,
        empty,
        parent,
        children: Vec::new(),
        revision,
        namespace_declarations,
        field_marker: parent
            .filter(|parent| elements[*parent].modeled)
            .and(snapshot_field_marker.clone()),
        snapshot_field_marker,
        snapshot_scalar: String::new(),
    });
    if let Some(parent) = parent {
        elements[parent].children.push(index);
    }
    Ok(index)
}

fn element_scope(
    start: &BytesStart<'_>,
    inherited: &NamespaceScope,
) -> Result<(NamespaceScope, NamespaceDeclarations)> {
    let mut scope = inherited.clone();
    let mut declarations = Vec::new();
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        let key = std::str::from_utf8(attribute.key.as_ref())
            .map_err(|error| Error::Other(error.to_string()))?;
        if key == "xmlns" || key.starts_with("xmlns:") {
            let prefix = key.strip_prefix("xmlns:").unwrap_or("").to_owned();
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
                .map_err(xml_error)?
                .into_owned();
            scope.insert(prefix.clone(), value.clone());
            declarations.push((prefix, value));
        }
    }
    Ok((scope, declarations))
}

pub(super) fn inline_field_control_owner(elements: &[XmlElement], mut index: usize) -> bool {
    loop {
        let element = &elements[index];
        if !element.modeled || !element.word {
            return false;
        }
        match element.local.as_str() {
            "p" | "fldSimple" | "hyperlink" => return true,
            "sdt" | "sdtContent" | "ins" | "del" | "moveFrom" | "moveTo" => {}
            _ => return false,
        }
        let Some(parent) = element.parent else {
            return false;
        };
        index = parent;
    }
}

fn modeled_child(parent: &XmlElement, word: bool, local: &str) -> bool {
    if !parent.modeled || !word {
        return false;
    }
    match parent.local.as_str() {
        "document" => local == "body",
        "body" => matches!(local, "p" | "tbl" | "sdt" | "sectPr"),
        "hdr" | "ftr" | "comment" | "footnote" | "endnote" | "txbxContent" => {
            matches!(local, "p" | "tbl" | "sdt")
        }
        "comments" => local == "comment",
        "footnotes" => local == "footnote",
        "endnotes" => local == "endnote",
        "p" => matches!(
            local,
            "pPr" | "r" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
        ),
        "hyperlink" => matches!(local, "r" | "ins" | "del" | "moveFrom" | "moveTo"),
        "fldSimple" => matches!(
            local,
            "r" | "fldSimple" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
        ),
        "pPr" => matches!(local, "rPr" | "numPr" | "sectPr" | "pPrChange"),
        "r" => local == "rPr",
        "rPr" => matches!(local, "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange"),
        "tbl" => matches!(local, "tblPr" | "tblGrid" | "tr" | "sdt"),
        "tblPr" => local == "tblPrChange",
        "tblGrid" => local == "tblGridChange",
        "tr" => matches!(local, "tblPrEx" | "trPr" | "tc" | "sdt"),
        "tblPrEx" => local == "tblPrExChange",
        "trPr" => matches!(local, "ins" | "del" | "moveFrom" | "moveTo" | "trPrChange"),
        "tc" => matches!(local, "tcPr" | "p" | "tbl" | "sdt"),
        "tcPr" => matches!(local, "tcPrChange" | "cellIns" | "cellDel"),
        "sdt" => matches!(local, "sdtPr" | "sdtContent"),
        "sdtContent" => matches!(
            local,
            "p" | "tbl"
                | "tr"
                | "tc"
                | "r"
                | "sdt"
                | "ins"
                | "del"
                | "moveFrom"
                | "moveTo"
                | "rPrChange"
                | "pPrChange"
                | "tblPrChange"
                | "sectPrChange"
        ),
        "sectPr" => local == "sectPrChange",
        "numPr" => matches!(local, "ins" | "numberingChange"),
        "ins" | "del" | "moveFrom" | "moveTo" => matches!(
            local,
            "r" | "hyperlink" | "ins" | "del" | "moveFrom" | "moveTo"
        ),
        "rPrChange" | "pPrChange" | "tblPrChange" | "sectPrChange" => false,
        _ => false,
    }
}

pub(super) fn merged_namespaces(
    inherited: &[(String, String)],
    local: &[(String, String)],
) -> Vec<(String, String)> {
    let mut merged = inherited.to_vec();
    for (prefix, value) in local {
        if let Some((_, existing)) = merged.iter_mut().find(|(name, _)| name == prefix) {
            *existing = value.clone();
        } else {
            merged.push((prefix.clone(), value.clone()));
        }
    }
    merged
}

fn element_namespace<'a>(name: &str, scope: &'a NamespaceScope) -> Option<&'a str> {
    let prefix = name.split_once(':').map(|(prefix, _)| prefix).unwrap_or("");
    scope.get(prefix).map(String::as_str)
}
