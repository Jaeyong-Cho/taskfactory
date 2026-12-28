//! The Token Light colors, and which of them a Task's row is drawn in.

use std::rc::Rc;
use std::time::Duration;

use chrono::{DateTime, Local, TimeDelta};
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, Theme, ThemeConfig, ThemeMode, h_flex,
    progress::ProgressCircle, tag::Tag,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::language::tr;
use taskfactory::refresh::Task;

/// The palette is Token's light one: <https://github.com/ThorstenRhau/token>.
const TOKEN_LIGHT: &str = include_str!("token-light.json");

pub fn init(cx: &mut App) {
    let config: ThemeConfig =
        serde_json::from_str(TOKEN_LIGHT).expect("token-light.json is a theme");
    Theme::global_mut(cx).light_theme = Rc::new(config);
    Theme::change(ThemeMode::Light, None, cx);
}

/// What can color a row, the strongest first: Taskwarrior's `rule.precedence.color`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rule {
    Completed,
    Active,
    Next,
    Overdue,
    Scheduled,
    DueToday,
    Due,
    Blocked,
    High,
    Medium,
    Low,
}

/// The first rule that holds for the Task. Unlike Taskwarrior, the weaker ones add nothing.
fn rule(task: &Task, now: DateTime<Local>) -> Option<Rule> {
    if task.summary.completed() {
        Some(Rule::Completed)
    } else if task.summary.active() {
        Some(Rule::Active)
    } else if task.summary.tags.iter().any(|tag| tag == "next") {
        Some(Rule::Next)
    } else if task.due.is_some_and(|due| due < now) {
        Some(Rule::Overdue)
    } else if task.scheduled.is_some_and(|scheduled| scheduled < now) {
        Some(Rule::Scheduled)
    } else if task
        .due
        .is_some_and(|due| due.date_naive() == now.date_naive())
    {
        Some(Rule::DueToday)
    } else if task.due.is_some_and(|due| due <= now + TimeDelta::days(7)) {
        Some(Rule::Due)
    } else if task.blocked {
        Some(Rule::Blocked)
    } else {
        match task.priority.as_str() {
            "H" => Some(Rule::High),
            "M" => Some(Rule::Medium),
            "L" => Some(Rule::Low),
            _ => None,
        }
    }
}

/// Draws a row in the colors of its Task's rule; a row with none keeps the table's.
pub fn style_row(row: Stateful<Div>, task: &Task, cx: &App) -> Stateful<Div> {
    let Some(rule) = rule(task, Local::now()) else {
        return row;
    };
    let theme = cx.theme();
    // Token's diagnostic backgrounds, which the component theme has no color for.
    let warn: Hsla = rgb(0xf0e7cd).into();
    let error: Hsla = rgb(0xffdada).into();
    let (text, background, bold) = match rule {
        Rule::Completed => (theme.muted_foreground, None, false),
        Rule::Active => (theme.primary, Some(warn), true),
        Rule::Next => (theme.primary, None, false),
        Rule::Overdue => (theme.red, Some(error), true),
        Rule::Scheduled => (theme.blue, None, false),
        Rule::DueToday => (theme.yellow, Some(warn), true),
        Rule::Due => (theme.yellow, None, false),
        Rule::Blocked => (theme.muted_foreground, Some(theme.muted), false),
        Rule::High => (theme.primary, None, true),
        Rule::Medium => (theme.yellow, None, false),
        Rule::Low => (theme.green, None, false),
    };
    let row = row.text_color(text);
    let row = match background {
        Some(background) => row.bg(background),
        None => row,
    };
    if bold {
        row.font_weight(FontWeight::BOLD)
    } else {
        row
    }
}

const BADGE_COLORS: usize = 6;

/// Picks a badge's color by a name. The hash is our own, so the color stays the same in every build.
fn badge_color(name: &str) -> usize {
    let hash = name.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(byte.into())
    });
    hash as usize % BADGE_COLORS
}

