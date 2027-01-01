//! The setup sheet: CortexKit's setup run from Settings on a computer that
//! already has CortexKit, over the app. Left, every part setup plans with
//! its state; right, the one thing setup needs now. Setup's words come
//! from its stream; every answer the sheet sends is a press the input gate
//! admitted, written once to setup's input.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::gate::Press;
use alfonso_core::hold::{TICK, Tick};
use alfonso_core::panes::setup::open_app::{self, Page};
use alfonso_core::panes::setup::program::Lacking;
use alfonso_core::panes::setup::{self as rules, Act, Checklist, Step, operation};
use alfonso_core::setup::Id;
use alfonso_core::setup::inputs::{Entry, Input};
use alfonso_core::setup::state::SetupState;
use rune::{Key, KeyEvent, Mods, Tx};

use super::{Dialog, SURFACE};
use crate::shared_clock;
use crate::shown::Shown;
use crate::source::setup::enrollment::resume;
use crate::source::setup::{Driver, Read, Recording, Start};
use crate::state::{App, Which, WindowId};
use crate::ui::secret_words::{SecretWords, field_key};

pub(super) mod draw;
pub(crate) mod enrollment;
mod safety;
pub(super) use draw::draw;
pub(crate) mod full;
pub(crate) mod getting_started_scenes;
#[cfg(any(feature = "tooling", test))]
pub(crate) mod operator_prompt_scenes;
pub(crate) mod program;
#[cfg(any(feature = "tooling", test))]
pub(crate) mod recovery_scenes;
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { dialogs: mod tests; }

/// The Stop setup button, which takes a hold.
const STOP_KEY: &str = "setup-stop";
/// How long the Copy button says "Copied", as elsewhere in the app.
const COPY_FEEDBACK: std::time::Duration = std::time::Duration::from_secs(2);
/// The recovery words' fields, numbered from 0.
const WORDS: &str = "setup-word";
/// What the keys of the open question's choices start with.
const CHOICE_PREFIX: &str = "setup-choice-";
pub(crate) const CONTINUE_ADDED: &str = "Continue…";

pub struct Opened {
    /// A recorded run a scene or a test plays in place of `ck`. Try again
    /// plays it again.
    recording: Option<Recording>,
    /// The choice the keyboard is on, for the question it belongs to.
    cursor: Option<(Id, usize)>,
    /// Once an offer leaves a question in the person's hands, moving focus
    /// out of it doesn't let the offer jump ahead of the answer.
    waits_for_question: Option<(u64, Id)>,
    /// The ticks on a checklist question, for the question they belong to.
    ticks: Option<(Id, Checklist)>,
    /// The recovery words as typed, for the request they answer.
    words: SecretWords,
    words_for: Option<Id>,
    /// The word field that has the keyboard: its last word may still be
    /// unfinished, so it isn't judged yet.
    typing: Option<usize>,
    /// The safety question whose list of every setting is open.
    every_setting: Option<Id>,
    hold: Option<Held>,
    /// Drawn as the whole window in place of the sheet: setup the welcome
    /// started, on a computer where CortexKit wasn't set up. It stays so
    /// until it closes, even once CortexKit answers part-way.
    full: bool,
    /// Whether it stood as the whole window when it was last drawn, also when
    /// it was opened as the sheet. The page for a copy Subconscious doesn't
    /// recognise goes by it ([`full::draw`]).
    drawn_whole: Cell<bool>,
    /// The path and line left by an Open the setup log press that failed.
    pub(crate) open_failure: crate::ui::open_failure::Slot,
    /// Following the part in progress down the parts list. No pane draws
    /// it, so it changes through a quiet borrow ([`follow_parts`]).
    follow: rules::Follow,
    /// The version of the setup run the following last looked at.
    followed_run: Option<u64>,
    /// On the model's clock, when the Copy button's "Copied" ends.
    copied_until: Option<f64>,
    /// Set by the parts list when the person scrolls it, until the next
    /// poll notes when that was.
    by_hand: Rc<Cell<bool>>,
    /// A sample page of restoring a vault on a replacement computer, drawn
    /// in place of setup's own step. Only scenes open one.
    #[cfg(any(feature = "tooling", test))]
    recovery: Option<Box<recovery_scenes::Sample>>,
}

impl Opened {
    /// Whether recovery words are typed that didn't go out.
    pub(super) fn holds_words(&self) -> bool {
        self.words.typed() > 0
    }
}

impl Opened {
    fn new(recording: Option<Recording>) -> Self {
        Self {
            recording,
            cursor: None,
            waits_for_question: None,
            ticks: None,
            words: SecretWords::default(),
            words_for: None,
            typing: None,
            every_setting: None,
            hold: None,
            full: false,
            drawn_whole: Cell::default(),
            open_failure: Default::default(),
            follow: rules::Follow::default(),
            followed_run: None,
            copied_until: None,
            by_hand: Rc::default(),
            #[cfg(any(feature = "tooling", test))]
            recovery: None,
        }
    }
}

