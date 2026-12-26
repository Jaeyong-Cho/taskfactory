// Release builds on Windows open no console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod detail;
mod graphs;
mod sidebar;
mod theme;

use std::collections::HashSet;
use std::time::Duration;

use chrono::{DateTime, Local};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Selectable as _, SelectionKey, Sizable as _,
    TitleBar,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Escape, Input, InputEvent, InputState},
    table::{Column, DataTable, TableDelegate, TableEvent, TableState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::filter::Filter;
use taskfactory::refresh::{self, Config, ErrorKind, State};
use taskfactory::stats::Period;
use taskfactory::trail::Trail;

actions!(taskfactory, [Quit, Refresh, Back]);

/// At first. Fits a laptop screen, and the column widths are chosen to fit in it beside the
/// side and detail panels.
const WINDOW_SIZE: Size<Pixels> = size(px(1400.), px(720.));

/// Of the statistics above the table: the period picker and the whole Burndown chart.
/// The rest is scrolled to.
const STATS_HEIGHT: Pixels = px(290.);

struct TableColumn {
    key: &'static str,
    name: &'static str,
    /// Until the user resizes it.
    width: f32,
    cell: fn(&refresh::Task, DateTime<Local>) -> AnyElement,
}

const COLUMNS: [TableColumn; 9] = [
    TableColumn {
        key: "state",
        name: "상태",
        width: 80.,
        cell: |task, _| theme::state_circle(task).into_any_element(),
    },
    TableColumn {
        key: "blocking",
        name: "Blocking",
        width: 75.,
        cell: |task, _| {
            h_flex()
                .h_full()
                .children(task.blocking.then(|| Icon::new(IconName::Check)))
                .into_any_element()
        },
    },
    TableColumn {
        key: "elapsed",
        name: "소요",
        width: 90.,
        cell: |task, now| {
            task.elapsed(now)
                .map_or_else(String::new, detail::duration)
                .into_any_element()
        },
    },
    TableColumn {
        key: "urgency",
        name: "Urgency",
        width: 70.,
        cell: |task, _| format!("{:.1}", task.urgency).into_any_element(),
    },
    TableColumn {
        key: "description",
        name: "설명",
        width: 240.,
        cell: |task, _| task.description.clone().into_any_element(),
    },
    TableColumn {
        key: "due",
        name: "마감",
        width: 140.,
        cell: |task, _| {
            task.due
                .map_or_else(String::new, detail::date_time)
                .into_any_element()
        },
    },
    TableColumn {
        key: "project",
        name: "프로젝트",
        width: 105.,
        cell: |task, _| task.project.clone().into_any_element(),
    },
    TableColumn {
        key: "tags",
        name: "태그",
        width: 105.,
        cell: |task, _| task.tags.join(", ").into_any_element(),
    },
    TableColumn {
        key: "priority",
        name: "우선순위",
        width: 70.,
        cell: |task, _| task.priority.clone().into_any_element(),
    },
];

struct TaskRows {
    /// Those of the `State` that the `Filter` shows.
    tasks: Vec<refresh::Task>,
    /// The column widths the user has set; empty until a column is resized.
    widths: Vec<Pixels>,
}

impl TableDelegate for TaskRows {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.tasks.len()
    }

    fn column(&self, col: usize, _: &App) -> Column {
        let column = &COLUMNS[col];
        let width = self.widths.get(col).copied().unwrap_or(px(column.width));
        Column::new(column.key, column.name).width(width)
    }

    /// Keeps the selection on its Task when a refresh reorders the rows.
    fn row_key(&self, row: usize, _: &App) -> Option<SelectionKey> {
        Some(SharedString::from(self.tasks[row].uuid.clone()).into())
    }

    fn render_tr(
        &mut self,
        row: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        theme::style_row(div().id(("row", row)), &self.tasks[row], cx)
    }

    fn render_td(
        &mut self,
        row: usize,
        col: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        (COLUMNS[col].cell)(&self.tasks[row], Local::now())
    }
}

