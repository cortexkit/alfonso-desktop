//! The list of artifacts and reviews, in two places: one Alfonso's, inside
//! that Alfonso's group, and the Artifacts place's own, which is the
//! artifacts of the workspaces and projects the window's rail filter takes
//! in, kept together by project and a page at a time. Both are one drawing
//! of core's answer: core decides which lists the place reads
//! ([`artifacts_list::plan`]), which rows show, the words on them, the
//! captions between them, and which row the person has reached. Return or a
//! double click on a row opens it in the reading dialog, whose arrows step
//! through the list.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use alfonso_core::artifacts_list::{
    self, Card, Facts, FilterChip, Joined, More, PlaceFilter, compatible,
};
use alfonso_core::panes::empty::Quiet;
use alfonso_core::panes::rail::Choice;
use alfonso_core::wire::artifacts::{self, Artifacts, Listing, Picked};
use rune::{Anim, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Spring};
use rune::{TextStyle, Tx};
use rune::{col, el, row, text};

use super::{Drawn, GUTTER, HEAD, LINE_HEIGHT, note, notice, room};
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::reach::WritePlace;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{CONTROL_REGULAR, S2, S6, S8, S10, S12};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, key_cap};
use crate::views::Component;

mod filter_wait;
#[cfg(test)]
mod tests;
pub(super) mod tile;

pub(crate) use filter_wait::poll as poll_filter;

// The list uses the same cards at every size. Only the scroll window
// changes; there is no short form that hides the header or detail line.
const END: f32 = 14.;
const FADE: f32 = 18.;
/// Heights a row is estimated at until it is built: a card whose title takes
/// one line, and a caption under other cards.
const CARD_HEIGHT: f32 = 63.;
const CAPTION_HEIGHT: f32 = 25.;
const PAGE_PAUSE: Duration = Duration::from_secs(3);
const PAGE_WAKE: rune::WakeKey = rune::WakeKey::new(0x4152_5449_5041_4745);

/// Requests for the place lists' next pages, shared by every window. The
/// row picked in each list, and what the place is narrowed to, are each
/// window's own ([`Views`]).
#[derive(Default)]
pub struct State {
    /// Two windows can ask for more before the poll runs. Each list read
    /// needs at most one read for its next page, even if both windows asked.
    /// Held by the key of each list read, never by a union's key.
    more: HashSet<String>,
    /// What each place shows while its next pages land on different computers.
    paging: HashMap<String, Paging>,
    /// Whether some window showed the place for the No workspace bucket at
    /// the last poll ([`registry_entered`]).
    registry_shown: bool,
    #[cfg(test)]
    pub(crate) place_calls: Option<crate::source::artifact_reads::PlaceCalls>,
    /// The stand-in connection's reads still waiting for their answers.
    #[cfg(test)]
    pub(crate) waiting: Vec<artifacts::Start>,
}

struct Paging {
    scopes: Vec<String>,
    shown: Joined<'static>,
    /// At most one intermediate update, even if several computers are slow.
    show_at: Option<Instant>,
}

/// What one window's Artifacts lists show, kept in the window's
/// `PaneViews`: the row picked in each list, so the reader beside a list
/// shows the row its own window picked, and what the window's Artifacts
/// place is narrowed to within its rail filter.
#[derive(Default)]
pub struct Views {
    picked: Picked,
    filter: PlaceFilter,
    pending: Option<filter_wait::Pending>,
}

impl Views {
    /// The row held as picked in the list `key`, if one was picked.
    pub(crate) fn held(&self, key: &str) -> Option<&str> {
        self.picked.by_agent.get(key).map(String::as_str)
    }

    pub(crate) fn pick(&mut self, key: &str, id: &str) {
        artifacts_list::pick(&mut self.picked, key, id);
    }

    /// What the window's Artifacts place is narrowed to.
    pub(crate) fn filter(&self) -> &PlaceFilter {
        filter_wait::chosen(self)
    }
}

impl State {
    /// Takes the lists whose next pages were requested by a key or press.
    pub(crate) fn take_more(&mut self) -> HashSet<String> {
        std::mem::take(&mut self.more)
    }
}

/// The key of the window's Artifacts place's list: its rail filter's
/// choices, narrowed by the place's own filter.
pub fn place_key(s: &App, which: impl Which) -> String {
    place_key_for(s, which, s.windows.get(which).panes.artifacts.filter())
}

