//! One visit to a quick session: the panes a window draws it in, taken from
//! the page under it, and what the person did to them there.
//!
//! A quick session has no layout of its own. Its panes are a copy of the
//! page's panes that a quick session can have (`views::session::project`),
//! and nothing done to them is written to the page: which tab a pane shows,
//! the zoom, where a divider was dragged to, the Chat's width, where a pane
//! was scrolled to and which one had the keyboard all live here. A visit
//! starts when a window shows a session it wasn't showing, and goes with the
//! window's Back steps, so Back finds the session as the person left it and
//! choosing it afresh starts clean.
//!
//! The panes keep the page's pane ids only to be told apart when the page
//! changes under them ([`Visit::follow`]). They are never drawn under those
//! ids: the page's own panes have them, another visit of the same session has
//! them again, and the default page's are the small numbers a real page uses
//! too. Each pane is drawn under a number of its own that no other pane in
//! the app has or gets again, and everything a window keeps for a pane (its
//! element's key, the keyboard, its chat's reader and folds, its measured
//! size) is kept by that number.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use alfonso_core::panes::quick_sessions::VersionNotice;
use alfonso_core::views::session::{Availability, project};
use alfonso_core::views::{Axis, Child, Component, Extent, Node, drag_gap, shown_tree};
use alfonso_core::window_keys;

use super::super::chats::{Head, ShownChat};
use crate::chat::levels::Width;
use crate::chat::pane::FoldChoice;
use crate::views::NodeView as _;

/// Where the panes of a visit were taken from. Two sources number their
/// panes on their own, so a pane id says nothing across them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// This group of the page the session stands over.
    Group(u64),
    /// The group of the app's default page, where the page under the session
    /// has no group with a chat.
    Default,
}

/// The panes a quick session is drawn in, by the ids of `source`'s own
/// panes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Projection {
    pub(crate) source: Source,
    pub(crate) root: Node,
}

impl Projection {
    /// The panes of `body`, a group of `source` with a chat, that a quick
    /// session can have. Chat goes to pane `hint` where that pane has one.
    pub(crate) fn of(
        source: Source,
        body: &Node,
        hint: Option<u64>,
        available: Availability,
    ) -> Self {
        Self {
            source,
            root: project(body, hint, available),
        }
    }

    /// Whether some pane has `component`, shown or behind another tab.
    fn holds(&self, component: Component) -> bool {
        self.root
            .panes()
            .into_iter()
            .any(|(id, shown)| shown == component || self.root.tabs_of(id).contains(&component))
    }
}

/// Whether pane `id` of `body` has a chat among its tabs.
pub(crate) fn holds_chat(body: &Node, id: u64) -> bool {
    matches!(body.find(id), Some(Node::Pane { component, tabs, .. })
        if component.is_chat() || tabs.iter().any(|tab| tab.is_chat()))
}

/// Whether some pane of `body` has a chat among its tabs.
pub(crate) fn has_chat(body: &Node) -> bool {
    body.panes().iter().any(|(id, _)| holds_chat(body, *id))
}

/// What a visit makes of the page's Cache panes. It is settled once in a
/// visit, so the other panes make way for them, or close up over them, no
/// more than once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CachePanes {
    /// It has none, whatever the page gets: the page had none when the visit
    /// began, nothing stores the session's model steps, or another session
    /// could own them.
    LeftOut,
    /// Their room is kept, and they say that the cache is unavailable, until
    /// the computer's whole list says whether the stored steps are the
    /// session's own (`super::super::cache`).
    Undecided,
    /// They stay for the whole visit, and show the stored steps while those
    /// are surely the session's own.
    Kept,
}

/// Which panes a menu or a control was made for: the visit, how often Back
/// had shown it again by then, the source its panes came from, counted from
/// the visit's first, and how often they changed since. An action made for
/// other panes than the ones shown now does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct At {
    visit: u64,
    showing: u64,
    epoch: u64,
    revision: u64,
}

/// The panes of one visit while they come from one source. What a window
/// keeps by a split's place among its panes is kept under this as well, since
/// the page under the session has splits at the same places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Space {
    visit: u64,
    epoch: u64,
}

