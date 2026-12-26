//! The statistics view: bar charts of the Tasks created, completed and the time they took.

use chrono::Duration;
use gpui_kit::component::{
    ActiveTheme as _, StyledExt as _,
    chart::BarChart,
    h_flex,
    plot::scale::{Scale as _, ScaleBand},
    v_flex,
};
use gpui_kit::*;
use taskfactory::stats::{Bucket, Period, format_duration};

use crate::theme;

fn chart(
    title: &str,
    period: Period,
    weeks: &[Bucket],
    value: impl Fn(&Bucket) -> f64 + 'static,
    cx: &App,
) -> impl IntoElement {
    v_flex()
        .gap_1()
        .child(div().font_semibold().child(title.to_owned()))
        .child(
            div().h(px(200.)).child(
                BarChart::new(weeks.to_vec())
                    // The three charts share this construction site, so they would share one hover state.
                    .id(title.to_owned())
                    .band(move |w| period.label(w.start))
                    .value(value)
                    .fill({
                        let color = cx.theme().chart_1;
                        move |_, _, _, _| color
                    })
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
    let columns = weeks.iter().map(|w| {
        let total = (w.total_completed + w.in_progress + w.waiting) as f32;
        let bar = v_flex().w_full().h(relative(total / max)).children(
            // The first layer sits at the base.
            layers.iter().rev().filter_map(|(_, color, count)| {
                let count = count(w) as f32;
                (count > 0.).then(|| div().w_full().h(relative(count / total)).bg(rgb(*color)))
            }),
        );
        v_flex()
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
                    .child(period.label(w.start)),
            )
    });
    v_flex()
        .gap_1()
        .child(div().font_semibold().child(title.to_owned()))
        .child(legend)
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
pub fn panel(
    period: Period,
    weeks: &[Bucket],
    picker: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    let created: usize = weeks.iter().map(|w| w.created).sum();
    let completed: usize = weeks.iter().map(|w| w.completed).sum();
    let averages: Vec<Duration> = weeks.iter().filter_map(|w| w.average).collect();
    let overall = (!averages.is_empty())
        .then(|| averages.iter().fold(Duration::zero(), |a, d| a + *d) / averages.len() as i32);
    let name = period.name();
    v_flex()
        .id("graphs")
        .size_full()
        .overflow_y_scroll()
        .p_3()
        .gap_4()
        .child(picker)
        .child(h_flex().gap_4().text_sm().child(format!(
            "최근 {}{} · 생성 {created} · 완료 {completed} · {name} 평균 완료 시간의 평균 {}",
            period.count(),
            period.unit(),
            overall.map_or("없음".into(), format_duration)
        )))
        .child(stacked(
            &format!("{name} Burndown: 생성 / 진행 중 / 완료한 Task"),
            period,
            weeks,
            cx,
        ))
        .child(chart(
            &format!("{name} 생성한 Task"),
            period,
            weeks,
            |w| w.created as f64,
            cx,
        ))
        .child(chart(
            &format!("{name} 완료한 Task"),
            period,
            weeks,
            |w| w.completed as f64,
            cx,
        ))
        .child(chart(
            &format!("{name} 평균 완료 시간 (시간)"),
            period,
            weeks,
            |w| hours(w.average),
            cx,
        ))
}
