//! The page that says what an Alfonso is made of, in tabs: Tools (its
//! persona's capabilities and this computer's others), Flows, Skills, the
//! role each kind of worker it starts runs, Plugins, Abilities and its
//! project's memory, with what the person may change. The head, the tab
//! strip and the foot with Save stay in place; only the shown tab's panel
//! scrolls, and each tab keeps where it was scrolled while another is
//! shown. It opens over the Alfonso's details, from its Made of row, on
//! Tools, and goes back to them when it closes; it opens from the hire form
//! too, before the Alfonso exists, with only Tools, Flows and Skills.
//!
//! Checking, picking and switching tabs only change the page's draft, and a
//! tab switch changes none of it. One press on
//! Save, which the input gate lets through once, sends every change as one
//! batch (`agent.configure`), each plugin switched on or off as its own
//! call to Service Connections (`plugin_access.grant`, which this
//! computer's check must pass, or `plugin_access.revoke`), and each ability
//! ticked on, unticked or with changed picks as its own call to Browser and
//! Computer Use (`ability_access.grant`, which this computer's check must
//! pass, or `ability_access.revoke`), except that a Browser and Computer
//! Use whose list gives `grant_items` takes every grant in one call, under
//! one check; the press authorizes exactly those
//! calls, whichever tab their changes were made on. The app never sends any
//! of them again by itself, and saving the
//! same batch again after a failure sends the same request under the same
//! key, as long as the connection it went over is still the page's. Save
//! waits, whatever tab the changes are on, until what the Alfonso is made of
//! has been read since the page opened and since anything said it changed;
//! after a read that failed, the page says so over the rows, with Check
//! again, and what the Alfonso is made of can't be changed until a read
//! lands. A saved change waits as the Alfonso's next plan, which the
//! plan-change view shows; a plugin switch or an ability change holds at
//! once. What each row shows, and what may change, is core's
//! (`panes::persona_config`).
//!
//! For an Alfonso held on a paired computer, the Plugins tab lists that
//! computer's plugins and its switches go to that computer's Service
//! Connections, over the link and offers its list was read under. The
//! Abilities tab likewise lists that computer's abilities, reads their
//! choices there and sends their changes there. A switch or an ability
//! change made over one computer, binding, link or set of offers is left
//! behind when any of them changes, and its row is drawn under a key that
//! names them, so neither a press nor a key on it can reach a list read
//! since.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::{Rc, Weak};

use alfonso_core::gate::Operation;
use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::panes::persona_config::abilities::{self, Abilities, ChoicesRead, Unconfirmed};
use alfonso_core::panes::persona_config::plugins::{
    self as plugin_rules, PluginSave, Servers, Switch, Switches,
};
use alfonso_core::panes::persona_config::{
    self as rules, DELIVERIES, Draft, Item, Mode, Move, Save, Tab,
};
use alfonso_core::wire::ability_access::{Ability, GrantItems, State, Switched};
use alfonso_core::wire::agent_configuration::{Configuration, Kind, SkillChange};
use alfonso_core::wire::plugin_access::{Access, Refusal};
use alfonso_core::wire::{ability_access as abilities_wire, outbox};
use rune::{Key, KeyEvent, Live, Mods, TextEdit, Tx, WakeKey};

use super::Dialog;
use crate::shown::Shown;
use crate::source::agent_dialogs::persona_config::{
    self as source, AbilityChanges, AbilityPlace, AccessAt, Answer, Followed, PairedAccess,
    PluginPlace, PluginSwitches, ReadStamp, Reply,
};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::Painted;

mod ability_draw;
pub(crate) mod ability_scenes;
pub(crate) mod address_scenes;
pub(crate) mod change_scenes;
mod draw;
pub(crate) mod flow_scenes;
mod flows;
mod grant_batch;
#[cfg(test)]
pub(crate) mod grant_samples;
mod plugin_draw;
mod plugin_scenes;
pub(crate) mod scenes;
mod served_scenes;
mod skill_scenes;
mod skills;
mod tab_strip;
#[cfg(all(test, tests_in = "persona"))]
mod tests;
pub(crate) mod typed;

/// The foot's Save, Done in the hire form.
pub(crate) const SAVE: &str = "persona-config-save";
pub(crate) const CANCEL: &str = "persona-config-cancel";
/// The hire form's Use the defaults.
pub(crate) const DEFAULTS: &str = "persona-config-defaults";
/// The head's way back to the hire form.
pub(crate) const BACK: &str = "persona-config-back";
/// The line that says the last read failed, and its Check again.
pub(crate) const FAILED: &str = "persona-config-read-failed";
pub(crate) const CHECK_READ: &str = "persona-config-check-read";
/// The strip of tabs over the panel.
pub(crate) const TABS: &str = "persona-config-tabs";
/// The strip and the panel under it, between the head and the foot.
pub(crate) const BODY: &str = "persona-config-body";

/// The tab named `tab` in the strip.
pub(crate) fn tab_key(tab: Tab) -> String {
    format!("persona-config-tab-{}", tab.words().to_lowercase())
}

/// The scrolled panel of `tab`. Each tab's panel has a key of its own, so
/// the one shown mounts afresh and takes back where it was scrolled.
pub(crate) fn list_key(tab: Tab) -> String {
    format!("persona-config-list-{}", tab.words().to_lowercase())
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Capability => "capability",
        Kind::Flow => "flow",
        Kind::Skill => "skill",
    }
}

/// The key of one of `item`'s controls: its check, its opener, its choice…
pub(crate) fn control_key(item: &Item, part: &str) -> String {
    format!("persona-config-{}-{}-{part}", kind_word(item.kind), item.id)
}

/// The key of one single tool's check inside an opened capability.
pub(crate) fn tool_key(item: &Item, tool: &str) -> String {
    format!("{}-{tool}", control_key(item, "tool"))
}

/// The key of one of a plugin row's controls: its switch, its arrow…
pub(crate) fn plugin_key(package: &str, part: &str) -> String {
    format!("persona-config-plugin-{package}-{part}")
}

/// The key of one of the controls of a plugin row drawn from a list read
/// at `at`. A paired computer's rows carry the numbers of the Fonso's
/// binding, the link and the offers the list was read over, never the
/// computer's own identifier: two computers may list the same package, and
/// a press that began on a row of one list must never end on a row of
/// another.
pub(crate) fn plugin_key_at(at: &AccessAt, package: &str, part: &str) -> String {
    match at {
        AccessAt::Here => plugin_key(package, part),
        AccessAt::Paired(PairedAccess {
            binding,
            link,
            offers,
            ..
        }) => format!("persona-config-plugin-{binding}-{link}-{offers}-{package}-{part}"),
    }
}

/// The key of one of an ability row's controls: its check, the line that
/// opens its lists, one option of a list…
pub(crate) fn ability_key(ability: &str, part: &str) -> String {
    format!("persona-config-ability-{ability}-{part}")
}

/// The key of one of the controls of an ability row drawn from a list read
/// at `at`, named as [`plugin_key_at`] names a plugin row's.
pub(crate) fn ability_key_at(at: &AccessAt, ability: &str, part: &str) -> String {
    match at {
        AccessAt::Here => ability_key(ability, part),
        AccessAt::Paired(PairedAccess {
            binding,
            link,
            offers,
            ..
        }) => format!("persona-config-ability-{binding}-{link}-{offers}-{ability}-{part}"),
    }
}

/// The wake for the next read of the abilities' list while one turned off
/// isn't confirmed yet. Each poll asks for it again and replaces the last.
const READ_AGAIN: WakeKey = WakeKey::new(0x4142_494c_4954_5953);

/// The Plugins section's Open the Catalog, while no plugin is installed.
pub(crate) const PLUGINS_CATALOG: &str = "persona-config-plugins-catalog";

/// One opening of the page.
pub struct Opened {
    opening: String,
    /// The Alfonso it is about; none in the hire form.
    agent: Option<String>,
    /// The computer this page was opened for. Keep the person's draft on
    /// that computer even if another holder gives a configuration read.
    holder: Option<String>,
    /// The name the hire form gives the Alfonso it will make.
    name: Option<String>,
    mode: Mode,
    /// The persona's title, which the head names.
    persona: Option<String>,
    /// The tab shown.
    tab: Tab,
    /// How far each tab's panel was last scrolled, by its place in
    /// [`Tab::ALL`]. A tab's panel is drawn only while it is shown, so
    /// Rune forgets its offset when another tab is picked; the panel writes
    /// it here as it scrolls and scrolls back to it when it shows again.
    scrolls: [Live<f32>; Tab::ALL.len()],
    /// The person's changes over what Prefrontal last said; none until a
    /// read has answered.
    draft: Option<Draft>,
    /// The capabilities opened to list their single tools, and the skills
    /// opened to show their reference.
    opened: BTreeSet<Item>,
    save: Save,
    /// The person's plugin switches over Service Connections' last list,
    /// and what Save's calls for them came to.
    switches: Switches,
    /// Where the list the switches were made over was read. They count
    /// only while the plugins are still there: a move, a new link or new
    /// offers leave them behind, and the person switches afresh over the
    /// list read there.
    switches_at: AccessAt,
    /// The person's ability changes over Browser and Computer Use's last
    /// list, and what Save's calls for them came to.
    abilities: Abilities,
    /// Where the list the ability changes were made over was read. They
    /// count only while the abilities are still there, as the switches do.
    abilities_at: AccessAt,
    /// What is typed in the search over each list of an ability that can
    /// be searched, by the ability and the list's key. Typing narrows the
    /// list only; it changes nothing that is picked. So it has a cell of its
    /// own: counted as a change of the page, it would make Save's button one
    /// drawn for an earlier page, whose press does nothing.
    searches: Shown<BTreeMap<(String, String), TextEdit>>,
    /// The editors of the abilities' typed sections, in a cell of their own
    /// for the same reason: the keyboard entering or leaving a field is no
    /// change of the page.
    typed: Shown<typed::Editors>,
    grant: Option<grant_batch::Progress>,
    /// A call of the last Save was refused, may not have landed, or turned
    /// an ability off that isn't confirmed yet, so the page stays open,
    /// saying which, when the last call answers. So it does when the
    /// Alfonso moved or its connection was replaced before the last call
    /// answered: the page has what it is made of read afresh, and that read
    /// says what was saved.
    stays_open: bool,
    /// The person changed something since the last press on Save, which that
    /// Save knows nothing of: the page stays open for it.
    changed_since: bool,
    /// The keyboard was moved to the shown tab's rows as the line over them
    /// went. The next poll gives it to the tab, had it no row to go to.
    left_check: std::cell::Cell<bool>,
    /// What the Flows tab has open, where its list was and which of its
    /// controls last held the keyboard.
    flows: flows::View,
    /// The skill at the top of an existing Alfonso's skills, and how far its
    /// top stood from the list's, when another tab was shown. Written
    /// outside a draw.
    skills_at: flows::Shared<Option<(String, f32)>>,
    /// The batch Save was last drawn for, and the number that names the
    /// drawing. A press on Save acts only on the batch its button showed.
    save_button: RefCell<SaveButton>,
}

