//! Format-neutral OOXML primitives.

pub mod app_properties;
pub mod bytes;
pub mod core_properties;
pub mod custom_properties;
pub mod error;
pub mod fix;
mod length;
pub mod near_miss;
pub mod raw_xml;
pub mod units;
pub mod xml;
pub mod xml_element;
pub mod xml_reader;
pub mod xml_text;

pub use error::{OxmlError, Result};
pub use length::Length;
pub use units::{Emu, HalfPoint, Twips};
