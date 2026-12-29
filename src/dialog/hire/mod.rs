//! The hire form, and the steps while Prefrontal makes the hire.
//!
//! The form opens from a project's or a workspace's page, from the command
//! list, or from a head's proposal (Change first). Every row but what the
//! Alfonso is in charge of starts filled, so one press on Hire hires; nothing
//! is made before it. The dialog then shows the steps as Prefrontal reports
//! them. Closing it doesn't stop the hire, and Try again sends the very
//! request that failed, so Prefrontal carries the same hire on. Prefrontal
//! may also carry a failed hire on by itself, which the fleet says and the
//! steps then follow ([`follow_start`]).
//!
//! The Made of row reads what the picked persona would make the Alfonso of
//! (`agent.configuration` by persona), once for each persona picked, and
//! See… opens that read on the configuration page, which only shows it.
//!
//! The Avatar row shows the creature the new Alfonso is made with, drawn at
//! random as the import sheet draws one, and Another avatar draws a new
//! one; Change… opens the creature picker over it (`avatar`). Hire sends
//! the one shown.
//!
//! The Fonso starts on the computer that takes the hire. A form for a new
//! hire may choose which one that is (`elsewhere`); a proposal's form stays
//! on the computer that filed it. Either way a form on another computer
//! reads its personas, models and folders there, and hires there, over that
//! computer's own link ([`There`]).

use std::cell::Cell;
use std::time::Duration;

use alfonso_core::gate::{EXPIRY, Operation};
use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::Reading;
use alfonso_core::panes::hire::follow::Heard;
use alfonso_core::panes::hire::proposal::Stage;
use alfonso_core::panes::hire::start::{
    CHECK_EXPIRED, CHECKING, PairedFolderRead, PairedFolderReview, PairedPlacement,
};
use alfonso_core::panes::hire::{
    self as rules, Folders, Form, Head, Making, PersonaAt, Place, ProposalHireOutcome, RefusalRead,
};
use alfonso_core::panes::model_dialog::Offers;
use alfonso_core::panes::new_alfonso::{self as steps_rules, Step};
use alfonso_core::panes::private_personas::Versions;
use alfonso_core::panes::projects as places;
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::{Configuration, NOT_INSTALLED};
use alfonso_core::wire::agent_details::{self, PersonaChoice, PersonaSource, Request};
use alfonso_core::wire::head_model::{EmptyReason, Selection};
use alfonso_core::wire::hire::{Hired, Persona, Placement, Proposed};
use alfonso_core::wire::import_run::NewAvatar;
use alfonso_core::wire::outbox;
use alfonso_core::wire::persona_authoring::SlotReference;
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

use super::import049::art::{self, Art, Picture};
use super::one_holder::AskKey;
use super::{Dialog, Frame, choose_model};
use crate::panes::ask_dialog::proposal::Review;
use crate::panes::commands::new_alfonso::{self as steps, Flow, PlaceWrites};
use crate::shown::Shown;
use crate::source::agent_dialogs::hire::{self as source, Answer, Call, Reply};
use crate::source::reach::WritePlace;
use crate::state::{App, InWindow, Which, WindowId};

pub(crate) mod avatar;
mod draw;
pub(crate) mod elsewhere;
#[cfg(test)]
tests_in! { dialogs: mod elsewhere_tests; }
pub(crate) mod faces;
mod restart;
#[cfg(test)]
tests_in! { dialogs: mod follow_tests; }
#[cfg(test)]
tests_in! { dialogs: mod persona_tests; }
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { dialogs: mod start_tests; }
#[cfg(test)]
tests_in! { dialogs: mod tests; }
#[cfg(test)]
tests_in! { dialogs: mod under_question_tests; }

pub(crate) const PURPOSE: &str = "hire-purpose";
pub(crate) const NAME: &str = "hire-name";
pub(crate) const PERSONA: &str = "hire-persona";
pub(crate) const HIRE: &str = "hire-hire";
pub(crate) const RETRY: &str = "hire-retry";
pub(crate) const CLOSE: &str = "hire-close";
pub(crate) const CANCEL: &str = "hire-cancel";
pub(crate) const TAKE: &str = "hire-take-persona";
/// The Runs on row's two fields: the harness, and a model it runs.
pub(crate) const HARNESS: &str = "hire-harness";
pub(crate) const MODEL: &str = "hire-model";
const MODELS_OPEN: &str = "hire-empty-models-open";
/// The button under the model that opens the question whether to install the
/// program it runs in.
pub(crate) const PROGRAM: &str = "hire-program";
/// The Made of row's See…, which opens the persona's configuration to read.
pub(crate) const SEE: &str = "hire-see-made-of";
/// The Reports to row's Change…, which opens the menu of whom a new
/// workspace head reports to.
pub(crate) const REPORTS_TO: &str = "hire-reports-to";
/// The Avatar row's Another avatar, which draws a new creature.
pub(crate) const AVATAR: &str = "hire-another-avatar";
/// The Starts in row's Change…, which opens the project's folders to
/// choose the one its first chat starts in.
pub(crate) const START_CHANGE: &str = "hire-start-change";
/// The proposal's own persona among the personas to pick from.
pub(crate) const PROPOSAL_PERSONA: &str = "hire-persona-proposal";
/// The Catalog persona the form opened for, while it isn't installed here.
pub(crate) const ASKED_PERSONA: &str = "hire-persona-asked";

pub(crate) fn persona_key(at: usize) -> String {
    format!("hire-persona-{at}")
}

/// The key of a row among the personas to pick from.
pub(crate) fn persona_row_key(at: PersonaAt) -> String {
    match at {
        PersonaAt::Proposal => PROPOSAL_PERSONA.into(),
        PersonaAt::Choice(at) => persona_key(at),
        PersonaAt::Asked => ASKED_PERSONA.into(),
    }
}

pub struct Opened {
    opening: String,
    form: Form,
    purpose: TextEdit,
    name: TextEdit,
    page: Page,
    /// Names each new hire. A test gives its own, so the request it sees is
    /// a sample's byte for byte.
    key: fn() -> String,
    /// The head whose proposal the form changes, by name, who wrote a
    /// persona it names.
    proposer: Option<String>,
    /// The picture of the avatar the form shows, once drawn.
    art: Art,
    /// Draws a new avatar for the Alfonso; a test draws the same ones.
    avatar: fn() -> Option<NewAvatar>,
    /// The New Alfonso steps the form is the last of, which draw it in the
    /// command list's box and take Esc back to the projects. None for a
    /// form opened anywhere else.
    steps: Option<Box<Flow>>,
    /// The workspace or project the press on Hire makes before the hire, or
    /// the project's move into a workspace, while it isn't made yet. After a
    /// write failed it holds what is left to make, under the same request
    /// keys.
    place: Option<Box<PlaceWrites>>,
    /// The creature picker open in the Avatar row.
    choosing: Option<Box<crate::dialog::avatar_picker::Choosing>>,
    picker_opening: u64,
    /// The card's review survives the transition to the form and all its pages.
    changed: Option<Box<Changed>>,
    /// The paired computer the form reads and hires on; none for this one.
    there: Option<Box<There>>,
    /// A new hire's computer has been settled, by the rules when the form
    /// opened or by the person since. Only the person changes it after that.
    computer_set: bool,
    /// The purpose and the name the form began with, and whether the person
    /// picked anything in it since.
    began: (String, String),
    picked: bool,
    /// How a press is checked and followed, for every hire but a new one on
    /// this computer, which goes at once.
    dispatch: Option<Box<Dispatch>>,
    model_retry: Option<(String, std::time::Instant)>,
    restart: restart::State,
    /// Reads can change the persona version or model effort between draws.
    /// A press can only hire with the choices that were shown.
    drawn_choices: std::cell::RefCell<(Option<String>, Option<Selection>)>,
}

pub(crate) fn drop_cannot_ask(opened: &mut Opened) -> bool {
    opened.form.clear_cannot_ask()
}

/// The answers a form opens with when a choice on the start page gave them.
pub(crate) struct Answers {
    pub(crate) persona: alfonso_core::panes::start::Persona,
    /// An index into the harnesses the form offers, and Routing's list of
    /// models for it.
    pub(crate) harness: usize,
    pub(crate) models: Option<source::Choices>,
    /// None leaves the name the form gives by itself.
    pub(crate) name: Option<String>,
    pub(crate) avatar: Option<NewAvatar>,
}

enum Page {
    Form,
    /// The personas to pick from, over the form.
    Personas,
    Making(Box<Making>),
}

const REOPEN: &str = "Reopen the proposal to review it again.";
const CLOSED: &str = "This proposal is closed.";

struct Changed {
    review: Review,
    here_epoch: Option<u64>,
    stale: Option<&'static str>,
}

/// The paired computer a form is on. A proposal's is where it was filed and
/// never changes. A new hire's is the one chosen, and another choice
/// replaces this whole.
struct There {
    /// Which pairing it is, whatever link reaches it and whatever its name.
    fingerprint: String,
    /// The link the form was read from, the only one a press goes over.
    place: WritePlace,
    name: Option<String>,
    fixed: bool,
    /// A new hire's computer isn't connected: nothing is read or sent until
    /// it is again.
    lost: bool,
    reads: PairedReads,
}

/// The one request a form may send, from the draft that allows it to its
/// answer.
struct Dispatch {
    key: String,
    revision: u64,
    ready: Option<Box<DispatchFacts>>,
    /// The action actually built into the window, not a newer draft seen by poll.
    presented: Cell<Option<u64>>,
    attempt: Option<Box<DispatchFacts>>,
    check: Option<Box<FolderCheck>>,
    retry_note: Option<String>,
}

impl Dispatch {
    fn new(key: String) -> Self {
        Self {
            key,
            revision: 0,
            ready: None,
            presented: Cell::new(None),
            attempt: None,
            check: None,
            retry_note: None,
        }
    }
}

struct PairedReads {
    frozen_folder: Option<String>,
    placement: Option<PairedPlacement>,
    folders_due: Option<bool>,
    initial_builtin: Option<String>,
    preview: Option<PreviewTarget>,
    preview_due: bool,
    generation: u64,
    pending: Vec<(String, PairedRead)>,
}

enum PairedRead {
    Folders { picker: bool },
    FinalFolders,
    Personas,
    Models(&'static str),
    Preview(PreviewTarget),
}

#[derive(PartialEq, Eq)]
struct Material {
    name: String,
    purpose: String,
    place: Place,
    computer: Option<String>,
    persona: Option<PersonaChoice>,
    persona_at: Option<PersonaAt>,
    picks: Vec<(String, Vec<String>)>,
    avatar: Option<NewAvatar>,
    harness: &'static str,
    model: Option<Selection>,
}

#[derive(PartialEq, Eq)]
struct DispatchFacts {
    material: Material,
    /// The link a paired hire goes over. A new link to the same computer
    /// takes a new press.
    place: Option<WritePlace>,
    /// None for a hire on this computer, and for a new hire's Try again,
    /// which is checked against the folder its request names.
    folders: Option<PairedFolderReview>,
    request: Request,
}

struct FolderCheck {
    facts: Box<DispatchFacts>,
    operation: Operation,
    revision: u64,
    retry: bool,
}

/// A displayed action names one opening and one revision of its eligible draft.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct DispatchControl {
    opening: String,
    revision: u64,
    retry: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct PreviewTarget {
    id: String,
    catalog: bool,
    version: Option<String>,
    choice: Option<PersonaAt>,
}

/// A package is read by name, so a response for a different version cannot
/// describe the proposed or selected persona.
pub(crate) fn matches_preview(
    read: &Configuration,
    id: &str,
    catalog: bool,
    version: Option<&str>,
) -> bool {
    // A private persona is read by its name and version together, and the
    // answer says both apart.
    if let Some(slot) = SlotReference::parse(id) {
        return read.persona.id == slot.slug.local_name()
            && read.persona.version.as_deref() == Some(slot.digest.as_str());
    }
    read.persona.id == id
        && (!catalog
            || read.persona.version.as_deref().is_some_and(|served| {
                !served.trim().is_empty() && version.is_none_or(|version| version == served)
            }))
}

impl Opened {
    fn fresh(s: &App, place: Place) -> Self {
        let (program, model) = heads_runner(s, place.head.as_ref());
        let mut opened = Self::new(s, place, program.unwrap_or(0), model);
        opened.form.begin_program(program.is_some());
        opened
    }

