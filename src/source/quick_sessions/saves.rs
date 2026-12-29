//! Changing the three personas a computer offers for new quick sessions: the
//! draft a window's sheet holds, its one press on Save, and what became of
//! it.
//!
//! A sheet ([`Sheet`]) is opened from a first message's form ([`open`]), for
//! the computer that form is on, and belongs to that form's window. It never
//! changes the form: the persona picked there stays the exact selector
//! picked, also when it is no longer one of the three.
//!
//! - The draft is an editor of core's ([`SaveDraft`]), which holds the rules
//!   of a save, made from one read of the choices.
//!   Every later read makes that editor out of date, so the sheet starts
//!   another on the new read ([`Sheet::follow`]) and puts the personas the
//!   person chose back in it, each by its exact selector and only where that
//!   computer still offers it.
//! - Replace… lists what can stand in place of one of the three, and leads to
//!   the persona editor and back ([`replace`]).
//! - Save is pressed for a review core made of exactly the three shown, on
//!   the link they would go over. A change of the draft, the choices or the
//!   link makes a new review, and a press for an earlier one sends nothing.
//!   The press ([`press`]) passes the input gate once and hands off one
//!   `session.set_personas`. Nothing is sent again on its own.
//! - Where nothing says that the computer now holds the three as reviewed,
//!   core takes its choices as unverified. Every window's Save, and every
//!   form's Send, for that computer waits for the choices to be read again,
//!   which the answer asks for, and the sheet then shows the three as read.
//!   Chats already open read none of this.
//!
//! What a sheet shows is worked out by the pass and kept in it, so a draw
//! only reads it.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::gate::Operation;
use alfonso_core::panes::quick_sessions::{
    AppliedChoices, ChoiceCandidate, ChoiceSlot, DraftChoice, DraftId, OpenDraftId, OwnerKey,
    RefusalTarget, Revision, SaveDraft, SaveOutcome, SavePress, SaveTicket, Sessions,
};
use alfonso_core::wire::call_options;
use alfonso_core::wire::conn::{CancelWrite, Write};
use alfonso_core::wire::quick_sessions::driver::PersonaStatus;
use alfonso_core::wire::quick_sessions::{RefusalCode, SlotState};
use rune::Tx;
use subc_client_rs::CallError;

use super::area::{self, Showing, showing};
use super::forms::reads::same_route;
use super::forms::{self, title_of};
use super::readiness::ready_for;
use super::{App, Binding, Host, Shown, Which};
use crate::dialog::Dialog;
use crate::state::WindowId;

pub(crate) mod replace;

use replace::{Making, Return, Returning, Way};

/// The input gate's name for Save, and its key.
pub(crate) const SAVE: &str = "quick-personas-save";

/// Why a persona can't be offered on a computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// It is not installed there.
    Missing,
    /// It can't be used in a quick session there.
    Unfit,
}

/// One of the three as the sheet shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// The persona's exact selector.
    pub(crate) selector: String,
    pub(crate) title: String,
    /// What it is for, in its computer's words.
    pub(crate) about: String,
    pub(crate) problem: Option<Problem>,
    /// The persona saved here from elsewhere in the meantime, by its title,
    /// while the person has yet to choose which one stays.
    pub(crate) changed_to: Option<String>,
    /// The saved persona it would replace, by its title.
    pub(crate) replaces: Option<String>,
}

impl Row {
    fn of_slot(slot: &ChoiceSlot) -> Self {
        Self {
            selector: slot.slot.persona.clone(),
            title: forms::title(slot),
            about: slot.slot.description.clone(),
            problem: (!slot.is_sendable()).then(|| {
                if slot.slot.state == SlotState::NotInstalled {
                    Problem::Missing
                } else {
                    Problem::Unfit
                }
            }),
            changed_to: None,
            replaces: None,
        }
    }

    fn of_candidate(candidate: &ChoiceCandidate) -> Self {
        let persona = &candidate.candidate;
        Self {
            selector: persona.persona.clone(),
            title: title_of(&persona.title, &persona.persona),
            about: persona.description.clone(),
            problem: (!candidate.is_pickable()).then_some(Problem::Unfit),
            changed_to: None,
            replaces: None,
        }
    }

    /// A persona known only by its selector and title.
    fn bare(selector: &str, title: String) -> Self {
        Self {
            selector: selector.to_owned(),
            title,
            about: String::new(),
            problem: None,
            changed_to: None,
            replaces: None,
        }
    }
}

