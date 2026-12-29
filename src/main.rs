// Release builds on Windows open no console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod attachment;
mod bell;
mod detail;
mod expand;
mod graphs;
mod notice;
mod seen;
mod settings;
mod sidebar;
mod theme;
mod timeline_view;
mod viewer;

use std::collections::HashSet;
use std::mem;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Selectable as _, SelectionKey, Sizable as _,
    TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Escape, Input, InputEvent, InputState},
    table::{Column, DataTable, TableDelegate, TableEvent, TableState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::change::{self, Alert, Record, Target, UnseenTask};
use taskfactory::filter::{Activity, Filter};
use taskfactory::language::{Language, tr};
use taskfactory::layout::{Layout, WindowSize};
use taskfactory::preview;
use taskfactory::refresh::{self, Config, PAGE_SIZE, State};
use taskfactory::setup::{self, Platform, Setup};
use taskfactory::stats::Period;
use taskfactory::timeline::Scale;
use taskfactory::trail::Trail;
use taskfactory::update::{self, Version};

actions!(taskfactory, [Quit, Refresh, Back]);

/// On leaving maximized or fullscreen. Fits a laptop screen, and the column widths are chosen to
/// fit in it beside the side and detail panels.
const WINDOW_SIZE: Size<Pixels> = size(px(1400.), px(720.));

/// How long to wait between checks for changed Tasks.
const CHECK_INTERVAL: Duration = Duration::from_secs(5);
/// How often to look for a new release while the window stays as it is.
const UPDATE_INTERVAL: Duration = Duration::from_secs(5 * 60);

struct TableColumn {
    key: &'static str,
    /// In English and in Korean.
    name: (&'static str, &'static str),
    /// Until the user resizes it.
    width: f32,
    cell: fn(&refresh::Task, DateTime<Local>) -> AnyElement,
}

const COLUMNS: [TableColumn; 9] = [
    TableColumn {
        key: "state",
        name: ("State", "상태"),
        width: 80.,
        cell: |task, _| theme::state_circle(task).into_any_element(),
    },
    TableColumn {
        key: "blocking",
        name: ("Blocking", "Blocking"),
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
        name: ("Elapsed", "소요"),
        width: 90.,
        cell: |task, now| {
            task.summary
                .elapsed(now)
                .map_or_else(String::new, detail::duration)
                .into_any_element()
        },
    },
    TableColumn {
        key: "urgency",
        name: ("Urgency", "Urgency"),
        width: 70.,
        cell: |task, _| format!("{:.1}", task.urgency).into_any_element(),
    },
    TableColumn {
        key: "description",
        name: ("Description", "설명"),
        width: 240.,
        cell: |task, _| task.description.clone().into_any_element(),
    },
    TableColumn {
        key: "due",
        name: ("Due", "마감"),
        width: 140.,
        cell: |task, _| {
            task.due
                .map_or_else(String::new, detail::date_time)
                .into_any_element()
        },
    },
    TableColumn {
        key: "project",
        name: ("Project", "프로젝트"),
        width: 170.,
        cell: |task, _| {
            h_flex()
                .size_full()
                .children(theme::Badge::project(&task.summary.project))
                .into_any_element()
        },
    },
    TableColumn {
        key: "tags",
        name: ("Tags", "태그"),
        width: 160.,
        cell: |task, _| {
            h_flex()
                .h_full()
                .gap_1()
                .children(task.summary.tags.iter().map(|tag| theme::Badge::tag(tag)))
                .into_any_element()
        },
    },
    TableColumn {
        key: "priority",
        name: ("Priority", "우선순위"),
        width: 70.,
        cell: |task, _| task.priority.clone().into_any_element(),
    },
];

struct TaskRows {
    /// The page of the rows that was last loaded.
    tasks: Vec<refresh::Task>,
    /// The column widths the user has set; empty until a column is resized.
    widths: Vec<Pixels>,
    /// The Unseen Changes, whose Tasks' rows get a red dot.
    unseen: Rc<Vec<UnseenTask>>,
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
        Column::new(column.key, tr(column.name.0, column.name.1)).width(width)
    }

    /// Keeps the selection on its Task when a refresh reorders the rows.
    fn row_key(&self, row: usize, _: &App) -> Option<SelectionKey> {
        Some(SharedString::from(self.tasks[row].summary.uuid.clone()).into())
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
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let (column, task) = (&COLUMNS[col], &self.tasks[row]);
        let cell = (column.cell)(task, Local::now());
        if column.key != "description" || change::find(&self.unseen, &task.summary.uuid).is_none() {
            return cell;
        }
        h_flex()
            .gap_1()
            .child(theme::red_dot(cx).flex_shrink_0())
            .child(div().min_w_0().truncate().child(cell))
            .into_any_element()
    }
}

/// Where the update to a newer release stands.
enum Update {
    None,
    /// With why the last install of it failed.
    Available(Version, Option<String>),
    Installing,
    /// With the path to restart from.
    Installed(PathBuf),
}

