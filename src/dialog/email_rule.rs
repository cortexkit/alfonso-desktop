//! The standing email rule dialog: which Fonso may send email without asking,
//! from which computer, way of sending and address, to whom, and the sentence
//! that says what that allows. The form's rules and words are core's
//! (`alfonso_core::panes::email_rule`); this file draws them, takes the
//! person's choices and typing, and tells the app's save
//! (`crate::source::permission_reads::email_offer`) what it draws.
//!
//! A dialog is a picture or a live form. A picture (the `email-rule-*` scenes)
//! draws made-up choices in a window that only looks: its Allow sending looks
//! ready to press and takes no press. A live form is one opening of the app's
//! offer, named by its window and a number no other dialog has had. Used by
//! tests only, through [`crate::panes::permissions::open_email_rule`].
//!
//! Every menu row, every edit of the words under To and every press is bound to
//! the dialog it was drawn for, by that number, in that window. A menu row
//! hands back the row core drew, never its place in the menu, so a row drawn
//! before the offer changed chooses nothing. An edit made for the Domain field
//! never reaches the Address field, nor any other dialog.
//!
//! A live form tells the save what it draws each time that changes, and only
//! then: its choices and what is offered, the words under To, which of its
//! menus is open, and whether another dialog covers it. Each time is a new
//! revision, and a press made on an earlier one saves nothing. Allow sending
//! takes a press only while the save gives it a token for the revision drawn,
//! so a press always names the rule in the sentence on screen. A closed form
//! lets go of its press and of any save not yet handed on.
//!
//! A save that the service refused leaves core's line for it, under the domain
//! or address it refused or just above the line about saving, and hides the
//! sentence, until the person makes another choice or edit; a save whose answer
//! was lost says so for good, and Cancel is named Close. A save the service
//! confirmed closes the form that still draws exactly what was pressed, and the
//! keyboard goes back to where it was in Permissions; there is no message of
//! success.

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::connection_rules::AddLine;
use alfonso_core::panes::email_rule::{
    self as rules, Choice, Field, Form, Included, Shown, Summary, ToPick,
};
use rune::{
    Cursor, El, Key, KeyEvent, Mods, Phase, Span, TextEdit, Tx, col, row, text, text_input,
};

use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::menu;
use crate::palette::Palette;
use crate::source::permission_reads::email_offer::{AllowToken, Opening, SaveState};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{
    BODY, CAPTION, PAGE, RADIUS_CARD, S2, S4, S6, S8, S10, S12, S16, TEXT, TITLE,
};
use crate::ui::{SEMIBOLD, avatar, hand_if, icon, picker};

/// The avatar beside the Fonso chosen, as high as its name's line.
const FACE: f32 = 18.;
/// The dialog's width: room for the label column, a long address and the
/// chevron on one line.
const WIDTH: f32 = 560.;
/// How wide a row's label stands, so every value starts in one column:
/// the width the approval dialog gives a fact's label, and room for the
/// longest label, Send with.
const LABEL: f32 = 108.;
/// The mail mark beside the dialog's own line.
const MARK: f32 = 14.;
/// The chevron at the end of a row that opens a menu.
const CHEVRON: f32 = 13.;
/// The mark before the line about saving.
const NOTE_MARK: f32 = 13.;
/// The tallest window that takes the compact spacing: the smallest
/// reference window is 980 by 640, where the usual room between the
/// body's parts makes a filled form scroll.
const COMPACT_HEIGHT: f32 = 640.;

pub(crate) const CANCEL: &str = "email-rule-cancel";
/// Allow sending, which is also the control the input gate names its
/// press by.
pub(crate) const ALLOW: &str = "email-rule-allow";
/// The field under To that takes a domain or an address.
pub(crate) const TYPED: &str = "email-rule-typed";
pub(crate) const SUMMARY: &str = "email-rule-summary";
pub(crate) const BODY_KEY: &str = "email-rule-body";
/// The line a live form's save leaves: why the service refused it, or that
/// its answer was lost.
pub(crate) const OUTCOME: &str = "email-rule-outcome";

/// Counts the email rule dialogs opened this session, pictures and live
/// forms alike, so each has a number no other has had: a menu row, an
/// edit or a press drawn for one never acts on another, even in the same
/// window. The Permissions page's wants of a paired computer's list take
/// their numbers here too, as the app's reads know both by the same kind
/// of name, a window and a number, and one must never withdraw the other.
static OPENINGS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn next_serial() -> u64 {
    OPENINGS.fetch_add(1, Ordering::Relaxed) + 1
}

