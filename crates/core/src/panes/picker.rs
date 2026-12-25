//! Words shown when a system file dialog could not open.

#[derive(Clone, Copy)]
pub enum Kind {
    Folder,
    File,
    Save,
}

const MISSING_PORTAL: &str = "no XDG desktop portal FileChooser is available";

impl Kind {
    pub fn is_notice(self, words: &str) -> bool {
        [unavailable(self, ""), unavailable(self, MISSING_PORTAL)].contains(&words)
    }
}

pub fn unavailable(kind: Kind, error: &str) -> &'static str {
    let portal_missing = error.contains(MISSING_PORTAL);
    macro_rules! words {
        ($first:literal) => {
            if portal_missing {
                concat!($first, " This desktop has none: install xdg-desktop-portal and the package for your desktop, such as xdg-desktop-portal-gtk, then open Alfonso again.")
            } else {
                concat!($first, " Try again.")
            }
        };
    }
    match kind {
        Kind::Folder => words!("The folder picker couldn’t open."),
        Kind::File => words!("The file picker couldn’t open."),
        Kind::Save => words!("The save window couldn’t open, so nothing was saved."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_error_words_name_the_window_and_missing_portal() {
        assert_eq!(
            unavailable(Kind::Folder, "other error"),
            "The folder picker couldn’t open. Try again."
        );
        assert_eq!(
            unavailable(Kind::File, "other error"),
            "The file picker couldn’t open. Try again."
        );
        assert_eq!(
            unavailable(Kind::Save, "other error"),
            "The save window couldn’t open, so nothing was saved. Try again."
        );
        assert_eq!(
            unavailable(
                Kind::File,
                "File chooser: no XDG desktop portal FileChooser is available"
            ),
            "The file picker couldn’t open. This desktop has none: install xdg-desktop-portal and the package for your desktop, such as xdg-desktop-portal-gtk, then open Alfonso again."
        );
    }
}
