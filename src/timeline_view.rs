//! Draws the Timeline in the table's place.

use std::cell::Cell;
use std::rc::Rc;

use chrono::{DateTime, Local};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    tooltip::Tooltip,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::change::{self, Snapshot, Tasks};
use taskfactory::language::tr;
use taskfactory::refresh::Status;
use taskfactory::timeline::{Axis, Line, Row, Scale, Shape, Tick, Timeline, keep_in_view};

use crate::{Taskfactory, detail, theme};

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
    pub(crate) handle: ScrollHandle,
    /// The axis that the offset was set for. `None` to scroll to now.
    axis: Cell<Option<Axis>>,
}

impl Scroll {
    /// Has the Timeline show now when it is next drawn, on the same lines.
    pub fn show_now(&self) {
        self.axis.set(None);
    }

    /// Scrolls to where `other` is.
    pub fn follow(&self, other: &Scroll) {
        self.axis.set(other.axis.get());
        self.handle.set_offset(other.handle.offset());
    }

    /// Keeps the time in view where it is when the axis now starts on another day, such as after
    /// completed Tasks show, or has another scale.
    fn place(&self, timeline: &Timeline, scale: Scale, now: DateTime<Local>) {
        let offset = self.handle.offset();
        let is = Axis {
            first: timeline.first,
            scale,
        };
        let offset = match self.axis.replace(Some(is)) {
            None => {
                let x = timeline.days_to(now) * scale.day_width() - NOW_FROM_LEFT;
                point(px(-x.max(0.)), offset.y)
            }
            Some(was) => {
                // What is as far from the left edge as now is at first stays there.
                let x = keep_in_view(-offset.x.as_f32(), was, is, NOW_FROM_LEFT);
                point(px(-x), offset.y)
            }
        };
        self.handle.set_offset(offset);
    }
}

/// What the parts of the Timeline are placed by.
struct Canvas<'a> {
    timeline: &'a Timeline,
    tasks: &'a Tasks,
    day_width: f32,
    /// How far the view is scrolled from the top left.
    scrolled: Point<f32>,
}