impl At {
    pub(crate) fn space(self) -> Space {
        Space {
            visit: self.visit,
            epoch: self.epoch,
        }
    }

    /// Whether `other` is of the same visit, shown ever since, its panes from
    /// the same source. The panes may have changed.
    pub(crate) fn same_source(self, other: Self) -> bool {
        (self.visit, self.showing, self.epoch) == (other.visit, other.showing, other.epoch)
    }
}

/// The one mounted pane a hold on Stop was begun in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mounted {
    visit: u64,
    epoch: u64,
    pane: u64,
}

/// What Rune, the framework that draws the window, drops of a pane it no
/// longer draws, for Back to put back.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Kept {
    /// The parts of the chat the person opened or shut.
    pub(crate) folds: HashMap<String, FoldChoice>,
    /// The first row in sight where a list was scrolled away from its end.
    pub(crate) row: Option<KeptRow>,
    /// Whether the keyboard was in the chat's message box.
    pub(crate) in_box: bool,
}

/// A row Back puts a pane's list back at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeptRow {
    /// The element that holds the list's rows, and the row in it.
    pub(crate) list: String,
    pub(crate) row: String,
    /// How far the row's top stood below the viewport's.
    pub(crate) at: f32,
}

/// The sizes the person gave a split by dragging one of its dividers. They
/// hold only while the split is the one they were given to: with the same
/// panes in the same places, each still fixed or still sharing the room.
#[derive(Clone, Debug, PartialEq)]
struct Resized {
    axis: Axis,
    sizes: Vec<Extent>,
    /// The panes under each child of the split, by the source's own ids.
    panes: Vec<Vec<u64>>,
}

impl Resized {
    fn of(axis: Axis, children: &[Child], source: &[Child]) -> Self {
        Self {
            axis,
            sizes: children.iter().map(|child| child.size).collect(),
            panes: panes_under(source),
        }
    }

    fn fits(&self, axis: Axis, children: &[Child]) -> bool {
        let same_kind = |(size, child): (&Extent, &Child)| {
            std::mem::discriminant(size) == std::mem::discriminant(&child.size)
        };
        self.axis == axis
            && self.panes == panes_under(children)
            && self.sizes.iter().zip(children).all(same_kind)
    }
}

/// The panes under each of `children`, in reading order.
fn panes_under(children: &[Child]) -> Vec<Vec<u64>> {
    children
        .iter()
        .map(|child| child.node.panes().into_iter().map(|(id, _)| id).collect())
        .collect()
}

/// A divider being dragged: the gap after child `at` of the split at `path`,
/// the sizes its children had when the drag began and the least each may be
/// dragged to, and what the person had given the split before.
#[derive(Clone, Debug, PartialEq)]
struct Drag {
    path: String,
    at: usize,
    sizes: Vec<f32>,
    least: Vec<f32>,
    before: Option<Resized>,
}

/// How far down a pane that scrolls as a whole is scrolled, written as it
/// scrolls. No draw reads it: it is only for Back.
type Scrolled = Rc<Cell<f32>>;

/// The panes of a visit while they come from one source.
#[derive(Clone, Debug, PartialEq)]
struct Epoch {
    number: u64,
    revision: u64,
    projection: Projection,
    /// The number each of the projection's panes is drawn under, by the
    /// pane's id in the source.
    numbers: BTreeMap<u64, u64>,
    /// The tab the person picked in a pane, by the pane's drawn number.
    picks: BTreeMap<u64, Component>,
    /// The splits whose dividers the person dragged, by the split's path.
    resized: BTreeMap<String, Resized>,
    drag: Option<Drag>,
    /// The panes as drawn: under their drawn numbers, with the picks and the
    /// person's own sizes.
    drawn: Node,
    zoom: Option<u64>,
    /// The pane with the keyboard, and the one that had it last.
    focused: Option<u64>,
    last_focused: Option<u64>,
    /// The pane that has the keyboard itself, not a control inside it.
    rooted: Option<u64>,
    kept: HashMap<u64, Kept>,
    /// How far each pane is scrolled, by the pane and what it shows.
    scrolled: Vec<(u64, Component, Scrolled)>,
}

