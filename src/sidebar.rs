//! The panel that lists the machines to attach to and the activities, projects and tags to narrow
//! the table to, drawn like Zed's file tree.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, TitleBar, h_flex,
    resizable::{HandleEdge, resize_handle},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::filter::Activity;
use taskfactory::language::tr;
use taskfactory::refresh::THIS_COMPUTER;

use crate::{Taskfactory, theme};

/// Width of one level of indent, which is also where its guide line runs.
const INDENT: f32 = 16.;

/// A folder holds its children; clicking its chevron folds them.
struct Fold {
    key: String,
    open: bool,
}

const MIN_WIDTH: f32 = 120.;
const MAX_WIDTH: f32 = 400.;
pub const DEFAULT_WIDTH: f32 = 240.;

/// The drag of a panel's edge. It draws nothing: the edge itself follows the pointer.
#[derive(Clone)]
pub enum ResizeDrag {
    Side,
    Detail,
}

impl Render for ResizeDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The panel's width with its edge dragged to `x`, the panel starting at the window's left edge.
pub fn dragged_width(x: Pixels) -> Pixels {
    x.clamp(px(MIN_WIDTH), px(MAX_WIDTH))
}

/// `total` is the number of Tasks under `All`.
pub fn panel(
    total: usize,
    width: Pixels,
    loading: bool,
    this: &Taskfactory,
    cx: &Context<Taskfactory>,
) -> impl IntoElement {
    let filter = &this.filter;
    let mut rows = Vec::new();
    if this.can_switch() {
        let open = this.unfolded.contains("machines");
        rows.push(heading("machines", tr("Machines", "머신"), open, cx));
        for name in this.state.machines.iter().take_while(|_| open) {
            let selected = this.attached() == Some(name);
            let label = if name == THIS_COMPUTER {
                tr(THIS_COMPUTER, "이 컴퓨터")
            } else {
                name
            };
            let name = name.clone();
            rows.push(
                row(
                    format!("machine:{name}"),
                    1,
                    None,
                    IconName::Monitor,
                    label,
                    0,
                    selected,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.attach(name.clone(), window, cx);
                })),
            );
        }
    }
    rows.push(
        row(
            "all",
            0,
            None,
            IconName::Inbox,
            tr("All", "전체"),
            total,
            filter.project.is_none() && filter.tag.is_none() && filter.activity.is_none(),
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.filter.project = None;
            this.filter.tag = None;
            this.filter.activity = None;
            this.filter_changed(cx);
        })),
    );

    if !this.state.summaries.is_empty() {
        let open = this.unfolded.contains("activity");
        rows.push(heading("activity", tr("Activity", "활동"), open, cx));
        for (activity, count) in Activity::ALL
            .into_iter()
            .zip(this.activities)
            .take_while(|_| open)
        {
            let selected = filter.activity == Some(activity);
            let icon = match activity {
                Activity::WorkedOn(_) => IconName::CirclePlay,
                Activity::Completed(_) => IconName::CircleCheck,
            };
            rows.push(
                row(
                    format!("activity:{activity:?}"),
                    1,
                    None,
                    icon,
                    activity.name(),
                    count,
                    selected,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.filter.activity = (!selected).then_some(activity);
                    this.filter_changed(cx);
                })),
            );
        }
    }

    if !this.projects.is_empty() {
        let open = this.unfolded.contains("projects");
        // Folded, the heading stands for the projects it hides.
        let marked = !open
            && this
                .projects
                .iter()
                .any(|(name, _)| this.unseen.iter().any(|task| task.under(name)));
        let dot = marked.then(|| theme::red_dot(cx));
        rows.push(heading("projects", tr("Projects", "프로젝트"), open, cx).children(dot));
        let mut hidden: Option<&str> = None;
        for (ix, (name, count)) in this.projects.iter().enumerate() {
            // Lists run depth first, so what a folded project hides is the run that follows it.
            if hidden.is_some_and(|folded| {
                name.strip_prefix(folded)
                    .is_some_and(|r| r.starts_with('.'))
            }) {
                continue;
            }
            hidden = None;
            if !open {
                break;
            }
            let is_folder = this.projects.get(ix + 1).is_some_and(|(next, _)| {
                next.strip_prefix(name.as_str())
                    .is_some_and(|r| r.starts_with('.'))
            });
            let key = format!("project:{name}");
            let fold = is_folder.then(|| Fold {
                open: this.unfolded.contains(&key),
                key: key.clone(),
            });
            if fold.as_ref().is_some_and(|fold| !fold.open) {
                hidden = Some(name);
            }
            let selected = filter.project.as_ref() == Some(name);
            let label = name.rsplit('.').next().unwrap_or(name);
            let icon = match &fold {
                Some(fold) if fold.open => IconName::FolderOpen,
                Some(_) => IconName::Folder,
                None => IconName::Dot,
            };
            let depth = name.matches('.').count() + 1;
            let dot = this
                .unseen
                .iter()
                .any(|task| task.under(name))
                .then(|| theme::red_dot(cx));
            let name = name.clone();
            rows.push(
                row(key, depth, fold, icon, label, *count, selected, cx)
                    .children(dot)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter.project = (!selected).then(|| name.clone());
                        this.filter_changed(cx);
                    })),
            );
        }
    }

    if !this.tags.is_empty() {
        let open = this.unfolded.contains("tags");
        rows.push(heading("tags", tr("Tags", "태그"), open, cx));
        for (name, count) in this.tags.iter().take_while(|_| open) {
            let selected = filter.tag.as_ref() == Some(name);
            let label = name.clone();
            let name = name.clone();
            rows.push(
                row(
                    format!("tag:{name}"),
                    1,
                    None,
                    IconName::Tag,
                    &label,
                    *count,
                    selected,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.filter.tag = (!selected).then(|| name.clone());
                    this.filter_changed(cx);
                })),
            );
        }
    }

    let list = v_flex()
        .id("sidebar")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_1()
        .gap_px()
        .children(rows);
    let panel = v_flex()
        .w(width)
        .h_full()
        .bg(cx.theme().sidebar)
        .border_r_1()
        .border_color(cx.theme().sidebar_border)
        // Holds the traffic lights, and stays put when the list scrolls.
        .child(
            TitleBar::new()
                .window_controls(false)
                .child(theme::app_icon(loading, cx)),
        )
        .child(list);
    // The handle sits outside the scrolling list, so it stays put when the list scrolls.
    div().relative().flex_shrink_0().child(panel).child(
        resize_handle("sidebar-edge", Axis::Horizontal)
            .inside(HandleEdge::Trailing)
            .on_drag(ResizeDrag::Side, |drag, _, _, cx| cx.new(|_| drag.clone())),
    )
}