/// A Stop setup press held down, until it runs its course or is let go.
struct Held {
    run: u64,
    number: u64,
    next: f64,
    until: f64,
    deadline_seen_at: Option<f64>,
    input: HoldInput,
    placed: Option<[f32; 4]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoldInput {
    Pointer,
    Return,
    Space,
    Escape,
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match Shown::peek(&s.windows.get(which).dialog) {
        Some(Dialog::Setup(opened)) => Some(opened),
        _ => None,
    }
}

/// The setup in the window `which` as [`opened`] finds it, also while the
/// window asks whether it may close: setup stays drawn beneath that question.
fn standing(s: &App, which: impl Which) -> Option<&Opened> {
    let window = s.windows.get(which);
    let dialog = match Shown::peek(&window.dialog).as_ref()? {
        Dialog::CloseAlfonso(_) => &Shown::peek(&window.covered_dialogs).last()?.0,
        dialog => dialog,
    };
    match dialog {
        Dialog::Setup(opened) => Some(opened),
        _ => None,
    }
}

fn active_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    if opened(s, which).is_some()
        && let Some(Dialog::Setup(opened)) = &mut *s.windows.get_mut(which).dialog
    {
        Some(opened)
    } else {
        None
    }
}

/// Whether `window` shows the sheet, also under another dialog.
fn shows_sheet(s: &App, window: WindowId) -> bool {
    let sheet = |dialog: &Dialog| matches!(dialog, Dialog::Setup(_));
    s.windows.find(window).is_some_and(|window| {
        Shown::peek(&window.dialog).as_ref().is_some_and(sheet)
            || Shown::peek(&window.covered_dialogs)
                .iter()
                .any(|(dialog, _)| sheet(dialog))
    })
}

/// The state the sheet draws: the run, or nothing yet.
pub(super) fn state(s: &App) -> &SetupState {
    static EMPTY: std::sync::OnceLock<SetupState> = std::sync::OnceLock::new();
    s.data.setup.as_ref().map_or_else(
        || EMPTY.get_or_init(SetupState::default),
        |read| &read.state,
    )
}

fn step(s: &App) -> Step<'_> {
    let failure = s.data.setup.as_ref().and_then(|read| read.start_failure());
    rules::operator_prompt::step_for(entry(s), state(s), failure)
}

pub(super) fn entry(s: &App) -> Entry {
    s.data
        .setup
        .as_ref()
        .map_or(Entry::RunAgain, |read| read.entry)
}

fn open_page<'a>(s: &'a App, step: &Step<'_>) -> Option<&'a Page> {
    if !s.run().is_setup() || *step != Step::Done {
        return None;
    }
    let read = s.data.setup.as_ref()?;
    read.way_to_open()?;
    Some(&read.open_app)
}

/// Whether setup has a question open that only this app can answer.
pub(crate) fn waits_for_an_answer(s: &App) -> bool {
    state(s).open().is_some()
}

/// Whether setup waits for its plan to be confirmed. Until then it has changed
/// nothing.
pub(crate) fn waits_with_its_plan(s: &App) -> bool {
    matches!(step(s), Step::Plan { .. })
}

/// Whether setup still goes on, waiting for an answer or not.
pub(crate) fn at_work(s: &App) -> bool {
    s.data.setup.is_some() && state(s).running()
}

/// The `ck` the setup shown needed and couldn't run, in the setup program,
/// whose page then has words and buttons of its own.
fn lacking(s: &App, step: &Step<'_>) -> Option<Lacking> {
    let read = s.data.setup.as_ref()?;
    rules::program::lacking(s.run().is_setup(), read.entry, step)
}

/// The foot of a page only the setup program has.
fn program_foot(s: &App, step: &Step<'_>) -> Option<rules::Foot> {
    open_page(s, step)
        .map(Page::foot)
        .or_else(|| lacking(s, step).map(Lacking::foot))
}

fn waiting_for_restart(s: &App) -> bool {
    s.data.setup.as_ref().is_some_and(Read::waiting_for_restart)
}

fn run_number(s: &App) -> Option<u64> {
    Shown::peek(&s.data.setup).as_ref().map(|read| read.run)
}

/// Settings' rows: starts setup from `entry`, once the input gate admits
/// the press on `control`, and opens the sheet. While a setup this app
/// started is still at work, the sheet opens over that one instead: one
/// setup runs at a time, and showing it again sends nothing.
pub(crate) fn start(s: &mut App, entry: Entry, control: &str, tx: &mut Tx) {
    open(s, entry, control, false, tx);
}

/// The welcome's Set up CortexKit: the same setup as Settings' Run setup
/// again, with the same operation for the gate, drawn as the whole window.
pub(crate) fn set_up(s: &mut App, control: &str, tx: &mut Tx) {
    start_full(s, Entry::RunAgain, control, tx);
}

/// Starts setup from `entry` as the whole window, from a page that stands
/// alone in it.
fn start_full(s: &mut App, entry: Entry, control: &str, tx: &mut Tx) {
    open(s, entry, control, true, tx);
}

fn open(s: &mut App, entry: Entry, control: &str, full: bool, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let focus = tx.focused().map(str::to_owned);
    if Driver::reopens_current(&s.data) {
        open_sheet(s, which, None, focus);
        crate::source::setup::enrollment::resume_review(s, which);
        // A sheet is a modal that takes the keyboard as it opens; the
        // whole window is no modal, so it is given the keyboard here.
        if full {
            show_full(s, which);
            crate::ui::focus(tx, SURFACE);
        }
        return;
    }
    if !s.allows(control, &operation::start(entry), tx) {
        return;
    }
    let recording = s.setup_recording.take();
    let now = shared_clock::now(s, tx).seconds();
    begin_setup(s, which, entry, recording, Some(now), focus);
    if full {
        show_full(s, which);
    }
    crate::ui::focus(tx, SURFACE);
}

