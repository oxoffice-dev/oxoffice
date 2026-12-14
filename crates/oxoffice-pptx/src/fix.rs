//! `validate --fix`: a closed list of rewrites of the stored package, each
//! one unable to change what the deck shows, applied to what `validate`
//! reports. Every byte a rewrite does not own is kept. See
//! `specs/2026-12-14-validate-fix.md`.

use super::validation::{
    STORED_FRONTIER_ROOTS, STORED_PRESENTATION_ROOT_ORDER, refusal_issue, stored_role_roots,
    validate_presentation_bytes,
};
use super::*;
use oxoffice_core::fix::{FixReport, FixedIssue, LeftIssue};

/// R1: the property elements dropped when written again in their parent as
/// a byte-identical copy of the first: (parent namespace, parent, child
/// namespace, child). Each states values only, with no position, identity
/// or content of its own, so every way of resolving identical copies gives
/// the same values.
const IDENTICAL_COPY_DROPS: [(&str, &str, &str, &str); 6] = [
    (A_NS, "p", A_NS, "pPr"),
    (A_NS, "p", A_NS, "endParaRPr"),
    (P_NS, "sp", P_NS, "spPr"),
    (P_NS, "sp", P_NS, "style"),
    (A_NS, "prstGeom", A_NS, "avLst"),
    (P_NS, "sld", P_NS, "clrMapOvr"),
];

/// Writes to `output` the presentation package stored at `input` with the
/// faults of form `validate` reports fixed by a closed list of rewrites that
/// cannot change what the deck shows, and reports what was fixed and what
/// was left.
///
/// The rewrites work on the stored bytes, never through the model: a
/// repeated property element that is an identical copy of the first in its
/// parent is dropped (`a:pPr` and `a:endParaRPr` in `a:p`, `p:spPr` and
/// `p:style` in `p:sp`, `a:avLst` in `a:prstGeom`, `p:clrMapOvr` in
/// `p:sld`), a notes master on a slide master's theme part gets its own copy
/// of it, and the children of `p:presentation` are put in the schema's
/// order. Every other byte is kept. When no rewrite applies, `output` is a
/// byte copy of `input`.
///
/// The report's `left` is exactly what [`validate_presentation_file`]
/// reports on `output`, each with why it was left.
///
/// # Errors
///
/// [`Error::FixOverwritesInput`] when `output` names the file `input` names,
/// before anything is read; the read errors of
/// [`validate_presentation_file`]; the error of writing `output`.
pub fn fix_presentation_file<P: AsRef<Path>, Q: AsRef<Path>>(
    input: P,
    output: Q,
) -> Result<FixReport> {
    let (input, output) = (input.as_ref(), output.as_ref());
    if input == output || oxoffice_opc::is_same_file(input, output) {
        return Err(Error::FixOverwritesInput {
            path: output.to_path_buf(),
        });
    }
    let bytes = std::fs::read(input).map_err(OpcError::at(input))?;
    let (fixed, report) = fix_presentation_bytes(&bytes)?;
    oxoffice_opc::write_atomic_file(
        output,
        &fixed,
        "oxoffice-pptx-fix",
        "invalid output file name",
        "could not allocate a staging file for the fixed deck",
    )
    .map_err(OpcError::at(output))?;
    Ok(report)
}

