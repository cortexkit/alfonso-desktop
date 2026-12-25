//! A page's lock on its Alfonsos. A person who arranged a page around some
//! Alfonsos can lock it, so a press on another Alfonso in the rail no longer
//! changes one of its groups: the Alfonso opens on another page instead,
//! and the window says where.

use super::{Page, PageInfo};

/// The template of the page made when every page with groups is locked:
/// one group, about the Alfonso that was picked.
pub const NEW_PAGE_TEMPLATE: &str = "Focus";

/// Where a press on an Alfonso in the rail shows it, as [`pick_home`]
/// decides. Once the window shows that page, the press is the same as on
/// any page: a group that already shows the Alfonso takes the keyboard,
/// and otherwise the page's focused group takes the Alfonso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickHome {
    /// The page in front takes the press, as it always has.
    Here,
    /// The window shows the page `id` first, and it takes the press.
    Page {
        /// The page that takes the press.
        id: String,
        /// The locked page in front that turned the press away, which the
        /// window's notice names. None when the page in front has no
        /// groups (Fleet, or a place) and the window goes to a page with
        /// groups, as such a press always has.
        locked: Option<String>,
    },
    /// Every page with groups is locked: the window makes a page from
    /// [`NEW_PAGE_TEMPLATE`], titled after the Alfonso and not locked, and
    /// shows it there.
    NewPage,
}

/// Where a press on an Alfonso in the rail goes, for a window showing the
/// page `shown`, which `used` lists with the other pages it has shown, the
/// one shown last first. `front_shows` says whether a group of the page in
/// front, as this window shows it, already shows the Alfonso.
///
/// - A page in front that is not locked takes the press, as does a locked
///   one that already shows the Alfonso: focusing that group changes none
///   of its Alfonsos.
/// - Otherwise a locked page in front sends it to the page with groups
///   this window used last that isn't locked; pages it never showed follow
///   in tab order.
/// - A page in front without groups sends it to the first page with groups
///   in tab order, as it always has, now passing over locked ones.
/// - When every page with groups is locked, a new page takes it. When no
///   page has groups at all, the press stays where it is, as it always has.
pub fn pick_home(views: &[Page], shown: &str, used: &[String], front_shows: bool) -> PickHome {
    let has_groups = |page: &Page| !page.root.group_defaults().is_empty();
    let open = |page: &&Page| page.is_page() && !page.locked && has_groups(page);
    let front = views.iter().find(|page| page.id == shown);
    let Some(front) = front.filter(|front| has_groups(front)) else {
        return match views.iter().find(open) {
            Some(page) => PickHome::Page {
                id: page.id.clone(),
                locked: None,
            },
            None if views.iter().any(|page| page.is_page() && has_groups(page)) => {
                PickHome::NewPage
            }
            None => PickHome::Here,
        };
    };
    if !front.locked || front_shows {
        return PickHome::Here;
    }
    let by_use = used
        .iter()
        .filter_map(|id| views.iter().find(|page| page.id == *id));
    match by_use.chain(views).find(open) {
        Some(page) => PickHome::Page {
            id: page.id.clone(),
            locked: Some(front.id.clone()),
        },
        None => PickHome::NewPage,
    }
}

/// The window's notice when the locked page `page` turned a press on
/// `agent` away to the page `other`.
pub fn locked_notice(page: &str, agent: &str, other: &str) -> String {
    format!("{page} is locked, so {agent} opened in {other}.")
}

