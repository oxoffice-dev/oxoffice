//! Renaming a defined name.

use super::prefix::{Prefix, parse_prefix};

/// The name token `source` after `from` became `to` in `scope`. A name
/// without a sheet prefix is the workbook's, or the sheet `home`'s own when
/// that sheet has one of that name (`scope` then says so); a prefixed one
/// names its sheet.
pub(super) fn rename(
    source: &str,
    home: &str,
    from: &str,
    to: &str,
    scope: Option<&str>,
) -> Option<String> {
    let (prefix_end, sheet) = match parse_prefix(source) {
        Some(Prefix::Sheets {
            end,
            first,
            last: None,
        }) => (end, Some(first)),
        Some(_) => return None,
        None => (0, None),
    };
    let name = &source[prefix_end..];
    if name.to_lowercase() != from.to_lowercase() {
        return None;
    }
    let applies = match (scope, sheet) {
        (None, None) => true,
        (Some(scope), Some(sheet)) => scope.to_lowercase() == sheet.to_lowercase(),
        (Some(scope), None) => scope.to_lowercase() == home.to_lowercase(),
        (None, Some(_)) => false,
    };
    applies.then(|| format!("{}{to}", &source[..prefix_end]))
}