/// What a position of the draft shows, to put back in an editor of a later
/// read.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    selector: String,
    title: String,
    about: String,
    /// Whether the person left the position as the computer has it, rather
    /// than choosing this persona for it.
    untouched: bool,
}

/// Why a position waits for the person to choose there. Save waits with it,
/// and nothing stands in for what it showed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Why {
    /// The computer no longer offers the persona chosen.
    Gone(Problem),
    /// The person left the position as it was, and persona `to` was saved
    /// there from elsewhere while the person was in the persona editor.
    Changed { to: String },
}

/// A position that waits, and the persona it shows meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    kept: Kept,
    why: Why,
}

impl Waiting {
    fn row(&self) -> Row {
        let row = Row::bare(&self.kept.selector, self.kept.title.clone());
        match &self.why {
            Why::Gone(problem) => Row {
                problem: Some(*problem),
                ..row
            },
            Why::Changed { to } => Row {
                changed_to: Some(to.clone()),
                ..row
            },
        }
    }
}

/// Puts `kept` back at position `at` of `draft`, a new editor on `choices`,
/// or gives why the position waits. One the person left alone follows what
/// the computer holds there now; where a change must not pass unseen
/// (`strict`) it stays only if that is still the same persona.
fn put_back(
    kept: Kept,
    at: usize,
    strict: bool,
    draft: &mut SaveDraft,
    choices: &AppliedChoices,
) -> Option<Waiting> {
    let why = if kept.untouched {
        let now = &choices.slots()[at];
        if !strict || now.slot.persona == kept.selector {
            return None;
        }
        Why::Changed {
            to: forms::title(now),
        }
    } else {
        match listed(choices, &kept.selector) {
            Some(candidate)
                if candidate.is_pickable() && draft.choose(at, &candidate.candidate) =>
            {
                return None;
            }
            Some(_) => Why::Gone(Problem::Unfit),
            None => Why::Gone(Problem::Missing),
        }
    };
    Some(Waiting { kept, why })
}

/// What became of the last press on Save, until the person changes the draft
/// or presses again.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    NotSent,
    RefusedOne { persona: String, problem: Problem },
    Refused(Option<String>),
    Unconfirmed,
}

/// The one line the sheet says under the three.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// The computer can't be reached.
    Away,
    /// Its personas are being read again, after its link was lost or another
    /// window's save had no clear answer.
    Reading,
    /// They couldn't be read.
    Unread,
    /// Nothing says the computer holds the three as saved, and they are being
    /// read again.
    UnconfirmedReading,
    /// The same, and the three shown are the ones it has now.
    Unconfirmed,
    /// The same, and they couldn't be read.
    UnconfirmedUnread,
    /// Another window's save for this computer has no answer yet.
    Elsewhere,
    /// Two of the three are the same persona.
    Same,
    /// The save never reached the computer.
    NotSent,
    /// The computer refused the persona named `persona`.
    RefusedOne { persona: String, problem: Problem },
    /// The computer refused the three, in its own words if it gave any.
    Refused(Option<String>),
}

/// How far the choices of a sheet's computer were read on its link now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    /// They are what that computer has, as far as anyone knows.
    Current,
    Underway,
    Failed,
}

/// A draft of the three as core reviewed it.
struct Review {
    /// Names this review to the button drawn for it, so a press on one drawn
    /// for an earlier review sends nothing.
    number: u64,
    press: SavePress,
    /// The link it was reviewed on.
    route: Binding,
}

/// What a review of the draft depends on. While none of it changes, the
/// review stands.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Basis {
    edits: u64,
    link: Option<u64>,
    choices: Option<Revision>,
    elsewhere: bool,
    saving: bool,
}

/// How a sheet's computer stands in one pass.
struct Now {
    route: Option<Binding>,
    read: Read,
    /// Whether another sheet's save for that computer has no answer yet.
    elsewhere: bool,
    making: Making,
}