/// The row of `field`, which its press opens the menu of.
pub(crate) fn field_key(field: Field) -> &'static str {
    match field {
        Field::Fonso => "email-rule-fonso",
        Field::Computer => "email-rule-computer",
        Field::Method => "email-rule-method",
        Field::From => "email-rule-from",
        Field::To => "email-rule-to",
    }
}

/// What `field`'s row shows, which its menu hangs under.
fn value_key(field: Field) -> String {
    format!("{}-value", field_key(field))
}

/// The dialog in one window: the form, and the words typed for a domain
/// and for an address, each kept while the other To choice is made.
pub struct Opened {
    /// This dialog's number among every one opened this session.
    serial: u64,
    /// For a live form, the opening the app's offer and save know it by:
    /// its window and `serial`. None for a picture.
    live: Option<Opening>,
    form: Form,
    domain: TextEdit,
    address: TextEdit,
    /// What a live form last told the save it draws. A new revision is
    /// told only when this changes, never on a redraw that changes nothing.
    told: Option<Told>,
    /// The token Allow sending is drawn with, while the save says the
    /// revision drawn may be pressed. Kept here, so that a change in it
    /// draws the dialog again.
    allow: Option<AllowToken>,
    /// The line the form's save left, kept here for the same reason.
    outcome: Option<Outcome>,
    /// How many choices and edits under To the person has made in the form.
    edits: u64,
    /// While the form's save stands refused, how many edits the person had
    /// made when the refusal was first drawn: it shows until they make
    /// another.
    refused_at: Option<u64>,
    /// For a live form opened from Permissions, the element that had the
    /// keyboard there, which gets it back when a save closes the form.
    return_focus: Option<String>,
}

/// The line a live form's save leaves under its rows. No `Debug`: a refusal
/// of a domain names it.
#[derive(Clone, PartialEq)]
struct Outcome {
    words: String,
    /// A refusal, drawn in the danger ink and read out at once; otherwise a
    /// quiet status.
    alert: bool,
    /// A refusal of the domain or address under To, drawn under that field
    /// while it shows.
    field: bool,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The service refused the rule. The sentence saying what it allows is
    /// hidden while the refusal shows, as the service has just said no.
    Refused,
    /// The answer was lost: the request has gone, so Cancel is named Close.
    Unconfirmed,
}

/// Everything a live form draws that a press depends on. No `Debug`: it
/// holds the words typed under To.
#[derive(Clone, PartialEq)]
struct Told {
    /// The choices made and everything offered.
    form: Form,
    /// The words under To, for the To choice made.
    typed: String,
    /// The field whose menu is open.
    menu: Option<Field>,
    /// Whether the form is on top of its window, not under another dialog.
    shows: bool,
    /// Whether a refusal hides the sentence, so the form reviews no rule.
    refused: bool,
}

impl Opened {
    /// A picture of the dialog over `form`, with `typed` in the field its
    /// To choice needs, if it needs one. It saves nothing, and its Allow
    /// sending takes no press.
    pub(crate) fn picture(form: Form, typed: &str) -> Self {
        Self::new(next_serial(), None, form, typed, None)
    }

    fn new(
        serial: u64,
        live: Option<Opening>,
        form: Form,
        typed: &str,
        return_focus: Option<String>,
    ) -> Self {
        let mut opened = Self {
            serial,
            live,
            form,
            domain: TextEdit::default(),
            address: TextEdit::default(),
            told: None,
            allow: None,
            outcome: None,
            edits: 0,
            refused_at: None,
            return_focus,
        };
        if let Some(edit) = opened.typed_mut() {
            *edit = TextEdit::new(typed);
        }
        opened
    }

    fn typed(&self) -> Option<&TextEdit> {
        match self.form.to()? {
            ToPick::Anyone => None,
            ToPick::Domain => Some(&self.domain),
            ToPick::Exact => Some(&self.address),
        }
    }

    fn typed_mut(&mut self) -> Option<&mut TextEdit> {
        match self.form.to()? {
            ToPick::Anyone => None,
            ToPick::Domain => Some(&mut self.domain),
            ToPick::Exact => Some(&mut self.address),
        }
    }

    /// The words under To for the To choice made; none for Anyone.
    fn typed_text(&self) -> &str {
        self.typed().map_or("", |edit| edit.text.as_str())
    }

    fn summary(&self) -> Option<Summary> {
        self.form.summary(self.typed_text())
    }
}

/// The email rule dialog numbered `serial` in `window`, on top of it or
/// under another dialog, and whether it is on top.
fn find(s: &App, window: WindowId, serial: u64) -> Option<(&Opened, bool)> {
    if !s.windows.has(window) {
        return None;
    }
    let state = s.windows.get(window);
    if let Some(Dialog::EmailRule(opened)) = state.dialog.as_ref()
        && opened.serial == serial
    {
        return Some((&**opened, true));
    }
    state
        .covered_dialogs
        .iter()
        .find_map(|(dialog, _)| match dialog {
            Dialog::EmailRule(opened) if opened.serial == serial => Some((&**opened, false)),
            _ => None,
        })
}

