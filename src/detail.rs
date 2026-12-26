//! The panel that shows everything about the selected Task.

use chrono::{DateTime, Local};
use gpui_kit::component::{
    ActiveTheme as _, clipboard::Clipboard, h_flex, scroll::ScrollableElement as _, v_flex,
};
use gpui_kit::*;
use taskfactory::refresh::Task;

pub fn panel(task: Option<&Task>, cx: &App) -> impl IntoElement {
    let content = v_flex().size_full().gap_3().px_3();
    // Each Task scrolls from its own top.
    let id = SharedString::from(task.map_or("detail", |task| &task.uuid).to_owned());
    let content = match task {
        None => content.child("행을 선택하세요."),
        Some(task) => content
            .child(div().text_lg().child(task.description.clone()))
            .child(
                h_flex().gap_1().child(format!("UUID {}", task.uuid)).child(
                    Clipboard::new(SharedString::from(format!("copy-{}", task.uuid)))
                        .value(task.uuid.clone())
                        .tooltip("UUID 복사"),
                ),
            )
            .child(dates(task))
            .children((!task.dependencies.is_empty()).then(|| {
                v_flex()
                    .gap_1()
                    .child("의존하는 Task")
                    .children(task.dependencies.iter().map(|dependency| {
                        div().child(format!(
                            "[{}] {}",
                            dependency.status, dependency.description
                        ))
                    }))
            }))
            .children(task.annotations.iter().map(|annotation| {
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(annotation.description.clone())
            })),
    };
    div()
        .w(px(420.))
        .flex_shrink_0()
        .h_full()
        .border_l_1()
        .border_color(cx.theme().border)
        .child(content.overflow_y_scrollbar().id(id))
}

/// The dates the Task has, one per line.
fn dates(task: &Task) -> impl IntoElement {
    let dates: [(&str, Option<DateTime<Local>>); 7] = [
        ("생성", task.entry),
        ("수정", task.modified),
        ("시작", task.start),
        ("대기", task.wait),
        ("예정", task.scheduled),
        ("마감", task.due),
        ("만료", task.until),
    ];
    v_flex().children(dates.into_iter().filter_map(|(name, date)| {
        let date = date?.format("%Y-%m-%d %H:%M");
        Some(div().child(format!("{name} {date}")))
    }))
}