/// The scope the list and the reader beside it still draw.
pub(crate) fn drawn_place_key(s: &App, which: impl Which) -> String {
    let views = &s.windows.get(which).panes.artifacts;
    views.pending.as_ref().map_or_else(
        || place_key_for(s, which, &views.filter),
        |wait| wait.previous_key.clone(),
    )
}

/// The window's place key for `filter` within the window's rail filter.
pub(crate) fn place_key_for(s: &App, which: impl Which, filter: &PlaceFilter) -> String {
    artifacts_list::view_key(&s.windows.get(which).rail_list.choices, filter)
}

/// What the plans of the place's lists know of where projects and Alfonsos
/// stand: the fleet, and the Projects registry's last list.
pub(crate) fn facts(s: &App) -> Facts<'_> {
    let projects = &s.data.projects;
    Facts::new(
        s.placed_model(),
        projects.registry.as_ref(),
        projects.failed,
    )
}

/// The key of each list the place's list `key` reads; none for one
/// Alfonso's list.
pub(crate) fn read_keys(s: &App, key: &str) -> Vec<String> {
    artifacts_list::plan_of_key(key, &facts(s))
        .map(|plan| plan.keys().collect())
        .unwrap_or_default()
}

/// Whether some window shows the Artifacts place for rail choices that take
/// in the No workspace bucket: which projects stand there only the Projects
/// registry says in full, so its list is read while they show.
pub(crate) fn wants_registry(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        s.windows
            .get(window)
            .rail_list
            .choices
            .contains(&Choice::NoWorkspace)
            && crate::source::artifact_reads::place_shown(s, window).is_some()
    })
}

/// Whether a window has begun to show the place for the No workspace bucket
/// since the last poll, when none did: the Projects registry is then read
/// again, once however many windows show it. Called once a poll.
pub(crate) fn registry_entered(s: &mut App) -> bool {
    let shown = wants_registry(s);
    if s.panes.artifacts.registry_shown == shown {
        return false;
    }
    // Only the poll reads it.
    Shown::quiet(&mut s.panes.artifacts).registry_shown = shown;
    shown
}

/// Narrows the window's Artifacts place to `filter`, as a pick in the list
/// its filter control opens asks. A pick the window's rail filter doesn't
/// take in, as one made before another rail filter was applied, does
/// nothing.
pub(crate) fn refine(s: &mut App, which: impl Which, filter: PlaceFilter) {
    let fits = compatible(&s.windows.get(which).rail_list.choices, &filter, &facts(s));
    if fits && *s.windows.get(which).panes.artifacts.filter() != filter {
        let window = s.windows.id_of(which);
        filter_wait::choose(s, window, filter);
    }
}

/// Puts each window's Artifacts place back to every artifact where its rail
/// filter no longer takes in the project or Alfonso it was narrowed to: the
/// person applied another rail filter, or the fleet or the registry moved
/// that project or Alfonso. Each window is settled alone, and written only
/// where it changes.
pub(crate) fn settle_filters(s: &mut App) {
    let stale: Vec<_> = {
        let facts = facts(s);
        s.windows
            .ids()
            .into_iter()
            .filter(|&window| {
                let held = s.windows.get(window);
                let filter = held.panes.artifacts.filter();
                *filter != PlaceFilter::Everything
                    && !compatible(&held.rail_list.choices, filter, &facts)
            })
            .collect()
    };
    for window in stale {
        let own = &mut s.windows.get_mut(window).panes.artifacts;
        own.pending = None;
        own.filter = PlaceFilter::Everything;
    }
}

/// The key of the list a pane shows: the Alfonso's, by its id, for a pane
/// in that Alfonso's group, and the place's for a pane in no group.
pub fn list_key(s: &App, which: impl Which, agent: Option<&str>) -> String {
    match agent {
        Some(agent) => agent.to_owned(),
        None => drawn_place_key(s, which),
    }
}

/// The list `key` as read from every computer that lists it: this one's
/// alone, or joined with what paired computers list, one row per id. For
/// the design sample, which reads nothing, a list that was read and is
/// empty. A live window must never show an empty list before both the
/// artifact list and the review list have been read.
pub(crate) fn listing<'a>(s: &'a App, key: &str, sample: &'a Listing) -> Option<Joined<'a>> {
    if s.sample() {
        return Some(Joined::one(sample));
    }
    held(s, key)
}

