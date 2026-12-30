//! The dialog for one of Service Connections' connections, opened from its
//! row in Sign-ins & keys: what Alfonsos may do with it, its rules, and what
//! was done in the person's name; a second view adds a rule, and a third
//! shows one call of the history. Its words and rules are core's
//! (`alfonso_core::panes::connection_rules`), its calls `source`'s.
//!
//! The dialog acts on one connection, so one window at most holds it
//! ([`super::one_holder`]). Each write goes out at one press the input gate
//! lets through, exactly as the press names it, and never again by itself.
//! What an "Allow" says and does about the person's other computers is in
//! [`for_all`].

use std::cell::RefCell;

use alfonso_core::panes::connection_rules::all_computers::AllComputers;
use alfonso_core::panes::connection_rules::{
    self as rules, AddForm, RowWrite, State, Stop, View, Who,
};
use alfonso_core::wire::connection_rules::{Effect, Refusal, RuleEffect};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

use super::one_holder::{By, Held, Landed};
use super::permission_review::next_opening;
use super::{Dialog, SURFACE};
use crate::icons;
use crate::source::connection_rules as source;
use crate::state::{App, Which, WindowId};
use crate::ui::picker;

mod draw;
mod for_all;
pub(super) use draw::draw;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// The dialog's scrolling body, which arrow keys keep a row in sight in.
const BODY: &str = "dialog-content";
pub(crate) const ADD_RULE: &str = "connection-add-rule";
pub(crate) const SHOW_OLDER: &str = "connection-show-older";
pub(crate) const ADD: &str = "connection-add";
pub(crate) const SET_UP: &str = "connection-add-set-up-approvals";
pub(crate) const EFFECT: &str = "connection-add-effect";
pub(crate) const WHO: &str = "connection-add-who";
pub(crate) const WHAT: &str = "connection-add-what";
pub(crate) const TO: &str = "connection-add-to";
pub(crate) const DOMAIN: &str = "connection-add-domain";

pub(crate) fn action_key(action: &str) -> String {
    format!("connection-action-{action}")
}

/// The menu button of an action's setting.
pub(crate) fn setting_key(action: &str) -> String {
    format!("connection-setting-{action}")
}

pub(crate) fn rule_key(rule: &str) -> String {
    format!("connection-rule-{rule}")
}

/// A rule's Revoke or Remove.
pub(crate) fn rule_button_key(rule: &str) -> String {
    format!("connection-rule-{rule}-button")
}

pub(crate) fn entry_key(id: i64) -> String {
    format!("connection-entry-{id}")
}

pub struct Opened {
    pub(crate) state: State,
    /// The connection as Sign-ins & keys names it: "Gmail · work".
    pub(crate) name: String,
    /// What is typed in Add a rule's To field.
    pub(crate) to: TextEdit,
    /// Where the keyboard goes back to once the dialog closes: the button
    /// that opened it.
    pub(super) return_focus: Option<String>,
    /// This opening's number, which no other opening of a dialog has had since
    /// the app started.
    serial: u64,
    /// What the form knows of the person's other computers.
    pub(crate) all: AllComputers,
    /// What the Add button drawn last would sign, while the block above it
    /// says so. A press is for that and for nothing else.
    drawn: RefCell<Option<for_all::Drawn>>,
    setup_drawn: crate::source::approval_key::local_setup::Drawn,
}

impl Opened {
    /// Whether the form that adds a rule holds something of the person's.
    pub(super) fn holds_changes(&self) -> bool {
        let listed = self.state.listed.as_ref();
        (self.state.form()).is_some_and(|form| form.changed(listed, &self.to.text))
    }
}

impl Opened {
    pub(crate) fn new(connection: &str, name: String, return_focus: Option<String>) -> Self {
        Self {
            state: State::new(connection),
            name,
            to: TextEdit::default(),
            return_focus,
            serial: next_opening(),
            all: AllComputers::default(),
            drawn: RefCell::default(),
            setup_drawn: Default::default(),
        }
    }

    /// The connection this dialog acts on, which one window at most shows.
    pub(super) fn held(&self) -> Held {
        Held::Connection(self.state.connection.clone())
    }

    pub(crate) fn shows_add(&self, serial: u64) -> bool {
        self.serial == serial && self.state.form().is_some()
    }
}

pub(super) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::ConnectionRules(opened) => Some(opened),
        _ => None,
    }
}

