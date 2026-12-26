// Release builds on Windows open no console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::component::{
    ActiveTheme as _,
    input::{Input, InputState},
    table::{Column, DataTable, TableDelegate, TableState},
    v_flex,
};
use gpui_kit::*;

actions!(taskfactory, [Quit]);

/// Example rows, to judge Korean text and scrolling before real Tasks are read.
struct ExampleTasks;

impl TableDelegate for ExampleTasks {
    fn columns_count(&self, _: &App) -> usize {
        4
    }

    fn rows_count(&self, _: &App) -> usize {
        1000
    }

    fn column(&self, col: usize, _: &App) -> Column {
        let (key, name, width) = [
            ("id", "ID", 80.),
            ("description", "설명", 420.),
            ("project", "프로젝트", 160.),
            ("tags", "태그", 160.),
        ][col];
        Column::new(key, name).width(px(width))
    }

    fn render_td(
        &mut self,
        row: usize,
        col: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let id = row + 1;
        div().child(match col {
            0 => id.to_string(),
            1 => format!("{id}번째 할 일: 한글 표시를 확인한다 (뷁, 쀍, 꿹)"),
            2 => "taskfactory.task-list".into(),
            _ => "검증, 예시".into(),
        })
    }
}

struct Taskfactory {
    table: Entity<TableState<ExampleTasks>>,
    /// Only for checking Korean IME input; remove once verified.
    input: Entity<InputState>,
}

impl Render for Taskfactory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .p_2()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Input::new(&self.input))
            .child(div().flex_1().min_h_0().child(DataTable::new(&self.table)))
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
            cx.bind_keys([KeyBinding::new(quit, Quit, None)]);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_quit_mode(QuitMode::LastWindowClosed);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| Taskfactory {
                    table: cx.new(|cx| TableState::new(ExampleTasks, window, cx)),
                    input: cx
                        .new(|cx| InputState::new(window, cx).placeholder("한글을 입력해 보세요")),
                })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
