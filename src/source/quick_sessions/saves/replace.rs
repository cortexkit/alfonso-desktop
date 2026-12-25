//! What Replace… does in the sheet that changes a computer's three personas:
//! the list of what can stand in one position, and the way to the persona
//! editor and back.
//!
//! - The list ([`Sheet::replacing`]) stands in the sheet in place of the
//!   three. It offers every persona the computer says quick sessions can
//!   use and the draft doesn't hold yet. Choosing one only changes the draft.
//! - A persona is made in the app's persona editor, which reads and writes
//!   this computer's personas and no other's. So it opens only while the
//!   sheet's own computer is this one, checked at the press ([`launch`]);
//!   another computer's sheet says where to go instead ([`Making`]).
//! - The editor takes the sheet's place in the window. What the sheet held is
//!   kept for that window until the editor closes ([`Return`]), saved or not.
//!   Then the list opens again, if the window still shows the same form on
//!   the same computer ([`editor_closed`]). The personas are read again
//!   first, and only what that read confirms goes back in the draft
//!   ([`Returning`]). Nothing is chosen, saved or sent by coming back.

use alfonso_core::panes::persona_authoring::ComputerId;
use alfonso_core::panes::persona_editor::{Entry, Origin, Press, Start};
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::persona_authoring::private::ForkedFrom;
use alfonso_core::wire::persona_authoring::{ExactVersion, PackageName, SlotReference};

use super::*;
use crate::dialog::{SURFACE, persona_editor};
use crate::panes::catalog::personas::{HERE, computer_name};
use crate::rail::quick_personas::replace_key;
use crate::rail::quick_replace::{CREATE, FORK};

/// Whether a persona can be made for a sheet's computer from the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Making {
    /// It can't, and nobody can say where: this computer can't be reached, or
    /// its service has no persona editor to answer for.
    Nowhere,
    /// The sheet is another computer's, where its own app makes them.
    Elsewhere,
    Here {
        /// Whether there is a persona to make a copy of.
        forks: bool,
    },
}

/// The control the persona editor was reached by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Fork,
    Create,
}

impl Way {
    fn key(self) -> &'static str {
        match self {
            Self::Fork => FORK,
            Self::Create => CREATE,
        }
    }

    fn open_in(self, making: Making) -> bool {
        match (self, making) {
            (Self::Fork, Making::Here { forks }) => forks,
            (Self::Create, Making::Here { .. }) => true,
            _ => false,
        }
    }
}

/// What a window's sheet held as its person went to the persona editor.
pub(super) struct Return {
    form: OpenDraftId,
    owner: OwnerKey,
    /// The position being replaced.
    at: usize,
    /// All three, with those the person had changed.
    kept: [Kept; 3],
    way: Way,
}

/// What a sheet opened again after the editor held before it. It is what the
/// sheet shows until its computer's personas were read again.
pub(super) struct Returning {
    pub(super) kept: [Kept; 3],
    /// The choices no later read has replaced yet.
    after: Revision,
}

impl Returning {
    pub(super) fn row(&self, at: usize) -> Row {
        let kept = &self.kept[at];
        Row {
            about: kept.about.clone(),
            ..Row::bare(&kept.selector, kept.title.clone())
        }
    }

    /// Whether `choices` came with a read answered since the editor closed.
    pub(super) fn read_since(&self, choices: &AppliedChoices) -> bool {
        choices.revision() != self.after
    }
}

/// One persona the editor can make a copy of.
pub(crate) struct Forkable {
    pub(crate) selector: String,
    pub(crate) title: String,
    /// What tells it from another of the same title.
    pub(crate) apart: Option<String>,
}

impl Sheet {
    /// The position the sheet lists personas for, while it does.
    pub(crate) fn replacing(&self) -> Option<usize> {
        self.replacing
    }

    /// The personas listed, or none while they can't be chosen from: they
    /// are being read, or couldn't be, which the sheet's line says.
    pub(crate) fn offers(&self) -> Option<&Rc<Vec<Row>>> {
        (self.current && self.returning.is_none()).then_some(&self.offers)
    }

    pub(crate) fn making(&self) -> Making {
        self.making
    }

    /// What can stand at position `at`: what `choices` lets quick sessions
    /// use, without the three shown. Where another window changed the
    /// position, the person settles it either way, so both the persona it
    /// was changed to and the one still shown are offered.
    pub(super) fn offered_at(&self, at: usize, choices: &AppliedChoices) -> Vec<Row> {
        let shown = &self.rows[at];
        let settles = |selector: &str| {
            shown.changed_to.is_some()
                && (selector == shown.selector || selector == choices.slots()[at].slot.persona)
        };
        choices
            .candidates()
            .iter()
            .filter(|candidate| candidate.is_pickable())
            .map(Row::of_candidate)
            .filter(|row| {
                settles(&row.selector) || self.rows.iter().all(|held| held.selector != row.selector)
            })
            .collect()
    }
}

