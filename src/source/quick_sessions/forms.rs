//! The form that starts a quick session: what each one holds, what it may
//! choose from and when its Send may be pressed.
//!
//! A form belongs to the window that opened it and to one draft of core's
//! ([`OpenDraftId`]), which holds the rules of a first message. It keeps the
//! words and the choices as the person sees them, and hands core every
//! change at once, so what a press sends is what the form shows.
//!
//! - What it may choose from is read over the very link its computer is
//!   ready over ([`reads`]): the computer's projects with their approved
//!   folders, the models of the runner picked, and the computer's three
//!   personas, which core's driver reads. They are read again each time the
//!   form comes into sight, and a choice they no longer offer is taken back.
//! - A new form starts with some choices made: Model Runner and the first
//!   model an account's plan covers, and the first of the three personas.
//!   Its project is the one whose own page the window shows; else it has
//!   none, where the computer opens sessions without one
//!   ([`offers_no_project`]). Where it doesn't, the project of the Fonso the
//!   window shows is chosen, if this computer has it.
//! - Another computer keeps what it can: the persona, by its exact selector,
//!   the program, the model where it is offered there, and a project the
//!   person picked themselves, where that computer has it. Else it has the
//!   first model offered there, and no project, where that is offered.
//! - Send ([`send`]) is pressed for a review core made of exactly what the
//!   form shows. Every change of a word, a choice, a list or the link makes
//!   a new review, and a press for an earlier one sends nothing.

use std::collections::{BTreeMap, BTreeSet};

use crate::source::{programs, reach::WritePlace};
use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::hire::HARNESSES;
use alfonso_core::panes::hire::computers::Reach;
use alfonso_core::panes::projects::placement::{Computers, Labels};
use alfonso_core::panes::quick_sessions::{
    AppliedChoices, ChoiceSlot, OpenDraftId, OpenPicks, OpenPlace, OpenState, OwnerKey, Revision,
    Sessions,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::harness_switch::MODEL_RUNNER;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::quick_sessions::driver::{Driver, PersonaStatus};
use alfonso_core::wire::quick_sessions::{Selector, SlotState, classify_selector};
use rune::TextEdit;

use super::area::{Showing, showing};
use super::readiness::{self, ready_for};
use super::{App, Binding, Conn, Data, Host, Shown, Which};
use crate::source::agent_dialogs::details::Browsed;
use crate::source::projects::paired::destination;

pub(crate) mod reads;
pub(crate) mod send;

use reads::Reads;

/// What a form says beside its Send while its words wait for a model.
pub(crate) const LACKS_MODEL: &str = "Choose a model to send this.";

/// What a form has chosen, each by the exact name the request sends.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Picks {
    pub(crate) owner: Option<OwnerKey>,
    pub(crate) project: Option<String>,
    pub(crate) folder: Option<String>,
    /// Whether No project is chosen: a choice of its own, apart from a
    /// project not chosen yet. `project` is then none, and `folder` is any
    /// folder the person picked on the session's computer, or none for an
    /// empty one which that computer makes for it.
    pub(crate) no_project: bool,
    /// The harness, as Hire names it; its runner follows from it.
    pub(crate) harness: Option<&'static str>,
    pub(crate) model: Option<Selection>,
    /// The persona's exact selector, never its place among the three.
    pub(crate) persona: Option<String>,
}

impl Picks {
    /// The picks as core checks them. A choice not made yet is left empty,
    /// which core refuses, so an earlier choice never stands in for it.
    fn for_core(&self) -> OpenPicks {
        let place = match &self.project {
            Some(id) => OpenPlace::Project {
                id: id.clone(),
                folder: self.folder.clone(),
            },
            None if self.no_project => match &self.folder {
                Some(folder) => OpenPlace::Folder(folder.clone()),
                None => OpenPlace::OwnFolder,
            },
            None => OpenPlace::Unpicked,
        };
        OpenPicks {
            place,
            runner: self.runner().unwrap_or_default().to_owned(),
            harness: self.harness.unwrap_or_default().to_owned(),
            model: self.model.clone(),
            persona: self.persona.clone(),
        }
    }

    /// These choices with `project` for the project, in its first folder.
    fn with_project(&self, project: &reads::Project) -> Self {
        Self {
            project: Some(project.id.clone()),
            folder: project.folders.first().cloned(),
            no_project: false,
            ..self.clone()
        }
    }

    /// These choices with neither a project nor No project chosen, or, where
    /// `none`, with No project and a folder of the session's own.
    fn without_project(&self, none: bool) -> Self {
        Self {
            project: None,
            folder: None,
            no_project: none,
            ..self.clone()
        }
    }

    /// The module that runs the chosen harness.
    pub(crate) fn runner(&self) -> Option<&'static str> {
        self.harness.and_then(super::proof::runner_of)
    }
}

/// The choices a form still makes for itself.
#[derive(Default)]
struct Fills {
    /// Whether the project, or No project, is still to be chosen by the
    /// form: until it was, or the person chose.
    place: bool,
    /// The project to choose if this computer lists it, before No project.
    project: Option<String>,
    /// The project to choose if this computer lists it and opens no session
    /// without one.
    needed: Option<String>,
    /// Whether the runner's first model is chosen with it, as in Hire, until
    /// a model is taken back.
    models: bool,
    /// The model to choose before the first one, if it is offered: the one
    /// the form had on another computer.
    model: Option<Selection>,
    persona: bool,
}

/// Why the form took a choice back, or why its computer refused the
/// session. It stays, with Send locked, until the person makes a choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Model,
    Project,
    NoFolder,
    Folder,
    /// The persona is not installed there.
    PersonaMissing,
    /// The persona can't be used in a quick session there.
    PersonaUnfit,
    /// The runner can't host a session just now.
    Runner,
    /// The spending check failed before the service started the chat.
    SpendingNotChecked,
    /// The session was made and deleted before its chat could open.
    Deleted,
    /// A finished sentence of the computer's own about the folder picked
    /// without a project, shown as it is. Where it `repeats`, the very same
    /// request may go again, since the folder can answer a moment later.
    Said {
        words: String,
        repeats: bool,
    },
    /// Another reason, in the computer's own words if it gave any.
    Other(Option<String>),
}

impl Refused {
    /// Whether it is said under the personas rather than over the message.
    pub(crate) fn of_persona(&self) -> bool {
        matches!(self, Self::PersonaMissing | Self::PersonaUnfit)
    }

    /// Whether it is said under the folder rather than over the message.
    fn of_any_folder(&self) -> bool {
        matches!(self, Self::Said { .. })
    }

    /// Whether Send stays locked until the person makes a choice.
    fn locks(&self) -> bool {
        !matches!(
            self,
            Self::Said { repeats: true, .. } | Self::SpendingNotChecked
        )
    }
}

/// What a review of the form depends on. While none of it changes, the
/// review stands.
#[derive(Clone, Debug, PartialEq)]
struct Basis {
    program_ready: bool,
    edits: u64,
    link: Option<u64>,
    models: Option<(bool, u64)>,
    folders: Option<(bool, u64)>,
    personas: Option<(Revision, bool)>,
    attempt: Option<std::mem::Discriminant<OpenState>>,
    refused: bool,
}

