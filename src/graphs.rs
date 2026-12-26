//! The statistics view: bar charts of how the Tasks stand and the time the completed ones took.

use chrono::Duration;
use gpui_kit::component::{
    ActiveTheme as _, StyledExt as _,
    chart::BarChart,
    h_flex,
    plot::scale::{Scale as _, ScaleBand},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use taskfactory::stats::{Bucket, Period};

use crate::theme;

/// The most that fit under a chart in half the default window without overlapping.
const MAX_LABELS: usize = 8;

/// Every how many bars one is labeled, counted back from the last.
fn label_stride(bars: usize) -> usize {
    bars.div_ceil(MAX_LABELS)
}

fn chart(
    title: &str,
    period: Period,
    weeks: &[Bucket],
    value: impl Fn(&Bucket) -> f64 + 'static,
    cx: &App,
) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(div().font_semibold().child(title.to_owned()))
        .child(
            div().h(px(200.)).child(
                BarChart::new(weeks.to_vec())
                    .id(title.to_owned())
                    .band(move |w| period.label(w.start))
                    .value(value)
                    .fill({
                        let color = cx.theme().chart_1;
                        move |_, _, _, _| color
                    })
                    .tick_margin(label_stride(weeks.len()))
                    .value_axis(true),
            ),
        )
}

/// Bars of the Tasks created by the end of each span, stacked as completed, in progress and waiting
/// in the colors of the task list's state circle.
fn stacked(title: &str, period: Period, weeks: &[Bucket], cx: &App) -> impl IntoElement {
    let max = weeks
        .iter()
        .map(|w| w.total_completed + w.in_progress + w.waiting)
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    let layers = [
        (
            "완료",
            theme::COMPLETED,
            (|w: &Bucket| w.total_completed) as fn(&Bucket) -> usize,
        ),
        ("진행 중", theme::ACTIVE, |w| w.in_progress),
        ("생성", theme::IDLE, |w| w.waiting),
    ];
    let legend = h_flex()
        .gap_3()
        .text_sm()
        .children(layers.iter().map(|(name, color, _)| {
            h_flex()
                .gap_1()
                .items_center()
                .child(div().size_3().bg(rgb(*color)))
                .child(*name)
        }));
    // BarChart's defaults, as shares of the width, so that the bars line up with those of the other charts.
    let scale = ScaleBand::new(weeks.iter().map(|w| w.start), [0., 1.])
        .padding_inner(0.4)
        .padding_outer(0.2);
    let band = cx.theme().foreground.opacity(0.08);
    let columns = weeks.iter().enumerate().map(|(i, w)| {
        let total = (w.total_completed + w.in_progress + w.waiting) as f32;
        let bar = v_flex().w_full().h(relative(total / max)).children(
            // The first layer sits at the base.
            layers.iter().rev().filter_map(|(_, color, count)| {
                let count = count(w) as f32;
                (count > 0.).then(|| div().w_full().h(relative(count / total)).bg(rgb(*color)))
            }),
        );
        let label = period.label(w.start);
        let counts = layers
            .each_ref()
            .map(|(name, color, count)| (*name, *color, count(w)));
        v_flex()
            .id(("burndown-column", i))
            .hover(move |this| this.bg(band))
            .tooltip(move |window, cx| {
                let label = label.clone();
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
                        .children(counts.map(|(name, color, count)| row(name, Some(color), count)))
                        .child(row("전체", None, total as usize))
                })
                .build(window, cx)
            })
            .tooltip_show_delay(std::time::Duration::ZERO)
            .absolute()
            .left(relative(scale.tick(&w.start).unwrap_or(0.)))
            .w(relative(scale.band_width()))
            .max_w(px(30.))
            .h_full()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .child(bar),
            )
            .child(
                div()
                    .text_xs()
                    .whitespace_nowrap()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        if (weeks.len() - 1 - i).is_multiple_of(label_stride(weeks.len())) {
                            period.label(w.start)
                        } else {
                            // Keeps the line's height, so that the bars share a base.
                            " ".into()
                        },
                    ),
            )
    });
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(
            h_flex()
                .gap_4()
                .child(div().font_semibold().child(title.to_owned()))
                .child(legend),
        )
        .child(
            div()
                .relative()
                .h(px(200.))
                // The gutter of BarChart's value axis.
                .ml(px(32.))
                .children(columns),
        )
}

fn hours(duration: Option<Duration>) -> f64 {
    duration.map_or(0., |d| d.num_minutes() as f64 / 60.)
}

/// `picker` chooses the `Period`.
pub fn panel(period: Period, weeks: &[Bucket], picker: impl IntoElement, cx: &App) -> Div {
    v_flex().flex_shrink_0().p_3().gap_4().child(picker).child(
        h_flex()
            .items_start()
            .gap_4()
            .child(stacked("Burndown", period, weeks, cx))
            .child(chart(
                "평균 완료 시간 (시간)",
                period,
                weeks,
                |w| hours(w.average),
                cx,
            )),
    )
}