/// A window's sheet for changing one computer's three personas.
pub struct Sheet {
    /// The form it was opened from, and the computer that form is on.
    pub(crate) form: OpenDraftId,
    pub(crate) owner: OwnerKey,
    draft: SaveDraft,
    /// The three saved ones the draft was made from.
    saved: [Row; 3],
    /// The positions that wait for the person to choose there again.
    waiting: [Option<Waiting>; 3],
    rows: [Row; 3],
    /// What the sheet held as the person went to the persona editor, until
    /// the personas are read again after it.
    returning: Option<Returning>,
    /// The position a persona is being chosen for, while the sheet shows the
    /// list of what can stand there in place of the three.
    replacing: Option<usize>,
    /// That list, as last read.
    offers: Rc<Vec<Row>>,
    /// Whether the computer is there and the choices held are what it has
    /// now, as far as anyone knows, so that the list may be chosen from.
    current: bool,
    /// Whether a persona can be made for this computer from here.
    making: Making,
    /// The way to the persona editor whose control gets the keyboard in the
    /// window's next frame.
    focus: Option<Way>,
    /// Raised by every change the person makes to the draft.
    edits: u64,
    basis: Option<Basis>,
    review: Option<Review>,
    /// Whether this sheet's save has no answer yet.
    saving: bool,
    /// Whether the computer took the three as reviewed, which closes the
    /// sheet in its window's next frame.
    done: bool,
    /// Whether the next read replaces the draft whole, with nothing the
    /// person chose put back: the save may have changed the three.
    replaced: bool,
    outcome: Option<Outcome>,
    line: Option<Line>,
}

impl Sheet {
    fn new(form: OpenDraftId, draft: SaveDraft, choices: &AppliedChoices) -> Self {
        let saved = choices.slots().each_ref().map(Row::of_slot);
        Self {
            form,
            owner: draft.owner().clone(),
            draft,
            rows: saved.clone(),
            saved,
            waiting: [None, None, None],
            returning: None,
            replacing: None,
            offers: Rc::default(),
            current: false,
            making: Making::Nowhere,
            focus: None,
            edits: 0,
            basis: None,
            review: None,
            saving: false,
            done: false,
            replaced: false,
            outcome: None,
            line: None,
        }
    }

    pub(crate) fn rows(&self) -> &[Row; 3] {
        &self.rows
    }

    pub(crate) fn line(&self) -> Option<&Line> {
        self.line.as_ref()
    }

    pub(crate) fn saving(&self) -> bool {
        self.saving || self.done
    }

    /// The review a press on Save now would use, if Save may be pressed.
    pub(crate) fn review(&self) -> Option<u64> {
        self.review.as_ref().map(|review| review.number)
    }

    /// Whether the draft can be changed: not while it is being saved, nor
    /// while the next read replaces it whole or says what of it still stands.
    pub(crate) fn editable(&self) -> bool {
        !self.saving() && !self.replaced && self.returning.is_none()
    }

    /// Whether the person chose other personas and no save of them went out.
    pub(crate) fn holds_changes(&self) -> bool {
        self.editable() && self.differs()
    }

    /// Whether the three differ from the saved ones.
    fn differs(&self) -> bool {
        self.rows.iter().any(|row| row.replaces.is_some())
    }

    fn same_twice(&self) -> bool {
        let [a, b, c] = self.rows.each_ref().map(|row| &row.selector);
        a == b || a == c || b == c
    }

    /// Works the rows, and the list of what can replace one, out again from
    /// the draft and `choices`.
    fn redraw(&mut self, choices: Option<&AppliedChoices>) {
        self.rows = [0, 1, 2].map(|at| {
            if let Some(back) = &self.returning {
                return back.row(at);
            }
            let mut row = match (&self.waiting[at], self.draft.slot(at)) {
                (Some(waiting), _) => waiting.row(),
                (None, Some(DraftChoice::Chosen(selector))) => choices
                    .and_then(|choices| listed(choices, selector))
                    .map_or_else(
                        || Row {
                            problem: Some(Problem::Missing),
                            ..Row::bare(selector, title_of("", selector))
                        },
                        Row::of_candidate,
                    ),
                (None, Some(DraftChoice::Configured(from))) => self.saved[from].clone(),
                (None, None) => self.saved[at].clone(),
            };
            let was = &self.saved[at];
            // A changed position says instead what it was changed to.
            row.replaces = (row.changed_to.is_none() && row.selector != was.selector)
                .then(|| was.title.clone());
            row
        });
        self.offers = Rc::new(match (self.replacing, choices) {
            (Some(at), Some(choices)) => self.offered_at(at, choices),
            _ => Vec::new(),
        });
    }

    /// The person changed the draft: what the last press came to speaks of
    /// another one.
    fn edited(&mut self, choices: Option<&AppliedChoices>) {
        self.edits += 1;
        self.basis = None;
        self.review = None;
        self.outcome = None;
        self.redraw(choices);
    }