    fn new(s: &App, place: Place, harness: usize, model: Option<Selection>) -> Self {
        let taken: Vec<&str> = s
            .data
            .fleet
            .agents
            .values()
            .map(|agent| agent.display_name.as_str())
            .collect();
        let name = rules::first_name(&place, &taken);
        Self::with_form(Form::new(place, harness, model), name, String::new())
    }

    fn with_form(mut form: Form, name: String, purpose: String) -> Self {
        if let Some(avatar) = new_avatar() {
            form.pick_avatar(avatar);
        }
        Self {
            opening: outbox::new_id(),
            began: (purpose.clone(), name.clone()),
            picked: false,
            form,
            purpose: TextEdit::new(purpose),
            name: TextEdit::new(name),
            page: Page::Form,
            key: outbox::new_id,
            proposer: None,
            art: Art::default(),
            avatar: new_avatar,
            steps: None,
            place: None,
            choosing: None,
            picker_opening: 0,
            changed: None,
            there: None,
            computer_set: false,
            dispatch: None,
            model_retry: None,
            restart: restart::State::default(),
            drawn_choices: Default::default(),
        }
    }

    /// Whether the form offers a private persona of this computer, so this
    /// computer's list of them has to be read. A paired computer's isn't.
    pub(crate) fn offers_private_here(&self) -> bool {
        !self.is_paired() && !matches!(self.page, Page::Making(_)) && self.form.has_private()
    }

    pub(super) fn note_drawn_choices(&self) {
        *self.drawn_choices.borrow_mut() = self.live_choices();
    }

    fn live_choices(&self) -> (Option<String>, Option<Selection>) {
        (self.form.picked_version(), self.form.model())
    }

    pub(crate) fn opening(&self) -> &str {
        self.changed
            .as_ref()
            .map_or(&self.opening, |changed| &changed.review.opening)
    }

    pub(crate) fn held_key(&self) -> Option<AskKey> {
        Some(self.changed.as_ref()?.review.key.clone())
    }

    pub(crate) fn proposal_busy(&self) -> bool {
        self.changed.as_ref().is_some_and(|changed| {
            matches!(self.page, Page::Making(_))
                || self.checking()
                || changed.stale.is_none()
                    && self.there.as_ref().is_some_and(|there| {
                        !there.reads.pending.is_empty() || there.reads.folders_due == Some(true)
                    })
        })
    }

    pub(super) fn checking(&self) -> bool {
        self.dispatch
            .as_ref()
            .is_some_and(|dispatch| dispatch.check.is_some())
    }

    pub(super) fn dispatch_note(&self) -> Option<String> {
        let dispatch = self.dispatch.as_ref()?;
        if self.checking() {
            Some(CHECKING.into())
        } else {
            dispatch.retry_note.clone()
        }
    }

    pub(super) fn note_presented(&self, control: Option<&DispatchControl>) {
        if let Some(dispatch) = &self.dispatch {
            dispatch
                .presented
                .set(control.map(|control| control.revision));
        }
    }

    /// The person picked something else in the form.
    pub(super) fn picked(&mut self) {
        self.picked = true;
        self.changed_material();
    }

    /// Whether the form holds what the person typed or picked and no hire was
    /// made of. One that sends or has hired holds nothing any more.
    pub(crate) fn holds_changes(&self) -> bool {
        let (purpose, name) = &self.began;
        !matches!(self.page, Page::Making(_))
            && !self.checking()
            && (self.picked || self.purpose.text != *purpose || self.name.text != *name)
    }

    pub(super) fn changed_material(&mut self) {
        if let Some(dispatch) = &mut self.dispatch {
            dispatch.revision += 1;
            dispatch.ready = None;
            dispatch.attempt = None;
        }
    }

    pub(crate) fn is_paired(&self) -> bool {
        self.there.is_some()
    }

    pub(crate) fn computer_name(&self) -> Option<&str> {
        self.there.as_ref()?.name.as_deref()
    }

    fn listed_computer<'a>(&self, s: &'a App) -> Option<&'a str> {
        s.data.computer_label(&self.there.as_ref()?.fingerprint)
    }

    pub(crate) fn stale(&self, s: &App) -> Option<&'static str> {
        if let Some(reason) = self.restart.unavailable {
            return Some(reason);
        }
        let changed = self.changed.as_ref()?;
        if !changed.review.link_current(&s.data)
            || changed.review.at.place == WritePlace::Here
                && (changed.here_epoch.is_none() || changed.here_epoch != here_epoch(s))
        {
            return Some(REOPEN);
        }
        changed
            .stale
            .or_else(|| changed.review.stale(&s.data, &Stage::Open))
            .or_else(|| {
                self.computer_name()
                    .zip(self.listed_computer(s))
                    .is_some_and(|(known, now)| known != now)
                    .then_some(REOPEN)
            })
    }

    /// A form for New Alfonso's last step, filled for `place`, whose Hire
    /// makes `writes` first.
    pub(crate) fn in_steps(s: &App, place: Place, writes: Option<PlaceWrites>) -> Box<Self> {
        let mut opened = Self::fresh(s, place);
        opened.place = writes.map(Box::new);
        Box::new(opened)
    }

    /// Takes the words the person typed in `left`, a form for another place.
    /// Whoever picked the wrong project doesn't type them again. A name the
    /// form came up with by itself stays behind: this one has its own.
    pub(crate) fn take_words(&mut self, left: &Self) {
        let (purpose, name) = &left.began;
        if left.purpose.text != *purpose {
            self.purpose = TextEdit::new(left.purpose.text.clone());
        }
        if left.name.text != *name {
            self.name = TextEdit::new(left.name.text.clone());
        }
    }

    /// Fills in what the start page already knows, over what the form starts
    /// with by itself.
    pub(crate) fn fill(&mut self, answers: Answers) {
        self.form.pick_harness(answers.harness);
        if let Some(models) = answers.models {
            let harness = self.form.harness();
            self.form.finish_models(harness, Ok(models));
        }
        self.form
            .ask_for_persona(answers.persona.package, answers.persona.title);
        if let Some(name) = answers.name {
            self.began.1.clone_from(&name);
            self.name = TextEdit::new(name);
        }
        if let Some(avatar) = answers.avatar {
            self.form.pick_avatar(avatar);
        }
    }

    pub(crate) fn pick_saved_persona(
        &mut self,
        slot: &alfonso_core::wire::persona_authoring::SlotReference,
    ) {
        self.form.ask_for_private_persona(slot);
    }

    /// The steps the form is the last of, when it is.
    pub(crate) fn steps(&self) -> Option<&Flow> {
        self.steps.as_deref()
    }

    /// Esc goes back to the projects only from the form itself, not from
    /// the personas over it or the steps of a hire on its way.
    pub(crate) fn can_leave_steps(&self) -> bool {
        self.steps.is_some() && matches!(self.page, Page::Form)
    }

    /// Gives the steps back to the list, when the form can leave them.
    pub(crate) fn leave_steps(&mut self) -> Option<Box<Flow>> {
        if !self.can_leave_steps() {
            return None;
        }
        self.steps.take()
    }

    /// The form stands with no entrance playing, for a picture.
    pub(crate) fn stand_in_steps(&mut self) {
        if let Some(flow) = self.steps.as_mut() {
            flow.stand();
        }
    }

    /// The form came in by the person's move to it, which plays its
    /// entrance.
    pub(crate) fn moved_in_steps(&mut self) {
        if let Some(flow) = self.steps.as_mut() {
            flow.moved();
        }
    }
}

fn new_avatar() -> Option<NewAvatar> {
    art::random(None)
}

/// What a window test reads of a form it can't see into otherwise.
#[cfg(test)]
impl Opened {
    pub(crate) fn purpose_text(&self) -> &str {
        &self.purpose.text
    }

    pub(crate) fn name_text(&self) -> &str {
        &self.name.text
    }

    /// Whether the form shows, rather than the personas or the steps of
    /// the hire.
    pub(crate) fn on_form(&self) -> bool {
        matches!(self.page, Page::Form)
    }

    pub(crate) fn refused(&self) -> Option<&str> {
        self.form.refused()
    }

    /// Whether the form's reads have answered, so one press can hire.
    pub(crate) fn ready(&self) -> bool {
        self.form.persona().is_some() && self.form.model().is_some()
    }

    pub(crate) fn project_id(&self) -> Option<&str> {
        self.form.place.placement.project()
    }
}

/// The head of the project `id`, by Entorhinal's tree of its Alfonsos.
fn project_head(s: &App, project: &alfonso_core::wire::projects::Project) -> Option<Head> {
    let tree = places::tree(&s.data.fleet, project)?;
    tree.head.map(|head| Head {
        id: head.agent_id.clone(),
        name: head.display_name.clone(),
    })
}

fn project<'a>(s: &'a App, id: &str) -> Option<&'a alfonso_core::wire::projects::Project> {
    s.data
        .projects
        .registry
        .as_ref()?
        .projects
        .as_ref()?
        .iter()
        .find(|project| project.id() == Some(id))
}

fn workspace<'a>(s: &'a App, id: &str) -> Option<&'a alfonso_core::wire::projects::Workspace> {
    s.data
        .projects
        .registry
        .as_ref()?
        .workspaces
        .as_ref()?
        .iter()
        .find(|space| space.workspace_id.as_deref() == Some(id))
}

/// Where "Hire an Alfonso…" on project `id` hires into.
pub(crate) fn project_place(s: &App, id: &str) -> Option<Place> {
    let project = project(s, id)?;
    Some(Place::project(
        id,
        &project.name,
        project_head(s, project),
        Folders::of(project),
    ))
}

/// The folders the registry now gives for project `id`, for a form whose
/// Starts in row shows `was`: the project's row when the registry lists
/// it. A form still waiting on the registry learns when it couldn't be
/// read, or doesn't list the project; any other form keeps what it shows
/// until the project is listed, as a project the press on Hire is still to
/// make, or has just made, is not yet.
fn folders_now(s: &App, id: &str, was: &Folders) -> Option<Folders> {
    let held = &s.data.projects;
    match project(s, id) {
        Some(project) => Some(Folders::of(project)),
        None if *was != Folders::Reading => None,
        None if held.registry.is_none() && !held.failed => None,
        None => Some(Folders::Unread),
    }
}

/// The folders of project `id` as the registry gives them now, for a form
/// that opens on it: on their way while the registry is.
fn project_folders(s: &App, id: &str) -> Folders {
    folders_now(s, id, &Folders::Reading).unwrap_or(Folders::Reading)
}

/// Whether a window holds a hire form waiting on the registry for its
/// project's folders, which the Projects place's read then fetches: also one
/// that says they can't be read, for as long as no list was read at all.
pub(crate) fn wants_registry(s: &App) -> bool {
    if restart::waiting(s) {
        return true;
    }
    let none = s.data.projects.registry.is_none();
    s.windows.iter().any(|window| {
        let covered = window.covered_dialogs.iter().map(|(dialog, _)| dialog);
        window
            .dialog
            .as_ref()
            .into_iter()
            .chain(covered)
            .any(|dialog| {
                matches!(dialog, Dialog::Hire(opened)
                if !opened.is_paired()
                    && opened.stale(s).is_none()
                    && opened.form.place.in_project()
                    && match opened.form.place.folders {
                        Folders::Reading => true,
                        Folders::Unread => none,
                        _ => false,
                    })
            })
    })
}

pub(crate) fn program_places(s: &App, places: &mut std::collections::HashSet<WritePlace>) {
    for window in s.windows.iter() {
        let covered = window.covered_dialogs.iter().map(|(dialog, _)| dialog);
        for dialog in window.dialog.as_ref().into_iter().chain(covered) {
            if let Dialog::Hire(opened) = dialog
                && matches!(opened.page, Page::Form | Page::Personas)
            {
                places.insert(opened.program_place());
            }
        }
    }
}