/// The fixed bytes of a stored package and the report: the rewrites applied
/// until none applies (a second pass is a safety net, one is enough), then
/// `validate` on the result for what is left.
fn fix_presentation_bytes(bytes: &[u8]) -> Result<(Vec<u8>, FixReport)> {
    let mut current = bytes.to_vec();
    let mut fixed = Vec::new();
    let mut refusals = HashMap::new();
    for _ in 0..3 {
        let plan = plan_fixes(&current)?;
        refusals = plan.refusals;
        if plan.parts.is_empty() && plan.themes.is_empty() {
            break;
        }
        let mut package = OpcPackage::from_reader(Cursor::new(&current))?;
        for (part, data) in plan.parts {
            package.set_part(&part, data);
        }
        for copy in plan.themes {
            copy.apply(&mut package);
        }
        let mut written = Cursor::new(Vec::new());
        package.write_to(&mut written)?;
        current = written.into_inner();
        fixed.extend(plan.fixed);
    }
    // A deck the model still refuses once its faults are fixed reports the
    // refusal as left; one where nothing was fixed fails as validate does.
    let issues = match validate_presentation_bytes(&current) {
        Ok(issues) => issues,
        Err(error) if !fixed.is_empty() => vec![refusal_issue(&error)],
        Err(error) => return Err(error),
    };
    let left = issues
        .into_iter()
        .map(|issue| LeftIssue {
            kind: issue.kind().to_owned(),
            reason: left_reason(&issue, &refusals),
            message: issue.to_string(),
        })
        .collect();
    Ok((current, FixReport { fixed, left }))
}

/// What one pass rewrites: the new bytes of each part it changes, the faults
/// they fix, and why the faults it saw and did not fix were left, by part
/// and place.
#[derive(Default)]
struct FixPlan {
    parts: Vec<(String, Vec<u8>)>,
    themes: Vec<ThemeCopy>,
    fixed: Vec<FixedIssue>,
    refusals: HashMap<(String, String), String>,
}

fn plan_fixes(bytes: &[u8]) -> Result<FixPlan> {
    let mut plan = FixPlan::default();
    // A package that does not open as one has nothing a rewrite owns: its
    // faults are what `validate` reports, all left.
    let Ok(package) = OpcPackage::from_reader(Cursor::new(bytes)) else {
        return Ok(plan);
    };
    // R3 first: the notes master list moves (R2) on the next pass, once the
    // notes master has a theme of its own.
    if let Some(copy) = give_notes_master_own_theme(&package, &mut plan) {
        plan.themes.push(copy);
        return Ok(plan);
    }
    let roles = stored_role_roots(&package);
    let mut parts: Vec<(&String, &&str)> = roles.iter().collect();
    parts.sort_unstable();
    for (part, root) in parts {
        let Some(stored) = package.get_part(part) else {
            continue;
        };
        let Some((bom, xml)) = utf8_body(stored) else {
            plan.refusals.insert(
                (part.clone(), "/".to_owned()),
                "the part is not stored as UTF-8, which the fix does not rewrite".to_owned(),
            );
            continue;
        };
        let rewritten = if *root == "presentation" {
            reorder_presentation(&package, part, xml, &mut plan)?
        } else if STORED_FRONTIER_ROOTS.contains(root) {
            drop_identical_copies(part, xml, &mut plan)?
        } else {
            None
        };
        if let Some(rewritten) = rewritten {
            let mut data = bom.to_vec();
            data.extend_from_slice(&rewritten);
            plan.parts.push((part.clone(), data));
        }
    }
    Ok(plan)
}

/// The UTF-8 byte order mark, if any, and the XML after it; `None` for a part
/// stored in UTF-16.
fn utf8_body(stored: &[u8]) -> Option<(&[u8], &[u8])> {
    if stored.starts_with(&[0xFF, 0xFE]) || stored.starts_with(&[0xFE, 0xFF]) {
        return None;
    }
    let bom = if stored.starts_with(&[0xEF, 0xBB, 0xBF]) {
        3
    } else {
        0
    };
    Some((&stored[..bom], &stored[bom..]))
}

/// One element of a part: its byte range, its parent and its name.
struct ElementSpan {
    range: std::ops::Range<usize>,
    parent: Option<usize>,
    name: (usize, usize),
    route: usize,
    /// Whether its namespace is ignorable where it stands.
    ignorable: bool,
}