    /// What position `at` shows, to put back in a later editor.
    fn kept(&self, at: usize) -> Kept {
        match &self.waiting[at] {
            Some(waiting) => waiting.kept.clone(),
            None => Kept {
                selector: self.rows[at].selector.clone(),
                title: self.rows[at].title.clone(),
                about: self.rows[at].about.clone(),
                untouched: matches!(self.draft.slot(at), Some(DraftChoice::Configured(_))),
            },
        }
    }

    /// Starts a new editor on the choices as last read. The personas the
    /// person chose go back in it, each only by its exact selector and only
    /// where the computer still offers it, unless the read replaces the draft
    /// whole. A position the person left alone shows what it holds now,
    /// except after the persona editor, and where it was marked as changed
    /// then: there the person must have seen the change.
    fn restart(&mut self, engine: &mut Sessions) {
        let Some(mut draft) = engine.edit_personas(&self.owner) else {
            return;
        };
        let Some(choices) = engine.persona_choices(&self.owner) else {
            return;
        };
        let back = self.returning.take();
        self.waiting = [0, 1, 2].map(|at| {
            if self.replaced {
                return None;
            }
            let marked = matches!(
                self.waiting[at],
                Some(Waiting {
                    why: Why::Changed { .. },
                    ..
                })
            );
            let (kept, strict) = match &back {
                Some(back) => (back.kept[at].clone(), true),
                None => (self.kept(at), marked),
            };
            put_back(kept, at, strict, &mut draft, choices)
        });
        self.draft = draft;
        self.replaced = false;
        self.basis = None;
        self.saved = choices.slots().each_ref().map(Row::of_slot);
        self.redraw(Some(choices));
    }

    /// Brings the sheet to how its computer stands `now`: starts again on
    /// choices read since, says what there is to say, and has core review the
    /// draft anew where anything a review rests on changed. Returns whether
    /// anything it shows changed.
    fn follow(&mut self, engine: &mut Sessions, last_review: &mut u64, now: &Now) -> bool {
        let read = engine
            .persona_choices(&self.owner)
            .filter(|choices| choices.is_verified())
            .map(AppliedChoices::revision);
        let mut changed = false;
        let current = now.read == Read::Current;
        if !self.saving()
            && current
            && read.is_some_and(|read| read != self.draft.base() || self.returning.is_some())
        {
            self.restart(engine);
            changed = true;
        }
        let shown = (current && now.route.is_some(), now.making);
        if (self.current, self.making) != shown {
            (self.current, self.making) = shown;
            changed = true;
        }
        let line = self.says(now);
        if self.line != line {
            self.line = line;
            changed = true;
        }
        let basis = Basis {
            edits: self.edits,
            link: now.route.as_ref().map(|route| route.generation),
            choices: read,
            elsewhere: now.elsewhere,
            saving: self.saving(),
        };
        if self.basis.as_ref() != Some(&basis) {
            self.basis = Some(basis);
            changed |= self.review.take().is_some();
            let whole = self.waiting.iter().all(Option::is_none);
            if let Some(route) = &now.route
                && whole
                && self.editable()
                && self.differs()
                && let Ok(press) = engine.review_personas(&mut self.draft)
            {
                *last_review += 1;
                self.review = Some(Review {
                    number: *last_review,
                    press,
                    route: route.clone(),
                });
                changed = true;
            }
        }
        changed
    }

    /// The line under the three: first what keeps Save from being pressed,
    /// then what became of the last press.
    fn says(&self, now: &Now) -> Option<Line> {
        if self.saving() {
            return None;
        }
        let unconfirmed = self.outcome == Some(Outcome::Unconfirmed);
        if now.route.is_none() {
            return Some(Line::Away);
        }
        match (now.read, unconfirmed) {
            (Read::Underway, true) => return Some(Line::UnconfirmedReading),
            (Read::Underway, false) => return Some(Line::Reading),
            (Read::Failed, true) => return Some(Line::UnconfirmedUnread),
            (Read::Failed, false) => return Some(Line::Unread),
            (Read::Current, _) => {}
        }
        if now.elsewhere {
            return Some(Line::Elsewhere);
        }
        if self.same_twice() {
            return Some(Line::Same);
        }
        Some(match self.outcome.clone()? {
            Outcome::NotSent => Line::NotSent,
            Outcome::RefusedOne { persona, problem } => Line::RefusedOne { persona, problem },
            Outcome::Refused(said) => Line::Refused(said),
            Outcome::Unconfirmed => Line::Unconfirmed,
        })
    }
}