/// The list `key` as the computers that list it answered, joined. A list
/// of the Artifacts place is joined from every list its plan reads, so
/// what the pane draws, what its keys step through and open, what the
/// reader beside it shows and reads ahead, and what a reader opened from it
/// steps through are all one list.
pub(crate) fn held<'a>(s: &'a App, key: &str) -> Option<Joined<'a>> {
    if let Some(paging) = s.panes.artifacts.paging.get(key) {
        return Some(Joined {
            rows: Cow::Borrowed(&paging.shown.rows),
            failed: paging.shown.failed.clone(),
            ..paging.shown
        });
    }
    joined_now(s, key)
}

fn joined_now<'a>(s: &'a App, key: &str) -> Option<Joined<'a>> {
    if artifacts_list::is_place(key) {
        let facts = facts(s);
        let plan = artifacts_list::plan_of_key(key, &facts)?;
        let there: Vec<&Artifacts> = s.data.remote_artifacts.values().collect();
        return Some(artifacts_list::join::join(
            &plan,
            &s.data.artifacts,
            &there,
            &facts,
        ));
    }
    let here = s.data.artifacts.by_agent.get(key);
    let there: Vec<(&str, &Listing)> = s
        .data
        .remote_artifacts
        .iter()
        .filter_map(|(computer, held)| Some((computer.as_str(), held.by_agent.get(key)?)))
        .collect();
    if there.is_empty() {
        return here.map(Joined::one);
    }
    // The list of an Alfonso held on a paired computer is that computer's
    // first: it says whether the list has been read, and why it failed.
    let owner = match s.data.write_place(key) {
        WritePlace::Paired { fingerprint, .. } | WritePlace::Waiting(fingerprint) => {
            Some(fingerprint)
        }
        WritePlace::Here => None,
    };
    let decides = match &owner {
        Some(owner) => there
            .iter()
            .find(|(computer, _)| computer == owner)
            .map(|(_, listing)| *listing),
        None => here,
    };
    let lists = || {
        here.into_iter()
            .chain(there.iter().map(|(_, listing)| *listing))
    };
    let read = decides.is_some_and(|listing| listing.read);
    let failed = decides.and_then(|listing| listing.failed.clone());
    Some(Joined {
        rows: Cow::Owned(artifacts::join_rows(lists().map(|listing| &listing.rows))),
        read,
        partial: failed.is_some(),
        failed,
        pending: false,
        continues: lists().any(Listing::continues),
        whole: read,
    })
}

pub(super) fn viewport(pane: u64, key: &str) -> String {
    format!("artifacts-{pane}-{key}")
}

pub(super) fn card_key(pane: u64, id: &str) -> String {
    format!("artifact-{pane}-{id}")
}