/// Every element of `xml` in document order, with its byte range, as the
/// frontier scan reads them (same reader, so the same offsets).
fn element_spans(xml: &[u8], names: &mut PptXmlNames) -> Result<Vec<ElementSpan>> {
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
    let mut scope = PptXmlScope::default();
    let mut spans: Vec<ElementSpan> = Vec::new();
    // Open elements: span index, children seen, scope delta.
    let mut stack: Vec<(usize, usize, PptXmlScopeDelta)> = Vec::new();
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader
            .read_event()
            .map_err(|error| invalid_shape_mutation("validate --fix", error.to_string()))?;
        let is_empty = matches!(event, XmlEvent::Empty(_));
        match event {
            XmlEvent::Start(element) | XmlEvent::Empty(element) => {
                let end = reader.buffer_position() as usize;
                let delta = scope.enter(&element, names)?;
                let name = scope.name(element.name().as_ref(), false, names)?;
                let (parent, ordinal, parent_route) = match stack.last_mut() {
                    Some((index, children, _)) => {
                        let ordinal = *children;
                        *children += 1;
                        (Some(*index), ordinal, spans[*index].route)
                    }
                    None => (None, 0, 0),
                };
                let route = names.route(parent_route, ordinal, name.0, name.1);
                spans.push(ElementSpan {
                    range: start..end,
                    parent,
                    name,
                    route,
                    ignorable: scope.ignorable.contains(&name.0),
                });
                if is_empty {
                    scope.leave(delta);
                } else {
                    stack.push((spans.len() - 1, 0, delta));
                }
            }
            XmlEvent::End(_) => {
                if let Some((index, _, delta)) = stack.pop() {
                    spans[index].range.end = reader.buffer_position() as usize;
                    scope.leave(delta);
                }
            }
            XmlEvent::Eof => return Ok(spans),
            _ => {}
        }
    }
}

/// R1 on one part: each repeat `validate` reports in a frontier, of a
/// property element of [`IDENTICAL_COPY_DROPS`], that is a byte-identical
/// copy of the first in its parent, is dropped. Returns the new XML, or
/// `None` when nothing is dropped.
fn drop_identical_copies(part: &str, xml: &[u8], plan: &mut FixPlan) -> Result<Option<Vec<u8>>> {
    let mut names = PptXmlNames::default();
    let Ok(scan) = ppt_xml_frontiers(xml, &mut names) else {
        return Ok(None);
    };
    let repeats: Vec<&PptXmlIsland> = scan
        .islands
        .iter()
        .filter(|island| island.fault == Some(PptXmlOrderFault::Repeated))
        .collect();
    if repeats.is_empty() {
        return Ok(None);
    }
    let spans = element_spans(xml, &mut names)?;
    let mut drops = Vec::new();
    for island in repeats {
        let path = names.path(island.route);
        let Some(span) = spans.iter().find(|span| span.range == island.source) else {
            continue;
        };
        let Some(parent) = span.parent else {
            continue;
        };
        let parent_name = spans[parent].name;
        let rule = IDENTICAL_COPY_DROPS.iter().any(|(pns, plocal, ns, local)| {
            names.values[parent_name.0] == *pns
                && names.values[parent_name.1] == *plocal
                && names.values[span.name.0] == *ns
                && names.values[span.name.1] == *local
        });
        let first = spans
            .iter()
            .find(|sibling| sibling.parent == Some(parent) && sibling.name == span.name)
            .map(|sibling| sibling.range.clone());
        let element = names.qualified(span.name.0, span.name.1);
        let parent_qualified = names.qualified(parent_name.0, parent_name.1);
        let identical = first.is_some_and(|first| xml[first] == xml[island.source.clone()]);
        if !rule {
            let reason = if identical {
                format!(
                    "{element} holds content or an identity, not properties: a reader that \
                     shows both copies would show less once one is dropped"
                )
            } else {
                format!(
                    "{element} is not a property element, its copies differ, and which one \
                     PowerPoint honours is not known"
                )
            };
            plan.refusals.insert((part.to_owned(), path), reason);
            continue;
        }
        if identical {
            drops.push(island.source.clone());
            plan.fixed.push(FixedIssue {
                kind: "repeated_xml_child".to_owned(),
                rewrite: "drop_identical_copy",
                part: part.to_owned(),
                path,
                message: format!(
                    "dropped {element}, an identical copy of the first in its {parent_qualified}"
                ),
            });
        } else {
            plan.refusals.insert(
                (part.to_owned(), path),
                "its copies differ, and which one PowerPoint honours is not known".to_owned(),
            );
        }
    }
    if drops.is_empty() {
        return Ok(None);
    }
    drops.sort_unstable_by_key(|range| range.start);
    let mut out = Vec::with_capacity(xml.len());
    let mut at = 0;
    for range in drops {
        out.extend_from_slice(&xml[at..range.start]);
        at = range.end;
    }
    out.extend_from_slice(&xml[at..]);
    Ok(Some(out))
}