/// Shows the list of what can stand at position `at` of the sheet over the
/// window `tx` runs in.
pub(crate) fn open_list(s: &mut App, at: usize, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let opened = change(s, window, |sheet, engine, _| {
        if at > 2 || !sheet.editable() || sheet.replacing.is_some() {
            return false;
        }
        sheet.replacing = Some(at);
        sheet.redraw(engine.persona_choices(&sheet.owner));
        true
    });
    if opened {
        crate::ui::focus(tx, SURFACE);
        tx.instant();
    }
}

/// Goes back from the list to the three, with the keyboard on the Replace…
/// the list was opened by.
pub(crate) fn back(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let mut to = None;
    change(s, window, |sheet, _, _| {
        let at = sheet.replacing.take();
        sheet.offers = Rc::default();
        // Replace… takes no press while the personas are read again.
        to = at.map(|at| {
            if sheet.editable() {
                replace_key(at)
            } else {
                SURFACE.to_owned()
            }
        });
        at.is_some()
    });
    if let Some(key) = to {
        crate::ui::focus(tx, key);
        tx.instant();
    }
}

/// Puts the persona with exactly the selector `selector` where the list was
/// opened for, and goes back to the three. Nothing is sent.
pub(crate) fn choose(s: &mut App, selector: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(at) = sheet(s, window).and_then(|sheet| sheet.replacing)
        && super::choose(s, window, at, selector)
    {
        back(s, tx);
    }
}

/// How personas can be made for computer `owner` from here now. Whether a
/// computer is this one is read from its own link, or, while it has none,
/// from the directory that names this computer: a lost link to another
/// computer never makes it this one.
pub(super) fn making(s: &App, owner: &OwnerKey) -> Making {
    let host = &s.data.quick_sessions;
    match host.binding(owner).map(|binding| &binding.conn) {
        Some(Conn::Paired { .. }) => return Making::Elsewhere,
        Some(Conn::Here(_)) => {}
        None => {
            let here = Shown::peek(&s.data.project_computers).this_computer();
            return if here.is_some_and(|here| here != owner.as_str()) {
                Making::Elsewhere
            } else {
                Making::Nowhere
            };
        }
    }
    let offers = Shown::peek(&s.data.persona_list).offers;
    if ready_for(s, owner).is_none() || !offers.allows(Press::New) || !offers.allows(Press::Fork) {
        return Making::Nowhere;
    }
    Making::Here {
        forks: usable(s, owner).any(|candidate| start_of(candidate).is_some()),
    }
}

/// What computer `owner` lets quick sessions use, as read on its link now.
fn usable<'a>(s: &'a App, owner: &OwnerKey) -> impl Iterator<Item = &'a ChoiceCandidate> {
    s.data
        .quick_sessions
        .engine
        .persona_choices(owner)
        .filter(|choices| choices.is_verified())
        .into_iter()
        .flat_map(AppliedChoices::candidates)
        .filter(|candidate| candidate.is_pickable())
}

/// The editor's start on a copy of exactly the version `candidate` names.
fn start_of(candidate: &ChoiceCandidate) -> Option<Start> {
    let persona = &candidate.candidate;
    let title = title_of(&persona.title, &persona.persona);
    if let Some(slot) = SlotReference::parse(&persona.persona) {
        return Some(Start::ForkPrivate { slot, title });
    }
    Some(Start::ForkCatalog {
        release: ForkedFrom {
            name: PackageName::parse(&persona.persona)?,
            version: ExactVersion::parse(&persona.version)?,
        },
        title,
    })
}

/// How much of a private version's digest tells it from another.
const DIGEST_SHOWN: usize = 8;

/// The personas the editor can make a copy of for the sheet over window
/// `which`, in its computer's order.
pub(crate) fn forkable(s: &App, which: impl Which) -> Vec<Forkable> {
    let Some(sheet) = sheet(s, which) else {
        return Vec::new();
    };
    let found: Vec<(&str, String)> = usable(s, &sheet.owner)
        .filter(|candidate| start_of(candidate).is_some())
        .map(|candidate| {
            let persona = &candidate.candidate;
            (
                persona.persona.as_str(),
                title_of(&persona.title, &persona.persona),
            )
        })
        .collect();
    let twice = |title: &str| found.iter().filter(|(_, other)| other == title).count() > 1;
    found
        .iter()
        .map(|(selector, title)| Forkable {
            selector: (*selector).to_owned(),
            title: title.clone(),
            apart: twice(title).then(|| match SlotReference::parse(selector) {
                Some(slot) => {
                    let digest = &slot.digest.as_str()[..DIGEST_SHOWN];
                    format!("{}@{digest}", slot.slug.local_name())
                }
                None => (*selector).to_owned(),
            }),
        })
        .collect()
}