pub(super) fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::ConnectionRules(opened) => Some(opened),
        _ => None,
    }
}

/// Opens the dialog for `connection`, named `name`, from the press `tx`
/// handles on the control keyed `from`. Another window showing it is
/// brought to the person instead ([`App::hand_over`]). Nothing is read
/// until the window's next poll.
pub(crate) fn open(s: &mut App, connection: &str, name: String, from: String, tx: &mut Tx) {
    let held = Held::Connection(connection.to_owned());
    let landed = s.open_held(&held, By::Press(tx), |_| {
        Some(Dialog::ConnectionRules(Box::new(Opened::new(
            connection,
            name,
            Some(from),
        ))))
    });
    if matches!(landed, Some(Landed::Here(_) | Landed::Moved(_))) {
        crate::ui::focus_when_shown(tx, SURFACE);
        s.wake_for_poll();
    }
    tx.instant();
}

/// Hands each answer to the dialog in this window that waits for it, and
/// starts the reads it wants. An answer whose dialog another window holds
/// waits for that window's poll; one whose dialog has closed is dropped.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    // First, so that nothing that came back is taken for a form that is
    // another one by now.
    let mut changed = for_all::settle(s, here);
    changed |= for_all::returned(s, here);
    let mut later = Vec::new();
    for event in source::take(s) {
        let holder = s.window_holding_dialog(|dialog| about(dialog, event.connection()));
        match holder {
            Some(window) if window == here => changed |= answered(s, here, event, tx),
            Some(_) => later.push(event),
            None => for_all::publish_taken(s, here, &event),
        }
    }
    source::put_back(s, later);
    changed |= start_reads(s, here);
    changed |= for_all::settle(s, here);
    for_all::ask(s, here, tx);
    if changed {
        tx.instant();
    }
    changed
}

/// Starts the reads the dialog in `here` wants. True when one that can't
/// go changed what it shows.
fn start_reads(s: &mut App, here: WindowId) -> bool {
    if !opened(s, here).is_some_and(|opened| opened.state.wants_read()) {
        return false;
    }
    let Some(opened) = opened_mut(s, here) else {
        return false;
    };
    let connection = opened.state.connection.clone();
    let (listed, page) = opened.state.take_reads();
    let listed_sent = !listed || source::read_policies(s, &connection);
    let page_sent = page
        .clone()
        .is_none_or(|cursor| source::read_page(s, &connection, cursor));
    if listed_sent && page_sent {
        return false;
    }
    // No link: the reads wait for the next poll that can send them, and
    // the dialog says what it can't show.
    let Some(opened) = opened_mut(s, here) else {
        return false;
    };
    opened
        .state
        .not_sent(listed && !listed_sent, page.filter(|_| !page_sent));
    let mut changed = false;
    if !listed_sent && opened.state.listed.is_none() && !opened.state.listed_failed {
        opened.state.listed_failed = true;
        changed = true;
    }
    if !page_sent && opened.state.history.is_none() && !opened.state.history_failed {
        opened.state.history_failed = true;
        changed = true;
    }
    changed
}

/// Whether `dialog` is this one, for `connection`.
fn about(dialog: &Dialog, connection: &str) -> bool {
    matches!(dialog, Dialog::ConnectionRules(opened) if opened.state.connection == connection)
}

/// Applies one answer to the dialog in `here`, also under another one, which
/// then keeps the keyboard.
fn answered(s: &mut App, here: WindowId, event: source::Event, tx: &mut Tx) -> bool {
    for_all::publish_taken(s, here, &event);
    let on_top = opened(s, here).is_some();
    let Some(Dialog::ConnectionRules(opened)) =
        s.dialog_in_mut(here, |dialog| about(dialog, event.connection()))
    else {
        return false;
    };
    let state = &mut opened.state;
    match event {
        source::Event::Listed(_, result) => state.listed_answered(result),
        source::Event::Page(_, newest, result) => state.page_answered(newest, result),
        source::Event::Set {
            action, id, answer, ..
        } => state.set_answered(&action, id, &answer),
        source::Event::Revoked {
            rule, id, answer, ..
        } => state.revoke_answered(&rule, id, &answer),
        source::Event::Added { id, answer, .. } => match state.add_answered(id, &answer) {
            Some(true) => {
                opened.to = TextEdit::default();
                if on_top {
                    crate::ui::focus_when_shown(tx, ADD_RULE);
                }
                true
            }
            Some(false) => true,
            None => false,
        },
        source::Event::Prepared { number, answer, .. } => for_all::prepared(opened, number, answer),
        source::Event::SignedAdded {
            wanted,
            id,
            signed,
            answer,
        } => {
            let tx = on_top.then_some(tx);
            for_all::added(opened, &wanted, id, signed, answer, tx)
        }
    }
}

