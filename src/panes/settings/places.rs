//! Where a window is in Settings, for the window's own Back and Forward,
//! and putting a place back: the scope, the page, the search, the map
//! entries open on a setting's own page, the row the window was at, and the
//! tab and the open task of AI Model Routing's own page.
//! The rules for which change is a step are core's
//! ([`alfonso_core::panes::settings::navigation`]); the window's history
//! is the one its title-bar arrows, shortcuts and mouse buttons walk.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::navigation::{Anchor, Crumb, Place, Tab};
use alfonso_core::wire::settings::DraftKey;
use rune::Tx;

use super::{
    fields, go_on, pages, pick_key, query, repick, routing_page, scroll, search_key, set_level,
    settings_pane, show_page, shown_page, shows_settings, views, views_mut,
};
use crate::state::{App, Which, WindowId};

/// A schema reply belongs to the whole app, including windows that aren't
/// showing Settings now. Drain it before any window restores a saved place.
/// Then no window keeps a page it may no longer show ([`normalize`]).
pub(crate) fn retire_replaced(s: &mut App) -> bool {
    use crate::shown::Shown;
    use alfonso_core::panes::settings::navigation::{kept_page, retired_path};

    let mut changed = false;
    for (module, prior) in crate::source::settings_reads::replaced_schemas(&mut s.data) {
        let Some(Ok(current)) = s.data.settings.schemas.get(&module) else {
            continue;
        };
        for (before, after) in prior.iter().zip(prior.iter().skip(1).chain([current])) {
            for id in s.windows.ids() {
                let window = s.windows.get_mut(id);
                Shown::apply(&mut window.pages, |pages| {
                    let retired = pages.history.retire_settings_pages(before, after);
                    changed |= retired;
                    retired
                });
                let view = &mut window.panes.settings;
                let next = kept_page(before, after, &view.page);
                let retired = |path: &str| retired_path(before, after, &module, path);
                let old = view.open_entries.len();
                view.open_entries
                    .retain(|(key, path)| key.module_id != module || !retired(path));
                changed |= old != view.open_entries.len();
                if next != view.page {
                    view.page = next;
                    *view.drawn.get_mut() = None;
                    view.picked = None;
                    view.anchor = None;
                    view.pending = None;
                    view.reveal = None;
                    changed = true;
                } else {
                    if view
                        .anchor
                        .as_ref()
                        .is_some_and(|a| a.module == module && retired(&a.path))
                    {
                        view.picked = None;
                        view.anchor = None;
                        changed = true;
                    }
                    if view
                        .reveal
                        .as_ref()
                        .is_some_and(|a| a.module == module && retired(&a.path))
                    {
                        view.reveal = None;
                        changed = true;
                    }
                    if view.page.module() == Some(module.as_str())
                        && view.pending.as_deref().is_some_and(retired)
                    {
                        view.pending = None;
                        changed = true;
                    }
                }
            }
        }
    }
    // Depth, the registry, the watch and stranded drafts change between
    // polls too: no window keeps a page it may no longer show.
    for id in s.windows.ids() {
        changed |= normalize(s, id);
    }
    changed
}

/// Puts window `window` on its module's page when the page it holds is a
/// setting's own page under a map keyed by project ids that it may not
/// show now ([`pages::page_for`]): the map's own page, another project's
/// member, a member the switch hides now, one a stranded draft holds, or
/// one whose project is no longer proven. The window's place changes, not
/// only what it draws, so nothing on the old page can act any more, and
/// raising the switch again or the proof coming back never brings that
/// page back. Says whether it moved the window.
pub(super) fn normalize(s: &mut App, window: WindowId) -> bool {
    // A page Remote Builds withholds keeps its place: Appearance is only
    // drawn in its stead until the answer comes ([`super::shown_page`]).
    if super::withheld(s, &views(s, window).page) {
        return false;
    }
    let next = pages::page_for(s, window);
    // Compared before taking the window to change, so a window whose page
    // stands writes nothing and draws nothing again.
    if next == views(s, window).page {
        return false;
    }
    let view = views_mut(s, window);
    view.page = next;
    view.visit += 1;
    view.picker_problems.clear();
    *view.drawn.get_mut() = None;
    view.picked = None;
    view.anchor = None;
    view.pending = None;
    view.reveal = None;
    true
}

/// Where window `which` is in Settings, while it shows a Settings pane.
pub(crate) fn place(s: &App, which: impl Which) -> Option<Place> {
    if !shows_settings(s, which) {
        return None;
    }
    let own = views(s, which);
    let open = match &own.page {
        Page::Values(id, path) => own
            .open_entries
            .iter()
            .filter(|(key, entry)| {
                key.module_id == *id && key.level == own.level && inside(path, entry)
            })
            .map(|(_, entry)| entry.clone())
            .collect(),
        _ => Vec::new(),
    };
    Some(Place {
        page: own.page.clone(),
        level: own.level.clone(),
        // The words as typed, so going back shows the box as it was.
        search: query(s, which).map(|_| own.search.clone()),
        open,
        anchor: own.anchor.clone(),
        reveal: own.reveal.clone(),
        routing: own.routing.clone(),
    })
}

