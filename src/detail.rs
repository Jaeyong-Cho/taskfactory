//! The panel that shows everything about the selected Task.

use crate::theme::{self, Badge};
use crate::{Back, Taskfactory, attachment, sidebar};
use chrono::{DateTime, Local};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, StyledExt as _, TitleBar,
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    description_list::{DescriptionItem, DescriptionList},
    h_flex,
    resizable::{HandleEdge, resize_handle},
    scroll::ScrollableElement as _,
    tag::Tag,
    text::{MarkdownExtensions, TextView},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::annotation::{file_path, markdown};
use taskfactory::language::tr;
use taskfactory::refresh::{Annotation, Config, Dependency, Error, Summary, Task};

const MIN_WIDTH: f32 = 280.;
const MAX_WIDTH: f32 = 800.;
/// What a panel wider than `MAX_WIDTH` leaves of the window for the side panel and the table.
const REST_WIDTH: f32 = 640.;
pub const DEFAULT_WIDTH: f32 = 480.;

/// Whether the panel shows, and how much of the window it takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Closed,
    Beside,
    Full,
}

/// Where `panel` is drawn.
pub enum Frame {
    /// At the window's end, this wide.
    Beside(Pixels),
    /// In the place of the table, saying what the toolbar and the table would.
    Full {
        /// `None` while the side panel shows it.
        loading: Option<bool>,
        notice: Option<AnyElement>,
        update: Option<Div>,
    },
}

/// The panel's width with its edge dragged to `x`, the panel ending at `window` width.
pub fn dragged_width(x: Pixels, window: Pixels) -> Pixels {
    clamped_width(window - x, window)
}

/// `width` brought within what the panel can be in a window `window` wide.
pub fn clamped_width(width: Pixels, window: Pixels) -> Pixels {
    width.clamp(px(MIN_WIDTH), px(MAX_WIDTH).max(window - px(REST_WIDTH)))
}

pub fn panel(
    task: &Task,
    summaries: &[Summary],
    previous: Option<&str>,
    frame: Frame,
    config: &Config,
    cx: &Context<Taskfactory>,
) -> impl IntoElement {
    let content = content(task, summaries, previous, config, cx);
    let (width, icon, notice, update) = match frame {
        Frame::Beside(width) => (Some(width), None, None, None),
        Frame::Full {
            loading,
            notice,
            update,
        } => {
            let icon = loading.map(|loading| theme::app_icon(loading, cx));
            (None, icon, notice, update)
        }
    };
    let full = width.is_none();
    let resize = Button::new("detail-full")
        // As in the toolbar, for clicks to arrive on Windows.
        .occlude()
        .ghost()
        .small()
        .mr_2()
        .icon(if full {
            IconName::Minimize2
        } else {
            IconName::Maximize2
        })
        .tooltip(if full {
            tr("Restore the detail panel", "상세 패널 원래 크기로")
        } else {
            tr("Maximize the detail panel", "상세 패널 전체로 펼치기")
        })
        .on_click(cx.listener(|this, _, _, cx| {
            this.detail = if this.detail == View::Full {
                View::Beside
            } else {
                View::Full
            };
            cx.notify();
        }));
    // Its own title bar, the panel ending the window.
    let title_bar = TitleBar::new()
        .children(icon)
        .child(div().flex_1())
        .children(update)
        .child(resize);
    v_flex()
        .relative()
        .h_full()
        .map(|panel| match width {
            Some(width) => panel
                .w(width)
                .flex_shrink_0()
                .border_l_1()
                .border_color(cx.theme().border),
            None => panel.flex_1().min_w_0(),
        })
        .child(title_bar)
        .children(notice.map(|notice| div().px_3().pt_2().child(notice)))
        .child(div().flex_1().min_h_0().child(content))
        .children(width.map(|_| {
            resize_handle("detail-edge", Axis::Horizontal)
                .inside(HandleEdge::Leading)
                .on_drag(sidebar::ResizeDrag::Detail, |drag, _, _, cx| {
                    cx.new(|_| drag.clone())
                })
        }))
}

