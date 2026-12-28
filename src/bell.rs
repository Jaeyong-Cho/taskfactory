//! The title bar bell, which lists the Unseen Changes.

use std::rc::Rc;

use crate::{Taskfactory, detail, theme};
use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    popover::{Popover, PopoverState},
    v_flex,
};
use gpui_kit::*;
use taskfactory::change::{Change, UnseenTask};
use taskfactory::language::tr;

/// The bell, with a red dot while a Change is Unseen. Its list is `open` or closed.
pub fn button(unseen: &Rc<Vec<UnseenTask>>, open: bool, cx: &Context<Taskfactory>) -> Div {
    let button = Button::new("bell")
        .ghost()
        .small()
        .icon(IconName::Bell)
        .tooltip(tr("Unseen changes", "확인하지 않은 변화"));
    let dot = (!unseen.is_empty()).then(|| theme::red_dot(cx).absolute().top_0().right_0());
    let (this, unseen) = (cx.weak_entity(), unseen.clone());
    let popover = Popover::new("changes")
        .anchor(Anchor::TopRight)
        .open(open)
        .on_open_change(cx.listener(|this, open, _, cx| {
            this.bell_open = *open;
            cx.notify();
        }))
        .trigger(button)
        .content(move |_, _, cx| list(&unseen, this.clone(), cx));
    div().relative().occlude().child(popover).children(dot)
}

fn list(
    unseen: &[UnseenTask],
    this: WeakEntity<Taskfactory>,
    cx: &mut Context<PopoverState>,
) -> Div {
    let popover = cx.entity();
    let muted = cx.theme().muted_foreground;
    let target = this.clone();
    let all = Button::new("see-all")
        .ghost()
        .small()
        .label(tr("Mark all as seen", "모두 확인"))
        .disabled(unseen.is_empty())
        .on_click(move |_, _, cx| {
            // Fails only once the window is gone.
            let _ = target.update(cx, Taskfactory::see_all);
        });
    let now = Local::now();
    let rows = unseen.iter().map(|task| {
        let ago = task.at.map(|at| {
            let span = detail::duration((now - at).max(chrono::Duration::zero()));
            tr(format!("{span} ago"), format!("{span} 전"))
        });
        let what: Vec<String> = task
            .changes
            .iter()
            .copied()
            .map(Change::label)
            .chain(ago)
            .collect();
        let (this, popover, uuid) = (this.clone(), popover.clone(), task.uuid.clone());
        h_flex()
            .id(SharedString::from(format!("change-{uuid}")))
            .flex_shrink_0()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(|row| row.bg(cx.theme().muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(task.title.clone()),
            )
            .child(div().text_color(muted).child(what.join(", ")))
            .on_click(move |_, window, cx| {
                popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                // Fails only once the window is gone.
                let _ = this.update(cx, |this, cx| this.open_change(&uuid, window, cx));
            })
    });
    let list = v_flex()
        .id("change-list")
        .max_h(px(400.))
        .overflow_y_scroll()
        .children(rows);
    v_flex()
        .w(px(520.))
        .gap_2()
        .text_sm()
        .child(h_flex().justify_end().child(all))
        .child(if unseen.is_empty() {
            div()
                .p_2()
                .text_color(muted)
                .child(tr("No unseen changes.", "확인하지 않은 변화가 없습니다."))
                .into_any_element()
        } else {
            list.into_any_element()
        })
}
