//! The drawing part of a sheet (`xl/drawings/drawingN.xml`, `xdr:wsDr`), seen
//! two ways because two things need it:
//!
//! - [`shift`] rewrites the anchors in place when rows or columns are
//!   inserted or deleted (they move, stretch or go, the rest of the part is
//!   kept as written);
//! - [`read`] reads the anchors as typed values for the render (placement,
//!   picture or chart relationship, crop, rotation, flips, printing); it never
//!   writes the part.

mod read;
mod shift;

pub use read::{Anchor, EMU_PER_POINT, Marker, ObjectKind, Placement, parse_drawing};
pub use shift::{Anchored, Geometry, shift_anchors};
