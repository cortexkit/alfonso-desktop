//! What a large area of the window (Backup & Restore is the first) gives the
//! rest of it. An area knows [`App`]; the rest doesn't know the area, and
//! finds what it needs of one in a single table, [`Areas`]. So an area can be
//! a crate of its own above this library, and a change in it compiles neither
//! the library nor another area.
//!
//! The table is plain data. The program writes it out and hands it to
//! [`crate::run`], which sets it before anything else reads it. Nothing is
//! registered or put in order while the app runs: a place that has to call an
//! area's step names the list it calls, and stands where the step belongs.
//!
//! A test that makes a window has no program above it. This library's own take
//! the table that this file's tests set out, and those of a crate above it set
//! theirs with `set_for_tests`.

use std::any::{Any, TypeId, type_name};
use std::sync::OnceLock;

use alfonso_core::history::Shown as Reading;
use alfonso_core::pane_keys::Hints;
use rune::{KeyEvent, Tx};

use crate::Scene;
use crate::dialog::forms::OnClosing;
use crate::dialog::one_holder::Held;
use crate::dialog::{Dialog, Drawing};
use crate::panes::document;
use crate::panes::stops::Stop;
use crate::panes::{Drawn, computers, sign_ins};
use crate::state::window::WindowState;
use crate::state::{App, InWindow, Which, WindowId};
use crate::views::Component;

#[cfg(test)]
mod tests;

/// The panes that are drawn by areas. The library has no arm for them in its
/// own matches, so a table without one of them can't be started with.
const FROM_AREAS: &[Component] = &[Component::Backup];

/// Everything the areas give, as the program writes it out.
pub struct Areas {
    pub panes: &'static [AreaPane],
    /// Makes each area's own state for a window that opens.
    pub states: &'static [fn() -> Box<dyn AreaState>],
    pub scenes: &'static [&'static [Scene]],
    /// Run in [`App::poll`] after the figures of Stats were taken in.
    pub after_stats: &'static [Step],
    /// Run once this computer can ask "Verify it's you" after the person had
    /// that set up from a refusal ([`crate::ui::setup_offer`]). Each puts away
    /// its refusals that said the computer couldn't, and sends nothing again.
    pub can_ask_again: &'static [Step],
}

/// One pane of an area. Each function is asked where the library's own panes
/// have an arm in a match.
pub struct AreaPane {
    pub component: Component,
    pub draw: fn(&InWindow, u64) -> Option<Drawn>,
    /// Whether the pane's first body has the answers it needs, including
    /// refusals. A pane that supplies this draws its title around [`opening_body`].
    pub opening_ready: Option<fn(&App, WindowId) -> bool>,
    /// A key pressed in the pane. Says whether the pane took it.
    pub key: fn(&mut App, u64, &KeyEvent, &mut Tx) -> bool,
    /// The keys the status bar names.
    pub hints: fn(&InWindow) -> Hints,
    /// The controls Tab stops at in the pane, in the order it draws them.
    pub stops: fn(&InWindow, u64) -> Vec<Stop>,
    /// Whether the keyboard is in a group of choices of the pane, whose
    /// arrows are the group's and not the list's.
    pub own_arrows: fn(u64, &Tx) -> bool,
    /// Whether the window shows the pane in a state where Tab goes from
    /// control to control as Rune does it, wherever the keyboard is.
    pub keeps_tab: fn(&App, WindowId) -> bool,
}

/// One step of an area in [`App::poll`]. Says whether it changed anything
/// that shows.
pub struct Step {
    /// The name `poll_log` counts it under.
    pub name: &'static str,
    pub run: fn(&mut App, &mut Tx) -> bool,
}

static AREAS: OnceLock<&'static Areas> = OnceLock::new();

/// Sets the table, once, before the first window. A table that lacks a pane,
/// or a second one, ends the program here and not at the first page that
/// needs it.
pub(crate) fn set(areas: &'static Areas) {
    set_in(&AREAS, areas);
}

fn set_in(held: &OnceLock<&'static Areas>, areas: &'static Areas) {
    areas.check();
    assert!(
        held.set(areas).is_ok(),
        "the table of the window's areas was set twice"
    );
}

/// Sets the table that the tests of a crate above this library draw with. They
/// share one program, so each of them may call it, always with the same table.
#[cfg(feature = "test-support")]
pub fn set_for_tests(areas: &'static Areas) {
    let held = *AREAS.get_or_init(|| {
        areas.check();
        areas
    });
    assert!(
        std::ptr::eq(held, areas),
        "the tests of one crate draw with one table of areas"
    );
}