/// Draws the setup open over the window `which` as the whole window.
pub(crate) fn show_full(s: &mut App, which: impl Which) {
    if let Some(opened) = active_mut(s, which)
        && !opened.full
    {
        opened.full = true;
    }
}

/// Whether the window `which` shows setup as the whole window, for the
/// welcome's own run of it.
pub(crate) fn full(s: &App, which: impl Which) -> bool {
    standing(s, which).is_some_and(|opened| opened.full)
}

/// Opens a scene's setup recording in place of a live run.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn begin(s: &mut App, which: impl Which, entry: Entry, recording: Option<Recording>) {
    let which = s.windows.id_of(which);
    begin_setup(s, which, entry, recording, None, None);
}

fn begin_setup(
    s: &mut App,
    which: crate::state::WindowId,
    entry: Entry,
    recording: Option<Recording>,
    pressed_at: Option<f64>,
    focus: Option<String>,
) {
    resume::cancel(s);
    let run = s.run();
    let start = Start {
        entry,
        parent_window: crate::source::doctor::agent::parent_window(s),
        recording,
    };
    let accepted = pressed_at
        .is_some_and(|now| Driver::wait_to_start(&mut s.data, start, which, now))
        || s.setup_run.start(&mut s.data, s.live.as_ref(), run, start);
    // A look-only window starts nothing and still shows the sheet.
    if accepted || run.own_window(|| ()).is_none() {
        open_sheet(s, which, recording, focus);
    }
}

fn open_sheet(s: &mut App, which: impl Which, recording: Option<Recording>, focus: Option<String>) {
    if opened(s, which).is_some() {
        if let Some(opened) = active_mut(s, which) {
            let (full, drawn_whole) = (opened.full, opened.drawn_whole.get());
            *opened = Opened::new(recording.or(opened.recording));
            opened.full = full;
            opened.drawn_whole.set(drawn_whole);
        }
        return;
    }
    let dialog = Dialog::Setup(Box::new(Opened::new(recording)));
    if s.windows.get(which).dialog.is_some() {
        // Covering rather than replacing keeps the dialog under the sheet
        // (and what the person typed into it) to give back on close.
        s.cover_with_reader(which, dialog, focus);
    } else {
        s.open_dialog(which, dialog);
    }
}

/// The sheet is closing: a held Stop lets go, and a run that has ended is
/// forgotten once no other window shows how it ended. One still at work goes
/// on; Settings shows it again. When the whole window showed setup, what the
/// window read of this computer before it may no longer hold, so the service
/// is read again. What setups left undone is read again whichever way setup
/// was shown.
pub(super) fn close(s: &mut App, which: impl Which) {
    let operator_prompt_run = s
        .data
        .setup
        .as_ref()
        .is_some_and(|read| read.entry == Entry::OperatorPrompt);
    let which_id = s.windows.id_of(which);
    let resumed = resumed_addition(s);
    if resumed && s.run().is_setup() {
        // The installed page opens Alfonso without an installer run. Dropping
        // this review does not un-add the computer; the next launch can read it.
        crate::source::setup::enrollment::close(s, which_id);
    } else {
        crate::source::setup::enrollment::close_setup(s, which_id);
    }
    Driver::cancel_restart(&mut s.data, which_id);
    if opened(s, which).is_some_and(|opened| opened.hold.is_some()) {
        s.windows.get_mut(which).holds.let_go();
    }
    if full(s, which) && !resumed {
        let finished = step(s) == Step::Done;
        let had_cortexkit = Shown::peek(&s.data.setup)
            .as_ref()
            .is_some_and(|read| read.entry == Entry::Alfonso);
        let run = s.run();
        s.service
            .after_setup(&mut s.data, run, finished, had_cortexkit);
    }
    let elsewhere =
        (s.windows.ids().into_iter()).any(|window| window != which_id && shows_sheet(s, window));
    if !elsewhere {
        s.setup_run.forget_ended(&mut s.data);
    }
    s.unfinished.again();
    if operator_prompt_run {
        // Read the service's state again for the window this sheet covered:
        // once it says this computer can ask, the old refusal goes with it.
        crate::ui::setup_offer::mark_for_recheck(s, which_id);
        // Completing the check can also enable Settings protection. Read its
        // actual state instead of asking the person to turn it on again.
        crate::source::settings_approval::read_again(&mut s.data);
        s.data.operator_prompt_after_refusal(true);
        s.wake_for_poll();
    }
}

