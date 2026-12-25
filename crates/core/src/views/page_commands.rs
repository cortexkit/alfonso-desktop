/// The actions offered for pages in the title bar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageAction {
    /// Pick the template for a new page.
    New,
    /// Edit the page's title.
    Rename,
    /// Copy the page and its layout.
    Duplicate,
    /// Move the page one tab to the left.
    MoveLeft,
    /// Move the page one tab to the right.
    MoveRight,
    /// Put the page's template layout back.
    Reset,
    /// Lock the page's Alfonsos, so a press on an Alfonso in the rail opens
    /// it on another page rather than changing one of this page's groups.
    Lock,
    /// Let a press in the rail change the page's Alfonsos again.
    Unlock,
    /// Close the page.
    Close,
    /// Open the page closed last again.
    Reopen,
}

impl PageAction {
    /// The actions on the current page in the command list's Views section.
    /// Lock stands for whichever of Lock and Unlock the page takes
    /// ([`Self::on_page`]).
    pub const PAGE_ROWS: [Self; 6] = [
        Self::Rename,
        Self::Duplicate,
        Self::MoveLeft,
        Self::MoveRight,
        Self::Lock,
        Self::Close,
    ];

    /// The groups of actions on a page tab, with separators between groups.
    /// Lock stands for whichever of Lock and Unlock the page takes
    /// ([`Self::on_page`]).
    pub const MENU_GROUPS: [&[Self]; 4] = [
        &[
            Self::Rename,
            Self::Duplicate,
            Self::MoveLeft,
            Self::MoveRight,
            Self::Reset,
        ],
        &[Self::Lock],
        &[Self::New],
        &[Self::Close],
    ];

    /// The action as a page that is `locked` or not offers it: a locked
    /// page offers Unlock where an unlocked one offers Lock.
    pub fn on_page(self, locked: bool) -> Self {
        match self {
            Self::Lock | Self::Unlock if locked => Self::Unlock,
            Self::Lock | Self::Unlock => Self::Lock,
            other => other,
        }
    }

    /// What the command list calls the action for a page named `title`.
    pub fn command_title(self, title: &str) -> String {
        match self {
            Self::New => "New page…".into(),
            Self::Rename => format!("Rename {title}…"),
            Self::Duplicate => format!("Duplicate {title}"),
            Self::MoveLeft => format!("Move {title} left"),
            Self::MoveRight => format!("Move {title} right"),
            Self::Reset => format!("Reset {title} to its default layout"),
            Self::Lock => format!("Lock {title}’s Fonsos"),
            Self::Unlock => format!("Unlock {title}’s Fonsos"),
            Self::Close => format!("Close {title}"),
            Self::Reopen => "Open the page closed last again".into(),
        }
    }

    /// What the tab's short menu calls the action.
    pub fn menu_title(self, title: &str, template: &str) -> String {
        match self {
            Self::Rename => "Rename…".into(),
            Self::Duplicate => "Duplicate".into(),
            Self::MoveLeft => "Move left".into(),
            Self::MoveRight => "Move right".into(),
            Self::Reset => format!("Reset to the {template} layout"),
            Self::Lock => "Lock its Fonsos".into(),
            Self::Unlock => "Unlock its Fonsos".into(),
            _ => self.command_title(title),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PageAction;

    #[test]
    fn the_lock_has_a_group_of_its_own_after_the_page_s_own_commands_and_turns_to_unlock() {
        assert_eq!(PageAction::MENU_GROUPS[1], [PageAction::Lock]);
        assert!(PageAction::MENU_GROUPS[0].contains(&PageAction::Reset));
        assert!(PageAction::PAGE_ROWS.contains(&PageAction::Lock));
        for action in [PageAction::Lock, PageAction::Unlock] {
            assert_eq!(action.on_page(true), PageAction::Unlock);
            assert_eq!(action.on_page(false), PageAction::Lock);
        }
        assert_eq!(PageAction::Rename.on_page(true), PageAction::Rename);
        assert_eq!(
            PageAction::Lock.menu_title("Focus", "Focus"),
            "Lock its Fonsos"
        );
        assert_eq!(
            PageAction::Unlock.command_title("Focus"),
            "Unlock Focus\u{2019}s Fonsos"
        );
    }
}
