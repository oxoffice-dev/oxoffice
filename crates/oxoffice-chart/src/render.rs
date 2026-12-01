//! Rendering a chart to positioned elements: geometry, axes, labels, legend and plots.

use super::*;

/// Backend-neutral plot geometry and the plot rectangle reserved inside a chart.
#[derive(Clone, Debug)]
pub struct ChartGeometry {
    pub plot_bounds: Rect,
    pub elements: Vec<PositionedElement>,
}

#[derive(Clone, Debug)]
struct AxisScale {
    domain: Domain,
    ticks: Vec<f64>,
}

#[derive(Clone, Copy, Debug)]
struct AxisMapping {
    domain: Domain,
    orientation: Orientation,
}

#[derive(Clone, Copy, Debug, Default)]
struct GeometryOptions {
    category_orientation: Orientation,
    value: Option<AxisMapping>,
    scatter_x: Option<AxisMapping>,
    scatter_y: Option<AxisMapping>,
}

#[derive(Default)]
struct ChartAnnotations {
    gridlines: Vec<PositionedElement>,
    axis_lines: Vec<PositionedElement>,
    ticks: Vec<PositionedElement>,
    labels: Vec<PositionedElement>,
}

/// Converts one supported typed chart into a labelled backend-neutral group.
/// Dates on axes and in labels are counted in the chart space's date system
/// (`c:date1904`).
pub fn render_chart(
    chart_space: &CT_ChartSpace,
    bounds: Rect,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
    fonts: &mut FontManager,
) -> Result<GroupElement> {
    render_chart_noted(chart_space, bounds, theme, color_map, fonts).map(|(group, _)| group)
}

/// [`render_chart`], and what the file holds that the drawing leaves out, in
/// plain words each fit to follow "the chart: ".
pub fn render_chart_noted(
    chart_space: &CT_ChartSpace,
    bounds: Rect,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
    fonts: &mut FontManager,
) -> Result<(GroupElement, Vec<String>)> {
    render_chart_noted_in(
        chart_space,
        bounds,
        theme,
        color_map,
        fonts,
        Locale::default(),
    )
}

/// [`render_chart_noted`] with the numbers and dates of the axes and labels
/// written in `locale`: its separators and the names of an untagged date code.
pub fn render_chart_noted_in(
    chart_space: &CT_ChartSpace,
    bounds: Rect,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
    fonts: &mut FontManager,
    locale: Locale,
) -> Result<(GroupElement, Vec<String>)> {
    let mut notes = Vec::new();
    let chart = &chart_space.chart;
    let numbers = FormatOptions::default()
        .with_date_system(chart_space.date_system()?)
        .with_locale(locale);
    let plots = chart.plot_area.plots()?;
    let plot = plots
        .first()
        .ok_or_else(|| ChartError::MissingElement("c:plot".to_owned()))?;
    plot.validate()?;
    require_cached_series(plot)?;
    let title = layout_title(
        chart_space,
        plots,
        bounds,
        theme,
        color_map,
        fonts,
        &mut notes,
    )?;
    let below_title = title.as_ref().map_or(bounds, |title| title.below(bounds));
    let legend_layout = layout_legend(chart, plot, below_title, fonts)?;
    let plot_bounds = legend_layout.plot;
    let series_colours = resolve_series_colours(plot, theme, color_map)?;
    let mut axes = chart.plot_area.axes()?;
    orient_axes(plot, &mut axes);
    let options = geometry_options(plot, &axes, chart.disp_blanks_as)?;
    let plot_children = render_plot_geometry(
        plot,
        plot_bounds,
        chart.disp_blanks_as,
        options,
        &series_colours,
    )?;
    if plot_children.is_empty() && !plot_can_render_without_marks(plot) {
        return Err(ChartError::InvalidValue {
            element: "c:plotArea".to_owned(),
            value: "plot has no renderable cached data".to_owned(),
        });
    }

    let mut chart_annotations = render_axes_and_labels(
        plot,
        &axes,
        plot_bounds,
        chart.disp_blanks_as,
        &numbers,
        fonts,
    )?;
    let mut annotations = Vec::new();
    render_data_labels(
        plot,
        plot_bounds,
        chart.disp_blanks_as,
        options,
        &numbers,
        fonts,
        &mut chart_annotations.labels,
    )?;
    render_legend(
        legend_layout,
        &series_colours,
        &mut annotations,
        &mut chart_annotations.labels,
    );
    if let Some(title) = title {
        chart_annotations
            .labels
            .extend(title.runs.into_iter().map(PositionedElement::Text));
    }

    validate_geometry_coordinates(&chart_annotations.gridlines)?;
    validate_geometry_coordinates(&plot_children)?;
    validate_geometry_coordinates(&chart_annotations.axis_lines)?;
    validate_geometry_coordinates(&chart_annotations.ticks)?;
    validate_geometry_coordinates(&annotations)?;
    let mut children = chart_annotations.gridlines;
    children.push(PositionedElement::Group(GroupElement {
        transform: Transform::IDENTITY,
        clip: Some(Path::rect(plot_bounds)),
        opacity: 1.0,
        effects: Vec::new(),
        children: plot_children,
    }));
    children.extend(chart_annotations.axis_lines);
    children.extend(chart_annotations.ticks);
    children.extend(annotations);
    children.extend(chart_annotations.labels);
    let group = GroupElement {
        transform: Transform::IDENTITY,
        clip: None,
        opacity: 1.0,
        effects: Vec::new(),
        children,
    };
    Ok((group, notes))
}

/// Shapes the stable label used inside a visible unsupported-chart fallback.
pub fn render_chart_placeholder(bounds: Rect, fonts: &mut FontManager) -> Result<GroupElement> {
    if !bounds.width.is_finite()
        || !bounds.height.is_finite()
        || bounds.width <= 0.0
        || bounds.height <= 0.0
    {
        return Err(ChartError::InvalidValue {
            element: "chart fallback bounds".to_owned(),
            value: "width and height must be finite and positive".to_owned(),
        });
    }
    let label = shape_label(
        fonts,
        "Unsupported chart",
        Point {
            x: 4.0,
            y: (bounds.height / 2.0).max(9.0),
        },
    )?;
    Ok(GroupElement {
        transform: Transform::IDENTITY,
        clip: Some(Path::rect(Rect {
            x: 0.0,
            y: 0.0,
            width: bounds.width,
            height: bounds.height,
        })),
        opacity: 1.0,
        effects: Vec::new(),
        children: vec![PositionedElement::Text(label)],
    })
}

/// Converts one supported typed chart into chart-local backend-neutral paths.
pub fn render_geometry(
    chart: &CT_Chart,
    bounds: Rect,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
) -> Result<ChartGeometry> {
    let plot_bounds = geometry_plot_bounds(bounds)?;
    let plots = chart.plot_area.plots()?;
    let plot = plots
        .first()
        .ok_or_else(|| ChartError::MissingElement("c:plot".to_owned()))?;
    plot.validate()?;
    require_cached_series(plot)?;
    let series_colours = resolve_series_colours(plot, theme, color_map)?;
    let children = render_plot_geometry(
        plot,
        plot_bounds,
        chart.disp_blanks_as,
        geometry_options(plot, &[], chart.disp_blanks_as)?,
        &series_colours,
    )?;
    if children.is_empty() && !plot_can_render_without_marks(plot) {
        return Err(ChartError::InvalidValue {
            element: "c:plotArea".to_owned(),
            value: "plot has no renderable cached data".to_owned(),
        });
    }
    validate_geometry_coordinates(&children)?;
    Ok(ChartGeometry {
        plot_bounds,
        elements: vec![PositionedElement::Group(GroupElement {
            transform: Transform::IDENTITY,
            clip: None,
            opacity: 1.0,
            effects: Vec::new(),
            children,
        })],
    })
}

fn plot_can_render_without_marks(plot: &Plot) -> bool {
    matches!(
        plot,
        Plot::Radar { series, .. }
            if series
                .iter()
                .any(|series| !series.values.values.is_empty())
    )
}

fn geometry_plot_bounds(bounds: Rect) -> Result<Rect> {
    if ![bounds.x, bounds.y, bounds.width, bounds.height]
        .into_iter()
        .all(f64::is_finite)
        || bounds.width <= 0.0
        || bounds.height <= 0.0
        || !(bounds.x + bounds.width).is_finite()
        || !(bounds.y + bounds.height).is_finite()
    {
        return Err(ChartError::InvalidValue {
            element: "chart geometry bounds".to_owned(),
            value: format!(
                "x={}, y={}, width={}, height={}",
                bounds.x, bounds.y, bounds.width, bounds.height
            ),
        });
    }
    let plot_bounds = Rect {
        x: bounds.x + PLOT_MARGIN_LEFT,
        y: bounds.y + PLOT_MARGIN_TOP,
        width: bounds.width - PLOT_MARGIN_LEFT - PLOT_MARGIN_RIGHT,
        height: bounds.height - PLOT_MARGIN_TOP - PLOT_MARGIN_BOTTOM,
    };
    if ![
        plot_bounds.x,
        plot_bounds.y,
        plot_bounds.width,
        plot_bounds.height,
        plot_bounds.x + plot_bounds.width,
        plot_bounds.y + plot_bounds.height,
    ]
    .into_iter()
    .all(f64::is_finite)
        || plot_bounds.width <= 0.0
        || plot_bounds.height <= 0.0
    {
        return Err(ChartError::InvalidValue {
            element: "chart geometry bounds".to_owned(),
            value: "chart is too small for the fixed plot margins".to_owned(),
        });
    }
    Ok(plot_bounds)
}

fn geometry_options(plot: &Plot, axes: &[Axis], blanks: DispBlanksAs) -> Result<GeometryOptions> {
    let mut options = GeometryOptions::default();
    if let Some(category_axis) = axes.iter().find(|axis| axis.kind != AxisKind::Value) {
        options.category_orientation = category_axis.scaling.orientation;
    }

    if let Plot::Scatter { axis_ids, .. } = plot {
        let (x_domain, y_domain) = scatter_domains(plot, blanks)?;
        if let Some(axis) = axes.iter().find(|axis| axis.id == axis_ids[0]) {
            options.scatter_x = Some(axis_mapping(axis, x_domain)?);
        }
        if let Some(axis) = axes.iter().find(|axis| axis.id == axis_ids[1]) {
            options.scatter_y = Some(axis_mapping(axis, y_domain)?);
        }
    } else if let Some(domain) = plot_value_domain(plot, blanks)? {
        options.value = Some(
            axes.iter()
                .find(|axis| axis.kind == AxisKind::Value)
                .map(|axis| axis_mapping(axis, domain))
                .transpose()?
                .unwrap_or(AxisMapping {
                    domain,
                    orientation: Orientation::MinMax,
                }),
        );
    }
    Ok(options)
}

fn axis_mapping(axis: &Axis, extent: Domain) -> Result<AxisMapping> {
    if axis.scaling.log_base.is_some() {
        return Err(ChartError::InvalidValue {
            element: "c:scaling/c:logBase".to_owned(),
            value: "native chart rendering currently supports linear axes".to_owned(),
        });
    }
    let scale = nice_number_scale(extent, axis.scaling.minimum, axis.scaling.maximum, 6)?;
    Ok(AxisMapping {
        domain: scale.domain,
        orientation: axis.scaling.orientation,
    })
}

fn plot_value_domain(plot: &Plot, blanks: DispBlanksAs) -> Result<Option<Domain>> {
    let domain = match plot {
        Plot::Bar {
            grouping, series, ..
        } => {
            let logical = logical_series_values(series)?;
            let stacked = matches!(grouping, BarGrouping::Stacked | BarGrouping::PercentStacked);
            let layers =
                stacked_series_bounds(&logical, stacked, *grouping == BarGrouping::PercentStacked)?;
            domain_from_layers(&layers)?
        }
        Plot::Line {
            grouping, series, ..
        } => {
            let logical = logical_series_values(series)?;
            if *grouping == Grouping::Standard {
                let values = if blanks == DispBlanksAs::Zero {
                    zero_filled_series(&logical, series_category_count(series)?)
                        .into_iter()
                        .flat_map(|(_, points)| points.into_iter().map(|(_, value)| value))
                        .collect::<Vec<_>>()
                } else {
                    logical
                        .into_iter()
                        .flat_map(|(_, points)| points.into_iter().map(|(_, value)| value))
                        .collect::<Vec<_>>()
                };
                data_domain(&values, false)?
            } else {
                let layers =
                    stacked_series_bounds(&logical, true, *grouping == Grouping::PercentStacked)?;
                domain_from_layers(&layers)?
            }
        }
        Plot::Area {
            grouping, series, ..
        } => {
            let logical = logical_series_values(series)?;
            let layers = stacked_series_bounds(
                &logical,
                *grouping != Grouping::Standard,
                *grouping == Grouping::PercentStacked,
            )?;
            domain_from_layers(&layers)?
        }
        Plot::Radar { series, .. } => {
            let values = series
                .iter()
                .flat_map(|series| series.values.values.iter().copied())
                .collect::<Vec<_>>();
            data_domain(&values, true)?
        }
        Plot::Pie { .. } | Plot::Doughnut { .. } | Plot::Scatter { .. } => return Ok(None),
    };
    Ok(Some(domain))
}

fn scatter_domains(plot: &Plot, blanks: DispBlanksAs) -> Result<(Domain, Domain)> {
    let Plot::Scatter { series, .. } = plot else {
        return Err(ChartError::UnexpectedElement("non-scatter plot".to_owned()));
    };
    let mut x_values = Vec::new();
    let mut y_values = Vec::new();
    for series in series {
        for (_, x, y) in scatter_render_points(series, blanks)? {
            x_values.push(x);
            y_values.push(y);
        }
    }
    Ok((
        data_domain(&x_values, false)?,
        data_domain(&y_values, false)?,
    ))
}

fn render_axes_and_labels(
    plot: &Plot,
    axes: &[Axis],
    bounds: Rect,
    blanks: DispBlanksAs,
    numbers: &FormatOptions,
    fonts: &mut FontManager,
) -> Result<ChartAnnotations> {
    if matches!(plot, Plot::Radar { .. }) {
        return render_radar_axes_and_labels(plot, axes, bounds, blanks, numbers, fonts);
    }
    let mut annotations = ChartAnnotations::default();
    let series = plot_series(plot);
    let category_count = if series.is_empty() {
        1
    } else {
        series_category_count(series)?
    };
    for axis in axes {
        if axis.deleted {
            continue;
        }
        axis_line(&mut annotations.axis_lines, bounds, axis.position);
        if axis.kind == AxisKind::Value {
            let extent = axis_extent(plot, axis, blanks)?;
            let scale = nice_number_scale(extent, axis.scaling.minimum, axis.scaling.maximum, 6)?;
            for tick in &scale.ticks {
                let coordinate = axis_tick_coordinate(
                    *tick,
                    scale.domain,
                    bounds,
                    axis.position,
                    axis.scaling.orientation,
                )?;
                if axis.major_gridlines.is_some() {
                    major_gridline(
                        &mut annotations.gridlines,
                        bounds,
                        axis.position,
                        coordinate,
                    );
                }
                axis_tick(
                    &mut annotations.ticks,
                    bounds,
                    axis.position,
                    coordinate,
                    axis.major_tick_mark,
                );
                if axis.tick_label_position != TickLabelPosition::None {
                    let text = format_axis_value(axis.number_format.as_ref(), *tick, numbers)?;
                    let origin = tick_label_origin(
                        bounds,
                        axis.position,
                        axis.tick_label_position,
                        coordinate,
                    );
                    annotations
                        .labels
                        .push(PositionedElement::Text(shape_label_with_properties(
                            fonts,
                            &text,
                            origin,
                            axis.tx_pr.as_ref(),
                        )?));
                }
            }
        } else {
            let count = category_count;
            if count > MAX_CATEGORY_ANNOTATIONS {
                return Err(ChartError::InvalidValue {
                    element: "c:catAx annotations".to_owned(),
                    value: format!(
                        "logical category count {count} exceeds {MAX_CATEGORY_ANNOTATIONS}"
                    ),
                });
            }
            let category_labels: BTreeMap<_, _> = if axis.tick_label_position
                != TickLabelPosition::None
            {
                series
                    .first()
                    .map(|series| series_categories(series, axis.number_format.as_ref(), numbers))
                    .transpose()?
                    .unwrap_or_default()
                    .into_iter()
                    .collect()
            } else {
                BTreeMap::new()
            };
            for logical_index in 0..count {
                let index = oriented_category_index(logical_index, count, axis.scaling.orientation);
                let fraction = (index as f64 + 0.5) / count as f64;
                let coordinate =
                    if matches!(axis.position, AxisPosition::Bottom | AxisPosition::Top) {
                        bounds.x + fraction * bounds.width
                    } else {
                        bounds.y + fraction * bounds.height
                    };
                if axis.major_gridlines.is_some() {
                    major_gridline(
                        &mut annotations.gridlines,
                        bounds,
                        axis.position,
                        coordinate,
                    );
                }
                axis_tick(
                    &mut annotations.ticks,
                    bounds,
                    axis.position,
                    coordinate,
                    axis.major_tick_mark,
                );
                if axis.tick_label_position != TickLabelPosition::None
                    && let Some(text) = category_labels.get(&logical_index)
                {
                    let origin = tick_label_origin(
                        bounds,
                        axis.position,
                        axis.tick_label_position,
                        coordinate,
                    );
                    annotations
                        .labels
                        .push(PositionedElement::Text(shape_label_with_properties(
                            fonts,
                            text,
                            origin,
                            axis.tx_pr.as_ref(),
                        )?));
                }
            }
        }
    }
    Ok(annotations)
}

