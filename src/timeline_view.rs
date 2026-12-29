//! Draws the Timeline in the table's place.

use std::cell::Cell;
use std::rc::Rc;

use chrono::{DateTime, Days, Local, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    tooltip::Tooltip,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::change::{Snapshot, Tasks};
use taskfactory::language::tr;
use taskfactory::refresh::Status;
use taskfactory::timeline::{Line, Row, Shape, Timeline};

use crate::{Taskfactory, detail, theme};

const DAY_WIDTH: f32 = 48.;
const LINE_HEIGHT: f32 = 28.;
const HEADER_HEIGHT: f32 = 24.;
/// Keeps the bar of a Task done in minutes wide enough to click.
const MIN_BAR_WIDTH: f32 = 10.;
/// How far from the left edge now is when the Timeline opens.
const NOW_FROM_LEFT: f32 = 240.;
/// Where the chip of a Task without a date starts, from the left edge of the view.
const CHIP_LEFT: f32 = 24.;
/// How far an arrow runs straight out of one Task and into another before it turns.
const ARROW_BEND: f32 = 20.;

/// Where the Timeline is scrolled to.
#[derive(Default)]
pub struct Scroll {
    handle: ScrollHandle,
    /// The first day of the axis that the offset was set for. `None` to scroll to now.
    first: Cell<Option<NaiveDate>>,
}

impl Scroll {
    /// Has the Timeline show now when it is next drawn.
    pub fn show_now(&self) {
        self.first.set(None);
    }

    /// Keeps the times in view where they are when the axis now starts on another day, such as
    /// after completed Tasks show.
    fn place(&self, timeline: &Timeline, now: DateTime<Local>) {
        let offset = self.handle.offset();
        let offset = match self.first.replace(Some(timeline.first)) {
            None => {
                let x = timeline.days_to(now) * DAY_WIDTH - NOW_FROM_LEFT;
                point(px(-x.max(0.)), px(0.))
            }
            Some(first) => {
                let earlier = (first - timeline.first).num_days() as f32;
                point(offset.x - px(earlier * DAY_WIDTH), offset.y)
            }
        };
        self.handle.set_offset(offset);
    }
}

/// What the parts of the Timeline are placed by.
struct Canvas<'a> {
    timeline: &'a Timeline,
    tasks: &'a Tasks,
    /// How far the view is scrolled from the top left.
    scrolled: Point<f32>,
}

impl Canvas<'_> {
    fn x(&self, at: DateTime<Local>) -> f32 {
        self.timeline.days_to(at) * DAY_WIDTH
    }

    /// Where an arrow enters and where it leaves what the line draws.
    fn ends(&self, line: usize) -> Option<(Point<f32>, Point<f32>)> {
        let Line::Task(row) = &self.timeline.lines[line] else {
            return None;
        };
        let y = HEADER_HEIGHT + (line as f32 + 0.5) * LINE_HEIGHT;
        // The width of a chip is not known here, so arrows meet its left edge both ways.
        let chip = self.scrolled.x + CHIP_LEFT;
        let mut ends = None::<(f32, f32)>;
        for shape in &row.shapes {
            let (from, to) = shape.span();
            let (left, right) = (self.x(from), self.x(to));
            // As `task` places them.
            let (left, right) = match shape {
                Shape::Due(..) => (left - 3., right + 11.),
                Shape::Scheduled(..) => (left - MIN_BAR_WIDTH / 2., right + MIN_BAR_WIDTH / 2.),
                _ => (left, right.max(left + MIN_BAR_WIDTH)),
            };
            ends = Some(ends.map_or((left, right), |(a, b)| (a.min(left), b.max(right))));
        }
        let (left, right) = ends.unwrap_or((chip, chip));
        Some((point(left, y), point(right, y)))
    }
}