/// The candidate with exactly the selector `selector` in `choices`.
fn listed<'a>(choices: &'a AppliedChoices, selector: &str) -> Option<&'a ChoiceCandidate> {
    choices
        .candidates()
        .iter()
        .find(|candidate| candidate.candidate.persona == selector)
}

/// A save on its way to its computer.
struct Out {
    draft: DraftId,
    route: Binding,
    cancel: Arc<CancelWrite>,
}

struct Answer {
    ticket: SaveTicket,
    result: Result<Vec<u8>, CallError>,
}

/// The saves of every window.
#[derive(Default)]
pub(crate) struct Saves {
    last_review: u64,
    /// The one save each computer has not answered yet.
    out: BTreeMap<OwnerKey, Out>,
    /// Answers waiting for the pass, which first hands core the links as
    /// they stand now.
    answers: Vec<Answer>,
    /// Windows whose sheet changed, to draw again in their own frame.
    redraw: BTreeSet<u64>,
    /// What each window's sheet held as its person went to the persona
    /// editor, by window number, until that editor closes.
    returns: BTreeMap<u64, Return>,
    /// Windows whose persona editor closed over something else than the form
    /// it was reached from, which has the keyboard next.
    adrift: BTreeSet<u64>,
}

impl Saves {
    /// Window `window` closed, and its sheet or its persona editor with it. A
    /// save it sent goes on.
    pub(super) fn window_closed(&mut self, window: u64) {
        self.redraw.remove(&window);
        self.returns.remove(&window);
        self.adrift.remove(&window);
    }
}

/// `dialog`'s sheet, if it is one.
pub(crate) fn opened(dialog: &Dialog) -> Option<&Sheet> {
    match dialog {
        Dialog::QuickPersonas(sheet) => Some(sheet),
        _ => None,
    }
}

/// The sheet open over window `which`, also under another dialog, where a
/// save's answer still lands in it.
fn sheet(s: &App, which: impl Which) -> Option<&Sheet> {
    s.windows.get(which).peek_dialog(is_sheet).and_then(opened)
}

fn is_sheet(dialog: &Dialog) -> bool {
    opened(dialog).is_some()
}

/// Runs `edit` on window `window`'s sheet, with core and the last number
/// given to a review. The window draws again where `edit` says that anything
/// the sheet shows changed, which is returned.
fn change(
    s: &mut App,
    window: WindowId,
    edit: impl FnOnce(&mut Sheet, &mut Sessions, &mut u64) -> bool,
) -> bool {
    let number = s.windows.number(window);
    let Host { engine, saves, .. } = &mut s.data.quick_sessions;
    let held = s.windows.get_mut(window);
    let changed = held.change_dialog(is_sheet, |dialog| match dialog {
        Dialog::QuickPersonas(sheet) => edit(sheet, engine, &mut saves.last_review),
        _ => false,
    });
    if changed {
        saves.redraw.insert(number);
    }
    changed
}

/// Every window with a sheet open.
fn sheets(s: &App) -> Vec<WindowId> {
    let mut windows = s.windows.ids();
    windows.retain(|&window| sheet(s, window).is_some());
    windows
}

/// The window whose sheet holds draft `draft`, if one still does.
fn holding(s: &App, draft: DraftId) -> Option<WindowId> {
    sheets(s)
        .into_iter()
        .find(|&window| sheet(s, window).is_some_and(|sheet| sheet.draft.id() == draft))
}

/// Whether window `which` still shows the form `sheet` was opened from, on
/// the same computer.
fn stands(s: &App, which: impl Which, sheet: &Sheet) -> bool {
    shows(s, which, sheet.form, &sheet.owner)
}

/// Whether window `which` shows form `form` on computer `owner`.
fn shows(s: &App, which: impl Which, form: OpenDraftId, owner: &OwnerKey) -> bool {
    showing(s, which) == Some(Showing::Form(form))
        && forms::form(s, form).is_some_and(|form| form.picks().owner.as_ref() == Some(owner))
}

/// Whether the personas of the computer form `id` is on may be changed: that
/// computer is ready for quick sessions, and has given its three.
pub(crate) fn offered(s: &App, id: OpenDraftId) -> bool {
    forms::form(s, id)
        .and_then(|form| form.picks().owner.as_ref())
        .is_some_and(|owner| {
            ready_for(s, owner).is_some()
                && s.data
                    .quick_sessions
                    .engine
                    .persona_choices(owner)
                    .is_some()
        })
}

