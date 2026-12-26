// Release builds on Windows open no console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod detail;

use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme as _, SelectionKey, h_flex,
    table::{Column, DataTable, TableDelegate, TableEvent, TableState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::refresh::{self, Config, ErrorKind, State};

actions!(taskfactory, [Quit, Refresh]);

struct TaskRows {
    tasks: Vec<refresh::Task>,
    /// The column widths the user has set; empty until a column is resized.
    widths: Vec<Pixels>,
}

impl TableDelegate for TaskRows {
    fn columns_count(&self, _: &App) -> usize {
        7
    }

    fn rows_count(&self, _: &App) -> usize {
        self.tasks.len()
    }

    fn column(&self, col: usize, _: &App) -> Column {
        let (key, name, width) = [
            ("state", "상태", 110.),
            ("description", "설명", 420.),
            ("project", "프로젝트", 160.),
            ("tags", "태그", 160.),
            ("priority", "우선순위", 80.),
            ("due", "마감", 150.),
            ("urgency", "Urgency", 80.),
        ][col];
        let width = self.widths.get(col).copied().unwrap_or(px(width));
        Column::new(key, name).width(width)
    }

    /// Keeps the selection on its Task when a refresh reorders the rows.
    fn row_key(&self, row: usize, _: &App) -> Option<SelectionKey> {
        Some(SharedString::from(self.tasks[row].uuid.clone()).into())
    }

    fn render_td(
        &mut self,
        row: usize,
        col: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let task = &self.tasks[row];
        div().child(match col {
            0 => match (task.active(), task.blocked) {
                (true, true) => "진행 중, 막힘".into(),
                (true, false) => "진행 중".into(),
                (false, true) => "막힘".into(),
                (false, false) => String::new(),
            },
            1 => task.description.clone(),
            2 => task.project.clone(),
            3 => task.tags.join(", "),
            4 => task.priority.clone(),
            5 => task
                .due
                .map_or_else(String::new, |due| due.format("%Y-%m-%d %H:%M").to_string()),
            _ => format!("{:.1}", task.urgency),
        })
    }
}

struct Taskfactory {
    config: Config,
    state: State,
    loading: bool,
    table: Entity<TableState<TaskRows>>,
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
        let mut this = Self {
            config: config(),
            state: State::default(),
            loading: false,
            table,
        };
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.load(cx);
            }
        })
        .detach();
        this.load(cx);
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
                this.table.update(cx, |table, cx| {
                    table.delegate_mut().tasks = state.tasks.clone();
                    table.refresh(cx);
                });
                this.state = state;
                this.loading = false;
                cx.notify();
            })
        })
        .detach();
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
        ssh: "ssh".into(),
        timeout: Duration::from_secs(30),
    }
}

impl Render for Taskfactory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.state.tasks.is_empty();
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
        let notice = if self.loading {
            Some("불러오는 중…")
        } else if empty && self.state.error.is_none() {
            Some("보여줄 Task가 없습니다.")
        } else {
            None
        };
        let selected = self
            .table
            .read(cx)
            .selected_row()
            .and_then(|row| self.state.tasks.get(row));
        v_flex()
            .size_full()
            .p_2()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .children(
                self.state
                    .context
                    .as_ref()
                    .map(|name| format!("Context: {name}")),
            )
            .children(error)
            .children(notice)
            .when(!empty, |view| {
                view.child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .child(div().flex_1().min_w_0().child(DataTable::new(&self.table)))
                        .child(detail::panel(selected, cx)),
                )
            })
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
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
            cx.bind_keys([
                KeyBinding::new(quit, Quit, None),
                KeyBinding::new(refresh, Refresh, None),
            ]);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_quit_mode(QuitMode::LastWindowClosed);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let view = cx.new(|cx| Taskfactory::new(window, cx));
                // Global, so that the key works wherever the focus is, or with none.
                let target = view.clone();
                cx.on_action(move |_: &Refresh, cx| target.update(cx, Taskfactory::load));
                view
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