fn find_mut(s: &mut App, window: WindowId, serial: u64) -> Option<&mut Opened> {
    if !s.windows.has(window) {
        return None;
    }
    let state = s.windows.get_mut(window);
    let on_top = matches!(
        state.dialog.as_ref(),
        Some(Dialog::EmailRule(opened)) if opened.serial == serial
    );
    if on_top {
        return match state.dialog.as_mut() {
            Some(Dialog::EmailRule(opened)) => Some(opened),
            _ => None,
        };
    }
    state
        .covered_dialogs
        .iter_mut()
        .find_map(|(dialog, _)| match dialog {
            Dialog::EmailRule(opened) if opened.serial == serial => Some(&mut **opened),
            _ => None,
        })
}

/// The email rule dialog on top of `window`, if one is.
fn top(s: &App, window: WindowId) -> Option<&Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::EmailRule(opened) => Some(opened),
        _ => None,
    }
}

/// The dialog numbered `serial` while it is on top of `window`.
fn top_mut(s: &mut App, window: WindowId, serial: u64) -> Option<&mut Opened> {
    if top(s, window).is_none_or(|opened| opened.serial != serial) {
        return None;
    }
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::EmailRule(opened) => Some(opened),
        _ => None,
    }
}

/// Whether the live form `opened`'s save is resolving a press: its menus
/// and the words under To take nothing then. Cancel, Close and Escape
/// still close it.
fn busy(s: &App, opened: &Opened) -> bool {
    opened
        .live
        .is_some_and(|opening| s.data.email_save_state(opening) == SaveState::Resolving)
}

/// Opens a live email rule form over `window`, in place of any dialog
/// open there now, over what the app offers now, with nothing chosen.
/// `return_focus` is the element that had the keyboard where the form was
/// opened from, which gets it back once a save closes the form. Returns
/// the opening the app's offer and save know it by. Only the Permissions
/// page opens one ([`crate::panes::permissions::open_email_rule`]).
pub(crate) fn open(s: &mut App, window: WindowId, return_focus: Option<String>) -> Option<Opening> {
    if !s.windows.has(window) {
        return None;
    }
    let opening = Opening {
        window,
        opening: next_serial(),
    };
    // Known to the offer before it is placed, so that placing it tells the
    // save its first revision.
    s.data.open_email_offer(opening);
    let form = Form::new(s.data.email_offer());
    let opened = Opened::new(opening.opening, Some(opening), form, "", return_focus);
    s.open_dialog(window, Dialog::EmailRule(Box::new(opened)));
    if find(s, window, opening.opening).is_none() {
        s.data.forget_email_opening(opening);
        return None;
    }
    tell(s, opening);
    Some(opening)
}

/// The live forms in `window`, on top of it or under another dialog.
pub(super) fn openings_in(s: &App, window: WindowId) -> Vec<Opening> {
    if !s.windows.has(window) {
        return Vec::new();
    }
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::EmailRule(opened) => opened.live,
            _ => None,
        })
        .collect()
}

/// Settles the live forms of `window` after its dialogs changed from
/// holding `before`. One that is gone closed: its press ends, and a save of
/// it not yet handed on goes nowhere. One now under another dialog takes
/// no press until it shows again, and one that shows again is drawn as a
/// new revision.
pub(super) fn settle(s: &mut App, window: WindowId, before: Vec<Opening>) {
    let now = openings_in(s, window);
    for opening in before {
        if !now.contains(&opening) {
            s.data.forget_email_opening(opening);
        }
    }
    for opening in now {
        tell(s, opening);
    }
}

/// The window `window` is closing with every dialog in it: each live form
/// there closes, and so does each want of a paired computer's Permissions
/// list declared in it. The window's own close calls this before it lets go
/// of the window.
pub(crate) fn window_closing(s: &mut App, window: WindowId) {
    for opening in openings_in(s, window) {
        s.data.forget_email_opening(opening);
    }
    s.data.withdraw_paired_permissions_in(window);
}