/// Does what a button or key on the sheet does.
pub(super) fn act(s: &mut App, act: Act, control: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(run) = run_number(s) else {
        if act == Act::Close {
            super::close(s, tx);
        }
        return;
    };
    match act {
        Act::Answer(choice) => answer(s, choice, control, tx),
        Act::AnswerPicked => {
            let picked = match step(s) {
                Step::Question(question) => Some(current(s, which, question)),
                _ => None,
            };
            if let Some(picked) = picked {
                answer(s, Some(picked), control, tx);
            }
        }
        Act::SendTicked | Act::LeaveChecklist => {
            let Step::Checklist(question) = step(s) else {
                return;
            };
            let id = question.id.clone();
            let send = act == Act::SendTicked;
            let ticked = send.then(|| ticks(s, which, question).ticked());
            let label = if send {
                rules::CONTINUE.to_owned()
            } else {
                question.leave.clone().unwrap_or_default()
            };
            if !s.allows(control, &operation::answer(run, &id, &label), tx) {
                return;
            }
            s.setup_run.send(
                &mut s.data,
                Input::Choices {
                    id: &id,
                    choices: ticked.as_deref(),
                },
            );
            crate::ui::focus(tx, SURFACE);
        }
        Act::SendWords => give_words(s, run, true, control, tx),
        Act::SkipWords => {
            if opened(s, which).is_some_and(Opened::holds_words) {
                let foot = draw::foot_rules(s, which);
                let skip = foot.buttons.iter().find(|one| one.act == Act::SkipWords);
                if let Some(label) = skip.map(|one| draw::lasting(&one.label)) {
                    super::discard::ask_to_skip(s, label, tx);
                    return;
                }
            }
            give_words(s, run, false, control, tx);
        }
        // A screen reader's press can't be held: it stops at once, as a
        // completed hold does, once the gate admits it. The hold itself takes
        // the person's own press.
        Act::Stop => {
            if tx.assistive_press() && s.allows(STOP_KEY, &operation::stop(run), tx) {
                s.setup_run.send(&mut s.data, Input::Stop);
            }
        }
        Act::TryAgain => {
            let Some(entry) = Shown::peek(&s.data.setup).as_ref().map(|read| read.entry) else {
                return;
            };
            if Driver::reopens_current(&s.data) || !s.allows(control, &operation::start(entry), tx)
            {
                return;
            }
            let recording = opened(s, which).and_then(|opened| opened.recording);
            let focus = tx.focused().map(str::to_owned);
            let now = shared_clock::now(s, tx).seconds();
            begin_setup(s, which, entry, recording, Some(now), focus);
            let focus = if waiting_for_restart(s) {
                control
            } else {
                SURFACE
            };
            crate::ui::focus(tx, focus);
        }
        Act::Start(entry) => {
            if tx.key_repeat()
                || Driver::reopens_current(&s.data)
                || !s.allows(control, &operation::start(entry), tx)
            {
                return;
            }
            // Another setup than the one shown, so a scene's or a test's
            // recording of that one isn't played again for it.
            let recording = s.setup_recording.take();
            let focus = tx.focused().map(str::to_owned);
            let now = shared_clock::now(s, tx).seconds();
            begin_setup(s, which, entry, recording, Some(now), focus);
            crate::ui::focus(tx, SURFACE);
        }
        Act::OpenApp => {
            let Some(label) = open_page(s, &step(s)).and_then(Page::open_label) else {
                return;
            };
            if tx.key_repeat() || !s.allows(control, &open_app::operation(run, label), tx) {
                return;
            }
            let mode = s.run();
            if s.setup_run
                .start_open(&mut s.data, s.live.as_ref(), mode, which)
            {
                crate::ui::focus(tx, SURFACE);
            }
        }
        Act::OpenLog => open_log(s, tx),
        Act::CopyCommand => copy_admin_command(s, tx),
        Act::Close => {
            // Once CortexKit is set up, the setup program has nothing more
            // to do: closing its last page ends it.
            let done = s.run().is_setup() && step(s) == Step::Done;
            super::close(s, tx);
            if done {
                tx.quit();
            }
        }
    }
}

/// Setup goes on without the recovery words typed, which the person let go by
/// a press on `control`.
pub(super) fn skip_words(s: &mut App, control: &str, tx: &mut Tx) {
    if let Some(run) = run_number(s) {
        give_words(s, run, false, control, tx);
    }
}

/// Sends the recovery words typed, or with `send` false that there are none.
fn give_words(s: &mut App, run: u64, send: bool, control: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Step::Words(request) = step(s) else {
        return;
    };
    let id = request.id.clone();
    let count = request.word_count;
    if send && opened(s, which).is_none_or(|opened| opened.words.typed() != count) {
        return;
    }
    if !s.allows(control, &operation::words(run, &id, send), tx) {
        return;
    }
    let words = active_mut(s, which).map(|opened| {
        let words = opened.words.take();
        opened.words_for = None;
        words
    });
    s.setup_run.send(
        &mut s.data,
        Input::Words {
            id: &id,
            words: words.filter(|_| send),
        },
    );
    crate::ui::focus(tx, SURFACE);
}

fn answer(s: &mut App, choice: Option<usize>, control: &str, tx: &mut Tx) {
    let Some(run) = run_number(s) else { return };
    let (id, label, cancels) = match step(s) {
        Step::Plan { question, .. } => {
            let go = question.selected.unwrap_or(0);
            (
                question.id.clone(),
                choice_label(question, choice),
                choice != Some(go),
            )
        }
        Step::Question(question) | Step::Unanswerable(question) => {
            (question.id.clone(), choice_label(question, choice), false)
        }
        _ => return,
    };
    if !s.allows(control, &operation::answer(run, &id, &label), tx) {
        return;
    }
    s.setup_run
        .send(&mut s.data, Input::Answer { id: &id, choice });
    // Cancelling the plan changes nothing and takes one press: the sheet
    // goes, and setup ends by itself.
    if cancels {
        super::close(s, tx);
    } else {
        crate::ui::focus(tx, SURFACE);
    }
}

