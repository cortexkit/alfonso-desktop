//! The Flows tab: one list of everything the Alfonso has and can use in
//! the way of flows, in sections: its copies by where each stands (Active,
//! Paused, Waiting for approval, On hold, Off, Needs attention, History), the
//! Catalog flows ready to add, the kinds it can use (Available, in its
//! Automatic, On demand and Other groups), the other choices and those this
//! computer can't serve. A section with nothing in it is left out, except
//! Active and Available. Before the Alfonso exists (the hire form and its
//! preview) it has no copies, so only the kinds and choices show.
//!
//! Every section heading, kind group, copy and copy's open disclosure is one
//! item of a single list that Rune builds only near sight, each item keyed
//! by what it shows, never by where it stands. What is open, where the list
//! was scrolled and which of its controls last held the keyboard are kept
//! per opening of the page by those keys, so they survive another tab being
//! shown. A count of active copies takes the list and the keyboard to the
//! first of them, opening Active if it was closed, and changes nothing
//! else.
//!
//! What each row says, and where it stands, is core's
//! (`panes::persona_config::flow_groups` and `copies`); this module only
//! lays those out.
//!
//! A declaration's one Turn off or Turn on stands where core places it: in
//! a copy's open disclosure, or on the declaration's own row. A press sends
//! core's request through the input gate only while the same switch, drawn
//! from the same reads, still stands there now. A copy's disclosure also
//! opens the copy in the Flows place, closing the page, but only while the
//! page holds nothing unsaved.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use alfonso_core::panes::details_dialog::elsewhere::{self, Away};
use alfonso_core::panes::details_dialog::flows::{NONE, READING, SWITCH_REFUSED, persona_failure};
use alfonso_core::panes::flows::{NameClock, standing_line};
use alfonso_core::panes::persona_config::copies::words::{self as copy_words, CopyWords};
use alfonso_core::panes::persona_config::copies::{
    self, APPROVAL, ATTENTION, CopyRow, Declared, Home, Host, Kept, OFF, ON_HOLD, PAUSED, Read,
    Sources, Switch, SwitchState, Tally,
};
use alfonso_core::panes::persona_config::flow_groups::{
    self, FlowGroups, FlowRow, Identity, ON_DEMAND, OTHER_CHOICES, OTHER_RUNS, READY, UNAVAILABLE,
};
use alfonso_core::panes::persona_config::{
    self as rules, AUTOMATIC, Context, Mode, Row, SAVING, Tab, Tag,
};
use alfonso_core::wire::agent_configuration::{Configuration, Persona};
use alfonso_core::wire::flows::Flows;
use alfonso_core::wire::persona_flows::{Kind as DeclarationKind, List, Persona as ListPersona};
use rune::{Key, KeyEvent, Mods, Tx};

use super::{Opened, opened, opened_mut, showing};
use crate::source::flow_reads::Homes;
use crate::state::{App, WindowId};

mod draw;

#[cfg(test)]
pub(super) use draw::OVERSCAN;
pub(super) use draw::list;

/// The list's rows, which a count's press and the arrows scroll among.
pub(crate) const ROWS: &str = "persona-config-flows-rows";

/// A value the list's handlers write outside a draw, which shows nothing
/// itself and so draws nothing again when it changes.
pub(crate) type Shared<T> = Rc<RefCell<T>>;

/// How the tab stands in one opening of the page: what the person opened
/// or closed, where the list was scrolled when another tab was shown, and
/// which of its controls last held the keyboard. Each is kept by the key of
/// what it is about, so it follows a row wherever the reads place it.
#[derive(Default)]
pub(crate) struct View {
    /// The parts whose disclosure the person turned from how it first
    /// shows: a section closed, a kind group or a copy opened.
    turned: BTreeSet<String>,
    /// The item at the top of the list, and how far its top stood from the
    /// list's, when another tab was shown. Written outside a draw.
    anchor: Shared<Option<(String, f32)>>,
    /// The control in the list that last held the keyboard. Written as the
    /// keyboard moves, outside a draw.
    focus: Shared<Option<String>>,
    /// The declarations turned on from their own row in this opening whose
    /// copy hasn't returned yet: each keeps a row waiting for it.
    kept: Kept,
    /// The binding the Alfonso was read through when they were turned on:
    /// the number of the connection, to this computer or a paired one, the
    /// app reads it through. Nothing kept for one binding stands in
    /// another.
    kept_at: Option<u64>,
    switch_faces: std::collections::BTreeMap<String, SwitchFace>,
}

struct SwitchFace {
    drawn: Toggle,
    copies: Vec<String>,
    wait: crate::ui::action::Waiting,
}

const SWITCH_WAKE: rune::WakeKey = rune::WakeKey::new(0x5045_5253_464c_4f57);

fn switch_face<'a>(s: &'a crate::state::InWindow, toggle: &Toggle) -> Option<&'a SwitchFace> {
    let face = opened(s, s.id())?
        .flows
        .switch_faces
        .get(&toggle.switch.request.package)?;
    (face.drawn.switch.host == toggle.switch.host
        && face.drawn.stamp.binding == toggle.stamp.binding)
        .then_some(face)
}

fn copy_face<'a>(s: &'a crate::state::InWindow, id: &str) -> Option<&'a SwitchFace> {
    opened(s, s.id())?
        .flows
        .switch_faces
        .values()
        .find(|face| face.copies.iter().any(|copy| copy == id))
}

pub(super) fn poll_switch_faces(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    use crate::ui::action::Waiting;
    let Some(page) = opened(s, here) else {
        tx.cancel_wake(SWITCH_WAKE);
        return false;
    };
    if page.flows.switch_faces.is_empty() {
        return false;
    }
    let now = crate::gate::now(s);
    let shown = page.shows(Tab::Flows);
    let updates: Vec<_> = page
        .flows
        .switch_faces
        .iter()
        .filter_map(|(package, face)| {
            let agent = &face.drawn.switch.request.agent;
            let pending = shown
                && s.data.binding_number(agent) == face.drawn.stamp.binding
                && !s.data.flows.persona_switch_open(agent, package)
                && s.data.flows.persona_held(agent).failed.is_none();
            let next = if pending {
                face.wait.advance(now)
            } else {
                Waiting::Ready
            };
            (next != face.wait).then(|| (package.clone(), next))
        })
        .collect();
    let changed = !updates.is_empty();
    if changed {
        let held = &mut opened_mut(s, here).unwrap().flows.switch_faces;
        for (package, next) in updates {
            if next.busy() {
                held.get_mut(&package).unwrap().wait = next;
            } else {
                held.remove(&package);
            }
        }
    }
    let next = opened(s, here)
        .unwrap()
        .flows
        .switch_faces
        .values()
        .filter_map(|face| match face.wait {
            Waiting::Pending { name_at } => Some(name_at),
            _ => None,
        })
        .min();
    if let Some(at) = next {
        tx.wake_after_key(SWITCH_WAKE, at.saturating_duration_since(now));
    } else {
        tx.cancel_wake(SWITCH_WAKE);
    }
    changed
}

/// The sections, in the order they show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Active,
    Paused,
    Approval,
    OnHold,
    Off,
    Attention,
    History,
    Ready,
    Available,
    OtherChoices,
    Unavailable,
}

