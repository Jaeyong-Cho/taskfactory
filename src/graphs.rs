//! The statistics view: bar charts of how the Tasks stand and the time the completed ones took.

use chrono::{Duration, NaiveDateTime};
use gpui_kit::component::{
    ActiveTheme as _, StyledExt as _,
    chart::BarChart,
    h_flex,
    plot::{
        AxisText, Grid, PlotAxis, PlotLabel,
        label::{TEXT_GAP, TEXT_SIZE, Text},
        scale::{Scale as _, ScaleBand},
    },
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use taskfactory::language::tr;
use taskfactory::stats::{Bucket, Period, format_duration, tick_step};

use crate::theme;

/// The most bars labeled under a chart, however wide.
const MAX_LABELS: usize = 8;

/// The room a label takes, such as `12/27`, with a gap to the next.
const LABEL_WIDTH: f32 = 32.;

/// The room left of a plot for the longest value label, such as `1일 16시간` in Korean.
const VALUE_LABEL_WIDTH: f32 = 56.;

/// Fits the view picker. In less room, the charts stack.
const MIN_CHART_WIDTH: f32 = 140.;

/// What the bars of the Task counts show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// The Tasks created by the end of each span, stacked by how they stood then.
    Total,
    /// The Tasks created and those completed in each span, side by side.
    PerSpan,
}

/// The name in English and in Korean, the color and the count of one kind of Task in a bar.
type Series = ((&'static str, &'static str), u32, fn(&Bucket) -> usize);

impl View {
    pub const ALL: [View; 2] = [View::Total, View::PerSpan];

    /// The view's name, as the user picks it.
    pub fn name(self) -> &'static str {
        match self {
            View::Total => tr("Cumulative", "누적 현황"),
            View::PerSpan => tr("Per period", "구간별"),
        }
    }

    /// In the colors of the task list's state circle, except the created Tasks, which are no state.
    fn series(self) -> &'static [Series] {
        match self {
            // The first sits at the base.
            View::Total => &[
                (("Completed", "완료"), theme::COMPLETED, |w| {
                    w.total_completed
                }),
                (("Active", "진행 중"), theme::ACTIVE, |w| w.in_progress),
                (("Not started", "대기"), theme::IDLE, |w| w.waiting),
            ],
            View::PerSpan => &[
                (("Created", "생성"), theme::CREATED, |w| w.created),
                (("Completed", "완료"), theme::COMPLETED, |w| w.completed),
            ],
        }
    }

    /// What the tallest bar of the span counts.
    fn height(self, week: &Bucket) -> usize {
        let counts = self.series().iter().map(|(_, _, count)| count(week));
        match self {
            View::Total => counts.sum(),
            View::PerSpan => counts.max().unwrap_or(0),
        }
    }
}

const CHART_HEIGHT: f32 = 200.;

// Where BarChart lays out its plot, in pixels, so that both charts line up.
const PLOT_LEFT: f32 = 32.;
const PLOT_TOP: f32 = 10.;
const PLOT_BOTTOM: f32 = CHART_HEIGHT - TEXT_SIZE - TEXT_GAP * 4.;
const MAX_BAR_WIDTH: f32 = 30.;

/// The steps between the ticks of a value axis.
const TICK_STEPS: usize = 4;

/// Every how many bars one is labeled under a chart of `width`, so that the labels do not overlap.
/// Divides `bars`, so that the last one is labeled.
fn label_stride(bars: usize, width: Pixels) -> usize {
    let fitting = ((width.as_f32() - VALUE_LABEL_WIDTH) / LABEL_WIDTH) as usize;
    let most = fitting.clamp(1, MAX_LABELS);
    (1..bars)
        .find(|stride| bars.is_multiple_of(*stride) && bars / stride <= most)
        .unwrap_or(bars)
}