/// The name of a tag or a project in a color of its own.
#[derive(IntoElement)]
pub struct Badge {
    name: SharedString,
    color: usize,
}

impl Badge {
    pub fn tag(tag: &str) -> Self {
        Self {
            name: tag.to_owned().into(),
            color: badge_color(tag),
        }
    }

    /// Subprojects take the color of their top-level project. A Task without a project has no badge.
    pub fn project(project: &str) -> Option<Self> {
        let top = project.split('.').next().filter(|top| !top.is_empty())?;
        Some(Self {
            name: project.to_owned().into(),
            color: badge_color(top),
        })
    }
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors: [Hsla; BADGE_COLORS] = [
            theme.red,
            theme.green,
            theme.blue,
            theme.yellow,
            theme.magenta,
            theme.cyan,
        ];
        let color = colors[self.color];
        Tag::custom(color.opacity(0.12), color, color.opacity(0.3))
            .small()
            .max_w_full()
            .flex_shrink_0()
            .child(div().min_w_0().truncate().child(self.name))
    }
}

/// The state circle's colors for a completed, an active and an idle Task; the statistics draw bars in them.
/// Token's `bright_blue`, `gsign_add` and `gsign_untracked`, which the component theme has no color for.
pub const COMPLETED: u32 = 0x40678a;
pub const ACTIVE: u32 = 0x23831e;
pub const IDLE: u32 = 0xa5a29b;

/// The created Tasks in the statistics, in Token's `red`.
pub const CREATED: u32 = 0xad5253;

/// Whether the Task is completed, active, blocked, both of these or none, as a colored circle.
/// The ring shows how many dependencies are finished, full without any. An active Task has a rotating arc of the same size instead.
/// Beside it stand the finished and all dependencies in numbers, if there are any.
pub fn state_circle(task: &Task) -> impl IntoElement {
    // Brighter than Token's text colors, which are too dark to tell apart in a circle.
    let color = match (task.summary.active(), task.blocked) {
        _ if task.summary.completed() => rgb(COMPLETED),
        (false, true) => rgb(0xe5484d),
        (true, true) => rgb(0xeab308),
        (true, false) => rgb(ACTIVE),
        (false, false) => rgb(IDLE),
    };
    let progress = task.progress();
    h_flex()
        .h_full()
        .gap_1()
        .child(
            ProgressCircle::new(SharedString::from(format!(
                "progress-{}",
                task.summary.uuid
            )))
            .color(Hsla::from(color))
            .loading(task.summary.active())
            .value(progress.map_or(100., |(done, total)| done as f32 / total as f32 * 100.))
            .size_4(),
        )
        .children(progress.map(|(done, total)| format!("{done}/{total}")))
}

/// The app's icon. While something loads, the gear turns around the helmet, which stays upright.
pub fn app_icon(loading: bool, cx: &App) -> impl IntoElement {
    let turn = TimedTransformation::rotation(Duration::from_secs(3), Transformation::default());
    div()
        .id("app-icon")
        .when(loading, |icon| {
            icon.role(Role::ProgressIndicator)
                .aria_label(tr("Loading", "불러오는 중"))
        })
        .relative()
        .flex_shrink_0()
        .size_5()
        .child(
            svg()
                .data(include_bytes!("../assets/gear.svg"))
                .size_full()
                .text_color(cx.theme().foreground)
                .when(loading, |gear| gear.with_timed_transformation(turn)),
        )
        .child(
            svg()
                .data(include_bytes!("../assets/helmet.svg"))
                .absolute()
                .inset_0()
                .size_full()
                .text_color(cx.theme().background),
        )
}