impl Section {
    fn word(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Approval => "approval",
            Self::OnHold => "on-hold",
            Self::Off => "off",
            Self::Attention => "attention",
            Self::History => "history",
            Self::Ready => "ready",
            Self::Available => "available",
            Self::OtherChoices => "other-choices",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Available's groups of kinds, by how Prefrontal marks each to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Automatic,
    OnDemand,
    Other,
}

impl Group {
    fn word(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::OnDemand => "on-demand",
            Self::Other => "other",
        }
    }
}

/// The key of a section heading in the list.
pub(crate) fn section_key(section: Section) -> String {
    format!("persona-config-flows-section-{}", section.word())
}

/// The key of a kind group's heading in the list.
pub(crate) fn group_key(group: Group) -> String {
    format!("persona-config-flows-group-{}", group.word())
}

/// The key of a copy's row in the list, by its flow id.
pub(crate) fn copy_key(id: &str) -> String {
    format!("persona-config-flows-copy-{id}")
}

/// The key of a copy's open disclosure in the list.
pub(crate) fn facts_key(id: &str) -> String {
    format!("{}-facts", copy_key(id))
}

/// The key of a declaration's own row in the list, by its package.
pub(crate) fn declared_key(package: &str) -> String {
    format!("persona-config-flows-declared-{package}")
}

/// The key of the count of a kind group's active copies, on its heading.
pub(crate) fn group_count_key(group: Group) -> String {
    format!("{}-active", group_key(group))
}

/// The key of the control that opens or closes a section heading, a kind
/// group or a copy keyed `item`: the item itself is the list's row, which
/// Rune keys apart from what is drawn in it.
pub(crate) fn press_key(item: &str) -> String {
    format!("{item}-press")
}

/// The disclosure a section, a group or a copy is kept open or closed by.
pub(crate) fn section_part(section: Section) -> String {
    format!("section:{}", section.word())
}

pub(crate) fn group_part(group: Group) -> String {
    format!("group:{}", group.word())
}

pub(crate) fn copy_part(id: &str) -> String {
    format!("copy:{id}")
}

/// The key of a declaration's Turn off or Turn on, by where it stands. The
/// space keeps it apart from every row's key, whatever a flow id or a
/// package holds.
pub(crate) fn switch_key(host: &Host) -> String {
    match host {
        Host::Copy(id) => format!("{} switch", copy_key(id)),
        Host::Declaration(package) => format!("{} switch", declared_key(package)),
    }
}

/// The key of the link in a copy's disclosure that opens the copy in the
/// Flows place.
pub(crate) fn open_key(id: &str) -> String {
    format!("{} open", copy_key(id))
}

/// The key of the line that says how a declaration's switch last went:
/// under the copy keyed `of` in its disclosure, or under the switch keyed
/// `of` on a declaration's or a kind's own row.
pub(crate) fn outcome_key(of: &str) -> String {
    format!("{of} outcome")
}

/// The key of the element around a switch, which names that switch
/// exactly: the opening and the reads it was drawn from (the binding, the
/// configuration's persona and revision, the list's persona and digest,
/// the declaration's versions), where it stands, what a press sends and
/// how its last press stands. Rune hands a pointer's release to the handler
/// drawn now at the path the press went down on; once any of these changes,
/// that path is gone, so a press held across the change acts on nothing.
/// The switch inside keeps [`switch_key`], which the keyboard and the gate
/// go by.
pub(crate) fn switch_identity_key(toggle: &Toggle) -> String {
    let Toggle {
        switch,
        stamp,
        catalog,
    } = toggle;
    let (host, place) = match &switch.host {
        Host::Copy(id) => ("copy", id.as_str()),
        Host::Declaration(package) => ("declared", package.as_str()),
    };
    let state = match switch.state {
        SwitchState::Ready => "ready",
        SwitchState::Sending => "sending",
        SwitchState::Awaiting { failed: false } => "awaiting",
        SwitchState::Awaiting { failed: true } => "awaiting-failed",
        SwitchState::Refused => "refused",
    };
    let (persona, revision) = &stamp.configured;
    // Keep an absent version distinct from any version string, including "-".
    let identity = serde_json::to_string(&(
        &stamp.opening,
        stamp.binding,
        (&persona.id, &persona.version, revision),
        stamp.listed.as_ref().map(|list| (&list.id, &list.sha256)),
        &stamp.declared,
        catalog,
        (host, place),
        &switch.request.agent,
        &switch.request.package,
        switch.request.clear,
        state,
        switch.pressable,
    ))
    .expect("a switch key contains only strings, numbers, booleans and options");
    format!("persona-config-flows-switch-at {identity}")
}

/// The words of the link to the Flows place.
pub(crate) const OPEN_IN_FLOWS: &str = "Open in Automations";
/// Why the link takes no press while the page holds something unsaved:
/// leaving would drop it.
pub(crate) const SAVE_FIRST: &str = "Save or cancel your changes first.";

impl View {
    /// Opens the part keyed `part` if it is closed, or closes it.
    pub(crate) fn turn(&mut self, part: String) {
        if !self.turned.remove(&part) {
            self.turned.insert(part);
        }
    }

    /// History starts closed. Other sections start open.
    fn section_open(&self, section: Section) -> bool {
        self.turned.contains(&section_part(section)) == (section == Section::History)
    }

    /// Whether a kind group lists its kinds: none does until opened.
    fn group_open(&self, group: Group) -> bool {
        self.turned.contains(&group_part(group))
    }

    /// Whether a copy shows its disclosure: none does until opened.
    fn copy_open(&self, id: &str) -> bool {
        self.turned.contains(&copy_part(id))
    }

    /// Where the list was when another tab was shown, to scroll back to.
    pub(super) fn anchor(&self) -> Option<(String, f32)> {
        self.anchor.borrow().clone()
    }

    /// Whether a declaration turned on here still waits for its copy.
    pub(super) fn marked(&self) -> bool {
        !self.kept.is_empty()
    }
}

/// Where an item sits in the card its section draws its rows on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Place {
    /// The card's first row: its top edge and corners.
    pub first: bool,
    /// The card's last row: its bottom edge and corners.
    pub last: bool,
    /// The last item of its section, with the room between sections under
    /// it; none after the list's last section.
    pub end: bool,
    /// A rule over it, between it and the row above in the same card.
    pub rule: bool,
}

/// A count of active copies and the copy a press on it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Count {
    pub words: String,
    pub first: Option<String>,
}

/// A declaration's Turn off or Turn on as a row draws it. Its control keeps
/// this until it is pressed, and the press acts only while the list built
/// afresh still draws the very same switch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Toggle {
    pub switch: Switch,
    pub stamp: Stamp,
    catalog: bool,
}