/// What the panel says of the Task, scrolling under the way back to `previous`.
pub fn content(
    task: &Task,
    summaries: &[Summary],
    previous: Option<&str>,
    config: &Config,
    cx: &Context<Taskfactory>,
) -> impl IntoElement + use<> {
    let content = v_flex().size_full().gap_4().px_3().pt_3().text_sm();
    // Each Task scrolls from its own top.
    let id = SharedString::from(task.summary.uuid.clone());
    let content = content
        .children(previous.map(|previous| back(previous, cx)))
        .child(
            div()
                .text_lg()
                .font_semibold()
                .child(task.description.clone()),
        )
        .child(attributes(task, Local::now(), cx))
        .children((!task.dependencies.is_empty()).then(|| {
            section(tr("Depends on", "의존하는 Task"), cx).children(
                task.dependencies
                    .iter()
                    .map(|item| dependency(task, item, summaries, cx)),
            )
        }))
        .children((!task.annotations.is_empty()).then(|| {
            let uuid = &task.summary.uuid;
            section("Annotation", cx).children(
                task.annotations
                    .iter()
                    .enumerate()
                    .map(|(index, item)| annotation(uuid, index, item, config, cx)),
            )
        }));
    content.overflow_y_scrollbar().id(id)
}

/// A part of the panel under its own heading.
fn section(name: &'static str, cx: &App) -> Div {
    v_flex()
        .gap_2()
        .pt_3()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().child(name))
}

/// The attributes the Task has, as a column of names and a column of values.
fn attributes(task: &Task, now: DateTime<Local>, cx: &App) -> impl IntoElement {
    let text = |value: &str| (!value.is_empty()).then(|| value.to_owned().into_any_element());
    let date = |at: Option<DateTime<Local>>| at.map(|at| date_time(at).into_any_element());
    let summary = &task.summary;
    let project =
        Badge::project(&summary.project).map(|badge| h_flex().child(badge).into_any_element());
    let tags = (!summary.tags.is_empty()).then(|| {
        h_flex()
            .flex_wrap()
            .gap_1()
            .children(summary.tags.iter().map(|tag| Badge::tag(tag)))
            .into_any_element()
    });
    let uuid = h_flex()
        .gap_1()
        .child(div().min_w_0().child(summary.uuid.clone()))
        .child(
            Clipboard::new(SharedString::from(format!("copy-{}", summary.uuid)))
                .value(summary.uuid.clone())
                .tooltip(tr("Copy UUID", "UUID 복사")),
        )
        .into_any_element();
    let attributes = [
        (tr("State", "상태"), text(task.state_label())),
        (tr("Project", "프로젝트"), project),
        (tr("Tags", "태그"), tags),
        (tr("Priority", "우선순위"), text(&task.priority)),
        ("Urgency", text(&format!("{:.1}", task.urgency))),
        (tr("Due", "마감"), date(task.due)),
        (tr("Scheduled", "예정"), date(task.scheduled)),
        (tr("Wait", "대기"), date(task.wait)),
        (tr("Expires", "만료"), date(task.until)),
        (tr("Started", "시작"), date(summary.start)),
        (tr("Created", "생성"), date(summary.entry)),
        (tr("Modified", "수정"), date(task.modified)),
        (tr("Completed", "완료"), date(summary.end)),
        (
            if summary.completed() {
                tr("Took", "소요 시간")
            } else {
                tr("Elapsed", "경과 시간")
            },
            summary
                .elapsed(now)
                .map(|elapsed| duration(elapsed).into_any_element()),
        ),
        ("UUID", Some(uuid)),
    ];
    DescriptionList::horizontal()
        .bordered(false)
        .columns(1)
        .label_width(px(84.))
        .children(attributes.into_iter().filter_map(|(name, value)| {
            let name = div().text_color(cx.theme().muted_foreground).child(name);
            Some(DescriptionItem::new(name.into_any_element()).value(value?))
        }))
}

/// Why a Task could not be read, in the place of `content`.
pub fn failed(
    error: &Error,
    previous: Option<&str>,
    cx: &Context<Taskfactory>,
) -> impl IntoElement + use<> {
    let (problem, remedy) = error.explained();
    v_flex()
        .gap_4()
        .px_3()
        .pt_3()
        .text_sm()
        .children(previous.map(|previous| back(previous, cx)))
        .child(div().text_color(cx.theme().red).child(problem))
        .child(remedy)
}

