//! The panel over the app that shows an attachment.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Editor, EditorState},
};
use gpui_kit::*;
use taskfactory::annotation::linked_path;
use taskfactory::language::tr;
use taskfactory::preview::Preview;
use taskfactory::refresh::Config;

use crate::{Taskfactory, detail};

/// Opens the panel on a file of this computer, a copy of the one at `path` on the computer of the
/// Source that `config` leads to.
pub fn open(
    file: PathBuf,
    preview: Preview,
    path: String,
    config: Config,
    window: &mut Window,
    cx: &mut Context<Taskfactory>,
) {
    let this = cx.weak_entity();
    let name = SharedString::from(
        file.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    );
    // The text to show rendered, of a Markdown file.
    let markdown = match &preview {
        Preview::Markdown(text) => Some(SharedString::from(text)),
        _ => None,
    };
    // Whether a Markdown file shows its source instead.
    let source = Rc::new(Cell::new(false));
    // `None` for an image. Made here, since the dialog is built anew each time it is drawn.
    let editor = match preview {
        Preview::Image => {
            // The file may have changed since it was last drawn.
            cx.remove_asset::<ImgResourceLoader>(&file.clone().into());
            None
        }
        Preview::Text(text) | Preview::Markdown(text) => {
            let extension = file
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            Some(cx.new(|cx| {
                EditorState::new(window, cx)
                    .language(extension)
                    .soft_wrap(true)
                    .default_value(text)
            }))
        }
    };
    window.open_dialog(cx, move |dialog, window, _| {
        let viewport = window.viewport_size();
        let (width, height) = (viewport.width * 0.85, viewport.height * 0.75);
        let external = file.clone();
        let shows_source = source.get();
        let toggle = markdown.is_some().then(|| {
            let source = source.clone();
            Button::new("toggle-attachment-source")
                .ghost()
                .xsmall()
                .relative()
                .top(px(-6.))
                .icon(if shows_source {
                    IconName::BookOpen
                } else {
                    IconName::Code
                })
                .tooltip(if shows_source {
                    tr("Show rendered", "렌더링해서 보기")
                } else {
                    tr("Show the source", "원문 보기")
                })
                .on_click(move |_, window, _| {
                    source.set(!shows_source);
                    window.refresh();
                })
        });
        let title = h_flex()
            .gap_2()
            // Clear of the close button of the dialog.
            .pr_6()
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .children(toggle)
            .child(
                Button::new("open-attachment")
                    .ghost()
                    .xsmall()
                    // Level with the close button, which sits above the middle of the title.
                    .relative()
                    .top(px(-6.))
                    .icon(IconName::ExternalLink)
                    .tooltip(tr("Open in the default app", "기본 앱으로 열기"))
                    .on_click(move |_, _, cx| cx.open_with_system(&external)),
            );
        let content = match &editor {
            _ if let Some(text) = markdown.as_ref().filter(|_| !shows_source) => {
                let document = path.clone();
                detail::markdown_view(
                    SharedString::from(format!("attachment-{path}")),
                    text.clone(),
                    config.clone(),
                    this.clone(),
                    move |target| linked_path(&document, target),
                )
                .scrollable(true)
                // Clear of the scrollbar.
                .pr_4()
                .into_any_element()
            }
            Some(editor) => Editor::new(editor)
                .readonly(true)
                .h(relative(1.))
                .into_any_element(),
            None => img(file.clone())
                // Without one, an animation stays on its first frame.
                .id("attachment")
                .size_full()
                // That of the panel. With that of the image, a tall one would outgrow the panel.
                .aspect_ratio(width / height)
                .object_fit(ObjectFit::ScaleDown)
                .with_fallback(|| {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(tr(
                            "The image cannot be shown.",
                            "이미지를 표시할 수 없습니다.",
                        ))
                        .into_any_element()
                })
                .into_any_element(),
        };
        dialog
            .w(width)
            .title(title)
            .child(div().h(height).child(content))
    });
}