/// What a switch was drawn from, beyond the switch itself: a change to any
/// of it between the draw and the press leaves the press sending nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    /// The opening of the page that drew it.
    pub opening: String,
    /// How the Alfonso was reached.
    pub binding: Option<u64>,
    /// The persona and revision the configuration was read at.
    pub configured: (Persona, Option<u64>),
    /// The persona the persona flow list was read for, with its digest.
    pub listed: Option<ListPersona>,
    /// The declaration's own versions in that list.
    pub declared: Option<(u64, Option<u64>, Option<String>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Heading {
    pub section: Section,
    pub title: String,
    /// How many the section holds, or a dash where that isn't known.
    pub count: Option<String>,
    /// For Active, how the active count splits between the kinds below and
    /// the copies added separately, where every copy's kind is known.
    pub split: Option<String>,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupHead {
    pub group: Group,
    pub title: &'static str,
    pub count: String,
    pub about: Option<String>,
    pub open: bool,
    /// The group's active copies, shown while it is closed.
    pub active: Option<Count>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CopyLine {
    pub id: String,
    pub home: Home,
    pub words: CopyWords,
    /// Why it needs attention, or how the reminder ended.
    pub reason: Option<&'static str>,
    pub catalog_words: Option<&'static str>,
    pub open: bool,
    /// Its declaration's switch, when this copy carries it.
    pub toggle: Option<Toggle>,
    /// How its declaration's switch stands, when another row carries it.
    pub outcome: Option<SwitchState>,
    /// The page holds something unsaved, so its link to the Flows place
    /// takes no press.
    pub unsaved: bool,
}

/// A kind of flow in Available's groups or in Off: its own row of the
/// configuration, with its check or lock.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Kind {
    pub row: Row,
    pub package: Option<String>,
    /// "Comes with Mail", for one that runs because an ability is on.
    pub comes_with: Option<String>,
    /// Its active copies, while they can be counted.
    pub active: Option<Count>,
    /// For a row whose package can't be told apart from another row's (it
    /// is blank, or the configuration lists it more than once), its number
    /// among such rows in the whole list, which keys it instead of its
    /// package. None for an ordinary row, keyed by its package alone.
    pub repeat: Option<usize>,
    /// The declaration's switch, when the configuration row carries it.
    pub toggle: Option<Toggle>,
    pub catalog: bool,
    pub catalog_words: Option<&'static str>,
}

/// A declaration of the persona that has a row of its own: off with no copy
/// present, or turned on and waiting for its copy to return.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Declaration {
    pub package: String,
    pub title: String,
    pub state: &'static str,
    pub toggle: Option<Toggle>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Part {
    Heading(Heading),
    Group(GroupHead),
    Copy(CopyLine),
    /// A copy's open disclosure, under its row.
    Facts(CopyLine),
    Kind(Kind),
    /// A row the person may check from the Catalog's flows, the other
    /// choices or the flows this computer can't serve.
    Choice(Kind),
    Declaration(Declaration),
    /// A line in place of a section's rows: still reading, a failed read,
    /// none, or the words of a read another computer doesn't share.
    Notice {
        section: Section,
        words: String,
        danger: bool,
    },
}

/// One item of the list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub key: String,
    pub part: Part,
    pub place: Place,
}

impl Entry {
    /// The control the arrows move to on this item, if it has one.
    pub(crate) fn control(&self) -> Option<String> {
        self.controls().into_iter().next()
    }

    /// The controls drawn on this item that take the keyboard now, the one
    /// the arrows move to first. A control the item doesn't draw, or draws
    /// disabled, isn't one: the keyboard is never sent to it.
    pub(crate) fn controls(&self) -> Vec<String> {
        match &self.part {
            Part::Heading(_) | Part::Copy(_) => vec![press_key(&self.key)],
            Part::Group(head) => {
                let mut keys = vec![press_key(&self.key)];
                if head.active.as_ref().is_some_and(Count::pressable) {
                    keys.push(group_count_key(head.group));
                }
                keys
            }
            Part::Kind(kind) | Part::Choice(kind) => {
                let mut keys = Vec::new();
                if kind.row.checkable {
                    keys.push(check_key(kind));
                }
                if kind.active.as_ref().is_some_and(Count::pressable) {
                    keys.push(count_key(kind));
                }
                if kind.row.install.is_some() {
                    keys.push(install_key(kind));
                }
                keys.extend(pressable_switch(kind.toggle.as_ref()));
                keys
            }
            // The link stays a stop for the keyboard while it takes no
            // press, so a screen reader still reaches it and hears why.
            Part::Facts(copy) => pressable_switch(copy.toggle.as_ref())
                .into_iter()
                .chain([open_key(&copy.id)])
                .collect(),
            Part::Declaration(declared) => pressable_switch(declared.toggle.as_ref())
                .into_iter()
                .collect(),
            Part::Notice { .. } => Vec::new(),
        }
    }

    /// The switch this item draws, if any. A copy's is in its disclosure.
    pub(crate) fn toggle(&self) -> Option<&Toggle> {
        match &self.part {
            Part::Facts(copy) => copy.toggle.as_ref(),
            Part::Kind(kind) | Part::Choice(kind) => kind.toggle.as_ref(),
            Part::Declaration(declared) => declared.toggle.as_ref(),
            _ => None,
        }
    }
}

/// The key of `toggle`'s switch while a press on it sends.
fn pressable_switch(toggle: Option<&Toggle>) -> Option<String> {
    toggle
        .filter(|toggle| toggle.switch.pressable)
        .map(|toggle| switch_key(&toggle.switch.host))
}

impl Count {
    /// Whether a press on the count shows a copy, so it takes the keyboard.
    fn pressable(&self) -> bool {
        self.first.is_some()
    }
}

/// The key of one of a kind's controls. An ordinary row's is its package's,
/// as the other tabs key their rows. A row that can't be told apart by its
/// package is keyed by its number instead, with a space no package name
/// holds, so its keys never equal an ordinary row's, whatever packages the
/// configuration lists (a package named `board-tidy-1` included).
fn kind_control(kind: &Kind, part: &str) -> String {
    match kind.repeat {
        None => super::control_key(&kind.row.item, part),
        Some(at) => format!("{} {part}", repeat_key(at)),
    }
}

/// The list's key of the row numbered `at` among the rows that can't be
/// told apart by their package.
fn repeat_key(at: usize) -> String {
    format!("persona-config-flows-repeat {at}")
}

pub(crate) fn check_key(kind: &Kind) -> String {
    kind_control(kind, "check")
}

/// The key of the count of a kind's active copies.
pub(crate) fn count_key(kind: &Kind) -> String {
    kind_control(kind, "active")
}

pub(crate) fn install_key(kind: &Kind) -> String {
    kind_control(kind, "install")
}

/// The words of `tally`, a count of active copies, or none while there is
/// none: "2 active", or for copies that are each a reminder "1 active
/// reminder".
pub(crate) fn active_words(tally: &Tally) -> Option<Count> {
    let words = match (tally.active, tally.reminders) {
        (0, _) => return None,
        (1, true) => "1 active reminder".to_owned(),
        (n, true) => format!("{n} active reminders"),
        (n, false) => format!("{n} active"),
    };
    Some(Count {
        words,
        first: tally.first.clone(),
    })
}

/// How Active's count splits: from the kinds counted below, and added
/// separately.
pub(crate) fn split_words(split: &copies::Split) -> String {
    format!(
        "{} from the {} below \u{b7} {} added separately",
        split.from_kinds, split.kinds, split.separate
    )
}

/// A count a read gives, or a dash where it doesn't: absent is never 0.
fn count_or_dash(count: Option<usize>) -> String {
    count.map_or_else(|| "\u{2014}".to_owned(), |count| count.to_string())
}

/// The name the page calls its Alfonso by: its own, or the one the hire
/// form gives it.
pub(super) fn name<'a>(s: &'a App, opened: &'a Opened) -> &'a str {
    opened
        .agent
        .as_deref()
        .and_then(|id| s.agent(id))
        .map(|agent| agent.name.as_str())
        .or(opened.name.as_deref())
        .unwrap_or_default()
}

/// Builds the list in order, one section after another.
struct Builder<'v> {
    view: &'v View,
    entries: Vec<Entry>,
    /// How many rows that can't be told apart by their package the list
    /// has numbered so far, every section's and group's, open or closed.
    repeats: usize,
}