fn choice_label(question: &alfonso_core::setup::Question, choice: Option<usize>) -> String {
    match choice {
        Some(at) => question
            .choices
            .get(at)
            .map(|choice| choice.label.clone())
            .unwrap_or_default(),
        None => question.leave.clone().unwrap_or_default(),
    }
}

/// The choice the keyboard is on: the one moved to, or where setup starts it.
pub(super) fn current(
    s: &App,
    which: impl Which,
    question: &alfonso_core::setup::Question,
) -> usize {
    opened(s, which)
        .and_then(|opened| opened.cursor.as_ref())
        .filter(|(id, _)| *id == question.id)
        .map_or(question.selected.unwrap_or(0), |(_, at)| *at)
        .min(question.choices.len().saturating_sub(1))
}

pub(super) fn ticks(
    s: &App,
    which: impl Which,
    question: &alfonso_core::setup::Question,
) -> Checklist {
    opened(s, which)
        .and_then(|opened| opened.ticks.as_ref())
        .filter(|(id, _)| *id == question.id)
        .map_or_else(|| Checklist::new(question), |(_, ticks)| ticks.clone())
}

/// Moves the keyboard to choice `at` of the open question.
pub(super) fn pick(s: &mut App, at: usize, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let id = match step(s) {
        Step::Question(question) | Step::Checklist(question) => question.id.clone(),
        _ => return,
    };
    if let Some(opened) = active_mut(s, which)
        && opened.cursor.as_ref() != Some(&(id.clone(), at))
    {
        opened.cursor = Some((id, at));
    }
    crate::ui::focus(tx, draw::choice_key(at));
}

/// Marks choice `at` of the open question as the one the keyboard is on,
/// for a move the choices' own group made.
fn landed(s: &mut App, at: usize, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Step::Question(question) = step(s) else {
        return;
    };
    if current(s, which, question) == at {
        return;
    }
    let id = question.id.clone();
    if let Some(opened) = active_mut(s, which) {
        opened.cursor = Some((id, at));
    }
}

/// Opens or closes the list of every setting the chosen safety level writes.
/// The fold is the last thing on the page, so the list `key` it opens is
/// brought into sight: it would else open below the window's edge.
fn fold_every_setting(s: &mut App, key: &'static str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Step::Question(question) = step(s) else {
        return;
    };
    let id = question.id.clone();
    if let Some(opened) = active_mut(s, which) {
        let open = opened.every_setting.as_ref() != Some(&id);
        opened.every_setting = open.then_some(id);
        if open {
            tx.scroll_into_view_in(draw::STEP, key);
        }
    }
}

/// Ticks or unticks row `at` of the open checklist.
pub(super) fn toggle(s: &mut App, at: usize, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Step::Checklist(question) = step(s) else {
        return;
    };
    let id = question.id.clone();
    let mut ticks = ticks(s, which, question);
    let changed = ticks.toggle(question, at);
    if let Some(opened) = active_mut(s, which) {
        opened.cursor = Some((id.clone(), at));
        if changed {
            opened.ticks = Some((id, ticks));
        }
    }
    crate::ui::focus(tx, draw::choice_key(at));
}

/// Shows setup's log in the computer's own app for it. Opening a file the
/// person can read anyway changes nothing, so no press needs the gate; a
/// window a script drives opens nothing.
fn open_log(s: &mut App, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if let Some(path) = state(s).log_path().map(str::to_owned) {
        show_log(s, window, crate::ui::open_failure::Target::SetupLog, &path);
    }
}

/// Opens the log at `path` in the computer's own app for it, on a thread of
/// its own; if nothing can open it, the place that asked shows its path.
pub(super) fn show_log(
    s: &mut App,
    window: WindowId,
    target: crate::ui::open_failure::Target,
    path: &str,
) {
    crate::ui::open_failure::start(
        s,
        window,
        target,
        crate::ui::open_failure::Action::OpenFile,
        std::path::PathBuf::from(path),
        "setup: open the setup log",
    );
}