fn render_radar_axes_and_labels(
    plot: &Plot,
    axes: &[Axis],
    bounds: Rect,
    blanks: DispBlanksAs,
    numbers: &FormatOptions,
    fonts: &mut FontManager,
) -> Result<ChartAnnotations> {
    let mut annotations = ChartAnnotations::default();
    let series = plot_series(plot);
    let count = series_category_count(series)?;
    if count > MAX_CATEGORY_ANNOTATIONS {
        return Err(ChartError::InvalidValue {
            element: "c:radarChart annotations".to_owned(),
            value: format!("logical category count {count} exceeds {MAX_CATEGORY_ANNOTATIONS}"),
        });
    }
    let center = Point {
        x: bounds.x + bounds.width / 2.0,
        y: bounds.y + bounds.height / 2.0,
    };
    let radius = bounds.width.min(bounds.height) / 2.0;
    for axis in axes {
        if axis.deleted {
            continue;
        }
        if axis.kind == AxisKind::Value {
            let scale = nice_number_scale(
                axis_extent(plot, axis, blanks)?,
                axis.scaling.minimum,
                axis.scaling.maximum,
                6,
            )?;
            annotations.axis_lines.push(stroked_segment(
                center,
                radial_point(center, radius, 0, count),
                Color::BLACK,
                1.0,
            ));
            for tick in &scale.ticks {
                let distance =
                    normalized_value_oriented(*tick, scale.domain, axis.scaling.orientation)?
                        * radius;
                if axis.major_gridlines.is_some() && distance > 0.0 {
                    let points: Vec<_> = (0..count)
                        .map(|index| radial_point(center, distance, index, count))
                        .collect();
                    annotations
                        .gridlines
                        .push(PositionedElement::Path(PathElement {
                            path: polyline_path(&points, true),
                            fill: None,
                            stroke: Some(Stroke::new(
                                Paint::Solid(Color {
                                    r: 0.82,
                                    g: 0.82,
                                    b: 0.82,
                                    a: 1.0,
                                }),
                                0.5,
                            )),
                        }));
                }
                radar_value_tick(
                    &mut annotations.ticks,
                    center,
                    distance,
                    axis.major_tick_mark,
                );
                let origin = match axis.tick_label_position {
                    TickLabelPosition::High => Some(Point {
                        x: center.x + radius + 4.0,
                        y: center.y - distance + 3.0,
                    }),
                    TickLabelPosition::Low => Some(Point {
                        x: center.x - radius - 30.0,
                        y: center.y - distance + 3.0,
                    }),
                    TickLabelPosition::NextTo => Some(Point {
                        x: center.x + 4.0,
                        y: center.y - distance + 3.0,
                    }),
                    TickLabelPosition::None => None,
                };
                if let Some(origin) = origin {
                    let text = format_axis_value(axis.number_format.as_ref(), *tick, numbers)?;
                    annotations
                        .labels
                        .push(PositionedElement::Text(shape_label_with_properties(
                            fonts,
                            &text,
                            origin,
                            axis.tx_pr.as_ref(),
                        )?));
                }
            }
        } else {
            let category_labels: BTreeMap<_, _> = if axis.tick_label_position
                != TickLabelPosition::None
            {
                series
                    .first()
                    .map(|series| series_categories(series, axis.number_format.as_ref(), numbers))
                    .transpose()?
                    .unwrap_or_default()
                    .into_iter()
                    .collect()
            } else {
                BTreeMap::new()
            };
            for logical_index in 0..count {
                let index = oriented_category_index(logical_index, count, axis.scaling.orientation);
                let end = radial_point(center, radius, index, count);
                annotations
                    .axis_lines
                    .push(stroked_segment(center, end, Color::BLACK, 1.0));
                radar_category_tick(
                    &mut annotations.ticks,
                    center,
                    radius,
                    index,
                    count,
                    axis.major_tick_mark,
                );
                if let Some(text) = category_labels.get(&logical_index) {
                    let Some(origin) = radar_category_label_origin(
                        bounds,
                        center,
                        radius,
                        index,
                        count,
                        axis.tick_label_position,
                    ) else {
                        continue;
                    };
                    annotations
                        .labels
                        .push(PositionedElement::Text(shape_label_with_properties(
                            fonts,
                            text,
                            origin,
                            axis.tx_pr.as_ref(),
                        )?));
                }
            }
        }
    }
    Ok(annotations)
}

fn radar_category_label_origin(
    bounds: Rect,
    center: Point,
    radius: f64,
    index: usize,
    count: usize,
    position: TickLabelPosition,
) -> Option<Point> {
    let label_radius = match position {
        TickLabelPosition::High => radius + 18.0,
        TickLabelPosition::Low => (radius - 10.0).max(0.0),
        TickLabelPosition::NextTo => radius + 10.0,
        TickLabelPosition::None => return None,
    };
    let label = radial_point(center, label_radius, index, count);
    let mut origin = Point {
        x: label.x - 4.0,
        y: label.y + 3.0,
    };
    if position == TickLabelPosition::High {
        origin.x = origin.x.clamp(
            bounds.x - PLOT_MARGIN_LEFT,
            bounds.x + bounds.width + PLOT_MARGIN_RIGHT,
        );
        origin.y = origin.y.clamp(
            bounds.y - PLOT_MARGIN_TOP,
            bounds.y + bounds.height + PLOT_MARGIN_BOTTOM,
        );
    }
    Some(origin)
}

fn radar_value_tick(
    elements: &mut Vec<PositionedElement>,
    center: Point,
    distance: f64,
    mark: TickMark,
) {
    let (left, right) = match mark {
        TickMark::None => return,
        TickMark::Inside => (4.0, 0.0),
        TickMark::Outside => (0.0, 4.0),
        TickMark::Cross => (2.0, 2.0),
    };
    let y = center.y - distance;
    elements.push(stroked_segment(
        Point {
            x: center.x - left,
            y,
        },
        Point {
            x: center.x + right,
            y,
        },
        Color::BLACK,
        1.0,
    ));
}

fn radar_category_tick(
    elements: &mut Vec<PositionedElement>,
    center: Point,
    radius: f64,
    index: usize,
    count: usize,
    mark: TickMark,
) {
    let (inside, outside) = match mark {
        TickMark::None => return,
        TickMark::Inside => (4.0, 0.0),
        TickMark::Outside => (0.0, 4.0),
        TickMark::Cross => (2.0, 2.0),
    };
    elements.push(stroked_segment(
        radial_point(center, radius - inside, index, count),
        radial_point(center, radius + outside, index, count),
        Color::BLACK,
        1.0,
    ));
}

fn axis_extent(plot: &Plot, axis: &Axis, blanks: DispBlanksAs) -> Result<Domain> {
    if let Plot::Scatter { axis_ids, .. } = plot {
        let (x, y) = scatter_domains(plot, blanks)?;
        return Ok(if axis.id == axis_ids[0] { x } else { y });
    }
    plot_value_domain(plot, blanks)?.ok_or_else(|| ChartError::InvalidValue {
        element: "chart axis".to_owned(),
        value: "axis-free plot supplied an axis".to_owned(),
    })
}

fn axis_tick_coordinate(
    value: f64,
    domain: Domain,
    bounds: Rect,
    position: AxisPosition,
    orientation: Orientation,
) -> Result<f64> {
    if matches!(position, AxisPosition::Bottom | AxisPosition::Top) {
        map_x_oriented(value, domain, bounds, orientation)
    } else {
        map_y_oriented(value, domain, bounds, orientation)
    }
}

fn axis_line(elements: &mut Vec<PositionedElement>, bounds: Rect, position: AxisPosition) {
    let (start, end) = match position {
        AxisPosition::Bottom => (
            Point {
                x: bounds.x,
                y: bounds.y + bounds.height,
            },
            Point {
                x: bounds.x + bounds.width,
                y: bounds.y + bounds.height,
            },
        ),
        AxisPosition::Top => (
            Point {
                x: bounds.x,
                y: bounds.y,
            },
            Point {
                x: bounds.x + bounds.width,
                y: bounds.y,
            },
        ),
        AxisPosition::Left => (
            Point {
                x: bounds.x,
                y: bounds.y,
            },
            Point {
                x: bounds.x,
                y: bounds.y + bounds.height,
            },
        ),
        AxisPosition::Right => (
            Point {
                x: bounds.x + bounds.width,
                y: bounds.y,
            },
            Point {
                x: bounds.x + bounds.width,
                y: bounds.y + bounds.height,
            },
        ),
    };
    elements.push(stroked_segment(start, end, Color::BLACK, 1.0));
}

fn major_gridline(
    elements: &mut Vec<PositionedElement>,
    bounds: Rect,
    position: AxisPosition,
    coordinate: f64,
) {
    let (start, end) = if matches!(position, AxisPosition::Bottom | AxisPosition::Top) {
        (
            Point {
                x: coordinate,
                y: bounds.y,
            },
            Point {
                x: coordinate,
                y: bounds.y + bounds.height,
            },
        )
    } else {
        (
            Point {
                x: bounds.x,
                y: coordinate,
            },
            Point {
                x: bounds.x + bounds.width,
                y: coordinate,
            },
        )
    };
    elements.push(stroked_segment(
        start,
        end,
        Color {
            r: 0.82,
            g: 0.82,
            b: 0.82,
            a: 1.0,
        },
        0.5,
    ));
}

fn axis_tick(
    elements: &mut Vec<PositionedElement>,
    bounds: Rect,
    position: AxisPosition,
    coordinate: f64,
    mark: TickMark,
) {
    let (inside, outside) = match mark {
        TickMark::None => return,
        TickMark::Inside => (4.0, 0.0),
        TickMark::Outside => (0.0, 4.0),
        TickMark::Cross => (2.0, 2.0),
    };
    let (start, end) = match position {
        AxisPosition::Bottom => (
            Point {
                x: coordinate,
                y: bounds.y + bounds.height - inside,
            },
            Point {
                x: coordinate,
                y: bounds.y + bounds.height + outside,
            },
        ),
        AxisPosition::Top => (
            Point {
                x: coordinate,
                y: bounds.y + inside,
            },
            Point {
                x: coordinate,
                y: bounds.y - outside,
            },
        ),
        AxisPosition::Left => (
            Point {
                x: bounds.x + inside,
                y: coordinate,
            },
            Point {
                x: bounds.x - outside,
                y: coordinate,
            },
        ),
        AxisPosition::Right => (
            Point {
                x: bounds.x + bounds.width - inside,
                y: coordinate,
            },
            Point {
                x: bounds.x + bounds.width + outside,
                y: coordinate,
            },
        ),
    };
    elements.push(stroked_segment(start, end, Color::BLACK, 1.0));
}

fn tick_label_origin(
    bounds: Rect,
    axis_position: AxisPosition,
    label_position: TickLabelPosition,
    coordinate: f64,
) -> Point {
    let side = match label_position {
        TickLabelPosition::NextTo => axis_position,
        TickLabelPosition::High => {
            if matches!(axis_position, AxisPosition::Bottom | AxisPosition::Top) {
                AxisPosition::Top
            } else {
                AxisPosition::Right
            }
        }
        TickLabelPosition::Low => {
            if matches!(axis_position, AxisPosition::Bottom | AxisPosition::Top) {
                AxisPosition::Bottom
            } else {
                AxisPosition::Left
            }
        }
        TickLabelPosition::None => axis_position,
    };
    match side {
        AxisPosition::Bottom => Point {
            x: coordinate - 4.0,
            y: bounds.y + bounds.height + 12.0,
        },
        AxisPosition::Top => Point {
            x: coordinate - 4.0,
            y: bounds.y - 4.0,
        },
        AxisPosition::Left => Point {
            x: bounds.x - 30.0,
            y: coordinate + 3.0,
        },
        AxisPosition::Right => Point {
            x: bounds.x + bounds.width + 4.0,
            y: coordinate + 3.0,
        },
    }
}

fn format_axis_value(
    format: Option<&NumberFormat>,
    value: f64,
    numbers: &FormatOptions,
) -> Result<String> {
    match format {
        Some(format) => format_or_general(format, value, numbers),
        None => Ok(general(value, numbers)),
    }
}

fn general(value: f64, numbers: &FormatOptions) -> String {
    oxoffice_numfmt::NumberFormat::general()
        .format_number(value, numbers)
        .text
}

/// A code Excel cannot read shows its values as General, as in Excel.
fn format_or_general(format: &NumberFormat, value: f64, numbers: &FormatOptions) -> Result<String> {
    match format.format_value(value, numbers) {
        Err(ChartError::InvalidValue { element, .. })
            if element == "c:numFmt/@formatCode projection" && value.is_finite() =>
        {
            Ok(general(value, numbers))
        }
        result => result,
    }
}
/// The label and axis codes the chart does not support
/// ([`NumberFormat::is_supported`]), whose values show as General,
/// deduplicated in plot, point and axis source order.
pub fn unsupported_number_formats(chart: &CT_Chart) -> Result<Vec<String>> {
    let mut codes = Vec::new();
    let mut note = |format: &NumberFormat| {
        if !format.is_supported() && !codes.contains(&format.format_code) {
            codes.push(format.format_code.clone());
        }
    };
    for plot in chart.plot_area.plots()? {
        let mut sets = plot_data_labels(plot).into_iter().collect::<Vec<_>>();
        for series in plot_series(plot) {
            sets.extend(series.data_labels.as_ref());
        }
        for labels in &sets {
            labels.number_format.iter().for_each(&mut note);
        }
        for series in plot_series(plot) {
            if let Some(AxisData::Numeric(data)) = &series.categories {
                note(&NumberFormat::new(data.format_code.clone(), false)?);
            }
        }
        for labels in sets {
            // Validate existing duplicate/index policy, then walk physical raw order.
            point_label_overrides(labels)?;
            let mut namespaces = chart_namespace_defaults();
            for (name, uri) in &labels.namespace_declarations {
                if name == "xmlns" {
                    upsert_namespace_binding(&mut namespaces, Vec::new(), uri.clone());
                } else if let Some(prefix) = name.strip_prefix("xmlns:") {
                    upsert_namespace_binding(
                        &mut namespaces,
                        prefix.as_bytes().to_vec(),
                        uri.clone(),
                    );
                }
            }
            for raw in labels.raw_children.at(0) {
                if chart_root_local(raw, &namespaces)?.as_deref() == Some(b"dLbl") {
                    parse_point_label_override(raw, &namespaces)?
                        .number_format
                        .iter()
                        .for_each(&mut note);
                }
            }
        }
    }
    for axis in chart.plot_area.axes()? {
        axis.number_format.iter().for_each(&mut note);
    }
    Ok(codes)
}

fn shape_label(fonts: &mut FontManager, text: &str, origin: Point) -> Result<GlyphRun> {
    shape_label_with_properties(fonts, text, origin, None)
}

fn shape_label_with_properties(
    fonts: &mut FontManager,
    text: &str,
    origin: Point,
    properties: Option<&CT_TextBody>,
) -> Result<GlyphRun> {
    const FAMILY: &str = "Carlito";
    const SIZE: f64 = 9.0;
    let properties = properties.and_then(chart_text_properties);
    let family = properties
        .and_then(|properties| properties.latin.as_ref())
        .map(|font| font.typeface.as_str())
        .unwrap_or(FAMILY);
    let size = properties
        .and_then(|properties| properties.font_size)
        .map(|size| f64::from(size) / 100.0)
        .unwrap_or(SIZE);
    let bold = properties
        .and_then(|properties| properties.bold)
        .unwrap_or(false);
    let italic = properties
        .and_then(|properties| properties.italic)
        .unwrap_or(false);
    shape_run(fonts, text, origin, family, size, bold, italic)
}

