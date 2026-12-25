use super::{Node, Reach, SavedView, kind};

/// The heading over the templates a new page can start from.
pub const TEMPLATE_PROMPT: &str = "Start the new page from…";

/// The small dialog's heading.
pub const RENAME_TITLE: &str = "Rename the page";
/// The rename field's label.
pub const RENAME_FIELD: &str = "Page name";
/// The button that keeps the title typed in the rename dialog.
pub const RENAME_BUTTON: &str = "Rename";

/// Why a window cannot close its last page.
pub const LAST_PAGE_NOTICE: &str = "A window keeps at least one page.";

/// Confirms a page closed and says how to open it again.
pub fn closed_notice(title: &str, key: &str) -> String {
    format!("Closed {title}. {key} opens it again.")
}

/// What the page rules need to know about a view, whether or not it is drawn.
pub trait PageInfo {
    /// The view's stable name in the saved file and in window history.
    fn id(&self) -> &str;
    /// What the window calls the view.
    fn title(&self) -> &str;
    /// Whether this view is a page in the title bar, rather than a place.
    fn is_page(&self) -> bool;
}

impl PageInfo for SavedView {
    fn id(&self) -> &str {
        &self.id
    }
    fn title(&self) -> &str {
        self.title()
    }
    fn is_page(&self) -> bool {
        self.reach() == Some(Reach::Tab)
    }
}

/// The ids of the pages, in tab order.
pub fn page_ids(views: &[impl PageInfo]) -> Vec<String> {
    views
        .iter()
        .filter(|v| v.is_page())
        .map(|v| v.id().to_string())
        .collect()
}

pub(super) fn page_number(id: &str) -> Option<u64> {
    id.strip_prefix("page-")?.parse().ok()
}

/// `base`, or `base 2`, `base 3` and on, whichever no page is called.
pub fn unique_title(views: &[impl PageInfo], base: &str) -> String {
    let taken = |title: &str| views.iter().any(|v| v.is_page() && v.title() == title);
    (1..)
        .map(|n| match n {
            1 => base.to_string(),
            n => format!("{base} {n}"),
        })
        .find(|title| !taken(title))
        .expect("some number is free")
}

pub(super) fn make_page(
    views: &[impl PageInfo],
    template: &str,
    id: impl FnOnce() -> String,
) -> Option<SavedView> {
    let (template, default, Reach::Tab) = kind(template)? else {
        return None;
    };
    let name = super::template_title(template);
    let mut root = default();
    root.prepare_template();
    Some(SavedView {
        id: id(),
        title: Some(unique_title(views, name)),
        template: Some(template.to_string()),
        root,
        customized: false,
        locked: false,
    })
}

/// Puts a page at tab position `at`, or just after the page showing, and shows it.
/// When a place shows, a new page goes after the last page.
pub(super) fn insert_page<T: PageInfo>(
    views: &mut Vec<T>,
    active: &mut usize,
    page: T,
    at: Option<usize>,
) {
    // Pages come before places, so a page's tab position is its index.
    let pages = views.iter().filter(|v| v.is_page()).count();
    let at = match at {
        Some(at) => at.min(pages),
        None if views[*active].is_page() => *active + 1,
        None => pages,
    };
    views.insert(at, page);
    *active = at;
}

/// The title to keep when renaming, unless it is blank, unchanged, or not for a page.
pub fn renamed_title<'a>(view: &impl PageInfo, title: &'a str) -> Option<&'a str> {
    let title = title.trim();
    (view.is_page() && !title.is_empty() && view.title() != title).then_some(title)
}

/// Moves a page between tab positions, keeping the view that already shows.
pub(super) fn move_page_to<T: PageInfo>(
    views: &mut Vec<T>,
    active: &mut usize,
    from: usize,
    to: usize,
) -> bool {
    let pages = views.iter().filter(|v| v.is_page()).count();
    if from == to || from >= pages || to >= pages {
        return false;
    }
    let showing = views[*active].id().to_string();
    let page = views.remove(from);
    views.insert(to, page);
    *active = views.iter().position(|v| v.id() == showing).unwrap_or(to);
    true
}