/// Where "Hire a workspace head…" on workspace `id` hires into.
pub(crate) fn cto_place(s: &App, id: &str) -> Option<Place> {
    let space = workspace(s, id)?;
    Some(Place::cto(id, &space.name, space.root.clone().flatten()))
}

/// The harness and model the form starts on: those of the Alfonso it
/// reports to, when it has one and the app holds them.
fn heads_runner(s: &App, head: Option<&Head>) -> (Option<usize>, Option<Selection>) {
    let Some(head) = head else {
        return (None, None);
    };
    let harness = s
        .agent(&head.id)
        .map(|agent: &Agent| agent.harness.as_str());
    let model = s
        .data
        .details
        .by_agent
        .get(&head.id)
        .and_then(|details| details.head.as_ref())
        .map(|(_, selection)| Selection {
            service_tier: None,
            ..selection.clone()
        });
    let program = harness
        .filter(|h| rules::HARNESSES.contains(h))
        .map(|h| rules::first_harness(Some(h)));
    (program, model.filter(|_| program.is_some()))
}

fn show(s: &mut App, opened: Opened, tx: &mut Tx) {
    *s.windows.get_mut(tx.window_key()).hire_away = None;
    s.open_dialog(tx.window_key(), Dialog::Hire(Box::new(opened)));
    crate::ui::focus_when_shown(tx, PURPOSE);
    tx.instant();
}

pub(crate) fn resume(s: &mut App, tx: &mut Tx) -> bool {
    let Some(mut opened) = s.windows.get_mut(tx.window_key()).hire_away.take() else {
        return false;
    };
    opened.form.resume_models();
    if let Some(flow) = opened.steps.as_mut() {
        flow.personas.resume_read();
    }
    opened.model_retry = None;
    opened.opening = outbox::new_id();
    s.open_dialog(tx.window_key(), Dialog::Hire(opened));
    crate::ui::focus_when_shown(tx, PURPOSE);
    s.wake_for_poll();
    tx.instant();
    true
}

fn open_model_settings(s: &mut App, page: alfonso_core::panes::empty_models::Open, tx: &mut Tx) {
    let which = tx.window_key();
    if tx.key_repeat()
        || !editable(s, which).is_some_and(|opened| {
            opened.model_settings()
                && opened.empty_models(s).and_then(|notice| notice.open) == Some(page)
        })
    {
        return;
    }
    if let Some(Dialog::Hire(opened)) = s.windows.get_mut(which).dialog.take() {
        s.close_dialog(which);
        *s.windows.get_mut(which).hire_away = Some(opened);
        super::empty_models::open(s, page, tx);
    }
}

/// Shows `opened` as the last of New Alfonso's steps `flow` in the window
/// `which`, in the command list's place.
pub(crate) fn show_in_steps(
    s: &mut App,
    which: WindowId,
    mut opened: Box<Opened>,
    flow: Box<Flow>,
    tx: &mut Tx,
) {
    flow.personas.fill(&mut opened.form);
    opened.steps = Some(flow);
    s.open_dialog(which, Dialog::Hire(opened));
    crate::ui::focus_when_shown(tx, PURPOSE);
}

/// Opens the form for a hire into project `id`, or first the question of
/// which workspace the project goes into when it belongs to none: Prefrontal
/// hires only into a workspace. Opening sends nothing but the reads of what
/// the form offers.
pub(crate) fn open_project(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(place) = project_place(s, id) else {
        return;
    };
    if steps::asks_workspace_for(s, id) {
        let name = project(s, id).map(|project| project.name.clone());
        return steps::begin_for_project(s, id, &name.unwrap_or_default(), tx);
    }
    let opened = Opened::fresh(s, place);
    show(s, opened, tx);
}

/// Opens the project Hire form for a just-confirmed Add on a paired
/// computer, without waiting for this computer's registry to list it.
pub(crate) fn open_added_project(
    s: &mut App,
    id: &str,
    name: &str,
    fingerprint: &str,
    computer: &str,
    tx: &mut Tx,
) {
    let place = Place::project(id, name, None, Folders::Unread);
    let mut opened = Opened::new(s, place, 0, None);
    elsewhere::start_there(s, &mut opened, fingerprint, computer);
    show(s, opened, tx);
    s.wake_for_poll();
}

/// Opens the form for a new workspace head of workspace `id`.
pub(crate) fn open_cto(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(place) = cto_place(s, id) else {
        return;
    };
    let opened = Opened::fresh(s, place);
    show(s, opened, tx);
}

/// Opens a form from recorded proposal data for a picture, without a live review.
pub(crate) fn open_changed(
    s: &mut App,
    ask: &str,
    proposed: &Proposed,
    proposer: &str,
    picked: Vec<(String, Vec<String>)>,
    tx: &mut Tx,
) {
    if let Some(form) = local_changed_form(s, ask, proposed, picked) {
        show(s, filled(form, proposed, proposer), tx);
    }
}

fn local_changed_form(
    s: &App,
    ask: &str,
    proposed: &Proposed,
    picked: Vec<(String, Vec<String>)>,
) -> Option<Form> {
    let placement = proposed.placement.clone()?;
    let place = match &placement {
        Placement::Cto { workspace, .. } => cto_place(s, workspace),
        Placement::Head { project } | Placement::Hire { project } => project_place(s, project),
    }
    .map(|place| Place {
        placement: placement.clone(),
        ..place
    })
    .unwrap_or_else(|| Place {
        placement: placement.clone(),
        name: placement.project().unwrap_or("its workspace").into(),
        head: None,
        folder: None,
        folders: placement
            .project()
            .map_or(Folders::Unread, |project| project_folders(s, project)),
    });
    Form::changing(place, ask, proposed, picked)
}

fn filled(form: Form, proposed: &Proposed, proposer: &str) -> Opened {
    let mut opened = Opened::with_form(
        form,
        proposed.name.clone(),
        proposed.purpose.clone().unwrap_or_default(),
    );
    opened.proposer = Some(proposer.to_owned());
    opened
}

/// A pending Here row may still be listed after the daemon connection drops.
fn here_epoch(s: &App) -> Option<u64> {
    let reported = s.data.sign_ins_transport_epoch;
    if reported == Some(0) {
        return None;
    }
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return Some(reported.unwrap_or(0));
    }
    let alfonso_core::wire::conn::Conn::Here(consumer) = s.live.as_ref()?.here_conn()? else {
        return None;
    };
    let epoch = consumer.current_epoch();
    reported
        .is_none_or(|reported| reported == epoch)
        .then_some(epoch)
}

/// Transfers the card's decision and exclusive window ownership to the form.
/// The paired form reads from the filing link, even if the proposer moves.
pub(crate) fn open_reviewed_change(
    s: &mut App,
    review: Review,
    proposed: &Proposed,
    proposer: Head,
    picked: Vec<(String, Vec<String>)>,
    tx: &mut Tx,
) {
    if review.stale(&s.data, &Stage::Open).is_some() {
        return;
    }
    let proposer_name = proposer.name.clone();
    let (form, there) = match &review.at.place {
        WritePlace::Here => (
            local_changed_form(s, &review.key.id, proposed, picked),
            None,
        ),
        WritePlace::Paired { fingerprint, .. } => {
            let computer = s.data.computer_label(fingerprint);
            let form = Form::changing_paired(
                &review.key.id,
                proposed,
                review.decision.hire_decision(),
                picked,
                proposer,
                computer,
            );
            let there = There {
                fingerprint: fingerprint.clone(),
                place: review.at.place.clone(),
                name: computer.map(str::to_owned),
                fixed: true,
                lost: false,
                reads: PairedReads::due(
                    proposed.start_folder.clone(),
                    proposed.persona.builtin().map(str::to_owned),
                ),
            };
            (form, Some(Box::new(there)))
        }
        WritePlace::Waiting(_) => return,
    };
    let Some(form) = form else {
        return;
    };
    let mut opened = filled(form, proposed, &proposer_name);
    let here_epoch = (review.at.place == WritePlace::Here)
        .then(|| here_epoch(s))
        .flatten();
    opened.changed = Some(Box::new(Changed {
        review,
        here_epoch,
        stale: None,
    }));
    opened.there = there;
    opened.dispatch = Some(Box::new(Dispatch::new((opened.key)())));
    opened.sync_preview();
    show(s, opened, tx);
}

pub(super) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::Hire(opened) => Some(opened),
        _ => None,
    }
}

pub(super) fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::Hire(opened) => Some(opened),
        _ => None,
    }
}

fn editable(s: &App, which: impl Which) -> Option<&Opened> {
    opened(s, which).filter(|opened| opened.stale(s).is_none() && !opened.checking())
}

/// The forms open in the window `which`, the one another dialog covers too.
fn held_forms(s: &App, which: impl Which) -> impl Iterator<Item = &Opened> {
    let window = s.windows.get(which);
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::Hire(opened) => Some(&**opened),
            _ => None,
        })
}

fn held_opening<'a>(s: &'a App, which: impl Which, opening: &str) -> Option<&'a Opened> {
    held_forms(s, which).find(|opened| opened.opening() == opening)
}

fn held_opening_mut<'a>(
    s: &'a mut App,
    which: impl Which,
    opening: &str,
) -> Option<&'a mut Opened> {
    let window = s.windows.get_mut(which);
    window
        .dialog
        .iter_mut()
        .chain(window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::Hire(opened) if opened.opening() == opening => Some(&mut **opened),
            _ => None,
        })
}

/// An event captured by a control cannot edit a later form in the same window.
pub(super) fn editable_mut<'a>(
    s: &'a mut App,
    which: impl Which,
    opening: &str,
) -> Option<&'a mut Opened> {
    let which = s.windows.id_of(which);
    let held = editable(s, which)?;
    if held.opening() != opening {
        return None;
    }
    opened_mut(s, which)
}

/// What the form that opened as `opening` holds, for the model dialog over
/// it; none once it is gone, went out of date or no longer shows its form.
pub(super) fn model_choice<'a>(
    s: &'a App,
    which: WindowId,
    opening: &str,
) -> Option<choose_model::Held<'a>> {
    let held = held_opening(s, which, opening).filter(|held| {
        held.stale(s).is_none() && !held.checking() && matches!(held.page, Page::Form)
    })?;
    let form = &held.form;
    Some(choose_model::Held {
        runs_on: choose_model::RunsOn {
            computer: None,
            harness: form.harness(),
        },
        list: match form.models_notice() {
            Some((_, true)) => choose_model::List::Failed,
            _ => form
                .offers_listed()
                .map_or(choose_model::List::Reading, |choices| {
                    choose_model::List::Read(Offers::Listed(choices))
                }),
        },
        model: form.model_for_picker().cloned(),
    })
}

/// The computer that form names in its Computer row, as it stands inside a
/// sentence; none where it has no such row.
pub(super) fn model_computer(s: &App, which: WindowId, opening: &str) -> Option<String> {
    let held = held_opening(s, which, opening)?;
    if held.is_paired() {
        held.computer_name().map(str::to_owned)
    } else {
        elsewhere::row(s, held).map(|_| "this computer".to_owned())
    }
}

/// Puts `model` into the form that opened as `opening`, also under the model
/// dialog. Whether the form took it.
pub(super) fn take_model(s: &mut App, which: WindowId, opening: &str, model: &Selection) -> bool {
    let Some(held) = held_opening_mut(s, which, opening) else {
        return false;
    };
    let taken = held.form.pick_selection(model);
    if taken {
        held.picked();
    }
    taken
}

impl Opened {
    fn program_place(&self) -> WritePlace {
        self.there
            .as_ref()
            .map_or(WritePlace::Here, |there| there.place.clone())
    }

    fn program_ready(&self, s: &App) -> bool {
        !self.form.waiting_for_program()
            && crate::source::programs::list(s, &self.program_place())
                .allows(self.form.harness(), false)
    }