/// Opens the sheet for the computer form `id` is on, over the window `tx`
/// runs in, while that window shows the form. Nothing is sent.
pub(crate) fn open(s: &mut App, id: OpenDraftId, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if showing(s, which) != Some(Showing::Form(id)) || !offered(s, id) {
        return;
    }
    let Some(owner) = forms::form(s, id).and_then(|form| form.picks().owner.clone()) else {
        return;
    };
    let engine = &mut s.data.quick_sessions.engine;
    let Some(draft) = engine.edit_personas(&owner) else {
        return;
    };
    let Some(choices) = engine.persona_choices(&owner) else {
        return;
    };
    let sheet = Sheet::new(id, draft, choices);
    s.open_dialog(which, Dialog::QuickPersonas(Box::new(sheet)));
    sync(s);
    tx.instant();
}

/// Puts the persona with exactly the selector `selector` at `position` (0 to
/// 2) of window `which`'s draft, in place of what stands there: one its
/// computer lists and lets quick sessions use. Nothing is sent. Returns
/// whether it was put there.
pub(crate) fn choose(s: &mut App, which: impl Which, position: usize, selector: &str) -> bool {
    let window = s.windows.id_of(which);
    let chosen = change(s, window, |sheet, engine, _| {
        let choices = engine
            .persona_choices(&sheet.owner)
            .filter(|choices| choices.is_verified() && choices.revision() == sheet.draft.base());
        let Some(candidate) = choices
            .and_then(|choices| listed(choices, selector))
            .filter(|candidate| candidate.is_pickable() && sheet.editable())
        else {
            return false;
        };
        if !sheet.draft.choose(position, &candidate.candidate) {
            return false;
        }
        sheet.waiting[position] = None;
        sheet.edited(choices);
        true
    });
    if chosen {
        sync(s);
    }
    chosen
}

/// Puts the three starters in the draft of the sheet in the window `tx` runs
/// in, in their order, as if the person had chosen each. Nothing is sent.
pub(crate) fn restore_starters(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let restored = change(s, window, |sheet, engine, _| {
        if !sheet.editable() {
            return false;
        }
        sheet.draft.restore_starters();
        sheet.waiting = [None, None, None];
        sheet.edited(engine.persona_choices(&sheet.owner));
        true
    });
    if restored {
        sync(s);
        tx.instant();
    }
}

/// What a press on Save authorises: storing exactly the three reviewed, each
/// at the version reviewed, on exactly this computer.
pub(crate) fn operation(owner: &OwnerKey, press: &SavePress) -> Operation {
    let three = press
        .reviewed()
        .each_ref()
        .map(|persona| (&persona.persona, &persona.version));
    Operation {
        kind: "session.set_personas",
        target: format!("quick-personas:{:?}", owner.as_str()),
        choice: format!("{three:?}"),
    }
}

/// A press on Save in the sheet over the window `tx` runs in, drawn for
/// review `review`. It passes the input gate once and hands off one
/// `session.set_personas` over the very link that was reviewed. Returns
/// whether it went.
pub(crate) fn press(s: &mut App, review: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(held) = sheet(s, window)
        .filter(|sheet| stands(s, window, sheet) && sheet.replacing.is_none())
        .and_then(|sheet| sheet.review.as_ref())
        .filter(|held| held.number == review)
    else {
        return false;
    };
    let owner = held.route.owner.clone();
    let same_link = ready_for(s, &owner).is_some_and(|now| same_route(now.binding, &held.route));
    let operation = operation(&owner, &held.press);
    if !same_link || s.live.is_none() || !s.allows(SAVE, &operation, tx) {
        return false;
    }
    let mut pressed = None;
    change(s, window, |sheet, engine, _| {
        // Whether it goes or not, what stood before the press is reviewed
        // anew.
        sheet.basis = None;
        if let Some(reviewed) = sheet.review.take()
            && let Ok((ticket, request)) = engine.press_personas(&mut sheet.draft, &reviewed.press)
        {
            sheet.saving = true;
            sheet.outcome = None;
            pressed = Some((ticket, request, reviewed.route));
        }
        true
    });
    let Some((ticket, request, route)) = pressed else {
        s.wake_for_poll();
        return false;
    };
    let cancel = Arc::<CancelWrite>::default();
    s.data.quick_sessions.saves.out.insert(
        owner,
        Out {
            draft: ticket.draft(),
            route: route.clone(),
            cancel: cancel.clone(),
        },
    );
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let write = Write::new(route.conn, cancel);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = write
            .call(request.op(), request.params(), call_options())
            .await;
        out.change(move |data| {
            data.quick_sessions
                .saves
                .answers
                .push(Answer { ticket, result });
        });
    });
    sync(s);
    tx.instant();
    true
}