/// Marks what holds an Unseen Change.
pub fn red_dot(cx: &App) -> Div {
    div().size(px(6.)).rounded_full().bg(cx.theme().red)
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Local, TimeDelta, TimeZone as _, Utc};
    use gpui_kit::component::{ThemeConfig, try_parse_color};
    use serde_json::{Value, json};
    use taskfactory::refresh::Task;

    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::{Badge, Rule, TOKEN_LIGHT, badge_color, rule};

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2027, 1, 15, 12, 0, 0).unwrap()
    }

    /// A time so many hours from `now`, as Taskwarrior exports it.
    fn hours(from_now: i64) -> String {
        (now() + TimeDelta::hours(from_now))
            .with_timezone(&Utc)
            .format("%Y%m%dT%H%M%SZ")
            .to_string()
    }

    fn task(fields: Value, blocked: bool) -> Task {
        let mut json = json!({
            "uuid": "u", "description": "d", "status": "pending", "urgency": 0.0,
        });
        json.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let mut task: Task = serde_json::from_value(json).unwrap();
        task.blocked = blocked;
        task
    }

    #[test]
    fn a_row_takes_the_first_rule_that_holds() {
        use Rule::*;
        let cases = [
            (json!({}), false, None),
            (
                json!({"status": "completed", "due": hours(-1), "priority": "H"}),
                false,
                Some(Completed),
            ),
            (json!({"start": hours(-1)}), false, Some(Active)),
            (json!({"tags": ["next"]}), false, Some(Next)),
            (json!({"due": hours(-1)}), false, Some(Overdue)),
            (json!({"scheduled": hours(-1)}), false, Some(Scheduled)),
            (json!({"scheduled": hours(48)}), false, None),
            (json!({"due": hours(3)}), false, Some(DueToday)),
            (json!({"due": hours(72)}), false, Some(Due)),
            (json!({"due": hours(30 * 24)}), false, None),
            (json!({}), true, Some(Blocked)),
            (json!({"priority": "H"}), false, Some(High)),
            (json!({"priority": "M"}), false, Some(Medium)),
            (json!({"priority": "L"}), false, Some(Low)),
            (
                json!({"start": hours(-1), "due": hours(-1)}),
                false,
                Some(Active),
            ),
            (
                json!({"tags": ["next"], "due": hours(-1)}),
                false,
                Some(Next),
            ),
            (
                json!({"due": hours(-1), "scheduled": hours(-2)}),
                false,
                Some(Overdue),
            ),
            (json!({"due": hours(72), "priority": "H"}), false, Some(Due)),
            (json!({"priority": "H"}), true, Some(Blocked)),
        ];
        for (fields, blocked, expected) in cases {
            let actual = rule(&task(fields.clone(), blocked), now());
            assert_eq!(actual, expected, "{fields}, blocked: {blocked}");
        }
    }

    #[test]
    fn subprojects_share_the_color_of_their_top_level_project() {
        let color = |project| Badge::project(project).map(|badge| badge.color);
        assert_eq!(color("home.garden.shed"), color("home"));
        assert_ne!(color("home"), color("work"));
        assert_eq!(color(""), None);
    }

    #[test]
    fn the_common_tags_have_colors_of_their_own() {
        let colors = ["ticket", "spec", "ready-for-agent", "ready-for-human"].map(badge_color);
        let distinct: std::collections::HashSet<_> = colors.iter().collect();
        assert_eq!(distinct.len(), colors.len(), "{colors:?}");
    }

    /// The component library drops a key it does not know, or a color it cannot read, in silence.
    #[test]
    fn every_color_of_the_theme_is_read() {
        let file: Value = serde_json::from_str(TOKEN_LIGHT).unwrap();
        let config: ThemeConfig = serde_json::from_str(TOKEN_LIGHT).unwrap();
        let read = serde_json::to_value(config).unwrap();
        for (key, color) in file["colors"].as_object().unwrap() {
            assert_eq!(&read["colors"][key], color, "{key}");
            assert!(try_parse_color(color.as_str().unwrap()).is_ok(), "{key}");
        }
    }
}