/// At each poll of the app, also with no form open: each live form takes
/// what the app offers now and tells the save what it draws; then a press
/// whose senders were read again goes on to be saved; then each form draws
/// Allow sending as the save allows it now, and the form on top of the
/// window `tx` polls closes if the service confirmed the rule it still
/// draws. Says whether anything changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let live: Vec<Opening> = s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| openings_in(s, window))
        .collect();
    let mut changed = false;
    if !live.is_empty() {
        let offer = s.data.email_offer();
        for &opening in &live {
            let stale = find(s, opening.window, opening.opening)
                .is_some_and(|(opened, _)| *opened.form.offer() != offer);
            if stale && let Some(opened) = find_mut(s, opening.window, opening.opening) {
                opened.form.refresh(offer.clone());
                changed = true;
            }
            changed |= tell(s, opening);
        }
    }
    changed |= s.poll_email_saves();
    for opening in live {
        changed |= tell(s, opening);
    }
    changed | close_saved(s, tx)
}

/// Closes the live form on top of the window `tx` polls once the service
/// confirmed exactly the rule it still draws, unchanged since its press,
/// and gives the keyboard back to where it was in Permissions when the form
/// opened. A form under another dialog, one in another window, or one that
/// changed after its press stays open; so does any dialog that covers or
/// replaced it. Says whether it closed.
fn close_saved(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = top(s, window) else {
        return false;
    };
    let Some(opening) = opened.live else {
        return false;
    };
    if s.data.email_save_state(opening) != (SaveState::Confirmed { current: true }) {
        return false;
    }
    let focus = opened.return_focus.clone();
    s.close_dialog(window);
    if let Some(key) = focus {
        crate::ui::focus(tx, key);
    }
    tx.instant();
    true
}

/// The machine ID of the computer `form` chose, if any. The Computer menu
/// draws one row for each computer offered, in the offer's order, so the
/// place of its checked row is that computer's place in the same form's
/// offer.
fn chosen_computer(form: &Form) -> Option<String> {
    let at = form
        .choices(Field::Computer)
        .iter()
        .position(|choice| choice.picked)?;
    form.offer()
        .computers
        .get(at)
        .map(|computer| computer.machine_id.clone())
}

/// The field whose menu is open in `window`, if it is one of the form's.
fn open_field(s: &App, window: WindowId) -> Option<Field> {
    if picker::open_from(s, window, &value_key(Field::Fonso)) {
        return Some(Field::Fonso);
    }
    let menu = s.windows.get(window).menu.as_ref()?;
    Field::ALL
        .into_iter()
        .find(|field| menu.anchored_to(&value_key(*field)))
}

/// Tells the app's save what the live form `opening` draws now, if that
/// changed since it last told it: the computer it chose, and the revision
/// it draws while it shows, or, once another dialog covers it, that a
/// press on it no longer counts. While a refusal shows, the form draws no
/// sentence, so it reviews no rule. Then keeps the token Allow sending is
/// drawn with and the line the save left. Says whether anything changed.
fn tell(s: &mut App, opening: Opening) -> bool {
    let window = opening.window;
    let Some((opened, shows)) = find(s, window, opening.opening) else {
        return false;
    };
    if opened.live != Some(opening) {
        return false;
    }
    let state = s.data.email_save_state(opening);
    // A refusal shows from when it is first drawn until the person makes
    // another choice or edit.
    let refused_at =
        matches!(state, SaveState::Refused(_)).then(|| opened.refused_at.unwrap_or(opened.edits));
    let outcome = outcome_of(s, opening, &state)
        .filter(|outcome| outcome.kind != Kind::Refused || refused_at == Some(opened.edits));
    let now = Told {
        form: opened.form.clone(),
        typed: opened.typed_text().to_owned(),
        menu: shows.then(|| open_field(s, window)).flatten(),
        shows,
        refused: outcome
            .as_ref()
            .is_some_and(|outcome| outcome.kind == Kind::Refused),
    };
    let before = opened.told.clone();
    let mut changed = false;
    if before.as_ref() != Some(&now) {
        let machine = chosen_computer(&now.form);
        if before
            .as_ref()
            .is_none_or(|told| chosen_computer(&told.form) != machine)
        {
            s.data.choose_email_computer(opening, machine.as_deref());
        }
        if now.shows {
            let review = (!now.refused).then_some((&now.form, now.typed.as_str()));
            s.data.draw_email_review(opening, review);
        } else if before.as_ref().is_none_or(|told| told.shows) {
            s.data.retire_email_presses(opening);
        }
        if let Some(opened) = find_mut(s, window, opening.opening) {
            opened.told = Some(now);
        }
        changed = true;
    }
    let allow = if shows {
        s.data.email_allow(opening)
    } else {
        None
    };
    if find(s, window, opening.opening).is_some_and(|(opened, _)| {
        opened.allow != allow || opened.outcome != outcome || opened.refused_at != refused_at
    }) && let Some(opened) = find_mut(s, window, opening.opening)
    {
        opened.allow = allow;
        opened.outcome = outcome;
        opened.refused_at = refused_at;
        changed = true;
    }
    changed
}