pub(crate) fn table() -> &'static Areas {
    AREAS.get().copied().unwrap_or_else(unset)
}

#[cfg(not(test))]
fn unset() -> &'static Areas {
    panic!("the program has to set the table of the window's areas before the first window")
}

#[cfg(test)]
fn unset() -> &'static Areas {
    &tests::NONE
}

/// Whether an area draws `component`, and not this library.
#[cfg(test)]
pub(crate) fn draws(component: Component) -> bool {
    FROM_AREAS.contains(&component)
}

/// The pane an area gives for `component`; none for one the library draws.
pub(crate) fn pane(component: Component) -> Option<&'static AreaPane> {
    table().pane(component)
}

pub(crate) fn opening_ready(component: Component) -> Option<fn(&App, WindowId) -> bool> {
    table()
        .panes
        .iter()
        .find(|pane| pane.component == component)?
        .opening_ready
}

/// The body of a pane while its opening answers are still on their way.
/// The pane keeps its own title and keyboard controls outside this body.
pub fn opening_body(s: &InWindow, pane: u64, component: Component) -> Option<rune::El> {
    crate::panes::first_picture::area_body(s, pane, component)
}

/// Whether a pane of an area that the window shows leaves Tab to Rune.
pub(crate) fn keeps_tab(s: &App, window: WindowId) -> bool {
    (table().panes.iter()).any(|pane| (pane.keeps_tab)(s, window))
}

impl Areas {
    fn pane(&self, component: Component) -> Option<&AreaPane> {
        let given = self.panes.iter().find(|pane| pane.component == component);
        assert!(
            given.is_some() || !FROM_AREAS.contains(&component),
            "no area gives the pane {:?}",
            component.title()
        );
        given
    }

    /// Every pane of [`FROM_AREAS`] is given once, and no other is: the
    /// library's own arm would hide it.
    fn check(&self) {
        for component in FROM_AREAS {
            let given = |pane: &&AreaPane| pane.component == *component;
            let count = self.panes.iter().filter(given).count();
            assert!(
                count == 1,
                "{count} areas give the pane {:?}, and one has to",
                component.title()
            );
        }
        for pane in self.panes {
            assert!(
                FROM_AREAS.contains(&pane.component),
                "an area gives the pane {:?}, which the library draws itself",
                pane.component.title()
            );
        }
    }
}

/// Runs `steps` in their order, each with what it said.
pub(crate) fn run(steps: &[Step], s: &mut App, tx: &mut Tx) -> Vec<(&'static str, bool)> {
    let ran = steps.iter().map(|step| (step.name, (step.run)(s, tx)));
    ran.collect()
}

/// What one window keeps of an area's own: its cursors and what it has open.
/// The library keeps it without knowing it, and the area finds it again by its
/// type ([`WindowState::of`]).
///
/// The place it is kept in isn't watched. What a draw reads stands in
/// [`Shown`](crate::shown::Shown) cells inside it. What the service answered
/// never belongs in it: it stays in the app's data, where a reply that changes
/// what a press depends on cancels that press.
pub trait AreaState: Any {
    /// The window shows another page now.
    fn leave_view(&mut self);

    /// Its cells, for the tests that count what each frame reads and writes.
    /// Only an area's own tests give them. It has a body because the area is
    /// also built without its tests beside a library with `test-support`.
    #[cfg(any(test, feature = "test-support"))]
    fn cell_versions(&self, _touch: bool) -> Vec<crate::shown_fields::CellVersion> {
        unimplemented!("only an area's own tests list its cells")
    }
}

/// Each area's state in one window.
pub(crate) struct AreaStates(Vec<Box<dyn AreaState>>);

impl AreaStates {
    pub(crate) fn new() -> Self {
        Self(table().states.iter().map(|make| make()).collect())
    }

    pub(crate) fn leave_view(&mut self) {
        for state in &mut self.0 {
            state.leave_view();
        }
    }

    #[cfg(test)]
    pub(crate) fn cell_versions(&self, touch: bool) -> Vec<crate::shown_fields::CellVersion> {
        let cells = self.0.iter().map(|state| state.cell_versions(touch));
        cells.flatten().collect()
    }

    fn at<T: AreaState>(&self) -> usize {
        let is = |at: &usize| (*self.0[*at]).type_id() == TypeId::of::<T>();
        let mut found = (0..self.0.len()).filter(is);
        let at = found.next();
        assert!(
            found.next().is_none(),
            "two areas give a window the state {}",
            type_name::<T>()
        );
        at.unwrap_or_else(|| panic!("no area gives a window the state {}", type_name::<T>()))
    }