/// One form for a first message.
pub(crate) struct Form {
    /// The number of the window that opened it.
    window: u64,
    /// The message box.
    words: TextEdit,
    picks: Picks,
    /// A routing recommendation is not a pick to carry to another computer.
    recommend_effort: bool,
    fills: Fills,
    /// The project the person picked themselves, which stays chosen on
    /// another computer that has it.
    own_project: Option<String>,
    /// What the persona picked was called when it was picked, for the
    /// sentence that says it is gone.
    persona_title: String,
    refused: Option<Refused>,
    /// Why the system's folder picker gave no answer, until the next choice.
    picker_problem: Option<&'static str>,
    /// Raised by every change of the words or a choice.
    edits: u64,
    basis: Option<Basis>,
    review: Option<send::Review>,
    /// The words and choices the last press sent. The answer to that press
    /// speaks of the form only while it shows exactly these. None again once
    /// that message made a session and the form holds other words or choices,
    /// which are a draft of their own.
    pressed: Option<(String, Picks)>,
    /// The id that message goes under, and when the person pressed for it.
    message: Option<(String, i64)>,
    /// Whether that press's end is still to be acted on.
    awaited: bool,
    /// Stops the last press's request from leaving once its link changed.
    out: Option<send::Out>,
    /// The room under its program that a missing model's line took.
    pub(crate) rooms: crate::dialog::empty_models::Rooms<(Option<&'static str>, Option<OwnerKey>)>,
}

impl Form {
    pub(crate) fn words(&self) -> &TextEdit {
        &self.words
    }

    /// Whether it says nothing yet.
    fn blank(&self) -> bool {
        self.words.text.trim().is_empty()
    }

    /// What the person still has to choose before the words in the box can go,
    /// the first in the form's own order. None while the form is about to choose
    /// it, and while the box is empty: then nobody wonders why Send takes no
    /// press.
    pub(crate) fn lacks(&self) -> Option<&'static str> {
        let (picks, fills) = (&self.picks, &self.fills);
        let placed = picks.project.is_some() || picks.no_project;
        let words = if self.blank() {
            return None;
        } else if picks.owner.is_none() {
            "Choose a computer to send this."
        } else if !placed && !fills.place {
            "Choose a project to send this."
        } else if picks.model.is_none() && !fills.models {
            LACKS_MODEL
        } else if picks.persona.is_none() && !fills.persona {
            "Choose a persona to send this."
        } else {
            return None;
        };
        Some(words)
    }

    pub(crate) fn picks(&self) -> &Picks {
        &self.picks
    }

    pub(crate) fn model_for_picker(&self) -> Option<Selection> {
        let mut picked = self.picks.model.clone()?;
        if self.recommend_effort {
            picked.variant = None;
        }
        Some(picked)
    }

    /// The review a press on Send now would use, if Send may be pressed.
    pub(crate) fn review(&self) -> Option<u64> {
        self.review.as_ref().map(|review| review.number)
    }

    fn changed(&mut self) {
        self.edits += 1;
        self.review = None;
        self.basis = None;
    }

    /// Makes `next` the choices; whether that changed any.
    fn set(&mut self, next: Picks) -> bool {
        let differs = self.picks != next;
        if differs {
            self.picks = next;
            self.changed();
        }
        differs
    }

    /// Whether what was refused keeps the form from being sent.
    fn locked(&self) -> bool {
        self.refused.as_ref().is_some_and(Refused::locks)
    }

    /// Takes a choice back because of `why`.
    fn take_back(&mut self, next: Picks, why: Refused) {
        self.set(next);
        self.basis = None;
        self.review = None;
        self.refused = Some(why);
    }

    /// Whether the form shows exactly the words and choices the last press
    /// sent, also after a change that was undone since.
    fn as_pressed(&self) -> bool {
        self.pressed
            .as_ref()
            .is_some_and(|(words, picks)| *words == self.words.text && *picks == self.picks)
    }

    /// The computer the last press sent to, which the form may have left
    /// since.
    fn asked(&self) -> Option<&OwnerKey> {
        self.pressed.as_ref()?.1.owner.as_ref()
    }

    /// Brings the choices to what was read: takes back each one no longer
    /// offered, then makes those a new form still makes for itself. Whether
    /// anything changed.
    fn follow(&mut self, engine: &Sessions, reads: &Reads) -> bool {
        let Some(owner) = self.picks.owner.clone() else {
            return false;
        };
        let before = self.edits;
        let offers_none = offers_no_project(engine, &owner);
        // The computer stopped offering it. The field says that a project is
        // to be chosen, which is all there is to say.
        if self.picks.no_project && offers_none == Some(false) {
            self.set(self.picks.without_project(false));
        }
        self.choose_place(reads.projects(&owner), offers_none);
        if let Some(projects) = reads.projects(&owner)
            && let Some(picked) = &self.picks.project
        {
            match projects.iter().find(|project| &project.id == picked) {
                None => {
                    self.own_project = None;
                    self.take_back(self.picks.without_project(false), Refused::Project);
                }
                Some(project)
                    if self
                        .picks
                        .folder
                        .as_ref()
                        .is_some_and(|folder| !project.folders.contains(folder)) =>
                {
                    let next = Picks {
                        folder: None,
                        ..self.picks.clone()
                    };
                    if project.folders.is_empty() {
                        // The Folder row and its own notice say so.
                        self.set(next);
                    } else {
                        self.take_back(next, Refused::Folder);
                    }
                }
                Some(_) => {}
            }
        }
        if let Some(harness) = self.picks.harness
            && let Some(models) = reads.models(&owner, harness)
        {
            match self.model_for_picker() {
                Some(model) if !models.offers(&model) => {
                    // The person chooses what stands in for it.
                    self.fills.models = false;
                    self.take_back(
                        Picks {
                            model: None,
                            ..self.picks.clone()
                        },
                        Refused::Model,
                    );
                }
                None if self.fills.models => {
                    let had = self.fills.model.take();
                    let model = had
                        .filter(|model| models.offers(model))
                        .or_else(|| models.first());
                    self.recommend_effort =
                        model.as_ref().is_some_and(|model| model.variant.is_none());
                    self.set(Picks {
                        model: model.map(|model| models.with_recommended_effort(model)),
                        ..self.picks.clone()
                    });
                }
                Some(model) if self.recommend_effort => {
                    self.set(Picks {
                        model: Some(models.with_recommended_effort(model)),
                        ..self.picks.clone()
                    });
                }
                _ => {}
            }
        }
        if self.fills.persona
            && let Some(choices) = verified(engine, &owner)
        {
            self.fills.persona = false;
            let first = &choices.slots()[0];
            if self.picks.persona.is_none() && whole(first) {
                self.persona_title = title(first);
                self.set(Picks {
                    persona: Some(first.slot.persona.clone()),
                    ..self.picks.clone()
                });
            }
        }
        self.edits != before
    }

    /// Makes the choice of a project a form still makes for itself, once what
    /// it rests on was read: the computer's `projects`, and whether it opens
    /// sessions without one.
    fn choose_place(&mut self, projects: Option<&[reads::Project]>, offers_none: Option<bool>) {
        if !self.fills.place {
            return;
        }
        let listed = |wanted: &str| Some(projects?.iter().find(|project| project.id == wanted));
        if let Some(wanted) = &self.fills.project {
            match listed(wanted) {
                None => return,
                Some(Some(project)) => {
                    let next = self.picks.with_project(project);
                    self.fills.place = false;
                    self.set(next);
                    return;
                }
                Some(None) => {
                    // The person's own pick from another computer is gone
                    // with it: no later computer brings it back.
                    self.own_project = None;
                    self.fills.project = None;
                }
            }
        }
        let Some(offers_none) = offers_none else {
            return;
        };
        if offers_none {
            self.fills.place = false;
            self.set(self.picks.without_project(true));
        } else if let Some(wanted) = &self.fills.needed {
            let Some(found) = listed(wanted) else {
                return;
            };
            self.fills.place = false;
            if let Some(project) = found {
                let next = self.picks.with_project(project);
                self.set(next);
            }
        } else {
            self.fills.place = false;
        }
    }
}

