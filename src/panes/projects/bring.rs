//! The Bring files review, drawn in place of a project's page in the one
//! window and pane it was opened in, and the buttons on the page that open
//! one: "Bring files…", and "Refresh from …" for each pair the receiving
//! computer has brought files through before.
//!
//! A review is first laid out as a [`View`]: its words and its controls, in
//! the order they are drawn. The draw, Tab, Return and a pointer's press
//! all take the controls from it. A control that reads or writes is in it
//! only while the place's transfer controls offer it now
//! (`actions::transfer_controls`), so nothing that isn't drawn can be
//! pressed. The presses that only change which part of the review shows
//! ([`Press`]) read and send nothing.

use std::rc::Rc;

use crate::ui::action::{self, Size};
use alfonso_core::model;
use alfonso_core::panes::backup::size;
use alfonso_core::panes::project_transfer::{
    self as transfer, Choice, Class, End, Entry, Invalid, Kind, Place, RosterCheck, SourceState,
    State as Held, Stop, Write,
};
use alfonso_core::wire::project_files::{Changes, List, ProjectRun, RunFolder, SavedPair, Skip};
use rune::{Cursor, El, GrowthSpec, Tx, col, row};

use super::actions;
use super::computers::{Known, words};
use super::draw::{Tone, caption, heading, path_line};
use super::*;
use crate::icons;
use crate::shown::Shown;
use crate::source::project_files as files;
use crate::ui::icon;
use crate::ui::scale::{
    BRING_AWAY_GAP, BRING_COUNT, BRING_COUNT_STRONG, BRING_GAP, BRING_PATH, BRING_PLACE_PAD,
    BRING_TEXT, BRING_WARNING_PAD, CODE_SMALL, CONTROL_REGULAR, META, RADIUS_CARD, S2, S4, S6, S8,
    S10, S12, TEXT, TITLE,
};

/// The chevron beside From or To, which opens the list of folders.
const FROM: &str = "projects-button-bring-from";
const TO: &str = "projects-button-bring-to";
/// "Back up now…", which asks before a backup.
const BACK_UP: &str = "projects-button-bring-back-up";
/// Cancel in the list of folders or before a backup, and "Back to review".
const RETURN: &str = "projects-button-bring-return";
/// "Choose folder" in the list of folders.
const CHOOSE: &str = "projects-button-bring-choose";

/// The width of the From and To labels beside the computer and folder.
const PLACE_LABEL: f32 = 37.;
/// The side of the tick beside the folder picked in the list of folders.
const MARK: f32 = 16.;
/// The side of a folder's mark in the list of folders, and of the chevron
/// beside From or To.
const FOLDER_MARK: f32 = 15.;
/// The side of the chevron at the end of a count's row.
const COUNT_MARK: f32 = 14.;
/// The hairline between the rows of a preview's or a copy's counts.
const COUNT_GAP: f32 = 1.;
/// A list of names longer than this builds only the rows in sight.
const NAMES_IN_PLACE: usize = 12;
/// About how tall a name's row stands, and a conflict's two lines.
const NAME_ROW: f32 = 24.;
const CONFLICT_ROW: f32 = 44.;

/// The narrowest the words of a saved pair's row get beside its Refresh,
/// so a long computer name in the button never takes them out of sight.
const PAIR_WORDS: f32 = 140.;

/// Which folder of a review the list of folders chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    From,
    To,
}

/// What a review shows besides its main part, one at a time. It belongs to
/// the review: a review opened in its place starts on its main part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Step {
    #[default]
    Main,
    /// The folders the review can copy from or to, with the one picked.
    Folders { side: Side, picked: Place },
    /// The question before a backup of every folder of the project on the
    /// source.
    Backup,
    /// The names of one list of the review's preview.
    Names(List),
    /// The names of one list of what the copy this review pressed brought.
    Brought(List),
}

impl Step {
    /// The control that opened this part, which the keyboard goes back to
    /// when it closes.
    fn opener(&self) -> Option<String> {
        (*self != Self::Main).then(|| Press::Show(0, self.clone()).id())
    }
}

/// A press that changes only which part of the review with that id shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Press {
    Show(u64, Step),
    /// A folder picked in the list of folders.
    Pick(u64, Place),
    /// "Choose folder": the review opens on the folder picked, through the
    /// same checks as the page's own buttons.
    Choose(u64),
}

impl Press {
    pub(super) fn id(&self) -> String {
        match self {
            Self::Show(_, Step::Main) => RETURN.into(),
            Self::Show(_, Step::Folders { side, .. }) => match side {
                Side::From => FROM.into(),
                Side::To => TO.into(),
            },
            Self::Show(_, Step::Backup) => BACK_UP.into(),
            Self::Show(_, Step::Names(list)) => {
                format!("projects-button-bring-names:{}", list.key())
            }
            Self::Show(_, Step::Brought(list)) => {
                format!("projects-button-bring-brought:{}", list.key())
            }
            Self::Pick(_, place) => {
                format!(
                    "projects-button-bring-folder:{}:{}",
                    place.machine, place.path
                )
            }
            Self::Choose(_) => CHOOSE.into(),
        }
    }

    fn review(&self) -> u64 {
        match self {
            Self::Show(review, _) | Self::Pick(review, _) | Self::Choose(review) => *review,
        }
    }
}

/// The key of the page's button that opens a review of `choice`: "Bring
/// files…" for a first copy, and the pair's own "Refresh from …" for a pair
/// brought through before. The keyboard goes back to it when the review
/// closes.
pub(super) fn entry_key(choice: &Choice) -> String {
    match choice.kind {
        Kind::First => BRING_BUTTON.into(),
        Kind::Refresh(_) => refresh_key(choice),
    }
}

fn refresh_key(choice: &Choice) -> String {
    // The pair's two folders, quoted, so no two pairs give the same key.
    format!(
        "projects-button-bring-refresh:{:?}",
        (
            &choice.source.machine,
            &choice.source.path,
            &choice.destination.machine,
            &choice.destination.path,
        )
    )
}

/// The page's buttons that open a review, each with whether it can open
/// one now: "Bring files…" opens the first choice that can be reviewed now,
/// and each pair brought through before has its own.
struct Entries {
    general: Option<(Choice, bool)>,
    refresh: Vec<(Choice, bool)>,
}

fn entries_of(choices: Vec<Choice>) -> Entries {
    let general = choices
        .iter()
        .find(|choice| choice.ready())
        .or_else(|| choices.first())
        .map(|choice| (choice.clone(), choice.ready()));
    let refresh = choices
        .into_iter()
        .filter(|choice| matches!(choice.kind, Kind::Refresh(_)))
        .map(|choice| {
            let ready = choice.ready();
            (choice, ready)
        })
        .collect();
    Entries { general, refresh }
}

/// The page's buttons that open a review in pane `pane` of the window
/// `which`, from the picker's `choices`, by key in the order they are
/// drawn: only those that can open one now, and none while a dialog covers
/// the page.
pub(super) fn entries(
    s: &App,
    which: WindowId,
    pane: u64,
    choices: Vec<Choice>,
) -> Vec<(String, Action)> {
    if !super::paired::shown_uncovered(s, which, pane) {
        return Vec::new();
    }
    let entries = entries_of(choices);
    let general = entries
        .general
        .map(|(choice, ready)| (BRING_BUTTON.to_owned(), choice, ready));
    let refresh = entries
        .refresh
        .into_iter()
        .map(|(choice, ready)| (refresh_key(&choice), choice, ready));
    general
        .into_iter()
        .chain(refresh)
        .filter(|(_, _, ready)| *ready)
        .map(|(key, choice, _)| (key, Action::BringOpen(Box::new(choice))))
        .collect()
}

/// The review pane `pane` of the window `which` shows in place of its
/// project's page: open there, and of the project the page shows.
pub(super) fn shown(s: &App, which: WindowId, pane: u64) -> Option<&Bring> {
    let (shown, project) = actions::detail_project(s, which)?;
    actions::bring_in(s, which, pane)
        .filter(|bring| shown == pane && bring.review.choice().project == project)
}

/// A press of `press` in pane `pane` of the window `tx` handles.
pub(super) fn activate(s: &mut App, pane: u64, press: Press, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((was, now)) = shown(s, window, pane)
        .filter(|bring| bring.review.id() == press.review())
        .map(|bring| (bring.step.clone(), bring.review.choice().clone()))
    else {
        return;
    };
    if !super::paired::shown_uncovered(s, window, pane) {
        return;
    }
    match press {
        Press::Show(_, step) => {
            let focus = match &step {
                Step::Main => was.opener(),
                Step::Folders { picked, .. } => Some(Press::Pick(0, picked.clone()).id()),
                Step::Backup => None,
                Step::Names(_) | Step::Brought(_) => Some(RETURN.into()),
            };
            set_step(s, window, step);
            // Before a backup the keyboard goes to the button that asks for
            // it, as a paired folder's review does, or to Cancel when that
            // can't be pressed now.
            let focus = focus.or_else(|| {
                let view = view(s, window, pane)?;
                view.buttons
                    .iter()
                    .rev()
                    .find(|control| control.enabled())
                    .map(|control| control.key.clone())
            });
            if let Some(focus) = focus {
                crate::ui::focus_when_shown(tx, focus);
            }
        }
        Press::Pick(_, place) => {
            if let Step::Folders { side, .. } = was {
                set_step(
                    s,
                    window,
                    Step::Folders {
                        side,
                        picked: place,
                    },
                );
            }
        }
        Press::Choose(review) => {
            let Step::Folders { side, picked } = was else {
                return;
            };
            let choice = chosen(&picker_of(s, &now.project).choices, &now, side, &picked);
            let opener = Press::Show(0, Step::Folders { side, picked }).id();
            match choice {
                Some(choice) if choice == now => set_step(s, window, Step::Main),
                Some(choice) => {
                    actions::activate(s, Action::BringOpen(Box::new(choice)), pane, tx);
                    if shown(s, window, pane).is_some_and(|bring| bring.review.id() == review) {
                        // The folder could no longer be chosen: the list stays.
                        return;
                    }
                }
                None => return,
            }
            crate::ui::focus_when_shown(tx, opener);
        }
    }
}