/// Save as last drawn: the batch its button showed, kept alive by the
/// button's press alone, and the revision its parent's key carries.
#[derive(Default)]
struct SaveButton {
    last: Weak<Painted<Batch>>,
    revision: u64,
}

impl Opened {
    fn new(agent: Option<String>, mode: Mode, persona: Option<String>) -> Self {
        Self {
            opening: outbox::new_id(),
            agent,
            holder: None,
            name: None,
            mode,
            persona,
            tab: Tab::default(),
            scrolls: std::array::from_fn(|_| Live::new(0.)),
            draft: None,
            opened: BTreeSet::new(),
            save: Save::default(),
            switches: Switches::default(),
            switches_at: AccessAt::Here,
            abilities: Abilities::default(),
            abilities_at: AccessAt::Here,
            searches: Shown::default(),
            typed: Shown::default(),
            grant: None,
            stays_open: false,
            changed_since: false,
            left_check: std::cell::Cell::default(),
            flows: flows::View::default(),
            skills_at: flows::Shared::default(),
            save_button: RefCell::default(),
        }
    }

    /// The page from the hire form for a persona not yet hired, on what a
    /// fresh hire on it would get. Nothing live opens it yet: the hire form's
    /// row that does is to come.
    pub(crate) fn hire(name: &str, persona: Option<String>, read: Configuration) -> Self {
        let mut opened = Self::new(None, Mode::Hire, persona);
        opened.name = Some(name.to_owned());
        opened.take_read(&read);
        opened
    }

    /// The page from the hire form's Made of row: what a hire named `name`
    /// on the persona titled `persona` would be made of, as Prefrontal read
    /// it. It only shows; nothing on it changes or sends.
    pub(crate) fn preview(name: &str, persona: Option<String>, read: Configuration) -> Self {
        let mut opened = Self::new(None, Mode::Preview, persona);
        opened.name = Some(name.to_owned());
        opened.take_read(&read);
        opened
    }

    /// Takes what Prefrontal last said, keeping the person's changes on top
    /// of it. Says whether anything changed.
    fn take_read(&mut self, read: &Configuration) -> bool {
        match &mut self.draft {
            Some(draft) => draft.reread(read.clone()),
            None => {
                self.draft = Some(Draft::new(read.clone()));
                true
            }
        }
    }

    /// The tabs this opening shows, in order.
    fn tabs(&self) -> &'static [Tab] {
        rules::tabs(self.mode)
    }

    /// Whether any call of the last Save is still to answer.
    fn sending(&self) -> bool {
        self.save.sending() || self.switches.sending() || self.abilities.sending()
    }

    /// Notes the connection the page reads and saves over now. Another one
    /// than before ends what was sent over the last ([`Save::set_route`]),
    /// and keeps the page open when any of it had yet to answer.
    fn follow(&mut self, now: rules::Route) {
        let sending = self.sending();
        if self.save.set_route(now) {
            self.stays_open |= sending;
        }
    }
}

/// The Alfonsos whose configuration page the window `which` holds, shown or
/// kept under another dialog.
pub(crate) fn held_agents(s: &App, which: impl Which) -> Vec<String> {
    let window = s.windows.get(which);
    window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::PersonaConfig(opened) => opened.agent.clone(),
            _ => None,
        })
        .collect()
}

/// Whether the window `which` holds a configuration page whose Plugins
/// section lists this computer's plugins, which take their words from the
/// catalog's list.
pub(crate) fn wants_catalog(s: &App, which: impl Which) -> bool {
    held_agents(s, which)
        .iter()
        .any(|agent| !s.data.elsewhere(agent))
}

/// Opens `page` over the dialog the window shows, which stays beneath it
/// and has the keyboard back on `back` when the page closes.
pub(crate) fn cover(s: &mut App, page: Opened, back: &str, tx: &mut Tx) {
    s.cover_with_reader(
        tx.window_key(),
        Dialog::PersonaConfig(Box::new(page)),
        Some(back.to_owned()),
    );
    crate::ui::focus_when_shown(tx, super::SURFACE);
    tx.instant();
}

/// Opens the page for `agent` over its details, which stay beneath it and
/// have the keyboard back on `back` when it closes.
pub(crate) fn open(s: &mut App, agent: &str, back: &str, tx: &mut Tx) {
    if s.agent(agent).is_none() {
        return;
    }
    let persona = s
        .data
        .details
        .by_agent
        .get(agent)
        .and_then(|details| details.persona.as_ref())
        .map(|persona| persona.title.clone());
    let mut opened = Opened::new(Some(agent.to_owned()), Mode::Alfonso, persona);
    opened.holder = s.data.write_place(agent).fingerprint().map(str::to_owned);
    opened.follow(source::connection(&s.data, agent));
    if let Some(read) = s
        .data
        .configurations
        .of(agent)
        .and_then(|held| held.read.as_ref())
    {
        opened.take_read(read);
    }
    s.cover_with_reader(
        tx.window_key(),
        Dialog::PersonaConfig(Box::new(opened)),
        Some(back.to_owned()),
    );
    // The worker roles change in the Catalog, which no watch here follows,
    // and the plugins in the Catalog and in other Alfonsos' pages, whose
    // changes this app follows no event of: each opening reads them afresh.
    source::read_page_again(&mut s.data, agent);
    crate::ui::focus_when_shown(tx, super::SURFACE);
    tx.instant();
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::PersonaConfig(opened) => Some(opened),
        _ => None,
    }
}

/// A dialog behind another dialog keeps its draft but does not keep a
/// flow watch open. A hire preview has no Alfonso whose flows we can read.
pub(crate) fn flows_shown(s: &App, which: impl Which) -> Option<&str> {
    let page = opened(s, which)?;
    if page.mode == Mode::Alfonso && page.tab == Tab::Flows {
        page.agent.as_deref()
    } else {
        None
    }
}

/// The Alfonso of the page on top in the window `which` while it keeps a
/// row waiting for a flow it turned on to return: a change to that
/// Alfonso's flows makes its persona's list due again, until the list names
/// the returned copy.
pub(crate) fn marked_agent(s: &App, which: impl Which) -> Option<String> {
    let page = opened(s, which)?;
    if page.mode == Mode::Alfonso && page.flows.marked() {
        page.agent.clone()
    } else {
        None
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::PersonaConfig(opened) => Some(opened),
        _ => None,
    }
}

/// Whether what the Alfonso of the page `opened` is made of can't be
/// changed now, because the last read of it failed: nobody knows whether it
/// is still as the page shows it. The person's changes stay as they are.
/// Plugins and abilities have reads of their own, which this says nothing
/// of.
fn frozen(s: &App, opened: &Opened) -> bool {
    read_failed(s, opened).is_some()
}

/// Changes the page's draft in the window `tx` is for, and draws again
/// when it changed. Nothing changes while the page is [`frozen`].
fn edit(s: &mut App, tx: &mut Tx, change: impl FnOnce(&mut Draft) -> bool) {
    if opened(s, tx.window_key()).is_some_and(|page| frozen(s, page)) {
        return;
    }
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    let Some(draft) = &mut opened.draft else {
        return;
    };
    if change(draft) {
        opened.changed_since = true;
        tx.instant();
    }
}

/// Shows `tab` in the window `tx` is for, and gives it the keyboard. Only
/// the tab shown changes: every tab keeps its changes and where it was
/// scrolled.
pub(crate) fn pick_tab(s: &mut App, tab: Tab, tx: &mut Tx) {
    // A shared look first: a mutable borrow of the dialog would draw it
    // again even when the tab is already shown.
    let Some(shown) = opened(s, tx.window_key()) else {
        return;
    };
    if !shown.tabs().contains(&tab) {
        return;
    }
    if shown.tab != tab {
        // The Flows and the Skills list are drawn only while their tab
        // shows: where one stands is read now, from the list as last laid
        // out, to come back to.
        match shown.tab {
            Tab::Flows => flows::leaving(shown, tx),
            Tab::Skills => skills::leaving(shown, tx),
            _ => {}
        }
        if let Some(opened) = opened_mut(s, tx.window_key()) {
            opened.tab = tab;
            tx.instant();
        }
    }
    crate::ui::focus(tx, tab_key(tab));
}

/// The arrows, Home and End while a tab holds the keyboard: the arrows show
/// the tab beside it, round from one end to the other, and Home and End the
/// first and the last. Tab from the shown Flows tab goes back to the control
/// of its list that last held the keyboard, where it still is. Says whether
/// it took the key.
pub(crate) fn strip_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let step = match ev.key {
        Key::Left => Move::Previous,
        Key::Right => Move::Next,
        Key::Home => Move::First,
        Key::End => Move::Last,
        // Check again, over the rows, comes before any of them.
        Key::Tab if ev.mods == Mods::default() => {
            let failed =
                opened(s, tx.window_key()).is_some_and(|page| read_failed(s, page).is_some());
            return !failed && flows::enter(s, tx);
        }
        _ => return false,
    };
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(shown) = opened(s, tx.window_key()) else {
        return false;
    };
    let to = rules::moved(shown.tabs(), shown.tab, step);
    pick_tab(s, to, tx);
    true
}

