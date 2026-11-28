//! The art of icon sets: each icon a few vector shapes in a 12 by 12 box.
//! Excel draws bitmaps of the same size and colours (`render-formats`'
//! export); these are paths, so they stay sharp at any scale.

use oxoffice_layout::path::{Path, PathCommand};
use oxoffice_layout::{Color, Point, Rect};

/// One shape of an icon: a closed path, filled or stroked.
pub(crate) struct Shape {
    pub path: Path,
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
}

const RED: &str = "F57B7D";
const YELLOW: &str = "FEDD68";
const GREEN: &str = "5BBB76";
const GRAY: &str = "A0A0A0";
const DARK: &str = "595959";
const BLACK: &str = "000000";

#[derive(Clone, Copy)]
enum Kind {
    Circle,
    Rimmed,
    Up,
    Right,
    Down,
    UpRight,
    DownRight,
    Flag,
    TriangleUp,
    TriangleDown,
    Diamond,
    Check,
    Exclamation,
    Cross,
    Star(u8),
    Bars(u8),
    Quarter(u8),
    Box(u8),
}

fn rgb(hex: &str) -> Color {
    Color::from_hex(hex)
}

fn p(x: f64, y: f64) -> Point {
    Point { x, y }
}

fn polygon(points: &[(f64, f64)], at: Rect) -> Path {
    let mut commands: Vec<PathCommand> = points
        .iter()
        .enumerate()
        .map(|(index, (x, y))| {
            let point = p(at.x + x, at.y + y);
            if index == 0 {
                PathCommand::MoveTo(point)
            } else {
                PathCommand::LineTo(point)
            }
        })
        .collect();
    commands.push(PathCommand::Close);
    Path {
        commands,
        fill_rule: oxoffice_layout::path::FillRule::NonZero,
    }
}

fn ellipse(cx: f64, cy: f64, r: f64, at: Rect) -> Path {
    let k = 0.552_284_749_8 * r;
    let (cx, cy) = (at.x + cx, at.y + cy);
    Path {
        commands: vec![
            PathCommand::MoveTo(p(cx + r, cy)),
            PathCommand::CurveTo {
                c1: p(cx + r, cy + k),
                c2: p(cx + k, cy + r),
                to: p(cx, cy + r),
            },
            PathCommand::CurveTo {
                c1: p(cx - k, cy + r),
                c2: p(cx - r, cy + k),
                to: p(cx - r, cy),
            },
            PathCommand::CurveTo {
                c1: p(cx - r, cy - k),
                c2: p(cx - k, cy - r),
                to: p(cx, cy - r),
            },
            PathCommand::CurveTo {
                c1: p(cx + k, cy - r),
                c2: p(cx + r, cy - k),
                to: p(cx + r, cy),
            },
            PathCommand::Close,
        ],
        fill_rule: oxoffice_layout::path::FillRule::NonZero,
    }
}

fn filled(path: Path, hex: &str) -> Shape {
    Shape {
        path,
        fill: Some(rgb(hex)),
        stroke: None,
    }
}

/// The icons of a set, from the lowest to the highest.
fn icons_of(set: &str) -> Vec<(Kind, &'static str)> {
    use Kind::*;
    match set {
        "3Arrows" => vec![(Down, RED), (Right, YELLOW), (Up, GREEN)],
        "3ArrowsGray" => vec![(Down, GRAY), (Right, GRAY), (Up, GRAY)],
        "3Flags" => vec![(Flag, RED), (Flag, YELLOW), (Flag, GREEN)],
        "3TrafficLights1" => vec![(Circle, RED), (Circle, YELLOW), (Circle, GREEN)],
        "3TrafficLights2" => vec![(Rimmed, RED), (Rimmed, YELLOW), (Rimmed, GREEN)],
        "3Signs" => vec![(Diamond, RED), (TriangleUp, YELLOW), (Circle, GREEN)],
        "3Symbols" => vec![(Cross, RED), (Exclamation, YELLOW), (Check, GREEN)],
        "3Symbols2" => vec![(Cross, RED), (Exclamation, YELLOW), (Check, GREEN)],
        "3Stars" => vec![(Star(0), YELLOW), (Star(1), YELLOW), (Star(2), YELLOW)],
        "3Triangles" => vec![(TriangleDown, RED), (Right, YELLOW), (TriangleUp, GREEN)],
        "4Arrows" => vec![
            (Down, RED),
            (DownRight, YELLOW),
            (UpRight, YELLOW),
            (Up, GREEN),
        ],
        "4ArrowsGray" => vec![(Down, GRAY), (DownRight, GRAY), (UpRight, GRAY), (Up, GRAY)],
        "4RedToBlack" => vec![
            (Circle, BLACK),
            (Circle, DARK),
            (Circle, GRAY),
            (Circle, RED),
        ],
        "4Rating" => (1..=4).map(|n| (Bars(n), DARK)).collect(),
        "4TrafficLights" => vec![
            (Circle, BLACK),
            (Circle, RED),
            (Circle, YELLOW),
            (Circle, GREEN),
        ],
        "5Arrows" => vec![
            (Down, RED),
            (DownRight, YELLOW),
            (Right, YELLOW),
            (UpRight, YELLOW),
            (Up, GREEN),
        ],
        "5ArrowsGray" => vec![
            (Down, GRAY),
            (DownRight, GRAY),
            (Right, GRAY),
            (UpRight, GRAY),
            (Up, GRAY),
        ],
        "5Rating" => (0..=4).map(|n| (Bars(n), DARK)).collect(),
        "5Quarters" => (0..=4).map(|n| (Quarter(n), DARK)).collect(),
        "5Boxes" => (0..=4).map(|n| (Box(n), DARK)).collect(),
        _ => vec![(Kind::Circle, GRAY)],
    }
}