/// Whether a write that review `review` of the window `window` pressed is
/// on its way now.
fn pressed_out(s: &App, window: WindowId, review: u64) -> bool {
    let owner = actions::owner(s, window, review);
    Shown::peek(&s.data.project_files)
        .records
        .iter()
        .any(|record| {
            record.owner() == owner && matches!(record.state(), Held::Out | Held::Checking)
        })
}

fn set_step(s: &mut App, window: WindowId, step: Step) {
    if let Some(bring) = s.windows.get_mut(window).panes.projects.bring.as_mut()
        && bring.step != step
    {
        bring.step = step;
    }
}

/// The choice the list of folders picks: `picked` on `side`, with the
/// review's folder on the other side when the picker offers that pair, or
/// else the first pair it offers with `picked`, one that can be reviewed now
/// first.
fn chosen(choices: &[Choice], now: &Choice, side: Side, picked: &Place) -> Option<Choice> {
    let on_side = |choice: &&Choice| match side {
        Side::From => choice.source == *picked,
        Side::To => choice.destination == *picked,
    };
    let other = |choice: &&Choice| match side {
        Side::From => choice.destination == now.destination,
        Side::To => choice.source == now.source,
    };
    choices
        .iter()
        .filter(on_side)
        .find(other)
        .or_else(|| choices.iter().filter(on_side).find(|choice| choice.ready()))
        .or_else(|| choices.iter().find(on_side))
        .cloned()
}

/// Does `action`, pressed in pane `pane` of the window `tx` handles, as the
/// place's controls do, and keeps the review's part and the keyboard where
/// they belong: a press that reads or sends for the review shows its main
/// part again, a review that opens takes the keyboard, and one that closes
/// hands it back to the button that opened it, or to "Bring files…" when
/// that button is gone. A press whose own button goes away hands the
/// keyboard on, so it never falls to a control outside the review.
pub(super) fn act(s: &mut App, action: Action, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let before =
        shown(s, window, pane).map(|bring| (bring.review.id(), bring.review.choice().clone()));
    let pressed = action.id();
    let previews = matches!(action, Action::BringPreview { .. });
    // Reads and sends for the review: its main part shows what they come to.
    let main = matches!(
        action,
        Action::BringPreview { .. }
            | Action::BringSend(..)
            | Action::BringTryAgain(..)
            | Action::BringExit(_)
            | Action::BringRosterAgain(_)
    );
    let more = matches!(action, Action::BringMore { .. });
    let opens = matches!(action, Action::BringOpen(_) | Action::BringBack(_));
    let closes = matches!(action, Action::BringClose(_));
    let writes = matches!(
        action,
        Action::BringBackup(..) | Action::BringSend(..) | Action::BringTryAgain(..)
    );
    actions::activate(s, action, pane, tx);
    let after = shown(s, window, pane).map(|bring| bring.review.id());
    let same = after.is_some() && after == before.as_ref().map(|(id, _)| *id);
    if main && same {
        set_step(s, window, Step::Main);
    }
    if writes
        && let Some(review) = after
        && pressed_out(s, window, review)
    {
        // The pressed button can't be pressed while its write is out, so
        // the keyboard waits for Done on the screen that says how it ended,
        // until the person presses another key.
        crate::ui::focus_when_shown(tx, Action::BringClose(review).id());
    } else if previews
        && same
        && let Some(bring) = shown(s, window, pane)
        && bring.review.previewing()
    {
        // A preview is read before it shows: the keyboard waits for the
        // copy's button on it, until the person presses another key.
        let send = Action::BringSend(bring.review.id(), no_operation()).id();
        crate::ui::focus_when_shown(tx, send);
    } else if (main || more)
        && same
        && let Some(view) = view(s, window, pane)
        && !view.controls().iter().any(|(key, _)| *key == pressed)
        && let Some(focus) = view.primary()
    {
        crate::ui::focus_when_shown(tx, focus);
    } else if opens
        && let Some(review) = after
        && before.as_ref().is_none_or(|(id, _)| *id != review)
        && let Some(focus) = view(s, window, pane).and_then(|view| view.primary())
    {
        crate::ui::focus_when_shown(tx, focus);
    } else if closes
        && after.is_none()
        && let Some((_, choice)) = before
    {
        hand_back(s, window, pane, &choice, tx);
    }
}

/// Escape in pane `pane`: a part of the review other than its main part
/// closes, and the keyboard goes back to the control that opened it.
/// Returns whether it did; otherwise Escape closes the review as Cancel
/// does.
pub(super) fn back(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(bring) = shown(s, window, pane) else {
        return false;
    };
    if bring.step == Step::Main || !super::paired::shown_uncovered(s, window, pane) {
        return false;
    }
    let press = Press::Show(bring.review.id(), Step::Main);
    activate(s, pane, press, tx);
    true
}

/// The review open in pane `pane` of the window `which`, with the choice
/// it reviews, before a key that may close it.
pub(super) fn open_choice(s: &App, which: WindowId, pane: u64) -> Option<Choice> {
    shown(s, which, pane).map(|bring| bring.review.choice().clone())
}

/// After the review of `choice` closed: the keyboard goes to the button
/// that opened it while the page still offers that button, or else to
/// "Bring files…", or to the pane when neither is offered.
pub(super) fn hand_back(s: &App, window: WindowId, pane: u64, choice: &Choice, tx: &mut Tx) {
    let offered: Vec<String> = actions::transfer_controls(s, window, pane)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let opener = entry_key(choice);
    if offered.contains(&opener) {
        return;
    }
    if offered.iter().any(|key| key == BRING_BUTTON) {
        crate::ui::focus_when_shown(tx, BRING_BUTTON);
    } else {
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
}

/// One control of a review, as drawn.
struct Control {
    words: String,
    /// What a screen reader says, where the words alone don't say it.
    label: Option<String>,
    key: String,
    /// What a press does; none for a control drawn that can't be pressed
    /// now.
    action: Option<Action>,
    tone: Tone,
}

impl Control {
    /// A control for `action`, keyed by it, that can be pressed only when
    /// `enabled`.
    fn new(words: impl Into<String>, action: Action, tone: Tone, enabled: bool) -> Self {
        Self {
            words: words.into(),
            label: None,
            key: action.id(),
            action: enabled.then_some(action),
            tone,
        }
    }

    fn enabled(&self) -> bool {
        self.action.is_some()
    }
}

/// The operation a control that can't be pressed stands for, only so it
/// takes the key it has when it can be: its key doesn't depend on it.
fn no_operation() -> alfonso_core::gate::Operation {
    alfonso_core::gate::Operation {
        kind: "",
        target: String::new(),
        choice: String::new(),
    }
}

/// One part of a review, top to bottom.
enum Part {
    /// A sentence.
    Says(String),
    /// A quieter line, such as when the last copy was.
    Quiet(String),
    /// What a preview or a copy only counts, under its counts.
    Counted(String),
    Caption(String),
    /// Something the person should weigh before going on, on the amber
    /// ground.
    Note(String),
    /// From or To: a computer and its folder, with the chevron that opens
    /// the list of folders where the review offers one.
    Place {
        side: &'static str,
        computer: String,
        path: String,
        choose: Option<Control>,
    },
    Path(String),
    /// A button among the parts, such as "Back up now…".
    Button(Control),
    /// One list of a preview or a copy, by its count, which opens its
    /// names.
    Count {
        count: u64,
        warn: bool,
        open: Control,
    },
    /// A folder in the list of folders.
    Folder {
        path: String,
        picked: bool,
        pick: Control,
    },
    /// A computer in the list of folders that is away, with what to do to
    /// choose its folder.
    Away {
        computer: String,
        says: String,
    },
    /// A list's names, each conflict with the name the incoming file takes
    /// beside the file that stays.
    Names {
        key: String,
        entries: Vec<Entry>,
        keep: String,
        add: String,
    },
}

/// A review as the window draws it.
pub(super) struct View {
    review: u64,
    title: String,
    sub: String,
    parts: Vec<Part>,
    /// The row at the foot, left to right.
    buttons: Vec<Control>,
}

impl View {
    /// The controls that can be pressed now, by key, in the order they are
    /// drawn: Tab steps through them, and Return presses the focused one.
    pub(super) fn controls(&self) -> Vec<(String, Action)> {
        let mut controls = Vec::new();
        let mut push = |control: &Control| {
            if let Some(action) = &control.action {
                controls.push((control.key.clone(), action.clone()));
            }
        };
        for part in &self.parts {
            match part {
                Part::Place {
                    choose: Some(control),
                    ..
                }
                | Part::Button(control)
                | Part::Count { open: control, .. }
                | Part::Folder { pick: control, .. } => push(control),
                _ => {}
            }
        }
        self.buttons.iter().for_each(&mut push);
        controls
    }

    /// The control the keyboard goes to when the review opens: its last
    /// button that can be pressed, which goes on.
    fn primary(&self) -> Option<String> {
        self.buttons
            .iter()
            .rev()
            .find(|control| control.enabled())
            .map(|control| control.key.clone())
    }

    #[cfg(test)]
    pub(super) fn title(&self) -> &str {
        &self.title
    }

    /// Every line of words the review shows, top to bottom, for a test to
    /// read what it says.
    #[cfg(test)]
    pub(super) fn said(&self) -> Vec<String> {
        let mut said = vec![self.title.clone()];
        for part in &self.parts {
            match part {
                Part::Says(words) | Part::Quiet(words) | Part::Caption(words) => {
                    said.push(words.clone());
                }
                Part::Counted(words) => said.push(words.clone()),
                Part::Away { computer, says } => {
                    said.push(computer.clone());
                    said.push(says.clone());
                }
                Part::Note(words) | Part::Path(words) => said.push(words.clone()),
                Part::Place { computer, path, .. } => {
                    said.push(computer.clone());
                    said.push(path.clone());
                }
                Part::Button(control) => said.push(control.words.clone()),
                Part::Count { count, open, .. } => {
                    said.push(format!("{} {count}", open.words));
                }
                Part::Folder { path, .. } => said.push(path.clone()),
                Part::Names { entries, .. } => {
                    for entry in entries {
                        said.push(entry.path.clone());
                        said.extend(entry.copy.clone());
                    }
                }
            }
        }
        said.extend(self.buttons.iter().map(|control| control.words.clone()));
        said
    }
}

/// The review open in pane `pane` of the window `which`, as it shows now;
/// none when it doesn't show there.
pub(super) fn view(s: &App, which: WindowId, pane: u64) -> Option<View> {
    let bring = shown(s, which, pane)?;
    let choice = bring.review.choice();
    let also = [
        choice.source.machine.as_str(),
        choice.destination.machine.as_str(),
    ];
    let sub = match selection(s, which) {
        Some(Selection::Project {
            row,
            workspace: Some(workspace),
        }) => format!("{} \u{b7} {workspace}", row.project.name),
        Some(Selection::Project { row, .. }) => row.project.name.clone(),
        _ => String::new(),
    };
    let cx = Cx {
        s,
        which,
        bring,
        known: Known::new(s),
        computers: actions::transfer_computers(s, &choice.project, &also),
        offered: actions::transfer_controls(s, which, pane),
        held: Shown::peek(&s.data.project_files),
    };
    let (title, parts, buttons) = cx.screen();
    Some(View {
        review: bring.review.id(),
        title,
        sub,
        parts,
        buttons,
    })
}

type Screen = (String, Vec<Part>, Vec<Control>);

/// What a review's view is laid out from.
struct Cx<'a> {
    s: &'a App,
    which: WindowId,
    bring: &'a Bring,
    known: Known<'a>,
    computers: Vec<transfer::Computer<'a>>,
    /// What the place's transfer controls offer now, by key.
    offered: Vec<(String, Action)>,
    held: &'a files::Held,
}