/// Whether `entry` lies under the setting at `path`.
pub(super) fn inside(path: &str, entry: &str) -> bool {
    entry
        .strip_prefix(path)
        .is_some_and(|tail| tail.starts_with('/'))
}

/// Keeps the row window `window` is at in the place its history last
/// noted, just before a change that may be a step, so going back finds the
/// window at that row.
pub(super) fn keep(s: &mut App, window: WindowId) {
    let here = s.place_of(window);
    // Only the place noted to leave changes, never the arrows, so nothing
    // drawn needs building again.
    crate::shown::Shown::apply(&mut s.windows.get_mut(window).pages, |pages| {
        pages.history.keep(here);
        false
    });
}

/// Opens or closes a map entry on window `window`'s page. Either is a step
/// in the window's history, and the entry is the row the window is at.
pub(super) fn open_entry(s: &mut App, window: WindowId, entry: &(DraftKey, String), open: bool) {
    views_mut(s, window).anchor = Some(Anchor {
        module: entry.0.module_id.clone(),
        path: entry.1.clone(),
    });
    keep(s, window);
    let own = views_mut(s, window);
    if open {
        own.open_entries.insert(entry.clone());
    } else {
        own.open_entries.remove(entry);
    }
}

/// Follows one of the links over a page's title to that parent: its page,
/// or the page of the map whose entry it is, with that entry open and
/// holding the keyboard. The settings of AI Model Routing have their parent
/// on its Advanced tab. The list of projects comes back at the row of the
/// project whose page this was.
pub(super) fn follow(s: &mut App, pane: u64, crumb: &Crumb, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let left = views(s, window).page.clone();
    go_on(s, pane, crumb.page.clone(), Tab::Advanced, tx);
    if crumb.page == Page::Licenses {
        views_mut(s, window).anchor = super::licenses_page::anchor(s, &left);
        reveal(s, window, pane, true, tx);
        return;
    }
    let (Some(entry), Some(id)) = (&crumb.entry, crumb.page.module()) else {
        return;
    };
    let key = DraftKey::new(id, views(s, window).level.clone());
    let own = views_mut(s, window);
    own.open_entries.insert((key, entry.clone()));
    own.anchor = Some(Anchor {
        module: id.to_owned(),
        path: entry.clone(),
    });
    reveal(s, window, pane, true, tx);
}

/// Puts the window whose input this is back where `to` says it was in
/// Settings, as Back and Forward do: its scope, its page, its search, the
/// entries open on the page and the row it was at, brought into sight and,
/// when `focus`, holding the keyboard. Nothing is edited, opened or sent. A
/// page whose module or setting has gone stays that page and says so; it
/// never becomes a broader one.
pub(crate) fn arrive(s: &mut App, to: &Place, focus: bool, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(pane) = settings_pane(s, window) else {
        return;
    };
    if views(s, window).level != to.level {
        set_level(s, window, to.level.clone());
    }
    if views(s, window).page != to.page {
        show_page(s, window, to.page.clone(), to.routing.tab);
    }
    routing_page::put(s, window, to.routing.clone());
    let search = to.search.clone().unwrap_or_default();
    if views(s, window).search != search {
        views_mut(s, window).search = search;
        s.panes.settings.editors.forget(&search_key(pane));
    }
    let own = views_mut(s, window);
    if let Page::Values(id, path) = &to.page {
        let key = DraftKey::new(id, to.level.clone());
        own.open_entries
            .retain(|(held, entry)| *held != key || !inside(path, entry));
        own.open_entries
            .extend(to.open.iter().map(|entry| (key.clone(), entry.clone())));
    }
    own.anchor = to.anchor.clone();
    own.pending = None;
    own.restoring_page = false;
    // Forward to a match must show its row without changing the level.
    own.reveal = to.reveal.clone();
    tx.scroll_to_instant(scroll(pane, "page"), 0., 0.);
    reveal(s, window, pane, focus, tx);
    s.wake_for_poll();
}