/// The shapes of icon `index` of a set of `count` icons in the box `at`.
pub(crate) fn shapes(set: &str, index: usize, count: usize, at: Rect) -> Vec<Shape> {
    let icons = icons_of(set);
    let (kind, hex) = icons
        .get(index.min(icons.len().saturating_sub(1)))
        .copied()
        .unwrap_or((Kind::Circle, GRAY));
    let _ = count;
    match kind {
        Kind::Circle => vec![filled(ellipse(6.0, 6.0, 5.5, at), hex)],
        Kind::Rimmed => vec![
            filled(ellipse(6.0, 6.0, 5.5, at), "595959"),
            filled(ellipse(6.0, 6.0, 4.0, at), hex),
        ],
        Kind::Up => vec![filled(
            polygon(
                &[
                    (6.0, 0.5),
                    (11.5, 6.5),
                    (7.8, 6.5),
                    (7.8, 11.5),
                    (4.2, 11.5),
                    (4.2, 6.5),
                    (0.5, 6.5),
                ],
                at,
            ),
            hex,
        )],
        Kind::Down => vec![filled(
            polygon(
                &[
                    (6.0, 11.5),
                    (11.5, 5.5),
                    (7.8, 5.5),
                    (7.8, 0.5),
                    (4.2, 0.5),
                    (4.2, 5.5),
                    (0.5, 5.5),
                ],
                at,
            ),
            hex,
        )],
        Kind::Right => vec![filled(
            polygon(
                &[
                    (11.5, 6.0),
                    (5.5, 11.5),
                    (5.5, 7.8),
                    (0.5, 7.8),
                    (0.5, 4.2),
                    (5.5, 4.2),
                    (5.5, 0.5),
                ],
                at,
            ),
            hex,
        )],
        Kind::UpRight => vec![filled(
            polygon(
                &[
                    (11.0, 1.0),
                    (11.0, 8.0),
                    (8.6, 5.6),
                    (2.6, 11.5),
                    (0.5, 9.4),
                    (6.4, 3.4),
                    (4.0, 1.0),
                ],
                at,
            ),
            hex,
        )],
        Kind::DownRight => vec![filled(
            polygon(
                &[
                    (11.0, 11.0),
                    (4.0, 11.0),
                    (6.4, 8.6),
                    (0.5, 2.6),
                    (2.6, 0.5),
                    (8.6, 6.4),
                    (11.0, 4.0),
                ],
                at,
            ),
            hex,
        )],
        Kind::Flag => vec![filled(
            polygon(
                &[
                    (2.0, 0.5),
                    (11.0, 0.5),
                    (8.0, 4.0),
                    (11.0, 7.5),
                    (3.5, 7.5),
                    (3.5, 11.5),
                    (2.0, 11.5),
                ],
                at,
            ),
            hex,
        )],
        Kind::TriangleUp => vec![filled(
            polygon(&[(6.0, 0.5), (11.5, 11.0), (0.5, 11.0)], at),
            hex,
        )],
        Kind::TriangleDown => vec![filled(
            polygon(&[(0.5, 1.0), (11.5, 1.0), (6.0, 11.5)], at),
            hex,
        )],
        Kind::Diamond => vec![filled(
            polygon(&[(6.0, 0.5), (11.5, 6.0), (6.0, 11.5), (0.5, 6.0)], at),
            hex,
        )],
        Kind::Check => vec![
            filled(ellipse(6.0, 6.0, 5.5, at), hex),
            Shape {
                path: polygon(&[(3.0, 6.2), (5.2, 8.4), (9.0, 3.8)], at),
                fill: None,
                stroke: Some(Color::WHITE),
            },
        ],
        Kind::Exclamation => vec![
            filled(polygon(&[(6.0, 0.5), (11.5, 11.0), (0.5, 11.0)], at), hex),
            filled(
                polygon(&[(5.2, 4.0), (6.8, 4.0), (6.4, 8.0), (5.6, 8.0)], at),
                "FFFFFF",
            ),
        ],
        Kind::Cross => vec![
            filled(ellipse(6.0, 6.0, 5.5, at), hex),
            Shape {
                path: polygon(&[(3.6, 3.6), (8.4, 8.4)], at),
                fill: None,
                stroke: Some(Color::WHITE),
            },
            Shape {
                path: polygon(&[(8.4, 3.6), (3.6, 8.4)], at),
                fill: None,
                stroke: Some(Color::WHITE),
            },
        ],
        Kind::Star(level) => {
            let mut shapes = vec![filled(
                polygon(
                    &[
                        (6.0, 0.5),
                        (7.6, 4.2),
                        (11.5, 4.5),
                        (8.5, 7.2),
                        (9.4, 11.2),
                        (6.0, 9.0),
                        (2.6, 11.2),
                        (3.5, 7.2),
                        (0.5, 4.5),
                        (4.4, 4.2),
                    ],
                    at,
                ),
                if level == 0 { GRAY } else { hex },
            )];
            if level == 1 {
                shapes.push(filled(
                    polygon(
                        &[
                            (6.0, 0.5),
                            (6.0, 9.0),
                            (2.6, 11.2),
                            (3.5, 7.2),
                            (0.5, 4.5),
                            (4.4, 4.2),
                        ],
                        at,
                    ),
                    GRAY,
                ));
            }
            shapes
        }
        Kind::Bars(filled_bars) => (0..4u8)
            .map(|bar| {
                let x = 0.5 + f64::from(bar) * 3.0;
                let height = 3.0 + f64::from(bar) * 2.7;
                filled(
                    polygon(
                        &[
                            (x, 11.5 - height),
                            (x + 2.2, 11.5 - height),
                            (x + 2.2, 11.5),
                            (x, 11.5),
                        ],
                        at,
                    ),
                    if bar < filled_bars { hex } else { "D0D0D0" },
                )
            })
            .collect(),
        Kind::Quarter(quarters) => {
            let mut shapes = vec![filled(ellipse(6.0, 6.0, 5.5, at), "D0D0D0")];
            let sectors: [&[(f64, f64)]; 4] = [
                &[(6.0, 6.0), (6.0, 0.5), (11.5, 6.0)],
                &[(6.0, 6.0), (11.5, 6.0), (6.0, 11.5)],
                &[(6.0, 6.0), (6.0, 11.5), (0.5, 6.0)],
                &[(6.0, 6.0), (0.5, 6.0), (6.0, 0.5)],
            ];
            for sector in sectors.iter().take(usize::from(quarters)) {
                shapes.push(filled(polygon(sector, at), hex));
            }
            shapes
        }
        Kind::Box(level) => {
            let mut shapes = vec![Shape {
                path: polygon(&[(1.0, 1.0), (11.0, 1.0), (11.0, 11.0), (1.0, 11.0)], at),
                fill: None,
                stroke: Some(rgb(hex)),
            }];
            if level > 0 {
                let height = 10.0 * f64::from(level) / 4.0;
                shapes.push(filled(
                    polygon(
                        &[
                            (1.0, 11.0 - height),
                            (11.0, 11.0 - height),
                            (11.0, 11.0),
                            (1.0, 11.0),
                        ],
                        at,
                    ),
                    hex,
                ));
            }
            shapes
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_set_has_an_icon_for_each_of_its_steps() {
        let at = Rect {
            x: 0.0,
            y: 0.0,
            width: 12.0,
            height: 12.0,
        };
        for (set, count) in [
            ("3Arrows", 3),
            ("3TrafficLights2", 3),
            ("3Symbols", 3),
            ("4Rating", 4),
            ("4TrafficLights", 4),
            ("5Arrows", 5),
            ("5Quarters", 5),
            ("5Boxes", 5),
        ] {
            assert_eq!(icons_of(set).len(), count, "{set}");
            for index in 0..count {
                assert!(!shapes(set, index, count, at).is_empty(), "{set} {index}");
            }
        }
    }
}
