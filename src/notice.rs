//! What the window says when something fails: the problem, its remedy, and the raw detail on
//! request.

use crate::{Taskfactory, Update};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use taskfactory::language::tr;
use taskfactory::refresh::ErrorKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Of a refresh, page, search or file.
    Read,
    Update,
    /// Of `task` on the `PATH`.
    Install,
}

impl Taskfactory {
    /// Why the Tasks, a page of them or a file could not be read. Takes the middle of the window
    /// while there are no Tasks to show below it.
    pub fn error_notice(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let error = self.state.error.as_ref().or(self.page_error.as_ref())?;
        let (problem, remedy) = error.explained();
        let read_at = self.state.refreshed_at.map(|at| {
            format!(
                "{}: {}",
                tr("Last refreshed", "마지막 갱신"),
                at.format("%Y-%m-%d %H:%M:%S")
            )
        });
        let setup = self.state.setup.clone().map(|setup| {
            Button::new("setup")
                .primary()
                .small()
                .label(if setup.installs() {
                    tr("Install Taskwarrior", "Taskwarrior 설치")
                } else {
                    tr("Set up Taskwarrior", "Taskwarrior 설정")
                })
                .on_click(cx.listener(move |this, _, _, cx| this.set_up(setup.clone(), cx)))
        });
        // A refresh does not open the file again.
        let retry = (error.kind != ErrorKind::File).then(|| {
            Button::new("retry")
                .small()
                .icon(IconName::RefreshCw)
                .label(tr("Try again", "다시 시도"))
                .loading(self.refresh_load.is_some())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.search_changed(cx);
                    this.load(cx);
                }))
        });
        let notice = self
            .notice(Kind::Read, problem, remedy, error.detail(), cx)
            .children(
                read_at.map(|read_at| div().text_color(cx.theme().muted_foreground).child(read_at)),
            )
            .children(
                self.setup_error
                    .clone()
                    .map(|said| div().text_color(cx.theme().danger).child(said)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .children(setup)
                    .children(retry)
                    .child(self.fold(Kind::Read, cx)),
            );
        Some(if self.state.refreshed_at.is_some() {
            notice.into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .child(notice.max_w(px(560.)))
                .into_any_element()
        })
    }

    /// Why the newer release could not be installed.
    pub fn update_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let Update::Available(_, Some(error)) = &self.update else {
            return None;
        };
        let remedy = tr(
            "Check the network connection, then press the update button again.",
            "네트워크 연결을 확인한 뒤 업데이트 버튼을 다시 누르세요.",
        );
        let notice = self.notice(
            Kind::Update,
            tr(
                "The update could not be installed.",
                "업데이트를 설치하지 못했습니다.",
            ),
            remedy,
            error,
            cx,
        );
        Some(notice.child(h_flex().child(self.fold(Kind::Update, cx))))
    }

    /// Why `task` could not be installed for the terminals of this computer.
    pub fn install_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let error = self.install_error.as_ref()?;
        let notice = self.notice(
            Kind::Install,
            tr(
                "The task command for the terminal could not be installed.",
                "터미널에서 쓸 task 명령을 설치하지 못했습니다.",
            ),
            tr(
                "The app works without it. Check the network connection, then try again.",
                "앱은 그대로 쓸 수 있습니다. 네트워크 연결을 확인한 뒤 다시 시도하세요.",
            ),
            error,
            cx,
        );
        let retry = Button::new("retry-install")
            .small()
            .icon(IconName::RefreshCw)
            .label(tr("Try again", "다시 시도"))
            .on_click(cx.listener(|this, _, _, cx| this.install_task(cx)));
        Some(
            notice.child(
                h_flex()
                    .gap_2()
                    .child(retry)
                    .child(self.fold(Kind::Install, cx)),
            ),
        )
    }

    fn notice(
        &self,
        kind: Kind,
        problem: &'static str,
        remedy: &'static str,
        detail: &str,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        v_flex()
            .w_full()
            .gap_2()
            .p_3()
            .text_sm()
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .child(
                h_flex()
                    .gap_2()
                    .child(Icon::new(IconName::TriangleAlert).text_color(theme.danger))
                    .child(div().flex_1().min_w_0().font_semibold().child(problem)),
            )
            .child(remedy)
            .when(self.explained == Some(kind), |notice| {
                notice.child(
                    div()
                        .id("detail")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded(theme.radius)
                        .bg(theme.muted)
                        .text_color(theme.muted_foreground)
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .child(detail.to_owned()),
                )
            })
    }

    /// The button that shows or hides the detail of a notice.
    fn fold(&self, kind: Kind, cx: &Context<Self>) -> Button {
        let shown = self.explained == Some(kind);
        Button::new(match kind {
            Kind::Read => "read-detail",
            Kind::Update => "update-detail",
            Kind::Install => "install-detail",
        })
        .ghost()
        .small()
        .label(if shown {
            tr("Hide details", "접기")
        } else {
            tr("Show details", "자세히")
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.explained = (!shown).then_some(kind);
            cx.notify();
        }))
    }
}
