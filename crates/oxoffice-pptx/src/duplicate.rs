//! Duplicating one shape, on its slide or onto another one.

use super::*;
use crate::media::{empty_media_timing, media_playback_settings};
use oxoffice_pptx_oxml::inheritance::placeholder_chain;
use oxoffice_pptx_oxml::shape_copy::{ShapeCopyOptions, copy_shape_xml};
use sha2::{Digest, Sha256};

const OPERATION: &str = "duplicate shape";

impl Presentation {
    /// Copies one immediate slide child onto `target_slide`, which may be its
    /// own slide, and returns the z-order index of the copy.
    ///
    /// The copy is what PowerPoint's copy and paste gives. It keeps the name,
    /// and takes ids of its own, its group members too. Connectors stay glued
    /// to the shapes copied with them and come off the others. Pictures and
    /// media are shared, charts, diagrams and embedded objects are copied with
    /// their data. A placeholder becomes a text box that looks the same. On a
    /// slide of another master, theme colours and fonts are that master's. The
    /// effects that animate the shape are not copied, the playback settings of
    /// a video or a sound are.
    ///
    /// The copy is moved by `offset` from the place of the original, and goes
    /// to z-order index `to_index`: by default just above the original on its
    /// own slide, on top of another one.
    pub fn duplicate_shape(
        &mut self,
        slide_index: usize,
        shape_index: usize,
        target_slide: usize,
        offset: (Emu, Emu),
        to_index: Option<usize>,
    ) -> Result<usize> {
        self.duplicate_shape_at(
            ShapeOwner::Slide(slide_index),
            shape_index,
            ShapeOwner::Slide(target_slide),
            offset,
            to_index,
        )
    }

    /// Copies a direct shape of one slide, layout or master onto another or
    /// the same one, as [`Self::duplicate_shape`] does. A placeholder of a
    /// layout or a master is refused.
    pub fn duplicate_shape_at(
        &mut self,
        owner: ShapeOwner,
        shape_index: usize,
        target: ShapeOwner,
        offset: (Emu, Emu),
        to_index: Option<usize>,
    ) -> Result<usize> {
        let malformed = |error: OxmlError| invalid_shape_mutation(OPERATION, error.to_string());
        let count = self.owner_data(owner)?.shape_tree.children.len();
        if shape_index >= count {
            return Err(invalid_shape_mutation(
                OPERATION,
                format!("shape index {shape_index} is out of range for {count} shapes"),
            ));
        }
        let target_count = self.owner_data(target)?.shape_tree.children.len();
        let to_index = to_index.unwrap_or(if owner == target {
            shape_index + 1
        } else {
            target_count
        });
        if to_index > target_count {
            return Err(invalid_shape_mutation(
                OPERATION,
                format!("the copy can go at index 0 to {target_count}, not {to_index}"),
            ));
        }

        let mut source = self.clone();
        let detach_placeholder =
            shape_placeholder(&self.owner_data(owner)?.shape_tree.children[shape_index]).is_some();
        if detach_placeholder {
            let ShapeOwner::Slide(slide) = owner else {
                return Err(invalid_shape_mutation(
                    OPERATION,
                    "a placeholder of a layout or a master cannot be duplicated",
                ));
            };
            source.write_inherited_look(slide, shape_index)?;
        }
        let raw = source.shape_xml_at(owner, &[shape_index])?;
        let target_part = self.owner_part_name(target)?.to_owned();
        let mut allocator = ShapeIdAllocator::scan(&self.owner_data(target)?.shape_tree);
        let first_id = allocator.clone().allocate();
        let mut created = 0_u32;
        let copy = copy_shape_xml(
            &raw,
            &mut allocator,
            ShapeCopyOptions {
                offset: (offset.0.0, offset.1.0),
                detach_placeholder,
                creation_id: &mut || {
                    created += 1;
                    creation_id(&raw, &target_part, first_id, created)
                },
            },
        )
        .map_err(malformed)?;
        if !copy.positioned && (detach_placeholder || offset != (Emu(0), Emu(0))) {
            return Err(invalid_shape_mutation(
                OPERATION,
                "the shape has no position, of its own or inherited, to place the copy at",
            ));
        }

        let mut staged = self.clone();
        let relationships = relationship_ids(&copy.xml)
            .map_err(malformed)?
            .into_iter()
            .filter(|id| !id.is_empty())
            .collect::<Vec<_>>();
        let mut xml = copy.xml;
        if !relationships.is_empty() {
            let source_part = self.owner_part_name(owner)?.to_owned();
            let map = staged.copy_relationships_for_shape(
                OPERATION,
                &source_part,
                &target_part,
                &relationships,
            )?;
            xml = rewrite_exact_rel_ids(&xml, &map).map_err(malformed)?;
        }
        let child = shape_tree_child(&xml).map_err(malformed)?;
        staged.copy_media_playback(owner, shape_index, target, &copy.ids)?;
        let tree = &mut staged.owner_data_mut(target)?.shape_tree;
        tree.insert_children(to_index, vec![child])
            .map_err(malformed)?;
        if matches!(target, ShapeOwner::Slide(_)) {
            self.commit_candidate(staged)?;
        } else {
            staged.commit_owned_parts(None)?;
            *self = staged;
        }
        Ok(to_index)
    }

