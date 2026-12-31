//! A page can wait briefly for its opening reads rather than put each
//! answer on screen separately. Subsequent reads don't blank the page.

use std::time::{Duration, Instant};

use alfonso_core::{analytics::Tab, panes::settings::Page};
use rune::{El, Tx};

use super::Drawn;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::views::{Component, NodeView};

mod answers;

const WAIT: Duration = Duration::from_millis(400);
const STACKED_WAIT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) enum Picture {
    #[default]
    Empty,
    Waiting,
    Whole,
}

#[derive(Clone, Default)]
pub(crate) struct FirstPicture {
    start: Option<Instant>,
    picture: Picture,
}

impl FirstPicture {
    pub(crate) fn picture(&self) -> Picture {
        self.picture
    }

    pub(crate) fn poll(&mut self, now: Instant, shown: bool, ready: bool) -> Option<Duration> {
        if ready || self.picture == Picture::Whole {
            self.picture = Picture::Whole;
            return None;
        }
        if !shown {
            self.start = None;
            return None;
        }
        if self.picture == Picture::Waiting {
            return None;
        }
        let until = *self.start.get_or_insert(now) + WAIT;
        if now >= until {
            self.picture = Picture::Waiting;
            None
        } else {
            Some(until - now)
        }
    }

    /// An unread upper section would push a ready lower section out of
    /// place. Briefly keep both in their shared slot, but don't hide the
    /// lower section indefinitely if the upper read never answers.
    fn release_stacked(&mut self, now: Instant) -> Option<Duration> {
        let until = self.start? + STACKED_WAIT;
        if now >= until {
            self.picture = Picture::Whole;
            None
        } else {
            Some(until - now)
        }
    }
}

/// A split, sheet and title are still drawn while the opening body is empty.
pub(crate) fn empty_body(picture: Picture) -> Option<El> {
    (picture == Picture::Empty).then(|| vacant_body("opening-body"))
}

fn vacant_body(key: &str) -> El {
    rune::el().key(key).w_full().grow(1.).min_h(0.)
}

/// A rail destination opens as a unit. A pane of a Fonso opens by itself,
/// since its neighbours may be about another Fonso or have unrelated reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Key {
    Fleet,
    Rooms,
    Artifacts,
    Automations,
    Projects,
    Permissions,
    Computers,
    Vault,
    Usage,
    Catalog,
    Analytics(Tab),
    Settings(Page),
    Area(Component),
    Board(String),
    Chat(String),
    Cache(String),
}