impl Builder<'_> {
    /// Adds a section: its heading, then, while it is open, its rows on one
    /// card. An empty section shows only when `always`, with `empty` in
    /// place of its rows.
    fn section(&mut self, heading: Heading, rows: Vec<(String, Part)>, always: Option<Notice>) {
        let rows = match (rows.is_empty(), always) {
            (false, _) => rows,
            (true, None) => return,
            (true, Some(notice)) => vec![(
                format!("persona-config-flows-notice-{}", heading.section.word()),
                Part::Notice {
                    section: heading.section,
                    words: notice.words,
                    danger: notice.danger,
                },
            )],
        };
        let open = heading.open;
        self.entries.push(Entry {
            key: section_key(heading.section),
            part: Part::Heading(heading),
            place: Place {
                end: !open,
                ..Place::default()
            },
        });
        if !open {
            return;
        }
        let count = rows.len();
        for (at, (key, part)) in rows.into_iter().enumerate() {
            let continues = matches!(part, Part::Facts(_));
            self.entries.push(Entry {
                key,
                part,
                place: Place {
                    first: at == 0,
                    last: at + 1 == count,
                    end: at + 1 == count,
                    rule: at > 0 && !continues,
                },
            });
        }
    }

    /// The list, with no room after its last section.
    fn done(mut self) -> Vec<Entry> {
        if let Some(last) = self.entries.last_mut() {
            last.place.end = false;
        }
        self.entries
    }

    fn heading(&self, section: Section, title: String, count: Option<String>) -> Heading {
        Heading {
            section,
            title,
            count,
            split: None,
            open: self.view.section_open(section),
        }
    }
}

/// A line in place of a section's rows.
struct Notice {
    words: String,
    danger: bool,
}

impl Notice {
    fn quiet(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            danger: false,
        }
    }
}

/// What the copies are read from, for an Alfonso whose copies this
/// computer can list.
struct Reads<'a> {
    copies: copies::Copies<'a>,
    wording: copy_words::Wording<'a>,
    stamps: Stamps<'a>,
    /// The page holds something unsaved: see [`super::holds_changes`].
    unsaved: bool,
}

/// What each switch the list draws is stamped with.
struct Stamps<'a> {
    opening: &'a str,
    binding: Option<u64>,
    configuration: &'a Configuration,
    list: Option<&'a List>,
    unsaved: bool,
    fresh_configuration: bool,
}

impl Stamps<'_> {
    fn toggle(&self, switch: &Switch) -> Toggle {
        let package = switch.request.package.as_str();
        let declared = self.list.and_then(|list| {
            list.flows.iter().find(|declaration| {
                declaration.kind == DeclarationKind::Instance && declaration.package == package
            })
        });
        let catalog = declared.is_some_and(|row| row.is_catalog());
        let mut switch = switch.clone();
        if self.unsaved || (catalog && !self.fresh_configuration) {
            switch.pressable = false;
        }
        Toggle {
            switch,
            catalog,
            stamp: Stamp {
                opening: self.opening.to_owned(),
                binding: self.binding,
                configured: (
                    self.configuration.persona.clone(),
                    self.configuration.revision,
                ),
                listed: self.list.and_then(|list| list.persona.clone()),
                declared: declared.map(|row| {
                    (
                        row.declared_version,
                        row.pinned_version,
                        row.package_version.clone(),
                    )
                }),
            },
        }
    }
}

/// The flows of an Alfonso as its own computer gives them.
struct OwnFlows<'a> {
    held: &'a Flows,
    /// The paired computer it lives on; none for this one.
    computer: Option<&'a str>,
    /// Why they aren't what that computer would say now.
    behind: Option<String>,
}

/// Where `agent`'s flows are read from: `Err` for an Alfonso of a paired
/// computer whose flows the app doesn't show, and an `Ok` with nothing while
/// that computer's are only about to be read.
fn own_flows<'a>(s: &'a App, agent: &str) -> Result<Option<OwnFlows<'a>>, ()> {
    if !s.data.elsewhere(agent) {
        return Ok(Some(OwnFlows {
            held: &s.data.flows,
            computer: None,
            behind: None,
        }));
    }
    let scope = Some(agent.to_owned());
    if !matches!(s.data.flow_homes(&scope), Homes::There(_)) {
        return Err(());
    }
    let clock = NameClock {
        now: s.fleet_model().now,
        zone: s.zone(),
    };
    let sources = s.data.flow_sources(&scope, None).list;
    Ok(sources.into_iter().next().map(|source| OwnFlows {
        held: source.held,
        computer: source.computer,
        behind: standing_line(source.name, source.standing, clock),
    }))
}

pub(in crate::dialog) fn retiring(s: &App, agent: &str) -> Option<copies::RetirementFlows> {
    if !matches!(
        s.data.shown_source(agent),
        alfonso_core::panes::details_dialog::shown_source::ShownSource::Local
    ) {
        return None;
    }
    let own = own_flows(s, agent).ok()??;
    let config = s
        .data
        .configurations
        .of(agent)
        .and_then(|held| held.read.as_ref());
    copies::retirement_flows(own.held, agent, config, s.fleet_model().now)
}

/// The templates that name `agent`'s flows, of the computer it lives on.
pub(super) fn templates<'a>(
    s: &'a App,
    agent: Option<&str>,
) -> &'a [alfonso_core::wire::flows::Template] {
    let own = agent.and_then(|agent| own_flows(s, agent).ok().flatten());
    match &own.map_or(&*s.data.flows, |own| own.held).templates {
        Some(Ok(templates)) => templates.as_slice(),
        _ => &[],
    }
}

/// The page's Alfonso, whose copies can run. They are an existing Alfonso's
/// alone: the hire form and its preview show what it would be made of, and
/// nothing runs for it yet.
fn running(opened: &Opened) -> Option<&str> {
    opened
        .agent
        .as_deref()
        .filter(|_| opened.mode == Mode::Alfonso)
}