/// A persona that was updated between the review of a session's first message
/// and the session's start, by the title the form showed it with.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Updated {
    pub(crate) persona: String,
    pub(crate) version: VersionNotice,
}

/// One visit to a quick session in one window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Visit {
    serial: u64,
    /// How often Back has shown it again. What was opened in one showing
    /// means nothing in the next, though the window left it for an instant.
    showing: u64,
    /// The session, by the row it was opened from.
    pub(crate) shown: ShownChat,
    /// What that row last said of the session while it was proved. Never
    /// another row's words.
    pub(crate) known: Option<Head>,
    /// Set in the visit that opened as the first message made the session,
    /// when its persona was updated just before. Its message box says so.
    pub(crate) updated: Option<Updated>,
    /// Set in the visit that opened as the first message made the session,
    /// whose row came with the answer to that message.
    pub(crate) made_here: bool,
    /// How wide the Chat's column is in this visit.
    pub(crate) width: Width,
    cache: CachePanes,
    /// The pane to give the keyboard to, where the pane or the control that
    /// had it went with the Cache.
    refocus: Option<u64>,
    /// The page's pane with the keyboard when the visit began.
    entered_from: Option<u64>,
    /// The version of the window's copy of its page the panes were last
    /// worked out from (`Shown::version`).
    page_seen: u64,
    epoch: Epoch,
}

/// Gives out the numbers panes are drawn under. They start far above any
/// page's pane ids and below the few numbers the dialogs' readers use at the
/// very top, and none is given twice.
#[derive(Debug)]
pub(crate) struct Numbers(u64);

/// Every number given to a visit's pane is above this one.
const BELOW_NUMBERS: u64 = 1 << 62;

/// Whether `pane` is a number a visit's pane was drawn under, of any visit.
pub(crate) fn is_numbered(pane: u64) -> bool {
    // The dialogs' readers have the highest numbers there are.
    pane > BELOW_NUMBERS && pane < u64::MAX - (1 << 32)
}

impl Default for Numbers {
    fn default() -> Self {
        Self(BELOW_NUMBERS)
    }
}

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

impl Epoch {
    fn new(number: u64, projection: Projection, numbers: &mut Numbers) -> Self {
        let mut epoch = Self {
            number,
            revision: 0,
            drawn: projection.root.clone(),
            projection,
            numbers: BTreeMap::new(),
            picks: BTreeMap::new(),
            resized: BTreeMap::new(),
            drag: None,
            zoom: None,
            focused: None,
            last_focused: None,
            rooted: None,
            kept: HashMap::new(),
            scrolled: Vec::new(),
        };
        epoch.draw(numbers);
        epoch
    }

    /// Works out the drawn panes from the projection, the picks and the
    /// person's own sizes. A pane that was there keeps its number, and with
    /// it everything kept by that number; what was kept for a pane that has
    /// gone goes too. A drag of a divider ends, as if it had never begun.
    fn draw(&mut self, numbers: &mut Numbers) {
        self.end_drag(true);
        let before = std::mem::take(&mut self.numbers);
        self.numbers = self
            .projection
            .root
            .panes()
            .into_iter()
            .map(|(id, _)| {
                let number = before.get(&id).copied().unwrap_or_else(|| numbers.next());
                (id, number)
            })
            .collect();
        self.drawn = renumbered(&self.projection.root, &self.numbers);
        let drawn = &mut self.drawn;
        self.picks.retain(|pane, tab| {
            drawn.tabs_of(*pane).contains(tab) && {
                drawn.show_tab(*pane, *tab);
                true
            }
        });
        let source = &self.projection.root;
        self.resized.retain(|path, held| {
            source
                .split_at(path)
                .is_some_and(|(axis, children)| held.fits(axis, children))
        });
        for (path, held) in &self.resized {
            resize(&mut self.drawn, path, &held.sizes);
        }
        let there = |pane: &u64| self.drawn.find(*pane).is_some();
        self.scrolled.retain(|(pane, ..)| there(pane));
        self.zoom = self.zoom.filter(there);
        self.focused = self.focused.filter(there);
        self.last_focused = self.last_focused.filter(there);
        self.rooted = self.rooted.filter(there);
        self.kept.retain(|pane, _| there(pane));
        for (pane, shown) in self.drawn.panes() {
            for tab in self.drawn.tabs_of(pane).into_iter().chain([shown]) {
                let held =
                    |(of, tabbed, _): &(u64, Component, Scrolled)| (*of, *tabbed) == (pane, tab);
                if !self.scrolled.iter().any(held) {
                    self.scrolled.push((pane, tab, Scrolled::default()));
                }
            }
        }
    }