/// Whether `owner` opens a session without a project, by its latest answer
/// about its personas on the link it has now; none until it answered. Every
/// computer says it in that answer, this one and a paired one alike, because
/// a paired computer's catalog names no capabilities. A computer that says
/// nothing of it doesn't.
fn offers_no_project(engine: &Sessions, owner: &OwnerKey) -> Option<bool> {
    verified(engine, owner).map(AppliedChoices::opens_without_project)
}

/// `owner`'s three personas, once a read on its link now has given them.
fn verified<'a>(engine: &'a Sessions, owner: &OwnerKey) -> Option<&'a AppliedChoices> {
    engine
        .persona_choices(owner)
        .filter(|choices| choices.is_verified())
}

/// Whether `slot` names its persona in full: a private persona's selector
/// must carry the digest of its exact version.
pub(crate) fn whole(slot: &ChoiceSlot) -> bool {
    classify_selector(&slot.slot.persona) != Selector::MalformedPrivate
}

/// What `slot` is called: the title its computer gives, or, where that is
/// only the selector again, the persona's own name in it.
pub(crate) fn title(slot: &ChoiceSlot) -> String {
    title_of(&slot.slot.title, &slot.slot.persona)
}

/// What the persona `persona` is called where its computer gives it `title`,
/// as [`title`] says.
pub(super) fn title_of(title: &str, persona: &str) -> String {
    if title.trim().is_empty() || title == persona {
        super::chats::persona_name(persona)
    } else {
        title.to_owned()
    }
}

/// The forms of every window, and what they read.
#[derive(Default)]
pub(crate) struct Forms {
    /// The forms each window opened, by window number. They stay until the
    /// window closes or their session's chat opens; one with no words goes
    /// with the area it stands in.
    windows: BTreeMap<u64, Vec<OpenDraftId>>,
    /// The last draft id given to a form; ids are never given twice.
    last: u64,
    held: BTreeMap<OpenDraftId, Form>,
    reads: Reads,
    /// The forms some window shows on screen, as the last pass found them.
    in_sight: BTreeSet<OpenDraftId>,
    answers: Vec<send::Answer>,
    /// The sessions made since, for each form's own window to open.
    opened: Vec<send::Opened>,
    last_review: u64,
    /// The last number given to a folder browser opened from a form, and the
    /// answers to their reads that no window has taken yet.
    last_browser: u64,
    browsed: Vec<(u64, u64, Browsed)>,
    /// The keys and message ids a test's requests go out under, in order, in
    /// place of fresh ones, so what goes out can be compared with a
    /// recording.
    #[cfg(test)]
    pub(crate) next_ids: std::collections::VecDeque<String>,
}

impl Forms {
    /// Whether a form out of sight still keeps words the person can come back
    /// to.
    pub(crate) fn holds_words(&self) -> bool {
        self.held.values().any(|form| !form.blank())
    }

    /// Whether a form that window `window` opened holds words.
    pub(crate) fn holds_words_in(&self, window: u64) -> bool {
        let mut own = self.held.values().filter(|form| form.window == window);
        own.any(|form| !form.blank())
    }

    /// The computers whose personas the forms in sight show.
    pub(super) fn personas(&self) -> impl Iterator<Item = &OwnerKey> {
        self.in_sight
            .iter()
            .filter_map(|id| self.held.get(id)?.picks.owner.as_ref())
    }

    /// Whether a window shows a form, which needs the directory that names
    /// this computer.
    pub(super) fn shown(&self) -> bool {
        !self.in_sight.is_empty()
    }

    fn new_id(&mut self) -> String {
        #[cfg(test)]
        if let Some(id) = self.next_ids.pop_front() {
            return id;
        }
        alfonso_core::wire::outbox::new_id()
    }

    /// Lets go of form `id`; its draft is core's to close.
    fn drop_form(&mut self, id: OpenDraftId) {
        self.held.remove(&id);
        self.in_sight.remove(&id);
        for ids in self.windows.values_mut() {
            ids.retain(|held| *held != id);
        }
    }

    /// Takes the forms window `number` opened, as it closes.
    pub(super) fn take_window(&mut self, number: u64) -> Vec<OpenDraftId> {
        let ids = self.windows.remove(&number).unwrap_or_default();
        for id in &ids {
            self.held.remove(id);
            self.in_sight.remove(id);
        }
        self.opened.retain(|opened| opened.window != number);
        ids
    }
}

/// Makes a new form for window `which`, on `owner` if it is given, with a
/// draft id no form had before.
pub(super) fn create(s: &mut App, which: impl Which, owner: Option<OwnerKey>) -> OpenDraftId {
    let project = crate::panes::projects::page_shown(s, which);
    // Where a project is needed, the window's Fonso says which one the person
    // works in; this computer's own list decides whether the form may choose
    // it.
    let here = Shown::peek(&s.data.project_computers).this_computer();
    let needed = owner
        .as_ref()
        .filter(|owner| here == Some(owner.as_str()))
        .and_then(|_| s.agent(s.current_agent(which)?)?.project_id.clone());
    let window = s.windows.number(which);
    let Host { engine, forms, .. } = &mut s.data.quick_sessions;
    forms.last += 1;
    let id = OpenDraftId::new(forms.last);
    if let Some(owner) = &owner {
        engine.create_open_draft(id, owner.clone(), String::new());
    }
    forms.windows.entry(window).or_default().push(id);
    forms.held.insert(
        id,
        Form {
            window,
            words: TextEdit::default(),
            picks: Picks {
                owner,
                harness: Some(MODEL_RUNNER),
                ..Picks::default()
            },
            recommend_effort: false,
            fills: Fills {
                place: true,
                project,
                needed,
                models: true,
                model: None,
                persona: true,
            },
            own_project: None,
            persona_title: String::new(),
            refused: None,
            picker_problem: None,
            edits: 0,
            basis: None,
            review: None,
            pressed: None,
            message: None,
            awaited: false,
            out: None,
            rooms: Default::default(),
        },
    );
    id
}

/// The forms window `which` opened whose Send was pressed and led to no
/// chat, the oldest first: its message has no answer yet, got no clear one,
/// was refused, never left this computer, or made another session than it
/// asked for or one deleted since. Each keeps its words, and says what became
/// of them, for the person to come back to. A form whose Send was never
/// pressed is not one of them: New opens it again ([`unsent`]).
pub(super) fn unsettled(s: &App, which: impl Which) -> Vec<OpenDraftId> {
    let forms = &s.data.quick_sessions.forms;
    let sent = |id: &OpenDraftId| {
        forms
            .held
            .get(id)
            .is_some_and(|form| form.pressed.is_some())
    };
    let opened = forms.windows.get(&s.windows.number(which));
    opened.into_iter().flatten().copied().filter(sent).collect()
}