impl Cx<'_> {
    fn review(&self) -> &transfer::Review {
        &self.bring.review
    }

    fn choice(&self) -> &Choice {
        self.bring.review.choice()
    }

    fn id(&self) -> u64 {
        self.bring.review.id()
    }

    /// The control the place offers now that `which` picks out.
    fn offer(&self, which: impl Fn(&Action) -> bool) -> Option<Action> {
        self.offered
            .iter()
            .find(|(_, action)| which(action))
            .map(|(_, action)| action.clone())
    }

    /// A control for the action `which` picks out, pressable only while the
    /// place offers it; `fallback` stands in, unpressable, while it doesn't.
    fn control(
        &self,
        words: impl Into<String>,
        tone: Tone,
        which: impl Fn(&Action) -> bool,
        fallback: Action,
    ) -> Control {
        // A control that can't be pressed keeps the key it has when it can:
        // `fallback` gives only that.
        match self.offer(which) {
            Some(action) => Control::new(words, action, tone, true),
            None => Control::new(words, fallback, tone, false),
        }
    }

    fn show(&self, step: Step) -> Action {
        Action::BringView(Press::Show(self.id(), step))
    }

    fn close(&self, words: &str, tone: Tone) -> Control {
        let id = self.id();
        self.control(
            words,
            tone,
            |action| matches!(action, Action::BringClose(_)),
            Action::BringClose(id),
        )
    }

    fn preview(&self, words: &str) -> Control {
        let review = self.id();
        self.control(
            words,
            Tone::Strong,
            |action| matches!(action, Action::BringPreview { .. }),
            Action::BringPreview {
                review,
                latest: true,
            },
        )
    }

    fn here(&self) -> Option<&str> {
        actions::known(self.s).this_computer()
    }

    /// The label a computer goes by on the page: this computer's with its
    /// name, a paired one's own.
    fn label(&self, machine: &str) -> String {
        if self.here() == Some(machine) {
            self.known.here().to_owned()
        } else {
            self.known
                .peer(machine)
                .unwrap_or("Another computer")
                .to_owned()
        }
    }

    /// A computer as a sentence names it.
    fn name(&self, machine: &str) -> String {
        computer_name(self.s, &self.known, machine)
    }

    fn source(&self) -> String {
        self.name(&self.choice().source.machine)
    }

    fn destination(&self) -> String {
        self.name(&self.choice().destination.machine)
    }

    /// Where the receiving computer's confirmation is asked for.
    fn confirm(&self) -> String {
        let destination = &self.choice().destination.machine;
        if self.here() == Some(destination.as_str()) {
            "Confirm on this computer to continue.".into()
        } else {
            format!("Confirm on {} to continue.", self.name(destination))
        }
    }

    fn place(&self, side: &'static str, place: &Place, choose: Option<Side>) -> Part {
        Part::Place {
            side,
            computer: self.label(&place.machine),
            path: place.path.clone(),
            choose: choose.map(|side| {
                let picked = match side {
                    Side::From => self.choice().source.clone(),
                    Side::To => self.choice().destination.clone(),
                };
                let mut control = Control::new(
                    "",
                    self.show(Step::Folders { side, picked }),
                    Tone::Quiet,
                    true,
                );
                control.label = Some(match side {
                    Side::From => "Choose the folder to copy from".into(),
                    Side::To => "Choose the folder to copy to".into(),
                });
                control
            }),
        }
    }

    fn places(&self, choose: bool) -> [Part; 2] {
        let choice = self.choice();
        [
            self.place("From", &choice.source, choose.then_some(Side::From)),
            self.place("To", &choice.destination, choose.then_some(Side::To)),
        ]
    }

    /// The main title of the review: of a first copy, or of a refresh of a
    /// pair brought through before.
    fn main_title(&self) -> String {
        match self.choice().kind {
            Kind::First => "Bring files".into(),
            Kind::Refresh(_) => format!("Refresh from {}", self.source()),
        }
    }

    /// The lost write this review reaches, by either of its targets.
    fn lost(&self) -> Option<&transfer::Record> {
        [self.review().run_target(), self.review().bring_target()]
            .iter()
            .find_map(|target| self.held.records.lost(target, &self.held.marks))
    }

    /// Whether a record holds `target` with a write on its way, and whether
    /// this review pressed it.
    fn out(&self, target: &transfer::Target) -> Option<bool> {
        let record = self.held.records.get(target)?;
        matches!(record.state(), Held::Out | Held::Checking)
            .then(|| record.owner() == actions::owner(self.s, self.which, self.id()))
    }

    /// The lines that say a write of this review's choice is on its way.
    fn out_lines(&self, parts: &mut Vec<Part>) {
        match self.out(&self.review().run_target()) {
            Some(true) => parts.push(Part::Quiet(format!(
                "Backing up on {}\u{2026}",
                self.source()
            ))),
            Some(false) => parts.push(Part::Quiet(format!(
                "Another window is backing up this project on {}.",
                self.source()
            ))),
            None => {}
        }
        match self.out(&self.review().bring_target()) {
            Some(true) => parts.push(Part::Quiet(format!(
                "Bringing files to {}\u{2026} {}",
                self.destination(),
                self.confirm()
            ))),
            Some(false) => parts.push(Part::Quiet(
                "Another window is bringing files into this folder.".into(),
            )),
            None => {}
        }
    }

    /// The screen the review shows now.
    fn screen(&self) -> Screen {
        if let Some(record) = self.lost() {
            return self.lost_screen(record);
        }
        let review = self.review();
        let ended = self
            .bring
            .ended
            .as_ref()
            .map(|ended| (&ended.write, &ended.end));
        match ended {
            Some((_, End::Ran(run))) => return self.point(run),
            Some((_, End::Brought(changes))) => {
                return match self.bring.step {
                    Step::Brought(list) => self.brought_names(changes, list),
                    _ => self.brought(changes),
                };
            }
            Some((Write::Bring { generation, .. }, End::Refused(refusal)))
                if Class::of_refusal(refusal) == Class::Expired =>
            {
                return self.expired(Some(*generation));
            }
            _ => {}
        }
        if review.stop() == Some(&Stop::Expired) {
            return self.expired(None);
        }
        let invalid = matches!(review.stop(), Some(Stop::Invalid(_)));
        match (&self.bring.step, review.preview()) {
            (Step::Names(list), Some(preview)) if review.stop().is_none() => {
                return self.names(preview, *list);
            }
            (Step::Backup, None) if !invalid => return self.backup(),
            (Step::Folders { side, picked }, None) if !invalid => {
                return self.folders(*side, picked);
            }
            _ => {}
        }
        if let Some(preview) = review.preview().filter(|_| review.stop().is_none()) {
            return self.previewed(preview);
        }
        if review.previewing() {
            return self.reading();
        }
        if let Some(stop) = review.stop() {
            return self.stopped(stop);
        }
        match review.selection() {
            Some(check) if !matches!(check, RosterCheck::Matched { .. }) => {
                let retry = self.offer(|action| matches!(action, Action::BringRosterAgain(_)));
                self.unavailable(check, retry)
            }
            _ => self.main(),
        }
    }
}