/// The kinds of flows of what the page holds, by where each stands.
fn grouped(s: &App, opened: &Opened, draft: &rules::Draft) -> FlowGroups {
    let runs = |module: &str| s.data.health.runs(module);
    let context = Context {
        name: name(s, opened),
        names: &s.data.module_names,
        runs: &runs,
        templates: templates(s, running(opened)),
        opened: &opened.opened,
        save: &opened.save,
    };
    let off = running(opened)
        .and_then(|agent| Some((agent, own_flows(s, agent).ok()??)))
        .map(|(agent, own)| copies::persona_off(agent, draft.read(), own.held))
        .unwrap_or_default();
    let mut groups = flow_groups::flow_groups(opened.mode, draft, &context, &off);
    if let Some((_, abilities)) = super::ability_list(s, opened) {
        groups.name_abilities(|package| {
            abilities
                .iter()
                .find(|ability| ability.ability == package)
                .map(|ability| ability.title.clone())
        });
    }
    groups
}

/// How many flows run for the page's Alfonso now, as the heading over them
/// counts them; none where that isn't known.
pub(super) fn active(s: &App, opened: &Opened) -> Option<usize> {
    let draft = opened.draft.as_ref()?;
    let agent = running(opened)?;
    let own = own_flows(s, agent).ok()??;
    let groups = grouped(s, opened, draft);
    copies::copies(&Sources {
        agent,
        configuration: draft.read(),
        groups: &groups,
        held: own.held,
        kept: &opened.flows.kept,
        now: s.fleet_model().now,
    })
    .count
}

/// The tab's list for the page `opened`, which holds a read.
pub(crate) fn entries(s: &App, opened: &Opened) -> Vec<Entry> {
    let Some(draft) = opened.draft.as_ref() else {
        return Vec::new();
    };
    let name = name(s, opened);
    let agent = running(opened);
    let templates = templates(s, agent);
    let configuration = draft.read();
    let mut groups = grouped(s, opened, draft);
    let agent_name = |id: &str| s.agent(id).map(|agent| agent.name.clone());
    let zone_name = alfonso_core::panes::flows::zone_name(s.zone());
    let clock = NameClock {
        now: s.fleet_model().now,
        zone: s.zone(),
    };
    let mut builder = Builder {
        view: &opened.flows,
        entries: Vec::new(),
        repeats: 0,
    };
    let mut reads = None;
    let mut behind = None;
    if let Some(agent) = agent {
        let own = own_flows(s, agent);
        if !matches!(own, Ok(Some(_))) {
            // Another computer holds the Alfonso. Either the app doesn't
            // show that computer's flows, and the words the details used
            // say so, or they are about to be read.
            let words = if own.is_err() {
                let holder = s.data.holder_name(agent);
                elsewhere::flows(&Away::named(holder, s.data.waiting_to_write(agent)))
            } else {
                READING.to_owned()
            };
            let heading = builder.heading(
                Section::Active,
                copies::active_title(name),
                Some(count_or_dash(None)),
            );
            builder.section(heading, Vec::new(), Some(Notice::quiet(words)));
        } else if let Ok(Some(own)) = own {
            let held = own.held;
            behind = own.behind;
            let copies = copies::copies(&Sources {
                agent,
                configuration,
                groups: &groups,
                held,
                kept: &opened.flows.kept,
                now: clock.now,
            });
            copies.apply_catalog(&mut groups);
            let unsaved = super::holds_changes(s, opened);
            let fresh_configuration = super::source::fresh(s, agent)
                .is_some_and(|read| Some(read.revision) == configuration.revision);
            reads = Some(Reads {
                copies,
                wording: copy_words::Wording {
                    agent,
                    name,
                    agent_name: &agent_name,
                    names: &s.data.module_names,
                    configuration,
                    held,
                    clock,
                    zone_name: &zone_name,
                },
                stamps: Stamps {
                    opening: &opened.opening,
                    binding: s.data.binding_number(agent),
                    configuration,
                    list: held.persona_held(agent).list,
                    unsaved,
                    fresh_configuration,
                },
                unsaved,
            });
        }
    }
    if let Some(reads) = &reads {
        copy_sections(&mut builder, reads, &groups, name, templates, behind);
    }
    if !groups.ready.is_empty() {
        let heading = builder.heading(
            Section::Ready,
            READY.to_owned(),
            Some(groups.ready.len().to_string()),
        );
        let rows = choices(&groups.ready, reads.as_ref(), &mut builder.repeats);
        builder.section(heading, rows, None);
    }
    available(&mut builder, &groups, opened, name, reads.as_ref());
    for (section, title, rows) in [
        (Section::OtherChoices, OTHER_CHOICES, &groups.other_choices),
        (Section::Unavailable, UNAVAILABLE, &groups.unavailable),
    ] {
        let heading = builder.heading(section, title.to_owned(), Some(rows.len().to_string()));
        let rows = choices(rows, reads.as_ref(), &mut builder.repeats);
        builder.section(heading, rows, None);
    }
    builder.done()
}

/// The copy row of `row`, and its disclosure while it is open.
fn copy_rows(view: &View, row: &CopyRow<'_>, reads: &Reads<'_>) -> Vec<(String, Part)> {
    let id = row.flow.id.clone();
    let copy = CopyLine {
        open: view.copy_open(&id),
        id: id.clone(),
        home: row.home,
        words: copy_words::copy_words(row, &reads.wording),
        reason: row.status_words(),
        catalog_words: row.catalog_words,
        toggle: row
            .switch
            .as_ref()
            .map(|switch| reads.stamps.toggle(switch)),
        outcome: row.outcome,
        unsaved: reads.unsaved,
    };
    let mut rows = vec![(copy_key(&id), Part::Copy(copy.clone()))];
    if copy.open {
        rows.push((facts_key(&id), Part::Facts(copy)));
    }
    rows
}