/// The form window `which` opened last of those that hold words and whose Send
/// was never pressed, but for `shown`, the one it shows: what New opens again.
/// Nothing else leads back to it once the area it was written in closed.
pub(super) fn unsent(
    s: &App,
    which: impl Which,
    shown: Option<OpenDraftId>,
) -> Option<OpenDraftId> {
    let forms = &s.data.quick_sessions.forms;
    let opened = forms.windows.get(&s.windows.number(which))?;
    opened.iter().rev().copied().find(|id| {
        Some(*id) != shown
            && forms
                .held
                .get(id)
                .is_some_and(|form| form.pressed.is_none() && !form.blank())
    })
}

/// Lets go of the forms window `which` opened that hold no words and whose
/// Send was never pressed: nothing opens one again.
pub(super) fn drop_blank(s: &mut App, which: impl Which) {
    let forms = &s.data.quick_sessions.forms;
    let opened = forms.windows.get(&s.windows.number(which));
    let blank: Vec<OpenDraftId> = opened
        .into_iter()
        .flatten()
        .copied()
        .filter(|id| {
            forms
                .held
                .get(id)
                .is_some_and(|form| form.pressed.is_none() && form.blank())
        })
        .collect();
    for id in blank {
        let host = &mut s.data.quick_sessions;
        host.forms.drop_form(id);
        host.engine.close_open_draft(id);
    }
}

/// Whether window `which` shows a form for a first message.
pub(crate) fn shown_in(s: &App, which: impl Which) -> bool {
    matches!(
        super::area::showing(s, which),
        Some(super::area::Showing::Form(_))
    )
}

/// The form of draft `id`, while its window keeps it.
pub(crate) fn form(s: &App, id: OpenDraftId) -> Option<&Form> {
    s.data.quick_sessions.forms.held.get(&id)
}

/// The message box of form `id`, to edit. [`edited`] follows each edit.
pub(crate) fn words_mut(s: &mut App, id: OpenDraftId) -> Option<&mut TextEdit> {
    s.data
        .quick_sessions
        .forms
        .held
        .get_mut(&id)
        .map(|form| &mut form.words)
}

/// The person changed the words of form `id`.
pub(crate) fn edited(s: &mut App, id: OpenDraftId) {
    let Host { engine, forms, .. } = &mut s.data.quick_sessions;
    let Some(form) = forms.held.get_mut(&id) else {
        return;
    };
    engine.set_open_text(id, form.words.text.clone());
    form.changed();
    sync(s, id);
    note_keys(s);
}

/// Makes a choice in form `id`: `next` gives the choices from those now and
/// what was read, or none when the choice isn't offered. Any choice made,
/// even the same one again, ends what the form said of a refused one.
fn choose(
    s: &mut App,
    id: OpenDraftId,
    next: impl FnOnce(&mut Form, &Sessions, &Reads) -> Option<Picks>,
) {
    let Host { engine, forms, .. } = &mut s.data.quick_sessions;
    let Forms { held, reads, .. } = forms;
    let Some(form) = held.get_mut(&id) else {
        return;
    };
    let Some(next) = next(form, engine, reads) else {
        return;
    };
    form.set(next);
    form.picker_problem = None;
    if form.refused.take().is_some() {
        form.basis = None;
    }
    sync(s, id);
    note_keys(s);
    // What the choice needs read is read from the poll.
    s.wake_for_poll();
}

/// A computer the form's Computer list names.
pub(crate) struct Choice {
    /// The computer, once the app can tell which one it is.
    pub(crate) owner: Option<OwnerKey>,
    pub(crate) label: String,
    /// Whether a session can start there now, or why not.
    pub(crate) reach: Reach,
}

/// Every computer the form's list names, each as the form's field names it:
/// this one first, then every paired one by name, whether or not it can be
/// picked now. The order never rests on how a computer stands, so that no
/// row moves when one answers.
pub(crate) fn computers(s: &App) -> Vec<Choice> {
    let directory = Shown::peek(&s.data.project_computers);
    let entries = s.data.links.paired_entries();
    let known = Computers::new(directory.this_computer(), entries.iter().copied());
    let here = known.this_computer().map(OwnerKey::new);
    with_labels(s, |labels| {
        let first = Choice {
            label: labels.here().to_owned(),
            reach: readiness::reach(s, here.as_ref(), None),
            owner: here,
        };
        let mut paired: Vec<Choice> = entries
            .iter()
            .filter_map(|entry| {
                let candidate = known
                    .candidates()
                    .iter()
                    .find(|candidate| candidate.fingerprint == entry.fingerprint);
                let owner = candidate.map(|candidate| OwnerKey::new(candidate.machine));
                // One whose id another computer has, too, can't be told from
                // it, so nothing said of it would be sure.
                if owner.is_none() && entry.box_id.is_some() {
                    return None;
                }
                let label = candidate
                    .and_then(|candidate| labels.peer(candidate.machine))
                    .or_else(|| s.data.computer_label(entry.fingerprint))?;
                Some(Choice {
                    label: label.to_owned(),
                    reach: readiness::reach(s, owner.as_ref(), Some(entry.fingerprint)),
                    owner,
                })
            })
            .collect();
        paired.sort_by_cached_key(|choice| choice.label.to_lowercase());
        std::iter::once(first).chain(paired).collect()
    })
}

/// How the computer `owner` can be reached for a quick session now.
fn reach_of(s: &App, owner: &OwnerKey) -> Reach {
    let directory = Shown::peek(&s.data.project_computers);
    let known = Computers::new(directory.this_computer(), s.data.links.paired_entries());
    let candidate = known
        .candidates()
        .iter()
        .find(|candidate| candidate.machine == owner.as_str());
    match candidate {
        Some(candidate) => readiness::reach(s, Some(owner), Some(candidate.fingerprint)),
        None if known.this_computer() == Some(owner.as_str()) => {
            readiness::reach(s, Some(owner), None)
        }
        None => Reach::Away,
    }
}

/// Gives `name` what each computer is called.
fn with_labels<T>(s: &App, name: impl FnOnce(&Labels) -> T) -> T {
    let directory = Shown::peek(&s.data.project_computers);
    let computers = Computers::new(directory.this_computer(), s.data.links.paired_entries());
    name(&Labels::new(
        &computers,
        s.data.computer_names(),
        directory.directory(),
    ))
}

/// The computer `owner` as the form's Computer field names it: "Studio ·
/// This computer", or a paired computer's name.
pub(crate) fn computer_label(s: &App, owner: &OwnerKey) -> String {
    with_labels(s, |labels| {
        labels
            .machine(owner.as_str())
            .map_or_else(|| "The computer".to_owned(), str::to_owned)
    })
}

/// What the computer `owner` of a session is called, where the session's row
/// names it `sent`.
pub(crate) fn owner_called(s: &App, owner: &OwnerKey, sent: &str) -> String {
    let called = s.data.machines().label(owner.as_str(), Some(sent));
    called.unwrap_or_else(|| "The computer".to_owned())
}

pub(crate) fn model_computer(s: &App, owner: &OwnerKey) -> Option<String> {
    let here = Shown::peek(&s.data.project_computers).this_computer();
    (here != Some(owner.as_str())).then(|| computer_label(s, owner))
}

/// The person answered a request to let this computer's routing see withheld
/// keys: the lists that are empty because it couldn't see them are read again.
pub(in crate::source) fn keys_answered(data: &mut Data) {
    let here = Shown::peek(&data.project_computers).this_computer();
    if let Some(here) = here.map(OwnerKey::new) {
        data.quick_sessions.forms.reads.reread_withheld(&here);
    }
}