/// The tab whose panel draws `item`'s row.
fn tab_of(item: &Item) -> Tab {
    match item.kind {
        Kind::Capability => Tab::Tools,
        Kind::Flow => Tab::Flows,
        Kind::Skill => Tab::Skills,
    }
}

/// Whether the page in the window `tx` is for shows `tab`. A control in a
/// tab's panel acts only while its tab is shown: a press aimed at the panel
/// drawn before another tab was picked can arrive after the pick, before
/// the next frame takes that panel's controls away, and must change nothing
/// on a tab the person no longer sees. Save and the foot's other buttons
/// stand outside the tabs and send the changes made on every tab.
fn showing(s: &App, tab: Tab, tx: &Tx) -> bool {
    opened(s, tx.window_key()).is_some_and(|opened| opened.tab == tab)
}

/// Whether this computer can't serve `item`: a flow whose module doesn't
/// run here.
fn greyed(s: &App, item: &Item, draft: &Draft) -> bool {
    item.kind == Kind::Flow
        && draft
            .edited()
            .flows()
            .find(|flow| flow.package == item.id)
            .is_some_and(|flow| rules::flow_greyed(flow, |module| s.data.health.runs(module)))
}

/// Checks or unchecks a row, if the person may. The skills of an existing
/// Alfonso are never checked or unchecked: each takes one of its choices
/// ([`skills::pick`]).
pub(crate) fn toggle(s: &mut App, item: &Item, tx: &mut Tx) {
    if !showing(s, tab_of(item), tx) {
        return;
    }
    let existing = opened(s, tx.window_key()).is_some_and(|page| page.mode == Mode::Alfonso);
    if existing && item.kind == Kind::Skill {
        return;
    }
    let greyed = opened(s, tx.window_key())
        .and_then(|opened| opened.draft.as_ref())
        .is_some_and(|draft| greyed(s, item, draft));
    edit(s, tx, |draft| draft.toggle(item, greyed));
}

/// Opens a capability to list its single tools, or a skill to show its
/// reference, or folds it.
pub(crate) fn toggle_open(s: &mut App, item: &Item, tx: &mut Tx) {
    if !showing(s, tab_of(item), tx) {
        return;
    }
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        if !opened.opened.remove(item) {
            opened.opened.insert(item.clone());
        }
        tx.instant();
    }
}

pub(crate) fn toggle_tool(s: &mut App, item: &Item, tool: &str, tx: &mut Tx) {
    if !showing(s, tab_of(item), tx) {
        return;
    }
    edit(s, tx, |draft| draft.toggle_tool(&item.id, tool));
}

/// Picks Direct, Pinned or Search, by its place in [`DELIVERIES`].
pub(crate) fn pick_delivery(s: &mut App, item: &Item, at: usize, tx: &mut Tx) {
    if !showing(s, tab_of(item), tx) {
        return;
    }
    let Some(delivery) = DELIVERIES.get(at).cloned() else {
        return;
    };
    edit(s, tx, |draft| draft.pick_delivery(&item.id, delivery));
}

/// Opens the menu of the modules that could serve a capability.
pub(crate) fn open_served_by(s: &mut App, item: &Item, tx: &mut Tx) {
    let tab = tab_of(item);
    if !showing(s, tab, tx) || opened(s, tx.window_key()).is_some_and(|page| frozen(s, page)) {
        return;
    }
    let Some(capability) = opened(s, tx.window_key())
        .and_then(|opened| opened.draft.as_ref())
        .and_then(|draft| {
            draft
                .edited()
                .capabilities()
                .find(|found| found.tag == item.id)
        })
        .cloned()
    else {
        return;
    };
    let names = &s.data.module_names;
    let checked = capability
        .candidates
        .iter()
        .position(|candidate| capability.served_by.as_deref() == Some(candidate));
    let items = capability
        .candidates
        .iter()
        .map(|candidate| {
            let (tag, module) = (item.id.clone(), candidate.clone());
            crate::menu::Item::action(names.name(candidate).to_owned(), move |s, tx| {
                if showing(s, tab, tx) {
                    edit(s, tx, |draft| draft.pick_served_by(&tag, &module));
                }
            })
        })
        .collect();
    crate::menu::Opened::new(control_key(item, "served"), rules::SERVED_BY, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// Opens the Catalog, where the module a flow needs, or a plugin, can be
/// installed, from a button on the tab `from`. The page and the dialogs
/// under it close first.
pub(crate) fn install(s: &mut App, from: Tab, tx: &mut Tx) {
    if showing(s, from, tx) {
        leave_for_catalog(s, tx);
    }
}

/// Closes the page and the dialogs under it, and opens the Catalog.
fn leave_for_catalog(s: &mut App, tx: &mut Tx) {
    close_all(s, tx);
    s.open_view_keyed(alfonso_core::panes::catalog::TITLE, tx);
}

/// Closes the dialog on top in the window `tx` is for and every dialog
/// under it.
fn close_all(s: &mut App, tx: &mut Tx) {
    while s.windows.get(tx.window_key()).dialog.is_some() {
        s.close_dialog(tx.window_key());
    }
}

/// Opens the Catalog with the plugin `package` picked, so its own pane says
/// what it does. The page and the dialogs under it close first, as for
/// [`install`].
pub(crate) fn open_plugin(s: &mut App, package: &str, tx: &mut Tx) {
    if !showing(s, Tab::Plugins, tx) {
        return;
    }
    leave_for_catalog(s, tx);
    let pick = Pick::Package(package.to_owned());
    let own = &mut s.windows.get_mut(tx.window_key()).panes.catalog;
    if own.chip != Chip::Plugins {
        own.chip = Chip::Plugins;
    }
    if own.pick.as_ref() != Some(&pick) {
        own.pick = Some(pick);
    }
}

/// Whether the page holds something closing it would drop: a change on any
/// tab, a staged plugin switch or ability change, a Save on its way, or a
/// Save refused or not yet confirmed for the changes as they stand. It goes
/// by the same pending data as the note in the page's foot beside Save,
/// which shows exactly while any of that is held, and by the Save calls on
/// their way besides. Before the first read there is no draft and no copy
/// to leave for, so it says yes.
pub(super) fn holds_changes(s: &App, opened: &Opened) -> bool {
    let Some(draft) = &opened.draft else {
        return true;
    };
    let plugins = plugin_pending(s, opened);
    let pending = abilities_now(s, opened).pending;
    let foot = abilities::foot(opened.mode, draft, &opened.save, plugins, &pending);
    foot.note.is_some() || plugins.sending || opened.sending() || opened.grant.is_some()
}

/// No plugin switched: what a page holds over a list it made no switch on.
static NO_SWITCHES: Switches = Switches::new();

/// No ability changed: what a page holds over a list it changed nothing on.
static NO_ABILITIES: Abilities = Abilities::new();

impl Opened {
    /// The person's plugin switches, while they were made over a list read
    /// at `at`, where the plugins are now; none otherwise. A switch made
    /// over another computer's list, or over a link or offers since
    /// replaced, is never shown, saved or sent.
    fn switches_over(&self, at: Option<&AccessAt>) -> &Switches {
        if at == Some(&self.switches_at) {
            &self.switches
        } else {
            &NO_SWITCHES
        }
    }

    /// The person's ability changes, while they were made over a list read
    /// at `at`, where the abilities are now; none otherwise, as for
    /// [`Self::switches_over`].
    fn abilities_over(&self, at: Option<&AccessAt>) -> &Abilities {
        if at == Some(&self.abilities_at) {
            &self.abilities
        } else {
            &NO_ABILITIES
        }
    }
}

/// Where the plugins of the page's Alfonso are read and switched now; none
/// in the hire form, or while the Alfonso's computer can't be read.
fn plugin_place(s: &App, opened: &Opened) -> Option<PluginPlace> {
    source::plugin_place(&s.data, opened.agent.as_deref()?)
}

/// Service Connections' last list of the plugins the page's Alfonso may
/// use, which a switch may change, with where it was read: only one read
/// where the plugins are now, from a computer that shares both switches.
/// None before it answers, and none for an Alfonso whose computer can't be
/// read now: nothing stands in for its list, this computer's least of all.
fn plugin_list<'a>(s: &'a App, opened: &Opened) -> Option<(AccessAt, &'a [Access])> {
    let place = plugin_place(s, opened)?;
    let held = s.data.configurations.of(opened.agent.as_deref()?)?;
    if !place.switchable || held.plugins_at.as_ref() != Some(&place.at) {
        return None;
    }
    Some((place.at, held.plugins.as_deref()?))
}

/// The servers behind the plugins listed at `at`, as the connections
/// overview this app holds names them, which is the one the page draws
/// with: this computer's overview for this computer's plugins. This app
/// reads no other computer's overview, so a paired computer's plugins have
/// none, and a local server's plugin there can't be checked.
fn plugin_servers<'a>(s: &'a App, at: Option<&AccessAt>) -> Servers<'a> {
    match at {
        Some(AccessAt::Here) => Servers::of(s.data.connections.overview.as_ref()),
        _ => Servers::NONE,
    }
}

/// What the page's plugin switches add to its foot and its Save now.
fn plugin_pending(s: &App, opened: &Opened) -> PluginSave {
    let at = plugin_place(s, opened).map(|place| place.at);
    let list = plugin_list(s, opened).map(|(_, list)| list);
    opened.switches_over(at.as_ref()).pending(list)
}