    fn of<T: AreaState>(&self) -> &T {
        let state: &dyn Any = &*self.0[self.at::<T>()];
        state.downcast_ref().expect("found by its type")
    }

    fn of_mut<T: AreaState>(&mut self) -> &mut T {
        let at = self.at::<T>();
        let state: &mut dyn Any = &mut *self.0[at];
        state.downcast_mut().expect("found by its type")
    }
}

impl WindowState {
    /// What the window keeps of the area whose state is a `T`.
    pub fn of<T: AreaState>(&self) -> &T {
        self.areas.of()
    }

    pub fn of_mut<T: AreaState>(&mut self) -> &mut T {
        self.areas.of_mut()
    }
}

/// A key pressed in a dialog. Says whether the dialog took it.
pub type DialogKey = fn(&mut App, &KeyEvent, &mut Tx) -> bool;

/// A dialog of an area ([`Dialog::Of`]). There are no default bodies, so
/// that a new dialog has to decide each of these, as the library's own have to
/// in its matches.
pub trait AreaDialog: Any {
    /// Draws it for a window of the size `window`.
    fn draw(&self, s: &InWindow, window: [f32; 2]) -> Drawing;

    /// What takes its keys, if it has any of its own. A function and not a
    /// method, because the dialog stands inside the app that the function
    /// changes.
    fn on_key(&self) -> Option<DialogKey>;

    fn kind(&self) -> Kind;

    /// What closing it does to what the person filled in.
    fn on_closing(&self, s: &App) -> OnClosing;

    /// Whether nothing may cover it or take its place unless the person closes
    /// it.
    fn in_front(&self, s: &App) -> bool;

    /// What it acts on, if one window at most may hold it.
    fn held(&self) -> Option<Held>;

    /// The key of the element that has the keyboard once it closes.
    fn return_focus(&self, s: &App) -> Option<String>;

    /// Whether what it is about is gone, so that it closes by itself.
    fn gone(&self, s: &App) -> bool;

    /// The document open in it.
    fn document(&self) -> Option<&document::Opened>;
}

/// What a dialog of an area is to the rest of the window.
pub enum Kind {
    /// Holds something the person fills in, picks or is in the middle of, and
    /// nothing keeps it.
    Form,
    /// Says by itself what closing Alfonso would lose ([`crate::unfinished`]).
    SaysItself,
    /// What is typed in it is saved while it is typed.
    Saved,
    /// A reading, which Back and Forward can show again.
    Reading(Box<Reading>),
    /// A question that one press answers, which can be asked again.
    Question,
}

impl Kind {
    pub(crate) fn is_form(&self) -> bool {
        match self {
            Self::Form => true,
            Self::SaysItself | Self::Saved | Self::Reading(_) | Self::Question => false,
        }
    }

    pub(crate) fn reading(self) -> Option<Reading> {
        match self {
            Self::Reading(reading) => Some(*reading),
            Self::Form | Self::SaysItself | Self::Saved | Self::Question => None,
        }
    }
}

impl Dialog {
    /// The area's dialog, if it is a `T`.
    pub fn as_area<T: AreaDialog>(&self) -> Option<&T> {
        let Self::Of(dialog) = self else {
            return None;
        };
        let dialog: &dyn Any = &**dialog;
        dialog.downcast_ref()
    }

    pub fn as_area_mut<T: AreaDialog>(&mut self) -> Option<&mut T> {
        let Self::Of(dialog) = self else {
            return None;
        };
        let dialog: &mut dyn Any = &mut **dialog;
        dialog.downcast_mut()
    }
}

/// A place that one area opens in another, and what the person finds there.
/// Only what really goes from one area to another stands here.
pub enum Go {
    /// Sign-ins & keys, for the vault's recovery key.
    Recovery { on: Recovery },
    /// Computers.
    Computers { on: Computers },
}

/// What of the recovery key the person gets.
pub enum Recovery {
    /// Its strip at the top of the page.
    Strip,
    /// The dialog that makes a key, over the page. A window that already shows
    /// a dialog for the key comes forward instead.
    NewKey,
    /// The same dialog without leaving the pane that offered it.
    NewKeyHere,
    /// The dialog for taking a specific key, without leaving the pane.
    Import(alfonso_core::sign_ins::key_import::Target),
}

/// The shared vault answer, including a failure even if Sign-ins & keys can
/// still show its last good answer.
pub fn vault_recovery(
    s: &App,
) -> alfonso_core::panes::backup::recovery::Read<&alfonso_core::wire::recovery::Status> {
    use alfonso_core::panes::backup::recovery::Read;
    let known = &s.panes.sign_ins.recovery.known;
    if known.failure.is_some() {
        Read::Failed
    } else {
        known.status.as_ref().map_or(Read::Pending, Read::Answered)
    }
}