/// The window's notice when every page with groups was locked, so `agent`
/// opened in a page made for it.
pub fn every_page_locked_notice(agent: &str) -> String {
    format!("Every page is locked, so {agent} opened in a new one.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::Pages;

    /// The first pages: Focus (one group), Transcripts (four groups) and
    /// Fleet (none), then the places, with a second Focus page, `page-1`,
    /// after Fleet.
    fn pages() -> Pages {
        let mut pages = Pages::initial(None);
        assert_eq!(pages.new_page("Fleet", "Focus").as_deref(), Some("page-1"));
        pages
    }

    fn lock(pages: &mut Pages, ids: &[&str]) {
        for id in ids {
            pages.get_mut(id).unwrap().set_locked(true);
        }
    }

    fn used(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn page(id: &str, locked: Option<&str>) -> PickHome {
        PickHome::Page {
            id: id.into(),
            locked: locked.map(str::to_string),
        }
    }

    #[test]
    fn a_page_in_front_that_is_not_locked_takes_the_pick() {
        let mut pages = pages();
        lock(&mut pages, &["Transcripts"]);
        for shows in [false, true] {
            assert_eq!(
                pick_home(pages.views(), "Focus", &used(&["Focus"]), shows),
                PickHome::Here
            );
        }
    }

    #[test]
    fn a_locked_page_in_front_that_shows_the_alfonso_takes_the_pick() {
        let mut pages = pages();
        lock(&mut pages, &["Focus"]);
        assert_eq!(
            pick_home(pages.views(), "Focus", &used(&["Focus", "page-1"]), true),
            PickHome::Here
        );
    }

    #[test]
    fn a_locked_page_sends_the_pick_to_the_unlocked_page_used_last() {
        let mut pages = pages();
        lock(&mut pages, &["Focus"]);
        let order = used(&["Focus", "Fleet", "page-1", "Transcripts"]);
        assert_eq!(
            pick_home(pages.views(), "Focus", &order, false),
            page("page-1", Some("Focus")),
            "Fleet, used more lately, has no groups"
        );
        let order = used(&["Focus", "Transcripts", "page-1"]);
        assert_eq!(
            pick_home(pages.views(), "Focus", &order, false),
            page("Transcripts", Some("Focus"))
        );
        lock(&mut pages, &["Transcripts"]);
        assert_eq!(
            pick_home(pages.views(), "Focus", &order, false),
            page("page-1", Some("Focus")),
            "a locked page used later is passed over"
        );
    }

    #[test]
    fn pages_the_window_never_showed_follow_in_tab_order() {
        let mut pages = pages();
        lock(&mut pages, &["Focus"]);
        assert_eq!(
            pick_home(pages.views(), "Focus", &used(&["Focus", "gone"]), false),
            page("Transcripts", Some("Focus")),
            "a page that closed is no longer in the order"
        );
    }

    #[test]
    fn with_no_unlocked_page_with_groups_a_new_page_takes_the_pick() {
        let mut pages = pages();
        lock(&mut pages, &["Focus", "Transcripts", "page-1"]);
        let order = used(&["Focus", "Fleet", "Transcripts"]);
        assert_eq!(
            pick_home(pages.views(), "Focus", &order, false),
            PickHome::NewPage
        );
    }

    #[test]
    fn a_page_without_groups_in_front_opens_the_first_unlocked_page_with_groups() {
        let mut pages = pages();
        let order = used(&["Fleet", "page-1"]);
        assert_eq!(
            pick_home(pages.views(), "Fleet", &order, false),
            page("Focus", None),
            "the first page with groups in tab order, as before locks"
        );
        lock(&mut pages, &["Focus"]);
        assert_eq!(
            pick_home(pages.views(), "Fleet", &order, false),
            page("Transcripts", None)
        );
        assert_eq!(
            pick_home(pages.views(), "Usage", &order, false),
            page("Transcripts", None),
            "a place is a view without groups too"
        );
        lock(&mut pages, &["Transcripts", "page-1"]);
        assert_eq!(
            pick_home(pages.views(), "Fleet", &order, false),
            PickHome::NewPage
        );
    }

    #[test]
    fn with_no_page_with_groups_at_all_the_pick_stays() {
        let mut pages = Pages::initial(None);
        let mut window = crate::views::WindowPages::<(), (), ()>::new("Fleet".into());
        for id in ["Focus", "Transcripts"] {
            assert!(matches!(
                pages.close(id, [(1, &mut window)]),
                crate::views::ClosePage::Closed(..)
            ));
        }
        assert_eq!(
            pick_home(pages.views(), "Fleet", &used(&["Fleet"]), false),
            PickHome::Here
        );
    }

    #[test]
    fn the_notices_name_the_pages_and_the_alfonso() {
        assert_eq!(
            locked_notice("Focus", "Alma", "Chats"),
            "Focus is locked, so Alma opened in Chats."
        );
        assert_eq!(
            every_page_locked_notice("Alma"),
            "Every page is locked, so Alma opened in a new one."
        );
    }
}