/// Curves from the right end of each Task to the left end of the one that depends on it, over the
/// whole content, also to and from lines that are out of view.
fn arrows(canvas: &Canvas, selected: &str, color: Hsla) -> impl IntoElement + use<> {
    let arrows = canvas.timeline.arrows(selected, canvas.tasks).into_iter();
    let arrows: Vec<_> = arrows
        .filter_map(|(from, to)| Some((canvas.ends(from)?.1, canvas.ends(to)?.0)))
        .collect();
    gpui_kit::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            for (from, to) in arrows {
                let mut curve = PathBuilder::stroke(px(1.5));
                curve.move_to(at(from.x, from.y));
                curve.cubic_bezier_to(
                    at(to.x - 5., to.y),
                    at(from.x + ARROW_BEND, from.y),
                    at(to.x - ARROW_BEND, to.y),
                );
                let mut head = PathBuilder::fill();
                head.move_to(at(to.x, to.y));
                head.line_to(at(to.x - 7., to.y - 4.));
                head.line_to(at(to.x - 7., to.y + 4.));
                head.close();
                for path in [curve, head] {
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
            }
        },
    )
    .absolute()
    .size_full()
}

/// `selected` is the Task that the detail panel shows.
pub fn view(
    timeline: &Timeline,
    tasks: &Tasks,
    selected: Option<&str>,
    scroll: &Scroll,
    window: &Window,
    cx: &Context<Taskfactory>,
) -> Div {
    let now = Local::now();
    scroll.place(timeline, now);
    let width = timeline.days as f32 * DAY_WIDTH;
    let height = HEADER_HEIGHT + timeline.lines.len() as f32 * LINE_HEIGHT;
    let offset = scroll.handle.offset();
    // The offset is brought within the content only as it is drawn.
    let canvas = Canvas {
        timeline,
        tasks,
        scrolled: point(
            (-offset.x.as_f32()).clamp(0., width),
            (-offset.y.as_f32()).clamp(0., height),
        ),
    };
    // Only what can be seen is built. The window bounds what the view can be.
    let visible = |from: f32, seen: f32, size: f32, count: usize| {
        let first = ((from - seen) / size).max(0.) as usize;
        let last = ((from + 2. * seen) / size).max(0.) as usize + 1;
        first.min(count)..last.min(count)
    };
    let viewport = window.viewport_size();
    let days = visible(
        canvas.scrolled.x,
        viewport.width.as_f32(),
        DAY_WIDTH,
        timeline.days as usize,
    );
    let lines = visible(
        canvas.scrolled.y,
        viewport.height.as_f32(),
        LINE_HEIGHT,
        timeline.lines.len(),
    );
    let theme = cx.theme();
    let day = |i: usize| timeline.first + Days::new(i as u64);
    let at_day = |i: usize| {
        div()
            .absolute()
            .left(px(i as f32 * DAY_WIDTH))
            .h_full()
            .border_l_1()
            .border_color(theme.border.opacity(0.5))
    };
    let header = div()
        .absolute()
        .left_0()
        .top(px(canvas.scrolled.y))
        .w(px(width))
        .h(px(HEADER_HEIGHT))
        .bg(theme.background)
        .border_b_1()
        .border_color(theme.border)
        .text_xs()
        .text_color(theme.muted_foreground)
        .children(days.clone().map(|i| {
            at_day(i)
                .w(px(DAY_WIDTH))
                .pl_1()
                .child(day(i).format("%m/%d").to_string())
        }));
    let content = div()
        .relative()
        .flex_shrink_0()
        .w(px(width))
        .h(px(height))
        .children(days.map(at_day))
        .children(lines.map(|i| {
            let line = div()
                .absolute()
                .left_0()
                .top(px(HEADER_HEIGHT + i as f32 * LINE_HEIGHT))
                .w(px(width))
                .h(px(LINE_HEIGHT));
            // A heading stays at the left edge of the view.
            let heading = |line: Div| {
                line.flex()
                    .items_center()
                    .pl(px(canvas.scrolled.x + 8.))
                    .text_sm()
            };
            match &timeline.lines[i] {
                Line::Project(project) => heading(line).bg(theme.muted.opacity(0.6)).child(
                    match theme::Badge::project(project) {
                        Some(badge) => badge.into_any_element(),
                        None => tr("No project", "프로젝트 없음").into_any_element(),
                    },
                ),
                Line::Undated => heading(line)
                    .text_color(theme.muted_foreground)
                    .child(tr("Undated", "날짜 미정")),
                Line::Task(row) => line
                    .when(selected == Some(&row.uuid), |line| {
                        line.bg(theme.primary.opacity(0.1))
                    })
                    .children(task(&canvas, row, cx)),
            }
        }))
        .child(
            div()
                .absolute()
                .left(px(canvas.x(now)))
                .top_0()
                .h_full()
                .w(px(2.))
                .bg(theme.red.opacity(0.6)),
        )
        .children(selected.map(|uuid| arrows(&canvas, uuid, theme.foreground.opacity(0.7))))
        .child(header);
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius)
        .child(
            div()
                .id("timeline")
                .size_full()
                .overflow_scroll()
                .track_scroll(&scroll.handle)
                .child(content),
        )
        .scrollbar(&scroll.handle, ScrollbarAxis::Both)
}