/// The sheet's own keys, before whatever holds the keyboard in it.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if opened(s, which).is_none() || ev.mods != Mods::default() {
        return false;
    }
    if enrollment::page_for(s, which, &step(s)).is_some() {
        return match ev.key {
            Key::Enter => enrollment::return_key(s, which, tx),
            Key::Escape => {
                if !tx.key_repeat() {
                    enrollment::back(s, which, tx);
                }
                true
            }
            Key::PageUp | Key::PageDown => {
                tx.scroll_page(
                    "setup-add-body",
                    if ev.key == Key::PageDown { 1 } else { -1 },
                );
                true
            }
            _ => false,
        };
    }
    let fields = opened(s, which).map_or(0, |opened| opened.words.len());
    let in_words = (0..fields).any(|at| tx.focus_within(&field_key(WORDS, at)));
    let foot = draw::foot_rules(s, which);
    let launch = open_page(s, &step(s));
    let whole = launch.is_some() || lacking(s, &step(s)).is_some();
    match &ev.key {
        Key::Escape => {
            if tx.key_repeat() {
                return true;
            }
            let (_, escape) = foot.escape;
            match escape {
                Act::Close if whole => {
                    act(s, Act::Close, SURFACE, tx);
                    true
                }
                Act::Close => false,
                Act::Stop => {
                    let press = s.key_press(tx);
                    down(s, HoldInput::Escape, press, tx);
                    true
                }
                other => {
                    act(s, other, SURFACE, tx);
                    true
                }
            }
        }
        Key::Up | Key::Down if !in_words => {
            let (question, count) = match step(s) {
                Step::Question(question) => (question, rules::radio_choices(question).len()),
                Step::Checklist(question) => (question, question.choices.len()),
                _ => return false,
            };
            if count == 0 {
                return false;
            }
            let at = current(s, which, question);
            let next = if ev.key == Key::Down {
                (at + 1).min(count - 1)
            } else {
                at.saturating_sub(1)
            };
            pick(s, next, tx);
            true
        }
        // The step can be longer than the window, and what it says under
        // the last control can be reached by no other key.
        Key::PageUp | Key::PageDown if !in_words => {
            tx.scroll_page(draw::STEP, if ev.key == Key::PageDown { 1 } else { -1 });
            true
        }
        // Skip stands before Continue, so Tab after the last word would reach
        // the button that throws all of them away, with Return as the next
        // key. Once every word is there, it goes on to Continue instead.
        Key::Tab
            if fields > 0
                && tx.focus_within(&field_key(WORDS, fields - 1))
                && draw::words_ready(s, which, &step(s)) =>
        {
            crate::ui::focus(tx, draw::button_key(&Act::SendWords));
            true
        }
        Key::Enter => {
            // Return still belongs to the open, even if Tab moved to Close.
            if launch == Some(&Page::Opening) {
                return true;
            }
            // A focused button takes its own Return. On a choice, Return
            // answers with it, as Continue does.
            let focused = tx.focused().unwrap_or(SURFACE);
            let on_choice = focused.starts_with(CHOICE_PREFIX);
            if focused != SURFACE && !in_words && !on_choice {
                return false;
            }
            if tx.key_repeat() {
                return true;
            }
            if foot.hints.iter().any(|(keys, _)| *keys == ["Return"])
                && let Some(main) = foot.buttons.last()
            {
                let control = draw::button_key(&main.act);
                act(s, main.act.clone(), control, tx);
                return true;
            }
            false
        }
        _ => false,
    }
}

pub(super) fn key_up(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let input = match &ev.key {
        Key::Escape => HoldInput::Escape,
        Key::Enter => HoldInput::Return,
        Key::Text(text) if text == " " => HoldInput::Space,
        _ => return false,
    };
    release(s, Some(input), tx)
}

/// Stop setup pressed down: the hold starts, and the gate authorizes the
/// stop that only the completed hold uses.
fn down(s: &mut App, input: HoldInput, press: Press, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(run) = run_number(s) else { return };
    if !matches!(step(s), Step::Starting | Step::Working | Step::Prompt(_))
        || opened(s, which).is_none_or(|opened| opened.hold.is_some())
    {
        return;
    }
    if !*s.windows.get(which).window_active || !tx.window_visible() {
        return;
    }
    let now = crate::gate::now(s);
    let stop = operation::stop(run);
    let window = s.windows.get_mut(which);
    let Some(number) = window.holds.start(
        STOP_KEY,
        stop.clone(),
        press,
        rules::STOP_HOLD,
        &mut window.gate,
        now,
    ) else {
        return;
    };
    #[cfg(test)]
    crate::gate::passed(stop);
    #[cfg(not(test))]
    drop(stop);
    if input != HoldInput::Pointer {
        crate::ui::focus(tx, STOP_KEY);
    }
    let placed = *s.windows.get(which).placed;
    let next = tx.clock() + TICK.as_secs_f64();
    let until = tx.clock() + rules::STOP_HOLD.as_secs_f64();
    if let Some(opened) = active_mut(s, which) {
        opened.hold = Some(Held {
            run,
            number,
            next,
            until,
            deadline_seen_at: None,
            input,
            placed,
        });
    }
    tx.wake_at(next);
    tx.instant();
}

fn release(s: &mut App, input: Option<HoldInput>, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if !opened(s, which)
        .and_then(|opened| opened.hold.as_ref())
        .is_some_and(|hold| input.is_none_or(|input| input == hold.input))
    {
        return false;
    }
    s.windows.get_mut(which).holds.let_go();
    if let Some(opened) = active_mut(s, which) {
        opened.hold = None;
    }
    tx.instant();
    true
}