/// R2 on `ppt/presentation.xml`: its children put in the schema's order.
/// Only the element ranges move; the text, comments and processing
/// instructions between them, and a child of an ignorable foreign
/// namespace, keep their places. Refused (recorded, nothing written) when a
/// child has no rank (unknown, or a slot written twice), or when the move
/// puts a notes or handout master list before `p:sldIdLst` while that
/// master shares its theme part with another master.
fn reorder_presentation(
    package: &OpcPackage,
    part: &str,
    xml: &[u8],
    plan: &mut FixPlan,
) -> Result<Option<Vec<u8>>> {
    let mut names = PptXmlNames::default();
    let spans = element_spans(xml, &mut names)?;
    let Some(root) = spans.first() else {
        return Ok(None);
    };
    if names.values[root.name.0] != P_NS || names.values[root.name.1] != "presentation" {
        return Ok(None);
    }
    // The ranked children, in document order: span index and rank.
    let mut ranked: Vec<(usize, usize)> = Vec::new();
    let mut seen = 0u32;
    let mut refusal = None;
    for (index, span) in spans.iter().enumerate() {
        if span.parent != Some(0) {
            continue;
        }
        let local = names.values[span.name.1].as_str();
        let rank = (names.values[span.name.0] == P_NS)
            .then(|| {
                STORED_PRESENTATION_ROOT_ORDER
                    .iter()
                    .position(|name| *name == local)
            })
            .flatten();
        match rank {
            Some(rank) if seen & (1 << rank) == 0 => {
                seen |= 1 << rank;
                ranked.push((index, rank));
            }
            Some(_) => {
                refusal = Some(format!(
                    "p:presentation writes p:{local} twice, so its children are not reordered"
                ));
            }
            None if span.ignorable && names.values[span.name.0] != P_NS => {}
            None => {
                refusal = Some(format!(
                    "p:presentation holds {}, whose place the schema does not give, so its \
                     children are not reordered",
                    names.qualified(span.name.0, span.name.1)
                ));
            }
        }
    }
    let misplaced: Vec<usize> = ranked
        .iter()
        .enumerate()
        .filter(|(at, (_, rank))| ranked[..*at].iter().any(|(_, before)| before > rank))
        .map(|(_, (index, _))| *index)
        .collect();
    if misplaced.is_empty() {
        return Ok(None);
    }
    let rank_of = |local: &str| {
        STORED_PRESENTATION_ROOT_ORDER
            .iter()
            .position(|name| *name == local)
    };
    let slides = rank_of("sldIdLst");
    let slides_at = ranked.iter().position(|(_, rank)| Some(*rank) == slides);
    for (list, relationship) in [
        ("notesMasterIdLst", rel_types::NOTES_MASTER),
        ("handoutMasterIdLst", rel_types::HANDOUT_MASTER),
    ] {
        let list_at = ranked
            .iter()
            .position(|(_, rank)| Some(*rank) == rank_of(list));
        if let (Some(list_at), Some(slides_at)) = (list_at, slides_at)
            && list_at > slides_at
            && refusal.is_none()
            && master_shares_theme(package, part, relationship)
        {
            refusal = Some(format!(
                "moving p:{list} before p:sldIdLst while its master shares a theme part with \
                 another master makes PowerPoint ask to repair the deck"
            ));
        }
    }
    if let Some(reason) = refusal {
        for index in misplaced {
            plan.refusals.insert(
                (part.to_owned(), names.path(spans[index].route)),
                reason.clone(),
            );
        }
        return Ok(None);
    }
    let mut sorted = ranked.clone();
    sorted.sort_by_key(|(_, rank)| *rank);
    let mut out = Vec::with_capacity(xml.len());
    let mut at = 0;
    for ((slot, _), (moved, _)) in ranked.iter().zip(&sorted) {
        out.extend_from_slice(&xml[at..spans[*slot].range.start]);
        out.extend_from_slice(&xml[spans[*moved].range.clone()]);
        at = spans[*slot].range.end;
    }
    out.extend_from_slice(&xml[at..]);
    for index in misplaced {
        let span = &spans[index];
        let local = &names.values[span.name.1];
        let rank = rank_of(local).unwrap_or_default();
        let before = sorted
            .iter()
            .find(|(_, other)| *other > rank)
            .map(|(other, _)| names.qualified(spans[*other].name.0, spans[*other].name.1));
        plan.fixed.push(FixedIssue {
            kind: "misplaced_xml_child".to_owned(),
            rewrite: "move_to_schema_place",
            part: part.to_owned(),
            path: names.path(span.route),
            message: match before {
                Some(before) => format!("moved p:{local} before {before}, its place in the schema"),
                None => format!("moved p:{local} to its place in the schema"),
            },
        });
    }
    Ok(Some(out))
}