    /// The program the picked model would run in on this computer, as the
    /// rules of installing one name it. None for a hire on a paired
    /// computer, whose programs this one doesn't know.
    pub(crate) fn program_here(&self) -> Option<&'static str> {
        (!self.is_paired() && !self.form.waiting_for_program() && matches!(self.page, Page::Form))
            .then(|| alfonso_core::panes::harness_install::chat_program(self.form.harness()))
            .flatten()
    }

    /// What the form says when that program isn't ready, which also keeps
    /// Hire off.
    fn program_line(&self, s: &App) -> Option<alfonso_core::panes::harness_install::HireLine> {
        self.program_here()?;
        alfonso_core::panes::harness_install::hire_line(
            &s.data.harness_programs.programs,
            self.form.harness(),
        )
    }

    fn empty_models(&self, s: &App) -> Option<alfonso_core::panes::empty_models::Notice> {
        if self.program_before_models(s) {
            return None;
        }
        if self.fresh_model_list(s)
            && let Some(list) = self.form.offers_listed()
        {
            use alfonso_core::panes::empty_models::notice;
            let program = alfonso_core::model::harness_name(self.form.harness());
            let routing = s
                .data
                .module_names
                .running_version(Op::RoutingSettingsPage.module());
            let reason = EmptyReason::for_program(list.empty_reason.clone(), true, routing);
            return Some(notice(&program, reason, None));
        }
        self.form.empty_models(self.is_paired().then(|| {
            self.computer_name()
                .or_else(|| self.listed_computer(s))
                .unwrap_or("the paired computer")
        }))
    }

    /// Whether the missing program is why no model is offered, whatever reason
    /// routing gives: it knows the sign-ins and not whether the program is there.
    fn program_before_models(&self, s: &App) -> bool {
        self.form
            .offers_listed()
            .is_some_and(|list| list.models.is_empty())
            && self.program_line(s).is_some()
    }

    /// An empty list to read again after the program became ready, even if
    /// routing already knows that no sign-in fits.
    fn fresh_model_list(&self, s: &App) -> bool {
        let programs = &s.data.harness_programs.programs;
        self.form
            .offers_listed()
            .is_some_and(source::Choices::lacks_a_sign_in)
            && self
                .program_here()
                .is_some_and(|program| programs.just_ready(program, crate::gate::now(s)))
    }

    /// The person answered a request to let this computer's routing see
    /// withheld keys. The lists that are empty because it couldn't see them
    /// are read again.
    pub(crate) fn keys_answered(&mut self) {
        self.form.reread_withheld_models();
    }

    fn model_settings(&self) -> bool {
        self.steps.is_some()
            && self.changed.is_none()
            && self.dispatch.is_none()
            && self.choosing.is_none()
            && matches!(self.page, Page::Form)
    }

    fn finish_models(
        &mut self,
        harness: &str,
        result: Result<source::Choices, String>,
        just_ready: bool,
        now: std::time::Instant,
        on_top: bool,
        tx: &mut Tx,
    ) -> bool {
        use alfonso_core::panes::empty_models::RETRY;
        let changed = self.form.finish_models(harness, result);
        let empty = |list: &source::Choices| list.models.is_empty();
        let waits = self.form.pending_models()
            || just_ready && self.form.offers_listed().is_some_and(empty);
        if self.form.harness() == harness && waits {
            self.model_retry = Some((harness.into(), now + RETRY));
            tx.wake_after(RETRY);
        }
        // The menu replaces the empty-list button at a different element path.
        if changed
            && on_top
            && matches!(self.page, Page::Form)
            && self.form.lists_models()
            && tx.focused() == Some(MODELS_OPEN)
        {
            crate::ui::focus_when_shown(tx, MODEL);
        }
        changed
    }

    fn material(&self) -> Material {
        Material {
            name: self.name.text.clone(),
            purpose: self.purpose.text.clone(),
            place: self.form.place.clone(),
            computer: self.computer_name().map(str::to_owned),
            persona: self.form.persona().cloned(),
            persona_at: self.form.persona_at(),
            picks: self.form.picked_lists().to_vec(),
            avatar: self.form.avatar().cloned(),
            harness: self.form.harness(),
            model: self.form.model(),
        }
    }

    /// Making keeps the draft that was sent, so a Here retry must compare
    /// its held folders with the local registry, without replacing them.
    fn local_folders_current(&self, s: &App) -> bool {
        match &self.form.place.placement {
            Placement::Head { project: id } | Placement::Hire { project: id } => {
                project(s, id).is_some_and(|row| Folders::of(row) == self.form.place.folders)
            }
            Placement::Cto { workspace: id, .. } => {
                workspace(s, id).and_then(|row| row.root.as_ref()?.as_ref())
                    == self.form.place.folder.as_ref()
            }
        }
    }

    fn dispatch_facts(&self, s: &App, retry: bool) -> Option<(Operation, DispatchFacts)> {
        if restart::required(s) {
            return None;
        }
        let dispatch = self.dispatch.as_ref()?;
        if self.stale(s).is_some()
            || self.checking()
            || self.choosing.is_some()
            || self.program_line(s).is_some()
            || (!retry && !self.program_ready(s))
            || !elsewhere::current(s, self)
        {
            return None;
        }
        // A new hire that got no answer goes again exactly as it went, even
        // once its folder has gone: the press on Try again reads that
        // computer's folders and says so then.
        let resend = retry && self.changed.is_none();
        let (operation, request, folders) = if resend {
            let Page::Making(making) = &self.page else {
                return None;
            };
            let (operation, request) = making.retry()?;
            (operation, request, None)
        } else {
            let folders = if self.is_paired() {
                Some(self.form.paired_folder_review()?)
            } else {
                if !self.local_folders_current(s) {
                    return None;
                }
                None
            };
            let (operation, request, _) =
                self.form
                    .request(&self.purpose.text, &self.name.text, || dispatch.key.clone())?;
            (operation, request, folders)
        };
        let facts = DispatchFacts {
            material: self.material(),
            place: self.there.as_ref().map(|there| there.place.clone()),
            folders,
            request,
        };
        if retry {
            let Page::Making(making) = &self.page else {
                return None;
            };
            if !making.can_retry() || !resend && dispatch.attempt.as_deref() != Some(&facts) {
                return None;
            }
        } else if !matches!(self.page, Page::Form) {
            return None;
        }
        let operation = match &self.changed {
            Some(changed) => {
                if !s
                    .data
                    .proposal_operations
                    .may_send(&changed.review, &facts.request)
                {
                    return None;
                }
                changed.review.at.operation(operation)
            }
            // The press names the computer by its pairing and link, beside
            // the project, folder, persona and model the request holds.
            None => facts.place.as_ref()?.operation(None, operation),
        };
        Some((operation, facts))
    }
}

fn observe_dispatch(s: &mut App, which: WindowId) -> bool {
    let Some((opened, dispatch)) =
        opened(s, which).and_then(|opened| Some((opened, opened.dispatch.as_ref()?)))
    else {
        return false;
    };
    let retry = matches!(opened.page, Page::Making(_));
    let next = opened.dispatch_facts(s, retry).map(|(_, facts)| facts);
    let lost_local_folders =
        dispatch.attempt.is_some() && !opened.is_paired() && !opened.local_folders_current(s);
    if dispatch.ready.as_deref() == next.as_ref() && !lost_local_folders {
        return false;
    }
    let dispatch = opened_mut(s, which).unwrap().dispatch.as_mut().unwrap();
    dispatch.revision += 1;
    dispatch.ready = next.map(Box::new);
    if lost_local_folders {
        dispatch.attempt = None;
    }
    true
}

pub(super) fn dispatch_control(s: &App, opened: &Opened, retry: bool) -> Option<DispatchControl> {
    let dispatch = opened.dispatch.as_ref()?;
    let ready = dispatch.ready.as_deref()?;
    let (_, current) = opened.dispatch_facts(s, retry)?;
    (*ready == current).then(|| DispatchControl {
        opening: opened.opening().to_owned(),
        revision: dispatch.revision,
        retry,
    })
}

impl DispatchControl {
    pub(super) fn press_key(&self) -> String {
        let control = if self.retry { RETRY } else { HIRE };
        format!("{control}-{}-{}", self.opening, self.revision)
    }

    pub(super) fn activate(&self, s: &mut App, tx: &mut Tx) {
        let which = s.windows.id_of(tx.window_key());
        let Some(opened) = opened(s, which) else {
            return;
        };
        if tx.key_repeat() || dispatch_control(s, opened, self.retry).as_ref() != Some(self) {
            return;
        }
        let Some((mut operation, facts)) = opened.dispatch_facts(s, self.retry) else {
            return;
        };
        operation.target = format!("{:?}", (&self.opening, self.revision, &operation.target));
        let control = if self.retry { RETRY } else { HIRE };
        if opened.is_paired() {
            if s.authorizes(control, &operation, tx) {
                start_check(
                    s,
                    which,
                    &self.opening,
                    FolderCheck {
                        facts: Box::new(facts),
                        operation,
                        revision: self.revision,
                        retry: self.retry,
                    },
                    tx,
                );
            }
        } else if s.allows(control, &operation, tx) {
            dispatch(s, facts, self.retry, tx);
        }
    }
}

fn dispatch(s: &mut App, facts: DispatchFacts, retry: bool, tx: &mut Tx) {
    let opened = opened_mut(s, tx.window_key()).expect("the form that authorized the hire");
    let review = opened
        .changed
        .as_ref()
        .map(|changed| changed.review.clone());
    let dispatch = opened.dispatch.as_mut().expect("the hire being sent");
    let request = facts.request.clone();
    dispatch.ready = None;
    dispatch.retry_note = None;
    if retry {
        let Page::Making(making) = &mut opened.page else {
            unreachable!("retry on Making")
        };
        making.resend();
    } else {
        let name = facts.material.name.trim().to_owned();
        let head = facts
            .material
            .place
            .head
            .as_ref()
            .filter(|_| matches!(facts.material.place.placement, Placement::Hire { .. }))
            .map(|head| head.name.clone());
        // A proposal's page says nothing of the computer, as its card has.
        let computer = opened
            .there
            .as_ref()
            .filter(|_| review.is_none())
            .and_then(|there| there.name.as_deref());
        opened.page = Page::Making(Box::new(
            Making::new(name, request.clone(), head).on(computer),
        ));
        dispatch.attempt = Some(Box::new(facts));
    }
    if let Some(review) = review {
        Shown::apply(&mut s.data.proposal_operations, |operations| {
            operations.start(review, request.clone());
            true
        });
    }
    send(s, tx, Call::Hire(request));
    crate::ui::focus_when_shown(tx, CLOSE);
}

/// The one press that hires: the gate lets it through once, and the request
/// it names goes, exactly. In New Alfonso's last step the same press first
/// makes the workspace or project the hire goes into, when it is new: the
/// operation it authorises names those writes and the hire, in order.
fn hire(s: &mut App, tx: &mut Tx) {
    if restart::required(s) {
        return;
    }
    let Some(opened) = editable(s, tx.window_key()) else {
        return;
    };
    // While a creature is being chosen, the form waits for Use or Cancel.
    if opened.dispatch.is_some()
        || !matches!(opened.page, Page::Form)
        || *opened.drawn_choices.borrow() != opened.live_choices()
        || opened.choosing.is_some()
        || opened.program_line(s).is_some()
        || !opened.program_ready(s)
    {
        return;
    }
    let head = opened
        .form
        .place
        .head
        .as_ref()
        .map(|head| head.name.clone());
    let Some((operation, request, name)) =
        opened
            .form
            .request(&opened.purpose.text, &opened.name.text, opened.key)
    else {
        return;
    };
    let place = opened.place.as_deref().cloned();
    let operation = steps_rules::operation(place.as_ref().map(|place| &place.pending), operation);
    if !s.allows(HIRE, &operation, tx) {
        return;
    }
    let opened = opened_mut(s, tx.window_key()).expect("the form that hired");
    let supervised = matches!(opened.form.place.placement, Placement::Hire { .. });
    let place_steps = match (
        opened.steps.as_deref().map(|flow| flow.rules.step()),
        &place,
    ) {
        (Some(Step::Hire(space, spot)), Some(_)) => steps_rules::place_steps(space, spot),
        _ => Vec::new(),
    };
    opened.page = Page::Making(Box::new(
        Making::new(name, request.clone(), head.filter(|_| supervised)).with_place(place_steps),
    ));
    let call = match place {
        Some(place) => Call::PlaceThenHire(Box::new(place.pending), request),
        None => Call::Hire(request),
    };
    send(s, tx, call);
    crate::ui::focus_when_shown(tx, CLOSE);
}