    /// Ends the drag of a divider. One called off puts back the sizes the
    /// split had when it began.
    fn end_drag(&mut self, called_off: bool) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if called_off {
            let sizes = match &drag.before {
                Some(held) => Some(held.sizes.clone()),
                None => self
                    .projection
                    .root
                    .split_at(&drag.path)
                    .map(|(_, children)| children.iter().map(|child| child.size).collect()),
            };
            if let Some(sizes) = sizes {
                resize(&mut self.drawn, &drag.path, &sizes);
            }
            match drag.before {
                Some(held) => self.resized.insert(drag.path, held),
                None => self.resized.remove(&drag.path),
            };
        }
        true
    }
}

/// Gives the children of the split at `path` of `root` the sizes `sizes`.
fn resize(root: &mut Node, path: &str, sizes: &[Extent]) {
    if let Some(children) = root.split_mut(path)
        && children.len() == sizes.len()
    {
        for (child, size) in children.iter_mut().zip(sizes) {
            child.size = *size;
        }
    }
}

/// `node` with each pane's id replaced by its number in `numbers`.
fn renumbered(node: &Node, numbers: &BTreeMap<u64, u64>) -> Node {
    let mut node = node.clone();
    number(&mut node, numbers);
    node
}

fn number(node: &mut Node, numbers: &BTreeMap<u64, u64>) {
    match node {
        Node::Pane { id, .. } => *id = numbers[id],
        Node::Split { children, .. } => {
            for child in children {
                number(&mut child.node, numbers);
            }
        }
        Node::Group { root, .. } => number(root, numbers),
    }
}

impl Visit {
    pub(crate) fn new(
        serial: u64,
        shown: ShownChat,
        entered_from: Option<u64>,
        page_seen: u64,
        projection: Projection,
        numbers: &mut Numbers,
    ) -> Self {
        // Cache is among the panes only where the page had it and the session
        // may have it.
        let cache = if projection.holds(Component::Cache) {
            CachePanes::Undecided
        } else {
            CachePanes::LeftOut
        };
        Self {
            serial,
            showing: 0,
            shown,
            known: None,
            updated: None,
            made_here: false,
            width: Width::default(),
            cache,
            refocus: None,
            entered_from,
            page_seen,
            epoch: Epoch::new(0, projection, numbers),
        }
    }

    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    pub(crate) fn at(&self) -> At {
        At {
            visit: self.serial,
            showing: self.showing,
            epoch: self.epoch.number,
            revision: self.epoch.revision,
        }
    }

    /// Back shows the visit again.
    pub(super) fn show_again(&mut self) {
        self.showing += 1;
    }

    /// What it makes of the page's Cache panes.
    pub(crate) fn cache(&self) -> CachePanes {
        self.cache
    }

    /// Its Cache panes stay for the whole visit.
    pub(super) fn keep_cache(&mut self) {
        self.cache = CachePanes::Kept;
    }