/// Brings the row window `window` is at into sight: picked, where the page
/// picks rows, else the row on a setting's own page that holds it. With
/// `focus` the keyboard goes to the pane over a picked row, or to the
/// control of the setting the window is at.
pub(super) fn reveal(s: &mut App, window: WindowId, pane: u64, focus: bool, tx: &mut Tx) {
    repick(s, window);
    let own = views(s, window);
    let page = scroll(pane, "page");
    // A page the Remote Builds rule withholds is drawn as Appearance, so
    // no row or control of it is brought into sight.
    let shown = shown_page(s, window);
    let control = match (own.picked, &own.anchor, shown) {
        (Some(pick), _, _) => {
            tx.scroll_into_view_in(page.clone(), pick_key(pane, pick));
            let pick = Pick {
                window,
                pane,
                visit: own.visit,
                pick,
                anchor: own.anchor.clone(),
                search: own.search.clone(),
            };
            // The first look reads the layout as it stands now, which may be
            // the page this one replaced, so the looks start a frame later.
            tx.read_layout(page, move |_: &mut App, _, tx| {
                reveal_when_drawn(tx, pick, LOOKS);
            });
            None
        }
        (None, Some(anchor), Page::Values(_, path)) if query(s, window).is_none() => {
            if let Some(row) = row_holding(path, &anchor.path) {
                tx.scroll_into_view_in(page.clone(), fields::row_key(pane, &row));
                if row != anchor.path {
                    // A provider can be taller than the viewport. The first
                    // scroll requests its row. A nested layout read checks
                    // for the field after the page has had a frame to mount it.
                    let field = fields::row_key(pane, &anchor.path);
                    let target = anchor.clone();
                    let destination = shown.clone();
                    let level = own.level.clone();
                    tx.read_layout(page.clone(), move |_: &mut App, _, tx| {
                        tx.read_layout(field.clone(), move |s: &mut App, rect, tx| {
                            if rect.is_some()
                                && s.windows.id(tx.window_key()) == Some(window)
                                && settings_pane(s, window) == Some(pane)
                                && shown_page(s, window) == &destination
                                && views(s, window).level == level
                                && query(s, window).is_none()
                                && views(s, window).anchor.as_ref() == Some(&target)
                            {
                                tx.scroll_into_view_in(page, field);
                            }
                        });
                    });
                }
            }
            Some(fields::control_key(pane, &anchor.path))
        }
        _ => None,
    };
    if !focus {
        return;
    }
    match control {
        Some(control) => crate::ui::focus_when_shown(tx, control),
        None => crate::ui::focus(tx, crate::holder::pane_key(pane)),
    }
}

/// A row picked on a page, to bring into sight once the page has drawn
/// it, with what must still hold then: the same window and pane, the same
/// visit of the page, and the same row picked, by the same search.
struct Pick {
    window: WindowId,
    pane: u64,
    visit: u64,
    pick: usize,
    anchor: Option<Anchor>,
    search: String,
}

impl Pick {
    fn holds(&self, s: &App, tx: &Tx) -> bool {
        // The window is checked first: a window closed since has no views.
        if s.windows.id(tx.window_key()) != Some(self.window)
            || settings_pane(s, self.window) != Some(self.pane)
        {
            return false;
        }
        let own = views(s, self.window);
        own.visit == self.visit
            && own.picked == Some(self.pick)
            && own.anchor == self.anchor
            && own.search == self.search
    }
}

/// How many frames [`reveal_when_drawn`] looks for a picked row.
const LOOKS: u8 = 6;

/// Scrolls the row `pick` names into sight once its page has laid it out.
/// Back and Forward show a page and pick its row in one update, before the
/// page has drawn its rows, and a request to scroll to a row of a list not
/// drawn yet is lost. Each look reads the layout of the frame before it, so
/// the request and the look are made again on each of the next `looks` frames
/// until the row is there, and only while `pick` still holds: never on a page
/// or scope shown since.
fn reveal_when_drawn(tx: &mut Tx, pick: Pick, looks: u8) {
    let row = pick_key(pick.pane, pick.pick);
    tx.read_layout(row.clone(), move |s: &mut App, rect, tx| {
        if !pick.holds(s, tx) {
            return;
        }
        // A long list draws only the rows near sight, so a row far down it
        // is drawn only once the page has been scrolled to it.
        tx.scroll_into_view_in(scroll(pick.pane, "page"), row);
        if rect.is_none() && looks > 1 {
            reveal_when_drawn(tx, pick, looks - 1);
        }
    });
}

/// [`reveal_when_drawn`] for a control of a page that picks no rows, opened in
/// the same update. It holds while the window stays at this visit of the page.
pub(super) fn reveal_control(s: &App, window: WindowId, pane: u64, key: String, tx: &mut Tx) {
    fn look(tx: &mut Tx, at: (WindowId, u64, u64), key: String, looks: u8) {
        tx.read_layout(key.clone(), move |s: &mut App, rect, tx| {
            let (window, pane, visit) = at;
            if s.windows.id(tx.window_key()) != Some(window)
                || settings_pane(s, window) != Some(pane)
                || views(s, window).visit != visit
            {
                return;
            }
            tx.scroll_into_view_in(scroll(pane, "page"), key.clone());
            if rect.is_none() && looks > 1 {
                look(tx, at, key, looks - 1);
            }
        });
    }
    let page = scroll(pane, "page");
    tx.scroll_into_view_in(page.clone(), key.clone());
    let at = (window, pane, views(s, window).visit);
    tx.read_layout(page, move |_: &mut App, _, tx| look(tx, at, key, LOOKS));
}

/// The row of the page of the setting at `page` that holds `path`: the
/// entry or item one step below the page's own pointer.
fn row_holding(page: &str, path: &str) -> Option<String> {
    let tail = path.strip_prefix(page)?.strip_prefix('/')?;
    let first = tail.split('/').next()?;
    Some(format!("{page}/{first}"))
}

/// The row of window `which`'s page the window is at, for the keyboard's
/// pick: the setting picked, by identity.
pub(super) fn anchor_of(s: &App, which: impl Which, pick: usize) -> Option<Anchor> {
    pages::pick_rows(s, which)
        .get(pick)
        .map(pages::Target::anchor)
}