/// The bars and marks of a Task, or its title when it has no date. A click opens the Task and
/// hovering tells its title and dates.
fn task(canvas: &Canvas, row: &Row, cx: &Context<Taskfactory>) -> Vec<AnyElement> {
    let Some(task) = canvas.tasks.get(&row.uuid) else {
        return Vec::new();
    };
    let title = SharedString::from(task.title.clone());
    let told = Rc::new(told(task));
    // What can be clicked, which `draw` places and fills.
    let part = |index: usize| {
        let (uuid, told) = (row.uuid.clone(), told.clone());
        div()
            .id(SharedString::from(format!("{}-{index}", row.uuid)))
            .role(Role::Button)
            .aria_label(title.clone())
            .absolute()
            .cursor_pointer()
            .tooltip(move |window, cx| {
                let told = told.clone();
                Tooltip::element(move |_, _| div().children(told.iter().cloned())).build(window, cx)
            })
            .on_click(cx.listener(move |this, _, window, cx| this.show_task(&uuid, window, cx)))
    };
    let theme = cx.theme();
    if row.shapes.is_empty() {
        let chip = part(0)
            .left(px(canvas.scrolled.x + CHIP_LEFT))
            .top(px(3.))
            .max_w(px(320.))
            .px_2()
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .bg(theme.background)
            .text_xs()
            .child(div().truncate().child(title.clone()));
        return vec![chip.into_any_element()];
    }
    let color = |usual: Hsla| if row.overdue { theme.red } else { usual };
    let draw = |(index, shape): (usize, &Shape)| {
        let (from, to) = shape.span();
        let (x, width) = (
            canvas.x(from),
            (canvas.x(to) - canvas.x(from)).max(MIN_BAR_WIDTH),
        );
        let bar = |fill: Hsla| {
            part(index)
                .left(px(x))
                .top(px(7.))
                .w(px(width))
                .h(px(14.))
                .rounded(px(3.))
                .bg(fill)
        };
        match shape {
            Shape::Done(..) => bar(rgb(theme::COMPLETED).into()),
            Shape::Progress(..) => bar(color(rgb(theme::ACTIVE).into())),
            Shape::Plan(..) => bar(color(theme.blue).opacity(0.3)),
            Shape::Scheduled(..) => part(index)
                .left(px(x - MIN_BAR_WIDTH / 2.))
                .top(px(9.))
                .size(px(MIN_BAR_WIDTH))
                .rounded_full()
                .bg(color(theme.blue)),
            // The pole of the flag stands on the deadline.
            Shape::Due(..) => {
                let usual = match task.end {
                    Some(_) => theme.muted_foreground,
                    None => theme.yellow,
                };
                part(index)
                    .left(px(x - 3.))
                    .top(px(5.))
                    // Stands out on a bar of the same color.
                    .bg(theme.background)
                    .rounded(px(3.))
                    .child(Icon::new(IconName::Flag).small().text_color(color(usual)))
            }
        }
        .into_any_element()
    };
    row.shapes.iter().enumerate().map(draw).collect()
}

/// The title of the Task and each of its dates, a line each.
fn told(task: &Snapshot) -> Vec<SharedString> {
    let completed = task.status == Status::Completed;
    let dates = [
        (tr("Created", "생성"), task.entry),
        (tr("Scheduled", "예정"), task.scheduled),
        (tr("Started", "시작"), task.start),
        (tr("Due", "마감"), task.due),
        (tr("Completed", "완료"), task.end.filter(|_| completed)),
    ];
    let dates = dates
        .into_iter()
        .filter_map(|(name, at)| Some(format!("{name}  {}", detail::date_time(at?)).into()));
    std::iter::once(task.title.clone().into())
        .chain(dates)
        .collect()
}