/// Where a window goes when `gone` closes: the nearest page before it that
/// is still open, else the nearest after it, else the first view.
pub fn neighbour(views: &[impl PageInfo], had: &[String], gone: &str) -> usize {
    let open = |id: &String| views.iter().position(|v| v.id() == *id);
    let Some(at) = had.iter().position(|id| id == gone) else {
        return 0;
    };
    had[..at]
        .iter()
        .rev()
        .chain(&had[at + 1..])
        .find_map(open)
        .unwrap_or(0)
}

/// What happened when the window tried to close its view.
pub enum ClosePage<T> {
    /// The view showing was a place, not a page.
    NotPage,
    /// The last open page stays.
    Last,
    /// The page that closed and the tab position it left.
    Closed(T, usize),
}

/// Closes the page showing and moves to its neighbour, unless it is the last.
pub(super) fn close_page<T: PageInfo>(views: &mut Vec<T>, active: &mut usize) -> ClosePage<T> {
    if !views[*active].is_page() {
        return ClosePage::NotPage;
    }
    let had = page_ids(views);
    if had.len() <= 1 {
        return ClosePage::Last;
    }
    let at = *active;
    let closed = views.remove(at);
    *active = neighbour(views, &had, closed.id());
    ClosePage::Closed(closed, at)
}

/// How many closed pages can be opened again.
pub(super) const CLOSED_KEPT: usize = 10;

/// Puts the template's panes and sizes back, filling its groups from `candidates` in order.
pub(super) fn reset_page(template: &str, candidates: &[String]) -> Option<Node> {
    let (_, default, _) = kind(template)?;
    let mut root = default();
    root.fill_agents(candidates);
    root.prepare_template();
    Some(root)
}