/// The line the save of the live form `opening` leaves in `state`: a
/// refusal in core's words for it ([`rules::refused_line`]), or, for good,
/// that the answer was lost.
fn outcome_of(s: &App, opening: Opening, state: &SaveState) -> Option<Outcome> {
    match state {
        SaveState::Refused(refusal) => {
            let recipient = s.data.email_refused_recipient(opening).unwrap_or_default();
            let (words, alert, field) = match rules::refused_line(refusal, recipient)? {
                AddLine::Quiet(words) => (words, false, false),
                AddLine::Danger(words) => (words, true, false),
                AddLine::Field(words) => (words, true, true),
            };
            Some(Outcome {
                words,
                alert,
                field,
                kind: Kind::Refused,
            })
        }
        SaveState::Unconfirmed => Some(Outcome {
            words: rules::NOT_CONFIRMED.to_owned(),
            alert: false,
            field: false,
            kind: Kind::Unconfirmed,
        }),
        SaveState::Idle | SaveState::Resolving | SaveState::Confirmed { .. } => None,
    }
}

/// The person made a choice or an edit in the dialog numbered `serial` in
/// `window`: a refusal showing there gives way to the sentence again, and
/// the save is told what the dialog draws now.
fn edited(s: &mut App, window: WindowId, serial: u64) {
    if let Some(opened) = find_mut(s, window, serial) {
        opened.edits += 1;
    }
    told_by(s, window, serial);
}

/// Tells the save what the dialog numbered `serial` in `window` draws, if
/// it is a live form.
fn told_by(s: &mut App, window: WindowId, serial: u64) {
    if let Some(opening) = find(s, window, serial).and_then(|(opened, _)| opened.live) {
        tell(s, opening);
    }
}

/// Opens `field`'s menu in the email rule dialog on top of the window
/// `tx` runs in, as a press on its row does.
pub(crate) fn open_menu(s: &mut App, field: Field, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(serial) = top(s, window).map(|opened| opened.serial) {
        open_menu_of(s, window, serial, field, tx);
    }
}

/// Opens `field`'s menu under its value in the dialog numbered `serial` in
/// `window`, its current choice checked, each row with the line that tells
/// a repeated name or address apart, and each row that can't be chosen
/// drawn disabled. Each row hands back the row core drew. A field with
/// nothing to choose from yet opens nothing.
fn open_menu_of(s: &mut App, window: WindowId, serial: u64, field: Field, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some(opened) = top(s, window).filter(|opened| opened.serial == serial) else {
        return;
    };
    if busy(s, opened) {
        return;
    }
    let choices = opened.form.choices(field);
    if choices.is_empty() {
        return;
    }
    let checked = choices.iter().position(|choice| choice.picked);
    if field == Field::Fonso {
        let rows = choices.iter().map(fonso_row).collect();
        let anchor = value_key(field);
        let opened =
            picker::Opened::new(anchor, picker::FONSOS, rows, checked, move |s, at, tx| {
                if let Some(choice) = choices.get(at) {
                    pick(s, window, serial, choice, tx);
                }
            })
            .return_to(field_key(field))
            .align_start();
        picker::open(s, opened, tx);
        told_by(s, window, serial);
        return;
    }
    let lines = choices
        .iter()
        .enumerate()
        .filter_map(|(at, choice)| Some((at, choice.shown.line.clone()?)))
        .collect();
    let items = choices
        .into_iter()
        .map(|choice| {
            let disabled = !choice.enabled;
            let mut item = menu::Item::action(
                choice.shown.words.clone(),
                move |s: &mut App, tx: &mut Tx| pick(s, window, serial, &choice, tx),
            );
            item.disabled = disabled;
            item
        })
        .collect();
    menu::Opened::new(value_key(field), field.label(), items)
        .return_to(field_key(field).to_owned())
        .align_start()
        .checked(checked)
        .highlight_checked()
        .descriptions(lines)
        .show(s, tx);
    told_by(s, window, serial);
}

/// The Fonso's row in the list: one that can't be told from another, or
/// that Service Connections named badly, is shown and can't be picked.
fn fonso_row(choice: &Choice) -> picker::Row {
    let line = choice.shown.line.clone();
    let mut row = picker::Row::fonso(
        choice.fonso().unwrap_or_default().to_owned(),
        choice.shown.words.clone(),
    );
    if choice.enabled {
        row.line = line;
    } else {
        row.mark = Some(line.unwrap_or_else(|| "Can\u{2019}t be chosen".into()));
    }
    row
}

