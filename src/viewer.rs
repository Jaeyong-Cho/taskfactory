//! The panel over the app that shows an attachment.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Editor, EditorState},
};
use gpui_kit::*;
use taskfactory::language::tr;
use taskfactory::preview::Preview;

/// Opens the panel on a file of this computer.
pub fn open(file: PathBuf, preview: Preview, window: &mut Window, cx: &mut App) {
    let name = SharedString::from(
        file.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    );
    // `None` for an image. Made here, since the dialog is built anew each time it is drawn.
    let editor = match preview {
        Preview::Image => {
            // The file may have changed since it was last drawn.
            cx.remove_asset::<ImgResourceLoader>(&file.clone().into());
            None
        }
        Preview::Text(text) => {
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
        let title = h_flex()
            .gap_2()
            // Clear of the close button of the dialog.
            .pr_6()
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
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