/// A top-level folder that holds a list, which folds when clicked.
fn heading(
    key: &'static str,
    label: &'static str,
    open: bool,
    cx: &Context<Taskfactory>,
) -> Stateful<Div> {
    let fold = Fold {
        key: key.to_owned(),
        open,
    };
    let icon = if open {
        IconName::FolderOpen
    } else {
        IconName::Folder
    };
    row(key, 0, Some(fold), icon, label, 0, false, cx)
        .on_click(cx.listener(move |this, _, _, cx| toggle(this, key, cx)))
}

fn toggle(this: &mut Taskfactory, key: &str, cx: &mut Context<Taskfactory>) {
    if !this.unfolded.remove(key) {
        this.unfolded.insert(key.to_owned());
    }
    cx.notify();
}

/// One line of the tree: guides for each level of `depth`, a chevron when it is a folder, an
/// icon, the label, and the number of its Tasks at the end (none when zero).
#[allow(clippy::too_many_arguments)]
fn row(
    id: impl Into<SharedString>,
    depth: usize,
    fold: Option<Fold>,
    icon: IconName,
    label: &str,
    count: usize,
    selected: bool,
    cx: &Context<Taskfactory>,
) -> Stateful<Div> {
    let theme = cx.theme();
    let guides = (0..depth).map(|level| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(6. + INDENT * level as f32 + 6.))
            .w_px()
            .bg(theme.sidebar_border)
    });
    let chevron = fold.map(|fold| {
        let key = fold.key;
        let name = if fold.open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        div()
            .id(SharedString::from(format!("fold:{key}")))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                toggle(this, &key, cx);
            }))
            .child(Icon::new(name).size_3().text_color(theme.muted_foreground))
    });
    h_flex()
        .id(id.into())
        .relative()
        .h_6()
        .pl(px(6. + INDENT * depth as f32))
        .pr_2()
        .gap_1()
        .items_center()
        .rounded_sm()
        .text_sm()
        .cursor_pointer()
        .when(selected, |row| {
            row.bg(theme.sidebar_accent)
                .text_color(theme.sidebar_accent_foreground)
        })
        .when(!selected, |row| {
            row.hover(|row| row.bg(theme.sidebar_accent.opacity(0.5)))
        })
        .children(guides)
        // Leaves keep the chevron's width, so that icons line up with their siblings' folders.
        .child(div().w_3().children(chevron))
        .child(Icon::new(icon).size_4().text_color(theme.muted_foreground))
        .child(div().flex_1().min_w_0().truncate().child(label.to_owned()))
        .when(count > 0, |row| {
            row.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(count.to_string()),
            )
        })
}
