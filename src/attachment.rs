//! The images that annotations show, read from the Source's computer.

use std::collections::HashSet;
use std::io;
use std::mem;
use std::path::PathBuf;

use gpui_kit::*;
use taskfactory::refresh::{self, Config};

/// A path on the computer of the Source that the `Config` leads to.
type Attachment = (Config, String);

/// Loads where on this computer to read an `Attachment`.
enum Loader {}

impl Asset for Loader {
    type Source = Attachment;
    type Output = Result<PathBuf, refresh::Error>;

    #[expect(
        clippy::manual_async_fn,
        reason = "an `async fn` would borrow the `App`"
    )]
    fn load(
        (config, path): Attachment,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { refresh::file(&config, &path) }
    }
}

/// The images that could not be shown.
#[derive(Default)]
struct Failed(HashSet<Attachment>);

impl Global for Failed {}

/// The image at `path`, loaded in the background and then kept.
pub fn image(config: Config, path: String) -> ImageSource {
    let attachment = (config, path);
    ImageSource::from(move |window: &mut Window, cx: &mut App| {
        let image = match window.use_asset::<Loader>(&attachment, cx)? {
            Ok(file) => window.use_asset::<ImgResourceLoader>(&file.into(), cx)?,
            Err(error) => Err(io::Error::other(error.to_string()).into()),
        };
        if image.is_err() {
            cx.default_global::<Failed>().0.insert(attachment.clone());
        }
        Some(image)
    })
}

/// Has the images that could not be shown load again when they are next drawn.
pub fn retry_failed(cx: &mut App) {
    for attachment in mem::take(&mut cx.default_global::<Failed>().0) {
        if let Some(Ok(file)) = cx.fetch_asset::<Loader>(&attachment) {
            cx.remove_asset::<ImgResourceLoader>(&file.into());
        }
        cx.remove_asset::<Loader>(&attachment);
    }
}
