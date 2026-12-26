//! The statistics view: weekly bar charts of the Tasks created, completed and the time they took.

use chrono::Duration;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, chart::BarChart, h_flex, v_flex};
use gpui_kit::*;
use taskfactory::stats::Week;

/// How many weeks the charts reach back.
pub const WEEKS: usize = 12;

fn chart(
    title: &str,
    weeks: &[Week],
    value: impl Fn(&Week) -> f64 + 'static,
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
                    .band(|w| w.start.format("%m/%d").to_string())
                    .value(value)
                    .fill({
                        let color = cx.theme().chart_1;
                        move |_, _, _, _| color
                    })
                    .value_axis(true),
            ),
        )
}

fn days(duration: Option<Duration>) -> f64 {
    duration.map_or(0., |d| d.num_minutes() as f64 / (24. * 60.))
}

pub fn panel(weeks: &[Week], cx: &App) -> impl IntoElement {
    let created: usize = weeks.iter().map(|w| w.created).sum();
    let completed: usize = weeks.iter().map(|w| w.completed).sum();
    let averages: Vec<f64> = weeks
        .iter()
        .filter_map(|w| w.average)
        .map(|d| days(Some(d)))
        .collect();
    let overall =
        (!averages.is_empty()).then(|| averages.iter().sum::<f64>() / averages.len() as f64);
    v_flex()
        .id("graphs")
        .size_full()
        .overflow_y_scroll()
        .p_3()
        .gap_4()
        .child(h_flex().gap_4().text_sm().child(format!(
            "최근 {WEEKS}주 · 생성 {created} · 완료 {completed} · 주별 평균 완료 시간의 평균 {}",
            overall.map_or("없음".into(), |d| format!("{d:.1}일"))
        )))
        .child(chart("주별 생성한 Task", weeks, |w| w.created as f64, cx))
        .child(chart("주별 완료한 Task", weeks, |w| w.completed as f64, cx))
        .child(chart(
            "주별 평균 완료 시간 (일)",
            weeks,
            |w| days(w.average),
            cx,
        ))
}