/// What pane `pane` shows of the list `key`.
pub fn pane(s: &InWindow, pane: u64, key: &str) -> Option<Drawn> {
    let mut sample = Listing::default();
    sample.read = true;
    let views = &s.window().panes.artifacts;
    let waiting = views
        .pending
        .as_ref()
        .filter(|wait| wait.previous_key == key);
    let shown = match waiting.map_or_else(
        || {
            artifacts_list::list(
                key,
                listing(s, key, &sample).as_ref(),
                &s.data.seen_reviews,
                views.held(key),
                &views.filter,
                s.placed_model(),
            )
            .map(Rc::new)
        },
        |wait| Ok(wait.listed.clone()),
    ) {
        Ok(shown) => shown,
        // Keep the recessed sheet visible under notices too.
        Err(reason) => {
            return Some(Drawn {
                recessed: true,
                ..notice(s, pane, Component::Artifacts, &reason)
            });
        }
    };
    let p = &s.palette;
    let count = shown.rows.len().to_string();
    // An empty list's look fills the scrolling viewport inside the list's
    // gutters and its padding at the end, less what stands above and under
    // it: the place's filter, the control that reads more, and the note
    // that the latest read failed, each with the gap before the next.
    let beside = |part: &str, shows: bool| {
        let key = format!("artifacts-{pane}-{part}");
        if shows {
            rune::memo::layout_size(&key).map_or(0., |[_, h]| h + 8.)
        } else {
            0.
        }
    };
    let spent = END
        + beside("filter", shown.filter.is_some())
        + beside("more", shown.more.is_some())
        + beside("failed", shown.failed.is_some());
    let space = super::empty_room(pane, &viewport(pane, key), [2. * GUTTER, spent]);
    let mut cards = col().w_full().px(GUTTER).pb(END).gap(S8);
    if shown.filter.is_some() {
        let filtered = *views.filter() != PlaceFilter::Everything;
        let chip = artifacts_list::filter_chip(views.filter(), s.placed_model());
        cards = cards.child(filter_chip(pane, chip, filtered, p));
    }
    let mut list = col().w_full().gap(S8);
    match &shown.empty {
        Some(Quiet::Empty(empty)) => {
            let glyph = &icons::FILE_TEXT;
            list = list.child(super::empty(p, glyph, empty, space, |short| note(short, p)));
        }
        Some(Quiet::Line(words)) => list = list.child(note(words, p)),
        None => {}
    }
    if !shown.rows.is_empty() {
        list = list.child(rows(pane, key, shown.clone()));
    }
    if let Some(more) = &shown.more {
        let pending = s.panes.artifacts.paging.contains_key(key);
        list = list.child(more_control(pane, key, more, pending, p));
    }
    if let Some(failed) = shown.failed {
        list = list.child(note(failed, p).key(format!("artifacts-{pane}-failed")));
    }
    let mut list = list.key(format!("artifacts-{pane}-content"));
    if let Some(wait) = waiting {
        list = list
            .role("group")
            .label("Artifacts, busy")
            .opacity(wait.opacity());
    }
    let fade = room(pane).map_or(FADE, |[_, h]| FADE.min((h - HEAD).max(0.) / 2.));
    Some(Drawn {
        recessed: true,
        column: None,
        body: crate::ui::scroll_fade(
            col()
                .key(viewport(pane, key))
                .w_full()
                .grow(1.)
                .shrink()
                .min_h(0.)
                .scroll(ScrollSpec::default()),
            fade,
        )
        .child(cards.child(list)),
        count: Some(count),
        bare: false,
        trailing: None,
    })
}

/// The cards and the captions between them. Only those near sight are built,
/// and the text on a card is made as the card is built.
fn rows(pane: u64, key: &str, shown: Rc<artifacts_list::List>) -> El {
    // Each row by its place in the list, a caption above its card.
    let entries: Rc<[(usize, bool)]> = shown
        .rows
        .iter()
        .enumerate()
        .flat_map(|(at, row)| {
            let caption = row.caption.is_some().then_some((at, true));
            caption.into_iter().chain([(at, false)])
        })
        .collect();
    let order: Vec<_> = entries
        .iter()
        .map(|&(at, caption)| (shown.rows[at].id(), caption))
        .collect();
    let (keyed, named, heights) = (shown.clone(), entries.clone(), entries.clone());
    let (built, list) = (shown.clone(), key.to_owned());
    col()
        .key(format!("artifacts-{pane}-rows"))
        .w_full()
        .gap(S8)
        .growth(GrowthSpec::default())
        .virtual_rows(
            order.len(),
            CARD_HEIGHT,
            move |_: &App, i| {
                let (at, caption) = named[i];
                let id = keyed.rows[at].id();
                if caption {
                    format!("artifacts-{pane}-caption-{id}").into()
                } else {
                    card_key(pane, id).into()
                }
            },
            move |s: &App, i| {
                let (at, caption) = entries[i];
                let p = &s.palette;
                let row = &built.rows[at];
                match &row.caption {
                    Some(title) if caption => words(title.to_uppercase(), 10.5, SEMIBOLD, p.ink_3)
                        .min_w(0.)
                        .truncate()
                        .pt(if i == 0 { S2 } else { S8 }),
                    _ => {
                        let now = s.fleet_model().now;
                        card(pane, &list, row.id(), row.card(&list, now, s.zone()), p)
                    }
                }
            },
        )
        .virtual_rows_version(&order)
        .virtual_row_estimates(move |_: &App, i| {
            if heights[i].1 {
                CAPTION_HEIGHT
            } else {
                CARD_HEIGHT
            }
        })
        .virtual_row_estimates_version(&order)
        .virtual_overscan(0.5, 0.25)
}