pub fn reread_vault_recovery(s: &mut App, tx: &mut Tx) {
    sign_ins::recovery::read(s, tx);
}

/// Keeps the question as it was drawn while the vault checks the person's yes.
pub fn confirming_vault_lock(
    s: &App,
) -> Option<&alfonso_core::panes::backup::recovery::LockQuestion> {
    s.panes
        .sign_ins
        .recovery
        .lock_confirming
        .as_ref()
        .map(|press| &press.question)
}

/// A press from Backup & Restore, bound to the entry that card drew.
pub fn confirm_vault_lock(
    s: &mut App,
    drawn: &alfonso_core::panes::backup::recovery::LockQuestion,
    control: &str,
    tx: &mut Tx,
) {
    sign_ins::recovery::confirm_lock(s, drawn, control, tx);
}

pub fn vault_lock_notice<'a>(
    s: &'a App,
    which: impl Which,
    drawn: &alfonso_core::panes::backup::recovery::LockQuestion,
) -> Option<&'a alfonso_core::panes::backup::recovery::LockNotice> {
    s.windows
        .get(which)
        .vault_lock_notice
        .as_ref()
        .filter(|(question, _)| question == drawn)
        .map(|(_, notice)| notice)
}

pub fn clear_vault_lock_notice(s: &mut App, which: impl Which) {
    s.windows.get_mut(which).clear_vault_lock_notice();
}

/// Shows a recorded refusal in an offline scene without sending a confirmation.
pub fn sample_vault_lock_notice(s: &mut App, failure: &alfonso_core::wire::recovery::Failure) {
    use alfonso_core::panes::backup::recovery::{lock_notice, lock_question};
    if let Some(question) = lock_question(vault_recovery(s))
        && let Some(notice) = lock_notice(failure)
    {
        let window = s.windows.first_id();
        *s.windows.get_mut(window).vault_lock_notice = Some((question, notice));
    }
}

/// Puts a recorded vault answer into the app for an offline scene.
pub fn sample_vault_recovery(s: &mut App, reply: &[u8]) {
    sign_ins::recovery::known(s, alfonso_core::wire::recovery::decode_status(Ok(reply)));
}

/// What of Computers the person gets.
pub enum Computers {
    /// The page, with the keyboard on its list.
    List,
    /// The ways to sign in to the person's account, or the sign-in under way.
    Account,
    /// The row of one paired computer, by its fingerprint, opened.
    Computer(String),
}

/// Computers whose backups aren't listed and that the Computers page knows
/// are paired with this computer, but not with the app.
pub fn unpaired_backup_computers(s: &App) -> Vec<(&str, &str)> {
    let names = s.data.computer_names();
    let machines = s.data.machines();
    computers::unpaired_with_app(s)
        .filter(|id| {
            !s.data.backup.computers.iter().flatten().any(|computer| {
                !computer.only_points_left()
                    && computer.fingerprint.as_deref().or_else(|| {
                        computer
                            .machine
                            .as_deref()
                            .and_then(|machine| machines.id_of(machine))
                    }) == Some(*id)
            })
        })
        .map(|id| {
            (
                id,
                names
                    .label(id)
                    .unwrap_or(alfonso_core::panes::computers::UNNAMED),
            )
        })
        .collect()
}

pub fn sample_app_pairing_missing(s: &mut App) {
    computers::desktop::scenes::one_app_pairing_missing(s);
}

/// Goes where `to` says, in the window `tx` runs in. It opens and shows, and
/// changes nothing outside the app.
///
/// This stands in the library while the areas it names do. It moves to the
/// program as soon as one of them is a crate of its own. It has no wildcard,
/// so a new place doesn't compile until it is answered here.
pub fn go(s: &mut App, to: Go, tx: &mut Tx) {
    match to {
        Go::Recovery {
            on: Recovery::Strip,
        } => sign_ins::recovery::open_strip(s, tx),
        Go::Recovery {
            on: Recovery::NewKey,
        } => sign_ins::recovery::open_new_key(s, tx),
        Go::Recovery {
            on: Recovery::NewKeyHere,
        } => sign_ins::recovery::open_new_key_here(s, tx),
        Go::Recovery {
            on: Recovery::Import(target),
        } => sign_ins::recovery::open_import(s, target, tx),
        Go::Computers {
            on: Computers::List,
        } => computers::open_list(s, tx),
        Go::Computers {
            on: Computers::Account,
        } => computers::open_account(s, tx),
        Go::Computers {
            on: Computers::Computer(id),
        } => computers::open_on(s, &id, tx),
    }
}