/// The way back to the Task titled `previous`.
fn back(previous: &str, cx: &Context<Taskfactory>) -> impl IntoElement {
    let button = Button::new("back")
        .ghost()
        .small()
        .icon(IconName::ArrowLeft)
        .label(previous.to_owned())
        .tooltip_with_action(tr("Back", "뒤로"), &Back, None)
        // A long description is cut short instead of widening the panel.
        .flex_shrink(1.)
        .min_w_0()
        .on_click(cx.listener(|this, _, window, cx| this.back(window, cx)));
    h_flex().child(button)
}

/// A dependency of the Task `from`, which opens its Task when that Task is among `summaries`.
fn dependency(
    from: &Task,
    dependency: &Dependency,
    summaries: &[Summary],
    cx: &Context<Taskfactory>,
) -> impl IntoElement {
    let (from, title) = (from.summary.uuid.clone(), from.description.clone());
    let uuid = dependency.uuid.clone();
    let openable = summaries.iter().any(|task| task.uuid == uuid);
    h_flex()
        .id(SharedString::from(format!("dependency-{uuid}")))
        .items_start()
        .gap_2()
        .child(
            Tag::secondary()
                .outline()
                .small()
                .flex_shrink_0()
                .child(dependency.status.as_str()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(dependency.description.clone()),
        )
        .when(openable, |row| {
            row.cursor_pointer()
                .hover(|row| row.bg(cx.theme().muted))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.follow(&from, &title, &uuid, window, cx)
                }))
        })
}

/// An annotation, read as Markdown with its images, under the time it was added.
fn annotation(
    uuid: &str,
    index: usize,
    annotation: &Annotation,
    config: &Config,
    cx: &Context<Taskfactory>,
) -> impl IntoElement {
    let view = markdown_view(
        SharedString::from(format!("{uuid}-{index}")),
        markdown(&annotation.description).into(),
        config.clone(),
        cx.weak_entity(),
        file_path,
    );
    v_flex()
        .gap_1()
        .p_2()
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius)
        .children(annotation.entry.map(|at| {
            div()
                .text_color(cx.theme().muted_foreground)
                .child(date_time(at))
        }))
        .child(view)
}

/// Markdown with its images read from the Source's computer, whose links to files open them.
/// `resolve` gives the path on that computer that a link or an image points to.
pub fn markdown_view(
    id: SharedString,
    text: SharedString,
    config: Config,
    this: WeakEntity<Taskfactory>,
    resolve: impl Fn(&str) -> Option<String> + Clone + Send + Sync + 'static,
) -> TextView {
    // The view decodes `data:` images only while it has no source of ours.
    let embedded = text.contains("](data:");
    let image_path = resolve.clone();
    TextView::markdown(id, text)
        // Keeps text such as `<uuid>` visible.
        .markdown_extensions(MarkdownExtensions::default().raw_html(false))
        .when(!embedded, |view| {
            view.image_source(move |uri| match image_path(uri) {
                Some(path) => attachment::image(config.clone(), path),
                None => uri.clone().into(),
            })
        })
        .on_link_click(move |url, event, window, cx| {
            if event.is_right_click() {
                return;
            }
            match resolve(url) {
                // Fails only once the window is gone.
                Some(path) => {
                    let _ = this.update(cx, |this, cx| this.open_file(path, window, cx));
                }
                // A place in the same text, which the view cannot scroll to.
                None if url.starts_with('#') => {}
                None => cx.open_url(url),
            }
        })
}

/// A date and time as the screen shows it.
pub fn date_time(at: DateTime<Local>) -> String {
    at.format("%Y-%m-%d %H:%M").to_string()
}

/// A span as the screen shows it: the two largest units, such as `2d 3h`.
pub fn duration(span: chrono::Duration) -> String {
    let (days, hours, minutes) = (
        span.num_days(),
        span.num_hours() % 24,
        span.num_minutes() % 60,
    );
    match (days, hours, minutes) {
        (0, 0, 0) => tr("<1m", "1분 미만").into(),
        (0, 0, m) => tr(format!("{m}m"), format!("{m}분")),
        (0, h, m) => tr(format!("{h}h {m}m"), format!("{h}시간 {m}분")),
        (d, h, _) => tr(format!("{d}d {h}h"), format!("{d}일 {h}시간")),
    }
}