struct Taskfactory {
    config: Config,
    state: State,
    loading: bool,
    filter: Filter,
    /// The way back from the dependencies opened.
    trail: Trail,
    /// Whether the graphs show above the table.
    show_stats: bool,
    /// The span the statistics are counted in.
    period: Period,
    /// The projects and tags of the `State` to pick from, with their Task counts.
    projects: Vec<(String, usize)>,
    tags: Vec<(String, usize)>,
    /// The unfolded folders of the side panel, by key. All start folded.
    unfolded: HashSet<String>,
    /// Of the side panel, until the user drags its edge.
    side_width: Pixels,
    /// Of the detail panel, until the user drags its edge.
    detail_width: Pixels,
    table: Entity<TableState<TaskRows>>,
    search: Entity<InputState>,
}

impl Taskfactory {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rows = TaskRows {
            tasks: Vec::new(),
            widths: Vec::new(),
        };
        // The columns are fixed; moving one would move its header but not its cells.
        let table = cx.new(|cx| TableState::new(rows, window, cx).col_movable(false));
        // Focused from the start, so that the arrow keys select rows right away.
        table.focus_handle(cx).focus(window, cx);
        // Redraws the detail panel when the selection moves.
        cx.observe(&table, |_, _, cx| cx.notify()).detach();
        // A refresh asks for the columns again, so their widths are kept here.
        cx.subscribe(&table, |_, table, event, cx| {
            if let TableEvent::ColumnWidthsChanged(widths) = event {
                table.update(cx, |table, _| table.delegate_mut().widths = widths.clone());
            }
        })
        .detach();
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&search, |this, search, event, cx| {
            match event {
                InputEvent::Change => {
                    this.filter.search = search.read(cx).value().to_string();
                    this.show_rows(cx);
                }
                // Folds or unfolds the search box.
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                _ => {}
            }
        })
        .detach();
        let mut this = Self {
            config: config(),
            state: State::default(),
            loading: false,
            filter: Filter {
                hide_completed: true,
                ..Filter::default()
            },
            trail: Trail::default(),
            show_stats: true,
            period: Period::Day,
            projects: Vec::new(),
            tags: Vec::new(),
            unfolded: HashSet::new(),
            side_width: px(sidebar::DEFAULT_WIDTH),
            detail_width: px(detail::DEFAULT_WIDTH),
            table,
            search,
        };
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.load(cx);
            }
        })
        .detach();
        this.load(cx);
        // Active Tasks' elapsed time moves on between refreshes.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// Refreshes in the background, so that a slow Source does not freeze the window.
    /// Does nothing while a refresh is already under way.
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let (previous, config) = (self.state.clone(), self.config.clone());
        let work = cx.background_spawn(async move { refresh::refresh(previous, &config) });
        cx.spawn(async move |this, cx| {
            let state = work.await;
            this.update(cx, |this, cx| {
                this.state = state;
                this.loading = false;
                this.show_rows(cx);
            })
        })
        .detach();
    }

    /// Selects the Task in the table, clearing the `Filter` first if it hides the Task.
    fn open(&mut self, uuid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.state.tasks.iter().find(|task| task.uuid == uuid) else {
            return;
        };
        if !self.filter.shows(task) {
            self.filter = Filter {
                // Opening an open Task does not bring the completed ones back.
                hide_completed: self.filter.hide_completed && !task.completed(),
                ..Filter::default()
            };
            self.search
                .update(cx, |search, cx| search.set_value("", window, cx));
            self.show_rows(cx);
        }
        self.table.update(cx, |table, cx| {
            if let Some(row) = table
                .delegate()
                .tasks
                .iter()
                .position(|task| task.uuid == uuid)
            {
                table.set_selected_row(row, cx);
                table.scroll_to_row(row, cx);
            }
        });
    }

    /// Opens a dependency of the Task `from`, remembering the way back.
    fn follow(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.trail.follow(from, to);
        self.open(to, window, cx);
    }

    /// The Task that the selected dependency was opened from, while it is still listed.
    fn previous(&self, cx: &App) -> Option<&refresh::Task> {
        let table = self.table.read(cx);
        let selected = table.delegate().tasks.get(table.selected_row()?)?;
        let uuid = self.trail.previous(&selected.uuid)?;
        self.state.tasks.iter().find(|task| task.uuid == uuid)
    }

    /// Opens the `previous` Task, if there is one.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previous(cx).is_some()
            && let Some(uuid) = self.trail.back()
        {
            self.open(&uuid, window, cx);
        }
    }

    /// Lists the projects and tags, and fills the table with the Tasks the `Filter` shows.
    fn show_rows(&mut self, cx: &mut Context<Self>) {
        self.projects = self.filter.projects(&self.state.tasks);
        self.tags = self.filter.tags(&self.state.tasks);
        self.filter.prune(&self.projects, &self.tags);
        let mut tasks = self.state.tasks.clone();
        tasks.retain(|task| self.filter.shows(task));
        self.table.update(cx, |table, cx| {
            table.delegate_mut().tasks = tasks;
            table.refresh(cx);
        });
        cx.notify();
    }
}