/// Try again sends what got no answer, or failed at a step, unchanged.
fn retry(s: &mut App, tx: &mut Tx) {
    if restart::required(s) {
        return;
    }
    let Some(Page::Making(making)) = editable(s, tx.window_key())
        .filter(|opened| opened.dispatch.is_none())
        .map(|opened| &opened.page)
    else {
        return;
    };
    let Some((operation, request)) = making.retry() else {
        return;
    };
    if !s.allows(RETRY, &operation, tx) {
        return;
    }
    if let Some(Page::Making(making)) =
        opened_mut(s, tx.window_key()).map(|opened| &mut opened.page)
    {
        making.resend();
    }
    send(s, tx, Call::Hire(request));
    crate::ui::focus_when_shown(tx, CLOSE);
}

fn send(s: &mut App, tx: &mut Tx, call: Call) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let opening = opened.opening().to_owned();
    let at = opened
        .there
        .as_ref()
        .map_or(WritePlace::Here, |there| there.place.clone());
    source::send_at(s, tx.window_key(), call, opening, at);
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
}

fn open_personas(s: &mut App, tx: &mut Tx) {
    if editable(s, tx.window_key()).is_none() {
        return;
    }
    if let Some(opened) = opened_mut(s, tx.window_key())
        && matches!(opened.page, Page::Form)
    {
        opened.page = Page::Personas;
        opened.form.list_opened();
        let picked = opened
            .form
            .persona_at()
            .or(opened.form.persona_order().first().copied())
            .unwrap_or(PersonaAt::Choice(0));
        crate::ui::focus_when_shown(tx, persona_row_key(picked));
        tx.instant();
    }
}

fn back(s: &mut App, tx: &mut Tx) -> bool {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return false;
    };
    if !matches!(opened.page, Page::Personas) {
        return false;
    }
    opened.page = Page::Form;
    crate::ui::focus_when_shown(tx, PERSONA);
    tx.instant();
    true
}

fn take_persona(s: &mut App, at: PersonaAt, tx: &mut Tx) {
    if editable(s, tx.window_key()).is_none() {
        return;
    }
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.form.pick_persona(at)
    {
        opened.picked();
        opened.sync_preview();
    }
    back(s, tx);
}

/// The workspace heads a new workspace head of workspace `workspace` may
/// report to, by name: those the fleet lists in that workspace.
fn workspace_heads(s: &App, workspace: &str) -> Vec<Head> {
    use cortexkit_agent_identity::{FleetAgentRole, Presence};
    let mut heads: Vec<Head> = s
        .data
        .fleet
        .agents
        .values()
        .filter(|agent| {
            agent.role == FleetAgentRole::WorkspaceHead
                && matches!(&agent.workspace, Presence::Present(space) if space.id == workspace)
        })
        .map(|agent| Head {
            id: agent.agent_id.clone(),
            name: agent.display_name.clone(),
        })
        .collect();
    heads.sort_by(|a, b| {
        (a.name.to_lowercase(), &a.name, &a.id).cmp(&(b.name.to_lowercase(), &b.name, &b.id))
    });
    heads
}

/// Change… on Reports to: a menu of "You" and the workspace's heads, the
/// current one checked. Picking one puts the new head under it; nothing is
/// sent until Hire.
fn open_reports_to(s: &mut App, tx: &mut Tx) {
    let Some(opened) = editable(s, tx.window_key())
        .filter(|opened| !opened.is_paired() && matches!(opened.page, Page::Form))
    else {
        return;
    };
    let opening = opened.opening().to_owned();
    let form = &opened.form;
    let Placement::Cto { workspace, .. } = &form.place.placement else {
        return;
    };
    let heads = workspace_heads(s, workspace);
    let (rows, checked) = rules::reports_to_rows(&heads, form.place.head.as_ref());
    let choices: Vec<Option<Head>> = std::iter::once(None)
        .chain(heads.into_iter().map(Some))
        .collect();
    let items = rows
        .into_iter()
        .zip(choices)
        .map(|(row, head)| {
            let opening = opening.clone();
            crate::menu::Item::action(row, move |s: &mut App, tx: &mut Tx| {
                if let Some(opened) = editable_mut(s, tx.window_key(), &opening)
                    && opened.form.pick_reports_to(head)
                {
                    opened.picked();
                    tx.instant();
                }
            })
        })
        .collect();
    crate::menu::Opened::new(REPORTS_TO.into(), rules::REPORTS_TO, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// The key of the folder at `at` among those Starts in's Change… opens.
pub(crate) fn folder_key(at: usize) -> String {
    format!("hire-start-{at}")
}

/// The scrolling body of every dialog, as `dialog.rs` keys it.
const BODY_SCROLL: &str = "dialog-content";

/// Change… on Starts in: the project's folders open in the row, with the
/// keyboard on the one chosen. Nothing changes until one is chosen.
fn open_folders(s: &mut App, tx: &mut Tx) {
    if editable(s, tx.window_key()).is_none() {
        return;
    }
    let may_read = opened(s, tx.window_key()).is_some_and(|opened| elsewhere::current(s, opened));
    let Some(opened) =
        opened_mut(s, tx.window_key()).filter(|opened| matches!(opened.page, Page::Form))
    else {
        return;
    };
    if let Some(there) = &mut opened.there {
        let reads = &mut there.reads;
        if may_read
            && opened
                .form
                .paired_folder_row()
                .is_some_and(|row| row.changeable)
            && reads.folders_due.is_none()
            && !reads
                .pending
                .iter()
                .any(|(_, read)| matches!(read, PairedRead::Folders { .. }))
        {
            reads.folders_due = Some(true);
            opened.form.set_paired_folders(PairedFolderRead::Reading);
            s.wake_for_poll();
            tx.instant();
        }
    } else if let Some(at) = opened.form.open_folders() {
        crate::ui::focus_when_shown(tx, folder_key(at));
        tx.instant();
    }
}

/// Return or a press on the folder at `at` in the open list: the chat
/// starts there. Nothing is sent until Hire.
fn choose_folder(s: &mut App, at: usize, tx: &mut Tx) {
    if editable(s, tx.window_key()).is_none() {
        return;
    }
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.form.choose_folder(at)
    {
        opened.picked();
        focus_after_folders(opened, tx);
        tx.instant();
    }
}

/// Esc in the open list: it closes and the folder chosen stays. False when
/// no list is open.
fn close_folders(s: &mut App, tx: &mut Tx) -> bool {
    if opened(s, tx.window_key()).is_none_or(|opened| opened.form.choosing_folder().is_none()) {
        return false;
    }
    let opened = opened_mut(s, tx.window_key()).expect("the form with its folders open");
    opened.form.close_folders();
    focus_after_folders(opened, tx);
    tx.instant();
    true
}

/// The keyboard goes back to Change… once the folders close, or to Hire
/// where the row no longer offers Change….
fn focus_after_folders(opened: &Opened, tx: &mut Tx) {
    let change = opened.form.paired_folder_row().map_or_else(
        || opened.form.starts_in().is_some_and(|row| row.changeable()),
        |row| row.changeable,
    );
    crate::ui::focus_when_shown(tx, if change { START_CHANGE } else { HIRE });
}

/// Takes the project's folders as the registry lists them now into the
/// form in the window `which`, written only when they differ, so its Starts
/// in row follows a list that changed while the form was open; the folder
/// chosen stays chosen ([`Form::set_folders`]). True when the form changed.
fn follow_folders(s: &mut App, which: WindowId) -> bool {
    let Some(opened) = editable(s, which)
        .filter(|opened| !opened.is_paired() && !matches!(opened.page, Page::Making(_)))
    else {
        return false;
    };
    let place = &opened.form.place;
    let Some(folders) = place
        .placement
        .project()
        .and_then(|id| folders_now(s, id, &place.folders))
        .filter(|now| *now != place.folders)
    else {
        return false;
    };
    opened_mut(s, which).is_some_and(|opened| opened.form.set_folders(folders))
}

/// Takes what the app knows of the private personas' versions into the form in
/// the window `which`, written only when it is something new. True when the
/// form changed.
fn follow_versions(s: &mut App, which: WindowId) -> bool {
    let Some(opened) = editable(s, which)
        .filter(|opened| !matches!(opened.page, Page::Making(_)) && opened.form.has_private())
    else {
        return false;
    };
    let versions = if opened.is_paired() {
        Versions::There(
            opened
                .computer_name()
                .or_else(|| opened.listed_computer(s))
                .map(str::to_owned),
        )
    } else {
        crate::source::persona_list::versions(Shown::peek(&s.data.persona_list))
    };
    if !opened.form.learns(&versions) {
        return false;
    }
    let was = opened.form.picked_version();
    let opened = opened_mut(s, which).expect("the form learning its personas' versions");
    opened.form.set_versions(versions);
    opened.sync_preview();
    let moved = opened.form.picked_version() != was;
    settle_after_move(s, which, was.is_some() && moved);
    true
}

/// The private persona picked in the window `which` is another version now:
/// a press on its way was made for the one shown before, so the window waits
/// again before a press counts.
fn settle_after_move(s: &mut App, which: WindowId, moved: bool) {
    if moved {
        crate::gate::rest_again(s, which);
    }
}

impl PairedReads {
    /// The reads of a form just put on its computer: its folders are due.
    /// `frozen_folder` and `initial_builtin` are a proposal's own folder and
    /// built-in persona.
    fn due(frozen_folder: Option<String>, initial_builtin: Option<String>) -> Self {
        Self {
            frozen_folder,
            placement: None,
            folders_due: Some(false),
            initial_builtin,
            preview: None,
            preview_due: false,
            generation: 0,
            pending: Vec::new(),
        }
    }

    fn start(&mut self, opening: &str, read: PairedRead, call: Call) -> (String, Call) {
        // The reply inbox routes by opening. Give each read a child token so
        // even leaving a selector and coming back cannot accept an old reply.
        self.generation += 1;
        let token = format!("{opening}/{}", self.generation);
        self.pending.push((token.clone(), read));
        (token, call)
    }

    fn accept_folders(
        &mut self,
        form: &mut Form,
        listing: &alfonso_core::wire::projects::PairedListing,
    ) {
        let place = PairedPlacement::from_listing(
            listing,
            &form.place.placement,
            self.frozen_folder.as_deref(),
        );
        form.set_paired_folders(PairedFolderRead::Read(place.clone()));
        self.placement = Some(place);
    }

    fn restore_folders(&self, form: &mut Form) {
        if let Some(place) = &self.placement {
            form.set_paired_folders(PairedFolderRead::Read(place.clone()));
        }
    }
}

fn start_check(s: &mut App, which: WindowId, opening: &str, check: FolderCheck, tx: &mut Tx) {
    let opened = opened_mut(s, which).expect("the form reserving the press");
    let there = opened
        .there
        .as_mut()
        .expect("only a paired press rechecks folders");
    let (token, call) = there
        .reads
        .start(opening, PairedRead::FinalFolders, Call::Enumerate);
    let at = there.place.clone();
    opened.form.set_paired_folders(PairedFolderRead::Checking);
    let dispatch = opened.dispatch.as_mut().expect("the reserved press");
    dispatch.check = Some(Box::new(check));
    dispatch.ready = None;
    dispatch.retry_note = None;
    source::send_at(s, which, call, token, at);
    // Expire the Hire press even if the folder list never arrives.
    tx.wake_after(EXPIRY + Duration::from_millis(1));
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(Duration::ZERO);
    }
    tx.instant();
}

pub(crate) fn cancel_check(opened: &mut Opened) {
    let Some(dispatch) = &mut opened.dispatch else {
        return;
    };
    let Some(check) = dispatch.check.take() else {
        return;
    };
    let reads = &mut opened
        .there
        .as_mut()
        .expect("the enumerator with a reserved press")
        .reads;
    reads
        .pending
        .retain(|(_, read)| !matches!(read, PairedRead::FinalFolders));
    if check.retry {
        reads.restore_folders(&mut opened.form);
        dispatch.retry_note = Some(CHECK_EXPIRED.into());
    } else {
        opened.form.set_paired_folders(PairedFolderRead::Expired);
    }
}

/// The page that hides the workspace came up in the window `which`: a Hire
/// press there that still waits for its folder check ends, as the gate drops
/// its authorization. A form under another dialog waits for none
/// ([`App::cover_with_reader`]).
pub(crate) fn window_unsettled(s: &mut App, which: WindowId) {
    if opened(s, which).is_some_and(Opened::checking)
        && let Some(opened) = opened_mut(s, which)
    {
        cancel_check(opened);
    }
}

fn check_current(s: &App, which: WindowId, opened: &Opened) -> bool {
    let Some(dispatch) = &opened.dispatch else {
        return false;
    };
    let Some(check) = &dispatch.check else {
        return false;
    };
    opened.stale(s).is_none()
        && elsewhere::current(s, opened)
        && opened.choosing.is_none()
        && check.retry == matches!(opened.page, Page::Making(_))
        && dispatch.revision == check.revision
        && opened.material() == check.facts.material
        && opened.changed.as_ref().is_none_or(|changed| {
            s.data
                .proposal_operations
                .may_send(&changed.review, &check.facts.request)
        })
        && s.windows
            .get(which)
            .gate
            .authorized(&check.operation, crate::gate::now(s))
}

fn finish_check(
    s: &mut App,
    which: WindowId,
    opening: &str,
    result: Result<alfonso_core::wire::projects::PairedListing, String>,
    tx: &mut Tx,
) -> bool {
    let current = s.windows.id(tx.window_key()) == Some(which)
        && opened(s, which)
            .is_some_and(|opened| opened.opening() == opening && check_current(s, which, opened));
    let Some(held) = held_opening_mut(s, which, opening) else {
        return false;
    };
    if !current {
        cancel_check(held);
        return true;
    }
    let press = held.dispatch.as_mut().expect("the hire being checked");
    let check = press.check.take().expect("the enumerator's reserved press");
    let there = held.there.as_mut().expect("the enumerator's placement");
    let reads = &mut there.reads;
    let Ok(listing) = result else {
        if check.retry {
            reads.restore_folders(&mut held.form);
            if let Some(computer) = &there.name {
                press.retry_note = Some(format!("Couldn't read the folders on {computer}."));
            }
        } else {
            held.form.set_paired_folders(PairedFolderRead::Unread);
        }
        return true;
    };
    reads.accept_folders(&mut held.form, &listing);
    // The first send may have arrived, so nothing is said of the hire but
    // why it isn't sent again. Try again stays.
    if check.retry
        && held.changed.is_none()
        && let Some(why) = held
            .form
            .paired_folder_gone(check.facts.request.params()["start_folder"].as_str())
    {
        press.retry_note = Some(why);
        return true;
    }
    if !opened(s, which)
        .and_then(|held| held.dispatch_facts(s, check.retry))
        .is_some_and(|(_, fresh)| fresh == *check.facts)
    {
        // A previous attempt cannot be reused under the newly served placement.
        if check.retry {
            opened_mut(s, which)
                .unwrap()
                .dispatch
                .as_mut()
                .unwrap()
                .attempt = None;
        }
        return true;
    }
    if s.consumes(which, &check.operation) {
        dispatch(s, *check.facts, check.retry, tx);
    } else if let Some(held) = opened_mut(s, which) {
        if check.retry {
            held.dispatch.as_mut().unwrap().retry_note = Some(CHECK_EXPIRED.into());
        } else {
            held.form.set_paired_folders(PairedFolderRead::Checking);
            held.form.set_paired_folders(PairedFolderRead::Expired);
        }
    }
    true
}

impl Opened {
    fn preview_target(form: &Form, reads: &PairedReads) -> Option<PreviewTarget> {
        if let Some(persona) = form.proposal_persona() {
            let Persona::Catalog(package) = persona else {
                return None;
            };
            return Some(PreviewTarget {
                id: form.preview_of()?,
                catalog: true,
                version: package.version.clone(),
                choice: form.persona_at(),
            });
        }
        let (id, version, catalog) = match form.persona() {
            Some(choice) => match &choice.persona.source {
                PersonaSource::Builtin => (form.preview_of()?, None, false),
                PersonaSource::Catalog { version, .. } => {
                    (form.preview_of()?, Some(version.clone()), true)
                }
                // Its exact version is part of what it is read by.
                PersonaSource::Local { .. } => (form.preview_of()?, None, false),
                PersonaSource::Unknown => return None,
            },
            None => (reads.initial_builtin.clone()?, None, false),
        };
        Some(PreviewTarget {
            id,
            catalog,
            version,
            // The frozen built-in and the exact installed built-in are the
            // same selector. The proposal and installed packages are not.
            choice: if catalog { form.persona_at() } else { None },
        })
    }

    fn sync_preview(&mut self) {
        let Some(there) = &mut self.there else {
            return;
        };
        let reads = &mut there.reads;
        let next =
            Self::preview_target(&self.form, reads).filter(|target| !target.id.trim().is_empty());
        if reads.preview == next {
            return;
        }
        reads
            .pending
            .retain(|(_, read)| !matches!(read, PairedRead::Preview(_)));
        if let Some(target) = &next {
            self.form.start_preview(&target.id);
        }
        reads.preview_due = next.is_some();
        reads.preview = next;
    }

    fn paired_calls(&mut self) -> Vec<(String, Call)> {
        let opening = &self.opening().to_owned();
        let reads = &mut self.there.as_mut().expect("paired form").reads;
        let mut calls = Vec::new();
        if let Some(picker) = reads.folders_due.take() {
            calls.push(reads.start(opening, PairedRead::Folders { picker }, Call::Enumerate));
        }
        if self.form.personas_due() {
            self.form.start_personas();
            calls.push(reads.start(opening, PairedRead::Personas, Call::Personas));
        }
        if let Some(harness) = self.form.models_due() {
            reads
                .pending
                .retain(|(_, read)| !matches!(read, PairedRead::Models(_)));
            self.form.start_models(harness);
            calls.push(reads.start(
                opening,
                PairedRead::Models(harness),
                Call::Models(harness.into()),
            ));
        }
        if std::mem::take(&mut reads.preview_due)
            && let Some(target) = reads.preview.clone()
        {
            let call = Call::Preview(target.id.clone());
            calls.push(reads.start(opening, PairedRead::Preview(target), call));
        }
        calls
    }
}

/// A lost or replaced review stays stale even if later lists look the same.
/// Remember the first computer name before a disconnect can remove it.
fn maintain_changed(s: &mut App, which: WindowId) -> bool {
    let window = s.windows.get(which);
    let updates: Vec<_> = window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| {
            let Dialog::Hire(opened) = dialog else {
                return None;
            };
            let changed = opened.changed.as_ref()?;
            if changed.stale.is_some() {
                return None;
            }
            let stale = opened.stale(s);
            let name = (stale.is_none() && opened.computer_name().is_none())
                .then(|| opened.listed_computer(s).map(str::to_owned))
                .flatten();
            (stale.is_some() || name.is_some()).then(|| (opened.opening().to_owned(), stale, name))
        })
        .collect();
    for (opening, stale, name) in &updates {
        let opened = held_opening_mut(s, which, opening).expect("the changed form in this window");
        if stale.is_some() {
            cancel_check(opened);
        }
        if let Some(words) = stale {
            opened.changed.as_mut().expect("a proposal review").stale = Some(words);
            if let Some(there) = &mut opened.there {
                there.reads.pending.clear();
                opened.form.lose_paired_binding();
            }
        } else if let Some(name) = name
            && let Some(there) = &mut opened.there
        {
            opened.form.identify_paired_computer(name);
            there.name = Some(name.clone());
        }
    }
    !updates.is_empty()
}

