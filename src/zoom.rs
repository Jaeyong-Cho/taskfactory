//! The Timeline grown into a dialog that nearly fills the window, and the Task shown over it.

use chrono::Local;
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use taskfactory::refresh;
use taskfactory::timeline::Timeline;
use taskfactory::trail::Trail;

use crate::{Taskfactory, detail, timeline_view};

/// The state of the two dialogs.
#[derive(Default)]
pub struct Zoom {
    /// Whether the Timeline's dialog is open.
    pub open: bool,
    /// Its own, the Timeline behind keeping its handle.
    pub scroll: timeline_view::Scroll,
    /// The Task whose dependencies the Timeline in the dialog draws.
    selected: Option<String>,
    /// While a Task shows in a dialog over the Timeline's.
    pub detail: Option<Detail>,
}

/// The Task in the dialog over the Timeline's.
pub struct Detail {
    uuid: String,
    /// The one before stays until the Task of `uuid` arrives.
    pub task: Option<refresh::Task>,
    /// Apart from that of the detail panel.
    trail: Trail,
    /// Of the Task on its way. Replacing it cancels the older load.
    load: Task<()>,
}

impl Taskfactory {
    /// Grows the Timeline into a dialog, at the time it is scrolled to.
    pub fn expand_timeline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom.selected = self.shown(cx);
        self.zoom.scroll.follow(&self.timeline_scroll);
        self.zoom.open = true;
        let this = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, cx| {
            let viewport = window.viewport_size();
            // Fails only once the window is gone.
            let view = this.update(cx, |this, cx| this.zoomed_timeline(window, cx));
            let closed = this.clone();
            dialog
                .w(viewport.width - px(64.))
                .margin_top(px(40.))
                .title("Timeline")
                .on_close(move |_, _, cx| {
                    // Fails only once the window is gone.
                    let _ = closed.update(cx, |this, cx| {
                        this.zoom.open = false;
                        this.timeline_scroll.follow(&this.zoom.scroll);
                        cx.notify();
                    });
                })
                .children(view.ok().map(|view| {
                    div()
                        .flex()
                        .flex_col()
                        .h(viewport.height - px(140.))
                        .child(view)
                }))
        });
    }

    fn zoomed_timeline(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let timeline = Timeline::new(&self.rows, &self.state.tasks, Local::now());
        timeline_view::view(
            timeline,
            self.layout.scale,
            &self.state.tasks,
            self.zoom.selected.as_deref(),
            &self.unseen,
            &self.zoom.scroll,
            false,
            window,
            cx,
        )
    }

    /// Shows the Task in a dialog over the Timeline's, without changing the filter.
    pub fn show_in_dialog(&mut self, uuid: String, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom.detail = Some(Detail {
            uuid: uuid.clone(),
            task: None,
            trail: Trail::default(),
            load: Task::ready(()),
        });
        self.read_in_dialog(uuid, cx);
        let this = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, cx| {
            let viewport = window.viewport_size();
            // Fails only once the window is gone.
            let content = this.update(cx, |this, cx| this.dialog_content(cx));
            let closed = this.clone();
            dialog
                .w(viewport.width * 0.8)
                .on_close(move |_, _, cx| {
                    // Fails only once the window is gone.
                    let _ = closed.update(cx, |this, cx| {
                        this.zoom.detail = None;
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .h(viewport.height * 0.7)
                        .children(content.ok().flatten()),
                )
        });
    }

    fn dialog_content(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let shown = self.zoom.detail.as_ref()?;
        let task = shown.task.as_ref()?;
        let previous = shown
            .trail
            .previous(&task.summary.uuid)
            .map(|(_, title)| title);
        let content = detail::content(task, &self.state.summaries, previous, &self.config, cx);
        Some(content.into_any_element())
    }

    /// Opens a dependency in place of the Task in the dialog, remembering the way back.
    pub fn follow_in_dialog(&mut self, from: &str, title: &str, to: &str, cx: &mut Context<Self>) {
        if let Some(shown) = &mut self.zoom.detail {
            shown.trail.follow(from, title, to);
            self.read_in_dialog(to.to_owned(), cx);
        }
    }

    pub fn back_in_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.zoom.detail else {
            return;
        };
        if shown.trail.previous(&shown.uuid).is_some()
            && let Some(uuid) = shown.trail.back()
        {
            self.read_in_dialog(uuid, cx);
        }
    }

    /// Reads anew what the dialog shows, as after a refresh.
    pub fn reread_in_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.zoom.detail {
            self.read_in_dialog(shown.uuid.clone(), cx);
        }
    }

    fn read_in_dialog(&mut self, uuid: String, cx: &mut Context<Self>) {
        let (config, blocking) = (self.config.clone(), self.state.blocking.clone());
        let Some(shown) = &mut self.zoom.detail else {
            return;
        };
        shown.uuid = uuid.clone();
        self.zoom.selected = Some(uuid.clone());
        let work = cx.background_spawn(async move { refresh::page(&config, &[uuid], &blocking) });
        shown.load = cx.spawn(async move |this, cx| {
            let page = work.await;
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                match (page, &mut this.zoom.detail) {
                    (Ok(mut tasks), Some(shown)) => {
                        if let Some(task) = tasks.pop() {
                            shown.task = Some(task);
                        }
                    }
                    (Err(error), _) => this.page_error = Some(error),
                    (Ok(_), None) => {}
                }
                cx.notify();
            });
        });
        cx.notify();
    }
}