/// What the Plugins tab draws for an Alfonso held as `held`, whose plugins
/// are at `place` now, with where the list it shows was read. A list read
/// where the plugins are now shows as it is. A paired computer's list
/// from an earlier link or offers stays in sight with every switch held,
/// until a fresh one answers or a fresh read fails. Another computer's
/// list is never shown.
fn plugin_read<'a>(
    held: Option<&'a Followed>,
    place: Option<&'a PluginPlace>,
) -> (plugin_rules::Read<'a>, Option<&'a AccessAt>) {
    let Some(place) = place else {
        let read = plugin_rules::Read {
            list: None,
            failed: None,
            place: plugin_rules::Place::Elsewhere,
        };
        return (read, None);
    };
    let list = held.and_then(|held| Some((held.plugins.as_deref()?, held.plugins_at.as_ref()?)));
    let failed = held
        .filter(|held| held.plugins_failed_at.as_ref() == Some(&place.at))
        .and_then(|held| held.plugins_failed.as_deref());
    let fresh = list.filter(|(_, at)| **at == place.at);
    let (shown, rules_place) = match &place.at {
        AccessAt::Here => (fresh, plugin_rules::Place::Here),
        AccessAt::Paired(now) => {
            let earlier = list.filter(|_| failed.is_none()).filter(
                |(_, at)| matches!(at, AccessAt::Paired(then) if then.computer == now.computer),
            );
            let rules_place = plugin_rules::Place::Paired {
                name: place.name.as_deref(),
                switchable: place.switchable && fresh.is_some(),
            };
            (fresh.or(earlier), rules_place)
        }
    };
    let read = plugin_rules::Read {
        list: shown.map(|(list, _)| list),
        failed,
        place: rules_place,
    };
    (read, shown.map(|(_, at)| at))
}

/// Switches a plugin on or off in the page's draft, if the person may: on
/// a row of the list read at `drawn`, while that is still the list a switch
/// may change. Switches made over a list read anywhere else are left
/// behind.
pub(crate) fn toggle_plugin(s: &mut App, package: &str, drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Plugins, tx) {
        return;
    }
    let Some((at, list)) = opened(s, tx.window_key())
        .and_then(|opened| plugin_list(s, opened))
        .filter(|(at, _)| at == drawn)
        .map(|(at, list)| (at, list.to_vec()))
    else {
        return;
    };
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if opened.switches_at != at {
        opened.switches = Switches::new();
        opened.switches_at = at;
    }
    if opened.switches.toggle(&list, package) {
        opened.changed_since = true;
        tx.instant();
    }
}

/// The hire form's Use the defaults: every change undone.
pub(crate) fn use_defaults(s: &mut App, tx: &mut Tx) {
    edit(s, tx, Draft::reset);
}

/// No ability's choices read yet.
static NO_CHOICES: BTreeMap<String, ChoicesRead> = BTreeMap::new();

/// No ability turned off that isn't confirmed yet.
static ALL_CONFIRMED: Unconfirmed = Unconfirmed::new();

/// Where the abilities of the page's Alfonso are read and changed now;
/// none in the hire form, or while the Alfonso's computer can't be read.
fn ability_place(s: &App, opened: &Opened) -> Option<AbilityPlace> {
    source::ability_place(&s.data, opened.agent.as_deref()?)
}

/// Browser and Computer Use's last list of the abilities the page's
/// Alfonso may use, with where it was read, while that is where the
/// abilities are now. None before it answers, and none for an Alfonso
/// whose computer can't be read now: nothing stands in for its list, this
/// computer's least of all.
fn fresh_abilities<'a>(s: &'a App, opened: &Opened, place: &AbilityPlace) -> Option<&'a Followed> {
    s.data
        .configurations
        .of(opened.agent.as_deref()?)
        .filter(|held| held.abilities_at.as_ref() == Some(&place.at))
}

/// The same list, which a check may change: only while the computer it
/// was read from shares the choices and both changes.
fn ability_list<'a>(s: &'a App, opened: &Opened) -> Option<(AccessAt, &'a [Ability])> {
    let place = ability_place(s, opened).filter(|place| place.changeable)?;
    let list = fresh_abilities(s, opened, &place)?.abilities.as_deref()?;
    Some((place.at, list))
}

/// What the page's Abilities section reads from, for an Alfonso whose
/// abilities are at `place` now, with where the list it shows was read:
/// Browser and Computer Use's last list for the page's Alfonso and what
/// each ability may reach. A list read where the abilities are now shows
/// as it is, with its choices. A paired computer's list from an earlier
/// link or offers stays in sight with nothing on it to change and none of
/// its choices, until a fresh one answers or a fresh read fails. Another
/// computer's list is never shown, nor any for an Alfonso whose computer
/// can't be read now.
fn ability_read<'a>(
    s: &'a App,
    opened: &'a Opened,
    place: Option<&'a AbilityPlace>,
) -> (abilities::Read<'a>, Option<&'a AccessAt>) {
    let agent = opened.agent.as_deref();
    let held = agent.and_then(|agent| s.data.configurations.of(agent));
    let name = agent.and_then(|agent| s.agent(agent)).map_or_else(
        || opened.name.as_deref().unwrap_or_default(),
        |agent| agent.name.as_str(),
    );
    let computer = s.data.this_computer.as_deref();
    let Some(place) = place else {
        let read = abilities::Read {
            list: None,
            grant_items: GrantItems::Absent,
            failed: None,
            place: abilities::Place::Elsewhere,
            choices: &NO_CHOICES,
            unconfirmed: &ALL_CONFIRMED,
            computer,
            name,
            fonsos: s,
        };
        return (read, None);
    };
    let list =
        held.and_then(|held| Some((held.abilities.as_deref()?, held.abilities_at.as_ref()?)));
    let failed = held
        .filter(|held| held.abilities_failed_at.as_ref() == Some(&place.at))
        .and_then(|held| held.abilities_failed.as_deref());
    let fresh = list.filter(|(_, at)| **at == place.at);
    let (shown, rules_place) = match &place.at {
        AccessAt::Here => (fresh, abilities::Place::Here),
        AccessAt::Paired(now) => {
            let earlier = list.filter(|_| failed.is_none()).filter(
                |(_, at)| matches!(at, AccessAt::Paired(then) if then.computer == now.computer),
            );
            let rules_place = abilities::Place::Paired {
                name: place.name.as_deref(),
                switchable: place.changeable && fresh.is_some(),
            };
            (fresh.or(earlier), rules_place)
        }
    };
    let read = abilities::Read {
        list: shown.map(|(list, _)| list),
        // What the list said of grants of several abilities only changes
        // what Save sends, which is read where the abilities are now.
        grant_items: held
            .filter(|_| fresh.is_some())
            .and_then(|held| held.grant_items)
            .unwrap_or(GrantItems::Absent),
        failed,
        place: rules_place,
        // Choices belong to the list read where the abilities are now.
        choices: held
            .filter(|_| fresh.is_some())
            .map_or(&NO_CHOICES, |held| &held.choices),
        unconfirmed: agent.zip(shown).map_or(&ALL_CONFIRMED, |(agent, (_, at))| {
            s.data.configurations.unconfirmed(agent, at)
        }),
        computer,
        name,
        fonsos: s,
    };
    (read, shown.map(|(_, at)| at))
}

/// The page's ability changes as Save would send them now.
struct AbilitiesNow<'a> {
    /// Where the abilities are now; none while the Alfonso's computer
    /// can't be read.
    at: Option<AccessAt>,
    /// The list read there, which a check may change.
    list: Option<&'a [Ability]>,
    /// What that list said of grants of several abilities.
    grant_items: Option<GrantItems>,
    /// What each ability may reach, as read there.
    choices: &'a BTreeMap<String, ChoicesRead>,
    /// What the changes add to the page's foot and Save.
    pending: abilities::AbilitySave,
    /// The changes, in the list's order.
    changes: Vec<abilities::Change>,
    /// The calls Save sends for them; none while it may send none
    /// ([`abilities::plan`]), which `pending` says why.
    calls: Vec<abilities::AbilityCall>,
}

/// The person's ability changes over the list read where the page's
/// Alfonso's abilities are now, while that computer shares every change;
/// none otherwise.
fn abilities_now<'a>(s: &'a App, opened: &'a Opened) -> AbilitiesNow<'a> {
    let place = ability_place(s, opened);
    let at = place.as_ref().map(|place| place.at.clone());
    let list = ability_list(s, opened).map(|(_, list)| list);
    let held = list.and_then(|_| s.data.configurations.of(opened.agent.as_deref()?));
    let choices = held.map_or(&NO_CHOICES, |held| &held.choices);
    let grant_items = held.and_then(|held| held.grant_items);
    let draft = opened.abilities_over(at.as_ref());
    // The changes depend on the list, what it said of grants of several
    // abilities and the choices alone; the computer is named only where
    // the foot says why nothing may be sent.
    let read = abilities::Read {
        list,
        grant_items: grant_items.unwrap_or(GrantItems::Absent),
        failed: None,
        place: match place
            .as_ref()
            .map(|place| (&place.at, place.name.as_deref()))
        {
            Some((AccessAt::Paired(_), name)) => abilities::Place::Paired {
                name,
                switchable: true,
            },
            _ => abilities::Place::Here,
        },
        choices,
        unconfirmed: &ALL_CONFIRMED,
        computer: None,
        name: "",
        fonsos: s,
    };
    let changes = draft.changes(&read);
    AbilitiesNow {
        pending: draft.pending(&read),
        calls: abilities::plan(&changes, read.grant_items).unwrap_or_default(),
        changes,
        at,
        list,
        grant_items,
        choices,
    }
}

/// The list a check of the page in the window `tx` is for may change, read
/// where the abilities are now, while that is where the row pressed was
/// drawn from, `drawn`, with the page's Alfonso. The page's ability
/// changes made over a list read anywhere else are left behind.
fn ability_list_at(s: &mut App, drawn: &AccessAt, tx: &Tx) -> Option<(String, Vec<Ability>)> {
    let (agent, at, list) = opened(s, tx.window_key()).and_then(|opened| {
        let (at, list) = ability_list(s, opened)?;
        Some((opened.agent.clone()?, at, list.to_vec()))
    })?;
    if at != *drawn {
        return None;
    }
    let opened = opened_mut(s, tx.window_key())?;
    if opened.abilities_at != at {
        if opened
            .grant
            .as_ref()
            .is_some_and(grant_batch::Progress::unresolved)
        {
            return None;
        }
        opened.abilities = Abilities::new();
        opened.grant = None;
        opened.abilities_at = at;
    }
    Some((agent, list))
}