struct Taskfactory {
    /// Asked whether it is active, which `App::active_window` does not tell of an app in the
    /// background.
    window: AnyWindowHandle,
    config: Config,
    state: State,
    /// Of the refresh under way. Dropping it cancels the refresh.
    refresh_load: Option<Task<()>>,
    filter: Filter,
    /// The way back from the dependencies opened.
    trail: Trail,
    timeline_scroll: timeline_view::Scroll,
    /// The Timeline in a dialog.
    expanded: expand::Expanded,
    /// Whether the graphs show above the table.
    show_stats: bool,
    /// The span the statistics are counted in.
    period: Period,
    /// What the Task counts show per span.
    stats_view: graphs::View,
    /// The projects and tags of the `State` to pick from, with their Task counts.
    projects: Vec<(String, usize)>,
    tags: Vec<(String, usize)>,
    /// The number of the `State`'s Tasks under each of `Activity::ALL`.
    activities: [usize; 6],
    /// The unfolded folders of the side panel, by key. All but the machines and the activity
    /// start folded.
    unfolded: HashSet<String>,
    side_open: bool,
    /// What the user has seen of the attached machine. `None` until its Tasks are read.
    record: Option<Record>,
    /// How the `State`'s Tasks differ from what was seen.
    unseen: Rc<Vec<UnseenTask>>,
    /// Whether the list of the bell is open.
    bell_open: bool,
    /// A Task that the table does not list, such as one outside the Context, shown in the
    /// detail panel.
    peeked: Option<refresh::Task>,
    /// Of the `peeked` Task on its way. Replacing it cancels the older load.
    peek_load: Option<Task<()>>,
    /// Selecting a Task opens the detail panel. It shows only while the table has that Task.
    detail: detail::View,
    /// The widths of the panels whose edge the user has dragged, the language they have switched
    /// to and whether they have turned system alerts off, now or in an earlier run, and the size
    /// of the window.
    layout: Layout,
    /// Whether `layout` changed in this run, so that it is to be saved.
    layout_changed: bool,
    table: Entity<TableState<TaskRows>>,
    search: Entity<InputState>,
    /// The UUIDs of the Tasks the `Filter` shows, in order.
    rows: Vec<String>,
    /// The date on which `rows` and the counts were last listed.
    listed_on: NaiveDate,
    /// The page of `rows` that is asked for, from 0.
    page: usize,
    /// Whether the table is to show the asked page from its top when it arrives.
    turned: bool,
    /// The Task to select once its page arrives.
    selecting: Option<String>,
    /// Of the page on its way. Replacing it cancels the older load.
    page_load: Option<Task<()>>,
    /// Why the last page, search or file failed.
    page_error: Option<refresh::Error>,
    /// Why the terminal of the `Setup` did not open, or could not reach its host.
    setup_error: Option<String>,
    /// Why `task` could not be installed on the `PATH` of this computer.
    install_error: Option<String>,
    /// The notice whose detail is shown.
    explained: Option<notice::Kind>,
    /// Of the search on its way. Replacing it cancels the older one.
    search_load: Option<Task<()>>,
    /// Of the file to open on its way. Replacing it cancels the older one.
    file_load: Option<Task<()>>,
    update: Update,
    /// Looks for a new release now and then. Replacing it looks right away.
    update_check: Task<()>,
}