// ---- Presses

/// A pick in an action's menu: the input gate lets exactly that setting of
/// that action through once, and it is sent once. Nothing goes while the
/// row's last write is on its way, or for the setting it has already.
fn pick_setting(s: &mut App, action: &str, effect: Effect, tx: &mut Tx) {
    let which = tx.window_key();
    let Some(opened) = opened(s, which) else {
        return;
    };
    let state = &opened.state;
    if matches!(state.settings.get(action), Some(RowWrite::Sending(_)))
        || !state
            .listed
            .iter()
            .flat_map(rules::action_rows)
            .any(|row| row.action == action && row.choices().contains(&effect))
        || state
            .listed
            .iter()
            .flat_map(|listed| &listed.policies)
            .any(|policy| policy.action == action && policy.setting == Some(effect))
    {
        return;
    }
    let connection = state.connection.clone();
    let control = format!("{}-{}", setting_key(action), effect.wire());
    if tx.key_repeat()
        || !s.allows(
            &control,
            &rules::set_operation(&connection, action, effect),
            tx,
        )
    {
        return;
    }
    let id = source::next_write(s);
    if !opened_mut(s, which).is_some_and(|opened| opened.state.set_sending(action, id)) {
        return;
    }
    if !source::send_setting(s, &connection, action, effect, id)
        && let Some(opened) = opened_mut(s, which)
    {
        // There is no link, so the write never left.
        opened.state.set_answered(action, id, &Err(Refusal::Other));
    }
    tx.instant();
}

/// Whether the open dialog can take the rule `id` back itself.
fn taken_back_here(s: &App, id: &str, tx: &Tx) -> bool {
    opened(s, tx.window_key())
        .and_then(|opened| opened.state.listed.as_ref())
        .is_some_and(|listed| {
            listed
                .rules
                .iter()
                .any(|rule| rule.id == id && !rule.shared)
        })
}

/// A press on a rule's Revoke or Remove: one removal of that rule.
fn press_revoke(s: &mut App, rule: &str, tx: &mut Tx) {
    let which = tx.window_key();
    let Some(opened) = opened(s, which) else {
        return;
    };
    if matches!(opened.state.revokes.get(rule), Some(RowWrite::Sending(_))) {
        return;
    }
    let connection = opened.state.connection.clone();
    if tx.key_repeat() || !s.allows(&rule_button_key(rule), &rules::revoke_operation(rule), tx) {
        return;
    }
    let id = source::next_write(s);
    if !opened_mut(s, which).is_some_and(|opened| opened.state.revoke_sending(rule, id)) {
        return;
    }
    if !source::send_revoke(s, &connection, rule, id)
        && let Some(opened) = opened_mut(s, which)
    {
        opened.state.revoke_answered(rule, id, &Err(Refusal::Other));
    }
    tx.instant();
}

/// A press on Add rule (or Return in the To field): the gate lets exactly
/// the rule the sentence reads through once, and it is sent once.
fn press_add(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, which) else {
        return;
    };
    let Some(form) = opened.state.form() else {
        return;
    };
    let typed = opened.to.text.clone();
    let Some(rule) = form.rule(opened.state.listed.as_ref(), &typed) else {
        return;
    };
    if form.sending() || for_all::pressed(s, tx) {
        return;
    }
    let Some(opened) = self::opened(s, which) else {
        return;
    };
    let connection = opened.state.connection.clone();
    if tx.key_repeat() || !s.allows(ADD, &rules::add_operation(&connection, &rule), tx) {
        return;
    }
    let id = source::next_write(s);
    if !opened_mut(s, which).is_some_and(|opened| opened.state.add_sending(id, typed.trim())) {
        return;
    }
    if !source::send_rule(s, &connection, &rule, id)
        && let Some(opened) = opened_mut(s, which)
    {
        opened.state.add_answered(id, &Err(Refusal::Other));
    }
    tx.instant();
}

// ---- The views