impl Cx<'_> {
    /// A write whose answer was lost, as its own record names it: never the
    /// results of the attempt that went out.
    fn lost_screen(&self, record: &transfer::Record) -> Screen {
        let sight = actions::Sight(self.s);
        let eligibility = self
            .held
            .records
            .eligibility(&record.target(), &sight, &self.held.marks);
        let mut parts = Vec::new();
        // That it may have gone through is said whatever comes next; Try
        // again is offered, and its check explained, only where the record
        // can be tried again.
        let (title, check) = match record.write() {
            Write::Bring {
                pair, generation, ..
            } => {
                let destination = record.request_target();
                let from = Place {
                    machine: record.source().to_owned(),
                    path: pair.from.path.clone(),
                };
                let to = Place {
                    machine: destination.to_owned(),
                    path: pair.target_root.clone(),
                };
                let mut from = self.place("From", &from, None);
                if let Part::Place { computer, .. } = &mut from {
                    computer.push_str(&format!(" \u{b7} Backup {generation}"));
                }
                parts.push(from);
                parts.push(self.place("To", &to, None));
                parts.push(Part::Says(format!(
                    "{} may already have copied these files.",
                    self.name(destination)
                )));
                (
                    format!("No reply from {}", self.name(destination)),
                    "Try again to check the same request without making a second copy.",
                )
            }
            Write::Run { folders, .. } => {
                let source = self.name(record.source());
                parts.push(Part::Says(format!(
                    "{source} may already have backed up every folder of this project:"
                )));
                parts.extend(folders.iter().cloned().map(Part::Path));
                (
                    format!("No reply from {source}"),
                    "Try again to check the same request without starting a second backup.",
                )
            }
        };
        let attempt = record.attempt();
        let mut buttons = vec![self.control(
            "Close",
            Tone::Plain,
            |action| matches!(action, Action::BringExit(_)),
            Action::BringExit(attempt),
        )];
        let again = || {
            self.control(
                "Try again",
                Tone::Strong,
                |action| matches!(action, Action::BringTryAgain(..)),
                Action::BringTryAgain(attempt, record.try_again_operation()),
            )
        };
        match eligibility {
            Some(transfer::Eligibility::Ready) => {
                // The copy warning and its remedy form one paragraph. A
                // backup lists the affected paths between the two instead.
                if let Some(Part::Says(warning)) = parts.last_mut() {
                    warning.push(' ');
                    warning.push_str(check);
                } else {
                    parts.push(Part::Says(check.into()));
                }
                buttons.push(again());
            }
            // Only for now: Try again stands, and can't be pressed yet.
            Some(transfer::Eligibility::Waiting) => {
                parts.push(Part::Quiet(
                    "Try again works once these computers are connected and sharing again.".into(),
                ));
                buttons.push(again());
            }
            _ => parts.push(Part::Quiet(
                "This request can\u{2019}t be checked again. Close it, then preview again.".into(),
            )),
        }
        (title, parts, buttons)
    }

    /// The receipt of the backup this review pressed.
    fn point(&self, run: &ProjectRun) -> Screen {
        let source = self.source();
        let mut parts = vec![Part::Says(format!(
            "{source} \u{b7} Backup {}",
            run.generation
        ))];
        for folder in &run.folders {
            parts.push(Part::Path(folder.path.clone()));
            if let Some(figures) = figures(folder) {
                parts.push(Part::Says(figures));
            }
            for skip in folder.skipped.iter().flatten() {
                parts.push(Part::Note(skipped(folder, skip)));
            }
        }
        let pinned = self.review().pin().is_some();
        if !pinned {
            parts.push(Part::Note(format!(
                "This backup can\u{2019}t be matched to the folder you chose, so it can\u{2019}t be previewed here. You can preview the latest backup of {source} instead."
            )));
        }
        let buttons = vec![
            self.close("Done", Tone::Plain),
            self.preview(if pinned {
                "Preview files"
            } else {
                "Preview latest backup"
            }),
        ];
        ("Backup complete".into(), parts, buttons)
    }

    /// What the copy this review pressed brought, as its own receipt says.
    fn brought(&self, changes: &Changes) -> Screen {
        let (source, destination) = (self.source(), self.destination());
        let mut parts = Vec::from(self.places(false));
        self.counts(&mut parts, changes, true);
        parts.push(Part::Says(format!(
            "Nothing was deleted from {destination}. You can refresh from {source} when you need to."
        )));
        let buttons = vec![self.close("Done", Tone::Strong)];
        (format!("Files brought to {destination}"), parts, buttons)
    }

    /// One list of what the copy brought: only the receipt's own names,
    /// marked when it counted more than it named.
    fn brought_names(&self, changes: &Changes, list: List) -> Screen {
        let entries = transfer::entries(changes, list);
        let count = changes.count(list);
        let mut parts = vec![Part::Says(self.list_says(list, true))];
        let shown = entries.len();
        parts.push(self.names_part(list, entries));
        if changes.partial(list) {
            parts.push(Part::Quiet(format!(
                "Showing {shown} of {count}. The rest weren\u{2019}t listed in the reply."
            )));
        }
        let back = Control::new("Back", self.show(Step::Main), Tone::Strong, true);
        (self.list_title(list, true), parts, vec![back])
    }

    /// The backup the review was using is no longer kept: only a preview of
    /// the latest backup goes on, and never a copy of the one that expired.
    fn expired(&self, generation: Option<u64>) -> Screen {
        let source = self.source();
        let mut parts = Vec::from(self.places(false));
        parts.push(Part::Says(match generation {
            Some(generation) => format!(
                "{source}\u{2019}s backup {generation} is no longer available. Review a newer backup before copying."
            ),
            None => format!(
                "{source}\u{2019}s backup is no longer available. Review a newer backup before copying."
            ),
        }));
        let buttons = vec![
            self.close("Cancel", Tone::Plain),
            self.preview("Preview again"),
        ];
        ("Backup no longer available".into(), parts, buttons)
    }

    /// The counts of each list of `changes` that has any, each opening its
    /// names, and what is only counted.
    fn counts(&self, parts: &mut Vec<Part>, changes: &Changes, past: bool) {
        for list in [
            List::NewFiles,
            List::Updated,
            List::Conflicts,
            List::KeptLocal,
            List::RemovedOnSource,
            List::Skipped,
        ] {
            let count = changes.count(list);
            if count == 0 {
                continue;
            }
            let step = if past {
                Step::Brought(list)
            } else {
                Step::Names(list)
            };
            let words = self.list_words(list, past);
            let mut open = Control::new(words.clone(), self.show(step), Tone::Quiet, true);
            open.label = Some(format!("{words}: {count}"));
            parts.push(Part::Count {
                count,
                warn: list == List::Conflicts,
                open,
            });
        }
        let mut counted = vec![format!("{} unchanged", changes.unchanged_count)];
        if changes.skipped_count == 0 {
            counted.push("None skipped".into());
        }
        parts.push(Part::Counted(counted.join(" \u{b7} ")));
    }

    fn list_words(&self, list: List, past: bool) -> String {
        match (list, past) {
            (List::NewFiles, false) => "Add".into(),
            (List::NewFiles, true) => "Added".into(),
            (List::Updated, false) => "Update".into(),
            (List::Updated, true) => "Updated".into(),
            (List::Conflicts, false) => "Keep both versions".into(),
            (List::Conflicts, true) => "Kept both versions".into(),
            (List::KeptLocal, false) => "Keep local changes".into(),
            (List::KeptLocal, true) => "Kept local changes".into(),
            (List::RemovedOnSource, _) => format!("Removed on {}", self.source()),
            (List::Skipped, _) => "Skipped".into(),
        }
    }

    fn list_title(&self, list: List, past: bool) -> String {
        match (list, past) {
            (List::NewFiles, false) => "Files to add".into(),
            (List::NewFiles, true) => "Files added".into(),
            (List::Updated, false) => "Files to update".into(),
            (List::Updated, true) => "Files updated".into(),
            (List::Skipped, _) => "Skipped files".into(),
            _ => self.list_words(list, past),
        }
    }

    fn list_says(&self, list: List, past: bool) -> String {
        let (source, destination) = (self.source(), self.destination());
        match (list, past) {
            (List::NewFiles, false) => {
                format!(
                    "These files are new on {source}. They\u{2019}ll be added to {destination}."
                )
            }
            (List::NewFiles, true) => format!("These files were added to {destination}."),
            (List::Updated, false) => format!(
                "These files changed on {source} since the last copy. {destination} gets the new versions."
            ),
            (List::Updated, true) => format!("These files were updated on {destination}."),
            (List::Conflicts, false) => format!(
                "These versions differ. The copy on {destination} stays in place. The incoming file gets a new name beside it."
            ),
            (List::Conflicts, true) => format!(
                "These versions differed. The copy on {destination} stayed in place, and the incoming file got a new name beside it."
            ),
            (List::KeptLocal, false) => format!(
                "These files changed on {destination} since the last copy. They stay as they are."
            ),
            (List::KeptLocal, true) => {
                format!("These files changed on {destination} and were left as they are.")
            }
            (List::RemovedOnSource, false) => {
                format!("These files are gone from {source}. Nothing is deleted on {destination}.")
            }
            (List::RemovedOnSource, true) => {
                format!("These files are gone from {source}. They were left on {destination}.")
            }
            (List::Skipped, false) => "These files can\u{2019}t be brought.".into(),
            (List::Skipped, true) => "These files couldn\u{2019}t be brought.".into(),
        }
    }

    fn names_part(&self, list: List, entries: Vec<Entry>) -> Part {
        Part::Names {
            key: format!("projects-bring-names-{}-{}", self.id(), list.key()),
            entries,
            keep: format!("Keep on {}", self.destination()),
            add: format!("Add from {}", self.source()),
        }
    }

    /// One list of the review's preview, with Show more while the preview
    /// counts more names than were read.
    fn names(&self, preview: &transfer::Previewed, list: List) -> Screen {
        let (entries, count) = preview.shown(list);
        let shown = entries.len();
        let mut parts = vec![Part::Says(self.list_says(list, false))];
        parts.push(self.names_part(list, entries.to_vec()));
        if (shown as u64) < count {
            parts.push(Part::Quiet(format!("Showing {shown} of {count}.")));
        }
        if preview.reading(list) {
            parts.push(Part::Quiet("Reading more names\u{2026}".into()));
        } else if let Some(more) =
            self.offer(|action| matches!(action, Action::BringMore { list: of, .. } if *of == list))
        {
            parts.push(Part::Button(Control::new(
                "Show more",
                more,
                Tone::Plain,
                true,
            )));
        }
        let back = Control::new("Back to review", self.show(Step::Main), Tone::Strong, true);
        (self.list_title(list, false), parts, vec![back])
    }

    /// The source's folders of the project, which a backup takes all of,
    /// each with whether it is known to be a Git checkout.
    fn scope(&self) -> Vec<(String, bool)> {
        let choice = self.choice();
        let listing = self
            .computers
            .iter()
            .find(|computer| computer.machine == choice.source.machine)
            .and_then(|computer| computer.listing);
        let folders: Vec<(String, bool)> = listing
            .and_then(|listing| listing.project(&choice.project))
            .map(rules::folders)
            .unwrap_or_default()
            .iter()
            .map(|folder| {
                // A folder with Git remotes is a Git checkout. One without
                // may still be one, so only remotes count as knowing.
                let git = folder
                    .record
                    .and_then(|record| record.remotes.as_ref())
                    .is_some_and(|remotes| !remotes.is_empty());
                (folder.path.to_owned(), git)
            })
            .collect();
        let mut scope: Vec<(String, bool)> = Vec::new();
        for (path, git) in folders {
            if !scope.iter().any(|(held, _)| *held == path) {
                scope.push((path, git));
            }
        }
        if scope.is_empty() {
            scope.push((choice.source.path.clone(), false));
        }
        scope
    }

    /// The question before a backup: what it takes, what it leaves out, and
    /// that it changes nothing on the receiving computer.
    fn backup(&self) -> Screen {
        let (source, destination) = (self.source(), self.destination());
        let scope = self.scope();
        let mut parts = Vec::new();
        const GIT: &str = "In a Git checkout, only files listed in a tracked .engram file are backed up. The checkout itself isn\u{2019}t copied.";
        if let [(path, git)] = scope.as_slice() {
            parts.push(Part::Says(format!(
                "This backs up every folder of this project on {source}."
            )));
            parts.push(Part::Path(path.clone()));
            parts.push(if *git {
                Part::Says(GIT.into())
            } else {
                Part::Note(
                    "If this folder has neither Git nor a .engram list, the entire folder is backed up, even private files such as .env."
                        .into(),
                )
            });
        } else {
            parts.push(Part::Says(format!(
                "This backs up every folder of this project on {source}, not just the one you selected."
            )));
            parts.extend(scope.iter().map(|(path, _)| Part::Path(path.clone())));
            parts.push(Part::Says(GIT.into()));
            if scope.iter().any(|(_, git)| !git) {
                parts.push(Part::Note(
                    "Folders without Git can include private files such as .env. A .engram list limits what gets backed up."
                        .into(),
                ));
            }
        }
        parts.push(Part::Says(format!(
            "This won\u{2019}t change any files on {destination}."
        )));
        self.outcome(&mut parts);
        let id = self.id();
        let mut buttons = vec![Control::new(
            "Cancel",
            self.show(Step::Main),
            Tone::Plain,
            true,
        )];
        let backing_up = self.out(&self.review().run_target()) == Some(true);
        buttons.push(self.control(
            if backing_up {
                "Backing up\u{2026}"
            } else {
                "Back up project"
            },
            Tone::Strong,
            |action| matches!(action, Action::BringBackup(..)),
            Action::BringBackup(id, no_operation()),
        ));
        (format!("Back up on {source}?"), parts, buttons)
    }

    /// The list of folders the review can copy from or to: each the picker
    /// offers on that side, by computer, and each computer that is away
    /// with no folder to offer.
    fn folders(&self, side: Side, picked: &Place) -> Screen {
        let choice = self.choice();
        let picker = transfer::picker(&choice.project, &self.computers, &self.held.marks);
        let mut places: Vec<&Place> = Vec::new();
        for offered in &picker.choices {
            let place = match side {
                Side::From => &offered.source,
                Side::To => &offered.destination,
            };
            if !places.contains(&place) {
                places.push(place);
            }
        }
        let mut machines: Vec<&str> = Vec::new();
        for place in &places {
            if !machines.contains(&place.machine.as_str()) {
                machines.push(&place.machine);
            }
        }
        let mut parts = Vec::new();
        for machine in machines {
            parts.push(Part::Caption(self.label(machine)));
            for place in places.iter().filter(|place| place.machine == machine) {
                let mut pick = Control::new(
                    "",
                    Action::BringView(Press::Pick(self.id(), (*place).clone())),
                    Tone::Quiet,
                    true,
                );
                pick.label = Some(format!("{} on {}", place.path, self.label(machine)));
                parts.push(Part::Folder {
                    path: place.path.clone(),
                    picked: *place == picked,
                    pick,
                });
            }
        }
        if side == Side::From {
            for (machine, state) in &picker.unreached {
                if *state == SourceState::Away {
                    parts.push(Part::Away {
                        computer: format!("{} (away)", self.label(machine)),
                        says: format!(
                            "Connect to {} once to choose its folder.",
                            self.name(machine)
                        ),
                    });
                }
            }
        }
        let can_choose =
            chosen(&picker.choices, choice, side, picked).is_some_and(|chosen| chosen.ready());
        let buttons = vec![
            Control::new("Cancel", self.show(Step::Main), Tone::Plain, true),
            Control::new(
                "Choose folder",
                Action::BringView(Press::Choose(self.id())),
                Tone::Strong,
                can_choose,
            ),
        ];
        let title = match side {
            Side::From => "Choose a folder to copy from",
            Side::To => "Choose a folder to copy to",
        };
        (title.into(), parts, buttons)
    }

    /// The review's preview: what a copy of its point would change.
    fn previewed(&self, preview: &transfer::Previewed) -> Screen {
        let mut parts = Vec::from(self.places(false));
        parts.push(Part::Caption(format!("Backup {}", preview.generation())));
        self.counts(&mut parts, &preview.changes, false);
        parts.push(Part::Says(format!(
            "{} checks each file again before copying. Nothing will be deleted. {}",
            self.destination(),
            self.confirm()
        )));
        self.outcome(&mut parts);
        self.out_lines(&mut parts);
        let id = self.id();
        let back = self.control(
            "Back",
            Tone::Plain,
            |action| matches!(action, Action::BringBack(_)),
            Action::BringBack(id),
        );
        let words = match self.choice().kind {
            Kind::First => "Bring files",
            Kind::Refresh(_) => "Refresh",
        };
        let bringing = self.out(&self.review().bring_target()) == Some(true);
        let send = if bringing {
            Control::new(
                "Bringing files\u{2026}",
                Action::BringSend(id, no_operation()),
                Tone::Strong,
                false,
            )
        } else if let Some(send) = self.offer(|action| matches!(action, Action::BringSend(..))) {
            Control::new(words, send, Tone::Strong, true)
        } else if let Some(again) =
            self.offer(|action| matches!(action, Action::BringPreview { .. }))
        {
            Control::new("Preview again", again, Tone::Strong, true)
        } else {
            Control::new(
                words,
                Action::BringSend(id, no_operation()),
                Tone::Strong,
                false,
            )
        };
        ("Review files".into(), parts, vec![back, send])
    }

    /// A Preview press waiting for the destination's roster or preview.
    fn reading(&self) -> Screen {
        let mut parts = Vec::from(self.places(false));
        parts.push(Part::Quiet(match self.review().pin() {
            Some(generation) => format!(
                "Reading what backup {generation} of {} would change\u{2026}",
                self.source()
            ),
            None => format!(
                "Reading what the latest backup of {} would change\u{2026}",
                self.source()
            ),
        }));
        let buttons = vec![self.close("Cancel", Tone::Plain)];
        (self.main_title(), parts, buttons)
    }

    /// The review stopped: why, in the app's words, and what can go on.
    fn stopped(&self, stop: &Stop) -> Screen {
        let (source, destination) = (self.source(), self.destination());
        let note = match stop {
            Stop::Roster(check) => {
                let again = check
                    .retry_read()
                    .then(|| self.offer(|action| matches!(action, Action::BringPreview { .. })))
                    .flatten();
                return self.unavailable(check, again);
            }
            Stop::Invalid(why) => {
                let mut parts = Vec::from(self.places(false));
                parts.push(Part::Note(invalid_words(*why, &source, &destination)));
                return (
                    self.main_title(),
                    parts,
                    vec![self.close("Close", Tone::Strong)],
                );
            }
            Stop::OtherBackupId => format!(
                "{source}\u{2019}s backup can\u{2019}t be matched to this folder anymore. Preview again to check its latest backup."
            ),
            Stop::PinMismatch => format!(
                "{source} gave a different backup than the one just made. Preview its latest backup instead."
            ),
            Stop::Preview(class) => preview_words(*class, &source, &destination),
            Stop::Pages(_) => {
                "The list of files changed while it was read. Preview again to see the whole list."
                    .into()
            }
            Stop::Expired => return self.expired(None),
        };
        let mut parts = Vec::from(self.places(false));
        parts.push(Part::Note(note));
        let words = if *stop == Stop::PinMismatch {
            "Preview latest backup"
        } else {
            "Preview again"
        };
        let buttons = vec![self.close("Cancel", Tone::Plain), self.preview(words)];
        (self.main_title(), parts, buttons)
    }

    /// The destination's roster didn't match the source: why, with Check
    /// again only where reading it again is offered.
    fn unavailable(&self, check: &RosterCheck, again: Option<Action>) -> Screen {
        let destination = self.destination();
        let mut parts = Vec::from(self.places(false));
        parts.push(Part::Note(match check {
            RosterCheck::NotInAccount | RosterCheck::Matched { .. } => {
                "Both computers need to use the same Backup & Restore account.".into()
            }
            RosterCheck::NoAccount => {
                format!("{destination} isn\u{2019}t set up for Backup & Restore.")
            }
            RosterCheck::ReadFailed => format!(
                "{destination}\u{2019}s list of backup computers can\u{2019}t be read right now."
            ),
            RosterCheck::Unsupported => {
                format!("{destination} needs a newer Backup & Restore to bring files.")
            }
        }));
        let mut buttons = vec![self.close("Back", Tone::Plain)];
        if check.retry_read()
            && let Some(again) = again
        {
            buttons.push(Control::new("Check again", again, Tone::Strong, true));
        }
        (self.main_title(), parts, buttons)
    }

    /// The review before any preview: a first copy chooses its folders and
    /// may back up first; a pair brought through before says when it was
    /// last copied.
    fn main(&self) -> Screen {
        let choice = self.choice();
        let (source, destination) = (self.source(), self.destination());
        let mut parts = Vec::new();
        let preview_words = match &choice.kind {
            Kind::First => {
                parts.push(Part::Says(
                    "Copy backed-up files into another project folder. This won\u{2019}t copy the Git checkout or keep the folders in sync."
                        .into(),
                ));
                parts.extend(self.places(true));
                parts.push(Part::Says(format!(
                    "Use the latest backup of this folder, or make a new backup on {source} first."
                )));
                let ask = self.offer(|action| matches!(action, Action::BringBackup(..)));
                parts.push(Part::Button(Control::new(
                    "Back up now\u{2026}",
                    self.show(Step::Backup),
                    Tone::Plain,
                    ask.is_some(),
                )));
                "Preview files"
            }
            Kind::Refresh(pair) => {
                let when = last_copied(self.s, pair);
                if self.source_away() {
                    parts.extend(self.places(false));
                    let mut said = vec![];
                    said.extend(when.map(|when| format!("Last copied {when}")));
                    said.extend(
                        pair.generation
                            .map(|generation| format!("Backup {generation}")),
                    );
                    if !said.is_empty() {
                        parts.push(Part::Says(said.join(" \u{b7} ")));
                    }
                    parts.push(Part::Says(format!(
                        "{source} is away. You can still preview the latest backup of this folder. Nothing on {destination} will be deleted."
                    )));
                } else {
                    parts.extend(when.map(|when| Part::Caption(format!("Last copied {when}"))));
                    parts.extend(self.places(false));
                    let kept = pair
                        .last_bring
                        .as_ref()
                        .and_then(|last| last.conflicts.as_ref())
                        .filter(|conflicts| conflicts.count > 0);
                    if let Some(kept) = kept {
                        parts.push(Part::Says(if kept.count == 1 {
                            "You kept both versions of one file.".into()
                        } else {
                            format!("You kept both versions of {} files.", kept.count)
                        }));
                        parts.extend(
                            kept.items
                                .iter()
                                .flatten()
                                .map(|conflict| Part::Path(conflict.copy.clone())),
                        );
                    }
                    parts.push(Part::Says(format!(
                        "Review the latest backup before copying changes to {destination}."
                    )));
                }
                "Preview refresh"
            }
        };
        self.outcome(&mut parts);
        self.out_lines(&mut parts);
        let buttons = vec![
            self.close("Cancel", Tone::Plain),
            self.preview(preview_words),
        ];
        (self.main_title(), parts, buttons)
    }

    /// Whether the refreshed pair's source is away now: no link, no
    /// catalog yet, or reconnecting.
    fn source_away(&self) -> bool {
        let choice = self.choice();
        self.computers
            .iter()
            .find(|computer| computer.machine == choice.source.machine)
            .map(|computer| {
                computer.source_state(&choice.project, Some(&choice.source.path), &self.held.marks)
            })
            .is_none_or(|state| matches!(state, SourceState::Away | SourceState::Checking))
    }

    /// How the attempt this review pressed ended, where the review goes on:
    /// a note in the app's words. Engram's own message is never shown.
    fn outcome(&self, parts: &mut Vec<Part>) {
        let Some(ended) = &self.bring.ended else {
            return;
        };
        let (source, destination) = (self.source(), self.destination());
        let copy = matches!(ended.write, Write::Bring { .. });
        let target = if copy { &destination } else { &source };
        let words = match &ended.end {
            End::Ran(_) | End::Brought(_) => return,
            End::Refused(refusal) => match Class::of_refusal(refusal) {
                Class::Busy => format!(
                    "{target} is busy with another backup or copy. Press again when it finishes."
                ),
                Class::SetupNeeded => {
                    format!("Set up approvals for {destination} in Computers.")
                }
                Class::NotRun if copy => format!(
                    "Nothing was copied: the confirmation on {destination} wasn\u{2019}t given."
                ),
                Class::NotRun => format!("Nothing was backed up on {source}."),
                Class::NotBackedUp if copy => {
                    format!("{source} has no backup of this folder yet.")
                }
                Class::NotBackedUp => {
                    format!("{source} has nothing of this project to back up.")
                }
                Class::NoAccount => format!("{target} isn\u{2019}t set up for Backup & Restore."),
                Class::NoBoundDestination => {
                    format!("This folder is no longer part of the project on {destination}.")
                }
                Class::Unsupported => {
                    format!("{target} needs a newer Backup & Restore for this.")
                }
                Class::Expired => format!(
                    "{source}\u{2019}s backup is no longer available. Review a newer backup before copying."
                ),
                Class::Unrecorded | Class::Unanswered if copy => format!(
                    "{destination} couldn\u{2019}t copy these files. Preview again to see where the folder stands."
                ),
                Class::Unrecorded | Class::Unanswered => {
                    format!("{source} couldn\u{2019}t back up this project.")
                }
            },
            End::NotSent { .. } => format!("Nothing was sent to {target}."),
            End::Lost { .. } if copy => format!(
                "No reply from {destination}. It may already have copied these files. Preview again to see where the folder stands."
            ),
            End::Lost { .. } => {
                format!("No reply from {source}. It may already have backed up this project.")
            }
        };
        parts.push(Part::Note(words));
    }
}