/// R3: a notes master on the theme part of a slide master gets a copy of
/// that part (#1039, the hand fix PowerPoint opened): a new part at the first
/// free `themeN.xml` of the theme's own folder, a copy of its relationships
/// (same folder, so the same relative targets resolve to the same parts), its
/// content type as an override, and the notes
/// master's theme relationship retargeted. Refused (recorded) when the notes
/// master has more than one theme relationship or the theme part is missing
/// or has no content type.
fn give_notes_master_own_theme(package: &OpcPackage, plan: &mut FixPlan) -> Option<ThemeCopy> {
    let main = package.main_document_part()?;
    let presentation = package.get_part_rels(&main)?;
    let masters = |kind: &str| {
        presentation
            .items
            .iter()
            .filter(|item| item.rel_type == kind && !relationship_is_external(item))
            .map(|item| OpcPackage::resolve_rel_target(&main, &item.target))
            .collect::<Vec<_>>()
    };
    let themes = |master: &str| {
        package
            .get_part_rels(master)
            .map(|relationships| {
                relationships
                    .items
                    .iter()
                    .filter(|item| {
                        item.rel_type == rel_types::THEME && !relationship_is_external(item)
                    })
                    .map(|item| {
                        (
                            item.id.clone(),
                            OpcPackage::resolve_rel_target(master, &item.target),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let notes_master = masters(rel_types::NOTES_MASTER).into_iter().next()?;
    let own = themes(&notes_master);
    let (_, theme) = own.first()?.clone();
    let shared = masters(rel_types::SLIDE_MASTER).iter().any(|master| {
        themes(master)
            .iter()
            .any(|(_, other)| other.eq_ignore_ascii_case(&theme))
    });
    if !shared {
        return None;
    }
    let refuse = |plan: &mut FixPlan, reason: &str| {
        plan.refusals
            .insert((notes_master.clone(), "/".to_owned()), reason.to_owned());
    };
    let content_type = package.content_types.content_type_for(&theme);
    let (true, Some(_), Some(content_type)) =
        (own.len() == 1, package.get_part(&theme), content_type)
    else {
        refuse(
            plan,
            "the notes master's theme relationship is not one internal relationship to a typed part, so it \
             is not given a copy",
        );
        return None;
    };
    let taken = |name: &str| {
        package
            .parts
            .keys()
            .any(|part| part.eq_ignore_ascii_case(name))
    };
    let folder = &theme[..=theme.rfind('/')?];
    let copy = (1..)
        .map(|index| format!("{folder}theme{index}.xml"))
        .find(|name| !taken(name))?;
    plan.fixed.push(FixedIssue {
        kind: "shared_master_theme".to_owned(),
        rewrite: "give_master_own_theme",
        part: notes_master.clone(),
        path: "/".to_owned(),
        message: format!("gave the notes master its own copy of {theme}, {copy}"),
    });
    Some(ThemeCopy {
        relationship: own[0].0.clone(),
        content_type: content_type.to_owned(),
        notes_master,
        theme,
        copy,
    })
}

/// The package edits of R3.
struct ThemeCopy {
    notes_master: String,
    relationship: String,
    theme: String,
    copy: String,
    content_type: String,
}

impl ThemeCopy {
    fn apply(self, package: &mut OpcPackage) {
        if let Some(data) = package.get_part_shared(&self.theme).cloned() {
            package.set_part(&self.copy, data);
        }
        if let Some(relationships) = package.get_part_rels(&self.theme).cloned() {
            package.set_part_rels(&self.copy, relationships);
        }
        package
            .content_types
            .add_override(&self.copy, &self.content_type);
        package.set_relationship_target(
            &self.notes_master,
            &self.relationship,
            &relative_part_target(&self.notes_master, &self.copy),
        );
    }
}

/// Whether the master the presentation relates with `relationship` targets
/// the theme part of another master (a slide, notes or handout master).
fn master_shares_theme(package: &OpcPackage, presentation: &str, relationship: &str) -> bool {
    let theme_of = |master: &str| {
        package.get_part_rels(master).and_then(|relationships| {
            relationships
                .items
                .iter()
                .find(|item| item.rel_type == rel_types::THEME && !relationship_is_external(item))
                .map(|item| OpcPackage::resolve_rel_target(master, &item.target))
        })
    };
    let Some(relationships) = package.get_part_rels(presentation) else {
        return false;
    };
    let masters: Vec<(String, &str)> = relationships
        .items
        .iter()
        .filter(|item| {
            !relationship_is_external(item)
                && matches!(
                    item.rel_type.as_str(),
                    rel_types::SLIDE_MASTER | rel_types::NOTES_MASTER | rel_types::HANDOUT_MASTER
                )
        })
        .map(|item| {
            (
                OpcPackage::resolve_rel_target(presentation, &item.target),
                item.rel_type.as_str(),
            )
        })
        .collect();
    masters
        .iter()
        .filter(|(_, kind)| *kind == relationship)
        .filter_map(|(master, _)| Some((master, theme_of(master)?)))
        .any(|(master, theme)| {
            masters.iter().any(|(other, _)| {
                other != master && theme_of(other).is_some_and(|other| other == theme)
            })
        })
}

/// Why `validate` still reports `issue` on the fixed deck: the refusal a
/// rewrite recorded for its place, else the reason its kind has no rewrite.
fn left_reason(issue: &ValidationIssue, refusals: &HashMap<(String, String), String>) -> String {
    match issue {
        ValidationIssue::RepeatedXmlChild {
            part,
            path,
            element,
            ..
        } => refusals
            .get(&(part.clone(), path.clone()))
            .or_else(|| refusals.get(&(part.clone(), "/".to_owned())))
            .cloned()
            .unwrap_or_else(|| {
                format!(
                    "{element} is not a property element of the closed list, so none of its copies \
                     is dropped"
                )
            }),
        ValidationIssue::MisplacedXmlChild {
            part,
            path,
            element,
            ..
        } => refusals
            .get(&(part.clone(), path.clone()))
            .or_else(|| refusals.get(&(part.clone(), "/".to_owned())))
            .cloned()
            .unwrap_or_else(|| {
                format!("where PowerPoint applies {element} out of its place is not known")
            }),
        ValidationIssue::SharedMasterTheme { notes_master, .. } => refusals
            .get(&(notes_master.clone(), "/".to_owned()))
            .cloned()
            .unwrap_or_else(|| "no rewrite of the closed list fixes this kind of issue".to_owned()),
        _ => "no rewrite of the closed list fixes this kind of issue".to_owned(),
    }
}