/// The sections of the Alfonso's copies, from Active to History.
fn copy_sections(
    builder: &mut Builder<'_>,
    reads: &Reads<'_>,
    groups: &FlowGroups,
    name: &str,
    templates: &[alfonso_core::wire::flows::Template],
    behind: Option<String>,
) {
    let copies = &reads.copies;
    let view = builder.view;
    let rows_of = |home: Home| -> Vec<(String, Part)> {
        copies
            .section(home)
            .flat_map(|row| copy_rows(view, row, reads))
            .collect()
    };
    let mut active = builder.heading(
        Section::Active,
        copies::active_title(name),
        Some(count_or_dash(copies.count)),
    );
    active.split = copies.split.as_ref().map(split_words);
    let notice = match copies.overview {
        Read::Reading => Notice::quiet(READING),
        Read::Failed(reason) => Notice {
            words: reason.to_owned(),
            danger: true,
        },
        Read::Read { .. } => Notice::quiet(NONE),
    };
    // Of an Alfonso on a paired computer that isn't answering, the rows read
    // last stay, with a line under them that says how old they are.
    let mut rows = rows_of(Home::Active);
    if let Some(words) = behind {
        rows.push((
            "persona-config-flows-behind".into(),
            Part::Notice {
                section: Section::Active,
                words,
                danger: false,
            },
        ));
    }
    builder.section(active, rows, Some(notice));
    for (section, title, home) in [
        (Section::Paused, PAUSED, Home::Paused),
        (Section::Approval, APPROVAL, Home::Approval),
        (Section::OnHold, ON_HOLD, Home::OnHold),
    ] {
        let rows = rows_of(home);
        let heading = builder.heading(
            section,
            title.to_owned(),
            Some(copies.section(home).count().to_string()),
        );
        builder.section(heading, rows, None);
    }
    // Off: the kinds the persona turned off, the copies it turned off, and
    // its declarations turned off that have no copy present. A kind's own
    // row carries its declaration's switch where core places it there.
    let mut off = kinds(&groups.off, Some(reads), &mut builder.repeats);
    for (_, part) in &mut off {
        if let Part::Kind(kind) = part
            && kind.repeat.is_none()
            && !kind.catalog
        {
            kind.toggle = copies
                .declared
                .get(&kind.row.item.id)
                .map(|switch| reads.stamps.toggle(switch));
        }
    }
    off.extend(rows_of(Home::Off));
    off.extend(
        copies
            .off_declarations
            .iter()
            .map(|declared| declaration(declared, OFF, templates, reads)),
    );
    let count =
        groups.off.len() + copies.section(Home::Off).count() + copies.off_declarations.len();
    let heading = builder.heading(Section::Off, OFF.to_owned(), Some(count.to_string()));
    builder.section(heading, off, None);
    let mut attention = rows_of(Home::Attention);
    attention.extend(
        copies
            .returning
            .iter()
            .map(|declared| declaration(declared, copies::RETURNING, templates, reads)),
    );
    let count = copies.section(Home::Attention).count() + copies.returning.len();
    let heading = builder.heading(
        Section::Attention,
        ATTENTION.to_owned(),
        Some(count.to_string()),
    );
    builder.section(heading, attention, None);
    let count = copies.section(Home::History).count();
    if count > 0 {
        let history = builder.heading(
            Section::History,
            copies::HISTORY.to_owned(),
            Some(count.to_string()),
        );
        builder.section(history, rows_of(Home::History), None);
    }
}

/// A declaration's own row: titled by its template where one is known,
/// else by its package, with its switch where core places it there.
fn declaration(
    declared: &Declared<'_>,
    state: &'static str,
    templates: &[alfonso_core::wire::flows::Template],
    reads: &Reads<'_>,
) -> (String, Part) {
    let package = declared.declaration.package.clone();
    let title = declared
        .template_id
        .as_deref()
        .and_then(|id| {
            let mut named = templates.iter().filter(|template| template.name == id);
            let found = named.next()?;
            named.next().is_none().then_some(found)
        })
        .and_then(|template| template.title.as_deref())
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or(&package)
        .to_owned();
    (
        declared_key(&package),
        Part::Declaration(Declaration {
            toggle: reads
                .copies
                .declared
                .get(&package)
                .map(|switch| reads.stamps.toggle(switch)),
            package,
            title,
            state,
        }),
    )
}

/// The rows of `rows`, kinds of the configuration, each with its active
/// copies while they can be counted. A row whose package can't be told
/// apart from another row's is shown read-only, with no check, count or
/// install to press, and numbered from `repeats`, which counts such rows
/// across the whole list, so each keeps a key of its own.
fn kind_rows(
    rows: &[FlowRow],
    reads: Option<&Reads<'_>>,
    show_counts: bool,
    repeats: &mut usize,
) -> Vec<Kind> {
    rows.iter()
        .map(|kind| {
            let package = kind.row.item.id.as_str();
            if kind.identity != Identity::Known {
                let mut row = kind.row.clone();
                row.checkable = false;
                row.install = None;
                *repeats += 1;
                return Kind {
                    row,
                    package: kind.package.clone(),
                    comes_with: kind.from_ability.as_deref().map(flow_groups::comes_with),
                    active: None,
                    repeat: Some(*repeats),
                    toggle: None,
                    catalog: false,
                    catalog_words: None,
                };
            }
            let catalog = reads.is_some_and(|reads| reads.copies.catalog_declares(package));
            Kind {
                row: kind.row.clone(),
                package: kind.package.clone(),
                comes_with: kind.from_ability.as_deref().map(flow_groups::comes_with),
                active: reads
                    .filter(|_| show_counts)
                    .and_then(|reads| reads.copies.tally(package))
                    .and_then(|tally| active_words(&tally)),
                repeat: None,
                toggle: reads.filter(|_| catalog).and_then(|reads| {
                    reads
                        .copies
                        .declared
                        .get(package)
                        .map(|switch| reads.stamps.toggle(switch))
                }),
                catalog,
                catalog_words: reads.and_then(|reads| reads.copies.catalog_words(package)),
            }
        })
        .collect()
}

/// The list's key of a kind's row: its package's for an ordinary row, its
/// number among the rows that can't be told apart for another.
fn kind_key(kind: &Kind) -> String {
    match kind.repeat {
        None => format!("persona-config-flows-kind-{}", kind.row.item.id),
        Some(at) => repeat_key(at),
    }
}

fn kinds(rows: &[FlowRow], reads: Option<&Reads<'_>>, repeats: &mut usize) -> Vec<(String, Part)> {
    kind_rows(rows, reads, true, repeats)
        .into_iter()
        .map(|kind| (kind_key(&kind), Part::Kind(kind)))
        .collect()
}

fn choices(
    rows: &[FlowRow],
    reads: Option<&Reads<'_>>,
    repeats: &mut usize,
) -> Vec<(String, Part)> {
    kind_rows(rows, reads, false, repeats)
        .into_iter()
        .map(|kind| (kind_key(&kind), Part::Choice(kind)))
        .collect()
}

/// Available: its heading and count of kinds, then each group's heading,
/// and while a group is open its kinds.
fn available(
    builder: &mut Builder<'_>,
    groups: &FlowGroups,
    opened: &Opened,
    name: &str,
    reads: Option<&Reads<'_>>,
) {
    let available = &groups.available;
    let copies = reads.map(|reads| &reads.copies);
    let view = builder.view;
    let mut rows = Vec::new();
    for (group, title, kinds_of, about) in [
        (
            Group::Automatic,
            AUTOMATIC,
            &available.automatic,
            available
                .set_up_by_persona()
                .then(|| flow_groups::set_up_by(opened.persona.as_deref())),
        ),
        (
            Group::OnDemand,
            ON_DEMAND,
            &available.on_demand,
            Some(flow_groups::on_demand(name)),
        ),
        (Group::Other, OTHER_RUNS, &available.other, None),
    ] {
        if kinds_of.is_empty() {
            continue;
        }
        let open = view.group_open(group);
        rows.push((
            group_key(group),
            Part::Group(GroupHead {
                group,
                title,
                count: kinds_of.len().to_string(),
                about,
                open,
                active: copies
                    .filter(|_| !open)
                    .and_then(|copies| copies.group_tally(kinds_of))
                    .and_then(|tally| active_words(&tally)),
            }),
        ));
        // A closed group's kinds are numbered too, so opening a group
        // doesn't change another row's key.
        let kinds_rows = kinds(kinds_of, reads, &mut builder.repeats);
        if open {
            rows.extend(kinds_rows);
        }
    }
    let heading = builder.heading(
        Section::Available,
        flow_groups::available_title(name),
        Some(count_or_dash(available.count)),
    );
    // The configuration lists no flow at all: the line the other tabs say
    // that with, which before a hire speaks of the persona.
    let alfonso = (opened.mode == Mode::Alfonso).then_some(name);
    let nothing = if groups.ready.is_empty()
        && groups.off.is_empty()
        && groups.other_choices.is_empty()
        && groups.unavailable.is_empty()
    {
        rules::nothing_in(Tab::Flows, alfonso)
    } else {
        None
    };
    builder.section(
        heading,
        rows,
        Some(Notice::quiet(nothing.unwrap_or_else(|| NONE.to_owned()))),
    );
}

