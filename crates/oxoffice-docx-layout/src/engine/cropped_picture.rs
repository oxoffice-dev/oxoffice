//! A picture with a source rectangle: only the part of the image it names is
//! shown, stretched over the picture's box.

use super::*;
use oxoffice_docx_oxml::drawing::SourceRect;
use oxoffice_layout::{MediaId, Path};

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
    let side = |value: i32| f64::from(value) / 100_000.0;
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