/// Opens Add a rule, with the keyboard on Who.
fn open_form(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if opened.state.open_form() {
        opened.serial = next_opening();
        opened.to = TextEdit::default();
        for_all::form_opened(s, tx.window_key());
        crate::ui::focus_when_shown(tx, WHO);
        tx.instant();
    }
}

/// Opens the call `id` of the history.
fn open_entry(s: &mut App, id: i64, tx: &mut Tx) {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if opened.state.entry(id).is_some() {
        opened.state.view = View::Entry(id);
        crate::ui::focus_when_shown(tx, SURFACE);
        tx.instant();
    }
}

/// Back to the first view, with the keyboard where the view was opened
/// from. Nothing on its way is dropped: its answer still comes.
fn back(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    let from = match std::mem::replace(&mut opened.state.view, View::Overview) {
        View::Overview => return,
        View::Add(_) => ADD_RULE.to_owned(),
        View::Entry(id) => entry_key(id),
    };
    opened.all.reset();
    crate::ui::focus_when_shown(tx, from);
    tx.instant();
}

/// Show older: fifty more calls, read when fewer are held.
fn show_older(s: &mut App, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.state.show_older()
    {
        tx.instant();
    }
}

/// Changes the open form; its last answer's line no longer speaks of it.
fn change_form(s: &mut App, which: impl Which, change: impl FnOnce(&mut AddForm)) {
    if let Some(form) = opened_mut(s, which).and_then(|opened| opened.state.form_mut()) {
        change(form);
        form.edited();
    }
}

// ---- Menus

/// Opens the menu of `action`'s setting under its button.
fn open_setting_menu(s: &mut App, action: &str, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let Some(row) = opened.state.listed.as_ref().and_then(|listed| {
        rules::action_rows(listed)
            .into_iter()
            .find(|row| row.action == action)
    }) else {
        return;
    };
    let choices = row.choices();
    let items = choices
        .iter()
        .map(|&effect| {
            let action = action.to_owned();
            crate::menu::Item::action(rules::effect_words(effect), move |s, tx| {
                pick_setting(s, &action, effect, tx);
            })
        })
        .collect();
    let checked = row
        .shown
        .and_then(|shown| choices.iter().position(|&effect| effect == shown));
    crate::menu::Opened::new(setting_key(action), rules::SETTING_MENU, items)
        .checked(checked)
        .highlight_checked()
        .descriptions(
            choices
                .iter()
                .enumerate()
                .map(|(at, &effect)| (at, rules::effect_line(effect)))
                .collect(),
        )
        .show(s, tx);
}

/// The fleet's Alfonsos, as Who lists them: by id and name.
pub(super) fn alfonsos(s: &App) -> Vec<(String, String)> {
    crate::shown::ShownBy::of(&s.model, &None)
        .agents
        .iter()
        .map(|agent| (agent.id.clone(), agent.name.clone()))
        .collect()
}

/// Opens Who's menu: Any Alfonso, then each Alfonso by name.
fn open_who(s: &mut App, tx: &mut Tx) {
    if let Some(people) = people(s, tx.window_key()) {
        picker::open(s, people, tx);
    }
}

/// Any Fonso, then each of the fleet, the rule's own checked.
fn people(s: &App, which: impl Which) -> Option<picker::Opened> {
    let form = opened(s, which)?.state.form()?;
    let mut choices = vec![Who::Any];
    let mut rows = vec![picker::Row {
        label: rules::ANY_ALFONSO.to_owned(),
        lead: picker::Lead::Mark(&icons::USERS),
        mark: None,
        line: None,
    }];
    for (id, name) in alfonsos(s) {
        choices.push(Who::Alfonso(id.clone()));
        rows.push(picker::Row::fonso(id, name));
    }
    let picked = choices
        .iter()
        .position(|who| form.who.as_ref() == Some(who));
    let people = picker::Opened::new(WHO, picker::FONSOS, rows, picked, move |s, at, tx| {
        if let Some(who) = choices.get(at).cloned() {
            change_form(s, tx.window_key(), |form| form.who = Some(who));
        }
    });
    Some(people.align_start())
}

