//! The `sortState` of a filter, a table or a sheet: read, and written.

use oxoffice_xlsx_oxml::{CellRange, Element, Node, prefix_of_name, qualified};

use super::{SortCondition, SortState};

/// The `sortState` element `holder` (an `autoFilter`, or a table part's
/// root) holds, read; `None` when it has none or one this version cannot
/// read as a plain sort.
pub(crate) fn read_sort_state(holder: &Element) -> Option<SortState> {
    let state = holder.child("sortState")?;
    let range = state.tag.get("ref").as_deref().and_then(CellRange::parse)?;
    let mut conditions = Vec::new();
    for condition in state.elements_named("sortCondition") {
        let at = condition
            .tag
            .get("ref")
            .as_deref()
            .and_then(CellRange::parse)?;
        conditions.push(SortCondition {
            column: at.first.column,
            descending: condition.tag.bool("descending").unwrap_or(false),
        });
    }
    Some(SortState {
        range,
        conditions,
        case_sensitive: state.tag.bool("caseSensitive").unwrap_or(false),
    })
}

/// The element for `state`, written with the prefix of `like`.
pub(super) fn write_sort_state(state: &SortState, like: &Element) -> Element {
    let prefix = prefix_of_name(&like.tag.name()).to_owned();
    let mut element = Element::new(&qualified(&prefix, "sortState"));
    element.tag.set("ref", Some(&state.range.to_string()));
    if state.case_sensitive {
        element.tag.set("caseSensitive", Some("1"));
    }
    for condition in &state.conditions {
        let mut child = Element::new(&qualified(&prefix, "sortCondition"));
        let column = CellRange::new(
            oxoffice_xlsx_oxml::CellRef::new(state.range.first.row, condition.column),
            oxoffice_xlsx_oxml::CellRef::new(state.range.last.row, condition.column),
        );
        child.tag.set("ref", Some(&column.to_string()));
        if condition.descending {
            child.tag.set("descending", Some("1"));
        }
        element.children.push(Node::Element(child));
    }
    element
}

/// `holder` with its `sortState` replaced by `state`: where the schema puts
/// it, after the `filterColumn`s and before `extLst`; for a table part, the
/// element is the holder's own child before `tableColumns`.
pub(super) fn put_sort_state(holder: &mut Element, state: Element) {
    holder
        .children
        .retain(|node| !matches!(node, Node::Element(child) if child.tag.is("sortState")));
    let at = holder
        .children
        .iter()
        .position(|node| {
            matches!(node, Node::Element(child)
                if child.tag.is("extLst") || child.tag.is("tableColumns"))
        })
        .unwrap_or(holder.children.len());
    holder.children.insert(at, Node::Element(state));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sort_state_goes_after_the_columns_and_before_the_extension_list() {
        let mut holder = Element::parse(
            br#"<autoFilter ref="A1:B3"><filterColumn colId="0"/><sortState ref="A2:B3"/><extLst/></autoFilter>"#,
        )
        .unwrap();
        let new = write_sort_state(
            &SortState {
                range: CellRange::parse("A2:B3").unwrap(),
                conditions: vec![SortCondition {
                    column: 1,
                    descending: true,
                }],
                case_sensitive: false,
            },
            &holder,
        );
        put_sort_state(&mut holder, new);
        let names: Vec<String> = holder.elements().map(|child| child.tag.name()).collect();
        assert_eq!(names, ["filterColumn", "sortState", "extLst"]);
        let read = read_sort_state(&holder).unwrap();
        assert_eq!(read.conditions.len(), 1);
        assert!(read.conditions[0].descending);
    }
}