    /// It has no Cache pane from now on, and `projection` is what the page
    /// gives without one. The visit goes on: a pane that has other tabs shows
    /// the first of them where it showed Cache, and keeps its zoom and the
    /// keyboard; where the pane is gone, its zoom goes with it and the
    /// keyboard moves to the Chat's pane. Returns whether the panes changed.
    pub(super) fn drop_cache(&mut self, projection: Projection, numbers: &mut Numbers) -> bool {
        self.cache = CachePanes::LeftOut;
        let before = self.at();
        let on_cache: Vec<u64> = self
            .epoch
            .drawn
            .panes()
            .into_iter()
            .filter(|(_, shown)| *shown == Component::Cache)
            .map(|(pane, _)| pane)
            .collect();
        let (focused, last, rooted) = (
            self.epoch.focused,
            self.epoch.last_focused,
            self.epoch.rooted,
        );
        if !self.follow(projection, numbers) {
            return false;
        }
        if !self.at().same_source(before) {
            return true;
        }
        let at = self.at();
        for pane in &on_cache {
            if let Some(first) = self.epoch.drawn.tabs_of(*pane).first() {
                self.pick(at, *pane, *first);
            }
        }
        let chat = self.chat_pane();
        if last.is_some_and(|pane| !self.holds(pane)) {
            self.epoch.last_focused = Some(chat);
        }
        self.refocus = focused.and_then(|pane| {
            if !self.holds(pane) {
                Some(chat)
            } else {
                // The control inside it that had the keyboard is gone.
                (on_cache.contains(&pane) && rooted != Some(pane)).then_some(pane)
            }
        });
        true
    }

    /// Whether the window is still to give a pane the keyboard
    /// ([`Self::take_refocus`]).
    pub(super) fn refocuses(&self) -> bool {
        self.refocus.is_some()
    }

    /// The pane the window is to give the keyboard to now, told once.
    pub(super) fn take_refocus(&mut self) -> Option<u64> {
        self.refocus.take()
    }

    /// Pane `pane` as it is mounted now.
    pub(crate) fn mounted(&self, pane: u64) -> Mounted {
        Mounted {
            visit: self.serial,
            epoch: self.epoch.number,
            pane,
        }
    }

    /// Whether the pane `mounted` names still shows the Chat it was mounted
    /// with: not once another tab shows there, or another pane is zoomed.
    pub(crate) fn still_mounted(&self, mounted: &Mounted) -> bool {
        *mounted == self.mounted(mounted.pane) && self.chat_shown() == Some(mounted.pane)
    }

    pub(crate) fn space(&self) -> Space {
        self.at().space()
    }

    /// The name a window's readers of this visit's panes are kept under,
    /// where a page's are kept under the page's id.
    pub(crate) fn readers_key(&self) -> String {
        format!("quick session {}.{}", self.serial, self.epoch.number)
    }

    pub(crate) fn source(&self) -> Source {
        self.epoch.projection.source
    }

    #[cfg(test)]
    pub(crate) fn projection(&self) -> &Projection {
        &self.epoch.projection
    }

    /// The pane the person was in on the page when the visit began.
    pub(crate) fn entered_from(&self) -> Option<u64> {
        self.entered_from
    }

    /// The id, in the source, of the pane that has the Chat.
    pub(crate) fn winner(&self) -> u64 {
        let root = &self.epoch.projection.root;
        root.panes()
            .into_iter()
            .map(|(id, _)| id)
            .find(|id| holds_chat(root, *id))
            .expect("a projection always keeps one Chat")
    }

    /// The pane that has the Chat, by its drawn number.
    pub(crate) fn chat_pane(&self) -> u64 {
        self.epoch.numbers[&self.winner()]
    }

    /// The panes as drawn, zoomed to one or whole.
    pub(crate) fn tree(&self) -> &Node {
        shown_tree(&self.epoch.drawn, self.epoch.zoom, None).0
    }

    /// Whether `pane` shows `component` in the window now: it is drawn, and
    /// that is its tab.
    pub(crate) fn shows(&self, pane: u64, component: Component) -> bool {
        matches!(self.tree().find(pane), Some(Node::Pane { component: shown, .. })
            if *shown == component)
    }

    /// The pane that has the Chat, while the Chat is what it shows and it is
    /// drawn.
    pub(crate) fn chat_shown(&self) -> Option<u64> {
        Some(self.chat_pane()).filter(|pane| self.shows(*pane, Component::Chat))
    }

    /// The pane whose header names the session: the one that has the Chat,
    /// whichever of its tabs shows, or the one zoomed to, which is all the
    /// window draws then.
    pub(crate) fn named_in(&self) -> u64 {
        self.epoch.zoom.unwrap_or_else(|| self.chat_pane())
    }

