//! The references of a chart part (M9 of #724): the formula text of every
//! `c:f` (`c:numRef`, `c:strRef`, `c:multiLvlStrRef`, the data labels'
//! range), rewritten at the byte level. The cached values next to them stay
//! as they are. The chart crate keeps no edge to the xlsx family: what a
//! reference becomes is the caller's, through the closure.

use oxoffice_core::OxmlError;

use crate::texts::{Edit, Target, rewrite_values};

/// `xml`, a chart part, with each reference `rewrite` gives a new text for
/// rewritten, or `None` when none changed.
pub fn rewrite_chart_refs<E: From<OxmlError>>(
    xml: &[u8],
    mut rewrite: impl FnMut(&str) -> Result<Option<String>, E>,
) -> Result<Option<Vec<u8>>, E> {
    rewrite_values(
        xml,
        &[Target {
            element: "f",
            attribute: None,
        }],
        |_, text| {
            Ok(match text {
                Some(text) => rewrite(text)?.map_or(Edit::Keep, Edit::Set),
                None => Edit::Keep,
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_changes_and_its_cache_stays() {
        let chart = concat!(
            r#"<c:chartSpace xmlns:c="urn:c"><c:ser><c:cat><c:strRef><c:f>Budget!$B$3:$E$3</c:f>"#,
            r#"<c:strCache><c:pt idx="0"><c:v>Budget!A1</c:v></c:pt></c:strCache></c:strRef></c:cat>"#,
            r#"<c:val><c:numRef><c:f>'Q1 data'!$B$12</c:f></c:numRef></c:val></c:ser></c:chartSpace>"#
        );
        let out = rewrite_chart_refs::<OxmlError>(chart.as_bytes(), |text| {
            Ok(text
                .strip_prefix("Budget!")
                .map(|rest| format!("Plan!{rest}")))
        })
        .unwrap()
        .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            chart.replace("<c:f>Budget!$B$3", "<c:f>Plan!$B$3")
        );
    }
}
