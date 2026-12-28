//! The title bar settings button, whose menu holds the choices about alerts and the language.

use crate::Taskfactory;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    menu::{DropdownMenu as _, PopupMenuItem},
};
use gpui_kit::*;
use taskfactory::language::tr;
use taskfactory::setup::Platform;

pub fn button(alerts_off: bool, cx: &Context<Taskfactory>) -> Div {
    let this = cx.weak_entity();
    let button = Button::new("settings")
        .ghost()
        .small()
        .icon(IconName::Settings)
        .tooltip(tr("Settings", "설정"))
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let (alerts, language) = (this.clone(), this.clone());
            let menu = menu.item(
                PopupMenuItem::new(tr("System alerts", "시스템 알림"))
                    .checked(!alerts_off)
                    .on_click(move |_, _, cx| {
                        // Fails only once the window is gone.
                        let _ = alerts.update(cx, Taskfactory::toggle_alerts);
                    }),
            );
            let menu = match Platform::current().notification_settings() {
                Some(url) => menu.item(
                    PopupMenuItem::new(tr("Open notification settings", "알림 설정 열기"))
                        .on_click(move |_, _, cx| cx.open_url(url)),
                ),
                None => menu,
            };
            // In the language a click switches to, for whoever cannot read this one.
            menu.separator().item(
                PopupMenuItem::new(tr("한국어로 전환", "Switch to English"))
                    .icon(IconName::Languages)
                    .on_click(move |_, _, cx| {
                        // Fails only once the window is gone.
                        let _ = language.update(cx, Taskfactory::switch_language);
                    }),
            )
        });
    div().occlude().child(button)
}