fn chart(
    title: &str,
    period: Period,
    weeks: &[Bucket],
    value: impl Fn(&Bucket) -> f64 + 'static,
) -> impl IntoElement {
    let (id, weeks) = (title.to_owned(), weeks.to_vec());
    v_flex()
        .flex_1()
        .min_w(px(MIN_CHART_WIDTH))
        .gap_1()
        .child(div().font_semibold().child(title.to_owned()))
        .child(
            div()
                .h(px(CHART_HEIGHT))
                .child(container_query(move |size, _, _| {
                    let stride = label_stride(weeks.len(), size.width);
                    BarChart::new(weeks)
                        .id(id)
                        .band(move |w| period.label(w.start))
                        .value(value)
                        .fill(|_, _, _, _| rgb(theme::COMPLETED))
                        .tick_margin(stride)
                        .value_axis(true)
                        .value_tick_format(format_hours)
                        .tooltip_value(|_, hours| format_hours(hours).into())
                })),
        )
}

/// The bands of `weeks` across `width`, with BarChart's default paddings.
fn bands(weeks: &[Bucket], width: f32) -> ScaleBand<NaiveDateTime> {
    ScaleBand::new(weeks.iter().map(|w| w.start), [0., width])
        .padding_inner(0.4)
        .padding_outer(0.2)
}

/// The axes and grid lines BarChart draws, for bars it cannot draw itself.
fn axes(period: Period, weeks: &[Bucket], step: usize) -> impl IntoElement {
    let weeks = weeks.to_vec();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let color = cx.theme().muted_foreground;
            let plot = Bounds {
                origin: bounds.origin + point(px(PLOT_LEFT), px(0.)),
                size: size(bounds.size.width - px(PLOT_LEFT), bounds.size.height),
            };
            let tick = |i: usize| {
                px(PLOT_BOTTOM - (PLOT_BOTTOM - PLOT_TOP) * i as f32 / TICK_STEPS as f32)
            };
            PlotAxis::new()
                .stroke(cx.theme().border)
                .x(px(PLOT_BOTTOM))
                .paint(&plot, window, cx);
            Grid::new()
                .stroke(cx.theme().chart_grid)
                .dash_array(&[px(4.), px(2.)])
                .y((1..=TICK_STEPS).map(tick))
                .paint(&plot, window);
            PlotAxis::new()
                .y(px(PLOT_LEFT - TEXT_GAP * 2.))
                .y_label((0..=TICK_STEPS).map(|i| {
                    AxisText::new((i * step).to_string(), tick(i), color).align(TextAlign::Right)
                }))
                .paint(&bounds, window, cx);
            let scale = bands(&weeks, plot.size.width.as_f32()).max_band_width(MAX_BAR_WIDTH);
            let labels = weeks
                .iter()
                .rev()
                .step_by(label_stride(weeks.len(), bounds.size.width))
                .filter_map(|w| {
                    let center = scale.tick(&w.start)? + scale.band_width() / 2.;
                    let at = point(px(center), px(PLOT_BOTTOM + TEXT_GAP));
                    Some(Text::new(period.label(w.start), at, color).align(TextAlign::Center))
                })
                .collect();
            PlotLabel::new(labels).paint(&plot, window, cx);
        },
    )
    .absolute()
    .size_full()
}

