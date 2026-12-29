//! The Timeline grown into a dialog that nearly fills the window, and the Task shown over it.

use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use taskfactory::refresh;
use taskfactory::trail::Trail;

use crate::{Taskfactory, detail, timeline_view};

/// The state of the two dialogs.
#[derive(Default)]
pub struct Expanded {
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
    pub uuid: String,
    /// The one before stays until the Task of `uuid` arrives.
    pub task: Option<refresh::Task>,
    /// Why the Task of `uuid` could not be read.
    error: Option<refresh::Error>,
    /// Apart from that of the detail panel.
    trail: Trail,
    /// Of the Task on its way. Replacing it cancels the older load.
    load: Task<()>,
}

impl Taskfactory {
    /// Grows the Timeline into a dialog, at the time it is scrolled to.
    pub fn expand_timeline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded.selected = self.shown(cx);
        self.expanded.scroll.follow(&self.timeline_scroll);
        self.expanded.open = true;
        let this = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, cx| {
            let viewport = window.viewport_size();
            // Fails only once the window is gone.
            let view = this.update(cx, |this, cx| this.expanded_timeline(window, cx));
            let closed = this.clone();
            dialog
                .w(viewport.width - px(64.))
                .margin_top(px(40.))
                .title("Timeline")
                .on_close(move |_, _, cx| {
                    // Fails only once the window is gone.
                    let _ = closed.update(cx, Self::timeline_dialog_closed);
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

    fn expanded_timeline(&self, window: &Window, cx: &Context<Self>) -> Div {
        let selected = self.expanded.selected.as_deref();
        timeline_view::view(self, selected, &self.expanded.scroll, false, window, cx)
    }

    /// Takes up the Timeline where its dialog leaves it.
    fn timeline_dialog_closed(&mut self, cx: &mut Context<Self>) {
        self.expanded.open = false;
        self.timeline_scroll.follow(&self.expanded.scroll);
        cx.notify();
    }

    /// Closes every dialog, to show what they cover.
    pub fn close_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // `close_all_dialogs` does not call their `on_close`.
        if self.expanded.open {
            self.timeline_dialog_closed(cx);
        }
        self.expanded.detail = None;
        window.close_all_dialogs(cx);
    }

    /// Shows the Task in a dialog over the Timeline's, without changing the filter.
    pub fn show_in_dialog(&mut self, uuid: String, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded.detail = Some(Detail {
            uuid: uuid.clone(),
            task: None,
            error: None,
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
                        this.expanded.detail = None;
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
        let shown = self.expanded.detail.as_ref()?;
        let previous = |uuid| shown.trail.previous(uuid).map(|(_, title)| title);
        if let Some(error) = &shown.error {
            let failed = detail::failed(error, previous(&shown.uuid), cx);
            return Some(failed.into_any_element());
        }
        let task = shown.task.as_ref()?;
        let previous = previous(&task.summary.uuid);
        let content = detail::content(task, &self.state.summaries, previous, &self.config, cx);
        Some(content.into_any_element())
    }

    /// Opens a dependency in place of the Task in the dialog, remembering the way back.
    pub fn follow_in_dialog(&mut self, from: &str, title: &str, to: &str, cx: &mut Context<Self>) {
        if let Some(shown) = &mut self.expanded.detail {
            shown.trail.follow(from, title, to);
            self.read_in_dialog(to.to_owned(), cx);
        }
    }

    pub fn back_in_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.expanded.detail else {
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
        if let Some(shown) = &self.expanded.detail {
            self.read_in_dialog(shown.uuid.clone(), cx);
        }
    }

    fn read_in_dialog(&mut self, uuid: String, cx: &mut Context<Self>) {
        let (config, blocking) = (self.config.clone(), self.state.blocking.clone());
        let Some(shown) = &mut self.expanded.detail else {
            return;
        };
        shown.uuid = uuid.clone();
        self.expanded.selected = Some(uuid.clone());
        let work = cx.background_spawn(async move { refresh::page(&config, &[uuid], &blocking) });
        shown.load = cx.spawn(async move |this, cx| {
            let page = work.await;
            // Fails only once the window is gone.
            let _ = this.update(cx, |this, cx| {
                if let Some(shown) = &mut this.expanded.detail {
                    match page {
                        Ok(mut tasks) => (shown.task, shown.error) = (tasks.pop(), None),
                        Err(error) => (shown.task, shown.error) = (None, Some(error)),
                    }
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
    use taskfactory::change::Target;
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
        // The reads fail while there is a file `broken`.
        let broken = format!("[ -e '{root}/broken' ] && exit 1");
        let script_text = format!("#!/bin/sh\n{broken}\n{pin} exec task \"$@\"\n");
        fs::write(&script, script_text).unwrap();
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
            let task = this.expanded.detail.as_ref()?.task.as_ref()?;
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
        let scroll_to = |cx: &mut VisualTestContext, expanded: bool, x: f32| {
            view.update(cx, |this, cx| {
                let scroll = if expanded {
                    &this.expanded.scroll
                } else {
                    &this.timeline_scroll
                };
                scroll.handle.set_offset(point(px(x), px(0.)));
                cx.notify();
            });
            settle(cx);
        };
        let scrolled = |cx: &VisualTestContext, expanded: bool| {
            view.read_with(cx, |this, _| {
                let scroll = if expanded {
                    &this.expanded.scroll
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

    #[gpui_kit::test]
    fn a_clicked_alert_is_not_opened_behind_the_dialogs(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let config = source(dir.path());
        add(&config, &["alerted"]);
        let (view, cx) = timeline_window(config, cx);
        let uuid = view.read_with(cx, |this, _| {
            this.state.tasks.keys().next().unwrap().clone()
        });
        let open_dialogs = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| view.update(cx, |this, cx| this.expand_timeline(window, cx)));
            settle(cx);
            cx.update(|window, cx| view.update(cx, |this, cx| this.show_task(&uuid, window, cx)));
            settle(cx);
        };
        let alerted = |cx: &mut VisualTestContext, target: Target| {
            cx.update(|window, cx| {
                view.update(cx, |this, cx| this.open_alerted(target, window, cx))
            });
            settle(cx);
            assert!(!dialog_open(cx));
            view.read_with(cx, |this, _| {
                assert!(!this.expanded.open);
                assert!(this.expanded.detail.is_none());
            });
        };

        open_dialogs(cx);
        alerted(cx, Target::Task(uuid.clone()));
        view.read_with(cx, |this, cx| {
            assert_eq!(this.detailed(cx).unwrap().summary.uuid, uuid);
        });

        open_dialogs(cx);
        alerted(cx, Target::Several);
        view.read_with(cx, |this, _| assert!(this.bell_open));
    }

    #[gpui_kit::test]
    fn a_completed_task_with_an_unseen_change_shows_until_it_is_left(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let config = source(dir.path());
        add(&config, &["open"]);
        add(&config, &["project:home.garden", "+next", "changed"]);
        add(&config, &["project:old", "quiet"]);
        let task = |args: &[&str]| {
            let mut task = Command::new(&config.local_task);
            assert!(task.args(args).status().unwrap().success());
        };
        task(&["description:quiet", "done"]);
        let (view, cx) = timeline_window(config.clone(), cx);
        let uuid = |cx: &VisualTestContext, title: &str| {
            view.read_with(cx, |this, _| {
                let mut tasks = this.state.tasks.iter();
                let task = tasks.find(|(_, task)| task.title == title);
                task.unwrap().0.clone()
            })
        };
        let (open, changed, quiet) = (uuid(cx, "open"), uuid(cx, "changed"), uuid(cx, "quiet"));
        let complete = |cx: &mut VisualTestContext| {
            task(&["description:changed", "done"]);
            view.update(cx, |this, cx| this.load(cx));
            settle(cx);
        };
        let rows = |cx: &VisualTestContext| {
            view.read_with(cx, |this, cx| {
                let mut rows: Vec<String> = this
                    .table
                    .read(cx)
                    .delegate()
                    .tasks
                    .iter()
                    .map(|task| task.description.clone())
                    .collect();
                rows.sort();
                rows
            })
        };
        let click = |cx: &mut VisualTestContext, uuid: &str| {
            cx.update(|window, cx| view.update(cx, |this, cx| this.open(uuid, window, cx)));
            settle(cx);
        };

        complete(cx);
        assert_eq!(rows(cx), ["changed", "open"]);
        view.read_with(cx, |this, _| {
            let listed = |name: &str| (name.to_owned(), 1);
            assert_eq!(this.projects, [listed("home"), listed("home.garden")]);
            assert_eq!(this.tags, [listed("next")]);
        });

        // Seen, but it stays while the detail panel shows it.
        click(cx, &changed);
        view.read_with(cx, |this, cx| {
            assert!(this.unseen.is_empty());
            assert_eq!(this.detailed(cx).unwrap().summary.uuid, changed);
        });
        assert_eq!(rows(cx), ["changed", "open"]);

        click(cx, &open);
        assert_eq!(rows(cx), ["open"]);
        view.read_with(cx, |this, _| assert!(this.projects.is_empty()));

        // Opening a hidden one brings only that one, and closing the panel hides it again.
        click(cx, &quiet);
        assert_eq!(rows(cx), ["open", "quiet"]);
        view.read_with(cx, |this, cx| {
            assert!(this.filter.hide_completed);
            assert_eq!(this.detailed(cx).unwrap().summary.uuid, quiet);
        });
        view.update(cx, |this, cx| {
            this.detail = crate::detail::View::Closed;
            cx.notify();
        });
        settle(cx);
        assert_eq!(rows(cx), ["open"]);
    }

    #[gpui_kit::test]
    fn today_keeps_the_rows_in_view(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let config = source(dir.path());
        for i in 0..40 {
            add(&config, &[&format!("task {i}")]);
        }
        let (view, cx) = timeline_window(config, cx);
        let offset = |cx: &VisualTestContext| {
            view.read_with(cx, |this, _| this.timeline_scroll.handle.offset())
        };
        let at_now = offset(cx).x;
        view.update(cx, |this, cx| {
            let scrolled = point(at_now - px(100.), px(-56.));
            this.timeline_scroll.handle.set_offset(scrolled);
            cx.notify();
        });
        settle(cx);
        view.update(cx, |this, cx| this.show_today(cx));
        settle(cx);
        assert_eq!(offset(cx), point(at_now, px(-56.)));
    }

    #[gpui_kit::test]
    fn a_failed_read_shows_in_the_detail_dialog(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let config = source(dir.path());
        add(&config, &["blocker"]);
        add(&config, &["depends:1", "blocked"]);
        let (view, cx) = timeline_window(config, cx);
        let uuid = |title: &str| {
            view.read_with(cx, |this, _| {
                let mut tasks = this.state.tasks.iter();
                let task = tasks.find(|(_, task)| task.title == title);
                task.unwrap().0.clone()
            })
        };
        let (blocker, blocked) = (uuid("blocker"), uuid("blocked"));
        cx.update(|window, cx| view.update(cx, |this, cx| this.expand_timeline(window, cx)));
        settle(cx);
        cx.update(|window, cx| view.update(cx, |this, cx| this.show_task(&blocked, window, cx)));
        settle(cx);

        fs::write(dir.path().join("broken"), "").unwrap();
        view.update(cx, |this, cx| {
            this.follow_in_dialog(&blocked, "blocked", &blocker, cx)
        });
        settle(cx);
        assert_eq!(shown(&view, cx), None);
        view.read_with(cx, |this, _| {
            assert!(this.expanded.detail.as_ref().unwrap().error.is_some());
            assert!(this.page_error.is_none());
        });

        // The way back stays.
        fs::remove_file(dir.path().join("broken")).unwrap();
        view.update(cx, |this, cx| this.back_in_dialog(cx));
        settle(cx);
        assert_eq!(shown(&view, cx), Some(blocked.clone()));
        view.read_with(cx, |this, _| {
            assert!(this.expanded.detail.as_ref().unwrap().error.is_none());
        });
    }
}