/// The harnesses on this computer whose program was installed only just now,
/// so that routing hasn't looked at it yet.
#[derive(Default)]
pub(super) struct NewPrograms {
    here: Option<OwnerKey>,
    harnesses: Vec<&'static str>,
    routing: Option<String>,
}

impl NewPrograms {
    fn of(s: &App, now: std::time::Instant) -> Self {
        use alfonso_core::panes::harness_install::chat_program;
        let programs = &Shown::peek(&s.data.harness_programs).programs;
        let new = |harness: &&&'static str| {
            chat_program(harness).is_some_and(|program| programs.just_ready(program, now))
        };
        let here = Shown::peek(&s.data.project_computers).this_computer();
        Self {
            here: here.map(OwnerKey::new),
            routing: s
                .data
                .module_names
                .running_version(Op::RoutingSettingsPage.module())
                .map(str::to_owned),
            harnesses: alfonso_core::panes::hire::HARNESSES
                .iter()
                .filter(new)
                .copied()
                .collect(),
        }
    }

    fn has(&self, owner: &OwnerKey, harness: &str) -> bool {
        self.here.as_ref() == Some(owner) && self.harnesses.contains(&harness)
    }
}

/// Puts form `id` on computer `owner`. Everything chosen on another
/// computer goes but the persona's selector. Of the rest the form chooses
/// only the project again: the one the person picked, where this computer
/// has it, else No project, where that is offered.
pub(crate) fn pick_computer(s: &mut App, id: OpenDraftId, owner: &OwnerKey) {
    if ready_for(s, owner).is_none() {
        return;
    }
    let Host { engine, forms, .. } = &mut s.data.quick_sessions;
    let Some(form) = forms.held.get_mut(&id) else {
        return;
    };
    let had = form.picks.owner.is_some();
    if form.picks.owner.as_ref() != Some(owner) {
        if had {
            engine.set_open_owner(id, owner.clone());
        } else {
            engine.create_open_draft(id, owner.clone(), form.words.text.clone());
        }
    }
    let owner = owner.clone();
    choose(s, id, move |form, _, _| {
        if form.picks.owner.as_ref() == Some(&owner) {
            return Some(form.picks.clone());
        }
        if had {
            form.fills = Fills {
                place: true,
                project: form.own_project.clone(),
                models: true,
                model: form.model_for_picker(),
                ..Fills::default()
            };
        }
        Some(Picks {
            persona: form.picks.persona.clone(),
            harness: form.picks.harness.or(Some(MODEL_RUNNER)),
            owner: Some(owner),
            ..Picks::default()
        })
    });
    see(s, id);
}

/// Chooses project `project` in form `id`, with the first folder it lets
/// quick sessions use, which the form shows.
pub(crate) fn pick_project(s: &mut App, id: OpenDraftId, project: &str) {
    choose(s, id, |form, _, reads| {
        let projects = reads.projects(form.picks.owner.as_ref()?)?;
        let found = projects.iter().find(|one| one.id == project)?;
        form.fills.place = false;
        form.own_project = Some(found.id.clone());
        if form.picks.project.as_deref() == Some(project) && form.picks.folder.is_some() {
            return Some(form.picks.clone());
        }
        Some(form.picks.with_project(found))
    });
}

/// Chooses No project in form `id`, while its computer opens sessions
/// without one.
pub(crate) fn pick_no_project(s: &mut App, id: OpenDraftId) {
    choose(s, id, |form, engine, _| {
        offers_no_project(engine, form.picks.owner.as_ref()?)?.then(|| {
            form.fills.place = false;
            form.own_project = None;
            form.picks.without_project(true)
        })
    });
}

/// How any folder is picked for a session without a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AnyFolder {
    /// In the system's folder picker, which shows this computer's folders.
    Here,
    /// In the app's own folder browser, on the paired computer with this
    /// fingerprint.
    On(String),
}

/// How form `id`, with No project chosen, may be given any folder of its
/// computer. None for a paired computer that doesn't share its folders.
pub(crate) fn any_folder(s: &App, id: OpenDraftId) -> Option<AnyFolder> {
    let form = form(s, id).filter(|form| form.picks.no_project)?;
    let owner = form.picks.owner.as_ref()?;
    if Shown::peek(&s.data.project_computers).this_computer() == Some(owner.as_str()) {
        return Some(AnyFolder::Here);
    }
    let Conn::Paired { fingerprint, .. } = &ready_for(s, owner)?.binding.conn else {
        return None;
    };
    let to = destination(s, fingerprint)?;
    (to.catalog.offer(&to.binding, Op::CoreFolderBrowse) == Offer::Shared)
        .then(|| AnyFolder::On(fingerprint.clone()))
}

/// The system's folder picker, opened from form `id` for a session without a
/// project, answered with a folder, with none when it was cancelled, or with
/// why it couldn't be used. An answer that comes once the form has another
/// computer or a project chosen changes nothing. Whether a folder was taken.
pub(crate) fn folder_picked(
    s: &mut App,
    id: OpenDraftId,
    answer: Result<Option<std::path::PathBuf>, &'static str>,
) -> bool {
    if any_folder(s, id) != Some(AnyFolder::Here) {
        return false;
    }
    match answer {
        Err(words) => {
            if let Some(form) = s.data.quick_sessions.forms.held.get_mut(&id) {
                form.picker_problem = Some(words);
            }
            false
        }
        // A path that isn't text can't be sent.
        Ok(path) => match path.and_then(|path| path.into_os_string().into_string().ok()) {
            Some(path) => {
                pick_any_folder(s, id, path);
                true
            }
            None => false,
        },
    }
}

/// Chooses `folder`, any folder of its computer, in form `id`, which has No
/// project chosen.
pub(crate) fn pick_any_folder(s: &mut App, id: OpenDraftId, folder: String) {
    choose(s, id, |form, _, _| {
        form.picks.no_project.then(|| Picks {
            folder: Some(folder),
            ..form.picks.clone()
        })
    });
}

/// A number no folder browser had before.
pub(crate) fn next_browser(s: &mut App) -> u64 {
    let forms = &mut s.data.quick_sessions.forms;
    forms.last_browser += 1;
    forms.last_browser
}

/// Keeps the answer to read `request` of the folder browser numbered
/// `browser` until the window's poll takes it.
pub(crate) fn browsed(data: &mut Data, browser: u64, request: u64, answer: Browsed) {
    data.quick_sessions
        .forms
        .browsed
        .push((browser, request, answer));
}

pub(crate) fn take_browsed(s: &mut App) -> Vec<(u64, u64, Browsed)> {
    if s.data.quick_sessions.forms.browsed.is_empty() {
        return Vec::new();
    }
    std::mem::take(&mut s.data.quick_sessions.forms.browsed)
}

/// Whether form `id`'s computer said that a session there needs a project.
pub(crate) fn needs_project(s: &App, id: OpenDraftId) -> bool {
    form(s, id)
        .and_then(|form| form.picks.owner.as_ref())
        .filter(|owner| ready_for(s, owner).is_some())
        .and_then(|owner| offers_no_project(&s.data.quick_sessions.engine, owner))
        == Some(false)
}

/// What a form without a project says under its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderNote {
    pub(crate) words: String,
    pub(crate) then: Then,
}

