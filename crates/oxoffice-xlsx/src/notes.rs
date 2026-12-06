//! What an edit did that the caller may not expect, reported instead of
//! left silent: [`EditNote`], read with [`Workbook::take_notes`].

use crate::{CellRef, Workbook};

/// The most notes a workbook keeps between two [`Workbook::take_notes`].
const MAX_NOTES: usize = 100;

/// Something an edit did that a caller may not have meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditNote {
    /// A text that starts with `=` and reads as a formula was stored as
    /// text: a text is never a formula, a formula is written with
    /// [`CellInput::Formula`](crate::CellInput::Formula).
    TextReadsAsFormula {
        sheet: String,
        cell: CellRef,
        text: String,
    },
    /// A dynamic array formula written to spill without its range, whose
    /// text gives no size and which is not calculated, is stored on its cell
    /// alone: Excel spills it when it opens the workbook, Google Sheets shows
    /// its first value only. [`Spill::Range`](crate::Spill::Range) gives the
    /// range.
    SpillWithoutRange { sheet: String, cell: CellRef },
}

impl EditNote {
    /// What happened and the way out, in the facade's words.
    pub fn message(&self) -> String {
        match self {
            EditNote::TextReadsAsFormula { sheet, cell, text } => format!(
                "{sheet}!{cell}: the text {text:?} reads as a formula and was stored as text; write a formula with CellInput::Formula"
            ),
            EditNote::SpillWithoutRange { sheet, cell } => format!(
                "{sheet}!{cell}: the formula spills without a range its text gives and is not calculated, so it is stored on its cell alone and Google Sheets shows one value; give the range with Spill::Range"
            ),
        }
    }
}

impl Workbook {
    /// The notes the edits since the last call left, oldest first (at most
    /// 100 are kept), and forgets them.
    pub fn take_notes(&mut self) -> Vec<EditNote> {
        std::mem::take(&mut self.edit.notes)
    }

    pub(crate) fn note(&mut self, note: EditNote) {
        if self.edit.notes.len() < MAX_NOTES {
            self.edit.notes.push(note);
        }
    }
}