fn words(words: impl Into<String>, size: f32, weight: f32, colour: rune::Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(colour)
}

/// What the place's list shows, and the control that changes it.
fn filter_chip(pane: u64, chip: FilterChip, filtered: bool, p: &Palette) -> El {
    let FilterChip { title, label } = chip;
    // The chip spans the list, with its title taking
    // the room before the icon and the key.
    row()
        .key(format!("artifacts-{pane}-filter"))
        .role("button")
        .label(label)
        .focusable(false)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .shrink()
        .h(CONTROL_REGULAR)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(8.)
        .fill(p.sheet)
        .border(
            1.,
            if filtered {
                p.active_filter_rule
            } else {
                p.rule
            },
        )
        .border_layout()
        .hover_border(p.rule_2)
        .motion(Spring::NONE)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .child(
            words(title, 12.5, MEDIUM, p.ink)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
        .child(icon(&icons::CHEVRONS_UP_DOWN, 13., p.ink_3))
        .child(key_cap("f", p))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            crate::ui::focus(tx, crate::holder::pane_key(pane));
            tx.instant();
            super::commands::open_artifacts_filter(s, tx.window_key());
        })
}

/// The control that reads the place list's next page.
fn more_control(pane: u64, key: &str, more: &More, pending: bool, p: &Palette) -> El {
    let key = key.to_owned();
    let button = row()
        .key(format!("artifacts-{pane}-more"))
        .role("button")
        .label(more.label)
        .focusable(true)
        .focus_on_press()
        .cursor(Cursor::Pointer)
        .w_full()
        .py(S6)
        .gap(S6)
        .center()
        .child(words(more.title, 12., REGULAR, p.ink_2).nowrap())
        .child(key_cap("m", p));
    if pending {
        crate::ui::action::dim_waiting(button)
    } else {
        crate::ui::pressable(button, move |s, tx| ask_more(s, &key, tx))
    }
}

/// Asks for the next page of each list behind the list `key` that still
/// continues on any computer, once until the poll reads it.
fn ask_more(s: &mut App, key: &str, tx: &mut Tx) {
    if s.panes.artifacts.paging.contains_key(key) || filter_wait::blocks(s, key, tx) {
        return;
    }
    let continuing: Vec<String> = read_keys(s, key)
        .into_iter()
        .filter(|read| {
            std::iter::once(&*s.data.artifacts)
                .chain(s.data.remote_artifacts.values())
                .any(|held| held.more_request(read).is_some())
        })
        .collect();
    let asked = continuing
        .iter()
        .filter(|read| !s.panes.artifacts.more.contains(*read))
        .count();
    if asked > 0 {
        let tracks_pages = s.live.is_some();
        #[cfg(test)]
        let tracks_pages = tracks_pages || s.panes.artifacts.place_calls.is_some();
        if tracks_pages && let Some(shown) = page_picture(s, key) {
            let show_at = crate::gate::now(s) + PAGE_PAUSE;
            s.panes.artifacts.paging.insert(
                key.to_owned(),
                Paging {
                    scopes: continuing.clone(),
                    shown,
                    show_at: Some(show_at),
                },
            );
        }
        Shown::quiet(&mut s.panes.artifacts).more.extend(continuing);
        tx.wake_after(std::time::Duration::ZERO);
    }
}

fn page_picture(s: &App, key: &str) -> Option<Joined<'static>> {
    let joined = joined_now(s, key)?;
    Some(Joined {
        rows: Cow::Owned(joined.rows.into_owned()),
        // An early page can use up its cursor, but the control stays in sight
        // for the other pages that are still out.
        continues: true,
        ..joined
    })
}