impl Canvas<'_> {
    fn x(&self, at: DateTime<Local>) -> f32 {
        self.timeline.days_to(at) * self.day_width
    }

    /// The left and right edge of what is drawn of a shape.
    fn sides(&self, shape: Shape) -> (f32, f32) {
        let (from, to) = shape.span();
        let (left, right) = (self.x(from), self.x(to));
        match shape {
            // The pole of the flag stands on the deadline.
            Shape::Due(..) => (left - 3., right + 11.),
            Shape::Scheduled(..) => (left - MIN_BAR_WIDTH / 2., right + MIN_BAR_WIDTH / 2.),
            _ => (left, right.max(left + MIN_BAR_WIDTH)),
        }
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
        for &shape in &row.shapes {
            let (left, right) = self.sides(shape);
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

/// The Timeline of the rows, scrolled as `scroll` says. `selected` is the Task whose dependencies
/// are drawn. The rows of the Tasks with an Unseen Change get a red dot. With `expand`, there is a
/// button that grows the Timeline into a dialog.
pub fn view(
    app: &Taskfactory,
    selected: Option<&str>,
    scroll: &Scroll,
    expand: bool,
    window: &Window,
    cx: &Context<Taskfactory>,
) -> Div {
    let now = Local::now();
    let (scale, tasks) = (app.layout.scale, &app.state.tasks);
    let unseen = &app.unseen;
    let mut timeline = Timeline::new(&app.rows, tasks, now);
    let day_width = scale.day_width();
    let viewport = window.viewport_size();
    let room = |width: f32| (width / day_width).ceil() as u32;
    timeline.make_room(room(NOW_FROM_LEFT), room(viewport.width.as_f32()));
    let timeline = &timeline;
    scroll.place(timeline, scale, now);
    let width = timeline.days as f32 * day_width;
    let height = HEADER_HEIGHT + timeline.lines.len() as f32 * LINE_HEIGHT;
    let offset = scroll.handle.offset();
    // The offset is brought within the content only as it is drawn.
    let canvas = Canvas {
        timeline,
        tasks,
        day_width,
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
    let columns = timeline.ticks(
        scale,
        canvas.scrolled.x / day_width,
        (canvas.scrolled.x + viewport.width.as_f32()) / day_width,
    );
    let lines = visible(
        canvas.scrolled.y,
        viewport.height.as_f32(),
        LINE_HEIGHT,
        timeline.lines.len(),
    );
    let theme = cx.theme();
    let column = |tick: &Tick| {
        div()
            .absolute()
            .left(px(tick.from * day_width))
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
        .children(columns.iter().map(|tick| {
            column(tick)
                .w(px(tick.days * day_width))
                .pl_1()
                .child(tick.label.clone())
        }));
    let content = div()
        .relative()
        .flex_shrink_0()
        .w(px(width))
        .h(px(height))
        .children(columns.iter().map(column))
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
                    .children(task(&canvas, row, cx))
                    // Stays at the left edge of the view, over what is scrolled under it.
                    .children(change::find(unseen, &row.uuid).map(|_| {
                        theme::red_dot(cx)
                            .absolute()
                            .left(px(canvas.scrolled.x + 8.))
                            .top(px(LINE_HEIGHT / 2. - 4.))
                    })),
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
    let area = div()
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
        .scrollbar(&scroll.handle, ScrollbarAxis::Both);
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap_2()
        .child(controls(scale, expand, cx))
        .child(area)
}

/// The buttons that pick the scale, go back to now and grow the Timeline.
fn controls(scale: Scale, expand: bool, cx: &Context<Taskfactory>) -> Div {
    let scales = [
        ("scale-hour", Scale::Hour, tr("Hours", "시간")),
        ("scale-day", Scale::Day, tr("Days", "일")),
        ("scale-week", Scale::Week, tr("Weeks", "주")),
        ("scale-month", Scale::Month, tr("Months", "월")),
    ];
    div()
        .flex()
        .gap_1()
        .children(scales.map(|(id, of, name)| {
            Button::new(id)
                .ghost()
                .small()
                .label(name)
                .selected(scale == of)
                .on_click(cx.listener(move |this, _, _, cx| this.set_scale(of, cx)))
        }))
        .child(
            Button::new("today")
                .outline()
                .small()
                .ml_auto()
                .label(tr("Today", "오늘"))
                .on_click(cx.listener(|this, _, _, cx| this.show_today(cx))),
        )
        .children(expand.then(|| {
            Button::new("expand-timeline")
                .ghost()
                .small()
                .icon(IconName::Maximize2)
                .tooltip(tr("Expand the Timeline", "Timeline 확대"))
                .on_click(cx.listener(|this, _, window, cx| this.expand_timeline(window, cx)))
        }))
}

/// The bars and marks of a Task, or its title when it has no date. A click opens the Task and
/// hovering tells its title and dates.
fn task(canvas: &Canvas, row: &Row, cx: &Context<Taskfactory>) -> Vec<AnyElement> {
    let Some(task) = canvas.tasks.get(&row.uuid) else {
        return Vec::new();
    };
    let title = SharedString::from(task.title.clone());
    let lines = Rc::new(tooltip_lines(task));
    // What can be clicked, which `draw` places and fills.
    let part = |index: usize| {
        let (uuid, lines) = (row.uuid.clone(), lines.clone());
        div()
            .id(SharedString::from(format!("{}-{index}", row.uuid)))
            .role(Role::Button)
            .aria_label(title.clone())
            .absolute()
            .cursor_pointer()
            .tooltip(move |window, cx| {
                let lines = lines.clone();
                Tooltip::element(move |_, _| div().children(lines.iter().cloned()))
                    .build(window, cx)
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
        let (left, right) = canvas.sides(*shape);
        let bar = |fill: Hsla| {
            part(index)
                .left(px(left))
                .top(px(7.))
                .w(px(right - left))
                .h(px(14.))
                .rounded(px(3.))
                .bg(fill)
        };
        match shape {
            Shape::Done(..) => bar(rgb(theme::COMPLETED).into()),
            Shape::Progress(..) => bar(color(rgb(theme::ACTIVE).into())),
            Shape::Plan(..) => bar(color(theme.blue).opacity(0.3)),
            Shape::Scheduled(..) => part(index)
                .left(px(left))
                .top(px(9.))
                .size(px(MIN_BAR_WIDTH))
                .rounded_full()
                .bg(color(theme.blue)),
            Shape::Due(..) => {
                let usual = match task.end {
                    Some(_) => theme.muted_foreground,
                    None => theme.yellow,
                };
                part(index)
                    .left(px(left))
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
fn tooltip_lines(task: &Snapshot) -> Vec<SharedString> {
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