#[cfg(all(test, unix, feature = "gui-test"))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Command;
    use std::time::Duration;

    use gpui_kit::component::WindowExt as _;
    // Not by a glob, whose `test` would take the place of the built-in one.
    use gpui_kit::{
        AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size,
    };
    use taskfactory::layout::Layout;
    use taskfactory::refresh::Config;

    use crate::Taskfactory;

    /// A Source whose `task` is a script that pins `TASKRC` and `TASKDATA`, so nothing here can
    /// reach the user's own Tasks.
    fn source(dir: &std::path::Path) -> Config {
        let root = dir.display();
        fs::write(dir.join("taskrc"), "confirmation=off\nhooks=off\n").unwrap();
        fs::create_dir(dir.join("data")).unwrap();
        let script = dir.join("task");
        let pin = format!("TASKRC='{root}/taskrc' TASKDATA='{root}/data'");
        fs::write(&script, format!("#!/bin/sh\n{pin} exec task \"$@\"\n")).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        Config {
            file: dir.join("config.toml"),
            machine: None,
            local_task: script,
            home: None,
            ssh: "ssh".into(),
            copies: dir.join("copies"),
            timeout: Duration::from_secs(20),
        }
    }

    fn add(config: &Config, args: &[&str]) {
        let mut add = Command::new(&config.local_task);
        assert!(add.arg("add").args(args).status().unwrap().success());
    }

    fn shown(view: &Entity<Taskfactory>, cx: &VisualTestContext) -> Option<String> {
        view.read_with(cx, |this, _| {
            let task = this.zoom.detail.as_ref()?.task.as_ref()?;
            Some(task.summary.uuid.clone())
        })
    }

    fn dialog_open(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| window.has_active_dialog(cx))
    }

    fn settle(cx: &mut VisualTestContext) {
        // A closing dialog stays for the length of its transition.
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    /// A window on the Timeline of the Source.
    fn timeline_window(
        config: Config,
        cx: &mut TestAppContext,
    ) -> (Entity<Taskfactory>, &mut VisualTestContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(cx);
        });
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let layout = Layout {
                timeline: true,
                ..Layout::default()
            };
            let view = cx.new(|cx| Taskfactory::new(layout, config, window, cx));
            made = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(1400.), px(800.)));
        cx.update(|window, _| window.activate_window());
        settle(cx);
        (made.unwrap(), cx)
    }

    #[gpui_kit::test]
    fn the_timeline_dialog_shows_tasks_over_it(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let config = source(dir.path());
        add(&config, &["project:other", "blocker"]);
        add(&config, &["project:mine", "depends:1", "blocked"]);
        let (view, cx) = timeline_window(config, cx);
        let uuid = |cx: &VisualTestContext, title: &str| {
            view.read_with(cx, |this, _| {
                let mut tasks = this.state.tasks.iter();
                tasks
                    .find(|(_, task)| task.title == title)
                    .unwrap()
                    .0
                    .clone()
            })
        };
        let (blocker, blocked) = (uuid(cx, "blocker"), uuid(cx, "blocked"));
        // The dependency is hidden by the filter.
        view.update(cx, |this, cx| {
            this.filter.project = Some("mine".into());
            this.filter_changed(cx);
        });
        settle(cx);

        let expand = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| view.update(cx, |this, cx| this.expand_timeline(window, cx)));
            settle(cx);
        };
        let click_task = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                view.update(cx, |this, cx| this.show_task(&blocked, window, cx))
            });
            settle(cx);
        };
        // The dialog opens where the Timeline is scrolled to, and leaves it where the dialog was.
        let scroll_to = |cx: &mut VisualTestContext, zoomed: bool, x: f32| {
            view.update(cx, |this, cx| {
                let scroll = if zoomed {
                    &this.zoom.scroll
                } else {
                    &this.timeline_scroll
                };
                scroll.handle.set_offset(point(px(x), px(0.)));
                cx.notify();
            });
            settle(cx);
        };
        let scrolled = |cx: &VisualTestContext, zoomed: bool| {
            view.read_with(cx, |this, _| {
                let scroll = if zoomed {
                    &this.zoom.scroll
                } else {
                    &this.timeline_scroll
                };
                scroll.handle.offset().x
            })
        };
        scroll_to(cx, false, -100.);
        expand(cx);
        assert_eq!(scrolled(cx, true), px(-100.));
        scroll_to(cx, true, -50.);
        cx.simulate_keystrokes("escape");
        settle(cx);
        assert_eq!(scrolled(cx, false), px(-50.));

        expand(cx);
        click_task(cx);
        assert_eq!(shown(&view, cx), Some(blocked.clone()));

        // A dependency changes what the dialog says, and Back returns.
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.follow(&blocked, "blocked", &blocker, window, cx)
            })
        });
        settle(cx);
        assert_eq!(shown(&view, cx), Some(blocker.clone()));
        cx.update(|window, cx| view.update(cx, |this, cx| this.back(window, cx)));
        settle(cx);
        assert_eq!(shown(&view, cx), Some(blocked.clone()));
        view.read_with(cx, |this, _| {
            assert_eq!(this.filter.project.as_deref(), Some("mine"));
        });

        // Escape closes only the top dialog, the dependencies followed not having stacked more.
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.follow(&blocked, "blocked", &blocker, window, cx)
            })
        });
        settle(cx);
        cx.simulate_keystrokes("escape");
        settle(cx);
        assert_eq!(shown(&view, cx), None);
        assert!(dialog_open(cx));
        cx.simulate_keystrokes("escape");
        settle(cx);
        assert!(!dialog_open(cx));

        // So does a click outside.
        expand(cx);
        click_task(cx);
        let outside = point(px(10.), px(400.));
        cx.simulate_click(outside, Modifiers::default());
        settle(cx);
        assert_eq!(shown(&view, cx), None);
        assert!(dialog_open(cx));
        cx.simulate_click(outside, Modifiers::default());
        settle(cx);
        assert!(!dialog_open(cx));
    }

    #[gpui_kit::test]
    fn a_task_shown_in_the_detail_dialog_is_seen(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let config = source(dir.path());
        add(&config, &["changed"]);
        let (view, cx) = timeline_window(config.clone(), cx);
        let uuid = view.read_with(cx, |this, _| {
            this.state.tasks.keys().next().unwrap().clone()
        });
        let unseen = |cx: &VisualTestContext| view.read_with(cx, |this, _| this.unseen.len());

        // The panel shows the Task, then the Timeline's dialog covers it.
        cx.update(|window, cx| view.update(cx, |this, cx| this.show_task(&uuid, window, cx)));
        settle(cx);
        cx.update(|window, cx| view.update(cx, |this, cx| this.expand_timeline(window, cx)));
        settle(cx);
        let mut annotate = Command::new(&config.local_task);
        assert!(
            annotate
                .args(["1", "annotate", "news"])
                .status()
                .unwrap()
                .success()
        );
        view.update(cx, |this, cx| this.load(cx));
        settle(cx);
        assert_eq!(unseen(cx), 1);

        cx.update(|window, cx| view.update(cx, |this, cx| this.show_task(&uuid, window, cx)));
        settle(cx);
        assert_eq!(unseen(cx), 0);
    }
}