/// Ticks or unticks an ability in the page's draft, if the person may: on
/// a row of the list read at `drawn`, while that is still the list a check
/// may change. A tick that turns it on reads what it may reach, which
/// opens its lists. Where it takes a typed text, its field has the keyboard
/// once it shows, unless the person moves on first.
pub(crate) fn toggle_ability(s: &mut App, ability: &str, drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let Some((agent, list)) = ability_list_at(s, drawn, tx) else {
        return;
    };
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if !opened.abilities.toggle(&list, ability) {
        return;
    }
    opened.changed_since = true;
    opened.grant.take_if(|grant| grant.over());
    let ticked_on = list
        .iter()
        .find(|listed| listed.ability == ability)
        .is_some_and(|listed| {
            listed.state == alfonso_core::wire::ability_access::State::None
                && opened.abilities.on(listed) == Some(true)
        });
    if ticked_on {
        source::read_choices(&mut s.data, &agent, ability);
        crate::ui::focus_when_shown(tx, typed::first_field_key(drawn, ability));
    }
    tx.instant();
}

/// Ticks or unticks, in the page's draft, that the Alfonso may make changes
/// through an ability, on a row of the list read at `drawn`. Save sends that
/// with the ability's picks, so choices the page couldn't read before are read
/// again.
pub(crate) fn toggle_changes(s: &mut App, ability: &str, drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let Some((agent, list)) = ability_list_at(s, drawn, tx) else {
        return;
    };
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if !opened.abilities.toggle_changes(&list, ability) {
        return;
    }
    opened.changed_since = true;
    opened.grant.take_if(|grant| grant.over());
    let refused = s
        .data
        .configurations
        .of(&agent)
        .and_then(|held| held.choices.get(ability))
        .is_some_and(|held| matches!(held, ChoicesRead::Refused(_) | ChoicesRead::Outdated));
    if refused {
        source::read_choices(&mut s.data, &agent, ability);
    }
    tx.instant();
}

/// Opens or folds the lists of an ability that is on, from the line that
/// says what it reads, on a row of the list read at `drawn`.
pub(crate) fn open_ability(s: &mut App, ability: &str, drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let Some((_, list)) = ability_list_at(s, drawn, tx) else {
        return;
    };
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.abilities.open(&list, ability)
    {
        tx.instant();
    }
}

/// Check again, under an ability that is off but not confirmed yet, on a row
/// of the list read at `drawn`: reads the list once and changes nothing.
pub(crate) fn check_ability_again(s: &mut App, drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let agent = opened(s, tx.window_key()).and_then(|page| {
        let place = ability_place(s, page).filter(|place| place.at == *drawn)?;
        fresh_abilities(s, page, &place)?;
        page.agent.clone()
    });
    if let Some(agent) = agent {
        source::check_again(&mut s.data, &agent);
        tx.wake_after(std::time::Duration::ZERO);
    }
}

/// Picks or unpicks one option of one of an ability's lists in the draft,
/// on a row of the list read at `drawn`.
pub(crate) fn pick_ability(
    s: &mut App,
    ability: &str,
    (key, option): (&str, &str),
    drawn: &AccessAt,
    tx: &mut Tx,
) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let Some((agent, list)) = ability_list_at(s, drawn, tx) else {
        return;
    };
    let choices = match s
        .data
        .configurations
        .of(&agent)
        .map(|held| held.choices.get(ability))
    {
        Some(Some(ChoicesRead::Read(choices))) => choices.clone(),
        _ => return,
    };
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.abilities.pick(&list, ability, &choices, key, option)
    {
        opened.changed_since = true;
        opened.grant.take_if(|grant| grant.over());
        tx.instant();
    }
}

/// What is typed in the search over the list `list` of `ability`; none
/// before anything is.
fn ability_search<'a>(opened: &'a Opened, ability: &str, list: &str) -> Option<&'a TextEdit> {
    opened.searches.get(&(ability.to_owned(), list.to_owned()))
}

/// The page's searches, reached without counting as a change of the page:
/// their own cell tells the search to draw again. Rune, which draws the
/// window, asks for a field's editor whenever the keyboard enters or leaves
/// it, also as a press on Save takes the keyboard from the search.
fn searches_mut(
    s: &mut App,
    which: impl Which,
) -> Option<&mut BTreeMap<(String, String), TextEdit>> {
    match Shown::quiet(&mut s.windows.get_mut(which).dialog) {
        Some(Dialog::PersonaConfig(page)) => Some(&mut *page.searches),
        _ => None,
    }
}

/// The editor behind that search on the page in `window`, made on first
/// use, for the search field's edit handler.
fn ability_search_mut<'a>(
    s: &'a mut App,
    window: WindowId,
    (ability, list): (&str, &str),
) -> Option<&'a mut TextEdit> {
    Some(
        searches_mut(s, window)?
            .entry((ability.to_owned(), list.to_owned()))
            .or_default(),
    )
}

/// Empties the search over the list `list` of `ability`, which shows the
/// whole list again and leaves what is picked as it was.
pub(crate) fn clear_ability_search(s: &mut App, (ability, list): (&str, &str), tx: &mut Tx) {
    let key = (ability.to_owned(), list.to_owned());
    let typed = opened(s, tx.window_key())
        .and_then(|opened| opened.searches.get(&key))
        .is_some_and(|edit| !edit.text.is_empty());
    if typed && let Some(searches) = searches_mut(s, tx.window_key()) {
        searches.remove(&key);
        tx.instant();
    }
}

/// Everything one press on Save would send, as the page and the reads under
/// it hold it now: the page as last changed, its opening, the read its
/// draft is over and the changes on it, the choices for skills among them,
/// where the plugins are with the list
/// and switches over it, and the abilities listed, versions and all, with
/// the changes to them. A press on Save's button acts only on the batch
/// the button was drawn for; the words in the foot are not part of it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Batch {
    /// The version of the window's dialog: any change the person makes on
    /// the page, even one undone, gives a new one.
    page: u64,
    opening: String,
    read: Option<Configuration>,
    /// The read every part of the press is made over; none while Save
    /// waits for one ([`configuration_stamp`]).
    configure_at: Option<ReadStamp>,
    changes: Vec<alfonso_core::wire::agent_configuration::Change>,
    skills: Vec<SkillChange>,
    plugins_at: Option<AccessAt>,
    switches_at: AccessAt,
    plugins: Option<Vec<Access>>,
    switches: Vec<alfonso_core::panes::persona_config::plugins::Switch>,
    abilities_at: Option<AccessAt>,
    ability_changes_at: AccessAt,
    abilities: Option<Vec<abilities_wire::Ability>>,
    /// What that list said of grants of several abilities, which decides
    /// how the changes are sent and how many may be.
    grant_items: Option<GrantItems>,
    ability_changes: Vec<abilities::Change>,
    /// What each ability may reach, as read on the paired computer whose
    /// abilities the changes go to; none for this computer's, whose Save
    /// has always gone by the changes alone.
    choices: Option<BTreeMap<String, ChoicesRead>>,
    can_save: bool,
}

/// The batch a press on Save would send from the page `opened`, which is
/// at version `page` of its window's dialog.
pub(super) fn batch(s: &App, opened: &Opened, page: u64) -> Batch {
    let at = plugin_place(s, opened).map(|place| place.at);
    let list = plugin_list(s, opened).map(|(_, list)| list);
    let switches = opened.switches_over(at.as_ref());
    let now = abilities_now(s, opened);
    let configure_at = configuration_stamp(s, opened);
    let can_save = opened.draft.as_ref().is_some_and(|draft| {
        abilities::foot(
            opened.mode,
            draft,
            &opened.save,
            switches.pending(list),
            &now.pending,
        )
        .can_save
            && (opened.agent.is_none()
                || configure_at.is_some() && (!draft.dirty() || takes_changes(s, opened)))
    });
    // The switches name the digest of each local server as the overview
    // drawn with them gives it, so a press drawn before the overview
    // changed does nothing.
    let servers = plugin_servers(s, at.as_ref());
    Batch {
        page,
        opening: opened.opening.clone(),
        read: opened.draft.as_ref().map(|draft| draft.read().clone()),
        configure_at,
        changes: opened
            .draft
            .as_ref()
            .map(Draft::changes)
            .unwrap_or_default(),
        skills: opened
            .draft
            .as_ref()
            .map(Draft::skill_changes)
            .unwrap_or_default(),
        plugins_at: at,
        switches_at: opened.switches_at.clone(),
        plugins: list.map(<[Access]>::to_vec),
        switches: switches.changes(list, servers),
        choices: matches!(now.at, Some(AccessAt::Paired(_))).then(|| now.choices.clone()),
        abilities_at: now.at,
        ability_changes_at: opened.abilities_at.clone(),
        abilities: now.list.map(<[abilities_wire::Ability]>::to_vec),
        grant_items: now.grant_items,
        ability_changes: now.changes,
        can_save,
    }
}

fn on_original_holder(s: &App, opened: &Opened) -> bool {
    opened
        .agent
        .as_ref()
        .is_none_or(|agent| s.data.write_place(agent).fingerprint() == opened.holder.as_deref())
}

/// The read of what the page's Alfonso is made of that a press on Save may
/// be made over now, whatever the press sends: the one the page shows, made
/// since the page opened, since anything said it changed and over the
/// connection there is now, with no Save still to be answered. None while a
/// read is due or on its way, and after one failed. Changes made over a read
/// have to be over that very one, on the computer the page was opened for;
/// plugin switches and ability changes alone go by their own lists instead.
fn configuration_stamp(s: &App, opened: &Opened) -> Option<ReadStamp> {
    let agent = opened.agent.as_ref()?;
    let draft = opened.draft.as_ref()?;
    let stamp = source::current(s, agent)?;
    let read = s.data.configurations.of(agent)?.read.as_ref();
    (!draft.dirty() || on_original_holder(s, opened) && read == Some(draft.read())).then_some(stamp)
}

