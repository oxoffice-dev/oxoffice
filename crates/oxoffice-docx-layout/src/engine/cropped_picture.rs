//! A picture with a source rectangle: only the part of the image it names is
//! shown, stretched over the picture's box.

use super::*;
use oxoffice_docx_oxml::drawing::SourceRect;
use oxoffice_layout::{MediaId, Path};

/// The most a side of the source rectangle may extend the picture, as a
/// fraction of the picture, and the largest the whole image may be drawn in
/// points (a PDF page is 14,400 pt at most): a hostile `l="99999"` or
/// `l="-2000000000"` stays a picture of a size a viewer can draw.
const MAX_EXTENSION: f64 = 10.0;
const MAX_IMAGE_POINTS: f64 = 14_400.0;

/// The group that draws `media_id` cropped to `crop`, in a box of `width` by
/// `height` points at the group's origin.
///
/// The whole image is placed so that the part left in shows exactly over the
/// box, and the box clips what lies outside it. A crop that leaves nothing
/// of the image (a side past the opposite one) is no crop: `None`, and the
/// picture is drawn whole as before, as is one with every side at zero (what
/// Google writes for a picture it did not crop). A negative side pads the
/// picture.
pub(super) fn cropped_picture(
    crop: &SourceRect,
    width: f64,
    height: f64,
    media_id: MediaId,
    media: &MediaRegistry,
) -> Option<GroupElement> {
    if *crop == SourceRect::default() {
        return None;
    }
    let side = |value: i32| (f64::from(value) / 100_000.0).clamp(-MAX_EXTENSION, 1.0);
    let (left, top, right, bottom) = (
        side(crop.left),
        side(crop.top),
        side(crop.right),
        side(crop.bottom),
    );
    let (shown_width, shown_height) = (1.0 - left - right, 1.0 - top - bottom);
    if !(shown_width > 0.0 && shown_height > 0.0 && width > 0.0 && height > 0.0) {
        return None;
    }
    let (shown_width, shown_height) = (
        shown_width.max(width / MAX_IMAGE_POINTS),
        shown_height.max(height / MAX_IMAGE_POINTS),
    );
    let (whole_width, whole_height) = (width / shown_width, height / shown_height);
    let image = media.media().get(&media_id);
    Some(GroupElement {
        transform: Transform::IDENTITY,
        clip: Some(Path::rect(Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        })),
        opacity: 1.0,
        effects: Vec::new(),
        children: vec![PositionedElement::Image {
            rect: Rect {
                x: -left * whole_width,
                y: -top * whole_height,
                width: whole_width,
                height: whole_height,
            },
            data: image.map_or_else(Vec::new, |image| image.data.clone()),
            content_type: image.map_or_else(String::new, |image| image.content_type.clone()),
            media_id,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::super::cache_accounting::{inline_bytes, line_item_bytes};
    use super::*;
    use std::collections::HashMap;

    fn crop(left: i32, top: i32, right: i32, bottom: i32) -> SourceRect {
        SourceRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn drawn(crop: SourceRect) -> Option<(GroupElement, Rect)> {
        let media = MediaRegistry::new(&HashMap::new());
        let group = cropped_picture(&crop, 100.0, 50.0, MediaId(1), &media)?;
        let PositionedElement::Image { rect, .. } = &group.children[0] else {
            panic!("a cropped picture draws its image");
        };
        let rect = *rect;
        Some((group, rect))
    }

    // A crop is bounded: a hostile side neither draws an image past what a
    // PDF holds nor makes the picture vanish, and a crop with nothing left is
    // no crop.
    #[test]
    fn a_crop_keeps_the_image_a_size_a_viewer_can_draw() {
        // (crop, the whole image's width and height in pt, None: not a crop)
        let rows = [
            (crop(25_000, 0, 0, 0), Some((133, 50))),
            (crop(99_999, 0, 0, 0), Some((14_400, 50))),
            (crop(0, 0, 0, 99_999), Some((100, 14_400))),
            (crop(-2_000_000_000, 0, 0, 0), Some((9, 50))),
            (crop(0, 0, i32::MIN, i32::MIN), Some((9, 5))),
            (crop(60_000, 0, 40_000, 0), None),
            (crop(0, 0, 0, 0), None),
        ];
        for (crop, expected) in rows {
            let size = drawn(crop)
                .map(|(_, rect)| (rect.width.round() as i64, rect.height.round() as i64));
            assert_eq!(size, expected, "{crop:?}");
        }
    }

    // A cropped picture is a group of one image: the paragraph that holds it
    // is cached like one that holds a plain image, a group of anything else
    // is not.
    #[test]
    fn a_paragraph_with_a_cropped_picture_stays_cacheable() {
        let (group, _) = drawn(crop(25_000, 0, 0, 0)).unwrap();
        let inline = InlineItem::Group {
            width: 100.0,
            height: 50.0,
            baseline: None,
            math: false,
            group: group.clone(),
        };
        let line = LineItem::Group {
            width: 100.0,
            height: 50.0,
            baseline: None,
            math: false,
            group: group.clone(),
        };
        assert_ne!(inline_bytes(&inline, None), usize::MAX);
        assert_ne!(line_item_bytes(&line, None), usize::MAX);

        let mut other = group.clone();
        other.children.push(PositionedElement::Group(group));
        let inline = InlineItem::Group {
            width: 100.0,
            height: 50.0,
            baseline: None,
            math: false,
            group: other,
        };
        assert_eq!(inline_bytes(&inline, None), usize::MAX);
    }
}