    /// The numbers its panes are drawn under.
    pub(crate) fn panes(&self) -> impl Iterator<Item = u64> {
        self.epoch.numbers.values().copied()
    }

    /// Whether the visit has a pane drawn under `pane`.
    pub(crate) fn holds(&self, pane: u64) -> bool {
        self.epoch.drawn.find(pane).is_some()
    }

    pub(crate) fn zoomed(&self) -> Option<u64> {
        self.epoch.zoom
    }

    pub(crate) fn focused(&self) -> Option<u64> {
        self.epoch.focused
    }

    /// The pane Back gives the keyboard to: the last one that had it, while
    /// it is drawn.
    pub(crate) fn last_focused(&self) -> Option<u64> {
        let pane = self.epoch.focused.or(self.epoch.last_focused)?;
        self.tree().find(pane).is_some().then_some(pane)
    }

    pub(crate) fn kept(&self, pane: u64) -> Option<&Kept> {
        self.epoch.kept.get(&pane)
    }

    /// Changes what is kept of `pane` for Back.
    pub(crate) fn keep(&mut self, pane: u64, change: impl FnOnce(&mut Kept)) {
        if self.holds(pane) {
            change(self.epoch.kept.entry(pane).or_default());
        }
    }

    /// Every row Back puts a list back at.
    pub(crate) fn kept_rows(&self) -> impl Iterator<Item = &KeptRow> {
        self.epoch
            .kept
            .values()
            .filter_map(|kept| kept.row.as_ref())
    }

    /// Where `pane` notes how far down it is scrolled while it shows
    /// `component`.
    pub(crate) fn scroll_of(&self, pane: u64, component: Component) -> Option<Scrolled> {
        self.epoch
            .scrolled
            .iter()
            .find(|(of, shown, _)| (*of, *shown) == (pane, component))
            .map(|(_, _, at)| at.clone())
    }

    /// Notes that `pane` took or lost the keyboard.
    pub(crate) fn focus(&mut self, pane: u64, on: bool) {
        if !self.holds(pane) {
            return;
        }
        if on {
            self.epoch.focused = Some(pane);
            self.epoch.last_focused = Some(pane);
        } else if self.epoch.focused == Some(pane) {
            self.epoch.focused = None;
        }
    }

    /// The pane that has the keyboard itself.
    pub(crate) fn rooted(&self) -> Option<u64> {
        self.epoch.rooted
    }

    /// Notes that `pane` itself, not a control inside it, took or lost the
    /// keyboard. Returns whether that changed which one has it.
    pub(crate) fn root(&mut self, pane: u64, on: bool) -> bool {
        let before = self.epoch.rooted;
        if on && self.holds(pane) {
            self.epoch.rooted = Some(pane);
        } else if !on && before == Some(pane) {
            self.epoch.rooted = None;
        }
        self.epoch.rooted != before
    }

    /// The window shows something else: no pane has the keyboard, and no
    /// divider is held. What the panes note of their scrolling as they go is
    /// no longer this visit's, and where their lists stand now is still to
    /// be noted ([`super::keep_row`]).
    pub(crate) fn blur(&mut self) {
        for kept in self.epoch.kept.values_mut() {
            kept.row = None;
        }
        self.epoch.focused = None;
        self.epoch.rooted = None;
        self.refocus = None;
        self.epoch.end_drag(true);
        for (_, _, at) in &mut self.epoch.scrolled {
            *at = Rc::new(Cell::new(at.get()));
        }
    }

    /// A divider press: holds the gap after child `at` of the split at
    /// `path`, whose children are now `sizes` long and may be dragged to
    /// `least`, for a divider drawn at `drawn_at`.
    pub(crate) fn hold_gap(
        &mut self,
        drawn_at: At,
        path: &str,
        at: usize,
        sizes: Vec<f32>,
        least: Vec<f32>,
    ) -> bool {
        if drawn_at != self.at() || self.epoch.drawn.split_at(path).is_none() {
            return false;
        }
        self.epoch.end_drag(true);
        self.epoch.drag = Some(Drag {
            path: path.to_owned(),
            at,
            sizes,
            least,
            before: self.epoch.resized.get(path).cloned(),
        });
        true
    }