/// Whether the computer that holds the page's Alfonso takes changes to what
/// it is made of from here, beside its plugins and abilities, which it
/// shares for themselves.
fn takes_changes(s: &App, opened: &Opened) -> bool {
    opened
        .agent
        .as_deref()
        .is_none_or(|agent| source::changes_configuration(&s.data, agent))
}

/// Why Save takes no press while the page holds a change its Alfonso's
/// computer doesn't take from here.
fn not_shared(s: &App, opened: &Opened) -> Option<String> {
    let changed = opened.draft.as_ref().is_some_and(Draft::dirty);
    source::not_shared(&s.data, opened.agent.as_deref()?).filter(|_| changed && !opened.sending())
}

/// Why the last read of what the page's Alfonso is made of failed, while no
/// later one has answered.
fn read_failed<'a>(s: &'a App, opened: &Opened) -> Option<&'a str> {
    let held = s.data.configurations.of(opened.agent.as_deref()?)?;
    held.failed.as_deref()
}

/// Whether that read is being made again: Check again takes no press then.
fn checking_read(s: &App, opened: &Opened) -> bool {
    opened
        .agent
        .as_deref()
        .is_some_and(|agent| source::reading(&s.data, agent))
}

/// Check again, after what the Alfonso is made of couldn't be read: reads
/// it once more and sends nothing. While a read is on its way, that read is
/// the check.
pub(crate) fn check_read_again(s: &mut App, tx: &mut Tx) {
    let agent = opened(s, tx.window_key())
        .filter(|page| read_failed(s, page).is_some() && !checking_read(s, page))
        .and_then(|page| page.agent.clone());
    if let Some(agent) = agent {
        source::read_again(&mut s.data, &agent);
        tx.wake_after(std::time::Duration::ZERO);
        tx.instant();
    }
}

/// Save's button for the page `opened`, at version `page` of its window's
/// dialog: the batch it shows, bound as the input gate's other reviewed
/// presses are, so a press held while the batch changed, even if it
/// changed back, does nothing.
pub(super) fn save_drawn(s: &App, opened: &Opened, page: u64) -> Rc<Painted<Batch>> {
    let mut button = opened.save_button.borrow_mut();
    let SaveButton { last, revision } = &mut *button;
    Painted::bind(last, revision, batch(s, opened, page), SAVE)
}

/// A press on Save's button, which was drawn for `drawn`: Save, while the
/// page still holds exactly that batch and the button was painted.
pub(super) fn press_save(s: &mut App, drawn: &Painted<Batch>, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let page = crate::shown::Shown::version(&s.windows.get(which).dialog);
    let now = opened(s, which).map(|opened| batch(s, opened, page));
    if !drawn.painted() || !drawn.action.can_save || now.as_ref() != Some(&drawn.action) {
        alfonso_core::log_line!(
            "persona config: a press on Save drawn for another batch did nothing"
        );
        return;
    }
    save(s, tx);
}

/// A press a test keeps to make later.
#[cfg(test)]
pub(crate) type KeptPress = Box<dyn Fn(&mut App, &mut Tx)>;

/// Save's press exactly as the page in window `which` draws it now, for a
/// test to make later, after what the page shows has changed under it. A
/// pointer held on Save while the page is drawn again never reaches the
/// redrawn button, so only such a kept press can show what an earlier
/// drawing's press does.
#[cfg(test)]
pub(crate) fn save_as_drawn(s: &App, which: impl Which) -> Option<KeptPress> {
    let which = s.windows.id_of(which);
    let opened = opened(s, which)?;
    let page = crate::shown::Shown::version(&s.windows.get(which).dialog);
    let drawn = save_drawn(s, opened, page);
    Some(Box::new(move |s: &mut App, tx: &mut Tx| {
        press_save(s, &drawn, tx);
    }))
}

/// Changes the page's draft in the window `tx` is for as one of its own
/// controls does, for a test outside this module to choose a skill's mode.
/// Once the Skills tab has controls of its own, tests press those instead.
#[cfg(test)]
pub(crate) fn edit_for_test(s: &mut App, tx: &mut Tx, change: impl FnOnce(&mut Draft) -> bool) {
    edit(s, tx, change);
}

/// What the page in the window `which` holds of the person's changes, for a
/// test outside this module to read.
#[cfg(test)]
pub(crate) fn draft_for_test(s: &App, which: impl Which) -> Option<&Draft> {
    opened(s, which)?.draft.as_ref()
}

/// Save, from its button or from the keyboard: one press sends the batch,
/// with the choices for skills in it, and each plugin switch and ability
/// change once, if the input gate lets the press through for exactly those
/// calls. When any of it can't go any more, none does, and the page stays as
/// it was. In the hire form, Done takes the choices back to the form.
pub(crate) fn save(s: &mut App, tx: &mut Tx) {
    let press = s.press_kind(SAVE, tx);
    let here = s.windows.id_of(tx.window_key());
    follow_routes(s, here);
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let Some(draft) = &opened.draft else { return };
    let at = plugin_place(s, opened).map(|place| place.at);
    let list = plugin_list(s, opened).map(|(_, list)| list);
    let switches = opened.switches_over(at.as_ref());
    let now = abilities_now(s, opened);
    let foot = abilities::foot(
        opened.mode,
        draft,
        &opened.save,
        switches.pending(list),
        &now.pending,
    );
    if !foot.can_save
        || opened
            .grant
            .as_ref()
            .is_some_and(grant_batch::Progress::unresolved)
    {
        return;
    }
    if opened.mode == Mode::Hire {
        super::close(s, tx);
        return;
    }
    let Some(agent) = opened.agent.clone() else {
        return;
    };
    let Some(stamp) = configuration_stamp(s, opened) else {
        return;
    };
    let configure = if draft.dirty() {
        let batch = draft.batch().filter(|_| takes_changes(s, opened));
        let Some((batch, (_, request))) = batch.and_then(|batch| {
            let request = opened.save.request_batch(&agent, &batch, outbox::new_id)?;
            Some((batch, request))
        }) else {
            return;
        };
        Some((batch, request))
    } else {
        None
    };
    // A local server's plugin whose digest the person never saw is held
    // back, unsent: Service Connections would refuse its grant.
    let (switches, held): (Vec<Switch>, Vec<Switch>) = switches
        .changes(list, plugin_servers(s, at.as_ref()))
        .into_iter()
        .partition(Switch::sendable);
    let ability_calls = now.calls;
    let grant_items = now.grant_items.unwrap_or(GrantItems::Absent);
    let Some(operation) = abilities::save_operation(
        &agent,
        configure.as_ref().map(|(_, request)| request),
        &switches,
        &ability_calls,
        grant_items,
    ) else {
        // Nothing to send, but the held switches' rows say why they stay.
        if !held.is_empty()
            && let Some(opened) = opened_mut(s, tx.window_key())
        {
            hold_back(opened, &held);
            tx.instant();
        }
        return;
    };
    // Switches and ability changes for a paired computer go over the link
    // and offers their lists were read under, and the press names both.
    // For an Alfonso on another computer, the press names that computer
    // too, which the batch goes to over the pairing.
    let over = match (&opened.switches_at, &opened.abilities_at) {
        (AccessAt::Paired(over), _) if !switches.is_empty() => Some(over),
        (_, AccessAt::Paired(over)) if !ability_calls.is_empty() => Some(over),
        _ => None,
    };
    let operation = match over {
        Some(over) => paired_over(operation, over),
        None => operation,
    };
    let operation = s.data.write_place(&agent).operation(None, operation);
    let abilities = AbilityChanges {
        at: opened.abilities_at.clone(),
        list: now.list.map(<[abilities_wire::Ability]>::to_vec),
        grant_items: now.grant_items,
        choices: now.choices.clone(),
        calls: ability_calls.clone(),
    };
    let grant = abilities.list.as_deref().and_then(|list| {
        ability_calls.iter().find_map(|call| match call {
            abilities::AbilityCall::Grants(changes) => opened.abilities.batch_before(changes, list),
            abilities::AbilityCall::One(_) => None,
        })
    });
    let (opening, switches_at) = (opened.opening.clone(), opened.switches_at.clone());
    if !s.allows_press(tx.window_key(), SAVE, &operation, press) {
        return;
    }
    let sent = source::save(
        s,
        tx.window_key(),
        &agent,
        (
            stamp,
            configure.as_ref().map(|(_, request)| request.clone()),
        ),
        PluginSwitches {
            at: switches_at,
            switches: switches.clone(),
        },
        abilities,
        opening,
    );
    // What was sent is marked only now: a press that was refused leaves an
    // earlier attempt's request in place, to be sent again under its key.
    // No answer is taken before the window's next poll.
    let Some(opened) = opened_mut(s, tx.window_key()).filter(|_| sent) else {
        return;
    };
    if let Some((batch, request)) = configure {
        opened.save.start_batch(batch, request);
    }
    opened.switches.start(&switches);
    let ability_changes: Vec<abilities::Change> = ability_calls
        .iter()
        .flat_map(abilities::AbilityCall::changes)
        .cloned()
        .collect();
    opened.abilities.start(&ability_changes);
    opened.grant = grant.map(grant_batch::Progress::Sending);
    opened.stays_open = false;
    opened.changed_since = false;
    hold_back(opened, &held);
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
}

/// Holds back `held`, the switches turning on a local server's plugin whose
/// digest the person never saw: each plugin stays as Service Connections
/// listed it, its row says the program can't be checked, and the page
/// stays open.
fn hold_back(opened: &mut Opened, held: &[Switch]) {
    for switch in held {
        alfonso_core::log_line!(
            "persona config: a plugin's grant was not sent: no digest of its local server was shown"
        );
        opened.switches.hold_back(switch, Refusal::ServerUnchecked);
        opened.stays_open = true;
    }
}