/// Picks `choice`, a row of a menu drawn for the dialog numbered `serial`
/// in `window`, while that dialog is on top there. Core takes it only
/// while the menu would still draw that row the same and it can be chosen;
/// the form is written only when the pick changes it.
fn pick(s: &mut App, window: WindowId, serial: u64, choice: &Choice, tx: &mut Tx) {
    let Some(opened) = top(s, window).filter(|opened| opened.serial == serial) else {
        return;
    };
    if busy(s, opened) {
        return;
    }
    let mut form = opened.form.clone();
    if form.pick(choice)
        && let Some(opened) = top_mut(s, window, serial)
    {
        opened.form = form;
        tx.instant();
        edited(s, window, serial);
        return;
    }
    told_by(s, window, serial);
}

/// The editor of the words under To in the dialog numbered `serial` in
/// `window`, while that dialog is on top there, takes edits, and its To
/// choice is still `to`. An edit begun for another dialog, or before the
/// To choice changed, reaches none.
fn typed_editor(s: &mut App, window: WindowId, serial: u64, to: ToPick) -> Option<&mut TextEdit> {
    let takes = top(s, window).is_some_and(|opened| {
        opened.serial == serial && opened.form.to() == Some(to) && !busy(s, opened)
    });
    if !takes {
        return None;
    }
    top_mut(s, window, serial).and_then(Opened::typed_mut)
}

/// Draws the dialog in the standard frame: its own line with Close, the
/// title and the line under it, the Fonso and its account, the addresses,
/// what the rule allows once every choice is made, the line about saving,
/// and the foot with Cancel and Allow sending. `window` is the window's
/// size, whose height decides the room between the body's parts.
pub(crate) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let form = &opened.form;
    let kind = opened.outcome.as_ref().map(|outcome| outcome.kind);
    // While a refusal shows, the sentence is hidden: the service has just
    // said no to what it says.
    let summary = opened.summary().filter(|_| kind != Some(Kind::Refused));
    // A picture draws Allow sending on once the sentence says what the rule allows;
    // a live form only while the save gives it a token for what is drawn.
    let ready = match opened.live {
        None => summary.is_some(),
        Some(_) => opened.allow.is_some(),
    };
    // In a short window the body's parts stand closer, so a filled form
    // fits without scrolling; the body's own padding stays.
    let gap = if window[1] <= COMPACT_HEIGHT { S8 } else { S12 };
    let head = Head::new(s, rules::HEADER).title_content(
        row()
            .min_w(0.)
            .shrink()
            .gap(S8)
            .center_y()
            .child(icon(&icons::MAIL, MARK, p.ink_2).a11y_hidden())
            .child(
                text(rules::HEADER)
                    .font(TITLE)
                    .color(p.ink)
                    .role("heading")
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
    );
    let lead = col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(
            text(rules::TITLE)
                .font(PAGE)
                .color(p.ink)
                .role("heading")
                .min_w(0.)
                .wrap(),
        )
        .child(
            text(rules::INTRO)
                .font(TEXT)
                .color(p.ink_2)
                .min_w(0.)
                .wrap(),
        );
    let account = [Field::Fonso, Field::Computer, Field::Method].map(Row::Menu);
    let mut addresses = vec![Row::Menu(Field::From)];
    if let Some(included) = form.included() {
        addresses.push(Row::Included(included));
    }
    addresses.push(Row::Menu(Field::To));
    if let Some(label) = form.to().and_then(ToPick::typed_label) {
        addresses.push(Row::Typed(label));
    }
    let body = col()
        .key(BODY_KEY)
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(gap)
        .child(lead)
        .child(card(s, opened, account.into()))
        .child(group(p, rules::ADDRESSES, card(s, opened, addresses)))
        .children(
            summary
                .as_ref()
                .map(|summary| group(p, rules::ALLOWS, summary_card(p, summary))),
        )
        .children(
            opened
                .outcome
                .as_ref()
                .filter(|outcome| !(outcome.field && opened.typed().is_some()))
                .map(|outcome| outcome_line(p, outcome).key(OUTCOME).px(S4)),
        )
        .child(save_note(p));
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    // Once a save's answer was lost its request has gone, so the button
    // that ends the form only closes it; it does just what Cancel does.
    let cancel = if kind == Some(Kind::Unconfirmed) {
        rules::CLOSE
    } else {
        rules::CANCEL
    };
    foot.actions.push(
        foot_action(s, CANCEL, cancel, Weight::Plain).bind(|button| {
            button
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(|s: &mut App, tx: &mut Tx| super::close(s, tx))
        }),
    );
    let token = opened.allow.filter(|_| opened.live.is_some());
    foot.actions.push(
        foot_action(
            s,
            ALLOW,
            rules::ALLOW,
            if ready {
                Weight::Primary
            } else {
                Weight::Preparing
            },
        )
        .bind(|button| {
            let button = button
                .focusable(ready)
                .disabled(!ready)
                .tab_index(BODY_TAB)
                .keyboard_focus_only()
                .cursor(hand_if(ready));
            match token {
                Some(token) => allow_presses(button, token),
                None => button,
            }
        }),
    );
    Frame {
        width: WIDTH,
        label: rules::TITLE.to_owned(),
        ground: Ground::Flat(p.sheet_2),
        // The keyboard starts on the dialog itself, as in the Revoke
        // review; Tab reaches the rows and then the buttons.
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// Allow sending's presses, for the revision drawn with `token`. A pointer
/// going down on it arms that revision, so its release presses only what
/// was drawn when it went down; Return, Space and a screen reader press it
/// at once. The window's input gate decides whether the press counts.
fn allow_presses(button: El, token: AllowToken) -> El {
    button
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            let serial = top(s, window).map(|opened| opened.serial);
            s.press_email_allow(token, tx);
            // Allow sending is drawn off while the press resolves.
            if let Some(serial) = serial {
                told_by(s, window, serial);
            }
            tx.instant();
        })
        .on_drag(move |s: &mut App, drag, _: &mut Tx| {
            if matches!(drag.phase, Phase::Down) {
                s.data.arm_email_allow(token);
            }
        })
}