/// Reads `taskfactory/config.toml` in the OS's configuration directory: `~/Library/Application
/// Support` on macOS, `%APPDATA%` on Windows.
fn config() -> Config {
    Config {
        file: dirs::config_dir()
            .unwrap_or_default()
            .join("taskfactory")
            .join("config.toml"),
        // Windows has no native `task`.
        local_task: (!cfg!(windows)).then(|| "task".into()),
        home: dirs::home_dir(),
        ssh: "ssh".into(),
        timeout: Duration::from_secs(30),
    }
}

impl Render for Taskfactory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let table = self.table.read(cx);
        let rows = &table.delegate().tasks;
        let empty = rows.is_empty();
        let selected = table.selected_row().and_then(|row| rows.get(row));
        let error = self.state.error.as_ref().map(|error| {
            // Setup instructions, with nothing read yet to date.
            if error.kind == ErrorKind::NotConfigured {
                return error.to_string();
            }
            let read_at = self.state.refreshed_at.map_or_else(
                || "없음".into(),
                |at| at.format("%Y-%m-%d %H:%M:%S").to_string(),
            );
            format!("{error}\n마지막 갱신: {read_at}")
        });
        let completed = self.state.tasks.iter().filter(|t| t.completed()).count();
        // Takes the table's place, saying why it is empty.
        let placeholder = (empty
            && self.state.refreshed_at.is_some()
            && self.state.error.is_none())
        .then(|| {
            let filter = &self.filter;
            let (icon, text) =
                if !filter.search.is_empty() || filter.project.is_some() || filter.tag.is_some() {
                    (IconName::Search, "조건에 맞는 Task가 없습니다.")
                } else if completed > 0 {
                    (IconName::CircleCheck, "모든 Task를 완료했습니다.")
                } else {
                    (IconName::Inbox, "아직 Task가 없습니다.")
                };
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(Icon::new(icon).size_8())
                .child(text)
        });
        let hiding = self.filter.hide_completed;
        let searching =
            !self.filter.search.is_empty() || self.search.focus_handle(cx).is_focused(window);
        // The icon shows what the table does now; the tooltip says what a click does.
        // Also the window's title bar. The detail panel, when shown, ends the window and holds
        // the Windows buttons, and the side panel holds the traffic lights.
        let toolbar = TitleBar::new()
            .window_controls(empty)
            .pl_2()
            .child(
                Button::new("completed")
                    .ghost()
                    .small()
                    .icon(if hiding {
                        IconName::EyeOff
                    } else {
                        IconName::Eye
                    })
                    .selected(hiding)
                    .disabled(completed == 0)
                    .tooltip(format!(
                        "완료된 Task {} ({completed})",
                        if hiding { "보기" } else { "숨기기" }
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.filter.hide_completed = !this.filter.hide_completed;
                        this.show_rows(cx);
                    })),
            )
            .child(
                Button::new("stats")
                    .ghost()
                    .small()
                    .icon(IconName::ChartPie)
                    .selected(self.show_stats)
                    .tooltip(if self.show_stats {
                        "통계 숨기기"
                    } else {
                        "통계 보기"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_stats = !this.show_stats;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            // Not in the content, which would move down for the length of every refresh.
            .children(self.loading.then(|| {
                div()
                    .pr_2()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("불러오는 중…")
            }))
            // Off the detail panel, which would cut the focus ring.
            .child(div().mr_2().child(if searching {
                div()
                    .id("search-box")
                    .child(
                        Input::new(&self.search)
                            .small()
                            .aria_label("검색")
                            .prefix(
                                Icon::new(IconName::Search)
                                    .size_4()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .cleanable(true)
                            .w(px(220.)),
                    )
                    // Most of the window takes no focus, so a click there would leave an empty
                    // box unfolded.
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        if this.filter.search.is_empty() {
                            this.table.focus_handle(cx).focus(window, cx);
                        }
                    }))
                    .on_action(cx.listener(|this, _: &Escape, window, cx| {
                        this.table.focus_handle(cx).focus(window, cx);
                    }))
                    .into_any_element()
            } else {
                Button::new("search")
                    .ghost()
                    .small()
                    .icon(IconName::Search)
                    .tooltip("검색")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.search.focus_handle(cx).focus(window, cx);
                    }))
                    .into_any_element()
            }));
        let weeks = (self.show_stats && self.state.refreshed_at.is_some())
            .then(|| taskfactory::stats::bucketed(&self.state.tasks, Local::now(), self.period));
        let picker = h_flex().gap_1().children(Period::ALL.map(|period| {
            Button::new(period.name())
                .ghost()
                .small()
                .label(period.name())
                .selected(self.period == period)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.period = period;
                    cx.notify();
                }))
        }));
        let main = v_flex().flex_1().min_w_0().child(toolbar).child(
            v_flex()
                .flex_1()
                .min_h_0()
                .p_2()
                .gap_2()
                .children(
                    self.state
                        .context
                        .as_ref()
                        .map(|name| format!("Context: {name}")),
                )
                .children(error)
                .children(weeks.map(|weeks| {
                    div().h(STATS_HEIGHT).flex_shrink_0().child(graphs::panel(
                        self.period,
                        &weeks,
                        picker,
                        cx,
                    ))
                }))
                .children(placeholder)
                .when(!empty, |view| {
                    view.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .child(DataTable::new(&self.table).stripe(true)),
                    )
                }),
        );
        // Spans the window's height like the side panel.
        let detail = (!empty).then(|| {
            detail::panel(
                selected,
                &self.state.tasks,
                self.previous(cx),
                self.detail_width,
                Local::now(),
                cx,
            )
        });
        // Stays when the `Filter` leaves no rows, being the way back.
        let side = self.state.refreshed_at.map(|_| {
            let hidden = if self.filter.hide_completed {
                completed
            } else {
                0
            };
            sidebar::panel(self.state.tasks.len() - hidden, self.side_width, self, cx)
        });
        h_flex()
            .size_full()
            .items_stretch()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_drag_move(cx.listener(
                |this, e: &DragMoveEvent<sidebar::ResizeDrag>, window, cx| {
                    let x = e.event.position.x;
                    match e.drag(cx) {
                        sidebar::ResizeDrag::Side => this.side_width = sidebar::dragged_width(x),
                        sidebar::ResizeDrag::Detail => {
                            this.detail_width =
                                detail::dragged_width(x, window.viewport_size().width)
                        }
                    }
                    cx.notify();
                },
            ))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.back(window, cx)),
            )
            .children(side)
            .child(main)
            .children(detail)
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            let quit = if cfg!(target_os = "macos") {
                "cmd-q"
            } else {
                "ctrl-q"
            };
            let refresh = if cfg!(target_os = "macos") {
                "cmd-r"
            } else {
                "ctrl-r"
            };
            let back = if cfg!(target_os = "macos") {
                "cmd-["
            } else {
                "alt-left"
            };
            cx.bind_keys([
                KeyBinding::new(quit, Quit, None),
                KeyBinding::new(refresh, Refresh, None),
                KeyBinding::new(back, Back, None),
            ]);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_quit_mode(QuitMode::LastWindowClosed);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, WINDOW_SIZE, cx)),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                let view = cx.new(|cx| Taskfactory::new(window, cx));
                // Global, so that the keys work wherever the focus is, or with none.
                let target = view.clone();
                cx.on_action(move |_: &Refresh, cx| target.update(cx, Taskfactory::load));
                let (target, window) = (view.clone(), window.window_handle());
                cx.on_action(move |_: &Back, cx| {
                    let target = target.clone();
                    // The window is in use until the key has been handled.
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            target.update(cx, |this, cx| this.back(window, cx))
                        });
                    });
                });
                view
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