/// The operation a press on Save authorizes, named for the link and the
/// offers of the paired computer its plugin switches and ability changes
/// go to, as well as for the computer and binding
/// [`crate::source::reach::WritePlace`] names.
fn paired_over(mut operation: Operation, over: &PairedAccess) -> Operation {
    operation.target = format!("{:?}", (&operation.target, over.link, over.offers));
    operation
}

/// Whether `dialog` is the page that opened as `opening`.
pub(super) fn sent(dialog: &Dialog, opening: &str) -> bool {
    matches!(dialog, Dialog::PersonaConfig(opened) if opened.opening == opening)
}

/// The page that opened as `opening` in the window `which`, on top or
/// under a dialog it opened.
fn opening_mut<'a>(s: &'a mut App, which: WindowId, opening: &str) -> Option<&'a mut Opened> {
    let window = s.windows.get_mut(which);
    let covered = window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog);
    window
        .dialog
        .as_mut()
        .into_iter()
        .chain(covered)
        .find_map(|dialog| match dialog {
            Dialog::PersonaConfig(opened) if opened.opening == opening => Some(&mut **opened),
            _ => None,
        })
}

/// One answer of a Save's calls. An accepted batch makes the configuration
/// due to be read again; once every plugin switch has answered, the list
/// of plugins is read again, and once every ability change has, the list of
/// abilities; an ability whose grant landed, or whose choices changed, has
/// its choices read again. A grant of several abilities has one outcome.
/// When the last call answers and every call did what it was sent for, the
/// page closes: the batch now waits as the Alfonso's next plan, which the
/// plan-change view shows. An ability turned off that isn't confirmed yet
/// keeps the page open, because only its row says so. A refusal stays on
/// the page, Prefrontal's in its foot with the person's changes as they
/// were, a plugin's or an ability's on its row. The page also stays open
/// where the person changed something since the press, and where its Alfonso
/// moved or its connection was replaced since: that is looked at again here,
/// since an answer may have waited while it happened. Prefrontal's answer
/// over a connection the page has left then changes nothing on it.
pub(super) fn answered(s: &mut App, here: WindowId, reply: Reply, tx: &mut Tx) -> bool {
    if matches!(reply.answer, Answer::GrantChecked(..)) {
        grant_batch::route_changed(s, here);
    }
    follow_routes(s, here);
    let started = source::last_read(&s.data);
    let Some(opened) = opening_mut(s, here, &reply.opening) else {
        return false;
    };
    let mut choices_again = Vec::new();
    let mut abilities_again = false;
    let mut check_grant = false;
    let mut overview_again = false;
    let (stays, plugins_again) = match reply.answer {
        Answer::Configure(request, result) => {
            let Some(draft) = &mut opened.draft else {
                return false;
            };
            let Some(result) = opened.save.finish_batch(draft, &request, result) else {
                return false;
            };
            (result.is_err(), false)
        }
        Answer::Plugin(at, switch, result) => {
            // An answer to a switch made over a list the person has since
            // left behind changes nothing they see.
            if opened.switches_at != at {
                return false;
            }
            // The local server's program isn't the one the grant named:
            // the overview is read again, so the person's next press names
            // the digest Service Connections holds now. Nothing is sent
            // again by itself.
            overview_again = at == AccessAt::Here && result == Err(Refusal::ServerChanged);
            let Some(switched) = opened.switches.finish_after(&switch, result, started) else {
                return false;
            };
            (!switched, !opened.switches.sending())
        }
        Answer::Ability(at, change, result) => {
            // An answer to a change made over a list the person has since
            // left behind changes nothing they see.
            if opened.abilities_at != at {
                return false;
            }
            let (finished, confirmed) = match result {
                Ok(Switched::Unconfirmed(_)) => {
                    (opened.abilities.finish_unconfirmed(&change), false)
                }
                Ok(Switched::Granted { changes }) => {
                    let abilities = &mut opened.abilities;
                    let finished = if change.on() {
                        abilities.granted_after(&change, Some(changes), started)
                    } else {
                        // A revoke answered with a grant didn't do what it
                        // was sent for.
                        abilities.finish_after(&change, Ok(State::Granted), started)
                    };
                    (finished, true)
                }
                Ok(Switched::To(state)) => {
                    let result = Ok(state);
                    (
                        opened.abilities.finish_after(&change, result, started),
                        true,
                    )
                }
                Err(refusal) => {
                    let result = Err(refusal);
                    (
                        opened.abilities.finish_after(&change, result, started),
                        true,
                    )
                }
            };
            let Some(finished) = finished else {
                return false;
            };
            if finished.read_choices {
                choices_again.push(change.ability);
            }
            abilities_again =
                !opened.abilities.sending() || (finished.read_choices && !finished.done);
            (!finished.done || !confirmed, false)
        }
        Answer::Grant(at, changes, result) => {
            if opened.abilities_at != at {
                return false;
            }
            let effects = grant_batch::answered(opened, changes, result, started);
            abilities_again = effects.refresh;
            check_grant = effects.check;
            choices_again = effects.choices;
            (effects.failed, false)
        }
        Answer::GrantChecked(at, outcome) => {
            if opened.abilities_at != at {
                return false;
            }
            let Some(effects) = grant_batch::checked(opened, outcome, started) else {
                return false;
            };
            choices_again = effects.choices;
            (effects.failed, false)
        }
    };
    opened.stays_open |= stays;
    let close = !opened.sending() && !opened.stays_open && !opened.changed_since;
    if let Some(agent) = opened.agent.clone() {
        if plugins_again {
            source::read_plugins_again(&mut s.data, &agent);
        }
        if abilities_again {
            source::read_abilities_again(&mut s.data, &agent);
        }
        for ability in &choices_again {
            source::read_choices(&mut s.data, &agent, ability);
        }
    }
    if overview_again {
        crate::source::connections::read_overview_again(s);
    }
    if check_grant {
        grant_batch::check(s, here, &reply.opening);
    }
    let on_top = opened_mut(s, here).is_some_and(|open| open.opening == reply.opening);
    if close && on_top {
        super::close(s, tx);
    }
    true
}

/// Takes the newest read into the page's draft, and forgets what the
/// person staged for an ability that can no longer run on this computer,
/// is no longer listed, or was replaced by another version. Drops the rows
/// a Turn on kept waiting for a copy that the reads now settle. Has the
/// abilities read again while one turned off isn't confirmed yet.
///
/// Every look goes through a shared borrow first: a mutable borrow of the
/// window's dialog cell counts as a write, and would rebuild whatever dialog
/// is open on every poll, this page or not.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    read_again(s, here, tx);
    let forgot = follow_routes(s, here)
        | settle_confirmed(s, here)
        | forget_stale(s, here)
        | flows::settle_marks(s, here)
        | grant_batch::route_changed(s, here);
    leave_check(s, here, tx);
    let Some(page) = opened(s, here) else {
        return forgot;
    };
    if !on_original_holder(s, page) {
        return forgot;
    }
    let newer = page.agent.as_ref().and_then(|agent| {
        let read = s.data.configurations.of(agent)?.read.as_ref()?;
        page.draft
            .as_ref()
            .is_none_or(|draft| draft.read() != read)
            .then(|| read.clone())
    });
    if let Some(read) = newer
        && let Some(opened) = opened_mut(s, here)
    {
        return opened.take_read(&read) | forgot;
    }
    forgot
}

/// While the window `here` shows the Abilities tab with a row that is off
/// but not confirmed yet, has the list read again by itself some time after
/// its last read ended, and wakes the window for it. A page under another
/// dialog, or on another tab, reads nothing meanwhile.
fn read_again(s: &mut App, here: WindowId, tx: &mut Tx) {
    source::note_ended(&mut s.data, tx.clock());
    let agent = opened(s, here)
        .filter(|page| page.tab == Tab::Abilities)
        .and_then(|page| page.agent.clone());
    let due = agent.and_then(|agent| source::read_waiting_again(&mut s.data, &agent, tx.clock()));
    if let Some(due) = due {
        tx.wake_at_key(READ_AGAIN, due);
    }
}

/// Every configuration page the window `here` holds, shown or kept under
/// another dialog.
fn pages(s: &App, here: WindowId) -> impl Iterator<Item = &Opened> {
    let window = s.windows.get(here);
    window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::PersonaConfig(page) => Some(&**page),
            _ => None,
        })
}

/// Has each configuration page the window `here` holds note the connection
/// its Alfonso is read and changed over now ([`Opened::follow`]). Says
/// whether that is another one for any.
fn follow_routes(s: &mut App, here: WindowId) -> bool {
    let moved: Vec<(String, rules::Route)> = pages(s, here)
        .filter_map(|page| {
            let now = source::connection(&s.data, page.agent.as_deref()?);
            (page.save.route() != now).then(|| (page.opening.clone(), now))
        })
        .collect();
    for (opening, now) in &moved {
        if let Some(page) = opening_mut(s, here, opening) {
            page.follow(*now);
        }
    }
    !moved.is_empty()
}

/// On each configuration page the window `here` holds, lets go of what
/// Save's answers confirmed of its plugins and abilities once a list, or an
/// ability's choices, read after the answer shows how they stand now. Only
/// what was read where the page's own changes were made says so. Says
/// whether any page changed.
fn settle_confirmed(s: &mut App, here: WindowId) -> bool {
    let settled: Vec<(String, Switches, Abilities)> = pages(s, here)
        .filter(|page| page.switches != NO_SWITCHES || page.abilities != NO_ABILITIES)
        .filter_map(|page| {
            let held = s.data.configurations.of(page.agent.as_deref()?)?;
            let (mut switches, mut abilities) = (page.switches.clone(), page.abilities.clone());
            let mut settled = held.plugins_at.as_ref() == Some(&page.switches_at)
                && switches.listed(held.plugins_read);
            if held.abilities_at.as_ref() == Some(&page.abilities_at) {
                settled |= abilities.listed(held.abilities_read);
                for (ability, read) in &held.choices_read {
                    settled |= abilities.chosen(ability, *read);
                }
            }
            settled.then(|| (page.opening.clone(), switches, abilities))
        })
        .collect();
    let any = !settled.is_empty();
    for (opening, switches, abilities) in settled {
        if let Some(page) = opening_mut(s, here, &opening) {
            page.switches = switches;
            page.abilities = abilities;
        }
    }
    any
}