/// One row of a card.
enum Row {
    /// A field whose press opens its menu.
    Menu(Field),
    /// Every address the rule sends from, while all are chosen.
    Included(Included),
    /// The domain or address the To choice needs, by its label.
    Typed(&'static str),
}

/// A white card of rows, a hairline between each two.
fn card(s: &InWindow, opened: &Opened, rows: Vec<Row>) -> El {
    let count = rows.len();
    framed(&s.palette).children(
        rows.into_iter()
            .enumerate()
            .map(|(at, kind)| draw_row(s, opened, kind, at + 1 < count)),
    )
}

fn framed(p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
}

/// A caption over what it names.
fn group(p: &Palette, caption: &'static str, content: El) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(text(caption).font(CAPTION).color(p.ink_3).role("heading"))
        .child(content)
}

/// A row's label and value, with the hairline under them when `ruled`
/// (every row but a card's last). The label and the value's first line
/// share a line.
fn line(p: &Palette, label: &'static str, value: El, ruled: bool) -> El {
    row()
        .w_full()
        .min_w(0.)
        .py(S10)
        .gap(S8)
        .items_start()
        .border_sides([0., 0., if ruled { 1. } else { 0. }, 0.], p.rule)
        .border_layout()
        .child(
            text(label)
                .font(BODY)
                .color(p.ink_2)
                .w(LABEL)
                .min_w(LABEL)
                .a11y_hidden(),
        )
        .child(value)
}

/// Words and, under them, the quiet line that tells a repeated name or
/// address apart, both whole however long.
fn shown_words(p: &Palette, shown: Option<&Shown>) -> El {
    let (words, ink) = match shown {
        Some(shown) => (shown.words.as_str(), p.ink),
        None => (rules::CHOOSE, p.ink_4),
    };
    col()
        .min_w(0.)
        .gap(S2)
        .child(
            text(words.to_owned())
                .font(BODY)
                .color(ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(shown.and_then(|shown| shown.line.clone()).map(|line| {
            text(line)
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .wrap_anywhere()
        }))
}

fn draw_row(s: &InWindow, opened: &Opened, kind: Row, ruled: bool) -> El {
    let p = &s.palette;
    match kind {
        Row::Menu(field) => menu_row(s, opened, field, ruled),
        Row::Included(included) => {
            let (value, spoken) = match included {
                Included::Line(words) => (
                    text(words.clone())
                        .font(BODY)
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                    words,
                ),
                Included::Pairs(pairs) => (
                    col()
                        .min_w(0.)
                        .gap(S6)
                        .children(pairs.iter().map(|pair| shown_words(p, Some(pair)))),
                    pairs
                        .iter()
                        .map(|pair| match &pair.line {
                            Some(line) => format!("{}, {line}", pair.words),
                            None => pair.words.clone(),
                        })
                        .collect::<Vec<_>>()
                        .join("; "),
                ),
            };
            // The row's own label says what it shows, so its parts are
            // silent.
            col()
                .key("email-rule-included")
                .w_full()
                .min_w(0.)
                .px(S12)
                .label(format!("{}: {spoken}", rules::INCLUDED))
                .child(line(
                    p,
                    rules::INCLUDED,
                    col().grow(1.).min_w(0.).shrink().child(value).a11y_hidden(),
                    ruled,
                ))
        }
        Row::Typed(label) => typed_row(s, opened, label, ruled),
    }
}

/// A field's row: its label, what is chosen in it (or Choose…), and a
/// chevron. A press, Return, Space or ↓ opens its menu; a field with
/// nothing to choose from yet takes none.
fn menu_row(s: &InWindow, opened: &Opened, field: Field, ruled: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let serial = opened.serial;
    let shown = opened.form.shown(field);
    let enabled = !opened.form.choices(field).is_empty();
    let value = value_key(field);
    let open = open_field(s, window) == Some(field);
    // The Fonso chosen shows its avatar, as its row in the list does.
    let face = (field == Field::Fonso)
        .then(|| {
            opened
                .form
                .choices(field)
                .into_iter()
                .find(|choice| choice.picked)
        })
        .flatten()
        .and_then(|choice| s.agent(choice.fonso()?).map(|agent| avatar(s, agent, FACE)));
    let content = row()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S8)
        .items_start()
        .child(
            row()
                .key(value)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S8)
                .items_start()
                .children(face)
                .child(shown_words(p, shown.as_ref()).grow(1.).shrink()),
        )
        .child(row().min_h(BODY.line_px()).center_y().child(icon(
            &icons::CHEVRON_DOWN,
            CHEVRON,
            p.ink_3,
        )))
        // The button's own label says the field and its choice.
        .a11y_hidden();
    let button = col()
        .key(field_key(field))
        .role("button")
        .label(opened.form.spoken(field))
        .focusable(enabled)
        .disabled(!enabled)
        .tab_index(BODY_TAB)
        .cursor(hand_if(enabled))
        .w_full()
        .min_w(0.)
        .px(S12)
        .child(line(p, field.label(), content, ruled));
    let button = if enabled {
        button
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                open_menu_of(s, window, serial, field, tx);
            })
            .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                let opens = ev.key == Key::Down || ev.key == Key::Text(" ".into());
                if ev.mods != Mods::default() || !opens {
                    return false;
                }
                open_menu_of(s, window, serial, field, tx);
                true
            })
    } else {
        button
    };
    if field == Field::Fonso {
        picker::trigger(button, open)
    } else {
        menu::trigger(button, open)
    }
}