fn poll_paired(s: &mut App, which: WindowId) -> bool {
    let Some(opened) = editable(s, which)
        .filter(|opened| matches!(opened.page, Page::Form) && opened.choosing.is_none())
    else {
        return false;
    };
    let Some(there) = &opened.there else {
        return false;
    };
    let reads = &there.reads;
    if !elsewhere::current(s, opened) {
        return false;
    }
    if reads.folders_due.is_none()
        && !opened.form.personas_due()
        && opened.form.models_due().is_none()
        && !reads.preview_due
    {
        return false;
    }
    let at = there.place.clone();
    if !matches!(at, WritePlace::Paired { .. }) {
        return false;
    }
    let calls = opened_mut(s, which)
        .expect("the form starting reads")
        .paired_calls();
    let started = !calls.is_empty();
    for (token, call) in calls {
        source::send_at(s, which, call, token, at.clone());
    }
    started
}

/// The dialog's keys, before whatever holds the keyboard inside it: Esc
/// closes the folders open in Starts in or leaves the personas for the
/// form, the arrows move through either list, and Cmd+Return (Ctrl+Return
/// elsewhere) hires from anywhere in the form.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if avatar::key(s, ev, tx) {
        return true;
    }
    let Some(opened) = opened(s, tx.window_key()) else {
        return false;
    };
    let personas = matches!(opened.page, Page::Personas);
    let folders = matches!(opened.page, Page::Form) && opened.form.choosing_folder().is_some();
    let plain = ev.mods == Mods::default();
    if ev.key == Key::Escape && plain {
        // The folders close back to their row; the personas go back to the
        // form; the form, in New Alfonso's box, goes back to the projects.
        return close_folders(s, tx) || back(s, tx) || steps::back_from_hire(s, tx);
    }
    if opened.stale(s).is_some() {
        return false;
    }
    if opened.checking() {
        return false;
    }
    if folders && plain && matches!(ev.key, Key::Up | Key::Down) {
        let by = if ev.key == Key::Up { -1 } else { 1 };
        if let Some(at) =
            opened_mut(s, tx.window_key()).and_then(|opened| opened.form.step_folder(by))
        {
            crate::ui::focus(tx, folder_key(at));
            // The list can run past the bottom of a short window: the body
            // scrolls the row the keyboard reached into sight.
            tx.scroll_into_view_in(BODY_SCROLL, folder_key(at));
            tx.instant();
        }
        return true;
    }
    if personas && plain && matches!(ev.key, Key::Up | Key::Down) {
        let by = if ev.key == Key::Up { -1 } else { 1 };
        if let Some(at) = opened_mut(s, tx.window_key()).and_then(|opened| {
            let old = opened.form.persona_at();
            let at = opened.form.step_persona(by)?;
            if old != opened.form.persona_at() {
                opened.picked();
                opened.sync_preview();
            }
            Some(at)
        }) {
            crate::ui::focus(tx, persona_row_key(at));
            tx.instant();
        }
        return true;
    }
    // The app's primary modifier: Command on macOS, Control elsewhere.
    let chord = ev.key == Key::Enter && ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    if chord && matches!(opened.page, Page::Form) {
        if restart::required(s) {
            return true;
        }
        if !tx.key_repeat() {
            if let Some(dispatch) = &opened.dispatch {
                if let Some(control) = dispatch_control(s, opened, false)
                    && dispatch.presented.get() == Some(control.revision)
                {
                    control.activate(s, tx);
                }
            } else {
                hire(s, tx);
            }
        }
        return true;
    }
    false
}