/* -------------------------------------------------------------- presses */

/// Opens or closes a section, a kind group or a copy's disclosure, by the
/// part's key, in the window `tx` is for.
fn turn(s: &mut App, part: String, tx: &mut Tx) {
    if !showing(s, Tab::Flows, tx) {
        return;
    }
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.flows.turn(part);
        tx.instant();
    }
}

pub(crate) fn turn_section(s: &mut App, section: Section, tx: &mut Tx) {
    turn(s, section_part(section), tx);
}

pub(crate) fn turn_group(s: &mut App, group: Group, tx: &mut Tx) {
    turn(s, group_part(group), tx);
}

pub(crate) fn turn_copy(s: &mut App, id: &str, tx: &mut Tx) {
    turn(s, copy_part(id), tx);
}

/// A count's press: brings the copy `id` into view, opening Active if the
/// person closed it, and gives the copy the keyboard, so the keyboard isn't
/// lost when the count's own row leaves the built part of the list. The
/// group or kind the count is on stays open or closed as it was.
pub(crate) fn show_copy(s: &mut App, id: &str, tx: &mut Tx) {
    if !showing(s, Tab::Flows, tx) {
        return;
    }
    let active = section_part(Section::Active);
    let closed =
        opened(s, tx.window_key()).is_some_and(|opened| opened.flows.turned.contains(&active));
    if closed && let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.flows.turned.remove(&active);
        tx.instant();
    }
    let item = copy_key(id);
    let control = press_key(&item);
    reach(s, &item, control, tx);
}

/// Moves the keyboard to the control `control` of the item keyed `item`,
/// bringing the item into view first when Rune hasn't built it.
fn reach(s: &App, item: &str, control: String, tx: &mut Tx) {
    tx.scroll_into_view_in(super::list_key(Tab::Flows), item.to_owned());
    if let Some(opened) = opened(s, tx.window_key()) {
        opened.flows.focus.replace(Some(control.clone()));
    }
    crate::ui::focus_when_shown(tx, control);
}

/* ------------------------------------------ switches and the Flows place */

/// Whether `agent` is in the fleet and read through this computer: only
/// such an Alfonso's copies are listed here, and only its switch is sent.
fn local(s: &App, agent: &str) -> bool {
    s.agent(agent).is_some() && s.data.binding_number(agent).is_some() && !s.data.elsewhere(agent)
}

/// The page on top in the window `tx` is for, when it is still the opening
/// `opening`, of an existing Alfonso whose flows it lists, showing this tab.
/// A press drawn by a page that is now covered, closed or showing another tab
/// finds none.
fn page_for<'a>(s: &'a App, opening: &str, tx: &Tx) -> Option<&'a Opened> {
    opened(s, tx.window_key()).filter(|page| {
        page.opening == opening
            && page.mode == Mode::Alfonso
            && page.shows(Tab::Flows)
            && page.agent.as_deref().is_some_and(|agent| {
                local(s, agent)
                    || s.data.elsewhere(agent) && matches!(own_flows(s, agent), Ok(Some(_)))
            })
    })
}

/// A press on a declaration's Turn off or Turn on, drawn as `drawn`. It
/// sends core's request once the input gate lets the press through for
/// exactly that Alfonso, package and choice, and only while the list built
/// afresh draws the very same switch, pressable, from the same reads: a
/// press that arrives after the tab, the Alfonso, its binding or persona,
/// the row that carries the switch or the switch's state changed sends
/// nothing. A declaration turned on without a copy keeps a waiting row
/// unless it already has a configuration row.
pub(crate) fn press_switch(s: &mut App, drawn: &Toggle, tx: &mut Tx) {
    if tx.key_repeat() || !drawn.switch.pressable {
        return;
    }
    let request = drawn.switch.request.clone();
    let Some(page) = page_for(s, &drawn.stamp.opening, tx) else {
        return;
    };
    if page.agent.as_deref() != Some(request.agent.as_str())
        || !local(s, &request.agent)
        || !entries(s, page)
            .iter()
            .filter_map(Entry::toggle)
            .any(|now| now == drawn)
    {
        return;
    }
    if !s.allows(&switch_key(&drawn.switch.host), &request.operation(), tx) {
        return;
    }
    let now = crate::gate::now(s);
    let copies = s
        .data
        .flows
        .persona_held(&request.agent)
        .list
        .and_then(|list| list.flows.iter().find(|row| row.package == request.package))
        .and_then(|row| row.flow_ids.clone())
        .unwrap_or_default();
    if let Some(page) = opened_mut(s, tx.window_key()) {
        let wait = crate::ui::action::Waiting::start(now);
        wait.wake(now, SWITCH_WAKE, tx);
        page.flows.switch_faces.insert(
            request.package.clone(),
            SwitchFace {
                drawn: drawn.clone(),
                copies,
                wait,
            },
        );
    }
    crate::source::flow_reads::override_persona(s, request.clone());
    if let Host::Declaration(package) = &drawn.switch.host
        && request.clear
        && !drawn.catalog
        && let Some(persona) = &drawn.stamp.listed
        && let Some(page) = opened_mut(s, tx.window_key())
    {
        page.flows.kept.keep(package, &persona.id);
        page.flows.kept_at = drawn.stamp.binding;
    }
    tx.instant();
}

/// The link in the disclosure of the copy `id`, drawn by the opening
/// `opening`: it closes the page and every dialog under it, as the Catalog's
/// buttons do without opening the Catalog, and shows the copy picked in the
/// Flows place. It acts only while this tab shows that disclosure and the
/// page holds nothing unsaved; otherwise a press, by pointer or key, or one
/// that arrives after such a change, does nothing and keeps everything.
pub(crate) fn open_in_flows(s: &mut App, opening: &str, id: &str, tx: &mut Tx) {
    let Some(page) = page_for(s, opening, tx) else {
        return;
    };
    if super::holds_changes(s, page) {
        return;
    }
    let shown = entries(s, page)
        .iter()
        .any(|entry| matches!(&entry.part, Part::Facts(copy) if copy.id == id && !copy.unsaved));
    let flow = page.agent.clone().and_then(|agent| {
        let own = own_flows(s, &agent).ok()??;
        let Some(Ok(overview)) = own.held.lists.get(&Some(agent)) else {
            return None;
        };
        let mut flows = overview.flows.iter();
        let flow = flows.find(|flow| flow.id == id && flow.state != "removed")?;
        Some((own.computer.map(str::to_owned), flow.clone()))
    });
    let (true, Some((computer, flow))) = (shown, flow) else {
        return;
    };
    super::close_all(s, tx);
    crate::panes::flows::show(s, computer.as_deref(), &flow, tx);
}

