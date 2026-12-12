use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::material_icons;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons!(
    "addon", "arrow-left", "arrow-right", "book", "chevron-down", "chevron-left", "chevron-right",
    "chevron-up", "close", "contrast", "dots", "download", "file", "file-bib", "file-default",
    "file-markdown", "file-md", "file-plus", "file-tex", "file-toml", "file-txt", "file-typ", "folder",
    "folder-plus", "git-branch", "help", "home", "image", "layout", "link", "log", "math", "minus",
    "outline", "pencil", "people", "plus", "position", "puzzle", "quote", "redo", "refresh", "settings", "sigma", "slide", "table", "undo", "upload", "vim",
    "check", "check-circle", "code", "grid", "list", "play", "wrench", "paperclip", "binder-clip",
    "item-article", "item-chapter", "item-thesis", "item-paper", "item-web", "item-data", "item-attachment", "item-note",
);

/// `name` when it is one of the drawn icons, for names that add-ons send.
pub fn known_icon(name: &str) -> Option<&'static str> {
    ICONS.iter().map(|(path, _)| *path).find(|path| path.strip_prefix("icons/").and_then(|rest| rest.strip_suffix(".svg")) == Some(name)).map(|path| &path[6..path.len() - 4])
}

/// iA Writer Quattro for paper mode, under the SIL Open Font License, see `assets/fonts/LICENSE.md`.
#[cfg(target_os = "macos")]
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/iAWriterQuattroS-Regular.ttf"),
    include_bytes!("../assets/fonts/iAWriterQuattroS-Italic.ttf"),
    include_bytes!("../assets/fonts/iAWriterQuattroS-Bold.ttf"),
    include_bytes!("../assets/fonts/iAWriterQuattroS-BoldItalic.ttf"),
];

/// Elsewhere also DejaVu Sans Mono, which Menlo on the Mac is drawn from, so
/// that code looks the same; see `assets/fonts/DejaVu-LICENSE.txt`.
#[cfg(not(target_os = "macos"))]
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/iAWriterQuattroS-Regular.ttf"),
    include_bytes!("../assets/fonts/iAWriterQuattroS-Italic.ttf"),
    include_bytes!("../assets/fonts/iAWriterQuattroS-Bold.ttf"),
    include_bytes!("../assets/fonts/iAWriterQuattroS-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/DejaVuSansMono.ttf"),
    include_bytes!("../assets/fonts/DejaVuSansMono-Oblique.ttf"),
    include_bytes!("../assets/fonts/DejaVuSansMono-Bold.ttf"),
    include_bytes!("../assets/fonts/DejaVuSansMono-BoldOblique.ttf"),
];

/// The app icon without its margin, for the setup and the hub.
pub const LOGO: &str = "images/logo.png";
const LOGO_BYTES: &[u8] = include_bytes!("../assets/logo.png");

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // The icon of an add-on, which is the only absolute path asked for:
        // `/Users/...` on the Mac, `C:\Users\...` on Windows.
        if std::path::Path::new(path).is_absolute() {
            return Ok(std::fs::read(path).ok().map(Cow::Owned));
        }
        if path == LOGO {
            return Ok(Some(Cow::Borrowed(LOGO_BYTES)));
        }
        if path.starts_with(material_icons::INK_PREFIX) {
            return Ok(material_icons::load_inked(path).map(Cow::Owned));
        }
        Ok(ICONS
            .iter()
            .chain(material_icons::ICONS)
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .chain(material_icons::ICONS)
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}