/// Once a read lands, the line that said the last one failed goes, and its
/// Check again with it. The keyboard, where it stood on that, goes to the
/// first control of the shown tab's rows, or to the tab itself where its
/// rows have none; anywhere else, it stays where it is.
fn leave_check(s: &App, here: WindowId, tx: &mut Tx) {
    let Some(page) = opened(s, here) else {
        return;
    };
    if page.left_check.get() {
        if tx.focused() != Some(CHECK_READ) {
            page.left_check.set(false);
        }
        if tx.focused().is_none() {
            crate::ui::focus(tx, tab_key(page.tab));
        }
    } else if tx.focused() == Some(CHECK_READ) && read_failed(s, page).is_none() {
        page.left_check.set(true);
        crate::ui::focus(tx, list_key(page.tab));
        tx.wake_after(std::time::Duration::ZERO);
    }
}

/// On each configuration page the window `here` holds, shown or kept under
/// another dialog, forgets a turn-on or picks staged for an ability that
/// Browser and Computer Use's last list says can't run on this computer,
/// so they don't come back if it can run again, and everything staged for
/// one that list no longer has, or has at another version. Says whether
/// any page changed.
fn forget_stale(s: &mut App, here: WindowId) -> bool {
    let stale: Vec<(String, Vec<abilities_wire::Ability>)> = pages(s, here)
        .filter_map(|page| {
            // Only the list the page's changes were made over says what in
            // them is stale.
            let place = ability_place(s, page).filter(|place| place.at == page.abilities_at)?;
            let list = fresh_abilities(s, page, &place)?.abilities.as_deref()?;
            page.abilities
                .holds_stale(list)
                .then(|| (page.opening.clone(), list.to_vec()))
        })
        .collect();
    let mut forgot = false;
    for (opening, list) in stale {
        if let Some(page) = opening_mut(s, here, &opening) {
            forgot |= page.abilities.forget_stale(&list);
        }
    }
    forgot
}

/// Cmd+Return (Ctrl+Enter elsewhere) is Save from anywhere in the page,
/// before whatever holds the keyboard inside it.
pub(super) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let chord = ev.key == Key::Enter && ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    if !chord || opened(s, tx.window_key()).is_none() {
        return false;
    }
    if !tx.key_repeat() {
        let drawn = opened(s, tx.window_key())
            .and_then(|opened| opened.save_button.borrow().last.upgrade());
        if let Some(drawn) = drawn {
            press_save(s, &drawn, tx);
        }
    }
    true
}

/// Tab and Shift+Tab move through the shown tab's controls, and Space
/// presses the one that holds the keyboard, as Rune does for every
/// control; the tab strip takes its own arrows, Home and End
/// ([`strip_key`]). The page has no keys of its own beyond those and
/// Save's.
pub(super) fn key(_: &mut App, _: &KeyEvent, _: &mut Tx) -> bool {
    false
}

/// The page in a window whose room for a dialog is `window`.
pub(super) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> super::Frame {
    draw::frame(s, opened, window)
}

#[cfg(test)]
mod currency_tests {
    use super::*;
    use crate::dialog::details::tests::{press, sent, show, window};
    use crate::screen_tests::settle;
    use crate::source::reach::fake::Recorder;
    use alfonso_core::wire::Op;
    use alfonso_core::wire::agent_configuration::{Hint, HintKind};
    use rune::Runtime;
    use std::sync::Arc;

    const WORKSHOP: &str = "workshop-fingerprint";
    const BOX: &str = "0123456789abcdef0123456789abcdef";

    fn move_to_workshop(s: &mut App, agent: &str, workshop: &Arc<Recorder>) {
        s.data.links.stand_in(
            &[(WORKSHOP, BOX)],
            [(WORKSHOP.to_owned(), Some(workshop.link()))],
        );
        s.data.places.by_agent.insert(
            agent.to_owned(),
            crate::source::reach::tests::elsewhere(agent, BOX, "Workshop"),
        );
        s.data.decide_for_test(agent);
    }

    fn drafted(
        on_workshop: Option<Arc<Recorder>>,
    ) -> (Runtime<App>, String, crate::dialog::details::tests::Calls) {
        let (mut rt, agent, calls) = window();
        let seen = calls.clone();
        rt.update(|s, _| {
            if let Some(workshop) = on_workshop {
                move_to_workshop(s, &agent, &workshop);
            }
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                if op == Op::CoreAgentConfigure {
                    seen.borrow_mut().push((op, params));
                    return Ok(br#"{"result":{"revision":1}}"#.to_vec());
                }
                if op == Op::PluginAccessRevoke {
                    seen.borrow_mut().push((op, params));
                    return Ok(b"{}".to_vec());
                }
                crate::dialog::details::tests::default_reply(&seen, op, params)
            }));
        });
        show(&mut rt, &agent);
        for _ in 0..60 {
            if source::current(&rt.state, &agent).is_some() {
                break;
            }
            settle(&mut rt, 1);
        }
        assert!(source::current(&rt.state, &agent).is_some());
        rt.update(|s, tx| {
            open(s, &agent, "back", tx);
            toggle(s, &Item::capability("shell.exec/v1"), tx);
        });
        settle(&mut rt, 3);
        assert_eq!(changes(&rt).len(), 1);
        (rt, agent, calls)
    }

    fn changes(rt: &Runtime<App>) -> Vec<alfonso_core::wire::agent_configuration::Change> {
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .draft
            .as_ref()
            .unwrap()
            .changes()
    }

    fn keyboard_save(s: &mut App, tx: &mut Tx) {
        let ev = KeyEvent {
            key: Key::Enter,
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        };
        assert!(before_key(s, &ev, tx));
    }

    #[test]
    fn equal_revision_resync_retires_made_of_pointer_and_keyboard_presses() {
        let (mut rt, agent, calls) = drafted(None);
        let draft = changes(&rt);
        let before = source::current(&rt.state, &agent).unwrap();
        let held = save_as_drawn(&rt.state, crate::state::FIRST).unwrap();
        rt.update(|s, tx| {
            source::hinted(
                &mut s.data,
                &Hint {
                    agent: agent.clone(),
                    kind: HintKind::Resync,
                    revision: Some(before.revision),
                },
            );
            held(s, tx);
            keyboard_save(s, tx);
        });
        for _ in 0..60 {
            if source::current(&rt.state, &agent).is_some_and(|stamp| stamp != before) {
                break;
            }
            settle(&mut rt, 1);
        }
        let after = source::current(&rt.state, &agent).unwrap();
        assert_eq!(before.revision, after.revision);
        assert_ne!(before, after);
        rt.update(|s, tx| held(s, tx));
        assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
        assert_eq!(changes(&rt), draft);
        press(&mut rt, SAVE);
        assert_eq!(
            sent(&calls, Op::CoreAgentConfigure).len(),
            1,
            "a fresh press can still save the draft"
        );
    }

    #[test]
    fn made_of_keeps_its_draft_on_the_original_holder() {
        let (mut rt, agent, calls) = drafted(None);
        let draft = changes(&rt);
        let held = save_as_drawn(&rt.state, crate::state::FIRST).unwrap();
        let workshop = Recorder::new();
        rt.update(|s, tx| {
            move_to_workshop(s, &agent, &workshop);
            held(s, tx);
            keyboard_save(s, tx);
        });
        settle(&mut rt, 3);
        assert!(rt.state.data.elsewhere(&agent));
        assert_eq!(changes(&rt), draft);
        assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
        assert!(
            workshop
                .asked()
                .iter()
                .all(|call| call.method != "agent.configure")
        );
        rt.update(|s, _| {
            s.data.places.by_agent.remove(&agent);
            s.data.decide_for_test(&agent);
        });
        settle(&mut rt, 3);
        assert!(!rt.state.data.elsewhere(&agent));
        rt.update(|s, tx| held(s, tx));
        assert!(
            sent(&calls, Op::CoreAgentConfigure).is_empty(),
            "the old press cannot be spent after returning to the same holder"
        );
        assert_eq!(changes(&rt), draft);
    }

    #[test]
    fn a_new_permission_edit_cannot_split_a_batch_from_a_stale_configuration_draft() {
        let workshop = Recorder::new();
        let (mut rt, agent, calls) = drafted(Some(Arc::clone(&workshop)));
        assert!(rt.state.data.elsewhere(&agent));
        let draft = changes(&rt);
        let old_press = save_as_drawn(&rt.state, crate::state::FIRST).unwrap();
        rt.update(|s, tx| {
            s.data.places.by_agent.remove(&agent);
            s.data.decide_for_test(&agent);
            pick_tab(s, Tab::Plugins, tx);
        });
        for _ in 0..60 {
            let page = opened(&rt.state, crate::state::FIRST).unwrap();
            if plugin_list(&rt.state, page).is_some() {
                break;
            }
            settle(&mut rt, 1);
        }
        rt.update(|s, tx| toggle_plugin(s, "@cortexkit/plugin-notion", &AccessAt::Here, tx));
        settle(&mut rt, 3);
        let page = opened(&rt.state, crate::state::FIRST).unwrap();
        assert_eq!(
            plugin_pending(&rt.state, page).changes,
            1,
            "a fresh edit over the local inventory"
        );
        assert_eq!(changes(&rt), draft, "the old draft stays on the workshop");
        rt.update(|s, tx| {
            old_press(s, tx);
            keyboard_save(s, tx);
        });
        press(&mut rt, SAVE);
        assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
        assert!(
            sent(&calls, Op::PluginAccessRevoke).is_empty(),
            "the pending batch must not be sent in pieces"
        );
        assert_eq!(changes(&rt), draft);
        let page = opened(&rt.state, crate::state::FIRST).unwrap();
        assert_eq!(plugin_pending(&rt.state, page).changes, 1);
        assert!(
            workshop
                .asked()
                .iter()
                .all(|call| call.method != "agent.configure")
        );
    }
}