/// Opens What's menu: the connection's actions, then Every action.
fn open_what_menu(s: &mut App, tx: &mut Tx) {
    let which = tx.window_key();
    let Some(opened) = opened(s, which) else {
        return;
    };
    let Some(form) = opened.state.form() else {
        return;
    };
    let choices = rules::what_choices(opened.state.listed.as_ref());
    let checked = choices.iter().position(|(action, _)| *action == form.what);
    let items = choices
        .into_iter()
        .map(|(action, title)| {
            crate::menu::Item::action(title, move |s, tx| {
                if !self::opened(s, tx.window_key()).is_some_and(|dialog| {
                    rules::what_choices(dialog.state.listed.as_ref())
                        .iter()
                        .any(|(id, _)| id == &action)
                }) {
                    return;
                }
                change_form(s, tx.window_key(), |form| form.what = action);
                tx.instant();
            })
        })
        .collect();
    crate::menu::Opened::new(WHAT.into(), rules::WHAT, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

// ---- Keys

/// The stop the keyboard is on: a row, or a control inside one.
fn focused_stop(opened: &Opened, focused: Option<&str>) -> Option<Stop> {
    let focused = focused?;
    opened.state.stops().into_iter().find(|stop| match stop {
        Stop::Action(action) => focused == action_key(action) || focused == setting_key(action),
        Stop::AddRule => focused == ADD_RULE,
        Stop::Rule(rule) => focused == rule_key(rule) || focused == rule_button_key(rule),
        Stop::Entry(id) => focused == entry_key(*id),
        Stop::ShowOlder => focused == SHOW_OLDER,
    })
}

pub(crate) fn stop_key(stop: &Stop) -> String {
    match stop {
        Stop::Action(action) => action_key(action),
        Stop::AddRule => ADD_RULE.into(),
        Stop::Rule(rule) => rule_key(rule),
        Stop::Entry(id) => entry_key(*id),
        Stop::ShowOlder => SHOW_OLDER.into(),
    }
}

/// The dialog's keys. In the first view the arrows walk one list top to
/// bottom; Return opens an action's menu, gives a rule's button the
/// keyboard and opens a call; `a` adds a rule. Escape goes back from the
/// other views, and only then closes the dialog.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let which = tx.window_key();
    let Some(opened) = opened(s, which) else {
        return false;
    };
    if ev.mods != Mods::default() {
        return false;
    }
    if !matches!(opened.state.view, View::Overview) {
        if ev.key == Key::Escape {
            if !tx.key_repeat() {
                back(s, tx);
            }
            return true;
        }
        return false;
    }
    let focused = tx.focused().map(str::to_owned);
    let at = focused_stop(opened, focused.as_deref());
    match &ev.key {
        Key::Down | Key::Up => {
            let by = if ev.key == Key::Down { 1 } else { -1 };
            if let Some(stop) = rules::step(&opened.state.stops(), at.as_ref(), by) {
                let key = stop_key(&stop);
                crate::ui::focus(tx, key.clone());
                tx.scroll_into_view_in(BODY, key);
            }
            true
        }
        Key::Enter => {
            // A control inside a row takes its own Return.
            let on_row = at
                .as_ref()
                .is_some_and(|stop| focused.as_deref() == Some(stop_key(stop).as_str()));
            if !on_row || tx.key_repeat() {
                return false;
            }
            match at {
                Some(Stop::Action(action)) => open_setting_menu(s, &action, tx),
                // A rule that is taken back elsewhere has no button here.
                Some(Stop::Rule(rule)) if !taken_back_here(s, &rule, tx) => {}
                Some(Stop::Rule(rule)) => crate::ui::focus(tx, rule_button_key(&rule)),
                Some(Stop::Entry(id)) => open_entry(s, id, tx),
                _ => return false,
            }
            true
        }
        Key::Text(text) if text == "a" => {
            if !tx.key_repeat() {
                open_form(s, tx);
            }
            true
        }
        _ => false,
    }
}

/// Return in the To field adds the rule, as a press on its button does.
fn field_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || ev.key != Key::Enter {
        return false;
    }
    if !tx.key_repeat() {
        press_add(s, tx);
    }
    true
}

/// Picks Allow or Don't allow.
fn pick_effect(s: &mut App, at: usize, tx: &mut Tx) {
    let effect = if at == 0 {
        RuleEffect::Allow
    } else {
        RuleEffect::Deny
    };
    change_form(s, tx.window_key(), |form| form.effect = effect);
    tx.instant();
}

/// Turns the domain tick on or off.
fn toggle_domain(s: &mut App, tx: &mut Tx) {
    change_form(s, tx.window_key(), |form| form.domain = !form.domain);
    tx.instant();
}