/// What the person can do about it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    /// Send the same request again, as this review of it says, if it may go
    /// now.
    Again(Option<u64>),
    /// Pick another folder.
    Pick,
}

/// What form `id` says of the folder picked without a project, if anything.
pub(crate) fn folder_note(s: &App, id: OpenDraftId) -> Option<FolderNote> {
    let form = form(s, id).filter(|form| form.picks.no_project)?;
    if let Some(words) = form.picker_problem {
        return Some(FolderNote {
            words: words.to_owned(),
            then: Then::Pick,
        });
    }
    let Some(Refused::Said { words, repeats }) = &form.refused else {
        return None;
    };
    Some(FolderNote {
        words: words.clone(),
        then: if *repeats {
            Then::Again(form.review().filter(|_| form.as_pressed()))
        } else {
            Then::Pick
        },
    })
}

/// Whether form `id`'s computer opens sessions without a project, so that
/// its list of projects begins with that choice.
pub(crate) fn may_have_no_project(s: &App, id: OpenDraftId) -> bool {
    form(s, id)
        .and_then(|form| form.picks.owner.as_ref())
        .and_then(|owner| offers_no_project(&s.data.quick_sessions.engine, owner))
        == Some(true)
}

/// Whether form `id` still waits for its computer's answer to choose a
/// project, or none, for itself.
pub(crate) fn choosing_project(s: &App, id: OpenDraftId) -> bool {
    form(s, id).is_some_and(|form| {
        form.fills.place
            && form.picks.owner.as_ref().is_some_and(|owner| {
                ready_for(s, owner).is_some() && personas(s, owner) != PersonaStatus::Failed
            })
    })
}

/// Chooses folder `folder` of the project chosen in form `id`.
pub(crate) fn pick_folder(s: &mut App, id: OpenDraftId, folder: &str) {
    choose(s, id, |form, _, reads| {
        let project = reads.project(&form.picks)?;
        project
            .folders
            .iter()
            .any(|one| one == folder)
            .then(|| Picks {
                folder: Some(folder.to_owned()),
                ..form.picks.clone()
            })
    });
}

/// Chooses the harness at `at` of Hire's list in form `id`. Another runner
/// has other models, so the model goes with it.
pub(crate) fn pick_runner(s: &mut App, id: OpenDraftId, at: usize) {
    if let Some(&harness) = HARNESSES.get(at) {
        pick_program(s, id, harness);
    }
}

pub(crate) fn pick_program(s: &mut App, id: OpenDraftId, harness: &'static str) {
    let reread = form(s, id)
        .filter(|form| form.picks.harness != Some(harness))
        .and_then(|form| form.picks.owner.clone());
    choose(s, id, |form, _, _| {
        if form.picks.harness == Some(harness) {
            return Some(form.picks.clone());
        }
        form.fills.models = true;
        form.fills.model = None;
        Some(Picks {
            harness: Some(harness),
            model: None,
            ..form.picks.clone()
        })
    });
    if let Some(owner) = reread {
        s.data
            .quick_sessions
            .forms
            .reads
            .reread_models(&owner, harness);
    }
}

/// Chooses `model` in form `id`, with the effort and the level it names, while
/// the runner chosen offers it so. Whether the form holds it now.
pub(crate) fn pick_model(s: &mut App, id: OpenDraftId, model: &Selection) -> bool {
    let mut taken = false;
    choose(s, id, |form, _, reads| {
        let models = reads.models(form.picks.owner.as_ref()?, form.picks.harness?)?;
        models.offers(model).then(|| {
            taken = true;
            form.recommend_effort = model.variant.is_none();
            Picks {
                model: Some(models.with_recommended_effort(model.clone())),
                ..form.picks.clone()
            }
        })
    });
    taken
}

/// Chooses the persona with exactly the selector `persona` in form `id`: one
/// of its computer's three as last read there, named in full.
pub(crate) fn pick_persona(s: &mut App, id: OpenDraftId, persona: &str) {
    choose(s, id, |form, engine, _| {
        let slot = verified(engine, form.picks.owner.as_ref()?)?
            .slots()
            .iter()
            .find(|slot| slot.slot.persona == persona && whole(slot))?;
        form.fills.persona = false;
        form.persona_title = title(slot);
        Some(Picks {
            persona: Some(persona.to_owned()),
            ..form.picks.clone()
        })
    });
}

/// Reads what form `id` chooses from again, as it comes into sight, moves to
/// another computer or its person asks.
fn see(s: &mut App, id: OpenDraftId) {
    let host = &mut s.data.quick_sessions;
    let Some(form) = host.forms.held.get(&id) else {
        return;
    };
    let Some(owner) = form.picks.owner.clone() else {
        return;
    };
    let harness = form.picks.harness;
    host.forms.reads.see(&owner, harness);
    host.refresh.insert(owner);
}

/// Check again under a list that couldn't be read: every list form `id`
/// chooses from is read again. Nothing is written.
pub(crate) fn read_again(s: &mut App, id: OpenDraftId) {
    see(s, id);
    s.wake_for_poll();
}

/// Notes which forms some window shows on screen, before the pass takes the
/// links. A form that just came into sight reads what it chooses from again.
pub(super) fn note_sight(s: &mut App) {
    if s.data.quick_sessions.forms.held.is_empty() {
        return;
    }
    let now: BTreeSet<OpenDraftId> = s
        .windows
        .ids()
        .into_iter()
        .filter(|&window| s.windows.get(window).on_screen)
        .filter_map(|window| match showing(s, window) {
            Some(Showing::Form(id)) => Some(id),
            _ => None,
        })
        .collect();
    let forms = &mut s.data.quick_sessions.forms;
    let came: Vec<OpenDraftId> = now.difference(&forms.in_sight).copied().collect();
    forms.in_sight = now;
    for id in came {
        see(s, id);
    }
}