    /// Writes onto a slide placeholder the position, the geometry, the fill
    /// and the text settings it inherits, so that it looks the same once it
    /// is no placeholder any more.
    fn write_inherited_look(&mut self, slide: usize, shape_index: usize) -> Result<()> {
        self.materialize_geometry(slide, &[shape_index])?;
        let layout_index = self.slide_layout_index(slide).ok_or_else(|| {
            invalid_shape_mutation(OPERATION, "the slide has no layout to inherit from")
        })?;
        let (layout, master) = self.layout_and_master(layout_index)?;
        let (layout, master) = (layout.clone(), master.clone());
        let child = &mut Arc::make_mut(&mut self.slides[slide])
            .slide
            .common_slide_data
            .shape_tree
            .children[shape_index];
        let Some(placeholder) = shape_placeholder(child).cloned() else {
            return Ok(());
        };
        let (layout_shape, master_shape) = placeholder_chain(&placeholder, &layout, &master);
        let parents = [layout_shape, master_shape];
        let properties = match child {
            ShapeTreeChild::Shape(shape) => &mut *shape.shape_properties,
            ShapeTreeChild::Picture(picture) => &mut picture.shape_properties,
            _ => return Ok(()),
        };
        let failed = |error: String| invalid_shape_mutation(OPERATION, error);
        for parent in parents.into_iter().flatten() {
            *properties = properties
                .with_inherited_defaults(&parent.shape_properties)
                .map_err(|error| failed(error.to_string()))?;
        }
        if properties.preset_geometry.is_none() && properties.custom_geometry.is_none() {
            properties.preset_geometry =
                Some(CT_PresetGeometry2D::new("rect").map_err(|error| failed(error.to_string()))?);
        }
        let ShapeTreeChild::Shape(shape) = child else {
            return Ok(());
        };
        let Some(body) = &mut shape.text_body else {
            return Ok(());
        };
        let mut list_style = body.list_style().cloned().unwrap_or_default();
        let parent_bodies = || {
            parents
                .into_iter()
                .flatten()
                .filter_map(|parent| parent.text_body.as_ref())
        };
        let master_style = master.text_styles.as_ref().map(|styles| {
            match placeholder_text_type(&placeholder, layout_shape) {
                PhType::Title | PhType::CenteredTitle => &styles.title_style,
                PhType::Body | PhType::Subtitle | PhType::Object => &styles.body_style,
                _ => &styles.other_style,
            }
        });
        for inherited in parent_bodies()
            .filter_map(|body| body.list_style())
            .chain(master_style)
        {
            list_style = list_style
                .with_inherited_defaults(inherited)
                .map_err(|error| failed(error.to_string()))?;
        }
        body.set_list_style(Some(list_style));
        let own = body.body_properties.clone();
        for inherited in parent_bodies().collect::<Vec<_>>().into_iter().rev() {
            body.body_properties.overlay(&inherited.body_properties);
        }
        body.body_properties.overlay(&own);
        Ok(())
    }

