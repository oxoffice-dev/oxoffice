//! Behaviour of the pptx facade, one module per area, in one test binary:
//! `cargo test -p oxoffice-pptx --test pptx`.

#[cfg(feature = "render")]
mod autofit_owner;
mod charts;
mod compatibility;
mod corpus;
mod duplicate;
mod embedded;
mod stack_size;
// Lint runs this binary without `render` too: the writings run once.
#[cfg(feature = "render")]
mod equivalent_writings;
mod fonts;
mod notes_and_comments;
mod pictures;
#[cfg(feature = "render")]
mod render;
mod save;
mod shapes_and_text;
mod shapes_walk;
mod slides_and_layouts;
mod stack;
mod strict_open_xml;
mod support;
mod tables;
mod validate_fix;