/// Takes what the fleet says of the Fonso whose hire failed at a step: that
/// Prefrontal tries again, or that the Fonso runs. That it runs is taken as
/// the answer it stands for, on the one path every answer takes, so all that
/// follows a hire happens once. Ends the follows no open dialog needs.
fn follow_start(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    end_follows(s);
    let Some((opening, agent, news)) = opened(s, which).and_then(|opened| {
        let follow = s.data.hire_follows.of(opened.opening())?;
        Some((
            opened.opening().to_owned(),
            follow.agent().to_owned(),
            follow.news().cloned(),
        ))
    }) else {
        return false;
    };
    let held = opened(s, which).expect("the dialog that hired");
    let Page::Making(making) = &held.page else {
        return false;
    };
    // Tried on a copy, since taking the window's own is a write, which
    // builds the window again.
    let mut told = making.clone();
    match told.hear(&agent, news.as_ref()) {
        Heard::Nothing => false,
        Heard::Changed => {
            opened_mut(s, which).expect("the dialog that hired").page = Page::Making(told);
            true
        }
        Heard::Runs => {
            let request = making.request().clone();
            let held = opened_mut(s, which).expect("the dialog that hired");
            // A press on Try again that still waits for its folder check
            // has nothing left to send.
            cancel_check(held);
            if let Some(dispatch) = &mut held.dispatch {
                dispatch.retry_note = None;
            }
            let reply = Reply {
                opening,
                answer: Answer::Hired(request, Ok(Hired::Started { agent })),
            };
            crate::panes::ask_dialog::proposal::answer_received(&mut s.data, &reply);
            answered(s, which, reply, tx);
            // Try again, which the failed step gave the keyboard to, is gone.
            if opened(s, which).is_some() {
                crate::ui::focus_when_shown(tx, CLOSE);
            }
            true
        }
    }
}

/// A follow ends with its dialog, or once the dialog's steps have settled.
fn end_follows(s: &mut App) {
    let ended: Vec<String> = s
        .data
        .hire_follows
        .openings()
        .filter(|opening| {
            !s.windows.ids().into_iter().any(|window| {
                held_opening(s, window, opening).is_some_and(
                    |held| matches!(&held.page, Page::Making(making) if making.listens()),
                )
            })
        })
        .map(str::to_owned)
        .collect();
    if !ended.is_empty() {
        s.data
            .hire_follows
            .retain(|opening| !ended.iter().any(|gone| gone == opening));
    }
}

/// Only a new form without a choice takes a default. Let the computer and
/// its program list settle before asking for the selected program's models.
fn first_program(s: &mut App, which: WindowId) -> bool {
    use crate::source::programs::{self, List};
    let Some(held) = editable(s, which).filter(|held| held.form.waiting_for_program()) else {
        return false;
    };
    if elsewhere::undecided(s, held) || !elsewhere::current(s, held) {
        return false;
    }
    let list = programs::list(s, &held.program_place());
    let program = list.first_for_hire();
    if program.is_none() && list != List::Older {
        return false;
    }
    opened_mut(s, which)
        .expect("the form waiting for a program")
        .form
        .start_program(program)
}

/// Starts the wizard's early persona read or the open form's reads, and
/// takes the avatar's picture once drawn.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if restart::poll(s, which, tx) {
        return true;
    }
    let review_changed =
        maintain_changed(s, which) | elsewhere::maintain(s, which) | follow_start(s, which, tx);
    if elsewhere::show_hired(s, which, tx) {
        return true;
    }
    let check_expired = opened(s, which)
        .is_some_and(|opened| opened.checking() && !check_current(s, which, opened));
    if check_expired {
        cancel_check(opened_mut(s, which).expect("the form with an expired check"));
    }
    let folders_changed = follow_folders(s, which);
    let versions_changed = follow_versions(s, which);
    let program_changed = first_program(s, which);
    let dispatch_changed = observe_dispatch(s, which);
    let drawn = refresh_art(s, which)
        | avatar::refresh(s, which)
        | folders_changed
        | versions_changed
        | program_changed
        | review_changed
        | check_expired
        | dispatch_changed;
    let Some(opened) = opened(s, which) else {
        steps::poll_personas(s, which);
        return drawn;
    };
    if opened.stale(s).is_some() || matches!(opened.page, Page::Making(_)) {
        return drawn;
    }
    let awaits = opened.fresh_model_list(s);
    let due = opened
        .model_retry
        .as_ref()
        .filter(|(harness, _)| harness == opened.form.harness())
        .map(|(_, due)| *due <= crate::gate::now(s));
    if matches!(opened.page, Page::Form)
        && opened.choosing.is_none()
        && !opened.form.models_reading()
        && (opened.form.pending_models() || awaits)
        // The list from before the installation is read again at once.
        && due.unwrap_or(awaits)
    {
        let opened = opened_mut(s, which).expect("the form reading models");
        opened.model_retry = None;
        opened.form.reread_models();
    }
    let opened = self::opened(s, which).expect("the form being polled");
    if opened.is_paired() {
        return poll_paired(s, which) | drawn;
    }
    if elsewhere::undecided(s, opened) {
        return drawn;
    }
    // A changed list closes before a stale row can be picked. Restore focus
    // only if the list held it, never to the Hire button.
    if folders_changed && tx.focus_within("hire-start-folders") {
        let changeable = opened.form.starts_in().is_some_and(|row| row.changeable());
        crate::ui::focus_when_shown(
            tx,
            if changeable {
                START_CHANGE
            } else {
                super::SURFACE
            },
        );
    }
    let again = opened.form.rereads_personas();
    let personas = again
        || opened.steps.as_ref().map_or_else(
            || opened.form.personas == Reading::Queued,
            |flow| flow.personas.due(true) && !matches!(opened.form.personas, Reading::Read(_)),
        );
    let models = opened.form.models_due();
    let preview = opened.form.preview_due();
    if !personas && models.is_none() && preview.is_none() {
        return drawn;
    }
    let opening = opened.opening().to_owned();
    let opened = opened_mut(s, which).expect("the form reading");
    let personas_opening = personas.then(|| match opened.steps.as_mut() {
        Some(flow) if again => {
            opened.form.start_personas();
            flow.opening.clone()
        }
        Some(flow) => {
            flow.personas.start();
            flow.personas.fill(&mut opened.form);
            flow.opening.clone()
        }
        None => {
            opened.form.start_personas();
            opening.clone()
        }
    });
    if let Some(harness) = models {
        opened.form.start_models(harness);
    }
    if let Some(persona) = &preview {
        opened.form.start_preview(persona);
    }
    if let Some(personas_opening) = personas_opening {
        source::send(s, which, Call::Personas, personas_opening);
    }
    if let Some(harness) = models {
        source::send(s, which, Call::Models(harness.into()), opening.clone());
    }
    if let Some(persona) = preview {
        source::send(s, which, Call::Preview(persona), opening);
    }
    true
}

/// See…: the configuration page over the form, showing what the persona
/// picked would make the Alfonso of. Back returns to the form.
fn see_made_of(s: &mut App, tx: &mut Tx) {
    let Some(opened) = editable(s, tx.window_key()) else {
        return;
    };
    let rules::MadeOf::Read(read) = opened.form.made_of() else {
        return;
    };
    let persona = opened
        .form
        .persona()
        .map(|choice| opened.form.persona_title(choice).to_owned());
    let page =
        crate::dialog::persona_config::Opened::preview(&opened.name.text, persona, read.clone());
    crate::dialog::persona_config::cover(s, page, SEE, tx);
}

/// Another avatar: a new random creature for the new Alfonso, in place of
/// the one the form shows. Nothing is sent until Hire.
fn another_avatar(s: &mut App, tx: &mut Tx) {
    let Some(make) = editable(s, tx.window_key())
        .filter(|opened| matches!(opened.page, Page::Form))
        .map(|opened| opened.avatar)
    else {
        return;
    };
    let Some(avatar) = make() else {
        return;
    };
    if let Some(opened) = opened_mut(s, tx.window_key())
        && opened.form.pick_avatar(avatar)
    {
        opened.picked();
        tx.instant();
    }
}

/// The avatar the form shows, at the size the import sheet's project page
/// draws one.
fn wanted_art(opened: &Opened) -> Vec<Picture> {
    let size = crate::creatures::PickerSize::Tile;
    opened
        .form
        .avatar()
        .map(|avatar| (avatar.clone(), size))
        .into_iter()
        .collect()
}

/// Takes the avatar's picture drawn since, and starts drawing the one the
/// form shows. True when a picture arrived.
fn refresh_art(s: &mut App, which: WindowId) -> bool {
    let Some(opened) = opened(s, which) else {
        return false;
    };
    let arrived = opened.art.arrivals();
    let wanted = wanted_art(opened);
    let scale = s.creatures.drawn_scale();
    if arrived.is_empty() && opened.art.matches(&wanted, scale) {
        return false;
    }
    let wake = s.poll_waker();
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let changed = !arrived.is_empty();
    opened.art.take(arrived);
    opened.art.start(wanted, scale, wake);
    changed
}

/// Whether `dialog` is the hire dialog, or the proposal card, that opened as
/// `opening`.
pub(super) fn sent(dialog: &Dialog, opening: &str) -> bool {
    match dialog {
        Dialog::Hire(opened) => {
            opened.opening() == opening
                || opened.steps().is_some_and(|flow| flow.opening == opening)
                || opened.there.as_ref().is_some_and(|there| {
                    there
                        .reads
                        .pending
                        .iter()
                        .any(|(token, _)| token == opening)
                })
        }
        Dialog::Ask(opened) => crate::panes::ask_dialog::proposal_opening(opened) == Some(opening),
        _ => steps::sent(dialog, opening),
    }
}

pub(super) fn covered_sender(s: &App, opening: &str) -> Option<WindowId> {
    s.windows.ids().into_iter().find(|&which| {
        s.windows
            .get(which)
            .covered_dialogs
            .iter()
            .any(|(dialog, _)| matches!(dialog, Dialog::Hire(_)) && sent(dialog, opening))
    })
}

fn paired_answered(s: &mut App, which: WindowId, reply: Reply, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let Some((opening, _)) = reply.opening.split_once('/') else {
        return false;
    };
    let uncovered = opened(s, which).is_some_and(|opened| opened.opening() == opening);
    let active = *s.windows.get(which).window_active;
    let Some(at) = held_opening(s, which, opening)
        .and_then(|opened| opened.there.as_ref())
        .and_then(|there| {
            there
                .reads
                .pending
                .iter()
                .position(|(token, _)| token == &reply.opening)
        })
    else {
        return false;
    };
    if held_opening(s, which, opening).is_none_or(|held| held.stale(s).is_some()) {
        return false;
    }
    let Some(opened) = held_opening_mut(s, which, opening) else {
        return false;
    };
    let Some(there) = &mut opened.there else {
        return false;
    };
    let reads = &mut there.reads;
    let (_, read) = reads.pending.swap_remove(at);
    match (read, reply.answer) {
        (PairedRead::Folders { picker }, Answer::Enumerated(result)) => match result {
            Ok(listing) => {
                reads.accept_folders(&mut opened.form, &listing);
                if picker
                    && uncovered
                    && matches!(opened.page, Page::Form)
                    && opened.choosing.is_none()
                    && let Some(at) = opened.form.open_folders()
                {
                    crate::ui::focus_when_shown(tx, folder_key(at));
                }
            }
            Err(_) => {
                opened.form.set_paired_folders(PairedFolderRead::Unread);
            }
        },
        (PairedRead::FinalFolders, Answer::Enumerated(result)) => {
            return finish_check(s, which, opening, result, tx);
        }
        (PairedRead::Personas, Answer::Personas(result)) => {
            reads.initial_builtin = None;
            let was = opened.form.picked_version();
            opened.form.finish_personas(result);
            opened.sync_preview();
            let moved = was.is_some() && opened.form.picked_version() != was;
            settle_after_move(s, which, moved);
            follow_versions(s, which);
        }
        (PairedRead::Models(wanted), Answer::Models(harness, result)) if wanted == harness => {
            return opened.finish_models(&harness, result, false, now, uncovered && active, tx);
        }
        (PairedRead::Preview(target), Answer::Preview(id, result)) if target.id == id => {
            let result = result.and_then(|read| {
                if matches_preview(&read, &id, target.catalog, target.version.as_deref()) {
                    Ok(read)
                } else if target.catalog {
                    Err(NOT_INSTALLED.into())
                } else {
                    Err("The answer about what it is made of couldn’t be read.".into())
                }
            });
            opened.form.finish_preview(&id, result);
        }
        _ => return false,
    }
    true
}