fn poll_hold(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(hold) = opened(s, which).and_then(|opened| opened.hold.as_ref()) else {
        return false;
    };
    let now = tx.clock();
    let window = s.windows.get(which);
    if !*window.window_active
        || !tx.window_visible()
        || window.gate.looks_only()
        || *window.placed != hold.placed
        || (hold.input != HoldInput::Pointer && tx.focused() != Some(STOP_KEY))
        || run_number(s) != Some(hold.run)
        || !matches!(step(s), Step::Starting | Step::Working | Step::Prompt(_))
    {
        return release(s, None, tx);
    }
    if now < hold.next {
        return false;
    }
    let mut hold = active_mut(s, which).unwrap().hold.take().unwrap();
    if crate::state::wait_past_deadline(tx, hold.until, &mut hold.deadline_seen_at) {
        active_mut(s, which).unwrap().hold = Some(hold);
        return false;
    }
    let tick = TICK.as_secs_f64();
    while now >= hold.next {
        if now < hold.until && hold.next + tick / 2. >= hold.until {
            hold.next = hold.until;
            break;
        }
        match s.windows.get_mut(which).holds.tick(hold.number) {
            Tick::Running => hold.next = (hold.next + tick).min(hold.until),
            Tick::Finished(done) => {
                let at = crate::gate::now(s);
                if done.finish(&mut s.windows.get_mut(which).gate, at) {
                    s.setup_run.send(&mut s.data, Input::Stop);
                }
                return true;
            }
            Tick::Gone => return true,
        }
    }
    tx.wake_at(hold.next);
    active_mut(s, which).unwrap().hold = Some(hold);
    true
}

/// Copies the administrator's command for the `needs_administrator` page
/// to the clipboard. Only copies it: nothing here runs the command, and a
/// look-only window's gate refuses the clipboard write inside `copy_text_then`.
fn copy_admin_command(s: &mut App, tx: &mut Tx) {
    let command = match step(s) {
        Step::OperatorPromptLimited(part) => {
            rules::operator_prompt::needs_admin_command(part).map(str::to_owned)
        }
        _ => None,
    };
    let Some(command) = command else { return };
    crate::panes::document::outside::copy_text_then(
        s,
        command,
        tx,
        move |s, window, result, tx| {
            if result.is_err() {
                return;
            }
            let clock = shared_clock::now(s, tx);
            let until = clock.seconds() + COPY_FEEDBACK.as_secs_f64();
            if let Some(opened) = active_mut(s, window) {
                opened.copied_until = Some(until);
            }
            tx.wake_at(clock.wake(until));
        },
    );
}

/// Whether the sheet's Copy button shows "Copied" now.
fn copied_now(s: &App, which: WindowId) -> bool {
    opened(s, which).is_some_and(|opened| opened.copied_until.is_some())
}

fn may_offer_code(s: &mut App, which: WindowId, tx: &Tx) -> bool {
    let Some(opened) = opened(s, which) else {
        return false;
    };
    let Some(read) = Shown::peek(&s.data.setup) else {
        return false;
    };
    if read.enrollment.is_some()
        || read.state.add_computer != Some(alfonso_core::setup::AddComputerWay::Code)
    {
        return false;
    }
    let question = match step(s) {
        Step::Starting | Step::Working | Step::Done => return true,
        Step::Question(question) | Step::Checklist(question) | Step::Unanswerable(question) => {
            question
        }
        _ => return false,
    };
    let focused = tx.focused().is_some_and(|key| {
        key.starts_with(CHOICE_PREFIX)
            || draw::foot_rules(s, which)
                .buttons
                .iter()
                .any(|button| key == draw::button_key(&button.act))
    });
    let used = opened
        .cursor
        .as_ref()
        .is_some_and(|(id, _)| id == &question.id);
    let waiting = (read.run, question.id.clone());
    if opened.waits_for_question.as_ref() == Some(&waiting) {
        return false;
    }
    if focused || used {
        if let Some(opened) = active_mut(s, which) {
            opened.waits_for_question = Some(waiting);
        }
        return false;
    }
    true
}

fn resumed_addition(s: &App) -> bool {
    Shown::peek(&s.data.setup)
        .as_ref()
        .and_then(|read| read.enrollment.as_ref())
        .is_some_and(|session| session.flow.resumed_only())
}

pub(crate) fn open_added_computer(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(which).dialog.is_some() {
        return;
    }
    if Driver::reopens_current(&s.data) {
        if resumed_addition(s) {
            open_sheet(s, which, None, tx.focused().map(str::to_owned));
            crate::source::setup::enrollment::resume_review(s, which);
            show_full(s, which);
            crate::ui::focus(tx, SURFACE);
        }
    } else if resume::ask_for_review(s, which) {
        s.wake_for_poll();
    }
}