/// Opens the persona editor on a copy of the persona with exactly the
/// selector `selector`, while the sheet's computer still offers it.
pub(crate) fn fork(s: &mut App, selector: &str, tx: &mut Tx) {
    let start = sheet(s, tx.window_key()).and_then(|sheet| {
        usable(s, &sheet.owner)
            .find(|candidate| candidate.candidate.persona == selector)
            .and_then(start_of)
    });
    if let Some(start) = start {
        launch(s, start, Way::Fork, tx);
    }
}

/// Opens the persona editor on a new persona.
pub(crate) fn create(s: &mut App, tx: &mut Tx) {
    launch(s, Start::New, Way::Create, tx);
}

/// Opens the persona editor on `start` in the sheet's place, keeping what the
/// sheet holds. Whether the sheet's computer is this one is asked now, not
/// taken from what was drawn: the editor would write to this computer
/// whichever one the sheet is for. If it isn't, the sheet stays as it is.
fn launch(s: &mut App, start: Start, way: Way, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(sheet) = sheet(s, window).filter(|sheet| stands(s, window, sheet) && !sheet.saving())
    else {
        return;
    };
    let Some(at) = sheet.replacing else {
        return;
    };
    if !way.open_in(making(s, &sheet.owner)) {
        return;
    }
    let kept = match &sheet.returning {
        // The personas weren't read again yet after the editor before.
        Some(back) => back.kept.clone(),
        None => [0, 1, 2].map(|at| sheet.kept(at)),
    };
    let back = Return {
        form: sheet.form,
        owner: sheet.owner.clone(),
        at,
        kept,
        way,
    };
    let entry = Entry {
        start,
        computer: ComputerId::new(HERE),
        generation: Shown::peek(&s.data.persona_list).generation,
        origin: Origin::Caller,
    };
    let computer = computer_name(s).map(str::to_owned);
    let number = s.windows.number(window);
    persona_editor::open(s, window, entry, computer, way.key().to_owned());
    s.data.quick_sessions.saves.returns.insert(number, back);
    tx.instant();
}

/// The persona editor opened from window `window`'s sheet closed, saved or
/// not. The list it was reached from opens again where it was, if the window
/// still shows the form that sheet belonged to, on the same computer;
/// otherwise what the sheet held goes. The personas are read again, and until
/// that read answers nothing can be chosen or saved.
pub(crate) fn editor_closed(s: &mut App, window: WindowId) {
    let number = s.windows.number(window);
    let Some(back) = s.data.quick_sessions.saves.returns.remove(&number) else {
        return;
    };
    if !shows(s, window, back.form, &back.owner) {
        s.data.quick_sessions.saves.adrift.insert(number);
        s.wake_for_poll();
        return;
    }
    let engine = &mut s.data.quick_sessions.engine;
    let Some(draft) = engine.edit_personas(&back.owner) else {
        return;
    };
    let Some(choices) = engine.persona_choices(&back.owner) else {
        return;
    };
    let mut sheet = Sheet::new(back.form, draft, choices);
    sheet.returning = Some(Returning {
        kept: back.kept,
        after: choices.revision(),
    });
    sheet.replacing = Some(back.at);
    sheet.focus = Some(back.way);
    sheet.redraw(Some(choices));
    s.data.quick_sessions.refresh.insert(back.owner);
    s.open_dialog(window, Dialog::QuickPersonas(Box::new(sheet)));
    sync(s);
    // The driver sends the read from the poll.
    s.wake_for_poll();
}

/// A save for computer `owner` was confirmed. Its choices are new, but no
/// read gave them: a sheet waiting for one after the persona editor waits for
/// the next, which is asked for, since the save overtook the one on its way.
pub(super) fn saved_meanwhile(s: &mut App, owner: &OwnerKey) {
    let mut waits = false;
    for window in sheets(s) {
        change(s, window, |sheet, engine, _| {
            if &sheet.owner == owner
                && let Some(back) = &mut sheet.returning
                && let Some(choices) = engine.persona_choices(owner)
            {
                back.after = choices.revision();
                waits = true;
            }
            false
        });
    }
    if waits {
        s.data.quick_sessions.refresh.insert(owner.clone());
    }
}

/// Gives the keyboard to the control the persona editor was reached by, once
/// its sheet is open again over the window `tx` runs in.
pub(super) fn give_focus(s: &mut App, window: WindowId, tx: &mut Tx) {
    if !sheet(s, window).is_some_and(|sheet| sheet.focus.is_some()) {
        return;
    }
    let mut key = SURFACE;
    change(s, window, |sheet, _, _| {
        if let Some(way) = sheet.focus.take()
            && way.open_in(sheet.making)
        {
            key = way.key();
        }
        false
    });
    crate::ui::focus_when_shown(tx, key);
}