impl Taskfactory {
    fn new(
        mut layout: Layout,
        config: Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = TaskRows {
            tasks: Vec::new(),
            widths: Vec::new(),
            unseen: Rc::default(),
        };
        // The columns are fixed; moving one would move its header but not its cells.
        let table = cx.new(|cx| TableState::new(rows, window, cx).col_movable(false));
        // Focused from the start, so that the arrow keys select rows right away.
        table.focus_handle(cx).focus(window, cx);
        // Redraws the detail panel when the selection moves.
        cx.observe(&table, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&table, |this, table, event, cx| match event {
            // A refresh asks for the columns again, so their widths are kept here.
            TableEvent::ColumnWidthsChanged(widths) => {
                table.update(cx, |table, _| table.delegate_mut().widths = widths.clone());
            }
            TableEvent::SelectRow(_) => {
                this.unpeek();
                this.open_panel();
            }
            _ => {}
        })
        .detach();
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&search, |this, _, event, cx| {
            match event {
                InputEvent::Change => this.search_changed(cx),
                // Folds or unfolds the search box.
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                _ => {}
            }
        })
        .detach();
        layout.side_width = layout
            .side_width
            .filter(|width| width.is_finite())
            .map(|width| f32::from(sidebar::dragged_width(px(width))));
        // Brought within its limits when drawn, as they follow the window's width.
        layout.detail_width = layout.detail_width.filter(|width| width.is_finite());
        let mut this = Self {
            window: window.window_handle(),
            config,
            state: State::default(),
            refresh_load: None,
            filter: Filter {
                hide_completed: true,
                ..Filter::default()
            },
            trail: Trail::default(),
            timeline_scroll: timeline_view::Scroll::default(),
            expanded: expand::Expanded::default(),
            show_stats: true,
            period: Period::Day,
            stats_view: graphs::View::Total,
            projects: Vec::new(),
            tags: Vec::new(),
            activities: [0; 6],
            unfolded: HashSet::from(["machines".to_owned(), "activity".to_owned()]),
            side_open: true,
            detail: detail::View::Closed,
            record: None,
            unseen: Rc::default(),
            bell_open: false,
            peeked: None,
            peek_load: None,
            layout,
            layout_changed: false,
            table,
            search,
            rows: Vec::new(),
            listed_on: Local::now().date_naive(),
            page: 0,
            turned: false,
            selecting: None,
            page_load: None,
            page_error: None,
            setup_error: None,
            install_error: None,
            explained: None,
            search_load: None,
            file_load: None,
            update: Update::None,
            update_check: Self::check_updates(cx),
        };
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.load(cx);
                this.update_check = Self::check_updates(cx);
                // To see what the detail panel shows, also while a refresh is under way.
                cx.notify();
            }
        })
        .detach();
        this.load(cx);
        cx.observe_window_bounds(window, |this, window, _| {
            this.layout.window = if window.is_fullscreen() {
                WindowSize::Fullscreen
            } else if window.is_maximized() {
                // Asked apart: on macOS `window_bounds` never reports `Maximized`.
                WindowSize::Maximized
            } else {
                let size = window.window_bounds().get_bounds().size;
                WindowSize::Windowed {
                    width: size.width.into(),
                    height: size.height.into(),
                }
            };
            this.layout_changed = true;
        })
        .detach();
        // Not on drop: a drag released outside the window never drops.
        cx.on_app_quit(|this, _| {
            this.save_layout();
            std::future::ready(())
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CHECK_INTERVAL).await;
                let Ok(read) = this.update(cx, |this, _| this.to_check()) else {
                    break;
                };
                let Some((state, config)) = read else {
                    continue;
                };
                let changed = cx
                    .background_spawn(async move { refresh::changed(&state, &config) })
                    .await;
                // A refresh also says why the Tasks cannot be read.
                if changed.unwrap_or(true) && this.update(cx, Self::load).is_err() {
                    break;
                }
            }
        })
        .detach();
        // Active Tasks' elapsed time moves on between refreshes, and at midnight so do the
        // activities' spans.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                let tick = this.update(cx, |this, cx| {
                    if this.listed_on == Local::now().date_naive() {
                        cx.notify();
                    } else {
                        this.show_rows(cx);
                    }
                });
                if tick.is_err() {
                    break;
                }
            }
        })
        .detach();
        this.install_task(cx);
        this
    }

    /// Installs `task` for the terminals of a Windows computer that lacks it. The app itself runs
    /// the one it carries, so nothing waits for this.
    fn install_task(&mut self, cx: &mut Context<Self>) {
        self.install_error = None;
        cx.notify();
        let work = cx.background_spawn(async { setup::install_on_path() });
        cx.spawn(async move |this, cx| {
            let Err(error) = work.await else {
                return;
            };
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                this.install_error = Some(error.to_string());
                cx.notify();
            });
        })
        .detach();
    }

    fn check_updates(cx: &Context<Self>) -> Task<()> {
        // The tests stay off the network.
        if cfg!(test) {
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            loop {
                let found = cx.background_spawn(async { update::check() }).await;
                if this.update(cx, |this, cx| this.checked(found, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(UPDATE_INTERVAL).await;
            }
        })
    }

    /// Offers the release that a check found, keeping why it failed to install.
    fn checked(&mut self, found: std::io::Result<Option<Version>>, cx: &mut Context<Self>) {
        match found {
            Ok(Some(version))
                if matches!(self.update, Update::None)
                    || matches!(self.update, Update::Available(old, _) if old != version) =>
            {
                self.update = Update::Available(version, None);
                cx.notify();
            }
            Ok(_) => {}
            Err(error) => eprintln!("{}: {error}", tr("Update check", "업데이트 확인")),
        }
    }

    fn install_update(&mut self, version: Version, cx: &mut Context<Self>) {
        self.update = Update::Installing;
        cx.notify();
        let work = cx.background_spawn(async move { update::install(version) });
        cx.spawn(async move |this, cx| {
            let installed = work.await;
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                this.update = match installed {
                    Ok(path) => Update::Installed(path),
                    Err(error) => Update::Available(version, Some(error.to_string())),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// The title bar button that installs a newer release, then restarts into it.
    fn update_button(&self, cx: &Context<Self>) -> Option<Div> {
        let button = Button::new("update").primary().small();
        let button = match &self.update {
            Update::None => return None,
            &Update::Available(version, _) => button
                .icon(IconName::Download)
                .label(tr("Update", "업데이트"))
                .tooltip(tr(
                    format!("Install v{version}"),
                    format!("v{version} 설치"),
                ))
                .on_click(cx.listener(move |this, _, _, cx| this.install_update(version, cx))),
            Update::Installing => button
                .label(tr("Installing…", "설치 중…"))
                .loading(true)
                .disabled(true),
            Update::Installed(path) => {
                let path = path.clone();
                button
                    .label(tr("Restart", "다시 시작"))
                    .tooltip(tr("Restart into the new version", "새 버전으로 다시 시작"))
                    .on_click(move |_, _, cx| {
                        cx.set_restart_path(path.clone());
                        cx.restart();
                    })
            }
        };
        Some(div().mr_2().occlude().child(button))
    }

    fn switch_language(&mut self, cx: &mut Context<Self>) {
        let language = Language::current().other();
        select_language(language);
        self.layout.language = Some(language);
        self.layout_changed = true;
        // The table keeps the names of its columns.
        self.table.update(cx, |table, cx| table.refresh(cx));
        cx.notify();
    }

    fn toggle_alerts(&mut self, cx: &mut Context<Self>) {
        self.layout.alerts_off = !self.layout.alerts_off;
        self.layout_changed = true;
        cx.notify();
    }

    fn set_scale(&mut self, scale: Scale, cx: &mut Context<Self>) {
        self.layout.scale = scale;
        self.layout_changed = true;
        cx.notify();
    }

    /// Scrolls the Timeline back to now.
    fn show_today(&mut self, cx: &mut Context<Self>) {
        self.timeline_scroll.show_now();
        self.expanded.scroll.show_now();
        cx.notify();
    }

    fn save_layout(&self) {
        if !self.layout_changed {
            return;
        }
        let Some(file) = layout_file() else {
            return;
        };
        if let Err(error) = self.layout.save(&file) {
            eprintln!("{}: {error}", file.display());
        }
    }

    /// Refreshes in the background, so that a slow Source does not freeze the window.
    /// Does nothing while a refresh is already under way.
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.refresh_load.is_some() {
            return;
        }
        cx.notify();
        let (previous, config) = (self.state.clone(), self.config.clone());
        let search = self.filter.search.clone();
        let work = cx.background_spawn(async move {
            let found = (!search.is_empty()).then(|| refresh::find(&config, &search));
            (refresh::refresh(previous, &config), search, found)
        });
        self.refresh_load = Some(cx.spawn(async move |this, cx| {
            let (state, search, found) = work.await;
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                // Fails only once the window is gone.
                let active = this
                    .window
                    .update(cx, |_, window, _| window.is_window_active())
                    .unwrap_or_default();
                // In an inactive window the user is not looking at what the panel shows.
                let shown = this.shown(cx).filter(|_| active);
                if !this.layout.alerts_off
                    && let Some(alert) = change::alert(&this.state, &state, shown.as_deref())
                {
                    notify(alert, cx);
                }
                this.state = state;
                this.refresh_load = None;
                attachment::retry_failed(cx);
                // The search may have changed while this one ran.
                if this.filter.search == search {
                    match found {
                        Some(Ok(found)) => this.filter.found = found,
                        // Not in `page_error`, which the page that loads next clears.
                        Some(Err(error)) => {
                            this.state.error.get_or_insert(error);
                        }
                        None => {}
                    }
                }
                if this.state.refreshed_at.is_some() {
                    this.recall_seen();
                    this.recount(cx);
                }
                // Before the rows are listed anew, which may close the panel on a changed Task.
                this.see_shown(active, cx);
                if let Some(task) = &this.peeked {
                    this.peek(task.summary.uuid.clone(), cx);
                }
                this.reread_in_dialog(cx);
                this.show_rows(cx);
            });
        }));
    }

    /// What to check for changes, if anything. Nothing after a failed refresh, so that a host
    /// that refuses the login is not asked over and over.
    fn to_check(&self) -> Option<(State, Config)> {
        (self.refresh_load.is_none() && self.state.error.is_none())
            .then(|| (self.state.clone(), self.config.clone()))
    }

    /// The name of the machine whose Tasks are shown.
    fn attached(&self) -> Option<&String> {
        self.config.machine.as_ref().or(self.state.machines.first())
    }

    /// Whether there is a machine other than the attached one.
    fn can_switch(&self) -> bool {
        let attached = self.attached();
        self.state
            .machines
            .iter()
            .any(|name| Some(name) != attached)
    }

    /// Shows the Tasks of another machine. Nothing of the one before stays, and its loads are
    /// dropped, so that no late answer of its arrives.
    fn attach(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.attached() == Some(&name) {
            return;
        }
        self.config.machine = Some(name);
        self.refresh_load = None;
        self.search_load = None;
        self.file_load = None;
        self.record = None;
        self.unseen = Rc::default();
        self.setup_error = None;
        self.state = State {
            machines: mem::take(&mut self.state.machines),
            ..State::default()
        };
        self.filter = Filter {
            hide_completed: self.filter.hide_completed,
            ..Filter::default()
        };
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.trail = Trail::default();
        self.timeline_scroll.show_now();
        // Its lines are other ones.
        self.timeline_scroll.handle.set_offset(Point::default());
        // The same UUID can be on both machines.
        self.table.update(cx, |table, cx| table.clear_selection(cx));
        // With no rows left, this also drops the page's load and error.
        self.filter_changed(cx);
        self.load(cx);
    }

    /// Opens the terminal that sets Taskwarrior up. Returning from it activates the window,
    /// which refreshes.
    fn set_up(&mut self, setup: Setup, cx: &mut Context<Self>) {
        self.setup_error = None;
        cx.notify();
        let directory = self.config.copies.clone();
        let work = cx.background_spawn(async move { setup.open(&directory) });
        cx.spawn(async move |this, cx| {
            let Err(error) = work.await else {
                return;
            };
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                this.setup_error = Some(format!(
                    "{} {error}",
                    tr("The setup did not finish.", "설정을 마치지 못했습니다.")
                ));
                cx.notify();
            });
        })
        .detach();
    }

    /// Searches for what the search box now holds, once the typing pauses.
    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_owned();
        self.search_load = None;
        self.page_error = None;
        cx.notify();
        if text == self.filter.search {
            return;
        }
        if text.is_empty() {
            self.filter.search = text;
            self.filter.found.clear();
            self.filter_changed(cx);
            return;
        }
        let config = self.config.clone();
        self.search_load = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let query = text.clone();
            let found = cx
                .background_spawn(async move { refresh::find(&config, &query) })
                .await;
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                this.search_load = None;
                match found {
                    Ok(found) => {
                        this.filter.search = text;
                        this.filter.found = found;
                        this.filter_changed(cx);
                    }
                    Err(error) => {
                        this.page_error = Some(error);
                        cx.notify();
                    }
                }
            });
        }));
    }

    /// Shows a file of the Source's computer in a panel over the app, or in the system's viewer
    /// if the app cannot show it.
    fn open_file(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.page_error = None;
        cx.notify();
        let config = self.config.clone();
        let work = cx.background_spawn(async move {
            refresh::file(&config, &path).map(|file| {
                let preview = preview::read(&file);
                (file, preview, path, config)
            })
        });
        self.file_load = Some(cx.spawn_in(window, async move |this, cx| {
            let file = work.await;
            // Fails only once the window is gone.
            let _ = this.update_in(cx, |this, window, cx| {
                this.file_load = None;
                match file {
                    Ok((file, Some(preview), path, config)) => {
                        viewer::open(file, preview, path, config, window, cx)
                    }
                    Ok((file, None, ..)) => cx.open_with_system(&file),
                    Err(error) => this.page_error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    /// Selects the Task in the table, turning to its page. A `Filter` that hides the Task is
    /// cleared first, except that completed ones stay hidden but for this one.
    fn open(&mut self, uuid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.state.summaries.iter().find(|task| task.uuid == uuid) else {
            return;
        };
        // For the listing here only. `kept` names it once it is selected or to be selected.
        self.filter.kept.insert(uuid.to_owned());
        let cleared = !self.filter.shows(task, Local::now());
        if cleared {
            self.filter = Filter {
                hide_completed: self.filter.hide_completed,
                kept: mem::take(&mut self.filter.kept),
                ..Filter::default()
            };
            self.search_load = None;
            self.search
                .update(cx, |search, cx| search.set_value("", window, cx));
        }
        if cleared || !self.rows.iter().any(|row| row == uuid) {
            self.list_rows();
        }
        let Some(position) = self.rows.iter().position(|row| row == uuid) else {
            return;
        };
        let page = position / PAGE_SIZE;
        if !cleared && page == self.page && self.page_load.is_none() && self.select(uuid, cx) {
            self.selecting = None;
            return;
        }
        self.page = page;
        self.turned = true;
        self.selecting = Some(uuid.to_owned());
        self.load_page(cx);
    }

    /// Opens the Task that was clicked on the Timeline, over the one in a dialog if that is where
    /// it was clicked.
    fn show_task(&mut self, uuid: &str, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            self.show_in_dialog(uuid.to_owned(), window, cx);
            return;
        }
        self.unpeek();
        self.open(uuid, window, cx);
    }

    /// Opens the Task of an Unseen Change. A deleted one cannot be opened, so it is seen.
    fn open_change(&mut self, uuid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let unseen = change::find(&self.unseen, uuid);
        if unseen.is_some_and(|task| task.deleted) {
            self.see(uuid, cx);
        } else if self.state.summaries.iter().any(|task| task.uuid == uuid) {
            self.unpeek();
            self.open(uuid, window, cx);
        } else {
            self.peek(uuid.to_owned(), cx);
        }
    }

    /// Reads a Task that the table does not list and shows it in the detail panel.
    fn peek(&mut self, uuid: String, cx: &mut Context<Self>) {
        let (config, blocking) = (self.config.clone(), self.state.blocking.clone());
        let work = cx.background_spawn(async move { refresh::page(&config, &[uuid], &blocking) });
        self.peek_load = Some(cx.spawn(async move |this, cx| {
            let page = work.await;
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                match page {
                    Ok(mut tasks) => {
                        this.peeked = tasks.pop();
                        if this.peeked.is_some() {
                            this.selecting = None;
                            this.table.update(cx, |table, cx| table.clear_selection(cx));
                            this.open_panel();
                        }
                    }
                    Err(error) => this.page_error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    fn unpeek(&mut self) {
        self.peeked = None;
        self.peek_load = None;
    }

    /// Opens what a clicked system alert is about.
    fn open_alerted(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        // What the alert is about shows behind them.
        self.close_dialogs(window, cx);
        match target {
            Target::Task(uuid) => self.open_change(&uuid, window, cx),
            Target::Several => {
                // A full detail panel covers the bar with the bell.
                self.uncover_table();
                self.bell_open = true;
                cx.notify();
            }
        }
    }

    /// Opens the detail panel if it is closed. An open one stays as it is, such as full when a
    /// dependency is followed.
    fn open_panel(&mut self) {
        if self.detail == detail::View::Closed {
            self.detail = detail::View::Beside;
        }
    }

    /// Puts a full detail panel beside the table.
    fn uncover_table(&mut self) {
        if self.detail == detail::View::Full {
            self.detail = detail::View::Beside;
        }
    }

    /// The Task that the detail panel shows, if it shows one.
    fn detailed<'a>(&'a self, cx: &'a App) -> Option<&'a refresh::Task> {
        let table = self.table.read(cx);
        let selected = table
            .selected_row()
            .filter(|_| self.detail != detail::View::Closed)
            .and_then(|row| table.delegate().tasks.get(row));
        self.peeked.as_ref().or(selected)
    }

    /// Selects and scrolls to the Task if it is in the table.
    fn select(&self, uuid: &str, cx: &mut Context<Self>) -> bool {
        self.table.update(cx, |table, cx| {
            let tasks = &table.delegate().tasks;
            let row = tasks.iter().position(|task| task.summary.uuid == uuid);
            if let Some(row) = row {
                table.set_selected_row(row, cx);
                table.scroll_to_row(row, cx);
            }
            row.is_some()
        })
    }

    /// Opens a dependency of the Task `from`, titled `title`, remembering the way back.
    fn follow(
        &mut self,
        from: &str,
        title: &str,
        to: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.expanded.detail.is_some() {
            self.follow_in_dialog(from, title, to, cx);
        } else {
            self.trail.follow(from, title, to);
            self.open(to, window, cx);
        }
    }

    /// The title of the Task that the selected dependency was opened from, while it is still
    /// listed.
    fn previous(&self, cx: &App) -> Option<&str> {
        let table = self.table.read(cx);
        let selected = table.delegate().tasks.get(table.selected_row()?)?;
        let (uuid, title) = self.trail.previous(&selected.summary.uuid)?;
        let listed = self.state.summaries.iter().any(|task| task.uuid == uuid);
        listed.then_some(title)
    }

    /// Opens the `previous` Task, if there is one.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.expanded.detail.is_some() {
            self.back_in_dialog(cx);
        } else if !window.has_active_dialog(cx)
            && self.previous(cx).is_some()
            && let Some(uuid) = self.trail.back()
        {
            self.open(&uuid, window, cx);
        }
    }

    /// The Tasks that stay listed even if completed while completed ones are hidden: those with an
    /// Unseen Change, the one to be selected and those whose detail the user has open.
    fn kept(&self, cx: &App) -> HashSet<String> {
        let dialog = self.expanded.detail.as_ref();
        self.unseen
            .iter()
            .map(|task| &task.uuid)
            .chain(self.detailed(cx).map(|task| &task.summary.uuid))
            .chain(&self.selecting)
            .chain(dialog.map(|dialog| &dialog.uuid))
            .cloned()
            .collect()
    }

    /// Lists anew once a Task is to stay listed or no longer is.
    fn keep_rows(&mut self, cx: &mut Context<Self>) {
        let kept = self.kept(cx);
        if kept == self.filter.kept {
            return;
        }
        // A row that goes can move the selected Task to the page before.
        let selected = self.detailed(cx).map(|task| task.summary.uuid.clone());
        self.filter.kept = kept;
        let before = mem::take(&mut self.rows);
        self.list_rows();
        if self.rows == before {
            return;
        }
        if self.selecting.is_none()
            && let Some(uuid) = selected
            && let Some(position) = self.rows.iter().position(|row| *row == uuid)
            && position / PAGE_SIZE != self.page
        {
            self.selecting = Some(uuid);
        }
        self.show_page(cx);
    }

    /// Lists the activity counts, projects, tags and rows that the `State` and the `Filter` give.
    fn list_rows(&mut self) {
        let now = Local::now();
        self.listed_on = now.date_naive();
        self.activities = Activity::ALL.map(|activity| {
            let summaries = self.state.summaries.iter();
            summaries.filter(|task| activity.holds(task, now)).count()
        });
        self.projects = self.filter.projects(&self.state.summaries, now);
        self.tags = self.filter.tags(&self.state.summaries, now);
        self.filter.prune(&self.projects, &self.tags);
        self.rows = self
            .state
            .summaries
            .iter()
            .filter(|task| self.filter.shows(task, now))
            .map(|task| task.uuid.clone())
            .collect();
    }

    /// Lists anew and shows the page of what is listed.
    fn show_rows(&mut self, cx: &mut Context<Self>) {
        self.filter.kept = self.kept(cx);
        self.list_rows();
        self.show_page(cx);
    }

    /// Loads the page of the listed rows, or the last one if there are now fewer. A Task that is
    /// yet to be selected may have moved to another page.
    fn show_page(&mut self, cx: &mut Context<Self>) {
        if let Some(uuid) = &self.selecting
            && let Some(position) = self.rows.iter().position(|row| row == uuid)
        {
            self.page = position / PAGE_SIZE;
        }
        self.page = self.page.min(self.rows.len().saturating_sub(1) / PAGE_SIZE);
        self.load_page(cx);
    }

    /// Shows the first page of what the user has now narrowed the rows to.
    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        self.page = 0;
        self.turned = true;
        self.selecting = None;
        self.unpeek();
        // The rows are what the user now looks for.
        self.uncover_table();
        self.show_rows(cx);
    }

    /// Turns to another page, as a page button does.
    fn turn(&mut self, page: usize, cx: &mut Context<Self>) {
        self.page = page;
        self.turned = true;
        self.selecting = None;
        self.load_page(cx);
    }

    /// Reads the page's Tasks in the background. The table keeps its Tasks until they arrive.
    fn load_page(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let start = self.page * PAGE_SIZE;
        let uuids: Vec<String> = self
            .rows
            .iter()
            .skip(start)
            .take(PAGE_SIZE)
            .cloned()
            .collect();
        if uuids.is_empty() {
            self.page_load = None;
            self.page_error = None;
            self.fill_table(Vec::new(), cx);
            return;
        }
        let (config, blocking) = (self.config.clone(), self.state.blocking.clone());
        let work = cx.background_spawn(async move { refresh::page(&config, &uuids, &blocking) });
        self.page_load = Some(cx.spawn(async move |this, cx| {
            let page = work.await;
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| this.arrive(page, cx));
        }));
    }

    fn arrive(&mut self, page: Result<Vec<refresh::Task>, refresh::Error>, cx: &mut Context<Self>) {
        self.page_load = None;
        cx.notify();
        let tasks = match page {
            Ok(tasks) => tasks,
            Err(error) => {
                self.page_error = Some(error);
                return;
            }
        };
        self.page_error = None;
        self.fill_table(tasks, cx);
        let turned = mem::take(&mut self.turned);
        if let Some(uuid) = self.selecting.take() {
            if !self.select(&uuid, cx) {
                self.detail = detail::View::Closed;
            }
        } else if turned {
            self.table
                .update(cx, |table, cx| table.scroll_to_row(0, cx));
        }
    }

    fn fill_table(&mut self, tasks: Vec<refresh::Task>, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            table.delegate_mut().tasks = tasks;
            table.refresh(cx);
        });
        // The table selects the Task again once it is back, which is not to open the panel.
        // A Task yet to be selected, such as a followed dependency, leaves the panel as it is.
        if self.table.read(cx).selected_row().is_none()
            && self.selecting.is_none()
            && self.peeked.is_none()
        {
            self.detail = detail::View::Closed;
        }
    }

    /// The buttons that turn the pages, and where among the rows the page is.
    fn pager(&self, cx: &Context<Self>) -> Div {
        let (page, total) = (self.page, self.rows.len());
        let first = page * PAGE_SIZE + 1;
        let last = total.min(first + PAGE_SIZE - 1);
        let button = |id: &'static str, label: &'static str, to: Option<usize>| {
            Button::new(id)
                .ghost()
                .small()
                .label(label)
                .disabled(to.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(to) = to {
                        this.turn(to, cx);
                    }
                }))
        };
        h_flex()
            .justify_center()
            .gap_2()
            .text_sm()
            .child(button(
                "previous-page",
                tr("Previous", "이전"),
                page.checked_sub(1),
            ))
            .child(format!("{first}–{last} / {total}"))
            .child(button(
                "next-page",
                tr("Next", "다음"),
                (last < total).then_some(page + 1),
            ))
    }
}

/// Reads `taskfactory/config.toml` in the OS's configuration directory: `~/Library/Application
/// Support` on macOS, `~/.config` on Linux, `%APPDATA%` on Windows.
fn config() -> Config {
    Config {
        file: dirs::config_dir()
            .unwrap_or_default()
            .join("taskfactory")
            .join("config.toml"),
        machine: None,
        local_task: match Platform::current() {
            Platform::Windows => dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("taskfactory")
                .join("task.exe"),
            Platform::MacOs | Platform::Linux => "task".into(),
        },
        home: dirs::home_dir(),
        ssh: "ssh".into(),
        copies: dirs::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("taskfactory"),
        timeout: Duration::from_secs(30),
    }
}

/// Has the app and its UI components speak `language`.
fn select_language(language: Language) {
    language.select();
    gpui_kit::component::set_locale(language.code());
}

/// Where the app keeps the panel widths, the window size, the language and whether system alerts
/// are off. Not in `config.toml`, which is the user's own. `None` when the OS has no local data
/// directory.
fn layout_file() -> Option<PathBuf> {
    // The tests leave the user's files alone.
    if cfg!(test) {
        return None;
    }
    Some(
        dirs::data_local_dir()?
            .join("taskfactory")
            .join("layout.toml"),
    )
}

/// The window opens centered, in the state the `Layout` remembers.
fn window_bounds(saved: WindowSize, cx: &App) -> WindowBounds {
    let restored = Bounds::centered(None, WINDOW_SIZE, cx);
    match saved {
        WindowSize::Fullscreen => WindowBounds::Fullscreen(restored),
        WindowSize::Windowed { width, height }
            if [width, height]
                .iter()
                .all(|side| side.is_finite() && *side > 0.) =>
        {
            WindowBounds::centered(None, size(px(width), px(height)), cx)
        }
        _ => WindowBounds::Maximized(restored),
    }
}

impl Render for Taskfactory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.is_window_active() {
            self.see_shown(true, cx);
        }
        // Here, where what selecting a row or closing the panel leads to has all happened.
        self.keep_rows(cx);
        let table = self.table.read(cx);
        let tasks = &table.delegate().tasks;
        // Not by the table's Tasks, which are still on their way at first.
        let empty = self.rows.is_empty();
        let selected = table.selected_row().and_then(|row| tasks.get(row));
        let detailed = self.detailed(cx);
        // The detail panel takes the table's place.
        let full = detailed.is_some() && self.detail == detail::View::Full;
        // Stays when the `Filter` leaves no rows, being the way back.
        // Also before anything is read, to get away from a machine that cannot be.
        let has_side = self.state.refreshed_at.is_some() || self.can_switch();
        let side_shown = has_side && self.side_open;
        let summaries = &self.state.summaries;
        let completed = summaries.iter().filter(|t| t.completed()).count();
        // Takes the table's place.
        let timeline = (self.layout.timeline && !empty).then(|| {
            let shown = detailed.map(|task| task.summary.uuid.as_str());
            timeline_view::view(self, shown, &self.timeline_scroll, true, window, cx)
        });
        // Takes the table's place, saying why it is empty.
        let placeholder =
            (empty && self.state.refreshed_at.is_some() && self.state.error.is_none()).then(|| {
                let filter = &self.filter;
                let narrowed = !filter.search.is_empty()
                    || filter.project.is_some()
                    || filter.tag.is_some()
                    || filter.activity.is_some();
                let (icon, text) = if narrowed {
                    (
                        IconName::Search,
                        tr("No tasks match.", "조건에 맞는 Task가 없습니다."),
                    )
                } else if completed > 0 {
                    (
                        IconName::CircleCheck,
                        tr("All tasks are completed.", "모든 Task를 완료했습니다."),
                    )
                } else {
                    (
                        IconName::Inbox,
                        tr("There are no tasks yet.", "아직 Task가 없습니다."),
                    )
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
        // An activity decides by itself whether completed Tasks show.
        let by_activity = self.filter.activity.is_some();
        let hiding = self.filter.hide_completed && !by_activity;
        let searching = !self.search.read(cx).value().is_empty()
            || self.search.focus_handle(cx).is_focused(window);
        let loading = self.refresh_load.is_some()
            || self.page_load.is_some()
            || self.search_load.is_some()
            || self.file_load.is_some();
        // Also the window's title bar. The detail panel, when shown, ends the window and holds
        // the Windows buttons, and the side panel, when shown, holds the traffic lights
        // and the app icon. A full detail panel takes this bar's place.
        // What can be clicked here occludes the bar: Windows takes a press on the bar itself for
        // the start of a window move, and the click gets lost.
        let toolbar = TitleBar::new()
            .window_controls(detailed.is_none())
            .when(side_shown, |bar| bar.pl_2())
            .when(!side_shown, |bar| bar.child(theme::app_icon(loading, cx)))
            .child(
                Button::new("side-panel")
                    .occlude()
                    .ghost()
                    .small()
                    .icon(if side_shown {
                        IconName::PanelLeftClose
                    } else {
                        IconName::PanelLeftOpen
                    })
                    .disabled(!has_side)
                    .tooltip(if side_shown {
                        tr("Hide the side panel", "사이드 패널 접기")
                    } else {
                        tr("Show the side panel", "사이드 패널 펼치기")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.side_open = !this.side_open;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("completed")
                    .occlude()
                    .ghost()
                    .small()
                    // Shows what the table does now; the tooltip says what a click does.
                    .icon(if hiding {
                        IconName::EyeOff
                    } else {
                        IconName::Eye
                    })
                    .selected(hiding)
                    .disabled(completed == 0 || by_activity)
                    .tooltip(if hiding {
                        tr(
                            format!("Show completed tasks ({completed})"),
                            format!("완료된 Task 보기 ({completed})"),
                        )
                    } else {
                        tr(
                            format!("Hide completed tasks ({completed})"),
                            format!("완료된 Task 숨기기 ({completed})"),
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.filter.hide_completed = !this.filter.hide_completed;
                        this.filter_changed(cx);
                    })),
            )
            .child(
                Button::new("timeline")
                    .occlude()
                    .ghost()
                    .small()
                    .icon(IconName::ChartGantt)
                    .selected(self.layout.timeline)
                    .tooltip(if self.layout.timeline {
                        tr("Show the table", "표 보기")
                    } else {
                        tr("Show the Timeline", "Timeline 보기")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.layout.timeline = !this.layout.timeline;
                        this.layout_changed = true;
                        this.timeline_scroll.show_now();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("stats")
                    .occlude()
                    .ghost()
                    .small()
                    .icon(IconName::ChartPie)
                    .selected(self.show_stats)
                    .tooltip(if self.show_stats {
                        tr("Hide the statistics", "통계 숨기기")
                    } else {
                        tr("Show the statistics", "통계 보기")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_stats = !this.show_stats;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("refresh")
                    .occlude()
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .tooltip_with_action(tr("Refresh", "새로고침"), &Refresh, None)
                    .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            )
            .child(div().flex_1())
            .children(self.update_button(cx))
            .child(
                div().occlude().child(
                    Button::new("detail-panel")
                        .ghost()
                        .small()
                        .icon(if detailed.is_some() {
                            IconName::PanelRightClose
                        } else {
                            IconName::PanelRightOpen
                        })
                        .disabled(selected.is_none() && self.peeked.is_none())
                        .tooltip(if detailed.is_some() {
                            tr("Hide the detail panel", "상세 패널 접기")
                        } else {
                            tr("Show the detail panel", "상세 패널 펼치기")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.detail = if this.detail == detail::View::Closed {
                                detail::View::Beside
                            } else {
                                this.unpeek();
                                detail::View::Closed
                            };
                            cx.notify();
                        })),
                ),
            )
            .child(div().occlude().child(if searching {
                div()
                    .id("search-box")
                    .child(
                        Input::new(&self.search)
                            .small()
                            .aria_label(tr("Search", "검색"))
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
                        if this.search.read(cx).value().is_empty() {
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
                    .tooltip(tr("Search", "검색"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.search.focus_handle(cx).focus(window, cx);
                    }))
                    .into_any_element()
            }))
            .child(bell::button(&self.unseen, self.bell_open, cx))
            // Off the detail panel, which would cut the focus ring.
            .child(settings::button(self.layout.alerts_off, cx).mr_2());
        let weeks = (self.show_stats && self.state.refreshed_at.is_some())
            .then(|| taskfactory::stats::bucketed(summaries, Local::now(), self.period));
        let period_picker = h_flex().gap_1().children(Period::ALL.map(|period| {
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
        let view_picker = h_flex().gap_1().children(graphs::View::ALL.map(|view| {
            Button::new(view.name())
                .ghost()
                .small()
                .label(view.name())
                .selected(self.stats_view == view)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.stats_view = view;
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
                .children((!full).then(|| self.error_notice(cx)).flatten())
                .children(self.update_notice(cx))
                .children(self.install_notice(cx))
                .children(weeks.map(|weeks| {
                    graphs::panel(
                        self.period,
                        period_picker,
                        self.stats_view,
                        view_picker,
                        &weeks,
                        cx,
                    )
                }))
                .children(placeholder)
                .when(!empty && !self.layout.timeline, |view| {
                    view.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .child(DataTable::new(&self.table).stripe(true)),
                    )
                })
                .children(timeline)
                .when(
                    !self.layout.timeline && self.rows.len() > PAGE_SIZE,
                    |view| view.child(self.pager(cx)),
                ),
        );
        // Spans the window's height like the side panel.
        let detail = detailed.map(|task| {
            let frame = if full {
                detail::Frame::Full {
                    loading: (!side_shown).then_some(loading),
                    notice: self.error_notice(cx),
                    update: self.update_button(cx),
                }
            } else {
                let width = self.layout.detail_width.unwrap_or(detail::DEFAULT_WIDTH);
                let window = window.viewport_size().width;
                detail::Frame::Beside(detail::clamped_width(px(width), window))
            };
            detail::panel(task, summaries, self.previous(cx), frame, &self.config, cx)
        });
        let side = side_shown.then(|| {
            let hidden = summaries.iter().filter(|t| self.filter.hides(t)).count();
            let width = self
                .layout
                .side_width
                .map_or(px(sidebar::DEFAULT_WIDTH), px);
            sidebar::panel(summaries.len() - hidden, width, loading, self, cx)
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
                        sidebar::ResizeDrag::Side => {
                            this.layout.side_width = Some(sidebar::dragged_width(x).into())
                        }
                        sidebar::ResizeDrag::Detail => {
                            let width = detail::dragged_width(x, window.viewport_size().width);
                            this.layout.detail_width = Some(width.into())
                        }
                    }
                    this.layout_changed = true;
                    cx.notify();
                },
            ))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.back(window, cx)),
            )
            .children(side)
            .when(!full, |root| root.child(main))
            .children(detail)
    }
}

fn notify(alert: Alert, cx: &App) {
    cx.show_system_notification(SystemNotification {
        tag: alert.target.tag().into(),
        title: alert.title.into(),
        body: alert.body.into(),
        actions: Vec::new(),
    });
}

/// An app opened from Finder does not get the shell's `PATH`, so add where Homebrew puts `task`.
#[cfg(target_os = "macos")]
fn add_homebrew_to_path() {
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    path.push(":/opt/homebrew/bin:/usr/local/bin");
    // SAFETY: `main` calls this first, before there is another thread.
    unsafe { std::env::set_var("PATH", path) };
}

fn main() {
    #[cfg(target_os = "macos")]
    add_homebrew_to_path();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            // Windows shows no system alert of an app without one.
            cx.set_app_identity("io.github.jaeyong-cho.taskfactory", "taskfactory");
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
            let layout = layout_file()
                .map(|file| Layout::load(&file))
                .unwrap_or_default();
            select_language(layout.language.unwrap_or_else(Language::system));
            let options = WindowOptions {
                window_bounds: Some(window_bounds(layout.window, cx)),
                // Ties the window to its desktop entry, and so its icon, on Linux.
                app_id: Some("taskfactory".into()),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                let view = cx.new(|cx| Taskfactory::new(layout, config(), window, cx));
                // Global, so that the keys work wherever the focus is, or with none.
                let target = view.clone();
                cx.on_action(move |_: &Refresh, cx| target.update(cx, Taskfactory::load));
                let (target, handle) = (view.clone(), window.window_handle());
                cx.on_system_notification_response(move |response, cx| {
                    cx.activate(true);
                    // Fails only once the window is gone.
                    let _ = handle.update(cx, |_, window, cx| {
                        window.activate_window();
                        target.update(cx, |this, cx| {
                            this.open_alerted(Target::from_tag(&response.tag), window, cx)
                        })
                    });
                });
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
