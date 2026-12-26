//! The panel that lists the projects and tags to narrow the table to.

use gpui_kit::component::{
    ActiveTheme as _, Collapsible,
    sidebar::{Sidebar, SidebarGroup, SidebarItem, SidebarMenu, SidebarMenuItem},
};
use gpui_kit::*;

use crate::Taskfactory;

/// What the panel stacks: `전체` stands alone, under no heading.
#[derive(Clone)]
enum Section {
    All(Box<SidebarMenu>),
    Group(SidebarGroup<SidebarMenu>),
}

impl Collapsible for Section {
    fn is_collapsed(&self) -> bool {
        false
    }

    fn collapsed(self, _: bool) -> Self {
        self
    }
}

impl SidebarItem for Section {
    fn render(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        match self {
            Self::All(menu) => menu.render(id, window, cx).into_any_element(),
            Self::Group(group) => group.render(id, window, cx).into_any_element(),
        }
    }
}

/// `total` is the number of Tasks under `전체`.
pub fn panel(total: usize, this: &Taskfactory, cx: &Context<Taskfactory>) -> impl IntoElement {
    let filter = &this.filter;
    let all = item("all", "전체", total)
        .active(filter.project.is_none() && filter.tag.is_none())
        .on_click(cx.listener(|this, _, _, cx| {
            this.filter.project = None;
            this.filter.tag = None;
            this.show_rows(cx);
        }));
    let projects = this.projects.iter().map(|(name, count)| {
        let depth = name.matches('.').count();
        let label = name.rsplit('.').next().unwrap_or(name);
        let selected = filter.project.as_ref() == Some(name);
        let name = name.clone();
        item(format!("project:{name}"), label, *count)
            .pl(px(8. + 12. * depth as f32))
            .active(selected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.filter.project = (!selected).then(|| name.clone());
                this.show_rows(cx);
            }))
    });
    let tags = this.tags.iter().map(|(name, count)| {
        let selected = filter.tag.as_ref() == Some(name);
        let name = name.clone();
        item(format!("tag:{name}"), &name, *count)
            .active(selected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.filter.tag = (!selected).then(|| name.clone());
                this.show_rows(cx);
            }))
    });
    let group = |name: &'static str, items: Vec<SidebarMenuItem>| {
        (!items.is_empty()).then(|| {
            Section::Group(SidebarGroup::new(name).child(SidebarMenu::new().children(items)))
        })
    };
    Sidebar::new("sidebar")
        .collapsible(false)
        .w(px(180.))
        .child(Section::All(Box::new(SidebarMenu::new().child(all))))
        .children(group("프로젝트", projects.collect()))
        .children(group("태그", tags.collect()))
}

/// An entry of the panel, with the number of its Tasks at the end.
fn item(id: impl Into<SharedString>, label: &str, count: usize) -> SidebarMenuItem {
    SidebarMenuItem::new(label.to_owned())
        .id(id.into())
        .suffix(move |_, cx| {
            div()
                .text_color(cx.theme().muted_foreground)
                .child(count.to_string())
        })
}