/// Bars of the Task counts that `view` shows. `picker` chooses it.
fn counts(
    view: View,
    picker: impl IntoElement,
    period: Period,
    weeks: &[Bucket],
    cx: &App,
) -> impl IntoElement {
    let series = view.series();
    let max = weeks.iter().map(|w| view.height(w)).max().unwrap_or(0);
    let step = tick_step(max, TICK_STEPS);
    let top = (step * TICK_STEPS) as f32;
    let legend = h_flex()
        .flex_wrap()
        .gap_x_3()
        .text_sm()
        .children(series.iter().map(|(name, color, _)| {
            h_flex()
                .gap_1()
                .items_center()
                .child(div().size_3().bg(rgb(*color)))
                .child(tr(name.0, name.1))
        }));
    // As shares of the width.
    let scale = bands(weeks, 1.);
    let band = cx.theme().foreground.opacity(0.08);
    let columns = weeks.iter().enumerate().map(|(i, w)| {
        let bars = series
            .iter()
            .map(|(_, color, count)| div().h(relative(count(w) as f32 / top)).bg(rgb(*color)));
        let bars = match view {
            View::Total => v_flex()
                .justify_end()
                .children(bars.rev().map(|bar| bar.w_full())),
            View::PerSpan => h_flex().items_end().children(bars.map(|bar| bar.flex_1())),
        };
        let label = period.label(w.start);
        let counts: Vec<_> = series
            .iter()
            .map(|(name, color, count)| (tr(name.0, name.1), *color, count(w)))
            .collect();
        let total = (view == View::Total).then(|| view.height(w));
        v_flex()
            .id(("count-column", i))
            .hover(move |this| this.bg(band))
            .tooltip(move |window, cx| {
                let label = label.clone();
                let counts = counts.clone();
                Tooltip::element(move |_, cx| {
                    let row = |name: &'static str, color: Option<u32>, count: usize| {
                        h_flex()
                            .justify_between()
                            .gap_3()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    // Empty without a color, so that the names stay aligned.
                                    .child(
                                        div()
                                            .size_2()
                                            .rounded(cx.theme().radius.half())
                                            .when_some(color, |this, color| this.bg(rgb(color))),
                                    )
                                    .child(
                                        div().text_color(cx.theme().muted_foreground).child(name),
                                    ),
                            )
                            .child(count.to_string())
                    };
                    v_flex()
                        .min_w(px(150.))
                        // With Tooltip's own padding, that of the chart tooltips.
                        .py_1p5()
                        .gap_1()
                        .text_xs()
                        .child(div().font_semibold().child(label.clone()))
                        .children(
                            counts
                                .iter()
                                .map(|(name, color, count)| row(name, Some(*color), *count)),
                        )
                        .children(total.map(|total| row(tr("All", "전체"), None, total)))
                })
                .build(window, cx)
            })
            .tooltip_show_delay(std::time::Duration::ZERO)
            .absolute()
            .left(relative(scale.tick(&w.start).unwrap_or(0.)))
            .w(relative(scale.band_width()))
            .max_w(px(MAX_BAR_WIDTH))
            .h_full()
            .child(bars.size_full())
    });
    v_flex()
        .flex_1()
        .min_w(px(MIN_CHART_WIDTH))
        .gap_1()
        .child(
            h_flex()
                .flex_wrap()
                .gap_x_4()
                .gap_y_1()
                .child(picker)
                .child(legend),
        )
        .child(
            div()
                .relative()
                .h(px(CHART_HEIGHT))
                .child(axes(period, weeks, step))
                .child(
                    div()
                        .absolute()
                        .left(px(PLOT_LEFT))
                        .right_0()
                        .top(px(PLOT_TOP))
                        .h(px(PLOT_BOTTOM - PLOT_TOP))
                        .children(columns),
                ),
        )
}

fn hours(duration: Option<Duration>) -> f64 {
    duration.map_or(0., |d| d.num_minutes() as f64 / 60.)
}

fn format_hours(hours: f64) -> String {
    format_duration(Duration::minutes((hours * 60.).round() as i64))
}

/// `period_picker` chooses the `Period` and `view_picker` the `View`.
pub fn panel(
    period: Period,
    period_picker: impl IntoElement,
    view: View,
    view_picker: impl IntoElement,
    weeks: &[Bucket],
    cx: &App,
) -> Div {
    v_flex()
        .flex_shrink_0()
        .p_3()
        .gap_4()
        .child(period_picker)
        .child(
            h_flex()
                .flex_wrap()
                // The view picker is taller than the title beside it.
                .items_end()
                .gap_4()
                .child(counts(view, view_picker, period, weeks, cx))
                .child(chart(
                    tr("Average completion time", "평균 완료 시간"),
                    period,
                    weeks,
                    |w| hours(w.average),
                )),
        )
}