/// Reads the personas of the computer of the sheet over the window `tx` runs
/// in again, after a read of them failed. Nothing is written.
pub(crate) fn read_again(s: &mut App, tx: &mut Tx) {
    let Some(owner) = sheet(s, tx.window_key()).map(|sheet| sheet.owner.clone()) else {
        return;
    };
    s.data.quick_sessions.refresh.insert(owner);
    sync(s);
    // The driver sends the read from the poll.
    s.wake_for_poll();
}

/// What a save came to, for the sheet it was pressed in.
enum End {
    /// The computer holds the three as reviewed.
    Saved,
    /// It holds the three it had.
    Said(Outcome),
    /// Nobody can tell which it holds.
    Unconfirmed,
}

/// What a refusal of code `code` with `target` says of the draft shown as
/// `rows`, or what the computer `said` of another reason.
fn refused(
    code: &RefusalCode,
    target: RefusalTarget,
    said: Option<String>,
    rows: &[Row; 3],
) -> Outcome {
    let one = match target {
        RefusalTarget::Slot(at) => rows.get(usize::from(at)),
        RefusalTarget::WholeDraft | RefusalTarget::MalformedDetail => None,
    };
    match one {
        Some(row) => Outcome::RefusedOne {
            persona: row.title.clone(),
            problem: if *code == RefusalCode::PersonaNotInstalled {
                Problem::Missing
            } else {
                Problem::Unfit
            },
        },
        None => Outcome::Refused(said.filter(|said| !said.trim().is_empty())),
    }
}

/// Hands core each save's answer, in the order they came, and tells the
/// sheet each was pressed in, if it is still open. Returns whether any
/// settled something.
fn answered(s: &mut App) -> bool {
    let mut settled = false;
    for Answer { ticket, result } in std::mem::take(&mut s.data.quick_sessions.saves.answers) {
        let host = &mut s.data.quick_sessions;
        let (owner, draft) = (ticket.owner().clone(), ticket.draft());
        // Core keeps a refusal's code, not the sentence that came with it.
        let said = match &result {
            Err(CallError::Module(refusal)) => Some(refusal.message.clone()),
            _ => None,
        };
        let outcome = host
            .engine
            .save_personas_reply(&ticket, result.as_ref().map(Vec::as_slice));
        let awaited = host
            .saves
            .out
            .get(&owner)
            .is_some_and(|out| out.draft == draft);
        if awaited {
            host.saves.out.remove(&owner);
        } else if outcome.is_none() {
            // Its link was replaced since, and its sheet has heard so.
            continue;
        }
        settled = true;
        let end = match outcome {
            Some(SaveOutcome::Verified) => {
                replace::saved_meanwhile(s, &owner);
                End::Saved
            }
            Some(SaveOutcome::NotSent) => End::Said(Outcome::NotSent),
            Some(SaveOutcome::Refused { refusal, target }) => {
                let Some(rows) = holding(s, draft)
                    .and_then(|window| sheet(s, window))
                    .map(|sheet| &sheet.rows)
                else {
                    continue;
                };
                End::Said(refused(&refusal.code, target, said, rows))
            }
            Some(
                SaveOutcome::OtherTriple
                | SaveOutcome::ChangedOnSave
                | SaveOutcome::CandidatesChanged
                | SaveOutcome::Ambiguous
                | SaveOutcome::Malformed,
            )
            | None => {
                s.data.quick_sessions.refresh.insert(owner);
                End::Unconfirmed
            }
        };
        tell(s, draft, end);
        // The read this asks for is sent, and a sheet that is done closes,
        // in a later frame.
        s.wake_for_poll();
    }
    settled
}

/// Tells the sheet whose draft is `draft` what its save came to, if a window
/// still has it open.
fn tell(s: &mut App, draft: DraftId, end: End) {
    let Some(window) = holding(s, draft) else {
        return;
    };
    change(s, window, |sheet, _, _| {
        sheet.saving = false;
        match end {
            End::Saved => sheet.done = true,
            End::Said(outcome) => sheet.outcome = Some(outcome),
            End::Unconfirmed => {
                sheet.outcome = Some(Outcome::Unconfirmed);
                sheet.replaced = true;
            }
        }
        true
    });
}