/// Once the readers have taken their turns, either let all of their replies
/// show together, or show the partial set once if a computer is slow.
pub(crate) fn settle_pages(s: &mut App, tx: &mut Tx) {
    if Shown::peek(&s.panes.artifacts).paging.is_empty() {
        tx.cancel_wake(PAGE_WAKE);
        return;
    }
    let visible: HashSet<_> = s
        .windows
        .ids()
        .into_iter()
        .filter_map(|window| crate::source::artifact_reads::place_shown(s, window))
        .collect();
    let now = crate::gate::now(s);
    let mut due = None;
    let changes: Vec<_> = Shown::peek(&s.panes.artifacts)
        .paging
        .iter()
        .filter_map(|(key, page)| {
            let owes_page = page.scopes.iter().any(|scope| {
                Shown::peek(&s.panes.artifacts).more.contains(scope)
                    || std::iter::once(&*s.data.artifacts)
                        .chain(s.data.remote_artifacts.values())
                        .any(|list| list.place_more_pending(scope))
            });
            if !visible.contains(key) || !owes_page {
                Some((key.clone(), None))
            } else if let Some(at) = page.show_at {
                if at <= now {
                    Some((key.clone(), page_picture(s, key)))
                } else {
                    due = Some(due.map_or(at, |was: Instant| was.min(at)));
                    None
                }
            } else {
                None
            }
        })
        .collect();
    if let Some(at) = due {
        tx.wake_after_key(PAGE_WAKE, at.saturating_duration_since(now));
    } else {
        tx.cancel_wake(PAGE_WAKE);
    }
    for (key, picture) in changes {
        if let Some(shown) = picture {
            if let Some(page) = s.panes.artifacts.paging.get_mut(&key) {
                page.shown = shown;
                page.show_at = None;
            }
        } else {
            s.panes.artifacts.paging.remove(&key);
        }
    }
}

/// Return on the list `key`, which pane `pane` draws: opens the row picked.
fn open_picked(s: &mut App, pane: u64, key: &str, tx: &mut Tx) {
    if s.sample() || filter_wait::blocks(s, key, tx) {
        return;
    }
    let unread = Listing::default();
    let id = {
        let Some(listing) = listing(s, key, &unread) else {
            return;
        };
        let rows = artifacts_list::rows(key, &listing.rows, &s.data.seen_reviews);
        let held = s.windows.get(tx.window_key()).panes.artifacts.held(key);
        artifacts_list::picked(&rows, held).map(|row| row.id.clone())
    };
    if let Some(id) = id {
        open_row(s, pane, key, &id, tx);
    }
}

/// Opens row `id` of the list `key`, which pane `pane` draws, in the
/// reading dialog, whose arrows step through the list. The row is the one
/// the list shows, from whichever computer's list it came. A row the dialog
/// can't show, a review of a code change, is drawn by the Artifacts place's
/// reader: from an Alfonso's list the place opens on that row, and in the
/// place, whose reader shows it already, nothing happens.
fn open_row(s: &mut App, pane: u64, key: &str, id: &str, tx: &mut Tx) {
    if filter_wait::blocks(s, key, tx) {
        return;
    }
    let document = (!s.sample())
        .then(|| held(s, key))
        .flatten()
        .and_then(|listing| {
            let row = listing.rows.iter().find(|row| row.id == id)?;
            artifacts_list::reading(row)
        });
    if let Some(document) = document {
        let listed = crate::panes::document::listed::Listed {
            pane,
            list: key.into(),
            row: id.into(),
        };
        crate::panes::document::listed::open(s, document, listed, tx);
    } else if !artifacts_list::is_place(key) {
        show_in_place(s, key, id, tx);
    }
}

/// Shows row `id` of the Alfonso's list `key` in the Artifacts place: the
/// place narrowed to that Alfonso, with the row picked for its reader. A
/// reader already in this view follows the list instead. Where the window's
/// rail filter leaves that Alfonso out, its place is neither narrowed nor
/// opened, and the window says why when the place would have opened.
fn show_in_place(s: &mut App, key: &str, id: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let filter = PlaceFilter::Alfonso(key.into());
    let reader_here = s
        .view_of(window)
        .root
        .panes()
        .iter()
        .any(|(_, component)| *component == Component::Reader);
    if !compatible(&s.windows.get(window).rail_list.choices, &filter, &facts(s)) {
        if !reader_here {
            crate::pages::notify(s, artifacts_list::OUTSIDE_FILTERS.into(), tx);
        }
        return;
    }
    if *s.windows.get(window).panes.artifacts.filter() != filter {
        let own = &mut s.windows.get_mut(window).panes.artifacts;
        own.pending = None;
        own.filter = filter;
    }
    let place = place_key(s, window);
    s.windows.get_mut(window).panes.artifacts.pick(&place, id);
    if !reader_here {
        s.open_view_keyed("Artifacts", tx);
    }
}