/// A folder's backed-up files and their size, with what is known of each.
fn figures(folder: &RunFolder) -> Option<String> {
    let parts: Vec<String> = [
        folder
            .files
            .map(|files| super::draw::number(files as usize, "file", "files")),
        folder.bytes.map(size),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// What a backup left out of `folder`, in the app's words: where in the
/// folder, and the entries' own names when engram's reason is the known one
/// about links and other entries with no file content. An unknown reason
/// says only where.
fn skipped(folder: &RunFolder, skip: &Skip) -> String {
    let within = match skip.path.strip_prefix(&folder.path) {
        Some("") => "the folder".to_owned(),
        Some(rest) => rest.trim_start_matches(['/', '\\']).to_owned(),
        None => skip.path.clone(),
    };
    let names = special_names(skip.reason.as_deref());
    match names.as_slice() {
        [] => format!("Skipped something in {within}."),
        [name] => format!("Skipped a link in {within}: {name}"),
        names => format!(
            "Skipped {} links in {within}: {}",
            names.len(),
            names.join(", ")
        ),
    }
}

/// The names engram's reason quotes for entries it couldn't back up
/// because they hold no file content, such as links; none for any other
/// reason.
fn special_names(reason: Option<&str>) -> Vec<String> {
    let Some(reason) = reason.filter(|reason| reason.starts_with("non-regular filesystem entries"))
    else {
        return Vec::new();
    };
    let Some((_, quoted)) = reason.rsplit_once(": ") else {
        return Vec::new();
    };
    quoted
        .split(", ")
        .filter_map(|name| name.strip_prefix('\'')?.strip_suffix('\''))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// When the pair's last copy finished, in the computer's time zone, as
/// "12 Dec at 14:32"; none when the destination didn't say.
fn last_copied(s: &App, pair: &SavedPair) -> Option<String> {
    let at = pair
        .brought_at_ms
        .or_else(|| pair.last_bring.as_ref()?.at)?;
    let zone = s.zone();
    Some(format!(
        "{} at {}",
        model::day(at, zone),
        model::clock(at, zone)
    ))
}

fn invalid_words(why: Invalid, source: &str, destination: &str) -> String {
    match why {
        Invalid::Unpaired => "One of these computers is no longer paired with this account.".into(),
        Invalid::Repaired => {
            "One of these computers was paired again. Start again from the project\u{2019}s page."
                .into()
        }
        Invalid::SourceWithdrawn => format!("{source} no longer shares this folder."),
        Invalid::DestinationGone => {
            format!("{destination} no longer has this folder in the project.")
        }
        Invalid::PairChanged => format!(
            "{destination} no longer reports this pair. Start again from the project\u{2019}s page."
        ),
    }
}

fn preview_words(class: Class, source: &str, destination: &str) -> String {
    match class {
        Class::Busy => format!(
            "{destination} is busy with another backup or copy. Preview again when it finishes."
        ),
        Class::NotBackedUp => format!("{source} has no backup of this folder yet."),
        Class::NoAccount => format!("{destination} isn\u{2019}t set up for Backup & Restore."),
        Class::NoBoundDestination => {
            format!("This folder is no longer part of the project on {destination}.")
        }
        Class::Unsupported => {
            format!("{destination} needs a newer Backup & Restore to bring files.")
        }
        Class::Expired => format!(
            "{source}\u{2019}s backup is no longer available. Review a newer backup before copying."
        ),
        Class::SetupNeeded => format!("Set up approvals for {destination} in Computers."),
        Class::NotRun => format!("{destination} didn\u{2019}t preview these files."),
        Class::Unrecorded => format!("{destination} couldn\u{2019}t preview these files."),
        Class::Unanswered => format!("No reply from {destination}. Preview again."),
    }
}

/// The review as the window draws it, in place of its project's page.
pub(super) fn draw(s: &InWindow, pane: u64, view: &View) -> El {
    drawn_from(s);
    let sub = Some(view.sub.as_str()).filter(|sub| !sub.is_empty());
    let home = format!("projects-bring-{}", view.review);
    // A control that goes away while it holds the keyboard, as each does
    // when a reply changes what the review shows, hands the keyboard to the
    // review's first control rather than to one outside it.
    let foot = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(row().grow(1.).min_w(0.))
        .children(
            view.buttons
                .iter()
                .map(|control| command(s, pane, control, Size::Form).focus_return(home.clone())),
        );
    col()
        // Keyed by the review, so a press held while another review takes
        // its place lands on nothing; each control keeps its own key.
        .key(home.clone())
        .w_full()
        .min_w(0.)
        .gap(BRING_GAP)
        .child(heading(s, &view.title, sub, None))
        .children(draw_parts(s, pane, &view.parts, &home))
        .child(foot)
}

/// The parts that are drawn together, closer than the review's other
/// parts: From with To, and a list's counts with what is only counted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Places,
    Counts,
}

impl Group {
    fn of(part: &Part) -> Option<Self> {
        match part {
            Part::Place { .. } => Some(Self::Places),
            Part::Count { .. } | Part::Counted(_) => Some(Self::Counts),
            _ => None,
        }
    }

    fn gap(self) -> f32 {
        match self {
            Self::Places => S4,
            Self::Counts => COUNT_GAP,
        }
    }
}

/// Each part of a review, top to bottom, the parts of a group in one
/// column of their own.
fn draw_parts(s: &InWindow, pane: u64, parts: &[Part], home: &str) -> Vec<El> {
    let mut drawn = Vec::new();
    let mut held: Option<(Group, Vec<El>)> = None;
    for part in parts {
        let group = Group::of(part);
        if held.as_ref().is_some_and(|(held, _)| Some(*held) != group)
            && let Some((group, els)) = held.take()
        {
            drawn.push(col().w_full().min_w(0.).gap(group.gap()).children(els));
        }
        let el = draw_part(s, pane, part, home);
        match group {
            Some(group) => held.get_or_insert_with(|| (group, Vec::new())).1.push(el),
            None => drawn.push(el),
        }
    }
    if let Some((group, els)) = held {
        drawn.push(col().w_full().min_w(0.).gap(group.gap()).children(els));
    }
    drawn
}

/// A review's sentence or warning: its words wrap between words, and
/// inside one only when it is wider than the line.
fn sentence(said: impl Into<String>, ink: rune::Color) -> El {
    words(said, BRING_TEXT, ink).min_w(0.).wrap_anywhere()
}

/// A folder's path in a review: whole, on as many lines as it takes.
fn folder_path(s: &App, path: &str) -> El {
    words(path, BRING_PATH, s.palette.ink_2)
        .min_w(0.)
        .wrap_anywhere()
}

fn draw_part(s: &InWindow, pane: u64, part: &Part, home: &str) -> El {
    let p = &s.palette;
    match part {
        Part::Says(said) => sentence(said.clone(), p.ink_2),
        Part::Quiet(said) => words(said.clone(), META, p.ink_3).min_w(0.).wrap(),
        Part::Counted(said) => words(said.clone(), META, p.ink_3).min_w(0.).wrap().pt(S4),
        Part::Caption(said) => caption(s, said, None),
        Part::Note(said) => col()
            .w_full()
            .min_w(0.)
            .px(S12)
            .py(BRING_WARNING_PAD)
            .radius(RADIUS_CARD)
            .fill(p.ask_wash)
            .child(sentence(said.clone(), p.ask_ink)),
        Part::Place {
            side,
            computer,
            path: at,
            choose,
        } => row()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .py(BRING_PLACE_PAD)
            .center_y()
            .child(
                words(*side, BRING_TEXT, p.ink_3)
                    .w(PLACE_LABEL)
                    .min_w(PLACE_LABEL),
            )
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .gap(S2)
                    .child(words(computer.clone(), TITLE, p.ink).min_w(0.).wrap())
                    .child(folder_path(s, at)),
            )
            .children(
                choose
                    .as_ref()
                    .map(|control| chevron(s, pane, control).focus_return(home)),
            ),
        Part::Path(at) => folder_path(s, at),
        Part::Button(control) => row()
            .w_full()
            .min_w(0.)
            .child(button(s, pane, control).focus_return(home)),
        Part::Count { count, warn, open } => pressable(row(), pane, open, "button")
            .focus_return(home)
            .w_full()
            .min_w(0.)
            .gap(S8)
            .py(S4)
            .center_y()
            .child(
                words(
                    open.words.clone(),
                    if *warn {
                        BRING_COUNT_STRONG
                    } else {
                        BRING_COUNT
                    },
                    if *warn { p.ask_ink } else { p.ink },
                )
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
            )
            .child(words(count.to_string(), BRING_COUNT_STRONG, p.ink))
            .child(icon(&icons::CHEVRON_RIGHT, COUNT_MARK, p.ink_3).a11y_hidden()),
        Part::Folder { path, picked, pick } => pressable(row(), pane, pick, "radio")
            .focus_return(home)
            .focus_selected(*picked)
            .w_full()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .child(icon(&icons::FOLDER, FOLDER_MARK, p.ink_3).a11y_hidden())
            .child(folder_path(s, path).grow(1.))
            .children(picked.then(|| icon(&icons::CHECK, MARK, p.ok).a11y_hidden())),
        Part::Away { computer, says } => col()
            .w_full()
            .min_w(0.)
            .gap(BRING_AWAY_GAP)
            .child(caption(s, computer, None))
            .child(sentence(says.clone(), p.ink_2)),
        Part::Names {
            key,
            entries,
            keep,
            add,
        } => names(s, key, entries, keep, add),
    }
}

/// `el` as a control: it takes the keyboard, says what it does, and a
/// press of it does what Return on it does.
fn pressable(el: El, pane: u64, control: &Control, role: &'static str) -> El {
    let el = el
        .key(control.key.clone())
        .role(role)
        .label(
            control
                .label
                .clone()
                .unwrap_or_else(|| control.words.clone()),
        )
        .focusable(control.enabled())
        .cursor(Cursor::Pointer);
    match control.action.clone() {
        Some(action) => {
            el.on_press(move |s: &mut App, tx: &mut Tx| act(s, action.clone(), pane, tx))
        }
        None => el,
    }
}

fn button(s: &InWindow, pane: u64, control: &Control) -> El {
    command(s, pane, control, Size::Compact)
}

fn command(s: &InWindow, pane: u64, control: &Control, size: Size) -> El {
    let button = action::button(
        &s.palette,
        &control.words,
        control.tone.weight(),
        size,
        control.enabled(),
    )
    .key(control.key.clone());
    if let Some(action) = control.action.clone() {
        crate::ui::pressable(button, move |s, tx| act(s, action.clone(), pane, tx))
    } else {
        button
    }
}

/// A button whose words name a computer, which may be long: its words give
/// way at their end, the whole of them in its help, so the row it stands in
/// keeps its other words in sight.
fn narrowing_button(s: &InWindow, pane: u64, control: &Control) -> El {
    button(s, pane, control)
        .help(control.words.clone())
        .min_w(0.)
        .shrink()
}

/// The chevron beside From or To, spoken as its label. It stands at the row's
/// end, in a control-sized square so it is as easy to press as a button.
fn chevron(s: &InWindow, pane: u64, control: &Control) -> El {
    let button = pressable(row(), pane, control, "button");
    let button = if control.enabled() {
        button.hover_fill(s.palette.sheet_2)
    } else {
        button
    };
    button
        .w(CONTROL_REGULAR)
        .h(CONTROL_REGULAR)
        .center_y()
        .justify_end()
        .child(icon(&icons::CHEVRON_DOWN, FOLDER_MARK, s.palette.ink_3).a11y_hidden())
}

/// A list's names: each in place for a short list, or only the rows in
/// sight for a long one. A conflict names the file that stays and the name
/// the incoming file takes beside it.
fn names(s: &InWindow, key: &str, entries: &[Entry], keep: &str, add: &str) -> El {
    if entries.len() <= NAMES_IN_PLACE {
        // A conflict's file that stays and the incoming file's new name
        // stand apart as the review's parts do, each under its caption.
        let conflicts = entries.iter().any(|entry| entry.copy.is_some());
        return col()
            .key(key.to_owned())
            .w_full()
            .min_w(0.)
            .gap(if conflicts { BRING_GAP } else { S8 })
            .children(entries.iter().map(|entry| {
                let named = |said: &str, at: &str| {
                    col()
                        .w_full()
                        .min_w(0.)
                        .gap(S4)
                        .child(caption(s, said, None))
                        .child(folder_path(s, at))
                };
                match &entry.copy {
                    Some(copy) => col()
                        .w_full()
                        .min_w(0.)
                        .gap(BRING_GAP)
                        .child(named(keep, &entry.path))
                        .child(named(add, copy)),
                    None => folder_path(s, &entry.path),
                }
            }));
    }
    let conflicts = entries.iter().any(|entry| entry.copy.is_some());
    let rows = Rc::new(entries.to_vec());
    let ids = Rc::clone(&rows);
    let row_key = key.to_owned();
    let add = add.to_owned();
    col().key(key.to_owned()).w_full().min_w(0.).child(
        col()
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                if conflicts { CONFLICT_ROW } else { NAME_ROW },
                move |_: &App, index| format!("{row_key}-{}", ids[index].path).into(),
                move |s: &App, index| {
                    let entry = &rows[index];
                    col()
                        .w_full()
                        .min_w(0.)
                        .py(S4)
                        .child(path_line(s, &entry.path))
                        .children(entry.copy.as_ref().map(|copy| {
                            words(format!("{add}: {copy}"), CODE_SMALL, s.palette.ink_3)
                                .min_w(0.)
                                .shrink()
                                .truncate_middle()
                        }))
                },
            )
            // The names come from the review's preview and pages, and from
            // the copy's receipt, which the window's own state holds.
            .virtual_rows_version((
                Shown::version(&s.data.project_files),
                Shown::version(&s.window().panes.projects),
            )),
    )
}

