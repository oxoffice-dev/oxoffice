//! Behaviour of the xlsx facade, one module per area, in one test binary:
//! `cargo test -p oxoffice-xlsx --test xlsx`.

mod autofit;
mod cells;
mod comments;
mod comments_write;
mod corpus;
mod diff;
mod dimensions;
mod edit_cells;
mod equivalent_writings;
mod filter;
mod grid;
mod holders;
mod hyperlinks;
mod layout;
mod libreoffice;
mod new_workbook;
mod objects;
mod page_setup;
mod recalculation;
mod refusals;
mod render;
mod render_calculated;
mod render_charts;
mod render_notes;
mod rich_text;
mod rows_columns;
mod saving;
mod sheet_ops;
mod sheet_view_print;
mod signatures;
mod sort;
mod style_sides;
mod styled_cells;
mod styles;
mod support;