/// Brings every form to the links and answers as the pass left them: takes
/// what was read, takes back or makes choices, reads what is due, and acts
/// on the ends of the messages sent. Whether what a window shows changed.
pub(super) fn poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    // A running session's model is picked from the lists forms pick from.
    let pickers = crate::dialog::choose_model::over_sessions(s);
    let forms = &s.data.quick_sessions.forms;
    if forms.held.is_empty() && pickers.is_empty() && forms.reads.is_empty() {
        return false;
    }
    let owners: BTreeSet<OwnerKey> = s
        .data
        .quick_sessions
        .forms
        .held
        .values()
        .filter_map(|form| form.picks.owner.clone())
        .collect();
    let routes: BTreeMap<OwnerKey, Binding> = owners
        .iter()
        .chain(pickers.iter().map(|(owner, _)| owner))
        .filter_map(|owner| Some((owner.clone(), ready_for(s, owner)?.binding.clone())))
        .collect();
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let now = crate::gate::now(s);
    let new_programs = NewPrograms::of(s, now);
    let Host { engine, forms, .. } = &mut s.data.quick_sessions;
    let Forms {
        held,
        reads,
        in_sight,
        ..
    } = forms;
    let mut changed = reads.take(&routes, &new_programs, now);
    for (id, form) in held.iter_mut() {
        if let Some(out) = &form.out {
            out.follow(&routes);
        }
        // A message without an answer keeps the choices it was sent with, also
        // where a list offers them no longer, and so does one whose session
        // was found, until its chat opens: a form that no longer shows what
        // was sent opens none. A form that says why nothing opened is one to
        // choose in again.
        let sent = matches!(
            engine.open_state(*id),
            Some(OpenState::Sending | OpenState::Ambiguous | OpenState::Confirmed { .. })
        );
        if !(sent && form.refused.is_none() && form.as_pressed()) {
            changed |= form.follow(engine, reads);
        }
        if in_sight.contains(id)
            && let Some(owner) = &form.picks.owner
        {
            reads.want(owner, form.picks.harness);
            if let Some(harness) = form.picks.harness
                && new_programs.has(owner, harness)
            {
                reads.read_for_a_new_program(owner, harness);
            }
            reads.retry_pending(owner, form.picks.harness, now, tx);
        }
    }
    for (owner, harness) in &pickers {
        reads.want(owner, Some(harness));
        reads.retry_pending(owner, Some(harness), now, tx);
    }
    reads.start(live, &routes, &owners);
    let ids: Vec<OpenDraftId> = held.keys().copied().collect();
    for &id in &ids {
        changed |= sync(s, id);
    }
    changed |= send::ended(s, &ids);
    changed |= note_keys(s);
    // The menu and the empty-list button occupy different paths in the form.
    let which = tx.window_key();
    if *s.windows.get(which).window_active
        && tx.focused() == Some(crate::rail::quick_form::NO_MODEL_OPEN)
        && let Some(super::area::Showing::Form(id)) = super::area::showing(s, which)
        && let Some((owner, harness)) =
            form(s, id).and_then(|form| form.picks.owner.as_ref().zip(form.picks.harness))
        && lists(s)
            .models(owner, harness)
            .is_some_and(|models| !models.is_empty())
    {
        crate::ui::focus_when_shown(tx, crate::rail::quick_form::MODEL);
    }
    changed
}

pub(crate) fn program_place(s: &App, picks: &Picks) -> Option<WritePlace> {
    let binding = ready_for(s, picks.owner.as_ref()?)?.binding;
    match &binding.conn {
        Conn::Here(_) => Some(WritePlace::Here),
        Conn::Paired { fingerprint, .. } => Some(WritePlace::Paired {
            fingerprint: fingerprint.clone(),
            number: s.data.computer_bindings.get(fingerprint)?.number,
        }),
    }
}

/// The selected program's caption can stay in sight even while the catalog
/// is refreshed and the form cannot send to that computer.
pub(crate) fn program_label(s: &App, picks: &Picks, harness: &str) -> String {
    if let Some(place) = program_place(s, picks) {
        return programs::label(s, &place, harness, true);
    }
    if picks.owner.as_ref().is_some_and(|owner| {
        Shown::peek(&s.data.project_computers).this_computer() == Some(owner.as_str())
    }) && let Some(label) = programs::local_label(s, harness, true)
    {
        return label;
    }
    alfonso_core::model::harness_name(harness)
}

pub(crate) fn program_places(s: &App, places: &mut std::collections::HashSet<WritePlace>) {
    for form in s.data.quick_sessions.forms.held.values() {
        if let Some(place) = program_place(s, &form.picks) {
            places.insert(place);
        }
    }
}

fn can_start(s: &App, picks: &Picks) -> bool {
    let Some(harness) = picks.harness else {
        return false;
    };
    program_place(s, picks).is_some_and(|place| programs::list(s, &place).allows(harness, true))
}

/// Brings form `id`'s review to what the form shows now. A review stands
/// until something it was made of changes; then core makes a new one, or
/// none while the form can't be sent. Whether anything changed.
fn sync(s: &mut App, id: OpenDraftId) -> bool {
    let program_ready = form(s, id).is_some_and(|form| can_start(s, form.picks()));
    let route = form(s, id)
        .and_then(|form| ready_for(s, form.picks.owner.as_ref()?))
        .map(|ready| ready.binding.clone());
    let Host { engine, forms, .. } = &mut s.data.quick_sessions;
    let Forms {
        held,
        reads,
        last_review,
        ..
    } = forms;
    let Some(form) = held.get_mut(&id) else {
        return false;
    };
    let Some(owner) = form.picks.owner.clone() else {
        return false;
    };
    engine.set_open_picks(id, form.picks.for_core());
    let basis = Basis {
        program_ready,
        edits: form.edits,
        link: route.as_ref().map(|route| route.generation),
        models: form
            .picks
            .harness
            .and_then(|harness| reads.models_at(&owner, harness)),
        folders: reads.folders_at(&form.picks),
        personas: engine
            .persona_choices(&owner)
            .map(|choices| (choices.revision(), choices.is_verified())),
        attempt: engine.open_state(id).map(std::mem::discriminant),
        refused: form.locked(),
    };
    if form.basis.as_ref() == Some(&basis) {
        return false;
    }
    form.basis = Some(basis);
    form.review = None;
    // The last message opened a session with other details than it asked for.
    // Sending the same message again could open a second one, so it waits for
    // a change, and a change undone since is none.
    let mismatched =
        matches!(engine.open_state(id), Some(OpenState::Conflict(_))) && form.as_pressed();
    if program_ready
        && !form.locked()
        && !mismatched
        && let Some(route) = route
    {
        let snapshots = reads.snapshots(&owner, &form.picks);
        // A message that never left, or whose folder or spending check failed
        // before it started, goes again under its own ids if nothing changed.
        let ended = engine.open_state(id);
        let again = matches!(ended, Some(OpenState::NotSent | OpenState::Refused(_)))
            .then(|| engine.review_open_retry(id, snapshots).ok())
            .flatten();
        let reviewed = match again {
            Some(press) => Some((press, true)),
            None => engine
                .review_open(id, snapshots)
                .ok()
                .map(|press| (press, false)),
        };
        if let Some((press, again)) = reviewed {
            *last_review += 1;
            form.review = Some(send::Review {
                number: *last_review,
                press,
                again,
                route,
            });
        }
    }
    true
}

/// Has a picture's form `id` show its computer's lists as read, and make the
/// choices a new form makes from them.
pub(super) fn scene(
    s: &mut App,
    id: OpenDraftId,
    route: &Binding,
    listing: &alfonso_core::wire::projects::Listing,
    models: alfonso_core::wire::head_model::Choices,
) {
    let Host { engine, forms, .. } = &mut s.data.quick_sessions;
    let Forms { held, reads, .. } = forms;
    reads.scene(route, listing, (MODEL_RUNNER, models));
    if let Some(form) = held.get_mut(&id) {
        form.follow(engine, reads);
    }
    sync(s, id);
}

/// Has a picture's computer have given its lists over `route`, for a model
/// picker over a session that runs there.
pub(super) fn scene_lists(
    s: &mut App,
    route: &Binding,
    listing: &alfonso_core::wire::projects::Listing,
    models: alfonso_core::wire::head_model::Choices,
) {
    let reads = &mut s.data.quick_sessions.forms.reads;
    reads.scene(route, listing, (MODEL_RUNNER, models));
}

/// Has a picture's form `id` stand as after its computer refused the message
/// it holds, with `code` and the sentence `words`.
pub(crate) fn scene_refused(s: &mut App, id: OpenDraftId, code: &str, words: &str) {
    let Some(form) = s.data.quick_sessions.forms.held.get_mut(&id) else {
        return;
    };
    form.pressed = Some((form.words.text.clone(), form.picks.clone()));
    let picks = form.picks.clone();
    form.take_back(picks, send::why(&code.into(), Some(words.to_owned())));
    sync(s, id);
}

