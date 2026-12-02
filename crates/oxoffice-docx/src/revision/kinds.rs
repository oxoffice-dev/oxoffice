//! What each kind of revision element does.

use super::*;

pub(super) fn retained_revision_local(owner: &str, child: &str) -> bool {
    match owner {
        "pPr" => child == "pPrChange",
        "rPr" => matches!(child, "rPrChange" | "ins" | "del"),
        "tblPr" => child == "tblPrChange",
        // A section's references are not in its old value (`CT_SectPrBase`):
        // they stay, as Word keeps them.
        "sectPr" => matches!(
            child,
            "sectPrChange" | "headerReference" | "footerReference"
        ),
        "numPr" => matches!(child, "ins" | "numberingChange"),
        "trPr" => matches!(child, "trPrChange" | "ins" | "del"),
        "tcPr" => matches!(child, "tcPrChange" | "cellIns" | "cellDel"),
        "tblPrEx" => child == "tblPrExChange",
        "tblGrid" => child == "tblGridChange",
        _ => false,
    }
}

/// Whether a WordprocessingML element of this local name is a tracked change
/// or a move range mark, whose `w:id` is an annotation id: the ones the
/// resolver models and the ones it keeps as written.
pub(crate) fn is_annotation_revision(local: &[u8]) -> bool {
    matches!(
        local,
        b"ins"
            | b"del"
            | b"moveFrom"
            | b"moveTo"
            | b"rPrChange"
            | b"pPrChange"
            | b"tblPrChange"
            | b"tblPrExChange"
            | b"tblGridChange"
            | b"trPrChange"
            | b"tcPrChange"
            | b"sectPrChange"
            | b"numberingChange"
            | b"cellIns"
            | b"cellDel"
            | b"cellMerge"
            | b"moveFromRangeStart"
            | b"moveFromRangeEnd"
            | b"moveToRangeStart"
            | b"moveToRangeEnd"
            | b"customXmlInsRangeStart"
            | b"customXmlInsRangeEnd"
            | b"customXmlDelRangeStart"
            | b"customXmlDelRangeEnd"
            | b"customXmlMoveFromRangeStart"
            | b"customXmlMoveFromRangeEnd"
            | b"customXmlMoveToRangeStart"
            | b"customXmlMoveToRangeEnd"
    )
}

pub(super) fn is_revision_local(local: &str) -> bool {
    matches!(
        local,
        "ins"
            | "del"
            | "moveFrom"
            | "moveTo"
            | "rPrChange"
            | "pPrChange"
            | "tblPrChange"
            | "sectPrChange"
    )
}

pub(super) fn is_property_change(kind: RevisionKind) -> bool {
    property_owner_local(kind).is_some()
}

/// The property owner a property change of this kind sits in, which its
/// old value replaces when it is rejected.
pub(super) fn property_owner_local(kind: RevisionKind) -> Option<&'static str> {
    Some(match kind {
        RevisionKind::RunPropertyChange => "rPr",
        RevisionKind::ParagraphPropertyChange => "pPr",
        RevisionKind::TablePropertyChange => "tblPr",
        RevisionKind::SectionPropertyChange => "sectPr",
        RevisionKind::RowPropertyChange => "trPr",
        RevisionKind::CellPropertyChange => "tcPr",
        RevisionKind::TablePropertyExceptionChange => "tblPrEx",
        RevisionKind::TableGridChange => "tblGrid",
        _ => return None,
    })
}

pub(super) fn keeps_content(resolution: Resolution, kind: RevisionKind) -> bool {
    !removes_content(resolution, kind)
}

/// A comment range marker or comment reference.
pub(super) fn is_comment_marker(local: &str) -> bool {
    matches!(
        local,
        "commentRangeStart" | "commentRangeEnd" | "commentReference"
    )
}

/// A bookmark, comment or permission range marker, which may stand at block
/// level as well as in a paragraph.
pub(super) fn range_marker(local: &str) -> bool {
    matches!(
        local,
        "bookmarkStart"
            | "bookmarkEnd"
            | "commentRangeStart"
            | "commentRangeEnd"
            | "permStart"
            | "permEnd"
            // A move's range ends at body level after its last paragraph, as
            // Word writes it (W7).
            | "moveFromRangeStart"
            | "moveFromRangeEnd"
            | "moveToRangeStart"
            | "moveToRangeEnd"
    )
}

pub(super) fn removes_content(resolution: Resolution, kind: RevisionKind) -> bool {
    match resolution {
        Resolution::Accept => matches!(
            kind,
            RevisionKind::Deletion | RevisionKind::MoveFrom | RevisionKind::CellDeletion
        ),
        Resolution::Reject => matches!(
            kind,
            RevisionKind::Insertion | RevisionKind::MoveTo | RevisionKind::CellInsertion
        ),
    }
}