/// How many changes of a view's panes undo can take back.
pub(super) const UNDO_KEPT: usize = 20;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{Component, Extent, Pages, WindowPages};

    #[test]
    fn a_new_page_follows_the_current_page_or_the_last_tab_from_a_place() {
        let mut pages = Pages::initial(None);
        let new = pages.new_page("Focus", "Focus").unwrap();
        assert_eq!(
            (new.as_str(), pages.get(&new).unwrap().title()),
            ("page-1", "Focus 2")
        );
        assert_eq!(
            page_ids(pages.views()),
            ["Focus", "page-1", "Transcripts", "Fleet"]
        );
        assert!(pages.new_page("Rooms", "Rooms").is_none());
        let next = pages.new_page("Rooms", "Focus").unwrap();
        assert_eq!(
            (next.as_str(), pages.views()[4].title()),
            ("page-2", "Focus 3")
        );
        assert_eq!(pages.views()[4].id, next);
    }

    #[test]
    fn a_copy_keeps_panes_and_sizes_and_renaming_needs_a_new_nonblank_title() {
        let mut pages = Pages::initial(None);
        let custom = Node::pane(29, Component::Board);
        let root = crate::views::column(vec![
            (custom, Extent::Px(120.)),
            (Node::pane(30, Component::Chat), Extent::Fr(2.)),
        ]);
        pages.get_mut("Focus").unwrap().install_root(root, true);
        let mut window: WindowPages = WindowPages::new("Focus".into());
        let copy = pages.duplicate("Focus", &mut window).unwrap();
        let (copy, original) = (pages.get(&copy).unwrap(), pages.get("Focus").unwrap());
        assert_eq!(copy.title(), "Focus copy");
        assert_eq!(copy.root, original.root);
        assert!(copy.customized);
        assert_eq!(renamed_title(copy, "  A name  "), Some("A name"));
        assert_eq!(renamed_title(copy, "  "), None);
        assert_eq!(renamed_title(copy, " Focus copy "), None);
        let place = pages.views().iter().find(|view| !view.is_page()).unwrap();
        assert_eq!(renamed_title(place, "New title"), None);
    }

    #[test]
    fn moving_tabs_keeps_the_view_showing_and_never_moves_a_place() {
        let mut pages = Pages::initial(None);
        let mut window: WindowPages = WindowPages::new("Focus".into());
        let ids = page_ids(pages.views());
        assert!(!pages.reorder("Focus", 0, 1, [(1, &mut window)]));
        assert!(pages.reorder("Focus", 1, 1, [(1, &mut window)]));
        assert_eq!(
            page_ids(pages.views()),
            [ids[1].clone(), ids[0].clone(), ids[2].clone()]
        );
        assert_eq!(window.shown, "Focus");
        let place = pages.views()[ids.len()].id.clone();
        assert!(!pages.reorder(&place, 0, 1, [(1, &mut window)]));
        assert!(!pages.reorder("Focus", ids.len(), 1, [(1, &mut window)]));
        let mut active = ids.len();
        let mut views = pages.views().to_vec();
        assert!(move_page_to(&mut views, &mut active, 0, 2));
        assert_eq!(views[active].id, place, "the place showing stays showing");
    }

    #[test]
    fn the_last_page_stays_and_reopening_keeps_position_and_the_original_id() {
        let mut pages = Pages::initial(None);
        let mut window: WindowPages = WindowPages::new(pages.new_page("Focus", "Blank").unwrap());
        let ClosePage::Closed(page, at) = pages.close("page-1", [(1, &mut window)]) else {
            panic!("a page should close");
        };
        assert_eq!(
            (page.as_str(), at, window.shown.as_str()),
            ("page-1", 1, "Focus")
        );
        assert_eq!(pages.new_page("Focus", "Fleet").unwrap(), "page-2");
        assert_eq!(
            pages.reopen(1, [(1, &mut window)]).as_deref(),
            Some("page-1")
        );
        assert_eq!(
            (window.shown.as_str(), pages.views()[1].title()),
            ("page-1", "Blank")
        );
        for id in ["page-1", "page-2", "Transcripts", "Fleet"] {
            assert!(matches!(
                pages.close(id, [(1, &mut window)]),
                ClosePage::Closed(..)
            ));
        }
        assert!(matches!(
            pages.close("Focus", [(1, &mut window)]),
            ClosePage::Last
        ));
        assert_eq!(window.shown, "Focus");
    }

    #[test]
    fn only_the_ten_most_recent_closes_are_kept() {
        let mut pages = Pages::initial(None);
        let mut window: WindowPages = WindowPages::new("Focus".into());
        let made: Vec<_> = (0..12)
            .map(|_| pages.new_page("Focus", "Blank").unwrap())
            .collect();
        for id in &made {
            assert!(matches!(
                pages.close(id, [(1, &mut window)]),
                ClosePage::Closed(..)
            ));
        }
        let reopened: Vec<_> = std::iter::from_fn(|| pages.reopen(1, [(1, &mut window)])).collect();
        assert_eq!(
            reopened,
            made[2..].iter().rev().cloned().collect::<Vec<_>>()
        );
    }

    #[test]
    fn resetting_a_template_fills_its_groups_in_candidate_order() {
        let candidates = ["c", "a", "b", "b", "d"].map(str::to_string);
        let root = reset_page("Transcripts", &candidates).unwrap();
        let mut prepared = crate::views::transcripts();
        prepared.prepare_template();
        assert_eq!(root.shape(), prepared.shape());
        assert_eq!(
            root.groups()
                .into_iter()
                .map(|(_, a)| a)
                .collect::<Vec<_>>(),
            ["c", "a", "b", "d"]
        );
    }

    #[test]
    fn undo_keeps_twenty_layouts_but_ignores_tab_and_alfonso_picks() {
        let mut pages = Pages::initial(None);
        let page = pages.get_mut("Focus").unwrap();
        let mut history = crate::views::LayoutHistory::default();
        let mut choices = crate::views::PageChoices::default();
        let before = crate::views::LayoutSnapshot::new(page);
        page.edit_root(|root| {
            root.show_tab(4, Component::Artifacts);
            root.fill_agents(&["a".into()]);
        });
        history.record(before, page);
        assert!(!history.can_take(false));
        for ix in 0..25 {
            let before = crate::views::LayoutSnapshot::new(page);
            let root = crate::views::row(vec![(
                Node::pane(100 + ix, Component::Board),
                Extent::Fr(1.),
            )]);
            page.install_root(root, true);
            history.record(before, page);
        }
        for expected in (104..124).rev() {
            assert!(history.take(false, page, &mut choices, |_| true));
            assert_eq!(page.root.panes(), [(expected, Component::Board)]);
        }
        assert!(!history.take(false, page, &mut choices, |_| true));
        assert!(history.take(true, page, &mut choices, |_| true));
        assert_eq!(page.root.panes(), [(105, Component::Board)]);
    }
}