/// The words, by names the app holds, for a refusal of what makes the place
/// the hire opened as `opening` in the window `which` goes into: a project
/// with no folder, or a project's move into a workspace. `None` for any other
/// refusal, or any other place.
fn place_refusal(
    s: &App,
    which: WindowId,
    opening: &str,
    failure: &alfonso_core::wire::projects::Failure,
) -> Option<String> {
    let opened = held_opening(s, which, opening)?;
    let name = match opened.steps()?.rules.step() {
        Step::Hire(_, steps_rules::Spot::NewProject { name, folder: None }) => name,
        Step::Hire(_, steps_rules::Spot::Unplaced { .. }) => {
            return Some(crate::panes::projects::move_refused(s, failure));
        }
        _ => return None,
    };
    let id = opened
        .place
        .as_deref()
        .map(|place| place.ids.project.as_str());
    crate::panes::projects::no_folder_refusal(s, failure, name, id)
}

fn changed_hired(
    s: &mut App,
    which: WindowId,
    opening: &str,
    request: &Request,
    result: Result<alfonso_core::wire::hire::Hired, alfonso_core::wire::agent_details::Failure>,
    tx: &mut Tx,
) -> bool {
    let Some(held) = held_opening(s, which, opening) else {
        return false;
    };
    let uncovered = opened(s, which).is_some_and(|shown| shown.opening() == opening);
    let current = held.stale(s).is_none();
    let connection_current = held
        .changed
        .as_ref()
        .is_some_and(|changed| changed.review.link_current(&s.data));
    let held = held_opening_mut(s, which, opening).expect("the form receiving its hire receipt");
    let (Some(changed), Some(dispatch), Page::Making(making)) =
        (&mut held.changed, &mut held.dispatch, &mut held.page)
    else {
        return false;
    };
    // A receipt belongs to this opening, even if the decision has since
    // left the pending list. Only another dispatch would need it there.
    let cannot_ask =
        held.there.is_none() && matches!(result, Err(agent_details::Failure::CannotAsk));
    if !making.finish(request, result) {
        return false;
    }
    dispatch.ready = None;
    match making.refusal_code() {
        Some("proposal_not_open") if connection_current => changed.stale = Some(CLOSED),
        Some("ask_revised") if connection_current && changed.stale.is_none() => {
            changed.stale = Some(REOPEN);
        }
        _ => {}
    }
    if let Some(words) = making.refused() {
        if current && changed.stale.is_none() {
            held.form.persona_refused(making.refusal_code());
            match making.proposal_outcome() {
                Some(ProposalHireOutcome::Refused {
                    refresh: Some(RefusalRead::Folders),
                    ..
                }) => {
                    if let Some(there) = &mut held.there {
                        there.reads.folders_due = Some(false);
                        held.form.set_paired_folders(PairedFolderRead::Reading);
                    }
                }
                Some(ProposalHireOutcome::Refused {
                    refresh: Some(RefusalRead::Models),
                    ..
                }) => {
                    held.form.refresh_refused_model(making);
                }
                _ => {}
            }
        }
        dispatch.attempt = None;
        dispatch.key = (held.key)();
        held.form
            .refuse_here(words, cannot_ask.then(|| "No Fonso was hired.".into()));
        held.page = Page::Form;
        if uncovered && current && changed.stale.is_none() {
            crate::ui::focus_when_shown(tx, HIRE);
        }
    } else if uncovered && current && changed.stale.is_none() && making.can_retry() {
        crate::ui::focus_when_shown(tx, RETRY);
    }
    if cannot_ask {
        s.data.operator_prompt_after_refusal(true);
        s.wake_for_poll();
    }
    true
}

/// A reply to what the dialog in the window `which` read or sent.
pub(super) fn answered(s: &mut App, which: WindowId, reply: Reply, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    if crate::source::start::owns(s, &reply) {
        return crate::source::start::answered(s, reply);
    }
    if reply.opening.contains('/') {
        return paired_answered(s, which, reply, tx);
    }
    let reply = match reply {
        Reply {
            opening,
            answer: Answer::Hired(request, result),
        } if request.params()["proposal"].is_string()
            && held_opening(s, which, &opening).is_some_and(|held| held.changed.is_some()) =>
        {
            return changed_hired(s, which, &opening, &request, result, tx);
        }
        reply => reply,
    };
    // A question can stand over the form that waits for this, which it
    // isn't the answer to.
    let card_waits =
        |dialog: &Dialog| matches!(dialog, Dialog::Ask(_)) && sent(dialog, &reply.opening);
    let form_waits =
        |dialog: &Dialog| !matches!(dialog, Dialog::Ask(_)) && sent(dialog, &reply.opening);
    if s.dialog_in(which, card_waits).is_some()
        || matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(_)))
            && s.dialog_in(which, form_waits).is_none()
    {
        return crate::panes::ask_dialog::proposal_answered(s, which, reply, tx);
    }
    let answer = match reply.answer {
        Answer::Personas(result) => {
            let held = held_forms(s, which).next();
            if let Some(opened) = held {
                let opening = opened
                    .steps()
                    .map_or(opened.opening(), |flow| &flow.opening);
                if opening != reply.opening
                    || opened.stale(s).is_some()
                    || opened.is_paired() && opened.steps.is_none()
                {
                    return false;
                }
                let own = opened.opening().to_owned();
                let opened = held_opening_mut(s, which, &own).expect("the form just read");
                let there = opened.is_paired();
                let was = opened.form.picked_version();
                if !there && result.is_err() && opened.form.rereading_personas() {
                    opened.form.finish_personas(result);
                } else if let Some(flow) = opened.steps.as_mut() {
                    flow.personas.finish(result);
                    // These are this computer's, kept for a form that comes
                    // back to it.
                    if there {
                        return false;
                    }
                    flow.personas.fill(&mut opened.form);
                } else {
                    opened.form.finish_personas(result);
                }
                let moved = was.is_some() && opened.form.picked_version() != was;
                let private = opened.form.has_private();
                settle_after_move(s, which, moved);
                follow_versions(s, which);
                if private {
                    // Another part of the step reads the list of versions.
                    s.wake_for_poll();
                }
                return true;
            }
            steps::save_personas(s, which, &reply.opening, result);
            return false;
        }
        answer => answer,
    };
    // A refusal of making a project with no folder, or of moving one into a
    // workspace, names whom and what it is about, by names the app holds, so
    // it is worded before the form is taken to change.
    let named_words = match &answer {
        Answer::Placed(_, Err(failure)) => place_refusal(s, which, &reply.opening, failure),
        _ => None,
    };
    // A dialog over the form, such as the choice of its model or a question,
    // keeps nothing from it of what it reads or sent. The keyboard and the
    // window's page stay with that dialog, though.
    let on_top = opened(s, which).is_some_and(|top| top.opening() == reply.opening);
    let active = *s.windows.get(which).window_active;
    let Some(opened) = held_opening(s, which, &reply.opening) else {
        // Its dialog closed: the hire carries on, and the new Alfonso shows
        // in the rail once the fleet lists it.
        return false;
    };
    if (opened.stale(s).is_some() || opened.is_paired())
        && matches!(answer, Answer::Models(..) | Answer::Preview(..))
    {
        return false;
    }
    let programs = &s.data.harness_programs.programs;
    let just_ready = opened
        .program_here()
        .is_some_and(|program| programs.just_ready(program, now));
    let opened = held_opening_mut(s, which, &reply.opening).expect("the form receiving its answer");
    let mut cannot_ask = false;
    match answer {
        Answer::Models(harness, result) => {
            opened.finish_models(&harness, result, just_ready, now, on_top && active, tx);
        }
        Answer::Preview(persona, result) => {
            opened.form.finish_preview(&persona, result);
        }
        Answer::Placed(pending, result) => {
            let Page::Making(making) = &mut opened.page else {
                return false;
            };
            match result {
                Ok(()) => {
                    making.placed();
                    if let Some(place) = opened.place.take()
                        && let Some(flow) = opened.steps.as_mut()
                    {
                        flow.rules
                            .made(place.ids.workspace.as_deref(), &place.ids.project);
                    }
                }
                Err(failure) => {
                    // Nothing was hired: the form comes back saying which
                    // write failed and what was made, and its next press
                    // makes only what is left, under the same keys.
                    let step = opened.steps.as_deref().map(|flow| flow.rules.step());
                    let words = match step {
                        Some(Step::Hire(space, spot)) => match &named_words {
                            Some(words) => steps_rules::place_refused_in(
                                &pending, &failure, words, space, spot,
                            ),
                            None => steps_rules::place_refused(&pending, &failure, space, spot),
                        },
                        _ => failure.words().into(),
                    };
                    cannot_ask = opened.there.is_none() && failure.cannot_ask();
                    let setup_first = cannot_ask.then(|| match step {
                        Some(Step::Hire(space, spot)) => {
                            steps_rules::place_refused_in(&pending, &failure, "", space, spot)
                        }
                        _ => "No Fonso was hired.".into(),
                    });
                    if let Some(place) = opened.place.as_mut() {
                        place.pending = *pending;
                    }
                    opened.form.refuse_here(words, setup_first);
                    opened.page = Page::Form;
                    if on_top {
                        crate::ui::focus_when_shown(tx, HIRE);
                    }
                }
            }
            // The registry lists what was made from now on.
            Shown::quiet(&mut s.data.projects).refresh_due = true;
        }
        Answer::GoesAgain(was, next) => {
            let Page::Making(making) = &mut opened.page else {
                return false;
            };
            making.goes_as(&was, next);
            return false;
        }
        Answer::Hired(request, result) => {
            let Page::Making(making) = &mut opened.page else {
                return false;
            };
            cannot_ask =
                opened.there.is_none() && matches!(result, Err(agent_details::Failure::CannotAsk));
            if !making.finish(&request, result) {
                return false;
            }
            if let Some(dispatch) = &mut opened.dispatch {
                dispatch.ready = None;
                dispatch.retry_note = making.refused_again();
            }
            if let Some(words) = making.refused() {
                // Nothing was made: the form comes back with why, and the
                // next press is a new hire under a new key.
                if let Some(dispatch) = &mut opened.dispatch {
                    dispatch.attempt = None;
                    dispatch.key = (opened.key)();
                }
                if making.refused_folder()
                    && let Some(there) = &mut opened.there
                {
                    there.reads.folders_due = Some(false);
                    opened.form.set_paired_folders(PairedFolderRead::Reading);
                }
                opened.form.persona_refused(making.refusal_code());
                opened
                    .form
                    .refuse_here(words, cannot_ask.then(|| "No Fonso was hired.".into()));
                opened.page = Page::Form;
                if on_top {
                    crate::ui::focus_when_shown(tx, HIRE);
                }
            } else if making.can_retry() {
                if on_top {
                    crate::ui::focus_when_shown(tx, RETRY);
                }
            } else if on_top
                && let Some(agent) = making.started().map(str::to_owned)
                && opened.there.is_none()
                && let Some(first) = opened.steps().map(|flow| flow.from_start)
                && s.windows.id(tx.window_key()) == Some(which)
            {
                // New Alfonso ends on the new Alfonso's page.
                s.close_dialog(which);
                tx.instant();
                crate::source::start::hired(s, &agent);
                if first {
                    crate::panes::start::show_first(s, &agent, tx);
                } else {
                    s.show_alfonso(&agent, tx);
                }
            }
        }
        Answer::Personas(_)
        | Answer::Answered(..)
        | Answer::Outcome(..)
        | Answer::Enumerated(_) => {
            return false;
        }
    }
    if cannot_ask {
        s.data.operator_prompt_after_refusal(true);
        s.wake_for_poll();
    }
    true
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    draw::frame(s, opened)
}

#[cfg(test)]
tests_in! { dialogs: mod paired_form_tests; }
