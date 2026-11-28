//! Renaming and removing a sheet.

use super::prefix::{Prefix, format_prefix, parse_prefix};
use super::{Order, TokenKind};

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// The token after sheet `from` was renamed `to`.
pub(super) fn rename(source: &str, from: &str, to: &str) -> Option<String> {
    let Some(Prefix::Sheets { end, first, last }) = parse_prefix(source) else {
        return None;
    };
    let new_first = same(&first, from).then_some(to);
    let new_last = last.as_deref().filter(|last| same(last, from)).map(|_| to);
    if new_first.is_none() && new_last.is_none() {
        return None;
    }
    let prefix = format_prefix(
        new_first.unwrap_or(&first),
        match (&last, new_last) {
            (_, Some(last)) => Some(last),
            (Some(last), None) => Some(last),
            (None, None) => None,
        },
    );
    Some(format!("{prefix}{}", &source[end..]))
}

/// The token after sheet `name` was removed. `order` is the tab order from
/// before.
pub(super) fn remove(
    source: &str,
    _kind: TokenKind,
    name: &str,
    order: &Order<'_>,
    lost: &mut usize,
) -> Option<String> {
    let Some(Prefix::Sheets { end, first, last }) = parse_prefix(source) else {
        return None;
    };
    let target = &source[end..];
    // Excel writes a reference to a removed sheet as `#REF!` alone (oracle
    // Q21): `Other!A1:B2` is `#REF!`, as is a name or a table reference.
    let deleted = |lost: &mut usize| {
        *lost += 1;
        Some("#REF!".to_owned())
    };
    let Some(last) = last else {
        return same(&first, name).then(|| deleted(lost)).flatten();
    };
    let (Some(a), Some(b), Some(removed)) = (
        order.position(&first),
        order.position(&last),
        order.position(name),
    ) else {
        return None;
    };
    let (low, high) = (a.min(b), a.max(b));
    if removed < low || removed > high {
        return None;
    }
    if low == high {
        return deleted(lost);
    }
    if removed > low && removed < high {
        return None;
    }
    // An end of the span: it moves inward.
    let (new_low, new_high) = if removed == low {
        (low + 1, high)
    } else {
        (low, high - 1)
    };
    let sheet = |position: usize| order.0[position];
    let prefix = if new_low == new_high {
        format_prefix(sheet(new_low), None)
    } else if a <= b {
        format_prefix(sheet(new_low), Some(sheet(new_high)))
    } else {
        format_prefix(sheet(new_high), Some(sheet(new_low)))
    };
    Some(format!("{prefix}{target}"))
}

/// The token after the sheet `name` moved to the 0-based position `to`
/// (`order` is the tab order from before). A 3D span keeps its text, except
/// when the moved sheet is one of its ends and crosses the other: Excel then
/// replaces that end by its former neighbour inside the span, and a span
/// whose ends meet is that sheet's own reference (oracle Q22).
pub(super) fn move_sheet(source: &str, name: &str, to: usize, order: &Order<'_>) -> Option<String> {
    let Some(Prefix::Sheets {
        end,
        first,
        last: Some(last),
    }) = parse_prefix(source)
    else {
        return None;
    };
    let (a, b, moved) = (
        order.position(&first)?,
        order.position(&last)?,
        order.position(name)?,
    );
    let (low, high) = (a.min(b), a.max(b));
    if low == high || (moved != low && moved != high) {
        return None;
    }
    let mut after: Vec<&str> = order.0.to_vec();
    let sheet = after.remove(moved);
    after.insert(to.min(after.len()), sheet);
    let at = |position: usize| after.iter().position(|name| *name == order.0[position]);
    if at(low)? <= at(high)? {
        return None;
    }
    let (new_low, new_high) = if moved == low {
        (low + 1, high)
    } else {
        (low, high - 1)
    };
    let prefix = if new_low == new_high {
        format_prefix(order.0[new_low], None)
    } else {
        format_prefix(order.0[new_low], Some(order.0[new_high]))
    };
    Some(format!("{prefix}{}", &source[end..]))
}