fn shape_run(
    fonts: &mut FontManager,
    text: &str,
    origin: Point,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> Result<GlyphRun> {
    let font_id = fonts
        .resolve_font_for_text(Some(family), bold, italic, text)
        .map_err(|error| ChartError::InvalidValue {
            element: "chart label font".to_owned(),
            value: error.to_string(),
        })?;
    let shaped =
        fonts
            .shape_text(font_id, text, size)
            .map_err(|error| ChartError::InvalidValue {
                element: "chart label shaping".to_owned(),
                value: error.to_string(),
            })?;
    Ok(GlyphRun {
        origin,
        font_id,
        font_size: size,
        glyph_ids: shaped.glyph_ids,
        advances: shaped.advances,
        text: text.to_owned(),
        source: None,
        color: Color::BLACK,
        bold,
        italic,
        field_kind: None,
        field_source: None,
        note: None,
        note_reference_source: None,
        tab_aligned: None,
    })
}

fn chart_text_properties(body: &CT_TextBody) -> Option<&CT_TextCharacterProperties> {
    body.paragraphs()
        .first()
        .and_then(|paragraph| paragraph.properties.as_ref())
        .and_then(|properties| properties.default_run_properties.as_ref())
}

fn stroked_segment(start: Point, end: Point, color: Color, width: f64) -> PositionedElement {
    PositionedElement::Path(PathElement {
        path: Path {
            commands: vec![PathCommand::MoveTo(start), PathCommand::LineTo(end)],
            fill_rule: FillRule::NonZero,
        },
        fill: None,
        stroke: Some(Stroke::new(Paint::Solid(color), width)),
    })
}

fn plot_series(plot: &Plot) -> &[Series] {
    match plot {
        Plot::Bar { series, .. }
        | Plot::Line { series, .. }
        | Plot::Pie { series, .. }
        | Plot::Doughnut { series, .. }
        | Plot::Area { series, .. }
        | Plot::Scatter { series, .. }
        | Plot::Radar { series, .. } => series,
    }
}

/// Puts the axes of a bar, line or area plot where its direction says: Excel
/// draws the category axis along the bottom of a column chart and down the
/// side of a bar chart whatever `c:axPos` holds, and openpyxl writes `l` for
/// the category axis of every chart.
fn orient_axes(plot: &Plot, axes: &mut [Axis]) {
    let categories_horizontal = match plot {
        Plot::Bar { direction, .. } => *direction == BarDirection::Column,
        Plot::Line { .. } | Plot::Area { .. } => true,
        _ => return,
    };
    for axis in axes {
        let horizontal = (axis.kind == AxisKind::Value) != categories_horizontal;
        let is_horizontal = matches!(axis.position, AxisPosition::Bottom | AxisPosition::Top);
        if horizontal != is_horizontal {
            axis.position = if horizontal {
                AxisPosition::Bottom
            } else {
                AxisPosition::Left
            };
        }
    }
}

/// Refuses a plot whose series have values the chart part does not carry.
fn require_cached_series(plot: &Plot) -> Result<()> {
    plot_series(plot)
        .iter()
        .try_for_each(Series::require_caches)
}

fn plot_data_labels(plot: &Plot) -> Option<&CT_DLbls> {
    match plot {
        Plot::Bar { data_labels, .. }
        | Plot::Line { data_labels, .. }
        | Plot::Pie { data_labels, .. }
        | Plot::Doughnut { data_labels, .. }
        | Plot::Area { data_labels, .. }
        | Plot::Scatter { data_labels, .. }
        | Plot::Radar { data_labels, .. } => data_labels.as_ref(),
    }
}

fn series_categories(
    series: &Series,
    number_format: Option<&NumberFormat>,
    numbers: &FormatOptions,
) -> Result<Vec<(usize, String)>> {
    let Some(categories) = &series.categories else {
        return Ok(Vec::new());
    };
    match categories {
        AxisData::String(data) => {
            let (_, indexes) = cache_layout(&data.markup, data.values.len())?;
            indexes
                .into_iter()
                .zip(&data.values)
                .map(|(index, value)| {
                    usize::try_from(index)
                        .map(|index| (index, value.clone()))
                        .map_err(|_| ChartError::InvalidValue {
                            element: "c:cat/c:pt/@idx".to_owned(),
                            value: index.to_string(),
                        })
                })
                .collect()
        }
        AxisData::Numeric(data) => {
            let (_, indexes) = cache_layout(&data.markup, data.values.len())?;
            let cache_format;
            let format = if let Some(format) = number_format {
                format
            } else {
                cache_format = NumberFormat::new(data.format_code.clone(), false)?;
                &cache_format
            };
            indexes
                .into_iter()
                .zip(&data.values)
                .map(|(index, value)| {
                    let index = usize::try_from(index).map_err(|_| ChartError::InvalidValue {
                        element: "c:cat/c:pt/@idx".to_owned(),
                        value: index.to_string(),
                    })?;
                    let text = format_or_general(format, *value, numbers)?;
                    Ok((index, text))
                })
                .collect()
        }
    }
}

/// The name the file gives the series: the cached text of a reference, else
/// the literal Excel writes when a name is typed (`c:tx` holding `c:v`).
fn series_label(series: &Series) -> Option<String> {
    series
        .name
        .as_ref()
        .and_then(|name| name.values.first())
        .cloned()
        .or_else(|| {
            series
                .opaque_name
                .then(|| chart_literal_name(series).ok())
                .flatten()
        })
}

fn series_name(series: &Series, index: usize) -> String {
    series_label(series).unwrap_or_else(|| format!("Series {}", index + 1))
}

fn render_data_labels(
    plot: &Plot,
    bounds: Rect,
    blanks: DispBlanksAs,
    options: GeometryOptions,
    numbers: &FormatOptions,
    fonts: &mut FontManager,
    elements: &mut Vec<PositionedElement>,
) -> Result<()> {
    let plot_labels = plot_data_labels(plot);
    let anchors = plot_label_anchors(plot, bounds, blanks, options)?;
    for (series_index, series) in plot_series(plot).iter().enumerate() {
        let Some(labels) = series.data_labels.as_ref().or(plot_labels) else {
            continue;
        };
        let overrides = point_label_overrides(labels)?;
        let mut categories = None;
        let mut bubble_sizes = None;
        let (_, values) = logical_numeric_values(&series.values)?;
        let mut percentage_total = None;
        for (logical_index, value) in values {
            let point_override = overrides.get(&logical_index);
            if point_override.is_some_and(|point| point.deleted == Some(true)) {
                continue;
            }
            let effective_labels = point_override
                .map(|point| point.apply_to(labels))
                .unwrap_or_else(|| labels.clone());
            let labels = &effective_labels;
            let Some(anchor) = anchors.get(&(series_index, logical_index)).copied() else {
                continue;
            };
            let mut fields = Vec::new();
            if labels.show_series_name {
                fields.push(series_name(series, series_index));
            }
            if labels.show_category_name {
                if categories.is_none() {
                    categories = Some(
                        series_categories(series, None, numbers)?
                            .into_iter()
                            .collect::<BTreeMap<_, _>>(),
                    );
                }
                if let Some(category) = categories
                    .as_ref()
                    .and_then(|categories| categories.get(&logical_index))
                {
                    fields.push(category.clone());
                }
            }
            if labels.show_value {
                fields.push(format_axis_value(
                    labels.number_format.as_ref(),
                    value,
                    numbers,
                )?);
            }
            if labels.show_percent {
                let total = if let Some(total) = percentage_total {
                    total
                } else {
                    let total = series
                        .values
                        .values
                        .iter()
                        .copied()
                        .filter(|value| *value > 0.0)
                        .try_fold(0.0, |total, value| {
                            checked_geometry_sum(total, value, "data-label percentage total")
                        })?;
                    percentage_total = Some(total);
                    total
                };
                if total > 0.0 {
                    let text = if let Some(format) = &labels.number_format {
                        format_or_general(format, value / total, numbers)?
                    } else {
                        NumberFormat::new("0%".to_owned(), false)?
                            .format_value(value / total, numbers)?
                    };
                    fields.push(text);
                }
            }
            if labels.show_bubble_size {
                if bubble_sizes.is_none() {
                    bubble_sizes = Some(
                        series
                            .bubble_size
                            .as_ref()
                            .map(logical_numeric_values)
                            .transpose()?
                            .map(|(_, values)| values.into_iter().collect::<BTreeMap<_, _>>())
                            .unwrap_or_default(),
                    );
                }
                if let Some(value) = bubble_sizes
                    .as_ref()
                    .and_then(|sizes| sizes.get(&logical_index))
                {
                    fields.push(format_axis_value(
                        labels.number_format.as_ref(),
                        *value,
                        numbers,
                    )?);
                }
            }
            if fields.is_empty() {
                continue;
            }
            let separator = labels.separator.as_deref().unwrap_or(", ");
            let text = fields.join(separator);
            let origin = anchor.origin(labels.position);
            elements.push(PositionedElement::Text(shape_label(fonts, &text, origin)?));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
struct PointLabelOverride {
    index: Option<usize>,
    deleted: Option<bool>,
    number_format: Option<NumberFormat>,
    position: Option<DataLabelPosition>,
    separator: Option<String>,
    show_legend_key: Option<bool>,
    show_value: Option<bool>,
    show_category_name: Option<bool>,
    show_series_name: Option<bool>,
    show_percent: Option<bool>,
    show_bubble_size: Option<bool>,
}

impl PointLabelOverride {
    fn apply_to(&self, labels: &CT_DLbls) -> CT_DLbls {
        let mut effective = labels.clone();
        if let Some(value) = &self.number_format {
            effective.number_format = Some(value.clone());
        }
        if let Some(value) = self.position {
            effective.position = Some(value);
        }
        if let Some(value) = &self.separator {
            effective.separator = Some(value.clone());
        }
        if let Some(value) = self.show_legend_key {
            effective.show_legend_key = value;
        }
        if let Some(value) = self.show_value {
            effective.show_value = value;
        }
        if let Some(value) = self.show_category_name {
            effective.show_category_name = value;
        }
        if let Some(value) = self.show_series_name {
            effective.show_series_name = value;
        }
        if let Some(value) = self.show_percent {
            effective.show_percent = value;
        }
        if let Some(value) = self.show_bubble_size {
            effective.show_bubble_size = value;
        }
        effective
    }
}

fn point_label_overrides(labels: &CT_DLbls) -> Result<BTreeMap<usize, PointLabelOverride>> {
    let mut namespaces = chart_namespace_defaults();
    for (name, namespace) in &labels.namespace_declarations {
        let prefix = if name == "xmlns" {
            Vec::new()
        } else if let Some(prefix) = name.strip_prefix("xmlns:") {
            prefix.as_bytes().to_vec()
        } else {
            continue;
        };
        upsert_namespace_binding(&mut namespaces, prefix, namespace.clone());
    }
    let mut overrides = BTreeMap::new();
    for raw in labels.raw_children.at(0) {
        if chart_root_local(raw, &namespaces)?.as_deref() != Some(b"dLbl") {
            continue;
        }
        let point = parse_point_label_override(raw, &namespaces)?;
        let index = point
            .index
            .ok_or_else(|| ChartError::MissingElement("c:dLbl/c:idx".to_owned()))?;
        if overrides.insert(index, point).is_some() {
            return Err(ChartError::DuplicateElement(format!(
                "c:dLbl[c:idx={index}]"
            )));
        }
    }
    Ok(overrides)
}

fn parse_point_label_override(
    xml: &[u8],
    inherited: &NamespaceBindings,
) -> Result<PointLabelOverride> {
    let mut reader = Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut namespaces = None;
    let mut state = PointLabelOverride::default();
    let mut order = 0;
    loop {
        match reader
            .read_event_into(&mut buffer)
            .map_err(OxmlError::from)?
        {
            Event::Start(element) if namespaces.is_none() => {
                if !matches_local_name(element.name().as_ref(), b"dLbl")
                    || !element_is_in_namespace(&element, C_NS, inherited)?
                {
                    return Err(ChartError::UnexpectedElement(element_name(&element)));
                }
                namespaces = Some(chart_bindings(inherited, &element)?);
            }
            Event::Start(element) => {
                let bindings = namespaces
                    .as_ref()
                    .ok_or_else(|| ChartError::UnexpectedElement(element_name(&element)))?;
                let name = chart_child_local(&element, bindings)?;
                let raw = capture_element(&mut reader, &element)?;
                parse_point_label_child(&mut state, name.as_deref(), &raw, bindings, &mut order)?;
            }
            Event::Empty(element) => {
                let bindings = namespaces
                    .as_ref()
                    .ok_or_else(|| ChartError::UnexpectedElement(element_name(&element)))?;
                let name = chart_child_local(&element, bindings)?;
                let raw = capture_empty(&element, reader.empty_writing())?;
                parse_point_label_child(&mut state, name.as_deref(), &raw, bindings, &mut order)?;
            }
            Event::End(element) if matches_local_name(element.name().as_ref(), b"dLbl") => {
                if state.index.is_none() {
                    return Err(ChartError::MissingElement("c:dLbl/c:idx".to_owned()));
                }
                return Ok(state);
            }
            Event::Eof => return Err(missing_end("c:dLbl")),
            _ => {}
        }
        buffer.clear();
    }
}

fn parse_point_label_child(
    state: &mut PointLabelOverride,
    name: Option<&[u8]>,
    raw: &[u8],
    namespaces: &NamespaceBindings,
    order: &mut usize,
) -> Result<()> {
    let Some(name) = name else {
        return Ok(());
    };
    let rank = match name {
        b"idx" => 0,
        b"delete" => 1,
        b"layout" => 2,
        b"tx" => 3,
        b"numFmt" => 4,
        b"spPr" => 5,
        b"txPr" => 6,
        b"dLblPos" => 7,
        b"showLegendKey" => 8,
        b"showVal" => 9,
        b"showCatName" => 10,
        b"showSerName" => 11,
        b"showPercent" => 12,
        b"showBubbleSize" => 13,
        b"separator" => 14,
        b"showLeaderLines" => 15,
        b"leaderLines" => 16,
        b"extLst" => 17,
        _ => return Ok(()),
    };
    if rank < *order {
        return Err(ChartError::InvalidValue {
            element: "c:dLbl".to_owned(),
            value: format!("c:{} is out of schema order", String::from_utf8_lossy(name)),
        });
    }
    *order = rank;
    match name {
        b"idx" => {
            let (index, _) = parse_u32_scalar(raw, "idx")?;
            let index = usize::try_from(index).map_err(|_| ChartError::InvalidValue {
                element: "c:dLbl/c:idx".to_owned(),
                value: index.to_string(),
            })?;
            set_once(&mut state.index, index, "c:dLbl/c:idx")?;
        }
        b"delete" => set_once(
            &mut state.deleted,
            parse_bool_value(raw, "delete")?.0,
            "c:dLbl/c:delete",
        )?,
        b"numFmt" => set_once(
            &mut state.number_format,
            NumberFormat::from_xml(raw)?,
            "c:dLbl/c:numFmt",
        )?,
        b"dLblPos" => {
            let (value, _) = scalar_value(raw, "dLblPos")?;
            let value =
                value.ok_or_else(|| invalid_attribute("dLblPos", "val", "<missing>".to_owned()))?;
            let position = DataLabelPosition::parse(&value)
                .ok_or_else(|| invalid_attribute("dLblPos", "val", value))?;
            set_once(&mut state.position, position, "c:dLbl/c:dLblPos")?;
        }
        b"showLegendKey" => set_once(
            &mut state.show_legend_key,
            parse_bool_value(raw, "showLegendKey")?.0,
            "c:dLbl/c:showLegendKey",
        )?,
        b"showVal" => set_once(
            &mut state.show_value,
            parse_bool_value(raw, "showVal")?.0,
            "c:dLbl/c:showVal",
        )?,
        b"showCatName" => set_once(
            &mut state.show_category_name,
            parse_bool_value(raw, "showCatName")?.0,
            "c:dLbl/c:showCatName",
        )?,
        b"showSerName" => set_once(
            &mut state.show_series_name,
            parse_bool_value(raw, "showSerName")?.0,
            "c:dLbl/c:showSerName",
        )?,
        b"showPercent" => set_once(
            &mut state.show_percent,
            parse_bool_value(raw, "showPercent")?.0,
            "c:dLbl/c:showPercent",
        )?,
        b"showBubbleSize" => set_once(
            &mut state.show_bubble_size,
            parse_bool_value(raw, "showBubbleSize")?.0,
            "c:dLbl/c:showBubbleSize",
        )?,
        b"separator" => set_once(
            &mut state.separator,
            parse_text_element(raw, b"separator", namespaces)?.0,
            "c:dLbl/c:separator",
        )?,
        _ => {}
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct LabelAnchor {
    center: Point,
    base: Point,
    end: Point,
    direction: Point,
}

impl LabelAnchor {
    const fn point(center: Point) -> Self {
        Self {
            center,
            base: center,
            end: center,
            direction: Point { x: 0.0, y: 0.0 },
        }
    }

    const fn segment(center: Point, base: Point, end: Point) -> Self {
        Self {
            center,
            base,
            end,
            direction: Point {
                x: end.x - base.x,
                y: end.y - base.y,
            },
        }
    }

    const fn directed_segment(center: Point, base: Point, end: Point, direction: Point) -> Self {
        Self {
            center,
            base,
            end,
            direction,
        }
    }

    fn origin(self, position: Option<DataLabelPosition>) -> Point {
        let mut origin = self.center;
        match position.unwrap_or(DataLabelPosition::BestFit) {
            DataLabelPosition::Bottom => origin.y += 8.0,
            DataLabelPosition::Top => origin.y -= 5.0,
            DataLabelPosition::Left => origin.x -= 8.0,
            DataLabelPosition::Right => origin.x += 8.0,
            DataLabelPosition::InsideBase => {
                origin = self.along_segment(self.base, 5.0, true).unwrap_or(Point {
                    x: origin.x,
                    y: origin.y + 8.0,
                });
            }
            DataLabelPosition::InsideEnd => {
                origin = self.along_segment(self.end, -5.0, true).unwrap_or(origin);
            }
            DataLabelPosition::OutsideEnd => {
                origin = self.along_segment(self.end, 5.0, false).unwrap_or(Point {
                    x: origin.x,
                    y: origin.y - 5.0,
                });
            }
            DataLabelPosition::BestFit | DataLabelPosition::Center => {}
        }
        origin
    }

    fn along_segment(self, origin: Point, distance: f64, clamp_inside: bool) -> Option<Point> {
        let dx = self.end.x - self.base.x;
        let dy = self.end.y - self.base.y;
        let length = dx.hypot(dy);
        let (dx, dy, direction_length) = if length.is_finite() && length > 0.0 {
            (dx, dy, length)
        } else {
            let direction_length = self.direction.x.hypot(self.direction.y);
            if !direction_length.is_finite() || direction_length == 0.0 {
                return None;
            }
            (self.direction.x, self.direction.y, direction_length)
        };
        let distance = if clamp_inside {
            distance.clamp(-length / 2.0, length / 2.0)
        } else {
            distance
        };
        Some(Point {
            x: origin.x + dx / direction_length * distance,
            y: origin.y + dy / direction_length * distance,
        })
    }
}

fn plot_label_anchors(
    plot: &Plot,
    bounds: Rect,
    blanks: DispBlanksAs,
    options: GeometryOptions,
) -> Result<BTreeMap<(usize, usize), LabelAnchor>> {
    let mut anchors = BTreeMap::new();
    match plot {
        Plot::Bar {
            direction,
            grouping,
            gap_width,
            overlap,
            series,
            ..
        } => {
            for bar in bar_rectangles(
                *direction, *grouping, *gap_width, *overlap, series, bounds, options,
            )? {
                if !point_in_rect(bar.end, bounds) {
                    continue;
                }
                let visible_base = Point {
                    x: bar.base.x.clamp(bounds.x, bounds.x + bounds.width),
                    y: bar.base.y.clamp(bounds.y, bounds.y + bounds.height),
                };
                let visible_end = Point {
                    x: bar.end.x.clamp(bounds.x, bounds.x + bounds.width),
                    y: bar.end.y.clamp(bounds.y, bounds.y + bounds.height),
                };
                anchors.insert(
                    (bar.series_index, bar.logical_index),
                    LabelAnchor::directed_segment(
                        Point {
                            x: (visible_base.x + visible_end.x) / 2.0,
                            y: (visible_base.y + visible_end.y) / 2.0,
                        },
                        visible_base,
                        visible_end,
                        Point {
                            x: bar.end.x - bar.base.x,
                            y: bar.end.y - bar.base.y,
                        },
                    ),
                );
            }
        }
        Plot::Line {
            grouping, series, ..
        }
        | Plot::Area {
            grouping, series, ..
        } => {
            for (series_index, points) in
                category_label_points(*grouping, series, bounds, blanks, options)?
                    .into_iter()
                    .enumerate()
            {
                for (logical_index, point) in points {
                    anchors.insert((series_index, logical_index), LabelAnchor::point(point));
                }
            }
        }
        Plot::Scatter { series, .. } => {
            let (x_domain, y_domain) = scatter_domains(plot, blanks)?;
            let x_mapping = options.scatter_x.unwrap_or(AxisMapping {
                domain: x_domain,
                orientation: Orientation::MinMax,
            });
            let y_mapping = options.scatter_y.unwrap_or(AxisMapping {
                domain: y_domain,
                orientation: Orientation::MinMax,
            });
            for (series_index, series) in series.iter().enumerate() {
                let indexed = matched_scatter_points(series)?;
                let points = scatter_points(
                    &indexed,
                    x_mapping.domain,
                    y_mapping.domain,
                    bounds,
                    x_mapping.orientation,
                    y_mapping.orientation,
                )?;
                for ((logical_index, _, _), point) in indexed.into_iter().zip(points) {
                    anchors.insert((series_index, logical_index), LabelAnchor::point(point));
                }
            }
        }
        Plot::Radar { series, .. } => {
            let center = Point {
                x: bounds.x + bounds.width / 2.0,
                y: bounds.y + bounds.height / 2.0,
            };
            let category_count = series_category_count(series)?;
            for (series_index, points) in radar_series_points(series, bounds, options)?
                .into_iter()
                .enumerate()
            {
                for (logical_index, point) in points {
                    let spoke = radial_point(
                        center,
                        1.0,
                        oriented_category_index(
                            logical_index,
                            category_count,
                            options.category_orientation,
                        ),
                        category_count,
                    );
                    anchors.insert(
                        (series_index, logical_index),
                        LabelAnchor::directed_segment(
                            point,
                            center,
                            point,
                            Point {
                                x: spoke.x - center.x,
                                y: spoke.y - center.y,
                            },
                        ),
                    );
                }
            }
        }
        Plot::Pie {
            first_slice_angle,
            series,
            ..
        } => {
            for slice in pie_slices(*first_slice_angle, None, series, bounds)? {
                anchors.insert(
                    (slice.series_index, slice.logical_index),
                    LabelAnchor::segment(slice.anchor, slice.base, slice.end),
                );
            }
        }
        Plot::Doughnut {
            first_slice_angle,
            hole_size,
            series,
            ..
        } => {
            for slice in pie_slices(*first_slice_angle, Some(*hole_size), series, bounds)? {
                anchors.insert(
                    (slice.series_index, slice.logical_index),
                    LabelAnchor::segment(slice.anchor, slice.base, slice.end),
                );
            }
        }
    }
    anchors.retain(|_, anchor| point_in_rect(anchor.end, bounds));
    Ok(anchors)
}

fn category_label_points(
    grouping: Grouping,
    series: &[Series],
    bounds: Rect,
    blanks: DispBlanksAs,
    options: GeometryOptions,
) -> Result<Vec<Vec<(usize, Point)>>> {
    validate_series_values(series)?;
    let logical_series = logical_series_values(series)?;
    let category_count = series_category_count(series)?;
    let calculated_series = if blanks == DispBlanksAs::Zero {
        zero_filled_series(&logical_series, category_count)
    } else {
        logical_series.clone()
    };
    let layers = stacked_series_bounds(
        &calculated_series,
        grouping != Grouping::Standard,
        grouping == Grouping::PercentStacked,
    )?;
    let domain = options
        .value
        .map(|mapping| mapping.domain)
        .unwrap_or(domain_from_layers(&layers)?);
    let value_orientation = options
        .value
        .map(|mapping| mapping.orientation)
        .unwrap_or(Orientation::MinMax);
    let mut point_series = Vec::with_capacity(layers.len());
    for (series_index, layer) in layers.iter().enumerate() {
        let present: BTreeSet<_> = logical_series[series_index]
            .1
            .iter()
            .map(|(index, _)| *index)
            .collect();
        let indexed: Vec<_> = layer
            .iter()
            .filter(|(index, _, _)| present.contains(index))
            .map(|(index, _, upper)| (*index, *upper))
            .collect();
        let points = category_points(
            &indexed,
            category_count,
            domain,
            bounds,
            options.category_orientation,
            value_orientation,
        )?;
        point_series.push(
            indexed
                .into_iter()
                .map(|(index, _)| index)
                .zip(points)
                .collect(),
        );
    }
    Ok(point_series)
}

fn point_in_rect(point: Point, bounds: Rect) -> bool {
    const EPSILON: f64 = 1.0e-9;
    point.x >= bounds.x - EPSILON
        && point.x <= bounds.x + bounds.width + EPSILON
        && point.y >= bounds.y - EPSILON
        && point.y <= bounds.y + bounds.height + EPSILON
}

fn resolve_series_colours(
    plot: &Plot,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
) -> Result<Vec<Color>> {
    let lookup = theme_colour_lookup(theme);
    plot_series(plot)
        .iter()
        .enumerate()
        .map(|(index, series)| {
            if let Some(properties) = series.sp_pr.as_ref() {
                if let Some(fill) = properties.fill.as_ref() {
                    return resolve_series_paint(fill, index, "fill", theme, color_map, &lookup);
                }
                if let Some(fill) = properties.line.as_ref().and_then(|line| line.fill.as_ref()) {
                    return resolve_series_paint(fill, index, "line", theme, color_map, &lookup);
                }
            }
            resolve_series_accent(index, theme, color_map, &lookup)
        })
        .collect()
}

fn resolve_series_paint(
    fill: &Fill,
    series_index: usize,
    source: &str,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
    lookup: &[(&str, RgbColor)],
) -> Result<Color> {
    match fill {
        Fill::NoFill(_) => Ok(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }),
        Fill::Solid(solid) => {
            let choice = solid
                .color
                .as_ref()
                .ok_or_else(|| ChartError::InvalidValue {
                    element: format!("c:ser[{series_index}] direct {source} paint"),
                    value: "solid fill has no colour choice".to_owned(),
                })?;
            resolve_direct_chart_colour(choice, theme, color_map, lookup, || {
                format!("c:ser[{series_index}] direct {source} paint")
            })
        }
        Fill::Gradient(_) => unsupported_series_paint(series_index, source, "gradient"),
        Fill::Pattern(_) => unsupported_series_paint(series_index, source, "pattern"),
        Fill::Blip(_) => unsupported_series_paint(series_index, source, "picture"),
    }
}

fn resolve_direct_chart_colour(
    choice: &ColorChoice,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
    lookup: &[(&str, RgbColor)],
    element: impl FnOnce() -> String,
) -> Result<Color> {
    let ColorChoice::Scheme {
        value, transforms, ..
    } = choice
    else {
        return resolve_chart_colour(choice, color_map, lookup, element);
    };
    let theme_slot =
        mapped_theme_slot(value, color_map).ok_or_else(|| ChartError::InvalidValue {
            element: element(),
            value: format!("no concrete theme slot is available for scheme colour {value}"),
        })?;
    let theme_choice = theme.theme_elements.color_scheme.color(theme_slot);
    let base = concrete_theme_colour(theme_choice).ok_or_else(|| ChartError::InvalidValue {
        element: format!("a:clrScheme/a:{}", theme_slot.as_str()),
        value: "selected theme slot has no concrete sRGB or system fallback colour".to_owned(),
    })?;
    let mut combined = theme_choice.transforms().to_vec();
    combined.extend_from_slice(transforms);
    Ok(resolved_layout_colour(apply_color_transforms(
        base, &combined,
    )))
}

fn mapped_theme_slot(value: &str, color_map: &ColorMap) -> Option<ThemeColorSlot> {
    let mapped = match value {
        "bg1" => color_map.theme_slot(ColorMapSlot::Background1),
        "tx1" => color_map.theme_slot(ColorMapSlot::Text1),
        "bg2" => color_map.theme_slot(ColorMapSlot::Background2),
        "tx2" => color_map.theme_slot(ColorMapSlot::Text2),
        "accent1" => color_map.theme_slot(ColorMapSlot::Accent1),
        "accent2" => color_map.theme_slot(ColorMapSlot::Accent2),
        "accent3" => color_map.theme_slot(ColorMapSlot::Accent3),
        "accent4" => color_map.theme_slot(ColorMapSlot::Accent4),
        "accent5" => color_map.theme_slot(ColorMapSlot::Accent5),
        "accent6" => color_map.theme_slot(ColorMapSlot::Accent6),
        "hlink" => color_map.theme_slot(ColorMapSlot::Hyperlink),
        "folHlink" => color_map.theme_slot(ColorMapSlot::FollowedHyperlink),
        "dk1" => ThemeColorSlot::Dark1,
        "lt1" => ThemeColorSlot::Light1,
        "dk2" => ThemeColorSlot::Dark2,
        "lt2" => ThemeColorSlot::Light2,
        _ => return None,
    };
    Some(mapped)
}

fn unsupported_series_paint(series_index: usize, source: &str, kind: &str) -> Result<Color> {
    Err(ChartError::InvalidValue {
        element: format!("c:ser[{series_index}] direct {source} paint"),
        value: format!("unsupported {kind} paint"),
    })
}

fn resolve_series_accent(
    series_index: usize,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
    lookup: &[(&str, RgbColor)],
) -> Result<Color> {
    const ACCENTS: [ColorMapSlot; 6] = [
        ColorMapSlot::Accent1,
        ColorMapSlot::Accent2,
        ColorMapSlot::Accent3,
        ColorMapSlot::Accent4,
        ColorMapSlot::Accent5,
        ColorMapSlot::Accent6,
    ];
    let semantic_slot = ACCENTS[series_index % ACCENTS.len()];
    let theme_slot = color_map.theme_slot(semantic_slot);
    let choice = theme.theme_elements.color_scheme.color(theme_slot);
    resolve_chart_colour(choice, color_map, lookup, || {
        format!("c:ser[{series_index}] theme accent")
    })
}

fn resolve_chart_colour(
    choice: &ColorChoice,
    color_map: &ColorMap,
    lookup: &[(&str, RgbColor)],
    element: impl FnOnce() -> String,
) -> Result<Color> {
    resolve_color(choice, color_map, lookup)
        .map(resolved_layout_colour)
        .map_err(|error| ChartError::InvalidValue {
            element: element(),
            value: error.to_string(),
        })
}

fn theme_colour_lookup(theme: &CT_OfficeStyleSheet) -> Vec<(&'static str, RgbColor)> {
    theme
        .theme_elements
        .color_scheme
        .iter()
        .filter_map(|(slot, choice)| {
            concrete_theme_colour(choice).map(|colour| (slot.as_str(), colour))
        })
        .collect()
}

fn concrete_theme_colour(choice: &ColorChoice) -> Option<RgbColor> {
    match choice {
        ColorChoice::Srgb { value, .. } => Some(*value),
        ColorChoice::System { last_color, .. } => *last_color,
        ColorChoice::Scheme { .. } | ColorChoice::Preset { .. } => None,
    }
}

fn resolved_layout_colour(colour: ResolvedColor) -> Color {
    Color {
        r: f64::from(colour.red) / 255.0,
        g: f64::from(colour.green) / 255.0,
        b: f64::from(colour.blue) / 255.0,
        a: f64::from(colour.alpha) / 255.0,
    }
}

/// The size of a title that sets none: 18 points, bold, as Excel draws it (its
/// PDF of a chart that sets no sizes shows 15.48 pt at an 86 % print scale,
/// over 8.6 pt labels), or 1.2 times the size the chart sets for its text, as
/// LibreOffice reads the title of a PowerPoint chart.
const TITLE_SIZE: f64 = 18.0;
const TITLE_SIZE_OVER_CHART_TEXT: f64 = 1.2;
/// Where Excel puts a title, in sizes of the title text: the first baseline
/// below the top of the chart, the line height, the room under the last
/// baseline, and the top of the plot area below the first baseline (read from
/// its PDF of a chart with a title).
const TITLE_FIRST_BASELINE: f64 = 1.57;
const TITLE_LINE_HEIGHT: f64 = 1.22;
const TITLE_DESCENT: f64 = 0.27;
const TITLE_PLOT_TOP: f64 = 2.34;
/// The inset of the text in the box of a title, DrawingML's default: a title
/// the file places by hand has its box there, the text this far inside.
const TITLE_INSET_X: f64 = 7.2;
const TITLE_INSET_Y: f64 = 3.6;
/// The plot area gives way to a title down to this height, then the title
/// covers it.
const TITLE_MIN_PLOT_HEIGHT: f64 = 24.0;

struct TitleLayout {
    runs: Vec<GlyphRun>,
    /// How far the title pushes the top of the plot area down; 0 for a title
    /// drawn over the plot.
    shift: f64,
}

impl TitleLayout {
    /// The part of `bounds` left to the plot and the legend: the plot area
    /// shrinks under a title as it does under Excel's.
    fn below(&self, bounds: Rect) -> Rect {
        Rect {
            y: bounds.y + self.shift,
            height: bounds.height - self.shift,
            ..bounds
        }
    }
}

/// What a chart's title says and how it is set.
struct TitleContent {
    paragraphs: Vec<TitleParagraph>,
    text_properties: TitleRunProperties,
    overlay: bool,
    placement: TitlePlacement,
    rotated: bool,
}

/// The title of `chart`: the one it holds, or the one Excel makes up. A chart
/// with no `c:title` and one named series is titled with the name of the
/// series, unless `c:autoTitleDeleted` says the title was removed; an empty
/// `c:title` shows that name, or "Chart Title" over several series, and is
/// not shown once `c:autoTitleDeleted` is set.
fn title_content(chart: &CT_Chart, plots: &[Plot]) -> Option<TitleContent> {
    let series: Vec<&Series> = plots.iter().flat_map(plot_series).collect();
    let named = |series: &Series| series_label(series).filter(|name| !name.trim().is_empty());
    let made_up = |text: Option<String>, display: &TitleDisplay| {
        (!chart.auto_title_deleted)
            .then_some(text)
            .flatten()
            .map(|text| TitleContent {
                paragraphs: vec![TitleParagraph::plain(&text)],
                text_properties: display.text_properties.clone(),
                overlay: display.overlay,
                placement: display.placement,
                rotated: display.rotated,
            })
    };
    let Some(title) = &chart.title else {
        return match series.as_slice() {
            [only] => made_up(named(only), &TitleDisplay::default()),
            _ => None,
        };
    };
    let display = title.display();
    if !display.paragraphs.is_empty() {
        Some(TitleContent {
            paragraphs: display.paragraphs.clone(),
            text_properties: display.text_properties.clone(),
            overlay: display.overlay,
            placement: display.placement,
            rotated: display.rotated,
        })
    } else if display.has_text_element {
        // Text the title does not carry, such as a link to a cell that was
        // not read.
        None
    } else {
        let text = match series.as_slice() {
            [only] => named(only).unwrap_or_else(|| series_name(only, 0)),
            _ => "Chart Title".to_owned(),
        };
        made_up(Some(text), display)
    }
}

/// How a run of a title is set once its properties are read: those of the
/// run, else its paragraph's, else the title's own, else Excel's.
#[derive(Clone, Debug, PartialEq)]
struct TitleFace {
    family: String,
    size: f64,
    bold: bool,
    italic: bool,
    colour: Color,
}

fn title_face(
    properties: &TitleRunProperties,
    chart_text_size: Option<f64>,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
) -> TitleFace {
    let size = properties
        .size
        .map(|size| f64::from(size) / 100.0)
        .or(chart_text_size.map(|size| size * TITLE_SIZE_OVER_CHART_TEXT))
        .unwrap_or(TITLE_SIZE)
        .clamp(1.0, 400.0);
    let family = properties
        .typeface
        .as_deref()
        .filter(|typeface| !typeface.starts_with('+') && !typeface.is_empty())
        .unwrap_or("Carlito")
        .to_owned();
    let colour = properties
        .colour
        .as_ref()
        .and_then(|choice| {
            resolve_direct_chart_colour(
                choice,
                theme,
                color_map,
                &theme_colour_lookup(theme),
                || "chart title".to_owned(),
            )
            .ok()
        })
        .unwrap_or(Color::BLACK);
    TitleFace {
        family,
        size,
        bold: properties.bold.unwrap_or(true),
        italic: properties.italic.unwrap_or(false),
        colour,
    }
}

fn intern_face(faces: &mut Vec<TitleFace>, face: TitleFace) -> usize {
    faces
        .iter()
        .position(|known| *known == face)
        .unwrap_or_else(|| {
            faces.push(face);
            faces.len() - 1
        })
}

/// Adds `text` set in `face` to `parts`, to the last one when it has that face.
fn push_part(parts: &mut Vec<(String, usize)>, text: &str, face: usize) {
    match parts.last_mut() {
        Some((last, known)) if *known == face => last.push_str(text),
        _ => parts.push((text.to_owned(), face)),
    }
}

fn title_run(fonts: &mut FontManager, text: &str, face: &TitleFace) -> Result<GlyphRun> {
    let mut run = shape_run(
        fonts,
        text,
        Point { x: 0.0, y: 0.0 },
        &face.family,
        face.size,
        face.bold,
        face.italic,
    )?;
    run.color = face.colour;
    Ok(run)
}

fn advance(run: &GlyphRun) -> f64 {
    run.advances.iter().sum()
}

/// Lays out the title of the chart: its lines centred at the top, or where
/// its manual layout puts them, each run in the size, weight, colour and
/// font it sets, else Excel's default. What it leaves undrawn goes into
/// `notes`.
fn layout_title(
    chart_space: &CT_ChartSpace,
    plots: &[Plot],
    bounds: Rect,
    theme: &CT_OfficeStyleSheet,
    color_map: &ColorMap,
    fonts: &mut FontManager,
    notes: &mut Vec<String>,
) -> Result<Option<TitleLayout>> {
    if let Some(formula) = chart_space
        .chart
        .title
        .as_ref()
        .and_then(CT_Title::uncached_formula)
    {
        notes.push(format!(
            "its title is linked to {formula}, which cannot be read, and is not drawn"
        ));
    }
    let Some(content) = title_content(&chart_space.chart, plots) else {
        return Ok(None);
    };
    if content.rotated {
        notes.push("its title is turned in the file and is drawn horizontal".to_owned());
    }
    if content.placement.offset {
        notes.push(
            "the title is moved from its place in the file and is drawn at the top".to_owned(),
        );
    }
    let chart_text_size = chart_space
        .tx_pr
        .as_ref()
        .and_then(chart_text_properties)
        .and_then(|properties| properties.font_size)
        .map(|size| f64::from(size) / 100.0);
    let capacity = bounds.width - 12.0;
    // The lines of the title: segments of one face each. A line breaks at
    // the spaces of a paragraph, across its runs, so a word split over two
    // runs stays whole. An empty paragraph and a second break make a blank
    // line, of the size of the line before.
    let mut faces: Vec<TitleFace> = Vec::new();
    let mut lines: Vec<Vec<(String, usize)>> = Vec::new();
    let mut last_face: Option<usize> = None;
    for paragraph in &content.paragraphs {
        let paragraph_face = title_face(
            &paragraph.properties.or(&content.text_properties),
            chart_text_size,
            theme,
            color_map,
        );
        // Each word (its parts, one for each face it is set in), or a break.
        let mut words: Vec<Option<Vec<(String, usize)>>> = Vec::new();
        let mut word: Vec<(String, usize)> = Vec::new();
        for run in &paragraph.runs {
            if run.is_break() {
                if !word.is_empty() {
                    words.push(Some(std::mem::take(&mut word)));
                }
                words.push(None);
                continue;
            }
            let properties = run
                .properties
                .or(&paragraph.properties)
                .or(&content.text_properties);
            let index = intern_face(
                &mut faces,
                title_face(&properties, chart_text_size, theme, color_map),
            );
            for chunk in run.text.split_inclusive(' ') {
                push_part(&mut word, chunk, index);
                if chunk.ends_with(' ') {
                    words.push(Some(std::mem::take(&mut word)));
                }
            }
        }
        if !word.is_empty() {
            words.push(Some(word));
        }
        let mut line: Vec<(String, usize)> = Vec::new();
        let mut width = 0.0;
        let mut started = false;
        for word in words {
            let Some(word) = word else {
                let blank = intern_face(&mut faces, paragraph_face.clone());
                let face = last_face.unwrap_or(blank);
                lines.push(if line.is_empty() {
                    vec![(String::new(), face)]
                } else {
                    std::mem::take(&mut line)
                });
                width = 0.0;
                started = true;
                continue;
            };
            let (mut full, mut kept) = (0.0, 0.0);
            for (position, (text, face)) in word.iter().enumerate() {
                let part = advance(&title_run(fonts, text, &faces[*face])?);
                full += part;
                kept += if position + 1 == word.len() && text.ends_with(' ') {
                    match text.trim_end() {
                        "" => 0.0,
                        trimmed => advance(&title_run(fonts, trimmed, &faces[*face])?),
                    }
                } else {
                    part
                };
            }
            if !line.is_empty() && width + kept > capacity {
                lines.push(std::mem::take(&mut line));
                width = 0.0;
                started = true;
            }
            width += full;
            for (text, face) in word {
                last_face = Some(face);
                push_part(&mut line, &text, face);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        } else if !started {
            let blank = intern_face(&mut faces, paragraph_face);
            lines.push(vec![(String::new(), last_face.unwrap_or(blank))]);
        }
    }
    // The runs of each line, on one baseline, centred in the box of the title.
    let mut built: Vec<(Vec<GlyphRun>, f64, f64)> = Vec::new();
    for segments in &lines {
        let mut runs = Vec::new();
        let mut size: f64 = 0.0;
        for (position, (text, face)) in segments.iter().enumerate() {
            let text = if position + 1 == segments.len() {
                text.trim_end()
            } else {
                text.as_str()
            };
            size = size.max(faces[*face].size);
            if !text.is_empty() {
                runs.push(title_run(fonts, text, &faces[*face])?);
            }
        }
        let width = runs.iter().map(advance).sum();
        built.push((runs, width, size));
    }
    let Some(first_size) = built.first().map(|(_, _, size)| *size) else {
        return Ok(None);
    };
    let (placed_x, placed_y) = (content.placement.x, content.placement.y);
    // By hand, the box starts at the edge-mode place and the text sits inside
    // it; else the first baseline is where Excel puts it under no gap of ours.
    let first_baseline = match placed_y {
        Some(y) => {
            y as f64 / 1_000_000.0 * bounds.height
                + TITLE_INSET_Y
                + first_size * (TITLE_LINE_HEIGHT - TITLE_DESCENT)
        }
        None => first_size * TITLE_FIRST_BASELINE,
    };
    if first_baseline + first_size * TITLE_DESCENT > bounds.height {
        notes.push("the chart is too small for its title, which is not drawn".to_owned());
        return Ok(None);
    }
    let box_width = built.iter().map(|(_, width, _)| *width).fold(0.0, f64::max);
    let left = placed_x.map_or((bounds.width - box_width) / 2.0, |x| {
        x as f64 / 1_000_000.0 * bounds.width + TITLE_INSET_X
    });
    let mut baseline = first_baseline;
    let mut below = first_size * TITLE_PLOT_TOP;
    let mut runs = Vec::new();
    for (index, (line, width, size)) in built.into_iter().enumerate() {
        if index > 0 {
            baseline += size * TITLE_LINE_HEIGHT;
            below += size * TITLE_LINE_HEIGHT;
        }
        let mut x = bounds.x + (left + (box_width - width) / 2.0).max(0.0);
        for mut run in line {
            let run_width = advance(&run);
            run.origin = Point {
                x,
                y: bounds.y + baseline,
            };
            x += run_width;
            runs.push(run);
        }
    }
    // The plot stays where it was under a title the file places by hand, as
    // it does in Excel.
    let wanted = if content.overlay || placed_x.is_some() || placed_y.is_some() {
        0.0
    } else {
        (below - PLOT_MARGIN_TOP).max(0.0)
    };
    let room =
        (bounds.height - PLOT_MARGIN_TOP - PLOT_MARGIN_BOTTOM - TITLE_MIN_PLOT_HEIGHT).max(0.0);
    Ok(Some(TitleLayout {
        runs,
        shift: wanted.min(room),
    }))
}

struct LegendLayout {
    plot: Rect,
    labels: Vec<GlyphRun>,
    keys: Vec<Rect>,
}

fn layout_legend(
    chart: &CT_Chart,
    plot: &Plot,
    bounds: Rect,
    fonts: &mut FontManager,
) -> Result<LegendLayout> {
    let full_plot = geometry_plot_bounds(bounds)?;
    let Some(legend) = &chart.legend else {
        return Ok(LegendLayout {
            plot: full_plot,
            labels: Vec::new(),
            keys: Vec::new(),
        });
    };
    let settings = legend.settings;
    let horizontal = matches!(
        settings.position,
        LegendPosition::Top | LegendPosition::Bottom
    );
    if plot_series(plot).len() > MAX_CATEGORY_ANNOTATIONS {
        return Err(invalid_authoring_value("legend entry limit"));
    }
    let mut labels = plot_series(plot)
        .iter()
        .enumerate()
        .map(|(index, series)| {
            shape_label(fonts, &series_name(series, index), Point { x: 0.0, y: 0.0 })
        })
        .collect::<Result<Vec<_>>>()?;
    let available = if settings.overlay { full_plot } else { bounds };
    let capacity = available.width - 12.0;
    // Frozen native Word/PowerPoint 9 point legend controls qualify these
    // nominal-font metrics within 1 point and the unchanged cropped paint gate.
    let row_height = labels.first().map_or(0.0, |label| label.font_size * 1.875);
    let mut positions = Vec::with_capacity(labels.len());
    let mut width: f64 = 0.0;
    let mut x = 0.0;
    let mut y = 0.0;
    for label in &labels {
        let entry_width = label.advances.iter().sum::<f64>() + label.font_size * 7.0 / 9.0 + 4.0;
        if !entry_width.is_finite() || entry_width > capacity {
            return Err(invalid_authoring_value("legend label exceeds chart width"));
        }
        if horizontal && x > 0.0 && x + entry_width > capacity {
            x = 0.0;
            y += row_height;
        }
        positions.push(Point { x, y });
        width = width.max(x + entry_width);
        if horizontal {
            x += entry_width + 4.0;
        } else {
            y += row_height;
        }
    }
    let height = if labels.is_empty() {
        0.0
    } else if horizontal {
        y + row_height
    } else {
        y
    };
    if height > available.height - 12.0 {
        return Err(invalid_authoring_value(
            "legend entries exceed chart height",
        ));
    }
    let mut content = bounds;
    if !settings.overlay && !labels.is_empty() {
        match settings.position {
            LegendPosition::Right | LegendPosition::TopRight => content.width -= width + 10.0,
            LegendPosition::Left => {
                content.x += width + 10.0;
                content.width -= width + 10.0;
            }
            LegendPosition::Top => {
                content.y += height + 10.0;
                content.height -= height + 10.0;
            }
            LegendPosition::Bottom => content.height -= height + 10.0,
        }
    }
    let plot_bounds = geometry_plot_bounds(content)?;
    let area = if settings.overlay {
        plot_bounds
    } else {
        bounds
    };
    let origin = match settings.position {
        LegendPosition::Right => Point {
            x: area.x + area.width - width - 6.0,
            y: area.y + (area.height - height) / 2.0,
        },
        LegendPosition::TopRight => Point {
            x: area.x + area.width - width - 6.0,
            y: area.y + 6.0,
        },
        LegendPosition::Left => Point {
            x: area.x + 6.0,
            y: area.y + (area.height - height) / 2.0,
        },
        LegendPosition::Top => Point {
            x: area.x + (area.width - width) / 2.0,
            y: area.y + 6.0,
        },
        LegendPosition::Bottom => Point {
            x: area.x + (area.width - width) / 2.0,
            y: area.y + area.height - height - 6.0,
        },
    };
    let mut keys = Vec::with_capacity(labels.len());
    for (label, offset) in labels.iter_mut().zip(positions) {
        let x = origin.x + offset.x;
        let y = origin.y + offset.y;
        keys.push(Rect {
            x,
            y: y + (row_height - label.font_size * 5.0 / 9.0) / 2.0,
            width: label.font_size * 5.0 / 9.0,
            height: label.font_size * 5.0 / 9.0,
        });
        label.origin = Point {
            x: x + label.font_size * 7.0 / 9.0,
            y: y + label.font_size * 7.0 / 6.0,
        };
    }
    Ok(LegendLayout {
        plot: plot_bounds,
        labels,
        keys,
    })
}

fn render_legend(
    layout: LegendLayout,
    series_colours: &[Color],
    paths: &mut Vec<PositionedElement>,
    labels: &mut Vec<PositionedElement>,
) {
    for (key, colour) in layout.keys.into_iter().zip(series_colours) {
        paths.push(filled_path(Path::rect(key), *colour));
    }
    labels.extend(layout.labels.into_iter().map(PositionedElement::Text));
}

fn validate_geometry_coordinates(elements: &[PositionedElement]) -> Result<()> {
    fn finite_point(point: Point) -> bool {
        point.x.is_finite() && point.y.is_finite()
    }

    for element in elements {
        match element {
            PositionedElement::Path(path) => {
                for command in &path.path.commands {
                    let finite = match command {
                        PathCommand::MoveTo(point) | PathCommand::LineTo(point) => {
                            finite_point(*point)
                        }
                        PathCommand::CurveTo { c1, c2, to } => {
                            finite_point(*c1) && finite_point(*c2) && finite_point(*to)
                        }
                        PathCommand::Close => true,
                    };
                    if !finite {
                        return Err(ChartError::InvalidValue {
                            element: "chart geometry coordinate".to_owned(),
                            value: "generated path contains a nonfinite point".to_owned(),
                        });
                    }
                }
            }
            PositionedElement::Group(group) => validate_geometry_coordinates(&group.children)?,
            _ => {}
        }
    }
    Ok(())
}

fn render_plot_geometry(
    plot: &Plot,
    bounds: Rect,
    blanks: DispBlanksAs,
    options: GeometryOptions,
    series_colours: &[Color],
) -> Result<Vec<PositionedElement>> {
    match plot {
        Plot::Bar {
            direction,
            grouping,
            gap_width,
            overlap,
            series,
            ..
        } => render_bar_geometry(
            *direction,
            *grouping,
            *gap_width,
            *overlap,
            series,
            bounds,
            options,
            series_colours,
        ),
        Plot::Line {
            grouping,
            marker,
            series,
            ..
        } => render_line_geometry(
            *grouping,
            *marker,
            series,
            bounds,
            blanks,
            options,
            series_colours,
        ),
        Plot::Pie {
            first_slice_angle,
            series,
            ..
        } => render_pie_geometry(*first_slice_angle, None, series, bounds, series_colours),
        Plot::Doughnut {
            first_slice_angle,
            hole_size,
            series,
            ..
        } => render_pie_geometry(
            *first_slice_angle,
            Some(*hole_size),
            series,
            bounds,
            series_colours,
        ),
        Plot::Area {
            grouping, series, ..
        } => render_area_geometry(*grouping, series, bounds, blanks, options, series_colours),
        Plot::Scatter { style, series, .. } => {
            render_scatter_geometry(*style, series, bounds, blanks, options, series_colours)
        }
        Plot::Radar { style, series, .. } => {
            render_radar_geometry(*style, series, bounds, options, series_colours)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_bar_geometry(
    direction: BarDirection,
    grouping: BarGrouping,
    gap_width: u16,
    overlap: i8,
    series: &[Series],
    bounds: Rect,
    options: GeometryOptions,
    series_colours: &[Color],
) -> Result<Vec<PositionedElement>> {
    let bars = bar_rectangles(
        direction, grouping, gap_width, overlap, series, bounds, options,
    )?;
    bars.into_iter()
        .map(|bar| {
            Ok(filled_path(
                Path::rect(bar.rect),
                series_colour(series_colours, bar.series_index)?,
            ))
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct BarRectangle {
    series_index: usize,
    logical_index: usize,
    rect: Rect,
    base: Point,
    end: Point,
}

fn bar_rectangles(
    direction: BarDirection,
    grouping: BarGrouping,
    gap_width: u16,
    overlap: i8,
    series: &[Series],
    bounds: Rect,
    options: GeometryOptions,
) -> Result<Vec<BarRectangle>> {
    validate_series_values(series)?;
    let logical_series = logical_series_values(series)?;
    let category_count = series_category_count(series)?;
    let stacked = matches!(grouping, BarGrouping::Stacked | BarGrouping::PercentStacked);
    let percent = grouping == BarGrouping::PercentStacked;
    let layers = stacked_series_bounds(&logical_series, stacked, percent)?;
    let domain = options
        .value
        .map(|mapping| mapping.domain)
        .unwrap_or(domain_from_layers(&layers)?);
    let value_orientation = options
        .value
        .map(|mapping| mapping.orientation)
        .unwrap_or(Orientation::MinMax);
    let category_extent = if direction == BarDirection::Column {
        bounds.width
    } else {
        bounds.height
    };
    let slot = category_extent / category_count as f64;
    let cluster_extent = slot * 100.0 / (100.0 + f64::from(gap_width));
    let bars_per_cluster = if stacked { 1 } else { series.len() };
    let overlap_fraction = if stacked {
        0.0
    } else {
        f64::from(overlap) / 100.0
    };
    let divisor =
        bars_per_cluster as f64 - (bars_per_cluster.saturating_sub(1)) as f64 * overlap_fraction;
    let bar_extent = cluster_extent / divisor;
    let advance = bar_extent * (1.0 - overlap_fraction);
    let mut bars = Vec::new();
    for (series_index, layer) in layers.iter().enumerate() {
        for &(logical_index, start, end) in layer {
            let category = oriented_category_index(
                logical_index,
                category_count,
                options.category_orientation,
            );
            let cluster_start = category as f64 / category_count as f64 * category_extent
                + (slot - cluster_extent) / 2.0;
            let category_start = if stacked {
                cluster_start
            } else {
                cluster_start + series_index as f64 * advance
            };
            let (rect, base, end) = if direction == BarDirection::Column {
                let y0 = map_y_oriented(start, domain, bounds, value_orientation)?;
                let y1 = map_y_oriented(end, domain, bounds, value_orientation)?;
                let center_x = bounds.x + category_start + bar_extent / 2.0;
                (
                    Rect {
                        x: bounds.x + category_start,
                        y: y0.min(y1),
                        width: bar_extent,
                        height: (y1 - y0).abs(),
                    },
                    Point { x: center_x, y: y0 },
                    Point { x: center_x, y: y1 },
                )
            } else {
                let x0 = map_x_oriented(start, domain, bounds, value_orientation)?;
                let x1 = map_x_oriented(end, domain, bounds, value_orientation)?;
                let center_y = bounds.y + category_start + bar_extent / 2.0;
                (
                    Rect {
                        x: x0.min(x1),
                        y: bounds.y + category_start,
                        width: (x1 - x0).abs(),
                        height: bar_extent,
                    },
                    Point { x: x0, y: center_y },
                    Point { x: x1, y: center_y },
                )
            };
            bars.push(BarRectangle {
                series_index,
                logical_index,
                rect,
                base,
                end,
            });
        }
    }
    Ok(bars)
}

fn render_line_geometry(
    grouping: Grouping,
    marker: bool,
    series: &[Series],
    bounds: Rect,
    blanks: DispBlanksAs,
    options: GeometryOptions,
    series_colours: &[Color],
) -> Result<Vec<PositionedElement>> {
    validate_series_values(series)?;
    let logical_series = logical_series_values(series)?;
    let category_count = series_category_count(series)?;
    let calculated_series = if blanks == DispBlanksAs::Zero {
        zero_filled_series(&logical_series, category_count)
    } else {
        logical_series.clone()
    };
    let stacked = grouping != Grouping::Standard;
    let percent = grouping == Grouping::PercentStacked;
    let layers = stacked_series_bounds(&calculated_series, stacked, percent)?;
    let domain = options
        .value
        .map(|mapping| mapping.domain)
        .unwrap_or(domain_from_layers(&layers)?);
    let value_orientation = options
        .value
        .map(|mapping| mapping.orientation)
        .unwrap_or(Orientation::MinMax);
    let mut elements = Vec::new();
    for (series_index, layer) in layers.iter().enumerate() {
        let colour = series_colour(series_colours, series_index)?;
        let indexed: Vec<_> = layer
            .iter()
            .map(|(index, _, upper)| (*index, *upper))
            .collect();
        let indexes: Vec<_> = indexed.iter().map(|(index, _)| *index).collect();
        for (start, end) in contiguous_ranges(&indexes, blanks) {
            let points = category_points(
                &indexed[start..end],
                category_count,
                domain,
                bounds,
                options.category_orientation,
                value_orientation,
            )?;
            elements.push(stroked_path(polyline_path(&points, false), colour));
        }
        if marker {
            let present: BTreeSet<_> = logical_series[series_index]
                .1
                .iter()
                .map(|(index, _)| *index)
                .collect();
            let marker_values: Vec<_> = indexed
                .iter()
                .copied()
                .filter(|(index, _)| present.contains(index))
                .collect();
            let marker_points = category_points(
                &marker_values,
                category_count,
                domain,
                bounds,
                options.category_orientation,
                value_orientation,
            )?;
            push_markers(&mut elements, &marker_points, colour);
        }
    }
    Ok(elements)
}

fn render_area_geometry(
    grouping: Grouping,
    series: &[Series],
    bounds: Rect,
    blanks: DispBlanksAs,
    options: GeometryOptions,
    series_colours: &[Color],
) -> Result<Vec<PositionedElement>> {
    validate_series_values(series)?;
    let logical_series = logical_series_values(series)?;
    let category_count = series_category_count(series)?;
    let calculated_series = if blanks == DispBlanksAs::Zero {
        zero_filled_series(&logical_series, category_count)
    } else {
        logical_series
    };
    let stacked = grouping != Grouping::Standard;
    let percent = grouping == Grouping::PercentStacked;
    let layers = stacked_series_bounds(&calculated_series, stacked, percent)?;
    let domain = options
        .value
        .map(|mapping| mapping.domain)
        .unwrap_or(domain_from_layers(&layers)?);
    let value_orientation = options
        .value
        .map(|mapping| mapping.orientation)
        .unwrap_or(Orientation::MinMax);
    let mut elements = Vec::new();
    for (series_index, layer) in layers.iter().enumerate() {
        let colour = series_colour(series_colours, series_index)?;
        let indexes: Vec<_> = layer.iter().map(|(index, _, _)| *index).collect();
        for (start, end) in contiguous_ranges(&indexes, blanks) {
            let segment = &layer[start..end];
            let top_values: Vec<_> = segment
                .iter()
                .map(|(index, _, upper)| (*index, *upper))
                .collect();
            let lower_values: Vec<_> = segment
                .iter()
                .map(|(index, lower, _)| (*index, *lower))
                .collect();
            let top = category_points(
                &top_values,
                category_count,
                domain,
                bounds,
                options.category_orientation,
                value_orientation,
            )?;
            let mut bottom = category_points(
                &lower_values,
                category_count,
                domain,
                bounds,
                options.category_orientation,
                value_orientation,
            )?;
            bottom.reverse();
            let mut commands = Vec::with_capacity(top.len() + bottom.len() + 2);
            commands.push(PathCommand::MoveTo(top[0]));
            commands.extend(top.iter().skip(1).copied().map(PathCommand::LineTo));
            commands.extend(bottom.into_iter().map(PathCommand::LineTo));
            commands.push(PathCommand::Close);
            elements.push(filled_and_stroked_path(
                Path {
                    commands,
                    fill_rule: FillRule::NonZero,
                },
                colour,
            ));
        }
    }
    Ok(elements)
}

fn render_scatter_geometry(
    style: ScatterStyle,
    series: &[Series],
    bounds: Rect,
    blanks: DispBlanksAs,
    options: GeometryOptions,
    series_colours: &[Color],
) -> Result<Vec<PositionedElement>> {
    validate_series_values(series)?;
    let mut paired_series = Vec::with_capacity(series.len());
    let mut marker_series = Vec::with_capacity(series.len());
    let mut all_x = Vec::new();
    let mut all_y = Vec::new();
    for item in series {
        let markers = matched_scatter_points(item)?;
        let paired = scatter_render_points(item, blanks)?;
        all_x.extend(paired.iter().map(|(_, x, _)| *x));
        all_y.extend(paired.iter().map(|(_, _, y)| *y));
        paired_series.push(paired);
        marker_series.push(markers);
    }
    let x_domain = options
        .scatter_x
        .map(|mapping| mapping.domain)
        .unwrap_or(data_domain(&all_x, false)?);
    let y_domain = options
        .scatter_y
        .map(|mapping| mapping.domain)
        .unwrap_or(data_domain(&all_y, false)?);
    let x_orientation = options
        .scatter_x
        .map(|mapping| mapping.orientation)
        .unwrap_or(Orientation::MinMax);
    let y_orientation = options
        .scatter_y
        .map(|mapping| mapping.orientation)
        .unwrap_or(Orientation::MinMax);
    let draw_line = matches!(
        style,
        ScatterStyle::Line
            | ScatterStyle::LineMarker
            | ScatterStyle::Smooth
            | ScatterStyle::SmoothMarker
    );
    let draw_marker = matches!(
        style,
        ScatterStyle::Marker | ScatterStyle::LineMarker | ScatterStyle::SmoothMarker
    );
    let mut elements = Vec::new();
    for (series_index, paired) in paired_series.iter().enumerate() {
        let colour = series_colour(series_colours, series_index)?;
        if draw_line {
            let indexes: Vec<_> = paired.iter().map(|(index, _, _)| *index).collect();
            for (start, end) in contiguous_ranges(&indexes, blanks) {
                let points = scatter_points(
                    &paired[start..end],
                    x_domain,
                    y_domain,
                    bounds,
                    x_orientation,
                    y_orientation,
                )?;
                elements.push(stroked_path(polyline_path(&points, false), colour));
            }
        }
        if draw_marker {
            let marker_points = scatter_points(
                &marker_series[series_index],
                x_domain,
                y_domain,
                bounds,
                x_orientation,
                y_orientation,
            )?;
            push_markers(&mut elements, &marker_points, colour);
        }
    }
    Ok(elements)
}

type ScatterPoint = (usize, f64, f64);

struct ScatterPointMaps {
    x_count: usize,
    y_count: usize,
    x_by_index: BTreeMap<usize, f64>,
    y_by_index: BTreeMap<usize, f64>,
}

fn scatter_point_maps(series: &Series) -> Result<ScatterPointMaps> {
    let Some(AxisData::Numeric(x_values)) = &series.categories else {
        return Err(ChartError::InvalidValue {
            element: "c:xVal".to_owned(),
            value: "scatter series requires numeric cached x values".to_owned(),
        });
    };
    validate_finite(&x_values.values, "c:xVal/c:numCache")?;
    let (x_count, x_points) = logical_numeric_values(x_values)?;
    let (y_count, y_points) = logical_numeric_values(&series.values)?;
    Ok(ScatterPointMaps {
        x_count,
        y_count,
        x_by_index: x_points.into_iter().collect(),
        y_by_index: y_points.into_iter().collect(),
    })
}

fn matched_scatter_points(series: &Series) -> Result<Vec<ScatterPoint>> {
    let points = scatter_point_maps(series)?;
    Ok(points
        .y_by_index
        .iter()
        .filter_map(|(index, y)| points.x_by_index.get(index).map(|x| (*index, *x, *y)))
        .collect())
}

fn scatter_render_points(series: &Series, blanks: DispBlanksAs) -> Result<Vec<ScatterPoint>> {
    let points = scatter_point_maps(series)?;
    if blanks != DispBlanksAs::Zero {
        return Ok(points
            .y_by_index
            .iter()
            .filter_map(|(index, y)| points.x_by_index.get(index).map(|x| (*index, *x, *y)))
            .collect());
    }
    let count = points.x_count.max(points.y_count);
    let present = points
        .x_by_index
        .keys()
        .chain(points.y_by_index.keys())
        .copied()
        .collect();
    Ok(zero_control_indexes(count, &present)
        .into_iter()
        .map(|index| {
            (
                index,
                points.x_by_index.get(&index).copied().unwrap_or(0.0),
                points.y_by_index.get(&index).copied().unwrap_or(0.0),
            )
        })
        .collect())
}

fn scatter_points(
    values: &[(usize, f64, f64)],
    x_domain: Domain,
    y_domain: Domain,
    bounds: Rect,
    x_orientation: Orientation,
    y_orientation: Orientation,
) -> Result<Vec<Point>> {
    values
        .iter()
        .map(|(_, x, y)| {
            Ok(Point {
                x: map_x_oriented(*x, x_domain, bounds, x_orientation)?,
                y: map_y_oriented(*y, y_domain, bounds, y_orientation)?,
            })
        })
        .collect()
}

fn render_radar_geometry(
    style: RadarStyle,
    series: &[Series],
    bounds: Rect,
    options: GeometryOptions,
    series_colours: &[Color],
) -> Result<Vec<PositionedElement>> {
    let point_series = radar_series_points(series, bounds, options)?;
    let mut elements = Vec::new();
    for (series_index, points) in point_series.iter().enumerate() {
        let colour = series_colour(series_colours, series_index)?;
        let plain_points: Vec<_> = points.iter().map(|(_, point)| *point).collect();
        if plain_points.is_empty() {
            continue;
        }
        let path = polyline_path(&plain_points, true);
        if style == RadarStyle::Filled {
            elements.push(filled_and_stroked_path(path, colour));
        } else {
            elements.push(stroked_path(path, colour));
        }
        if style == RadarStyle::Marker {
            push_markers(&mut elements, &plain_points, colour);
        }
    }
    Ok(elements)
}

fn radar_series_points(
    series: &[Series],
    bounds: Rect,
    options: GeometryOptions,
) -> Result<Vec<Vec<(usize, Point)>>> {
    validate_series_values(series)?;
    let logical_series = logical_series_values(series)?;
    let category_count = series_category_count(series)?;
    let values = logical_series
        .iter()
        .flat_map(|(_, points)| points.iter().map(|(_, value)| *value))
        .collect::<Vec<_>>();
    let mapping = options.value.unwrap_or(AxisMapping {
        domain: data_domain(&values, true)?,
        orientation: Orientation::MinMax,
    });
    let center = Point {
        x: bounds.x + bounds.width / 2.0,
        y: bounds.y + bounds.height / 2.0,
    };
    let radius = bounds.width.min(bounds.height) / 2.0;
    let mut point_series = Vec::with_capacity(logical_series.len());
    for (_, logical) in &logical_series {
        let mut points = Vec::with_capacity(logical.len());
        for (category, value) in logical {
            if *value < mapping.domain.min || *value > mapping.domain.max {
                continue;
            }
            points.push((
                *category,
                radial_point(
                    center,
                    normalized_value_oriented(*value, mapping.domain, mapping.orientation)?
                        * radius,
                    oriented_category_index(
                        *category,
                        category_count,
                        options.category_orientation,
                    ),
                    category_count,
                ),
            ));
        }
        point_series.push(points);
    }
    Ok(point_series)
}

fn render_pie_geometry(
    first_slice_angle: u16,
    hole_size: Option<u8>,
    series: &[Series],
    bounds: Rect,
    series_colours: &[Color],
) -> Result<Vec<PositionedElement>> {
    pie_slices(first_slice_angle, hole_size, series, bounds)?
        .into_iter()
        .map(|slice| {
            Ok(filled_path(
                slice.path,
                series_colour(series_colours, slice.series_index)?,
            ))
        })
        .collect()
}

struct PieSliceGeometry {
    series_index: usize,
    logical_index: usize,
    path: Path,
    anchor: Point,
    base: Point,
    end: Point,
}

fn pie_slices(
    first_slice_angle: u16,
    hole_size: Option<u8>,
    series: &[Series],
    bounds: Rect,
) -> Result<Vec<PieSliceGeometry>> {
    validate_series_values(series)?;
    let center = Point {
        x: bounds.x + bounds.width / 2.0,
        y: bounds.y + bounds.height / 2.0,
    };
    let radius = bounds.width.min(bounds.height) / 2.0;
    let mut elements = Vec::new();
    for (series_index, item) in series.iter().enumerate() {
        let (_, logical) = logical_numeric_values(&item.values)?;
        let total = logical
            .iter()
            .map(|(_, value)| *value)
            .filter(|value| *value > 0.0)
            .try_fold(0.0, |total, value| {
                checked_geometry_sum(total, value, "pie value total")
            })?;
        if total <= 0.0 {
            continue;
        }
        let mut angle = f64::from(first_slice_angle).to_radians() - std::f64::consts::FRAC_PI_2;
        for (logical_index, value) in logical {
            if value <= 0.0 {
                continue;
            }
            let next = angle + value / total * std::f64::consts::TAU;
            let path = if let Some(hole_size) = hole_size {
                doughnut_wedge(
                    center,
                    radius,
                    radius * f64::from(hole_size) / 100.0,
                    angle,
                    next,
                )
            } else {
                pie_wedge(center, radius, angle, next)
            };
            let inner_radius = hole_size
                .map(|hole| radius * f64::from(hole) / 100.0)
                .unwrap_or(0.0);
            let anchor_radius = hole_size
                .map(|_| (radius + inner_radius) / 2.0)
                .unwrap_or(radius * 2.0 / 3.0);
            let midpoint = (angle + next) / 2.0;
            elements.push(PieSliceGeometry {
                series_index,
                logical_index,
                path,
                anchor: circle_point(center, anchor_radius, midpoint),
                base: circle_point(center, inner_radius, midpoint),
                end: circle_point(center, radius, midpoint),
            });
            angle = next;
        }
    }
    Ok(elements)
}

fn validate_series_values(series: &[Series]) -> Result<()> {
    if series.is_empty() {
        return Err(ChartError::MissingElement("c:ser".to_owned()));
    }
    for item in series {
        validate_finite(&item.values.values, "c:val/c:numCache")?;
    }
    Ok(())
}

fn validate_finite(values: &[f64], element: &str) -> Result<()> {
    if let Some(value) = values.iter().find(|value| !value.is_finite()) {
        return Err(ChartError::InvalidValue {
            element: element.to_owned(),
            value: value.to_string(),
        });
    }
    Ok(())
}

type IndexedValues = Vec<(usize, f64)>;
type LogicalSeries = (usize, IndexedValues);
type GeometryLayer = Vec<(usize, f64, f64)>;

fn zero_control_indexes(count: usize, present: &BTreeSet<usize>) -> BTreeSet<usize> {
    let mut controls = present.clone();
    if count == 0 {
        return controls;
    }
    controls.insert(0);
    controls.insert(count - 1);
    for index in present {
        if *index > 0 {
            controls.insert(*index - 1);
        }
        if index + 1 < count {
            controls.insert(index + 1);
        }
    }
    controls
}

fn zero_filled_series(series: &[LogicalSeries], count: usize) -> Vec<LogicalSeries> {
    let present = series
        .iter()
        .flat_map(|(_, points)| points.iter().map(|(index, _)| *index))
        .collect();
    let controls = zero_control_indexes(count, &present);
    series
        .iter()
        .map(|(declared, points)| {
            let values: BTreeMap<_, _> = points.iter().copied().collect();
            let filled = controls
                .iter()
                .map(|index| (*index, values.get(index).copied().unwrap_or(0.0)))
                .collect();
            (*declared, filled)
        })
        .collect()
}

fn contiguous_ranges(indexes: &[usize], blanks: DispBlanksAs) -> Vec<(usize, usize)> {
    if indexes.is_empty() {
        return Vec::new();
    }
    if blanks != DispBlanksAs::Gap {
        return vec![(0, indexes.len())];
    }
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for position in 1..indexes.len() {
        if indexes[position - 1].checked_add(1) != Some(indexes[position]) {
            ranges.push((start, position));
            start = position;
        }
    }
    ranges.push((start, indexes.len()));
    ranges
}

fn logical_numeric_values(data: &NumericData) -> Result<LogicalSeries> {
    validate_finite(&data.values, "c:numCache")?;
    let (declared, indexes) = cache_layout(&data.markup, data.values.len())?;
    let declared = usize::try_from(declared).map_err(|_| ChartError::InvalidValue {
        element: "c:ptCount".to_owned(),
        value: declared.to_string(),
    })?;
    let points = indexes
        .into_iter()
        .zip(data.values.iter().copied())
        .map(|(index, value)| {
            usize::try_from(index)
                .map(|index| (index, value))
                .map_err(|_| ChartError::InvalidValue {
                    element: "c:pt/@idx".to_owned(),
                    value: index.to_string(),
                })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((declared, points))
}

fn logical_series_values(series: &[Series]) -> Result<Vec<LogicalSeries>> {
    series
        .iter()
        .map(|item| logical_numeric_values(&item.values))
        .collect()
}

fn reference_logical_count(markup: &ReferenceMarkup, value_count: usize) -> Result<usize> {
    let (declared, _) = cache_layout(markup, value_count)?;
    usize::try_from(declared).map_err(|_| ChartError::InvalidValue {
        element: "c:ptCount".to_owned(),
        value: declared.to_string(),
    })
}

fn series_category_count(series: &[Series]) -> Result<usize> {
    let mut count = 0usize;
    for item in series {
        count = count.max(reference_logical_count(
            &item.values.markup,
            item.values.values.len(),
        )?);
        if let Some(categories) = &item.categories {
            let category_count = match categories {
                AxisData::String(data) => reference_logical_count(&data.markup, data.values.len())?,
                AxisData::Numeric(data) => {
                    reference_logical_count(&data.markup, data.values.len())?
                }
            };
            count = count.max(category_count);
        }
    }
    if count == 0 {
        return Err(ChartError::InvalidValue {
            element: "c:ser".to_owned(),
            value: "cached series contain no points".to_owned(),
        });
    }
    Ok(count)
}

fn stacked_series_bounds(
    series: &[LogicalSeries],
    stacked: bool,
    percent: bool,
) -> Result<Vec<GeometryLayer>> {
    let mut positive_totals = BTreeMap::<usize, f64>::new();
    let mut negative_totals = BTreeMap::<usize, f64>::new();
    if percent {
        for (_, points) in series {
            for &(index, value) in points {
                let totals = if value >= 0.0 {
                    &mut positive_totals
                } else {
                    &mut negative_totals
                };
                let total = totals.entry(index).or_default();
                *total = checked_geometry_sum(*total, value.abs(), "stacked percentage total")?;
            }
        }
    }
    let mut positive = BTreeMap::<usize, f64>::new();
    let mut negative = BTreeMap::<usize, f64>::new();
    let mut layers = Vec::with_capacity(series.len());
    for (_, points) in series {
        let mut layer = Vec::with_capacity(points.len());
        for &(index, original) in points {
            let total = if original >= 0.0 {
                positive_totals.get(&index).copied().unwrap_or(0.0)
            } else {
                negative_totals.get(&index).copied().unwrap_or(0.0)
            };
            let value = if percent && total != 0.0 {
                original / total
            } else {
                original
            };
            if stacked {
                let accumulators = if value >= 0.0 {
                    &mut positive
                } else {
                    &mut negative
                };
                let accumulator = accumulators.entry(index).or_default();
                let lower = *accumulator;
                *accumulator = checked_geometry_sum(*accumulator, value, "stacked value total")?;
                layer.push((index, lower, *accumulator));
            } else {
                layer.push((index, 0.0, value));
            }
        }
        layers.push(layer);
    }
    Ok(layers)
}

fn checked_geometry_sum(current: f64, value: f64, context: &str) -> Result<f64> {
    let sum = current + value;
    if sum.is_finite() {
        Ok(sum)
    } else {
        Err(ChartError::InvalidValue {
            element: "chart geometry aggregate".to_owned(),
            value: format!("{context} is nonfinite"),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Domain {
    min: f64,
    max: f64,
}

fn nice_number_scale(
    extent: Domain,
    pinned_minimum: Option<f64>,
    pinned_maximum: Option<f64>,
    target_tick_count: usize,
) -> Result<AxisScale> {
    if target_tick_count < 2
        || !extent.min.is_finite()
        || !extent.max.is_finite()
        || pinned_minimum.is_some_and(|value| !value.is_finite())
        || pinned_maximum.is_some_and(|value| !value.is_finite())
    {
        return Err(ChartError::InvalidValue {
            element: "chart axis scale".to_owned(),
            value: "scale bounds and target tick count must be finite and valid".to_owned(),
        });
    }

    let mut data_min = extent.min.min(extent.max);
    let mut data_max = extent.min.max(extent.max);
    if data_min == data_max {
        let expanded = expand_constant_domain(data_min)?;
        data_min = expanded.min;
        data_max = expanded.max;
    }
    let requested_min = match (pinned_minimum, pinned_maximum) {
        (Some(minimum), _) => minimum,
        (None, Some(maximum)) if data_min >= maximum => {
            extend_bound(maximum, stable_positive_step(data_min, data_max, 3)?, false)?
        }
        (None, _) => data_min,
    };
    let requested_max = match (pinned_minimum, pinned_maximum) {
        (_, Some(maximum)) => maximum,
        (Some(minimum), None) if data_max <= minimum => {
            extend_bound(minimum, stable_positive_step(data_min, data_max, 3)?, true)?
        }
        (_, None) => data_max,
    };
    if requested_min >= requested_max {
        return Err(ChartError::InvalidValue {
            element: "c:scaling".to_owned(),
            value: format!("minimum {requested_min} is not less than maximum {requested_max}"),
        });
    }

    let raw_step = stable_positive_step(requested_min, requested_max, target_tick_count)?;
    let step = nice_step(raw_step)?;
    let rounded_minimum = (requested_min / step).floor() * step;
    let rounded_maximum = (requested_max / step).ceil() * step;
    let lower_fallback = pinned_minimum.is_none() && !rounded_minimum.is_finite();
    let upper_fallback = pinned_maximum.is_none() && !rounded_maximum.is_finite();
    let minimum = pinned_minimum.unwrap_or(if rounded_minimum.is_finite() {
        rounded_minimum
    } else {
        requested_min
    });
    let maximum = pinned_maximum.unwrap_or(if rounded_maximum.is_finite() {
        rounded_maximum
    } else {
        requested_max
    });
    if !minimum.is_finite() || !maximum.is_finite() || minimum >= maximum {
        return Err(ChartError::InvalidValue {
            element: "chart axis scale".to_owned(),
            value: "nice-number bounds are nonfinite or empty".to_owned(),
        });
    }

    let first = (minimum / step).ceil();
    let last = (maximum / step).floor();
    let tick_count = if last >= first {
        (last - first).min(1024.0) as usize + 1
    } else {
        0
    };
    let mut ticks = Vec::with_capacity(tick_count);
    for index in 0..tick_count {
        let tick = (first + index as f64) * step;
        if tick.is_finite() && tick >= minimum && tick <= maximum {
            ticks.push(clean_tick(tick, step));
        }
    }
    if lower_fallback && ticks.first().is_none_or(|tick| *tick > minimum) {
        ticks.insert(0, minimum);
    }
    if upper_fallback && ticks.last().is_none_or(|tick| *tick < maximum) {
        ticks.push(maximum);
    }
    if ticks.len() < 2 {
        ticks.extend([minimum, maximum]);
        ticks.sort_by(f64::total_cmp);
    }
    ticks.dedup_by(|left, right| *left == *right);
    if ticks.len() < 2 || !ticks.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err(ChartError::InvalidValue {
            element: "chart axis scale".to_owned(),
            value: "scale cannot produce two increasing finite ticks".to_owned(),
        });
    }
    Ok(AxisScale {
        domain: Domain {
            min: minimum,
            max: maximum,
        },
        ticks,
    })
}

const MIN_POSITIVE_SUBNORMAL: f64 = f64::from_bits(1);

fn stable_positive_step(minimum: f64, maximum: f64, target_tick_count: usize) -> Result<f64> {
    let scale = minimum.abs().max(maximum.abs());
    let scale = if scale == 0.0 {
        MIN_POSITIVE_SUBNORMAL
    } else {
        scale
    };
    let normalized =
        (maximum / scale - minimum / scale) / target_tick_count.saturating_sub(1) as f64;
    let step = normalized * scale;
    if normalized.is_finite() && normalized > 0.0 && step.is_finite() {
        Ok(step.max(MIN_POSITIVE_SUBNORMAL))
    } else {
        Err(ChartError::InvalidValue {
            element: "chart axis scale".to_owned(),
            value: "scale step is nonfinite or empty".to_owned(),
        })
    }
}

fn nice_step(raw_step: f64) -> Result<f64> {
    if !raw_step.is_finite() || raw_step <= 0.0 {
        return Err(ChartError::InvalidValue {
            element: "chart axis scale".to_owned(),
            value: format!("invalid raw tick step {raw_step}"),
        });
    }
    let magnitude = 10.0_f64
        .powf(raw_step.log10().floor())
        .max(MIN_POSITIVE_SUBNORMAL);
    let fraction = raw_step / magnitude;
    let multiplier = if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    let step = (multiplier * magnitude).max(MIN_POSITIVE_SUBNORMAL);
    if step.is_finite() && step > 0.0 {
        Ok(step)
    } else {
        Err(ChartError::InvalidValue {
            element: "chart axis scale".to_owned(),
            value: "nice-number step is nonfinite".to_owned(),
        })
    }
}

fn expand_constant_domain(value: f64) -> Result<Domain> {
    if value == 0.0 {
        return Ok(Domain {
            min: -1.0,
            max: 1.0,
        });
    }
    let padding = (value.abs() * 0.5).max(MIN_POSITIVE_SUBNORMAL);
    let minimum = value - padding;
    let maximum = value + padding;
    if minimum.is_finite() && maximum.is_finite() && minimum < maximum {
        return Ok(Domain {
            min: minimum,
            max: maximum,
        });
    }
    let domain = if value.is_sign_positive() {
        Domain {
            min: 0.0,
            max: value,
        }
    } else {
        Domain {
            min: value,
            max: 0.0,
        }
    };
    if domain.min < domain.max {
        Ok(domain)
    } else {
        Err(ChartError::InvalidValue {
            element: "chart axis scale".to_owned(),
            value: format!("constant value {value} has no finite renderable extent"),
        })
    }
}

fn extend_bound(bound: f64, span: f64, positive: bool) -> Result<f64> {
    let candidate = if positive { bound + span } else { bound - span };
    let extended = if candidate.is_finite()
        && if positive {
            candidate > bound
        } else {
            candidate < bound
        } {
        candidate
    } else if positive {
        bound.next_up()
    } else {
        bound.next_down()
    };
    if extended.is_finite()
        && if positive {
            extended > bound
        } else {
            extended < bound
        }
    {
        Ok(extended)
    } else {
        Err(ChartError::InvalidValue {
            element: "c:scaling".to_owned(),
            value: format!("one-sided bound {bound} leaves no finite automatic extent"),
        })
    }
}

fn clean_tick(value: f64, step: f64) -> f64 {
    if value.abs() <= step.abs() * 1.0e-12 {
        0.0
    } else {
        value
    }
}

fn domain_from_layers(layers: &[GeometryLayer]) -> Result<Domain> {
    let values = layers
        .iter()
        .flatten()
        .flat_map(|(_, lower, upper)| [*lower, *upper]);
    let mut min = 0.0_f64;
    let mut max = 0.0_f64;
    for value in values {
        if !value.is_finite() {
            return Err(ChartError::InvalidValue {
                element: "chart geometry domain".to_owned(),
                value: "aggregate produced a nonfinite value".to_owned(),
            });
        }
        min = min.min(value);
        max = max.max(value);
    }
    if min == max {
        max = 1.0;
    }
    Ok(Domain { min, max })
}

fn data_domain(values: &[f64], include_zero: bool) -> Result<Domain> {
    validate_finite(values, "chart geometry cache")?;
    let Some(first) = values.first().copied() else {
        return Err(ChartError::InvalidValue {
            element: "c:numCache".to_owned(),
            value: "cached series contain no points".to_owned(),
        });
    };
    let mut min = first;
    let mut max = first;
    for value in values.iter().copied() {
        min = min.min(value);
        max = max.max(value);
    }
    if include_zero {
        min = min.min(0.0);
        max = max.max(0.0);
    }
    if min == max {
        if !include_zero {
            return expand_constant_domain(min);
        }
        if min > 0.0 {
            min = 0.0;
        } else if max < 0.0 {
            max = 0.0;
        } else {
            max = 1.0;
        }
    }
    Ok(Domain { min, max })
}

fn normalized_value(value: f64, domain: Domain) -> Result<f64> {
    let scale = value
        .abs()
        .max(domain.min.abs())
        .max(domain.max.abs())
        .max(1.0);
    let value = value / scale;
    let min = domain.min / scale;
    let max = domain.max / scale;
    let range = max - min;
    let normalized = (value - min) / range;
    if !range.is_finite() || range <= 0.0 || !normalized.is_finite() {
        return Err(ChartError::InvalidValue {
            element: "chart geometry domain".to_owned(),
            value: format!("cannot map finite domain {} to {}", domain.min, domain.max),
        });
    }
    Ok(normalized)
}

fn normalized_value_oriented(value: f64, domain: Domain, orientation: Orientation) -> Result<f64> {
    let normalized = normalized_value(value, domain)?;
    Ok(if orientation == Orientation::MaxMin {
        1.0 - normalized
    } else {
        normalized
    })
}

fn map_x_oriented(
    value: f64,
    domain: Domain,
    bounds: Rect,
    orientation: Orientation,
) -> Result<f64> {
    let coordinate =
        bounds.x + normalized_value_oriented(value, domain, orientation)? * bounds.width;
    if coordinate.is_finite() {
        Ok(coordinate)
    } else {
        Err(ChartError::InvalidValue {
            element: "chart geometry coordinate".to_owned(),
            value: "x coordinate is nonfinite".to_owned(),
        })
    }
}

fn map_y_oriented(
    value: f64,
    domain: Domain,
    bounds: Rect,
    orientation: Orientation,
) -> Result<f64> {
    let coordinate = bounds.y + bounds.height
        - normalized_value_oriented(value, domain, orientation)? * bounds.height;
    if coordinate.is_finite() {
        Ok(coordinate)
    } else {
        Err(ChartError::InvalidValue {
            element: "chart geometry coordinate".to_owned(),
            value: "y coordinate is nonfinite".to_owned(),
        })
    }
}

fn oriented_category_index(index: usize, count: usize, orientation: Orientation) -> usize {
    if orientation == Orientation::MaxMin && index < count {
        count - index - 1
    } else {
        index
    }
}

fn category_points(
    values: &[(usize, f64)],
    count: usize,
    domain: Domain,
    bounds: Rect,
    category_orientation: Orientation,
    value_orientation: Orientation,
) -> Result<Vec<Point>> {
    values
        .iter()
        .map(|(index, value)| {
            let index = oriented_category_index(*index, count, category_orientation);
            let x = bounds.x + (index as f64 + 0.5) / count as f64 * bounds.width;
            let y = map_y_oriented(*value, domain, bounds, value_orientation)?;
            if !x.is_finite() {
                return Err(ChartError::InvalidValue {
                    element: "chart geometry coordinate".to_owned(),
                    value: "category x coordinate is nonfinite".to_owned(),
                });
            }
            Ok(Point { x, y })
        })
        .collect()
}

fn polyline_path(points: &[Point], close: bool) -> Path {
    let mut commands = Vec::with_capacity(points.len() + usize::from(close));
    if let Some(first) = points.first() {
        commands.push(PathCommand::MoveTo(*first));
        commands.extend(points.iter().skip(1).copied().map(PathCommand::LineTo));
        if close {
            commands.push(PathCommand::Close);
        }
    }
    Path {
        commands,
        fill_rule: FillRule::NonZero,
    }
}

fn pie_wedge(center: Point, radius: f64, start: f64, end: f64) -> Path {
    let first = circle_point(center, radius, start);
    let mut commands = vec![PathCommand::MoveTo(center), PathCommand::LineTo(first)];
    append_arc(&mut commands, center, radius, start, end);
    commands.push(PathCommand::Close);
    Path {
        commands,
        fill_rule: FillRule::NonZero,
    }
}

fn doughnut_wedge(
    center: Point,
    outer_radius: f64,
    inner_radius: f64,
    start: f64,
    end: f64,
) -> Path {
    let outer_start = circle_point(center, outer_radius, start);
    let inner_end = circle_point(center, inner_radius, end);
    let mut commands = vec![PathCommand::MoveTo(outer_start)];
    append_arc(&mut commands, center, outer_radius, start, end);
    commands.push(PathCommand::LineTo(inner_end));
    append_arc(&mut commands, center, inner_radius, end, start);
    commands.push(PathCommand::Close);
    Path {
        commands,
        fill_rule: FillRule::NonZero,
    }
}

fn append_arc(commands: &mut Vec<PathCommand>, center: Point, radius: f64, start: f64, end: f64) {
    let segments = ((end - start).abs() / std::f64::consts::FRAC_PI_2)
        .ceil()
        .max(1.0) as usize;
    let sweep = (end - start) / segments as f64;
    for segment in 0..segments {
        let angle = start + segment as f64 * sweep;
        let next = angle + sweep;
        let factor = 4.0 / 3.0 * (sweep / 4.0).tan();
        let from = circle_point(center, radius, angle);
        let to = circle_point(center, radius, next);
        commands.push(PathCommand::CurveTo {
            c1: Point {
                x: from.x - factor * radius * angle.sin(),
                y: from.y + factor * radius * angle.cos(),
            },
            c2: Point {
                x: to.x + factor * radius * next.sin(),
                y: to.y - factor * radius * next.cos(),
            },
            to,
        });
    }
}

fn circle_point(center: Point, radius: f64, angle: f64) -> Point {
    Point {
        x: center.x + radius * angle.cos(),
        y: center.y + radius * angle.sin(),
    }
}

fn radial_point(center: Point, radius: f64, index: usize, count: usize) -> Point {
    circle_point(
        center,
        radius,
        index as f64 * std::f64::consts::TAU / count as f64 - std::f64::consts::FRAC_PI_2,
    )
}

fn marker_path(center: Point) -> Path {
    const RADIUS: f64 = 2.5;
    const KAPPA: f64 = 0.552_284_749_830_793_6;
    let control = RADIUS * KAPPA;
    Path {
        commands: vec![
            PathCommand::MoveTo(Point {
                x: center.x + RADIUS,
                y: center.y,
            }),
            PathCommand::CurveTo {
                c1: Point {
                    x: center.x + RADIUS,
                    y: center.y + control,
                },
                c2: Point {
                    x: center.x + control,
                    y: center.y + RADIUS,
                },
                to: Point {
                    x: center.x,
                    y: center.y + RADIUS,
                },
            },
            PathCommand::CurveTo {
                c1: Point {
                    x: center.x - control,
                    y: center.y + RADIUS,
                },
                c2: Point {
                    x: center.x - RADIUS,
                    y: center.y + control,
                },
                to: Point {
                    x: center.x - RADIUS,
                    y: center.y,
                },
            },
            PathCommand::CurveTo {
                c1: Point {
                    x: center.x - RADIUS,
                    y: center.y - control,
                },
                c2: Point {
                    x: center.x - control,
                    y: center.y - RADIUS,
                },
                to: Point {
                    x: center.x,
                    y: center.y - RADIUS,
                },
            },
            PathCommand::CurveTo {
                c1: Point {
                    x: center.x + control,
                    y: center.y - RADIUS,
                },
                c2: Point {
                    x: center.x + RADIUS,
                    y: center.y - control,
                },
                to: Point {
                    x: center.x + RADIUS,
                    y: center.y,
                },
            },
            PathCommand::Close,
        ],
        fill_rule: FillRule::NonZero,
    }
}

fn push_markers(elements: &mut Vec<PositionedElement>, points: &[Point], colour: Color) {
    for point in points {
        elements.push(filled_path(marker_path(*point), colour));
    }
}

fn series_colour(series_colours: &[Color], index: usize) -> Result<Color> {
    series_colours
        .get(index)
        .copied()
        .ok_or_else(|| ChartError::InvalidValue {
            element: "chart series palette".to_owned(),
            value: format!("missing resolved colour for series {index}"),
        })
}

fn filled_path(path: Path, color: Color) -> PositionedElement {
    PositionedElement::Path(PathElement {
        path,
        fill: Some(Paint::Solid(color)),
        stroke: None,
    })
}

fn stroked_path(path: Path, color: Color) -> PositionedElement {
    PositionedElement::Path(PathElement {
        path,
        fill: None,
        stroke: Some(Stroke::new(Paint::Solid(color), 1.5)),
    })
}

fn filled_and_stroked_path(path: Path, color: Color) -> PositionedElement {
    PositionedElement::Path(PathElement {
        path,
        fill: Some(Paint::Solid(Color {
            a: color.a * 0.55,
            ..color
        })),
        stroke: Some(Stroke::new(Paint::Solid(color), 1.0)),
    })
}

/// A chart drawn in 400 by 300 points with the deterministic fonts, for tests.
#[cfg(test)]
pub(super) fn render_for_test(space: &CT_ChartSpace) -> Result<GroupElement> {
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
    };
    render_chart(
        space,
        bounds,
        &CT_OfficeStyleSheet::office_default(),
        &ColorMap::default(),
        &mut FontManager::new_deterministic().unwrap(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(xml: &str) -> CT_ChartSpace {
        CT_ChartSpace::from_xml(xml.as_bytes()).unwrap()
    }

    /// A scatter chart whose value axes show the year of their ticks, with
    /// `extra` written first in the chart space.
    fn yearly_chart(extra: &str) -> String {
        let data = ChartData {
            categories: vec!["43844".into(), "43874".into()],
            series: vec![("Sales".into(), vec![43844.0, 43874.0])],
            ..ChartData::default()
        };
        let (xml, _) = authored_chart_parts(ChartKind::Scatter, &data, "rId1").unwrap();
        let xml = String::from_utf8(xml).unwrap();
        let root = xml.find("<c:chartSpace").unwrap();
        let root_end = root + xml[root..].find('>').unwrap() + 1;
        let xml = format!("{}{extra}{}", &xml[..root_end], &xml[root_end..]);
        xml.replace(
            "<c:crossAx",
            "<c:numFmt formatCode=\"yyyy\" sourceLinked=\"0\"/><c:crossAx",
        )
    }

    fn label_texts(space: &CT_ChartSpace) -> BTreeSet<String> {
        let group = render_for_test(space).unwrap();
        let mut texts = BTreeSet::new();
        let mut stack = vec![&group];
        while let Some(group) = stack.pop() {
            for child in &group.children {
                match child {
                    PositionedElement::Text(run) => {
                        texts.insert(run.text.clone());
                    }
                    PositionedElement::Group(inner) => stack.push(inner),
                    _ => {}
                }
            }
        }
        texts
    }

    /// `xml` with the `c:axPos` of its `axis` element (`catAx` or `valAx`) set.
    fn with_axis_position(xml: &str, axis: &str, position: &str) -> String {
        let at = xml.find(&format!("<c:{axis}")).unwrap();
        let tag = at + xml[at..].find("<c:axPos val=\"").unwrap() + "<c:axPos val=\"".len();
        let end = tag + xml[tag..].find('"').unwrap();
        format!("{}{position}{}", &xml[..tag], &xml[end..])
    }

    #[test]
    fn the_axes_of_a_bar_line_or_area_chart_follow_the_direction_of_the_plot() {
        // (kind, horizontal bars, `axPos` of the category and value axes as
        // written, as Excel draws them): openpyxl writes `l` for both axes of
        // a column chart; an axis already on a side of its family stays.
        let rows = [
            (ChartKind::Bar, false, ("l", "l"), ("b", "l")),
            (ChartKind::Bar, true, ("b", "l"), ("l", "b")),
            (ChartKind::Bar, true, ("r", "t"), ("r", "t")),
            (ChartKind::Line, false, ("l", "l"), ("b", "l")),
            (ChartKind::Area, false, ("t", "r"), ("t", "r")),
        ];
        let data = ChartData {
            categories: vec!["One".into(), "Two".into()],
            series: vec![("Low".into(), vec![1.0, 2.0])],
            ..ChartData::default()
        };
        let drawn = |xml: &str| format!("{:?}", render_for_test(&space(xml)).unwrap());
        for (kind, horizontal, written, drawn_as) in rows {
            let (xml, _) = authored_chart_parts(kind, &data, "rId1").unwrap();
            let mut xml = String::from_utf8(xml).unwrap();
            if horizontal {
                xml = xml.replace("<c:barDir val=\"col\"/>", "<c:barDir val=\"bar\"/>");
            }
            let at = |(category, value): (&str, &str)| {
                let xml = with_axis_position(&xml, "catAx", category);
                with_axis_position(&xml, "valAx", value)
            };
            let what = format!("{kind:?} horizontal {horizontal}, {written:?}");
            // Where the axes go...
            let chart = space(&at(written));
            let plot = &chart.chart.plot_area.plots().unwrap()[0];
            let mut axes = chart.chart.plot_area.axes().unwrap();
            orient_axes(plot, &mut axes);
            let place = |kind| axes.iter().find(|axis| axis.kind == kind).unwrap().position;
            let expected = |letter: &str| match letter {
                "b" => AxisPosition::Bottom,
                "l" => AxisPosition::Left,
                "r" => AxisPosition::Right,
                _ => AxisPosition::Top,
            };
            assert_eq!(place(AxisKind::Category), expected(drawn_as.0), "{what}");
            assert_eq!(place(AxisKind::Value), expected(drawn_as.1), "{what}");
            // ... and that the render takes them there (not `assert_eq!`: a
            // failure would print both drawings).
            assert!(drawn(&at(written)) == drawn(&at(drawn_as)), "{what}");
        }
    }

    #[test]
    fn a_chart_counts_its_dates_in_the_date_system_of_its_chart_space() {
        let in_1900 = label_texts(&space(&yearly_chart("")));
        let in_1904 = label_texts(&space(&yearly_chart("<c:date1904 val=\"1\"/>")));
        assert!(in_1900.contains("2020"), "{in_1900:?}");
        assert!(in_1904.contains("2024"), "{in_1904:?}");
        assert!(!in_1904.contains("2020"), "{in_1904:?}");
        for (date1904, system) in [
            ("", DateSystem::Date1900),
            ("<c:date1904/>", DateSystem::Date1904),
            ("<c:date1904 val=\"0\"/>", DateSystem::Date1900),
        ] {
            let read = space(&yearly_chart(date1904)).date_system().unwrap();
            assert_eq!(read, system, "{date1904}");
        }
    }

    #[test]
    fn axis_and_label_values_show_as_excel_shows_them() {
        let format = |code: &str| NumberFormat::new(code.to_owned(), false).unwrap();
        let in_1900 = FormatOptions::default();
        let shown = |code: Option<&str>, value| {
            format_axis_value(code.map(format).as_ref(), value, &in_1900).unwrap()
        };
        assert_eq!(shown(Some("d-mmm-yy"), 45306.0), "15-Jan-24");
        assert_eq!(shown(Some("[$-1009]yyyy/mm/dd"), 45306.0), "2024/01/15");
        assert_eq!(shown(Some("# ?/?"), 1.5), "1 1/2");
        assert_eq!(shown(Some("0.0;[Red](0.0)"), -2.0), "(2.0)");
        assert_eq!(shown(None, 0.1 + 0.2), "0.3");
        // Names in the language of the tag, as Excel writes them.
        assert_eq!(shown(Some("[$-40C]mmmm yyyy"), 45306.0), "janvier 2024");
        assert_eq!(shown(Some("[$-407]ddd d"), 45306.0), "Mo 15");
        assert_eq!(shown(Some("[$-411]mmmm yyyy"), 45306.0), "1月 2024");
        assert_eq!(shown(Some("[$-419]dddd"), 45306.0), "понедельник");
        // A code Excel cannot read, and month names of a language without
        // a table (Hebrew), show as General and are reported.
        for code in ["0.0e+00", "[$-40D]mmmm yyyy"] {
            assert_eq!(shown(Some(code), 45306.0), "45306", "{code}");
            assert!(!format(code).is_supported(), "{code}");
        }
        assert!(format("[$€-40C]#,##0.00").is_supported());
        assert!(format("[$-419]h:mm AM/PM").is_supported());
        let reported =
            space(&yearly_chart("").replace("formatCode=\"yyyy\"", "formatCode=\"[$-40D]mmmm\""));
        assert_eq!(
            unsupported_number_formats(&reported.chart).unwrap(),
            vec!["[$-40D]mmmm".to_owned()]
        );
    }

    /// A column chart of `series` series (named `Name0`, `Name1`, ... when
    /// `named`) with `title` and `auto_title_deleted` written as given.
    fn titled_chart(series: usize, named: bool, title: &str, auto_title_deleted: &str) -> String {
        let series: String = (0..series)
            .map(|index| {
                let name = if named {
                    format!(
                        "<c:tx><c:strRef><c:f>S!$B$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>Name{index}</c:v></c:pt></c:strCache></c:strRef></c:tx>"
                    )
                } else {
                    String::new()
                };
                format!(
                    "<c:ser><c:idx val=\"{index}\"/><c:order val=\"{index}\"/>{name}\
                     <c:cat><c:strRef><c:f>S!$A$2:$A$3</c:f><c:strCache><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>One</c:v></c:pt><c:pt idx=\"1\"><c:v>Two</c:v></c:pt></c:strCache></c:strRef></c:cat>\
                     <c:val><c:numRef><c:f>S!$B$2:$B$3</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>1</c:v></c:pt><c:pt idx=\"1\"><c:v>2</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>"
                )
            })
            .collect();
        format!(
            "<c:chartSpace xmlns:c=\"{C_NS}\" xmlns:a=\"{A_NS}\" xmlns:r=\"{R_NS}\"><c:chart>{title}{auto_title_deleted}\
             <c:plotArea><c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>{series}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:barChart>\
             <c:catAx><c:axId val=\"1\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"2\"/></c:catAx>\
             <c:valAx><c:axId val=\"2\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:crossAx val=\"1\"/></c:valAx>\
             </c:plotArea></c:chart></c:chartSpace>"
        )
    }

    const EMPTY_TITLE: &str = "<c:title><c:overlay val=\"0\"/></c:title>";

    fn rich_title(properties: &str, text: &str) -> String {
        format!(
            "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr lang=\"en-US\"{properties}/><a:t>{text}</a:t></a:r></a:p></c:rich></c:tx></c:title>"
        )
    }

    /// The same document with the chart namespace as its default one.
    fn without_prefix(xml: &str) -> String {
        xml.replace("xmlns:c=", "xmlns=")
            .replace("<c:", "<")
            .replace("</c:", "</")
    }

    /// `xml` drawn in a chart `width` by `height` points: the drawing, and
    /// what it leaves out.
    fn render_in(xml: &str, width: f64, height: f64) -> Result<(GroupElement, Vec<String>)> {
        render_with(xml, width, height, &CT_OfficeStyleSheet::office_default())
    }

    fn render_with(
        xml: &str,
        width: f64,
        height: f64,
        theme: &CT_OfficeStyleSheet,
    ) -> Result<(GroupElement, Vec<String>)> {
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        render_chart_noted(
            &space(xml),
            bounds,
            theme,
            &ColorMap::default(),
            &mut FontManager::new_deterministic().unwrap(),
        )
    }

    /// The text runs larger than the 9 point labels of a chart, in drawing
    /// order: its title.
    fn title_runs_of(group: &GroupElement) -> Vec<GlyphRun> {
        let mut runs = Vec::new();
        let mut stack = vec![group];
        while let Some(group) = stack.pop() {
            for child in &group.children {
                match child {
                    PositionedElement::Text(run) if run.font_size > 9.5 => runs.push(run.clone()),
                    PositionedElement::Group(inner) => stack.push(inner),
                    _ => {}
                }
            }
        }
        runs
    }

    fn title_runs(xml: &str) -> Vec<GlyphRun> {
        title_runs_of(&render_in(xml, 400.0, 300.0).unwrap().0)
    }

    fn title_text(xml: &str) -> Option<String> {
        let runs = title_runs(xml);
        (!runs.is_empty()).then(|| {
            runs.iter()
                .map(|run| run.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
    }

    /// What the drawing of `xml` leaves out, in a chart of 400 by 300 points.
    fn notes(xml: &str) -> Vec<String> {
        render_in(xml, 400.0, 300.0).unwrap().1
    }

    /// The top and the bottom of the plot area: where the clipped group of
    /// the marks starts and ends.
    fn plot_span(group: &GroupElement) -> (f64, f64) {
        let clip = group
            .children
            .iter()
            .find_map(|child| match child {
                PositionedElement::Group(inner) => inner.clip.as_ref(),
                _ => None,
            })
            .unwrap();
        let heights: Vec<f64> = clip
            .commands
            .iter()
            .filter_map(|command| match command {
                PathCommand::MoveTo(point) | PathCommand::LineTo(point) => Some(point.y),
                _ => None,
            })
            .collect();
        (
            heights.iter().copied().fold(f64::MAX, f64::min),
            heights.iter().copied().fold(f64::MIN, f64::max),
        )
    }

    /// The top of the plot area of `xml` in a chart of 400 by 300 points.
    fn plot_top(xml: &str) -> f64 {
        plot_span(&render_in(xml, 400.0, 300.0).unwrap().0).0
    }

    #[test]
    fn a_chart_is_titled_as_excel_titles_it() {
        let sales = rich_title("", "Sales");
        let linked = "<c:title><c:tx><c:strRef><c:f>S!$A$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>Linked</c:v></c:pt></c:strCache></c:strRef></c:tx></c:title>";
        let deleted = "<c:autoTitleDeleted val=\"1\"/>";
        let kept = "<c:autoTitleDeleted val=\"0\"/>";
        // (series, named, c:title, c:autoTitleDeleted, title drawn)
        // openpyxl's shape of a title: no run properties, a space before `/>`.
        let openpyxl = "<c:title><c:tx><c:rich><a:bodyPr /><a:p><a:pPr><a:defRPr /></a:pPr><a:r><a:t>CHARTTITLE of the chart</a:t></a:r></a:p></c:rich></c:tx></c:title>";
        let rows: [(usize, bool, &str, &str, Option<&str>); 19] = [
            // No title: one named series gives its name, unless the title was deleted.
            (1, true, "", "", Some("Name0")),
            (1, true, "", kept, Some("Name0")),
            (1, true, "", deleted, None),
            (1, false, "", "", None), // Excel for Mac draws none over a series with no name
            (2, true, "", "", None),
            (2, true, "", kept, None),
            // An empty title: the name of the one series, else "Chart Title".
            (1, true, EMPTY_TITLE, "", Some("Name0")),
            (1, true, EMPTY_TITLE, kept, Some("Name0")),
            (1, true, EMPTY_TITLE, deleted, None),
            (1, false, EMPTY_TITLE, "", Some("Series 1")), // as the legend names it
            (2, true, EMPTY_TITLE, "", Some("Chart Title")),
            (3, true, EMPTY_TITLE, kept, Some("Chart Title")),
            (2, true, EMPTY_TITLE, deleted, None),
            // A title with text is drawn, deleted flag or not.
            (1, true, &sales, "", Some("Sales")),
            (2, true, &sales, kept, Some("Sales")),
            (2, true, &sales, deleted, Some("Sales")),
            (2, true, linked, "", Some("Linked")),
            (3, true, openpyxl, "", Some("CHARTTITLE of the chart")),
            (
                2,
                true,
                "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t></a:t></a:r></a:p></c:rich></c:tx></c:title>",
                "",
                None,
            ),
        ];
        for (series, named, title, auto_title_deleted, drawn) in rows {
            let xml = titled_chart(series, named, title, auto_title_deleted);
            let label = format!("{series} series, named {named}, {title}, {auto_title_deleted}");
            // Whichever prefix the file spells for the chart namespace.
            for xml in [xml.clone(), without_prefix(&xml)] {
                assert_eq!(title_text(&xml).as_deref(), drawn, "{label}");
            }
        }
    }

    #[test]
    fn a_title_is_set_as_it_says_and_the_plot_gives_it_room() {
        let chart_text = "<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1800\"/></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>";
        let by_paragraph = "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"2000\" b=\"0\"/></a:pPr><a:r><a:rPr lang=\"en-US\"/><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx></c:title>";
        let over_the_plot = "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"1\"/></c:title>";
        let without_value = "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay/></c:title>";
        let text_properties = "<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1400\" b=\"0\"/></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>";
        let empty_set_by_text_properties =
            format!("<c:title><c:overlay val=\"0\"/>{text_properties}</c:title>");
        let linked_set_by_text_properties = format!(
            "<c:title><c:tx><c:strRef><c:f>S!$A$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>Linked</c:v></c:pt></c:strCache></c:strRef></c:tx>{text_properties}</c:title>"
        );
        let coloured = "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr><a:solidFill><a:srgbClr val=\"757575\"/></a:solidFill><a:latin typeface=\"Arial\"/></a:rPr><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx></c:title>";
        // (c:title, text of the chart space, size, bold, room taken from the plot)
        let rows = [
            // Excel's default: 18 points, bold.
            (rich_title("", "Sales"), "", 18.0, true, true),
            (
                rich_title(" sz=\"2400\" b=\"0\"", "Sales"),
                "",
                24.0,
                false,
                true,
            ),
            (by_paragraph.to_owned(), "", 20.0, false, true),
            // 1.2 times the size the chart sets for its text.
            (rich_title("", "Sales"), chart_text, 21.6, true, true),
            // A title over the plot leaves the plot its size, also when
            // `c:overlay` has no value (true).
            (over_the_plot.to_owned(), "", 18.0, true, false),
            (without_value.to_owned(), "", 18.0, true, false),
            // A title with no text of its own is set by its `c:txPr`, as
            // Excel sets an empty or a linked one.
            (empty_set_by_text_properties.clone(), "", 14.0, false, true),
            (linked_set_by_text_properties.clone(), "", 14.0, false, true),
        ];
        let untitled = plot_top(&titled_chart(2, true, "", ""));
        for (title, text, size, bold, takes_room) in rows {
            let xml = titled_chart(2, true, &title, "")
                .replace("</c:chart>", &format!("</c:chart>{text}"));
            let runs = title_runs(&xml);
            assert_eq!(runs.len(), 1, "{title}");
            assert!(
                (runs[0].font_size - size).abs() < 1e-9,
                "{title}: {}",
                runs[0].font_size
            );
            assert_eq!(runs[0].bold, bold, "{title}");
            // Centred on the chart, 400 points wide.
            let width: f64 = runs[0].advances.iter().sum();
            assert!(
                (runs[0].origin.x + width / 2.0 - 200.0).abs() < 1e-6,
                "{title}"
            );
            let top = plot_top(&xml);
            if takes_room {
                assert!(
                    top > untitled + 10.0 && top > runs[0].origin.y,
                    "{title}: {top}"
                );
            } else {
                assert_eq!(top, untitled, "{title}");
            }
        }
        let runs = title_runs(&titled_chart(2, true, coloured, ""));
        assert_eq!(
            runs[0].color,
            Color {
                r: 117.0 / 255.0,
                g: 117.0 / 255.0,
                b: 117.0 / 255.0,
                a: 1.0
            }
        );
    }

    #[test]
    fn a_title_wider_than_the_chart_breaks_at_its_spaces() {
        let long =
            "A title of many words that cannot fit on one line of a chart four hundred points wide";
        let runs = title_runs(&titled_chart(2, true, &rich_title("", long), ""));
        assert!(runs.len() > 1);
        for run in &runs {
            assert!(
                run.advances.iter().sum::<f64>() <= 400.0 - 12.0,
                "{}",
                run.text
            );
            assert!(run.origin.x >= 0.0);
        }
        let words: Vec<&str> = runs.iter().flat_map(|run| run.text.split(' ')).collect();
        assert_eq!(words.join(" "), long);
        // The plot gives room to every line.
        assert!(
            plot_top(&titled_chart(2, true, &rich_title("", long), ""))
                > runs[runs.len() - 1].origin.y
        );
    }

    #[test]
    fn a_series_name_in_a_chart_reads_alike_whichever_prefix_the_file_spells() {
        // `c:tx` holding a literal `c:v`: the chart space declares the prefix,
        // so the series kept no binding for it.
        let literal = "<c:tx><c:v>Total by quarter</c:v></c:tx>";
        let xml =
            titled_chart(1, false, "", "").replacen("<c:cat>", &format!("{literal}<c:cat>"), 1);
        let read = |xml: &str| read_chart_data(xml.as_bytes()).unwrap().1.series;
        assert_eq!(read(&xml)[0].0, "Total by quarter");
        assert_eq!(read(&xml), read(&without_prefix(&xml)));
        // The title and the legend name the series by it too.
        let listed = xml.replace("</c:chart>", "<c:legend/></c:chart>");
        for xml in [listed.clone(), without_prefix(&listed)] {
            assert_eq!(title_text(&xml).as_deref(), Some("Total by quarter"));
            assert!(label_texts(&space(&xml)).contains("Total by quarter"));
            assert!(!label_texts(&space(&xml)).contains("Series 1"));
        }
    }

    #[test]
    fn each_run_of_a_title_is_set_as_the_file_sets_it() {
        // Excel writes every title in `tx1` at 65 % (595959).
        let grey = "<a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"65000\"/><a:lumOff val=\"35000\"/></a:schemeClr></a:solidFill>";
        let title = format!(
            "<c:title><c:tx><c:rich><a:bodyPr/>\
             <a:p><a:r><a:rPr sz=\"2800\" b=\"1\"/><a:t>Big </a:t></a:r><a:r><a:rPr sz=\"1000\" b=\"0\">{grey}</a:rPr><a:t>small</a:t></a:r></a:p>\
             <a:p><a:r><a:rPr sz=\"1000\" i=\"1\" b=\"0\"/><a:t>Second</a:t></a:r></a:p>\
             </c:rich></c:tx></c:title>"
        );
        let xml = titled_chart(2, true, &title, "");
        let runs = title_runs(&xml);
        let drawn: Vec<_> = runs
            .iter()
            .map(|run| (run.text.trim(), run.font_size, run.bold, run.italic))
            .collect();
        assert_eq!(
            drawn,
            [
                ("Big", 28.0, true, false),
                ("small", 10.0, false, false),
                ("Second", 10.0, false, true)
            ]
        );
        // The first two share a baseline and follow each other; the second
        // paragraph is the next line, of its own size.
        assert_eq!(runs[0].origin.y, runs[1].origin.y);
        let advance: f64 = runs[0].advances.iter().sum();
        assert!((runs[1].origin.x - runs[0].origin.x - advance).abs() < 1e-9);
        assert!((runs[2].origin.y - runs[0].origin.y - 1.22 * 10.0).abs() < 1e-9);
        let grey = 0x59 as f64 / 255.0;
        assert!((runs[1].color.r - grey).abs() < 0.01 && runs[0].color == Color::BLACK);
        // The plot gives room to a line of each size.
        let room = 2.34 * 28.0 + 1.22 * 10.0;
        assert!((plot_top(&xml) - room).abs() < 1e-9);
    }

    #[test]
    fn a_title_sits_where_its_manual_layout_puts_it_and_what_is_not_drawn_is_said() {
        let sales = |layout: &str, body: &str| {
            format!(
                "<c:title><c:tx><c:rich>{body}<a:p><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx>{layout}</c:title>"
            )
        };
        let manual = |modes: &str| {
            format!(
                "<c:layout><c:manualLayout>{modes}<c:x val=\"0.05\"/><c:y val=\"0.6\"/></c:manualLayout></c:layout>"
            )
        };
        let edge = manual("<c:xMode val=\"edge\"/><c:yMode val=\"edge\"/>");
        let xml = titled_chart(2, true, &sales(&edge, "<a:bodyPr/>"), "");
        let runs = title_runs(&xml);
        // The left and the top of the box, as parts of the 400 by 300 chart,
        // the text inside it, and the plot where it was without a title.
        assert!((runs[0].origin.x - (20.0 + 7.2)).abs() < 1e-9);
        assert!((runs[0].origin.y - (180.0 + 3.6 + 0.95 * 18.0)).abs() < 1e-9);
        assert_eq!(plot_top(&xml), plot_top(&titled_chart(2, true, "", "")));
        assert!(notes(&xml).is_empty());
        // A layout that moves the title from its place, and a turned title,
        // are drawn at the top, horizontal, and said.
        let moved = titled_chart(2, true, &sales(&manual(""), "<a:bodyPr/>"), "");
        let turned = titled_chart(2, true, &sales("", "<a:bodyPr rot=\"-5400000\"/>"), "");
        for (xml, said) in [(&moved, "moved"), (&turned, "turned")] {
            let runs = title_runs(xml);
            assert!(
                (runs[0].origin.x + runs[0].advances.iter().sum::<f64>() / 2.0 - 200.0).abs()
                    < 1e-6
            );
            assert!(notes(xml).iter().any(|note| note.contains(said)), "{said}");
        }
    }

    #[test]
    fn a_small_chart_keeps_its_title_while_a_line_of_it_fits() {
        // 80 points: the plot gives way down to its least height.
        let xml = titled_chart(2, true, &rich_title("", "Sales"), "");
        let (group, notes) = render_in(&xml, 400.0, 80.0).unwrap();
        assert_eq!(title_runs_of(&group).len(), 1);
        let (top, bottom) = plot_span(&group);
        assert!((bottom - top - TITLE_MIN_PLOT_HEIGHT).abs() < 1e-9);
        assert!(notes.is_empty());
        // A title of which not one line fits is not drawn, and the chart says so.
        let huge = titled_chart(2, true, &rich_title(" sz=\"6000\"", "Sales"), "");
        let (group, notes) = render_in(&huge, 400.0, 100.0).unwrap();
        assert!(title_runs_of(&group).is_empty());
        assert!(
            notes.iter().any(|note| note.contains("too small")),
            "{notes:?}"
        );
    }

    #[test]
    fn a_title_linked_to_cells_without_a_cache_takes_their_text() {
        let linked = "<c:title><c:tx><c:strRef><c:f>S!$A$1</c:f></c:strRef></c:tx></c:title>";
        let xml = titled_chart(2, true, linked, "");
        let mut chart = space(&xml);
        assert_eq!(chart.uncached_formulas(), ["S!$A$1"]);
        // No cell to read: no title, and the chart says which cells.
        let (before, said) = render_in(&xml, 400.0, 300.0).unwrap();
        assert!(title_runs_of(&before).is_empty());
        assert!(said.iter().any(|note| note.contains("S!$A$1")), "{said:?}");
        chart.fill_uncached_references(|formula| {
            (formula == "S!$A$1").then(|| vec![ReferencedCell::Text("Linked cell".to_owned())])
        });
        assert_eq!(
            title_runs_of(&render_for_test(&chart).unwrap())[0].text,
            "Linked cell"
        );
        assert!(
            render_chart_noted(
                &chart,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 400.0,
                    height: 300.0
                },
                &CT_OfficeStyleSheet::office_default(),
                &ColorMap::default(),
                &mut FontManager::new_deterministic().unwrap(),
            )
            .unwrap()
            .1
            .is_empty()
        );
        // The part keeps the file's title.
        assert_eq!(chart.uncached_formulas(), Vec::<String>::new());
        assert_eq!(chart.to_xml().unwrap(), space(&xml).to_xml().unwrap());
    }

    #[test]
    fn the_lines_of_a_title_are_centred_in_its_box_and_a_blank_one_is_a_line() {
        let paragraphs = |body: &str| {
            titled_chart(
                2,
                true,
                &format!("<c:title><c:tx><c:rich><a:bodyPr/>{body}</c:rich></c:tx></c:title>"),
                "",
            )
        };
        let line = |text: &str| format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>");
        // Two lines of unequal width share their centre, the chart's.
        let xml = paragraphs(&format!(
            "{}{}",
            line("Short"),
            line("A much longer second line")
        ));
        let runs = title_runs(&xml);
        assert_eq!(runs.len(), 2);
        let centres: Vec<f64> = runs
            .iter()
            .map(|run| run.origin.x + run.advances.iter().sum::<f64>() / 2.0)
            .collect();
        assert!(
            centres.iter().all(|centre| (centre - 200.0).abs() < 1e-6),
            "{centres:?}"
        );
        // An empty paragraph, and a second break, are a line of their own.
        let blank = paragraphs(&format!("{}<a:p/>{}", line("First"), line("Third")));
        let broken = paragraphs(
            "<a:p><a:r><a:t>First</a:t></a:r><a:br/><a:br/><a:r><a:t>Third</a:t></a:r></a:p>",
        );
        for xml in [blank, broken] {
            let runs = title_runs(&xml);
            assert_eq!(runs.len(), 2, "{xml}");
            assert!((runs[1].origin.y - runs[0].origin.y - 2.0 * 1.22 * 18.0).abs() < 1e-9);
            assert!((plot_top(&xml) - (2.34 * 18.0 + 2.0 * 1.22 * 18.0)).abs() < 1e-9);
        }
    }

    #[test]
    fn a_word_split_over_two_runs_is_not_broken_between_them() {
        let words = "a ".repeat(8);
        let tail = "X".repeat(30);
        let title = format!(
            "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{words}Rev</a:t></a:r><a:r><a:t>enue{tail} by</a:t></a:r></a:p></c:rich></c:tx></c:title>"
        );
        let runs = title_runs(&titled_chart(2, true, &title, ""));
        let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert_eq!(texts[1], format!("Revenue{tail} by"));
    }

    #[test]
    fn a_title_takes_its_colour_through_the_theme_of_the_document() {
        let accent = "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr><a:solidFill><a:schemeClr val=\"accent2\"/></a:solidFill></a:rPr><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx></c:title>";
        let xml = titled_chart(2, true, accent, "");
        let mut theme = CT_OfficeStyleSheet::office_default();
        theme.theme_elements.color_scheme.accent2 = ColorChoice::srgb(RgbColor::new(0, 170, 17));
        let (group, _) = render_with(&xml, 400.0, 300.0, &theme).unwrap();
        let colour = title_runs_of(&group)[0].color;
        assert_eq!(
            (colour.r, colour.g, colour.b),
            (0.0, 170.0 / 255.0, 17.0 / 255.0)
        );
        let (group, _) = render_in(&xml, 400.0, 300.0).unwrap();
        assert_ne!(title_runs_of(&group)[0].color, colour);
    }
}