    /// Gives each copied video or sound the playback the original has.
    fn copy_media_playback(
        &mut self,
        owner: ShapeOwner,
        shape_index: usize,
        target: ShapeOwner,
        ids: &HashMap<u32, u32>,
    ) -> Result<()> {
        let (ShapeOwner::Slide(slide), ShapeOwner::Slide(target)) = (owner, target) else {
            return Ok(());
        };
        let source = Arc::clone(&self.slides[slide]);
        let Some(timing) = &source.slide.timing else {
            return Ok(());
        };
        let mut pictures = Vec::new();
        collect_media_pictures(
            std::slice::from_ref(&source.slide.common_slide_data.shape_tree.children[shape_index]),
            &mut pictures,
        );
        for (picture, id) in pictures {
            let (Some(_), Some(copy)) = (timing.media_for_shape(id), ids.get(&id)) else {
                continue;
            };
            let (settings, _) = media_playback_settings(picture, Some(timing), id);
            let video = picture
                .media
                .as_ref()
                .is_some_and(|media| media.kind == MediaKind::Video);
            Arc::make_mut(&mut self.slides[target])
                .slide
                .timing
                .get_or_insert_with(empty_media_timing)
                .add_media(
                    video,
                    *copy,
                    settings.volume,
                    settings.looped,
                    settings.show_when_stopped,
                    settings.trigger,
                )
                .map_err(|error| invalid_shape_mutation(OPERATION, error.to_string()))?;
        }
        Ok(())
    }
}

/// The type that picks the master's text style: a slide placeholder may name
/// only the index of its layout placeholder.
fn placeholder_text_type(placeholder: &CT_Placeholder, layout: Option<&CT_Shape>) -> PhType {
    layout
        .and_then(|shape| shape.placeholder.as_ref())
        .unwrap_or(placeholder)
        .effective_type()
}

fn collect_media_pictures<'a>(
    children: &'a [ShapeTreeChild],
    found: &mut Vec<(&'a CT_Picture, u32)>,
) {
    for child in children {
        match child {
            ShapeTreeChild::Picture(picture) if picture.media.is_some() => {
                found.extend(child.non_visual_id().map(|id| (picture, id)));
            }
            ShapeTreeChild::GroupShape(group) => collect_media_pictures(&group.children, found),
            ShapeTreeChild::AlternateContent(alternate) => {
                collect_media_pictures(alternate.selected_fallback().unwrap_or_default(), found);
            }
            _ => {}
        }
    }
}

/// Parses one shape-tree child of any kind.
fn shape_tree_child(xml: &[u8]) -> std::result::Result<ShapeTreeChild, OxmlError> {
    let mut tree = format!(
        r#"<p:spTree xmlns:p="{P_NS}"><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#
    )
    .into_bytes();
    tree.extend_from_slice(xml);
    tree.extend_from_slice(b"</p:spTree>");
    CT_ShapeTree::from_xml(&tree)?
        .children
        .pop()
        .ok_or_else(|| OxmlError::MissingElement("shape".to_owned()))
}

/// A version 4 GUID for one shape of a copy: the same edit of the same deck
/// gives the same file, two copies of one shape differ by their
/// slide or their ids.
fn creation_id(raw: &[u8], target_part: &str, first_id: u32, shape: u32) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw);
    hasher.update(format!("{target_part} {first_id} {shape}"));
    let hash = hasher.finalize();
    let hex = |range: std::ops::Range<usize>| {
        hash[range]
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<String>()
    };
    format!(
        "{{{}-{}-4{}-8{}-{}}}",
        hex(0..4),
        hex(4..6),
        &hex(6..8)[1..],
        &hex(8..10)[1..],
        hex(10..16)
    )
}
