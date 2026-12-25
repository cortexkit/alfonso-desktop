//! The icon each sign of a chat's row is drawn with.

use alfonso_chat::sign::Sign;
use rune::Icon;

use crate::icons;

/// `sign`'s icon. Every sign is named here, so a new one can't be left
/// without a picture.
pub(crate) fn picture(sign: Sign) -> &'static Icon {
    match sign {
        Sign::AppWindow => &icons::APP_WINDOW,
        Sign::Bell => &icons::BELL,
        Sign::BendRight => &icons::CORNER_DOWN_RIGHT,
        Sign::Board => &icons::KANBAN,
        Sign::Book => &icons::BOOK_OPEN,
        Sign::Bookmark => &icons::BOOKMARK,
        Sign::Braces => &icons::BRACES,
        Sign::FileSearch => &icons::FILE_SEARCH,
        Sign::FileText => &icons::FILE_TEXT,
        Sign::FolderSearch => &icons::FOLDER_SEARCH,
        Sign::Globe => &icons::GLOBE,
        Sign::Hammer => &icons::HAMMER,
        Sign::Keyboard => &icons::KEYBOARD,
        Sign::Messages => &icons::MESSAGES_SQUARE,
        Sign::Monitor => &icons::MONITOR,
        Sign::Outline => &icons::LIST_TREE,
        Sign::Pencil => &icons::PENCIL,
        Sign::People => &icons::USERS,
        Sign::Pointer => &icons::MOUSE_POINTER_CLICK,
        Sign::Question => &icons::CIRCLE_QUESTION_MARK,
        Sign::Search => &icons::SEARCH,
        Sign::Stamp => &icons::STAMP,
        Sign::Telescope => &icons::TELESCOPE,
        Sign::Terminal => &icons::SQUARE_TERMINAL,
        Sign::Timer => &icons::TIMER,
        Sign::Warning => &icons::TRIANGLE_ALERT,
        Sign::Wrench => &icons::WRENCH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sign_has_an_icon_of_its_own() {
        let mut names: Vec<&str> = Sign::ALL
            .iter()
            .map(|sign| {
                let icon = picture(*sign);
                let known = icons::named(icon.name).expect("an icon this app has");
                assert!(std::ptr::eq(known, icon), "{sign:?}");
                icon.name
            })
            .collect();
        assert_eq!(names.len(), 27);
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Sign::ALL.len(), "two signs share an icon");
    }
}