/// The computer `machine` as a sentence names it.
fn computer_name(s: &App, known: &Known<'_>, machine: &str) -> String {
    if actions::known(s).this_computer() == Some(machine) {
        s.data
            .computers
            .inventory
            .as_ref()
            .and_then(|inventory| inventory.name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| s.data.display_computer_name(name))
            .unwrap_or("this computer")
            .to_owned()
    } else {
        known
            .peer(machine)
            .unwrap_or("the other computer")
            .to_owned()
    }
}

fn picker_of(s: &App, project: &str) -> transfer::Picker {
    let computers = actions::transfer_computers(s, project, &[]);
    transfer::picker(
        project,
        &computers,
        &Shown::peek(&s.data.project_files).marks,
    )
}

/// Reads, the way a draw records what it depends on, what the place's
/// transfer rules read without recording it (they read through
/// `Shown::peek`, and the approval keys' pairing ids): the saved pairs,
/// records and marks, the computers' folders, and the pairings. A draw of
/// the page or a review that calls those rules is then built again
/// whenever one of them changes.
fn drawn_from(s: &App) {
    let _: &files::Held = &s.data.project_files;
    let _: &crate::source::project_computers::Held = &s.data.project_computers;
    let _ = s.data.approval_keys.seen();
}

/// "Bring files…" beside the Folders caption of `project`'s page: none
/// when the project has no pair of folders to bring files between.
pub(super) fn entry_button(s: &InWindow, pane: u64, project: &str) -> Option<El> {
    drawn_from(s);
    let (choice, ready) = entries_of(picker_of(s, project).choices).general?;
    let enabled = ready && super::paired::shown_uncovered(s, s.id(), pane);
    let mut control = Control::new(
        "Bring files\u{2026}",
        Action::BringOpen(Box::new(choice)),
        Tone::Plain,
        enabled,
    );
    control.key = BRING_BUTTON.into();
    Some(button(s, pane, &control))
}