/// Which keys the status bar names over a form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Keys {
    /// Send is locked.
    #[default]
    Locked,
    Sends,
    /// Return checks whether the session opened.
    Checks,
}

/// Notes in each window which keys the form it shows takes, where that
/// changed: the status bar is kept between frames and built again only when
/// what it reads from the window changes. Whether any did.
fn note_keys(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        let keys = match showing(s, window) {
            Some(Showing::Form(id)) => match (attempt(s, id), form(s, id)) {
                // A check that is running names the key all the while, so
                // the bar doesn't change back and forth with each press.
                (Some(OpenState::Ambiguous), Some(form)) if can_check(s, form) => Keys::Checks,
                (_, Some(form)) if form.review.is_some() => Keys::Sends,
                _ => Keys::Locked,
            },
            _ => Keys::Locked,
        };
        if Shown::peek(&s.windows.get(window).quick_sessions).form_keys != keys {
            s.windows.get_mut(window).quick_sessions.form_keys = keys;
            changed = true;
        }
    }
    changed
}

/// Whether the computer `form`'s last message went to has a link, over which
/// its list can be read for the session. Reading it needs nothing more: it
/// is the read the Sessions list makes.
fn can_check(s: &App, form: &Form) -> bool {
    form.asked()
        .is_some_and(|owner| s.data.quick_sessions.binding(owner).is_some())
}

/// How the message last pressed for in form `id` stands, by core.
pub(crate) fn attempt(s: &App, id: OpenDraftId) -> Option<&OpenState> {
    s.data.quick_sessions.engine.open_state(id)
}

/// Which list a form couldn't read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum List {
    Projects,
    Models,
    Personas,
}

/// The one line a form says over its message box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    /// No clear answer came: the session may have opened.
    Unanswered {
        /// The computer the message went to, also once the form is on
        /// another one.
        owner: OwnerKey,
        /// Whether Check again takes a press: that computer has a link, and
        /// no check is running.
        checks: bool,
    },
    /// A session was made, but not the one asked for.
    Mismatch,
    /// The computer can't be reached.
    Away,
    /// The computer's CortexKit lacks something a quick session needs.
    TooOld,
    /// A list couldn't be read.
    Unread(List),
    /// The project has no folder quick sessions may use there.
    NoFolder,
    Refused(Refused),
    /// The message never left.
    NotSent,
}

/// What form `id` says over its message box now, if anything: what matters
/// most first.
pub(crate) fn notice(s: &App, id: OpenDraftId) -> Option<Notice> {
    let host = &s.data.quick_sessions;
    let form = host.forms.held.get(&id)?;
    let owner = form.picks.owner.as_ref()?;
    let state = host.engine.open_state(id);
    match state {
        Some(OpenState::Ambiguous) => {
            return Some(Notice::Unanswered {
                owner: form.asked().unwrap_or(owner).clone(),
                checks: can_check(s, form) && !host.engine.check_running(id),
            });
        }
        Some(OpenState::Conflict(_)) if form.as_pressed() => return Some(Notice::Mismatch),
        _ => {}
    }
    if ready_for(s, owner).is_none() {
        return Some(if reach_of(s, owner) == Reach::TooOld {
            Notice::TooOld
        } else {
            Notice::Away
        });
    }
    let reads = &host.forms.reads;
    let unread = if reads.projects_failed(owner) {
        Some(List::Projects)
    } else if form
        .picks
        .harness
        .is_some_and(|harness| reads.models_failed(owner, harness))
    {
        Some(List::Models)
    } else {
        (personas(s, owner) == PersonaStatus::Failed).then_some(List::Personas)
    };
    if let Some(list) = unread {
        return Some(Notice::Unread(list));
    }
    if reads
        .project(&form.picks)
        .is_some_and(|project| project.folders.is_empty())
    {
        return Some(Notice::NoFolder);
    }
    if let Some(refused) = form.refused.clone().filter(|refused| {
        !refused.of_persona() && !(refused.of_any_folder() && form.picks.no_project)
    }) {
        return Some(Notice::Refused(refused));
    }
    (matches!(state, Some(OpenState::NotSent)) && form.as_pressed()).then_some(Notice::NotSent)
}

/// How far `owner`'s personas were read on its link now.
pub(super) fn personas(s: &App, owner: &OwnerKey) -> PersonaStatus {
    s.data
        .quick_sessions
        .driver
        .as_ref()
        .map_or(PersonaStatus::NotRequested, |driver: &Driver| {
            driver.persona_status(owner)
        })
}

/// The three personas form `id` offers, as its computer last gave them, with
/// whether they were read on its link now and so may be picked.
pub(crate) fn slots(s: &App, id: OpenDraftId) -> Option<(&[ChoiceSlot; 3], bool)> {
    let owner = form(s, id)?.picks.owner.as_ref()?;
    let choices = s.data.quick_sessions.engine.persona_choices(owner)?;
    Some((choices.slots(), choices.is_verified()))
}

/// What the form says under its personas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PersonaLine {
    /// Nothing: no computer is chosen, or its personas couldn't be read,
    /// which the form says over its message.
    None,
    Reading,
    /// None is chosen.
    Choose,
    /// What the persona chosen is for, in its computer's words.
    About(String),
    /// The persona chosen, by its name, is not one of the three installed
    /// there.
    Missing(String),
    /// The persona chosen can't be used in a quick session there.
    Unfit(String),
}

/// What form `id` says under its personas now.
pub(crate) fn persona_line(s: &App, id: OpenDraftId) -> PersonaLine {
    let Some(form) = form(s, id) else {
        return PersonaLine::None;
    };
    let Some(owner) = &form.picks.owner else {
        return PersonaLine::None;
    };
    let Some(choices) = verified(&s.data.quick_sessions.engine, owner) else {
        return if ready_for(s, owner).is_none() || personas(s, owner) == PersonaStatus::Failed {
            PersonaLine::None
        } else {
            PersonaLine::Reading
        };
    };
    let Some(persona) = &form.picks.persona else {
        return PersonaLine::Choose;
    };
    let named = |name: String| match form.refused {
        Some(Refused::PersonaUnfit) => PersonaLine::Unfit(name),
        _ => PersonaLine::Missing(name),
    };
    let Some(slot) = choices
        .slots()
        .iter()
        .find(|slot| &slot.slot.persona == persona)
    else {
        return named(form.persona_title.clone());
    };
    if form.refused.as_ref().is_some_and(Refused::of_persona) {
        return named(title(slot));
    }
    if slot.is_sendable() {
        PersonaLine::About(slot.slot.description.clone())
    } else if slot.slot.state == SlotState::NotInstalled {
        PersonaLine::Missing(title(slot))
    } else {
        PersonaLine::Unfit(title(slot))
    }
}

/// Reads the models of `owner`'s runner for `harness` again, for a picker
/// that opened over a running session.
pub(super) fn reread_models(s: &mut App, owner: &OwnerKey, harness: &'static str) {
    let forms = &mut s.data.quick_sessions.forms;
    forms.reads.reread_models(owner, harness);
    s.wake_for_poll();
}

/// The lists form `id` chooses from, for its fields.
pub(crate) fn lists(s: &App) -> &Reads {
    &s.data.quick_sessions.forms.reads
}

/// Whether the message of form `id` is on its way.
pub(crate) fn sending(s: &App, id: OpenDraftId) -> bool {
    matches!(attempt(s, id), Some(OpenState::Sending))
}