/// The row under To where the domain or the address is typed. Its edits
/// reach only this dialog's field for the To choice it was drawn for.
fn typed_row(s: &InWindow, opened: &Opened, label: &'static str, ruled: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let serial = opened.serial;
    let (Some(edit), Some(to)) = (opened.typed(), opened.form.to()) else {
        return row();
    };
    let input = text_input(edit, BODY)
        .key(TYPED)
        .label(label)
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| s.editor_or_spare(|s| typed_editor(s, window, serial, to)))
        .on_input_change(move |s: &mut App, _: &mut Tx| edited(s, window, serial));
    // A refusal of the domain or address stands under the field it names.
    let value = match opened.outcome.as_ref().filter(|outcome| outcome.field) {
        Some(outcome) => col()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(S4)
            .child(row().w_full().min_w(0.).child(input))
            .child(outcome_line(p, outcome).key(OUTCOME)),
        None => input,
    };
    col()
        .w_full()
        .min_w(0.)
        .px(S12)
        .focus_visible_within_ring(S2, 0., p.control_ring)
        .child(line(p, label, value, ruled))
}

/// The line a save left: a refusal in the danger ink, read out at once, or
/// a quiet status.
fn outcome_line(p: &Palette, outcome: &Outcome) -> El {
    let (ink, role) = if outcome.alert {
        (p.danger, "alert")
    } else {
        (p.ink_3, "status")
    };
    text(outcome.words.clone())
        .font(TEXT)
        .color(ink)
        .role(role)
        .min_w(0.)
        .wrap_anywhere()
}

/// What the rule allows: the sentence with its sender and recipients in
/// bold, and the line under it.
fn summary_card(p: &Palette, summary: &Summary) -> El {
    let mut sentence = String::new();
    let mut spans = Vec::new();
    for (words, bold) in &summary.runs {
        let start = sentence.len();
        sentence.push_str(words);
        if *bold {
            spans.push(Span::new(start, sentence.len()).weight(SEMIBOLD));
        }
    }
    framed(p)
        .key(SUMMARY)
        .px(S12)
        .py(S10)
        .gap(S4)
        .child(
            text(sentence)
                .font(BODY)
                .color(p.ink)
                .spans(spans)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            text(summary.note.clone())
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        )
}

/// The line about what saving takes, after its mark.
fn save_note(p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .px(S4)
        .gap(S6)
        .items_start()
        .child(
            row()
                .min_h(TEXT.line_px())
                .center_y()
                .child(icon(&icons::INFO, NOTE_MARK, p.ink_3))
                .a11y_hidden(),
        )
        .child(
            text(rules::SAVE_NOTE)
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .wrap(),
        )
}

#[cfg(test)]
mod tests;