/// Keeps a save from leaving once its computer's link is not the one it was
/// pressed on any more. Once core works with another link, or none, it takes
/// no answer over the old one: whether that save arrived is not known.
fn withdraw(s: &mut App) -> bool {
    let host = &s.data.quick_sessions;
    let mut lost = Vec::new();
    for (owner, out) in &host.saves.out {
        let same = |route: &Binding| same_route(route, &out.route);
        if !ready_for(s, owner).is_some_and(|now| same(now.binding)) {
            out.cancel.cancel();
        }
        if !host.binding(owner).is_some_and(same) {
            lost.push((owner.clone(), out.draft));
        }
    }
    for (owner, draft) in &lost {
        s.data.quick_sessions.saves.out.remove(owner);
        tell(s, *draft, End::Unconfirmed);
    }
    !lost.is_empty()
}

/// The pass's part, once core has the links as they stand now: takes the
/// answers, then brings every open sheet to them. Returns whether anything a
/// window shows may have changed.
pub(super) fn poll(s: &mut App) -> bool {
    answered(s) | withdraw(s) | sync(s)
}

/// Brings every open sheet to how its computer stands now. Returns whether
/// any changed.
fn sync(s: &mut App) -> bool {
    let mut changed = false;
    for window in sheets(s) {
        let Some(sheet) = sheet(s, window) else {
            continue;
        };
        let host = &s.data.quick_sessions;
        let owner = &sheet.owner;
        let choices = host
            .engine
            .persona_choices(owner)
            .filter(|choices| choices.is_verified());
        let status = forms::personas(s, owner);
        let asked = host.refresh.contains(owner);
        let read = match choices {
            Some(choices)
                if sheet.returning.as_ref().is_none_or(|back| {
                    !asked && status == PersonaStatus::Ready && back.read_since(choices)
                }) =>
            {
                Read::Current
            }
            _ if status == PersonaStatus::Failed && !asked => Read::Failed,
            _ => Read::Underway,
        };
        let now = Now {
            route: ready_for(s, owner).map(|ready| ready.binding.clone()),
            read,
            making: replace::making(s, owner),
            elsewhere: host
                .saves
                .out
                .get(owner)
                .is_some_and(|out| out.draft != sheet.draft.id()),
        };
        changed |= change(s, window, |sheet, engine, last_review| {
            sheet.follow(engine, last_review, &now)
        });
    }
    changed
}

/// What gets the keyboard as `sheet` closes over the window it is in: the
/// button that opened it, or, while that takes no press, the message box of
/// its form.
pub(crate) fn return_focus(s: &App, sheet: &Sheet) -> String {
    if offered(s, sheet.form) {
        crate::rail::quick_form::CHANGE.to_owned()
    } else {
        crate::rail::quick_form::words_key(sheet.form)
    }
}

/// What the window `tx` runs in does of its sheet in its own frame: it closes
/// once its three were saved, and once the window no longer shows the form it
/// was opened from. Returns whether the window should draw again.
pub(super) fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let number = s.windows.number(window);
    let saves = &mut s.data.quick_sessions.saves;
    let changed = saves.redraw.remove(&number);
    let on_top = Shown::peek(&s.windows.get(window).dialog)
        .as_ref()
        .is_some_and(is_sheet);
    if !on_top && sheet(s, window).is_some() {
        // The dialog over the sheet keeps the keyboard. What is left to do
        // for the sheet is done once that dialog closed.
        return changed;
    }
    let saves = &mut s.data.quick_sessions.saves;
    if saves.adrift.remove(&number) {
        // The form itself, where it stands on another computer now.
        if let Some(Showing::Form(id)) = showing(s, window) {
            crate::ui::focus(tx, crate::rail::quick_form::words_key(id));
        }
        give_keyboard(s, window, tx);
    }
    replace::give_focus(s, window, tx);
    let Some(sheet) = sheet(s, window) else {
        return changed;
    };
    let stands = stands(s, window, sheet);
    if stands && !sheet.done {
        return changed;
    }
    crate::dialog::close_now(s, tx);
    if !stands {
        give_keyboard(s, window, tx);
    }
    true
}

/// The form went, as its session's chat took its place: that chat's rows take
/// the keyboard, since the control that opened the sheet is gone.
fn give_keyboard(s: &App, window: WindowId, tx: &mut Tx) {
    if let Some(visit) = area::visit(s, window) {
        crate::ui::focus(tx, crate::holder::pane_key(visit.chat_pane()));
    }
}