    /// The gap a divider is held at: its split's path and its place there.
    pub(crate) fn held_gap(&self) -> Option<(&str, usize)> {
        let drag = self.epoch.drag.as_ref()?;
        Some((&drag.path, drag.at))
    }

    /// Moves the held gap `by` points from where the drag began, or changes
    /// nothing when `path` and `at` name another gap: the panes may have
    /// changed under the press. Returns whether the panes' sizes changed.
    pub(crate) fn drag_gap(&mut self, path: &str, at: usize, by: f32) -> bool {
        if self.held_gap() != Some((path, at)) {
            return false;
        }
        let Epoch {
            drag: Some(drag),
            drawn,
            projection,
            resized,
            ..
        } = &mut self.epoch
        else {
            return false;
        };
        let Some((axis, source)) = projection.root.split_at(path) else {
            return false;
        };
        let Some(children) = drawn.split_mut(path) else {
            return false;
        };
        // A press that moves nothing is no resize.
        if by == 0. && !resized.contains_key(path) {
            return false;
        }
        drag_gap(children, &drag.sizes, &drag.least, at, by);
        let now = Resized::of(axis, children, source);
        let changed = resized.get(path) != Some(&now);
        if changed {
            resized.insert(path.to_owned(), now);
        }
        changed
    }

    /// The press on a divider ended. One called off puts the sizes back.
    pub(crate) fn drop_gap(&mut self, path: &str, at: usize, called_off: bool) -> bool {
        self.held_gap() == Some((path, at)) && self.epoch.end_drag(called_off)
    }

    /// Zooms to `pane`, or back out of it, for a control made at `at`.
    /// Returns whether anything changed.
    pub(crate) fn toggle_zoom(&mut self, at: At, pane: u64) -> bool {
        if at != self.at() || !self.holds(pane) {
            return false;
        }
        self.epoch.zoom = (self.epoch.zoom != Some(pane)).then_some(pane);
        true
    }

    /// Shows `tab` in `pane`, for a control made at `at`. Returns whether
    /// anything changed.
    pub(crate) fn pick(&mut self, at: At, pane: u64, tab: Component) -> bool {
        if at != self.at() || !self.epoch.drawn.show_tab(pane, tab) {
            return false;
        }
        self.epoch.picks.insert(pane, tab);
        true
    }

    /// The tab after the one `pane` shows, where it is drawn with tabs.
    pub(crate) fn next_tab(&self, pane: u64) -> Option<Component> {
        let (shown, tabs) = self.tree().pane_tabs(pane)?;
        let at = tabs.iter().position(|tab| *tab == shown)?;
        window_keys::step(tabs.len(), Some(at), 1).map(|next| tabs[next])
    }

    /// Brings the Chat into sight for a control made at `at` in `pane`: it
    /// shows in the pane that has it, and a zoom that hid it, or that
    /// `pane` was in, ends. Returns the Chat's pane, or none for a control
    /// made for other panes than the ones shown now.
    pub(crate) fn bring_chat(&mut self, at: At, pane: u64) -> Option<u64> {
        if at != self.at() || !self.holds(pane) {
            return None;
        }
        let chat = self.chat_pane();
        self.pick(at, chat, Component::Chat);
        self.epoch.zoom = None;
        Some(chat)
    }

    /// Whether the panes were last worked out from version `page` of the
    /// window's page, noting that they are now. A window's page has another
    /// version only once something of it changed.
    pub(crate) fn saw_page(&mut self, page: u64) -> bool {
        std::mem::replace(&mut self.page_seen, page) == page
    }

    /// The page under the session changed, and `projection` is what it gives
    /// now. Panes from the same source keep what the person did to them;
    /// panes from another source start afresh. Returns whether the panes
    /// changed.
    pub(crate) fn follow(&mut self, projection: Projection, numbers: &mut Numbers) -> bool {
        if projection == self.epoch.projection {
            return false;
        }
        if projection.source == self.source() {
            self.epoch.projection = projection;
            self.epoch.revision += 1;
            self.epoch.draw(numbers);
        } else {
            self.epoch = Epoch::new(self.epoch.number + 1, projection, numbers);
        }
        true
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