/// Under `project`'s folders: each pair a receiving computer has brought
/// files through before, with when it was last copied and its "Refresh
/// from …", and each receiving computer whose pairs can't be read now with
/// a way to read them again. None when there is neither.
pub(super) fn saved(s: &InWindow, pane: u64, project: &str) -> Option<El> {
    drawn_from(s);
    let p = &s.palette;
    let known = Known::new(s);
    let uncovered = super::paired::shown_uncovered(s, s.id(), pane);
    let pairs = entries_of(picker_of(s, project).choices).refresh;
    let mut rows = Vec::new();
    for (choice, ready) in &pairs {
        let Kind::Refresh(pair) = &choice.kind else {
            continue;
        };
        let source = computer_name(s, &known, &choice.source.machine);
        let destination = computer_name(s, &known, &choice.destination.machine);
        // Two pairs between the same computers are told apart by folder.
        let alike = pairs
            .iter()
            .filter(|(other, _)| {
                other.source.machine == choice.source.machine
                    && other.destination.machine == choice.destination.machine
            })
            .count()
            > 1;
        let mut refresh = Control::new(
            format!("Refresh from {source}\u{2026}"),
            Action::BringOpen(Box::new(choice.clone())),
            Tone::Plain,
            *ready && uncovered,
        );
        refresh.key = refresh_key(choice);
        let row_key = format!("projects-bring-pair:{}", refresh.key);
        let refresh = narrowing_button(s, pane, &refresh);
        rows.push(
            row()
                .key(row_key)
                .w_full()
                .min_w(0.)
                .gap(S8)
                .pt(S12)
                .center_y()
                .child(
                    col()
                        .grow(1.)
                        .min_w(PAIR_WORDS)
                        .shrink()
                        .gap(S2)
                        .child(
                            words(
                                format!("{source} to {destination}"),
                                BRING_COUNT_STRONG,
                                p.ink,
                            )
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                        )
                        .children(alike.then(|| path_line(s, &choice.source.path)))
                        .children(last_copied(s, pair).map(|when| {
                            words(format!("Last copied {when}"), META, p.ink_3)
                                .min_w(0.)
                                .shrink()
                                .truncate()
                        })),
                )
                .child(refresh),
        );
    }
    for (_, action) in actions::transfer_controls(s, s.id(), pane) {
        let Action::BringSourcesAgain(machine) = &action else {
            continue;
        };
        let name = computer_name(s, &known, machine);
        let again = Control::new("Try again", action.clone(), Tone::Plain, true);
        rows.push(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .pt(S8 + S6)
                .pb(S6)
                .center_y()
                .child(
                    words(
                        format!("Earlier copies on {name} can\u{2019}t be read right now."),
                        TEXT,
                        p.ink_3,
                    )
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
                )
                .child(button(s, pane, &again)),
        );
    }
    // The column has no room of its own above its rows: each row keeps the
    // room it stands below what is above it.
    (!rows.is_empty()).then(|| col().w_full().min_w(0.).children(rows))
}

/// Controls by key, in the order they are drawn.
type Controls = Vec<(String, Action)>;

/// The page's controls for bringing files in pane `pane` of the window
/// `which`, in the order they are drawn: "Bring files…" beside the Folders
/// caption, then each pair's "Refresh from …" and each Try again under the
/// folders.
pub(super) fn page_controls(s: &App, which: WindowId, pane: u64) -> (Controls, Controls) {
    let offered = actions::transfer_controls(s, which, pane);
    let (entry, rest): (Vec<_>, Vec<_>) = offered
        .into_iter()
        .filter(|(_, action)| matches!(action, Action::BringOpen(_) | Action::BringSourcesAgain(_)))
        .partition(|(key, _)| key == BRING_BUTTON);
    let (pairs, again): (Vec<_>, Vec<_>) = rest
        .into_iter()
        .partition(|(_, action)| matches!(action, Action::BringOpen(_)));
    (entry, pairs.into_iter().chain(again).collect())
}

#[cfg(all(test, tests_in = "projects"))]
#[path = "tests/bring.rs"]
mod tests;