/// Drops the marks the page on top in the window `here` keeps that the
/// reads now settle ([`Kept::settle`]), and every mark once its Alfonso is
/// read through another binding (another connection to this computer or a
/// paired one than when it was marked), or no longer through this
/// computer. Says whether any was dropped. It only looks unless one is.
pub(super) fn settle_marks(s: &mut App, here: WindowId) -> bool {
    let Some(page) = opened(s, here) else {
        return false;
    };
    if page.flows.kept.is_empty() {
        return false;
    }
    let mut kept = page.flows.kept.clone();
    let agent = page.agent.as_deref().filter(|agent| local(s, agent));
    let binding = agent.and_then(|agent| s.data.binding_number(agent));
    match agent {
        Some(agent) if binding == page.flows.kept_at => {
            kept.settle(agent, &s.data.flows);
        }
        _ => kept.clear(),
    }
    if kept == page.flows.kept {
        return false;
    }
    if let Some(page) = opened_mut(s, here) {
        page.flows.kept = kept;
    }
    true
}

/// The arrows while a control in the list holds the keyboard: Up and Down
/// move to the row above or below that has a control, Home and End to the
/// first and the last. Says whether it took the key.
pub(crate) fn arrow_key(s: &mut App, entries: &[Entry], ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(focused) = tx.focused().map(str::to_owned) else {
        return false;
    };
    let Some(at) = entries
        .iter()
        .position(|entry| entry.controls().contains(&focused))
    else {
        return false;
    };
    let with_control = |mut range: Box<dyn Iterator<Item = usize>>| {
        range.find_map(|i| entries[i].control().map(|control| (i, control)))
    };
    let target = match ev.key {
        Key::Up => with_control(Box::new((0..at).rev())),
        Key::Down => with_control(Box::new(at + 1..entries.len())),
        Key::Home => with_control(Box::new(0..entries.len())),
        Key::End => with_control(Box::new((0..entries.len()).rev())),
        _ => return false,
    };
    if let Some((i, control)) = target {
        reach(s, &entries[i].key, control, tx);
    }
    true
}

/// Tab from the shown Flows tab in the strip: back to the control in the
/// list that last held the keyboard, while the list still has it. Says
/// whether it moved the keyboard; otherwise Tab goes on as Rune moves it.
pub(crate) fn enter(s: &App, tx: &mut Tx) -> bool {
    let Some(opened) = opened(s, tx.window_key()) else {
        return false;
    };
    if !opened.shows(Tab::Flows) {
        return false;
    }
    let Some(last) = opened.flows.focus.borrow().clone() else {
        return false;
    };
    let entries = entries(s, opened);
    let Some(entry) = entries
        .iter()
        .find(|entry| entry.controls().contains(&last))
    else {
        return false;
    };
    let item = entry.key.clone();
    reach(s, &item, last, tx);
    true
}

/// Before another tab is shown: where the list stands, so the tab comes
/// back there by the item at its top rather than by a distance its rows'
/// heights, measured anew, would move.
pub(super) fn leaving(opened: &Opened, tx: &mut Tx) {
    let anchor = opened.flows.anchor.clone();
    tx.read_anchor(ROWS, move |_: &mut App, at: Option<(String, f32)>, _| {
        anchor.replace(at);
    });
}

/// What a kind's check or lock is called by for a screen reader: its
/// title, its package where that differs, how much the persona wants it
/// and its active copies. The check says itself whether it is on.
pub(crate) fn check_label(kind: &Kind) -> String {
    let mut parts = vec![kind.row.title.clone()];
    parts.extend(kind.package.clone());
    parts.extend(kind.row.tag.map(|tag: Tag| tag.words().to_owned()));
    parts.extend(kind.active.as_ref().map(|count| count.words.clone()));
    parts.join(", ")
}

/// The words a copy's row is called by: what it shows, where it stands,
/// and how its declaration's last Turn off or Turn on went, while that has
/// something to say.
pub(crate) fn copy_label(copy: &CopyLine, name: &str) -> String {
    let words = &copy.words;
    let state = match copy.home {
        Home::Active => copies::active_title(name),
        Home::Paused => PAUSED.to_owned(),
        Home::Approval => APPROVAL.to_owned(),
        Home::OnHold => ON_HOLD.to_owned(),
        Home::Off => OFF.to_owned(),
        Home::History => copy.reason.unwrap_or(copies::HISTORY).to_owned(),
        Home::Attention => copy
            .reason
            .map_or_else(|| ATTENTION.to_owned(), str::to_owned),
    };
    let outcome = copy
        .switch_state()
        .and_then(|(state, _)| outcome_words(state, false, name))
        .map(|(words, _)| words);
    sentences(
        [
            Some(words.title.as_str()),
            words.source.as_deref(),
            copy.catalog_words,
            words.when.as_deref(),
            words.cadence,
            words.ends,
            Some(state.as_str()),
            outcome.as_deref(),
        ]
        .into_iter()
        .flatten(),
    )
}

/// The parts a row shows, each ended as a sentence, so a screen reader
/// pauses between them.
pub(super) fn sentences<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts
        .map(|part| {
            let part = part.trim();
            if part.ends_with(['.', '?', '!', '\u{2026}']) {
                part.to_owned()
            } else {
                format!("{part}.")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl CopyLine {
    /// How its declaration's switch stands, and whether this copy carries
    /// it; none for a copy of no declaration with a switch.
    pub(crate) fn switch_state(&self) -> Option<(SwitchState, bool)> {
        match (&self.toggle, self.outcome) {
            (Some(toggle), _) => Some((toggle.switch.state, true)),
            (None, Some(state)) => Some((state, false)),
            (None, None) => None,
        }
    }
}

/// What a declaration's switch standing as `state` says on a row of the
/// declaration, and whether it says a failure. While its write is on its
/// way, the row that carries the switch shows it greyed and every other
/// copy says it is saving. A refusal is Prefrontal's answer to that write
/// alone; a persona list that couldn't be read after the write says so in
/// the words the details used, and the switch waits for a list.
pub(crate) fn outcome_words(
    state: SwitchState,
    carries: bool,
    name: &str,
) -> Option<(String, bool)> {
    match state {
        SwitchState::Sending if !carries => Some((SAVING.to_owned(), false)),
        SwitchState::Refused => Some((SWITCH_REFUSED.to_owned(), true)),
        SwitchState::Awaiting { failed: true } => Some((persona_failure(name), true)),
        SwitchState::Ready | SwitchState::Sending | SwitchState::Awaiting { failed: false } => None,
    }
}

/// Everything the list needs at hand while Rune builds its rows later.
pub(crate) struct Listed {
    pub entries: Rc<Vec<Entry>>,
    pub focus: Shared<Option<String>>,
    pub name: String,
    /// The page's opening, which a press on its link to the Flows place
    /// keeps.
    pub opening: String,
}

pub(crate) fn listed(s: &App, opened: &Opened) -> Listed {
    Listed {
        entries: Rc::new(entries(s, opened)),
        focus: opened.flows.focus.clone(),
        name: name(s, opened).to_owned(),
        opening: opened.opening.clone(),
    }
}

#[cfg(test)]
tests_in! { persona: mod tests; }