fn card(pane: u64, key: &str, id: &str, card: Card<'_>, p: &Palette) -> El {
    let Card {
        icon,
        title,
        label,
        detail,
        picked,
        new_replies,
    } = card;
    let (key, id) = (key.to_owned(), id.to_owned());
    let (open_key, open_id) = (key.clone(), id.clone());
    let (list, pressed) = (key.clone(), id.clone());
    // The picked card stands out by a soft grey fill under its usual
    // hairline, as a picked row does in the app's other lists.
    let fill = if picked { p.sheet_2 } else { p.sheet };
    let card = row()
        .key(card_key(pane, &id))
        .w_full()
        .role("button")
        .label(label)
        .focus_selected(picked)
        .focusable(false)
        .cursor(Cursor::Pointer)
        .items_start()
        .gap(S10)
        .px(S12)
        .py(S10)
        .radius(12.)
        .fill(fill)
        .border(1., p.rule)
        .border_layout()
        .motion(Spring::NONE)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            // The press picks the row, which the reader beside the list
            // shows, and leaves the pane's navigation keys on the list.
            if filter_wait::blocks(s, &key, tx) {
                return;
            }
            let own = &mut s.windows.get_mut(tx.window_key()).panes.artifacts;
            own.pick(&key, &id);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
        // A double click's first press picks the row, as any press does,
        // and its second opens it, once.
        .on_double_press(move |s: &mut App, tx: &mut Tx| open_row(s, pane, &open_key, &open_id, tx))
        // As the button goes down, before the release picks the row, the
        // reader starts reading its file and decoding its picture. A press
        // released elsewhere picks nothing and only leaves them warm.
        .on_any_press(
            move |s: &mut App, button, at: rune::PointerEvent, tx: &mut Tx| {
                tx.live_only();
                let inside = (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y);
                if button == rune::PointerButton::Primary
                    && inside
                    && !filter_wait::blocks(s, &list, tx)
                    && crate::panes::reader::pressed(s, &list, &pressed)
                {
                    tx.request_poll();
                }
            },
        )
        .child(tile::file_tile(icon, p))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(S2)
                .child(
                    words(title, 13., SEMIBOLD, p.ink)
                        .wrap_anywhere()
                        .max_lines(2),
                )
                .child(words(detail, 11.5, REGULAR, p.ink_3).truncate()),
        )
        .children(new_replies.then(|| el().mt(5.).size(8., 8.).radius(4.).fill(p.ink)));
    if picked {
        card
    } else {
        card.hover_border(p.rule_2)
    }
}

/// A key pressed while the pane holds the keyboard, on the list `key`.
/// Returns whether it took it.
pub fn key(s: &mut App, pane: u64, key: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let place = artifacts_list::is_place(key);
    let by = match &ev.key {
        Key::Up | Key::Left => -1,
        Key::Down | Key::Right => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) if matches!(letter.as_str(), "h" | "k") => -1,
        Key::Text(letter) if matches!(letter.as_str(), "j" | "l") => 1,
        Key::Enter => {
            if !tx.key_repeat() {
                open_picked(s, pane, key, tx);
            }
            return true;
        }
        Key::Text(letter) if place && letter == "f" => {
            if !tx.key_repeat() {
                tx.instant();
                super::commands::open_artifacts_filter(s, tx.window_key());
            }
            return true;
        }
        Key::Text(letter) if place && letter == "m" => {
            if !tx.key_repeat() {
                ask_more(s, key, tx);
            }
            return true;
        }
        _ => return false,
    };
    if s.sample() || filter_wait::blocks(s, key, tx) {
        return true;
    }
    let unread = Listing::default();
    let next = {
        let Some(listing) = listing(s, key, &unread) else {
            return true;
        };
        let rows = artifacts_list::rows(key, &listing.rows, &s.data.seen_reviews);
        let held = s.windows.get(tx.window_key()).panes.artifacts.held(key);
        artifacts_list::step(&rows, held, by).map(|next| next.id.clone())
    };
    if let Some(id) = next {
        // The poll of this key's own frame starts its read and decode.
        if crate::panes::reader::pressed(s, key, &id) {
            tx.request_poll();
        }
        let own = &mut s.windows.get_mut(tx.window_key()).panes.artifacts;
        own.pick(key, &id);
        tx.scroll_into_view_in(viewport(pane, key), card_key(pane, &id));
    }
    true
}