fn poll_resume(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    let standalone = s.run().is_setup();
    let before = crate::shown::write_stamp();
    let needed = !standalone && s.panes.computers.account.waits_for_setup_continue();
    resume::poll_status(s, needed);
    if program::can_resume(s, which) && !Driver::reopens_current(&s.data) {
        resume::startup(s, which);
    }
    if let Some(flow) = resume::take_review(s, which)
        && s.windows.get(which).dialog.is_none()
        && (!standalone || program::can_resume(s, which))
        && s.setup_run.show_resumed(&mut s.data, which, flow)
    {
        open_sheet(s, which, None, tx.focused().map(str::to_owned));
        show_full(s, which);
        crate::ui::focus(tx, SURFACE);
    }
    crate::shown::write_stamp() != before
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let mut changed = s.setup_run.take(&mut s.data);
    changed |= poll_resume(s, which, tx);
    let showing_setup = opened(s, which).is_some();
    let offer = may_offer_code(s, which, tx);
    changed |= crate::source::setup::enrollment::poll(s, which, showing_setup, offer, tx);
    if showing_setup
        && resumed_addition(s)
        && Shown::peek(&s.data.setup)
            .as_ref()
            .and_then(|read| read.enrollment.as_ref())
            .is_some_and(|session| {
                session.owner == which
                    && matches!(
                        session.flow.page(),
                        alfonso_core::add_computer::Page::Closed
                    )
            })
    {
        super::close(s, tx);
        return true;
    }
    if showing_setup {
        enrollment::announce(s, which, tx);
    }
    changed |= crate::ui::setup_offer::poll_recheck(s, tx);
    let run = s.run();
    if let Some(owner) = Driver::restart_owner(&s.data) {
        let before = crate::shown::write_stamp();
        let clock = shared_clock::now(s, tx);
        if !shows_sheet(s, owner) {
            Driver::cancel_restart(&mut s.data, owner);
        } else if let Some(deadline) =
            s.setup_run
                .poll_restart(&mut s.data, s.live.as_ref(), run, clock.seconds())
        {
            tx.wake_at(clock.wake(deadline));
        }
        changed |= crate::shown::write_stamp() != before;
    }
    if run.is_setup() {
        let shown = opened(s, which).is_some();
        let before = crate::shown::write_stamp();
        if s.setup_run.take_open(&mut s.data, which, shown) {
            tx.quit();
        }
        changed |= crate::shown::write_stamp() != before;
    }
    let step = step(s);
    let request = match step {
        Step::Words(request) if enrollment::page_for(s, which, &step).is_none() => {
            Some((request.id.clone(), request.word_count))
        }
        _ => None,
    };
    // Looked at before it is written: a write builds the sheet again.
    let held = opened(s, which).map(|opened| opened.words_for.clone());
    match (request, held) {
        (Some((id, count)), Some(held)) if held.as_ref() != Some(&id) => {
            if let Some(opened) = active_mut(s, which) {
                opened.words.ready(count);
                opened.words.clear();
                opened.words_for = Some(id);
                changed = true;
                // The first word typed goes into the first field.
                crate::ui::focus_when_shown(tx, field_key(WORDS, 0));
            }
        }
        (None, Some(Some(_))) => {
            if let Some(opened) = active_mut(s, which) {
                opened.words.clear();
                opened.words_for = None;
            }
        }
        _ => {}
    }
    // Expire "Copied" on the one wake that was scheduled for it.
    if let Some(until) = opened(s, which).and_then(|o| o.copied_until)
        && shared_clock::now(s, tx).seconds() >= until
    {
        if let Some(opened) = active_mut(s, which) {
            opened.copied_until = None;
        }
        changed = true;
    }
    changed |= poll_hold(s, tx);
    follow_parts(s, which, tx);
    changed
}

/// Keeps the row of the part setup is on in sight in the parts list each
/// time setup says something new, unless the person has scrolled the list
/// ([`rules::Follow`]). It changes nothing the sheet draws, so the sheet
/// isn't built again for it.
fn follow_parts(s: &mut App, which: WindowId, tx: &mut Tx) {
    let now = tx.clock();
    let version = Shown::version(&s.data.setup);
    let in_progress = rules::part_in_progress(state(s));
    let Some(Dialog::Setup(opened)) = Shown::quiet(&mut s.windows.get_mut(which).dialog) else {
        return;
    };
    if opened.by_hand.replace(false) {
        opened.follow.scrolled_by_hand(now);
    }
    if opened.followed_run.replace(version) == Some(version) {
        return;
    }
    if let Some(at) = opened.follow.next(in_progress, now) {
        tx.scroll_into_view_in(draw::PARTS_LIST, draw::part_key(at));
    }
}

/// The Stop button's pointer and keys, which start and end its hold.
pub(super) fn stop_down(s: &mut App, clicks: usize, tx: &mut Tx) {
    down(s, HoldInput::Pointer, Press::of_pointer(false, clicks), tx);
}

pub(super) fn stop_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let input = match &ev.key {
        Key::Enter => HoldInput::Return,
        Key::Text(text) if text == " " => HoldInput::Space,
        _ => return false,
    };
    if ev.mods == Mods::default() && !tx.key_repeat() {
        let press = s.press_kind(STOP_KEY, tx);
        down(s, input, press, tx);
    }
    true
}

pub(super) fn stop_up(s: &mut App, tx: &mut Tx) {
    release(s, Some(HoldInput::Pointer), tx);
}

pub(super) fn focus_lost(s: &mut App, tx: &mut Tx) {
    release(s, None, tx);
}

/// How far the held Stop has come, from 0 to 1.
pub(super) fn stop_progress(s: &App, which: impl Which) -> Option<f32> {
    s.windows.get(which).holds.progress(STOP_KEY)
}

/// The field for recovery word `at`, as its editor changes it; the spare
/// editor once the sheet has closed or let its words go
/// ([`App::editor_or_spare`]).
fn word_field(s: &mut App, which: impl Which, at: usize) -> &mut rune::TextEdit {
    s.editor_or_spare(|s| Some(active_mut(s, which)?.words.field(at)))
}

/// Word field `at` took the keyboard, or lost it.
fn typing_in(s: &mut App, which: impl Which, at: usize, on: bool) {
    let was = opened(s, which).and_then(|opened| opened.typing);
    let typing = if on {
        Some(at)
    } else {
        was.filter(|was| *was != at)
    };
    if was != typing
        && let Some(opened) = active_mut(s, which)
    {
        opened.typing = typing;
    }
}