impl Key {
    pub(super) fn for_pane(view: &str, component: Component, agent: Option<&str>) -> Option<Self> {
        use Component::*;

        match (view, component) {
            ("Fleet", Needs | Fleet) => Some(Self::Fleet),
            ("Rooms", RoomList | Room | RoomMembers) => Some(Self::Rooms),
            ("Artifacts", Artifacts | Reader) => Some(Self::Artifacts),
            ("Flows", Flows | FlowDetails) => Some(Self::Automations),
            ("Projects & Workspaces", Projects) => Some(Self::Projects),
            ("Permissions", Permissions) => Some(Self::Permissions),
            ("Computers", Computers | DeviceApprovals) => Some(Self::Computers),
            ("Sign-ins & keys", SignIns) => Some(Self::Vault),
            ("Usage", Quotas) => Some(Self::Usage),
            ("Catalog", Catalog | Package) => Some(Self::Catalog),
            (_, Board) => Some(Self::Board(agent?.to_owned())),
            (_, Chat | Transcript) => Some(Self::Chat(agent?.to_owned())),
            ("Transcripts", Cache) => Some(Self::Cache(agent?.to_owned())),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Openings {
    places: Vec<(Key, FirstPicture)>,
    wake: Option<Instant>,
    /// Whether this test is about a page that opens ([`plays`]).
    #[cfg(test)]
    played: bool,
}

impl Openings {
    fn picture(&self, key: &Key) -> Picture {
        self.places
            .iter()
            .find(|(held, _)| held == key)
            .map_or(Picture::Empty, |(_, first)| first.picture())
    }

    fn holds(&self, key: &Key) -> bool {
        self.places.iter().any(|(held, _)| held == key)
    }

    fn poll(&mut self, now: Instant, shown: Vec<(Key, bool)>) -> (bool, Option<Duration>) {
        // A visit that ended before anything appeared gets its full time
        // again. Once shown, a place no longer blanks on later visits.
        self.places.retain(|(key, first)| {
            first.picture() != Picture::Empty || shown.iter().any(|(held, _)| held == key)
        });
        let mut changed = false;
        let mut next = None;
        for (key, ready) in shown {
            let stacked = matches!(
                key,
                Key::Analytics(Tab::Overview | Tab::Plans) | Key::Settings(Page::Setup)
            );
            let index = self.places.iter().position(|(held, _)| *held == key);
            let index = index.unwrap_or_else(|| {
                self.places.push((key, FirstPicture::default()));
                self.places.len() - 1
            });
            let first = &mut self.places[index].1;
            let before = first.picture();
            let due = first.poll(now, true, ready);
            let due = if stacked && first.picture() == Picture::Waiting {
                first.release_stacked(now)
            } else {
                due
            };
            next = due.into_iter().chain(next).min();
            changed |= first.picture() != before;
        }
        if self.wake.is_some_and(|at| at <= now) {
            self.wake = None;
        }
        let due = next.filter(|&delay| self.wake.is_none_or(|at| now + delay < at));
        if let Some(delay) = due {
            self.wake = Some(now + delay);
        }
        (changed, due)
    }
}

/// Whether this window plays how a page opens. The app always does. The window
/// tests of this crate begin on a page the person has had open for a while: they
/// put a page's data in place directly, without the reads it would open with. A
/// test about the opening says so with [`play`], and the replays of a whole start
/// are in the crate above, which builds this one as the app does.
#[cfg(not(test))]
fn plays(_: &App, _: WindowId) -> bool {
    true
}

#[cfg(test)]
fn plays(s: &App, window: WindowId) -> bool {
    s.windows.get(window).opening.played
}

/// Has the first window play how its pages open.
#[cfg(test)]
pub(crate) fn play(s: &mut App) {
    Shown::apply(&mut s.windows.first_mut().opening, |opening| {
        opening.played = true;
        true
    });
}

fn linked(s: &App) -> bool {
    s.data.link.no_link_reason().is_none()
}

/// Whether the opening picture decides what this place shows. While the
/// connection is away, a place that was opening keeps standing as it is: a short
/// break changes nothing on a page. One that opens during the break has nothing
/// to wait for and says itself why it's empty.
fn decides(s: &InWindow, key: &Key) -> bool {
    !s.sample() && plays(s, s.id()) && (linked(s) || s.window().opening.holds(key))
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if !plays(s, window) || (!s.sample() && !linked(s)) {
        return false;
    }
    let shown = if !s.sample() && crate::source::quick_sessions::area::visit(s, window).is_none() {
        demands(s, window)
    } else {
        Vec::new()
    };
    let clock = tx.clock();
    let now = crate::state::opened() + Duration::from_secs_f64(clock.max(0.));
    let (mut changed, mut due) = (false, None);
    Shown::apply(&mut s.windows.get_mut(window).opening, |opening| {
        (changed, due) = opening.poll(now, shown);
        changed
    });
    if let Some(delay) = due {
        tx.wake_at(clock + delay.as_secs_f64());
    }
    changed
}

fn demands(s: &App, window: WindowId) -> Vec<(Key, bool)> {
    let view = s.view_of(window);
    let root = s.drawn_tree(window).0;
    let opening = Shown::peek(&s.windows.get(window).opening);
    let mut shown = Vec::new();
    for (pane, component) in root.panes() {
        let agent = view.root.pane_subject(pane).map(|(_, agent)| agent);
        let key = match component {
            Component::Analytics => Some(Key::Analytics(s.data.analytics.tab)),
            Component::Settings => super::settings::opening_page(s, window).map(Key::Settings),
            _ => Key::for_pane(&view.id, component, agent)
                .or_else(|| crate::area::opening_ready(component).map(|_| Key::Area(component))),
        };
        if let Some(key) = key
            && opening.picture(&key) != Picture::Whole
            && !shown.iter().any(|(held, _)| *held == key)
        {
            let ready = answers::ready(s, window, &key);
            shown.push((key, ready));
        }
    }
    shown
}

/// A framed page (such as a tab) supplies its own header and draws the
/// opening body in the same viewport that will hold its answers.
fn waiting_body(s: &InWindow, pane: u64, component: Component, key: &Key) -> Option<El> {
    if !decides(s, key) {
        return None;
    }
    let picture = s.window().opening.picture(key);
    if picture == Picture::Empty && answers::ready(s, s.id(), key) {
        return None;
    }
    empty_body(picture)
        .or_else(|| (picture == Picture::Waiting).then(|| reading_body(s, pane, component, key)))
}

pub(super) fn analytics_body(s: &InWindow, pane: u64) -> Option<El> {
    waiting_body(
        s,
        pane,
        Component::Analytics,
        &Key::Analytics(s.data.analytics.tab),
    )
}

pub(super) fn settings_body(s: &InWindow, pane: u64, page: Page) -> Option<El> {
    waiting_body(s, pane, Component::Settings, &Key::Settings(page))
}

pub(crate) fn area_body(s: &InWindow, pane: u64, component: Component) -> Option<El> {
    waiting_body(s, pane, component, &Key::Area(component))
}

fn reading_body(s: &InWindow, pane: u64, component: Component, key: &Key) -> El {
    let words = match key {
        Key::Settings(Page::Module(_) | Page::Values(..)) => {
            alfonso_core::panes::settings::MODULE_READING
        }
        _ => "Reading…",
    };
    super::notice_headed(s, pane, component, words, true)
        .body
        .key("opening-reading")
}

/// The same blank body and quiet reading note fit every sheet. A ready
/// neighbour can show in its own sheet once the common deadline has passed.
pub(crate) fn waiting_pane(
    s: &InWindow,
    pane: u64,
    component: Component,
    agent: Option<&str>,
) -> Option<Drawn> {
    // These panes leave their keyboard controls mounted and pass the
    // opening picture to the viewport inside them instead.
    if matches!(
        component,
        Component::Chat | Component::Catalog | Component::Projects | Component::Room
    ) {
        return None;
    }
    let body = pane_body(s, pane, component, agent)?;
    Some(Drawn {
        body,
        count: None,
        bare: false,
        trailing: None,
        recessed: matches!(
            component,
            Component::Artifacts
                | Component::Flows
                | Component::Permissions
                | Component::RoomList
                | Component::Computers
                | Component::DeviceApprovals
        ),
        column: None,
    })
}

pub(super) fn pane_body(
    s: &InWindow,
    pane: u64,
    component: Component,
    agent: Option<&str>,
) -> Option<El> {
    // Quietly: a pane keeps its page for as long as it stands, and a change of
    // the page's layout must not build every pane on it again.
    let page = &Shown::peek(&s.window().view).id;
    let key = Key::for_pane(page, component, agent)?;
    if !decides(s, &key) {
        return None;
    }
    let picture = s.window().opening.picture(&key);
    if picture == Picture::Empty && answers::ready(s, s.id(), &key) {
        return None;
    }
    let blank = empty_body(picture);
    if blank.is_none()
        && (picture != Picture::Waiting || answers::part_ready(s, s.id(), &key, component))
    {
        return None;
    }
    Some(blank.unwrap_or_else(|| {
        // The two Computers sheets open together, with one reading line in
        // the main sheet and the approvals sheet still holding its space.
        if key == Key::Computers
            && component == Component::DeviceApprovals
            && s.shown_panes(s.id())
                .iter()
                .any(|(_, component)| *component == Component::Computers)
        {
            vacant_body("opening-held")
        } else {
            reading_body(s, pane, component, &key)
        }
    }))
}

pub(crate) fn chat_words(s: &InWindow, pane: u64, agent: &str) -> Option<El> {
    pane_body(s, pane, Component::Chat, Some(agent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_settles_once_per_window_on_an_answer_or_the_deadline() {
        let opened = Instant::now();
        let later = opened + Duration::from_millis(200);
        let deadline = opened + WAIT;
        let mut first = FirstPicture::default();
        let mut second = FirstPicture::default();

        assert_eq!(first.poll(opened, true, false), Some(WAIT));
        assert_eq!(second.poll(later, true, false), Some(WAIT));
        assert_eq!(first.picture(), Picture::Empty);
        assert_eq!(first.poll(deadline, true, false), None);
        assert_eq!(first.picture(), Picture::Waiting);
        assert_eq!(second.picture(), Picture::Empty);
        assert_eq!(first.poll(deadline + WAIT, true, false), None);
        assert_eq!(first.picture(), Picture::Waiting);
        assert_eq!(first.poll(deadline + WAIT, true, true), None);
        assert_eq!(first.picture(), Picture::Whole);
        // A failure is an answer, and does not keep the other window waiting.
        assert_eq!(second.poll(deadline, true, true), None);
        assert_eq!(second.picture(), Picture::Whole);
        assert_eq!(second.poll(deadline, true, false), None);
        assert_eq!(second.picture(), Picture::Whole);

        let mut held = FirstPicture::default();
        assert_eq!(held.poll(opened, true, true), None);
        assert_eq!(held.picture(), Picture::Whole);

        let mut window = Openings::default();
        let mut other = Openings::default();
        assert_eq!(
            window.poll(opened, vec![(Key::Fleet, false)]),
            (false, Some(WAIT))
        );
        assert_eq!(window.poll(later, vec![(Key::Fleet, false)]), (false, None));
        assert_eq!(other.poll(later, vec![(Key::Fleet, true)]), (true, None));
        assert_eq!(window.picture(&Key::Fleet), Picture::Empty);
        assert_eq!(other.picture(&Key::Fleet), Picture::Whole);
        assert_eq!(
            window.poll(deadline, vec![(Key::Fleet, false)]),
            (true, None)
        );
        assert_eq!(window.picture(&Key::Fleet), Picture::Waiting);

        let mut stacked = FirstPicture::default();
        stacked.poll(opened, true, false);
        stacked.poll(deadline, true, false);
        assert_eq!(stacked.release_stacked(deadline), Some(STACKED_WAIT - WAIT));
        assert_eq!(stacked.release_stacked(opened + STACKED_WAIT), None);
        assert_eq!(stacked.picture(), Picture::Whole);
    }
}
