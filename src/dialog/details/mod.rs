//! The Alfonso details dialog, together with the reads its visible pages need.

use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::computer::At;
use alfonso_core::panes::details_dialog::elsewhere::Change;
use alfonso_core::panes::details_dialog::remote_actions::Action::{AddFolder, Remove, RetireHold};
use alfonso_core::panes::details_dialog::remote_actions::Review;
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::panes::details_dialog::{self as rules, Page, Reading};
use alfonso_core::panes::private_personas::Versions;
use alfonso_core::wire::agent_details::{self as wire, Apply, Failure, Persona};
use alfonso_core::wire::{outbox, projects};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

use super::{Dialog, Drawing};
use crate::source::agent_dialogs::details::{self as source, Answer, Call, Reply};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::Waiting;

pub(crate) mod archive;
mod avatar;
mod browse;
mod computer;
mod draw;
mod elsewhere;
mod folders;
pub(crate) mod harness;
mod hold;
pub(in crate::dialog) mod own_bot;
mod pending_persona;
mod place;
pub(crate) mod questions;
pub(crate) mod remote;
mod retire;
pub(crate) mod scenes;
#[cfg(test)]
pub(in crate::dialog) mod tests;
pub(in crate::dialog) mod window;
pub(super) use window::mail_help;
pub(crate) use window::permissions::{
    Pressed as PermissionsPress, held as permission_held, in_sight as permissions_in_sight,
    machine as permissions_machine, open_review as open_permission_review,
    return_from_review as return_from_permission_review, review as permission_review,
    review_mut as permission_review_mut,
};
pub(crate) use window::scenes::{
    PERMISSION_SAMPLE_NOW, permission_sample as linked_permissions_sample,
};
pub(crate) use window::{mail_list_shown, mail_prepared, mail_result_agent, poll_mail};

pub(crate) const RENAME: &str = "details-rename";
pub(crate) const NAME: &str = "details-name";
pub(crate) const SAVE: &str = "details-save-name";
pub(crate) const PERSONA: &str = "details-persona";
pub(crate) const SEARCH: &str = "details-persona-search";
pub(crate) const RETIRE: &str = "details-retire";
pub(crate) const PURPOSE_CHANGE: &str = "details-purpose";
pub(crate) const PURPOSE_FIELD: &str = "details-purpose-field";
pub(crate) const PURPOSE_SAVE: &str = "details-save-purpose";
pub(crate) const REPORTS_OPEN: &str = "details-reports-open";
#[cfg(test)]
pub(crate) use browse::{
    key_for_test as picker_key, open_for_test as open_picker, opener_ready, picker_in, press_add,
    replace_registry, row_key_for_test as picker_row,
};
#[cfg(test)]
pub(crate) use folders::{pick_in, press_remove, resolve_request};
pub(crate) use hold::{HOLD, send_retire};
#[cfg(test)]
pub(crate) use retire::protection_failed;

pub struct Opened {
    opening: String,
    // Entering a page starts its reads again. Replies for an earlier visit
    // can't stand in for the answer to the new read.
    phase: usize,
    original: Agent,
    page: Page,
    about_feedback: Waiting,
    about_face: Option<AboutFace>,
    edit: TextEdit,
    pack: Reading<projects::PackRead>,
    folders: rules::folders::Folders,
    folder_feedback: folders::Feedback,
    browse_feedback: browse::Feedback,
    persona_choices: rules::ChoiceRead,
    /// The persona change on its way, and the page visit it was sent from,
    /// which its answer comes back with: an answer to an earlier change is
    /// never taken for this one.
    persona_write: Option<(Persona, usize)>,
    pending_persona: pending_persona::State,
    /// Where the Alfonso was shown from when its purpose or persona editor
    /// last opened. The edit, and a persona change it sent, belong to that
    /// computer and binding alone: once the details show the Alfonso from
    /// anywhere else, the editor goes back to the rows unsent and the
    /// change's answer lands nowhere.
    edit_for: Option<ShownSource>,
    assistive_ready: bool,
    avatar: avatar::State,
    archive: Option<archive::Form>,
    destinations: rules::harness::DestinationLists,
    /// Prefrontal's list of where a move to another harness may go, read as
    /// the dialog opens and on Read again.
    targets: rules::harness::TargetsRead,
    /// The harness a start from the choice is on its way to.
    starting: Option<String>,
    /// The harness a press here moved the Alfonso to, until the move's own
    /// record arrives.
    started: Option<String>,
    /// What the last press on a move's Stop or Try again left.
    presses: rules::harness::Presses,
    /// A stop came too late, so the move is read once more.
    status_due: bool,
    /// The change of whom it reports to that Place's Change… sent, and how
    /// the last one ended.
    supervisor: alfonso_core::panes::heads::SupervisorChange,
    /// The move to another computer this opening follows, and the presses
    /// on its controls.
    computer: rules::computer::Follow,
    /// Only the move whose Details the person opened may show its message.
    disclosed_move: Option<String>,
    /// The binding the Alfonso was read through when this opening's reads
    /// were last made. When it changes, the reads still on their way, whose
    /// answers never land, are made again through the new one.
    binding: Option<u64>,
    /// How many times the opening was moved to another connection. A paired
    /// action reviewed before a move no longer holds after it: its choices
    /// not yet confirmed, its reads and its holds are dropped.
    epoch: u64,
    /// A read of the move to another harness is on its way.
    status_reading: bool,
    /// A hold on Retire for an Alfonso a paired computer holds: what it was
    /// started on, which its finish must still find.
    retire_hold: Option<crate::source::agent_dialogs::details::change::Pressed>,
    /// What the first assistive activation on Retire was made on, for an
    /// Alfonso a paired computer holds: the second one counts only while
    /// the dialog still shows it.
    assistive_review:
        Option<alfonso_core::panes::details_dialog::remote_actions::Review<crate::state::WindowId>>,
    /// The paired computer's catalog when the folder picker opened. It
    /// records if folder sharing stopped, even briefly behind another
    /// dialog. Restoring access must not revive the old picker.
    browse_catalog: Option<alfonso_core::wire::conn::DetailsCatalog>,
    /// The picker closed while the folders were loading. Return focus to
    /// Add folder… when ready, unless the person has moved focus elsewhere.
    refocus_add: bool,
    /// The Questions row, and its editor while open.
    questions: questions::Questions,
    /// The list of pages with the one shown and what it holds.
    window: window::Window,
}

enum AboutFace {
    Identity(avatar::EditNotes),
    Purpose {
        label: &'static str,
        note: Option<(&'static str, bool)>,
    },
    Persona {
        pressed: &'static str,
        labels: [&'static str; 2],
        notes: [Option<String>; 2],
        saved: Option<(Apply, rules::SavedPersona)>,
    },
}

impl Opened {
    /// The person answered a request to let this computer's routing see
    /// withheld keys. The harnesses' lists that are empty because it couldn't
    /// see them are read again. The lists of a Fonso on a paired computer come
    /// from that computer's routing, for which nothing changed.
    pub(crate) fn keys_answered(&mut self, data: &crate::source::Data, now: std::time::Instant) {
        if !data.elsewhere(self.agent()) {
            self.destinations.reread_withheld(now);
        }
    }

    /// Whether the details offer a private persona of this computer, or name
    /// the one their Fonso runs here, so this computer's list of them has to
    /// be read. A paired computer's isn't.
    pub(crate) fn offers_private_here(&self, s: &App) -> bool {
        matches!(s.data.shown_source(self.agent()), ShownSource::Local)
            && (self.persona_choices.has_private()
                || s.data
                    .details
                    .by_agent
                    .get(self.agent())
                    .and_then(|details| details.persona.as_ref())
                    .is_some_and(Persona::is_private))
    }

    fn new(s: &App, agent: &Agent) -> Self {
        Self {
            opening: outbox::new_id(),
            phase: 0,
            original: agent.clone(),
            page: Page::Rows,
            about_feedback: Waiting::Ready,
            about_face: None,
            edit: TextEdit::new(""),
            pack: Reading::Queued,
            folders: rules::folders::Folders::default(),
            folder_feedback: folders::Feedback::default(),
            browse_feedback: browse::Feedback::default(),
            persona_choices: rules::ChoiceRead::default(),
            persona_write: None,
            pending_persona: Default::default(),
            edit_for: None,
            assistive_ready: false,
            avatar: avatar::State::default(),
            archive: None,
            destinations: rules::harness::DestinationLists::default(),
            targets: rules::harness::TargetsRead::default(),
            starting: None,
            started: None,
            presses: rules::harness::Presses::default(),
            status_due: false,
            supervisor: Default::default(),
            computer: Default::default(),
            disclosed_move: None,
            binding: None,
            epoch: 0,
            status_reading: false,
            retire_hold: None,
            assistive_review: None,
            browse_catalog: None,
            refocus_add: false,
            questions: Default::default(),
            window: window::Window::new(s, &agent.id),
        }
    }

    fn agent(&self) -> &str {
        &self.original.id
    }

    /// How history shows these details again: by their Alfonso alone, since
    /// everything they show is read again when they reopen.
    pub(super) fn reading(&self) -> alfonso_core::history::Shown {
        alfonso_core::history::Shown::Details {
            agent: self.original.id.clone(),
        }
    }

    /// Whether one of the dialog's own forms is open: a page other than the
    /// rows (Rename, the avatar picker, the personas, the harness to move
    /// to, the purpose's change, Retire), the archive form, a folder
    /// picked and waiting to be added, the Questions row's editor, or a
    /// change of what it is made of that isn't saved.
    pub(super) fn form_open(&self) -> bool {
        self.questions.editing() || self.form_stays()
    }

    /// [`Self::form_open`] without a change that lasts only as long as a
    /// pointer holds the Questions row's knob.
    pub(super) fn form_stays(&self) -> bool {
        !matches!(self.page, Page::Rows)
            || self.pending_persona.question.is_some()
            || self.archive.is_some()
            || self.folders.picked().is_some()
            || self.questions.changed()
            || self.own_bot().is_some()
            || window::permissions::has_review(self)
            || self.made_of().holds_draft()
    }

    fn retirement_sent(&self) -> bool {
        matches!(&self.page, Page::Retire(retire) if retire.sent())
    }

    pub(super) fn left(&self, s: &App) -> bool {
        !self.retirement_sent()
            && !archive::keeps_open(s, self)
            && !computer::keeps_open(self)
            && !can_open(s, self.agent())
    }

    fn change_page(&mut self, page: Page) {
        window::permissions::leave_review(self);
        if matches!(self.page, Page::Identity(_)) {
            self.avatar.close_picker();
        }
        self.phase += 1;
        self.belongs(&page);
        self.page = page;
        self.about_feedback = Waiting::Ready;
        self.about_face = None;
        self.assistive_ready = false;
        self.assistive_review = None;
        self.archive = None;
        self.pending_persona.question = None;
        self.retire_hold = None;
        self.refocus_add = false;
        self.browse_catalog = None;
    }

    /// Requeue cancelled reads. The poll starts only those the new computer
    /// offers. A move started here still belongs to this computer. `paired`
    /// says whether a paired computer holds the Alfonso now.
    fn rebound(&mut self, paired: bool) {
        self.epoch += 1;
        // An activation armed for an Alfonso held on a paired computer
        // doesn't carry over to another connection: two new ones are needed.
        if self.assistive_review.take().is_some() {
            self.assistive_ready = false;
        }
        harness::rebound(self);
        self.computer.rebound();
        // A choice of computer was made for the holder the Alfonso was read
        // through; it closes rather than carry over to another.
        if matches!(&self.page, Page::Computer(picker) if !picker.sending()) {
            self.change_page(Page::Rows);
        }
        self.folders.forget_there();
        self.folders.listing.requeue();
        // The personas read through the old binding were that computer's
        // list; the next one is read through the new binding.
        self.persona_choices = rules::ChoiceRead::default();
        if let Page::Persona(browser) = &mut self.page {
            browser.read_saved(Err(Failure::Unanswered));
        }
        if let Some(form) = &mut self.archive {
            form.requeue();
        }
        if let Page::Retire(retire) = &mut self.page {
            // What a paired holder said, or what this computer said about
            // an Alfonso a paired computer now holds, is read again there.
            if paired || retire.there() {
                retire.reread();
            }
            retire.requeue();
        }
    }

    /// Whether an edit is open for where the Alfonso was shown from before.
    fn edit_leaves(&self, now: &ShownSource) -> bool {
        self.edit_for.as_ref().is_some_and(|was| was != now)
    }

    /// The purpose or persona edit was opened for another computer or
    /// binding than the one the Alfonso is shown from now: its editor goes
    /// back to the rows unsent, and a persona change already sent lands
    /// nowhere. Opening the editor again reads where the Alfonso is shown
    /// from now. Returns whether anything changed.
    fn settle_edit(&mut self, now: &ShownSource) -> bool {
        if !self.edit_leaves(now) {
            return false;
        }
        if matches!(self.page, Page::Purpose(_) | Page::Persona(_)) {
            self.change_page(Page::Rows);
        }
        self.persona_write = None;
        self.edit_for = None;
        true
    }
}

/// The Alfonso whose details are open in the window `which`, whose move
/// the window follows.
pub(crate) fn shown_agent(s: &App, which: impl Which) -> Option<&str> {
    opened(s, which).map(Opened::agent)
}

/// The Alfonsos whose details the window `which` holds open, shown or kept
/// under another dialog. The poll reads each one's own chat's context too,
/// for the Memory row: Magic Context's meta row for that chat says which
/// memory pack it applies when the project records none.
pub(crate) fn held_agents(s: &App, which: impl Which) -> Vec<&str> {
    let window = s.windows.get(which);
    window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::Details(opened) => Some(opened.agent()),
            _ => None,
        })
        .collect()
}

/// The computers the operations followed in the window `which` started
/// on, when those are paired computers, shown or covered: a move, and the
/// computer an Alfonso was retired from, whose cleanup is read there.
pub(crate) fn followed_origins(
    s: &App,
    which: impl Which,
) -> Vec<alfonso_core::panes::details_dialog::shown_source::ComputerLink> {
    let window = s.windows.get(which);
    window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .flat_map(|dialog| match dialog {
            Dialog::Details(opened) => {
                let retired = match &opened.page {
                    Page::Retire(retire) => retire.origin(),
                    _ => None,
                };
                opened
                    .computer
                    .origin()
                    .into_iter()
                    .chain(retired)
                    .map(|origin| origin.link.clone())
                    .collect()
            }
            _ => Vec::new(),
        })
        .collect()
}

/// Whether the details of `id` can open: an Alfonso the app holds, on this
/// computer or on another one it is paired with, or one whose archive is
/// under way.
pub(crate) fn can_open(s: &App, id: &str) -> bool {
    archive::can_resume(s, id) || s.agent(id).is_some()
}

/// A local read binding can stand in for a missing paired link. It does
/// not mean the Fonso named by `id` or its project folders are here.
fn local_agent(s: &App, id: &str) -> bool {
    s.agent(id).is_some() && matches!(s.data.shown_source(id), ShownSource::Local)
}

/// Opens the details of `id` at About.
pub(crate) fn open(s: &mut App, id: &str, tx: &mut Tx) {
    open_at(s, id, Part::About, tx);
}

/// Opens the details of `id` at `part`, or at About when it has no such page.
pub(crate) fn open_at(s: &mut App, id: &str, part: Part, tx: &mut Tx) {
    // Opening those of the same Fonso again reads everything afresh, unless
    // changes would be lost with it: then the window shows them.
    let drafts = opened(s, tx.window_key()).is_some_and(|opened| opened.made_of().holds_draft());
    if drafts && shown_agent(s, tx.window_key()) == Some(id) {
        window::show(s, part, tx);
        return;
    }
    if !can_open(s, id) {
        return;
    }
    let id = id.to_owned();
    window::leave(s, tx, move |s, tx| {
        put_in_place(s, &id, tx);
        if part != Part::About && shown_agent(s, tx.window_key()) == Some(id.as_str()) {
            window::show(s, part, tx);
        }
    });
}

/// Puts the details of `id` in the place of whatever dialog is open.
fn put_in_place(s: &mut App, id: &str, tx: &mut Tx) {
    // Keep an open result stable, including while another window is saving a copy.
    if archive::done(s, id) && s.window_holding_dialog(|dialog| {
        matches!(dialog, Dialog::Details(view) if view.agent() == id && view.archive.is_some())
    }).is_none() {
        crate::source::archive::forget_receipt_if_back(s, id);
    }
    if let Some(agent) = s
        .agent(id)
        .or_else(|| s.data.archives.get(id).map(|entry| &entry.agent))
        .filter(|_| can_open(s, id))
    {
        let mut opened = Opened::new(s, agent);
        if archive::can_resume(s, id) {
            opened.archive = Some(archive::Form::default());
        }
        s.open_dialog(tx.window_key(), Dialog::Details(Box::new(opened)));
        crate::source::own_bot::opened(s, id, s.windows.id_of(tx.window_key()));
        read_afresh(s, id);
        if archive::can_resume(s, id) {
            crate::source::archive::retry_file(s, id);
        }
        tx.instant();
    }
}

/// The window shows what the Alfonso is made of, which an opening reads
/// again.
fn read_afresh(s: &mut App, id: &str) {
    if s.agent(id).is_some() {
        crate::dialog::persona_config::read_afresh(s, id);
    }
}

/// Where the keyboard waits once a page closed by itself: on the page's place
/// in the list.
fn rest_focus(opened: &Opened, tx: &mut Tx) {
    crate::ui::focus_when_shown(tx, window::list_focus(opened));
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    let Dialog::Details(opened) = s.windows.get(which).dialog.as_ref()? else {
        return None;
    };
    Some(opened)
}

/// A retirement review needs the Fonso’s automation list before any press.
pub(crate) fn retirement_preview(s: &App, which: impl Which) -> Option<&str> {
    let opened = opened(s, which)?;
    (matches!(opened.page, Page::Retire(_)) && !opened.retirement_sent()).then(|| opened.agent())
}

/// Opens the details of `id` again as going back or forward reaches them,
/// which read everything they show again. Returns whether they opened: an
/// Alfonso no longer held here has none.
pub(crate) fn reopen(s: &mut App, id: &str, tx: &mut Tx) -> bool {
    open(s, id, tx);
    shown_agent(s, tx.window_key()) == Some(id)
}

/// Whether a window shows, in a Fonso's details, whether another computer is
/// connected, as where it may move to and while it moves.
pub(crate) fn wants_connections(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| opened(s, window).is_some_and(computer::wants_connections))
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    opened(s, which)?;
    let Some(Dialog::Details(opened)) = s.windows.get_mut(which).dialog.as_mut() else {
        unreachable!()
    };
    Some(opened)
}

/// The details for bookkeeping that nothing draws. What it changes in sight
/// is marked with a write of its own.
fn opened_quiet(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match crate::shown::Shown::quiet(&mut s.windows.get_mut(which).dialog).as_mut()? {
        Dialog::Details(opened) => Some(opened),
        _ => None,
    }
}

/// Shows the page `part` of the open details, as a press in their list does,
/// for a test.
#[cfg(test)]
pub(crate) fn show_page(s: &mut App, part: Part, tx: &mut Tx) {
    window::show(s, part, tx);
}

/// Puts `text` in the field of the editor open in the window `which`, as
/// typing it would, for a test.
#[cfg(test)]
pub(crate) fn type_for_test(s: &mut App, which: impl Which, text: &str) {
    if let Some(opened) = opened_mut(s, which) {
        opened.edit = TextEdit::new(text);
    }
}

fn open_name(s: &mut App, tx: &mut Tx) {
    avatar::open(s, tx);
}

/// What a purpose or persona control was drawn for: the dialog as the
/// person saw it, and the words or the persona's id a press on it would
/// send. For an Alfonso a paired computer holds, a press goes ahead only
/// while both are still what the dialog shows.
#[derive(Clone)]
pub(super) struct Drawn {
    review: Review<WindowId>,
    choice: String,
}

/// The dialog in `which` as drawn now, with the `choice` its control shows.
pub(super) fn drawn(s: &App, which: WindowId, choice: &str) -> Option<Drawn> {
    remote::review(s, which).map(|review| Drawn {
        review,
        choice: choice.to_owned(),
    })
}

/// Whether a press on the Purpose or Persona row's Change…, drawn as
/// `drawn`, may open its editor: always for an Alfonso this computer holds,
/// as before; for one a paired computer holds, only while the dialog, its
/// holder and its binding are what was drawn; never while the computer
/// that holds it can't be named.
fn opens_as_drawn(s: &App, opened: &Opened, drawn: Option<&Drawn>) -> bool {
    match s.data.shown_source(opened.agent()) {
        ShownSource::Local => true,
        ShownSource::Paired(_) => {
            let which = drawn.map(|drawn| drawn.review.window);
            let lapse = drawn.map(|drawn| {
                drawn
                    .review
                    .lapse(which.and_then(|which| remote::review(s, which)).as_ref())
            });
            match lapse {
                Some(None) => true,
                lapse => {
                    alfonso_core::log_line!("details: the editor didn't open: {lapse:?}");
                    false
                }
            }
        }
        ShownSource::Unavailable(_) => false,
    }
}

/// Whether the press `tx` is handling on `control` (the purpose editor's
/// Save, or a persona change) may send `operation`, made from `choice`, the
/// words or the persona's id the editor shows now. The editor must have
/// been opened for where the Alfonso is shown from now. For an Alfonso this
/// computer holds, the input gate then decides, as it always has. For one a
/// paired computer holds, the press must still find the dialog, its holder,
/// that holder's link and offers, and `choice` as drawn, and the gate then
/// spends it on `operation` named for that computer, as Reports to's change
/// is. While the computer that holds it can't be named, nothing is sent.
#[allow(clippy::too_many_arguments)]
fn edit_allowed(
    s: &mut App,
    which: WindowId,
    control: &'static str,
    drawn: Option<&Drawn>,
    change: Change,
    choice: &str,
    operation: alfonso_core::gate::Operation,
    tx: &mut Tx,
) -> bool {
    let Some(opened) = opened(s, which) else {
        return false;
    };
    let source = s.data.shown_source(opened.agent());
    if opened.edit_for.as_ref() != Some(&source) {
        alfonso_core::log_line!("details: the press on {control} did nothing: opened elsewhere");
        return false;
    }
    match source {
        ShownSource::Local => s.allows(control, &operation, tx),
        ShownSource::Paired(_) => {
            let Some(drawn) = drawn.filter(|drawn| drawn.choice == choice) else {
                alfonso_core::log_line!(
                    "details: the press on {control} did nothing: drawn for another choice"
                );
                return false;
            };
            let Some(action) = elsewhere::edit_action(change) else {
                return false;
            };
            let press = s.press_kind(control, tx);
            remote::press(
                s,
                which,
                control,
                &drawn.review,
                action,
                None,
                move |s, opened| Some(elsewhere::control(s, opened, change)),
                operation,
                press,
            )
            .is_some()
        }
        ShownSource::Unavailable(_) => false,
    }
}

fn open_persona(s: &mut App, drawn: Option<&Drawn>, tx: &mut Tx) {
    open_persona_into(s, drawn, None, tx);
}

/// A saved persona can be proposed to a Fonso here; the ordinary change
/// buttons still ask how and when to apply it.
pub(in crate::dialog) fn open_for_saved(
    s: &mut App,
    id: &str,
    slot: &alfonso_core::wire::persona_authoring::SlotReference,
    title: &str,
    tx: &mut Tx,
) {
    if s.windows.get(tx.window_key()).dialog.is_some()
        || !can_open(s, id)
        || s.data.shown_source(id) != ShownSource::Local
    {
        return;
    }
    put_in_place(s, id, tx);
    open_persona_into(s, None, Some((slot, title)), tx);
}

fn open_persona_into(
    s: &mut App,
    drawn: Option<&Drawn>,
    saved: Option<(&alfonso_core::wire::persona_authoring::SlotReference, &str)>,
    tx: &mut Tx,
) {
    let Some(opened) = opened(s, tx.window_key()).filter(|opened| {
        opened.persona_write.is_none()
            && !opened.pending_persona.writing()
            && elsewhere::can_press(s, opened, Change::Persona)
            && opens_as_drawn(s, opened, drawn)
    }) else {
        return;
    };
    let source = s.data.shown_source(opened.agent());
    let opened = opened_mut(s, tx.window_key()).expect("the persona row is open");
    opened.edit = TextEdit::new("");
    let mut browser = opened.persona_choices.enter();
    if let Some((slot, title)) = saved {
        browser.select_saved(slot, title);
    }
    opened.change_page(Page::Persona(browser));
    opened.edit_for = Some(source);
    crate::ui::focus_when_shown(tx, SEARCH);
    tx.instant();
}

fn open_retire(s: &mut App, tx: &mut Tx) {
    if !opened(s, tx.window_key())
        .is_some_and(|opened| retire::row_control(s, opened.agent()).button() == Some(true))
    {
        return;
    }
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.change_page(Page::Retire(rules::Retirement::default()));
        crate::ui::focus_when_shown(tx, super::SURFACE);
        tx.instant();
    }
}

/// Whether the details would offer its Retire button for this Fonso now.
pub(crate) fn offers_retirement(s: &App, agent: &str) -> bool {
    s.agent(agent).is_some() && retire::row_control(s, agent).button() == Some(true)
}

/// Once an archive is on its way, the details offer to follow it instead.
pub(crate) fn offers_archive(s: &App, agent: &str) -> bool {
    s.agent(agent).is_some() && !archive::can_resume(s, agent) && archive::can_enter(s, agent)
}

/// Opens the same archive review as the button in the details.
pub(crate) fn open_agent_archive(s: &mut App, id: &str, tx: &mut Tx) {
    let id = id.to_owned();
    window::leave(s, tx, move |s, tx| {
        if offers_archive(s, &id) {
            put_in_place(s, &id, tx);
            if shown_agent(s, tx.window_key()) == Some(id.as_str()) {
                archive::enter(s, tx);
            }
        }
    });
}

/// What the Alfonso is in charge of, as Prefrontal last said.
fn purpose<'a>(s: &'a App, agent: &str) -> Option<&'a str> {
    s.data.details.by_agent.get(agent)?.purpose.as_deref()
}

/// The Alfonso it reports to, when it was hired under one.
fn supervisor<'a>(s: &'a App, agent: &str) -> Option<&'a str> {
    s.data.details.by_agent.get(agent)?.supervisor.as_deref()
}

/// Whether it heads its workspace, by Prefrontal's fleet row.
fn workspace_head(s: &App, agent: &str) -> bool {
    s.data
        .residences
        .rows
        .get(agent)
        .and_then(|row| row.seat.as_deref())
        == Some("workspace_head")
}

fn open_purpose(s: &mut App, drawn: Option<&Drawn>, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    if !elsewhere::can_press(s, opened, Change::Purpose) || !opens_as_drawn(s, opened, drawn) {
        return;
    }
    let source = s.data.shown_source(opened.agent());
    let words = purpose(s, opened.agent()).unwrap_or_default().to_owned();
    let opened = opened_mut(s, tx.window_key()).expect("the purpose row is open");
    opened.edit = TextEdit::new(words);
    opened.edit.anchor = opened.edit.text.len();
    opened.edit.focus = opened.edit.text.len();
    opened.change_page(Page::Purpose(rules::Purpose::default()));
    opened.edit_for = Some(source);
    crate::ui::focus_when_shown(tx, PURPOSE_FIELD);
    tx.instant();
}

/// One press on Save, drawn as `drawn`, sends the purpose change, once, to
/// where the Alfonso is shown from.
fn save_purpose(s: &mut App, drawn: Option<&Drawn>, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, which) else {
        return;
    };
    let Page::Purpose(change) = &opened.page else {
        return;
    };
    let hire = supervisor(s, opened.agent()).is_some();
    let Ok((operation, request)) = change.request(opened.agent(), &opened.edit.text, hire) else {
        return;
    };
    let text = opened.edit.text.clone();
    let face = AboutFace::Purpose {
        label: change.button(&text),
        note: change.note(opened.agent(), &text, hire),
    };
    if !edit_allowed(
        s,
        which,
        PURPOSE_SAVE,
        drawn,
        Change::Purpose,
        &text,
        operation,
        tx,
    ) {
        return;
    }
    start_about_feedback(s, which, face, tx);
    let opened = opened_mut(s, tx.window_key()).expect("the purpose row is open");
    let Page::Purpose(change) = &mut opened.page else {
        unreachable!()
    };
    change.start(&opened.edit.text, request.clone());
    send(s, Call::Agent(request), tx);
}

/// Open on the Reports to row shows the head's page.
fn open_supervisor(s: &mut App, tx: &mut Tx) {
    let Some(head) = opened(s, tx.window_key())
        .and_then(|opened| supervisor(s, opened.agent()))
        .map(str::to_owned)
    else {
        return;
    };
    if s.agent(&head).is_none() {
        return;
    }
    window::leave(s, tx, move |s, tx| {
        s.close_dialog(tx.window_key());
        s.show_alfonso(&head, tx);
    });
}

pub(crate) fn open_agent_retirement(s: &mut App, id: &str, tx: &mut Tx) {
    let id = id.to_owned();
    window::leave(s, tx, move |s, tx| {
        let Some(agent) = s.agent(&id) else { return };
        let opened = Opened::new(s, agent);
        s.open_dialog(tx.window_key(), Dialog::Details(Box::new(opened)));
        read_afresh(s, &id);
        open_retire(s, tx);
    });
}

pub(super) fn back(s: &mut App, tx: &mut Tx) -> bool {
    if window::back_mail(s, tx) {
        return true;
    }
    if return_from_permission_review(s, tx, false) {
        return true;
    }
    if window::close_bot(s, tx) {
        return true;
    }
    if opened(s, tx.window_key()).is_some_and(|opened| opened.archive.is_some()) {
        return archive::back(s, tx);
    }
    if opened(s, tx.window_key()).is_some_and(|opened| browse::picker(opened).is_some()) {
        return browse::close(s, tx);
    }
    if pending_persona::cancel(s, tx) {
        return true;
    }
    let focus = match opened(s, tx.window_key()).map(|opened| &opened.page) {
        Some(Page::Identity(_)) => RENAME,
        Some(Page::Persona(_)) => PERSONA,
        Some(Page::Harness(_)) => harness::MOVE,
        Some(Page::Computer(_)) => computer::MOVE,
        Some(Page::Purpose(_)) => PURPOSE_CHANGE,
        Some(Page::Retire(retire)) if !retire.sent() => RETIRE,
        _ => return false,
    };
    s.cancel_stop_everything(tx.window_key());
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.change_page(Page::Rows);
    }
    crate::ui::focus_when_shown(tx, focus);
    tx.instant();
    true
}

/// A key nothing in the dialog had a use for.
pub(super) fn after_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    window::after_key(s, ev, tx)
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if window::before_key(s, ev, tx) || super::persona_config::escape(s, ev, tx) {
        return true;
    }
    // The folder picker takes typed letters too, capitals included.
    if opened(s, tx.window_key()).is_some_and(|opened| browse::picker(opened).is_some())
        && ev.key != Key::Escape
    {
        return super::folder_browser::key::<browse::InDetails>(s, ev, tx);
    }
    if ev.mods != Mods::default() {
        return false;
    }
    if ev.key == Key::Escape {
        let window = s.windows.id_of(tx.window_key());
        return folders::cancel(s, tx)
            || back(s, tx)
            || (opened(s, window).is_some_and(Opened::on_about)
                && questions::cancel(s, window, tx));
    }
    if window::permissions::key(s, ev, tx) {
        return true;
    }
    if opened(s, tx.window_key()).is_some_and(|opened| matches!(opened.page, Page::Identity(_))) {
        return avatar::key(s, ev, tx);
    }
    if opened(s, tx.window_key()).is_some_and(|opened| matches!(opened.page, Page::Harness(_))) {
        return harness::key(s, ev, tx);
    }
    if opened(s, tx.window_key()).is_some_and(|opened| matches!(opened.page, Page::Computer(_))) {
        return computer::key(s, ev, tx);
    }
    if !opened(s, tx.window_key())
        .is_some_and(|opened| opened.archive.is_none() && matches!(opened.page, Page::Rows))
    {
        return false;
    }
    // The Questions editor's box and slider keep their own arrow keys.
    if questions::holds_keys(tx.focused()) {
        return false;
    }
    let which = s.windows.id_of(tx.window_key());
    let held = opened(s, which).expect("the details are open");
    let rows = window::keys(s, held, which);
    if rows.is_empty() || held.own_bot().is_some() {
        return false;
    }
    let at = rows
        .iter()
        .position(|key| Some(key.as_str()) == tx.focused());
    let next = match ev.key {
        Key::Up => at.map_or(rows.len() - 1, |at| at.saturating_sub(1)),
        Key::Down => at.map_or(0, |at| (at + 1).min(rows.len() - 1)),
        _ => return false,
    };
    tx.scroll_into_view_in(window::SCROLL, &rows[next]);
    crate::ui::focus_when_shown(tx, &rows[next]);
    true
}

/// One press on a persona change, drawn as `drawn` for the persona `shown`,
/// sends it, once, to where the Alfonso is shown from. A private persona
/// whose newer version took the shown one's place since has not been seen, so
/// a press made for the earlier one sends nothing.
fn change_persona(
    s: &mut App,
    apply: Apply,
    shown: &str,
    drawn: Option<&Drawn>,
    retry: bool,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, which) else {
        return;
    };
    let Page::Persona(browser) = &opened.page else {
        return;
    };
    let picked = draw::picked_id(browser);
    if picked != shown {
        return;
    }
    if retry != (browser.saved() == Some((apply, rules::SavedPersona::Saved))) {
        return;
    }
    let Some((op, req, to)) = browser.request(opened.agent(), apply) else {
        return;
    };
    let control = if retry {
        draw::PERSONA_RETRY
    } else {
        draw::apply_key(apply)
    };
    let face = persona_face(s, opened, browser, control);
    if !edit_allowed(s, which, control, drawn, Change::Persona, &picked, op, tx) {
        return;
    }
    start_about_feedback(s, which, face, tx);
    let opened = opened_mut(s, which).expect("the persona browser is open");
    let Page::Persona(browser) = &mut opened.page else {
        unreachable!()
    };
    browser.start(apply);
    opened.persona_write = Some((to, opened.phase));
    send(s, Call::Agent(req), tx);
}

fn read_saved_persona(s: &mut App, which: WindowId) {
    let Some(opened) = opened(s, which) else {
        return;
    };
    let agent = opened.agent().to_owned();
    if opened.edit_leaves(&s.data.shown_source(&agent)) {
        return;
    }
    let (opening, phase) = (opened.opening.clone(), opened.phase);
    source::send(
        s,
        which,
        &agent,
        Call::CheckPersona(wire::persona_choices(&agent)),
        opening,
        phase,
    );
    if !s.data.agent_dialogs.replies.is_empty() {
        s.wake_for_poll();
    }
}

fn check_saved_persona_again(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let face = opened(s, which).and_then(|held| match &held.page {
        Page::Persona(browser) => Some(persona_face(s, held, browser, draw::PERSONA_CHECK)),
        _ => None,
    });
    if let Some(opened) = opened_mut(s, which)
        && let Page::Persona(browser) = &mut opened.page
        && browser.check_saved_again()
    {
        if let Some(face) = face {
            start_about_feedback(s, which, face, tx);
        }
        read_saved_persona(s, which);
        tx.instant();
    }
}

fn persona_face(
    s: &App,
    held: &Opened,
    browser: &rules::Browser,
    pressed: &'static str,
) -> AboutFace {
    let source = s.data.shown_source(held.agent());
    let computer = rules::persona_computer(held.edit_for.as_ref().unwrap_or(&source));
    let actions = [Apply::NextRefresh, Apply::Now];
    AboutFace::Persona {
        pressed,
        labels: actions.map(|apply| browser.button(apply)),
        notes: actions.map(|apply| browser.note(apply, computer)),
        saved: browser.saved(),
    }
}

const ABOUT_WAKE: rune::WakeKey = rune::WakeKey::new(0x4445_5441_424f_5554);

fn start_about_feedback(s: &mut App, which: WindowId, face: AboutFace, tx: &mut Tx) {
    let now = crate::gate::now(s);
    let held = opened_mut(s, which).expect("About is editing");
    held.about_face = Some(face);
    held.about_feedback = Waiting::start(now);
    held.about_feedback.wake(now, ABOUT_WAKE, tx);
}

fn poll_about_feedback(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let Some(held) = opened(s, which) else {
        tx.cancel_wake(ABOUT_WAKE);
        return false;
    };
    let feedback = held.about_feedback;
    let pending = match (&held.about_face, &held.page) {
        (Some(AboutFace::Identity(_)), Page::Identity(change)) => {
            held.shows_about_rows() && change.sending()
        }
        (Some(AboutFace::Purpose { .. }), Page::Purpose(change)) => change.sending(),
        (Some(AboutFace::Persona { pressed, .. }), Page::Persona(browser)) => {
            if *pressed == draw::PERSONA_CHECK {
                matches!(browser.saved(), Some((_, rules::SavedPersona::Checking)))
            } else {
                browser.sending()
            }
        }
        _ => false,
    };
    let next = if pending {
        feedback.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, ABOUT_WAKE, tx);
    if next == feedback {
        return false;
    }
    let held = opened_mut(s, which).expect("About is editing");
    held.about_feedback = next;
    if !next.busy() {
        held.about_face = None;
    }
    true
}

fn send(s: &mut App, call: Call, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let (agent, opening, phase) = (
        opened.agent().to_owned(),
        opened.opening.clone(),
        opened.phase,
    );
    source::send(s, tx.window_key(), &agent, call, opening, phase);
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
}

/// The operation a press authorises, naming the computer the change goes to
/// when the Alfonso lives on another one, as every change sent over the
/// pairing names it; unchanged for an Alfonso on this computer.
fn bound(
    s: &App,
    agent: &str,
    operation: alfonso_core::gate::Operation,
) -> alfonso_core::gate::Operation {
    s.data.write_place(agent).operation(None, operation)
}

/// Takes what the app knows of the private personas' versions into the open
/// details of the window `which` and their picker, written only when it is
/// something new. True when they changed.
fn follow_versions(s: &mut App, which: WindowId) -> bool {
    let Some(held) = opened(s, which).filter(|held| held.persona_choices.has_private()) else {
        return false;
    };
    let versions = match s.data.shown_source(held.agent()) {
        ShownSource::Local => {
            crate::source::persona_list::versions(crate::shown::Shown::peek(&s.data.persona_list))
        }
        ShownSource::Paired(holder) => Versions::There(holder.name.clone()),
        ShownSource::Unavailable(_) => Versions::There(None),
    };
    let trails = |held: &Opened| match &held.page {
        Page::Persona(browser) => browser.trails(&held.persona_choices),
        _ => false,
    };
    if !held.persona_choices.learns(&versions) && !trails(held) {
        return false;
    }
    let picked = |held: &Opened| match &held.page {
        Page::Persona(browser) => Some(draw::picked_id(browser)),
        _ => None,
    };
    let was = picked(held);
    let held = opened_mut(s, which).expect("the details learning their personas' versions");
    held.persona_choices.set_versions(versions);
    if let Page::Persona(browser) = &mut held.page {
        browser.follow(&held.persona_choices, &held.edit.text);
    }
    if was != picked(held) {
        // The buttons change to another persona, or another version of it,
        // than a press on its way was made for.
        crate::gate::rest_again(s, which);
    }
    true
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let typed = questions::settle_typing(s, window) | questions::settle_idle(s, window);
    let pending_changed = pending_persona::settle(s, tx);
    let questions_changed = questions::poll_feedback(s, window, tx);
    let about_changed = poll_about_feedback(s, window, tx);
    let pictures_changed = avatar::poll(s, tx.window_key())
        || typed
        || pending_changed
        || questions_changed
        || about_changed;
    let archive_changed = archive::poll(s, tx.window_key());
    // A scene has no link and holds the state it was given; see
    // `source::send` for what a look-only window with a link may do.
    if s.windows.get(tx.window_key()).gate.looks_only() && !source::connected(s) {
        return pictures_changed || archive_changed;
    }
    let moves_changed = crate::source::agent_dialogs::switch::poll(s);
    let archive_changed = archive_changed || moves_changed;
    let now = crate::gate::now(s);
    let observed = computer::observe(s, tx, now);
    // A folder picker whose holder, link, binding or permission no longer
    // holds ends here, shown or covered by another dialog, before anything
    // below could read for it.
    let settled = browse::settle(s, window)
        | browse::poll_feedback(s, window, tx)
        | folders::poll_feedback(s, window, tx);
    let Some(held) = opened(s, tx.window_key()) else {
        return archive_changed || observed || settled;
    };
    let binding = s.data.binding_number(held.agent());
    let rebound = held.binding != binding;
    if rebound {
        let paired = retire::paired(s, held);
        let opened = opened_mut(s, tx.window_key()).expect("the dialog being polled");
        if opened.binding.is_some() {
            opened.rebound(paired);
        }
        opened.binding = binding;
    }
    // An edit opened for where the Alfonso was shown from before goes back
    // to the rows once it is shown from anywhere else.
    let held = opened(s, tx.window_key()).expect("the dialog being polled");
    let source = s.data.shown_source(held.agent());
    // Whether an edit has to go is checked first: a write marks everything that shows the dialog to be
    // drawn again, and a press on Save only counts for what was drawn.
    let edit_left = held.edit_leaves(&source)
        && opened_mut(s, tx.window_key())
            .expect("the dialog being polled")
            .settle_edit(&source);
    let rebound = rebound || settled || edit_left;
    let held = opened(s, tx.window_key()).expect("the dialog being polled");
    // For an Alfonso on another computer, this computer's folders would be
    // its own, not the Alfonso's: they aren't read. A move's reads go where
    // each read's purpose says, and what its computer answers waits for
    // that computer's link.
    let waiting = s.data.waiting_to_write(held.agent());
    let holder_paired = matches!(source, ShownSource::Paired(_));
    // The personas an Alfonso may take are read where the details show it
    // from: this computer for one it holds, its paired holder while that
    // computer offers them and their change, and nowhere while the computer
    // that holds it can't be named, so this computer's list never stands in.
    let choices_readable = match &source {
        ShownSource::Local => true,
        ShownSource::Paired(_) => elsewhere::can_press(s, held, Change::Persona),
        ShownSource::Unavailable(_) => false,
    };
    let versions_changed = follow_versions(s, window);
    let held = opened(s, tx.window_key()).expect("the dialog being polled");
    let pack_due = held.original.project_id.is_some() && held.pack == Reading::Queued;
    let folders_due = matches!(source, ShownSource::Local)
        && held.original.project_id.is_some()
        && held.folders.listing == Reading::Queued;
    // An Alfonso a paired computer holds has its folders read from there.
    let folders_there = folders::reads_due_there(s, held);
    let choices_due = choices_readable && held.persona_choices.due();
    let archive_due = archive::reads_due(s, held);
    let model_retry = (!waiting)
        .then(|| harness::pending_retry(held, now))
        .flatten();
    let harness_due = !waiting && (model_retry.is_some() || harness::reads_due(held));
    let computer_due = computer::reads_due(held);
    // What a move read must show to settle a start, stop or try whose
    // answer was lost, asked now that the attempt has ended.
    let proofs = computer::proofs(s, held);
    // The Retire page reads this computer for an Alfonso here, and for one
    // a paired computer holds, that computer before the retirement and the
    // computer it was retired from after.
    let retire_plan = retire::plan(s, held);
    let browse_due = browse::reads_due(s, held);
    let page_due = archive_due
        || harness_due
        || computer_due
        || browse_due
        || match (&held.page, &retire_plan) {
            (Page::Retire(retiring), Some(plan)) => retire::due(plan, retiring, now),
            _ => false,
        };
    if !(pack_due || folders_due || folders_there.any() || choices_due || page_due) {
        return pictures_changed || archive_changed || rebound || observed || versions_changed;
    }
    let opened = opened_mut(s, tx.window_key()).expect("the dialog requesting a read");
    let mut calls = Vec::new();
    let phase = opened.phase;
    if let Some(project) = &opened.original.project_id
        && opened.pack.start()
    {
        calls.push((Call::Pack(projects::get_pack(project)), phase));
    }
    if folders_due && opened.folders.listing.start() {
        calls.push((Call::Folders(projects::enumerate()), phase));
    }
    folders::begin_reads_there(opened, folders_there, &mut calls, phase);
    if browse_due {
        browse::begin_reads(opened, &mut calls, phase);
    }
    if !waiting {
        if let Some(harness) = model_retry {
            opened.destinations.retry_pending(&harness, None);
        }
        harness::begin_reads(opened, &mut calls);
    }
    computer::begin_reads(opened, holder_paired, proofs, &mut calls, now);
    let id = opened.original.id.as_str();
    if choices_readable
        && opened
            .persona_choices
            .start(matches!(opened.page, Page::Persona(_)))
    {
        calls.push((Call::Refresh(wire::persona_choices(id)), phase));
    }
    if archive_due && let Some(form) = &mut opened.archive {
        form.begin_reads(&mut calls, id, holder_paired, phase);
    }
    if let Some(plan) = &retire_plan {
        retire::begin_reads(opened, plan, &mut calls, now);
    }
    let (agent, opening) = (opened.original.id.clone(), opened.opening.clone());
    for (call, phase) in calls {
        source::send(s, tx.window_key(), &agent, call, opening.clone(), phase);
    }
    // Sending a read can establish a binding that was undecided above.
    let binding = s.data.binding_number(&agent);
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.binding = binding;
    }
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    true
}

/// Whether `dialog` is the details dialog that opened as `opening`, which
/// its replies go back to.
pub(super) fn sent(dialog: &Dialog, opening: &str) -> bool {
    matches!(dialog, Dialog::Details(opened) if opened.opening == opening)
}

/// A reply to what the dialog in the window `which` read or sent.
pub(super) fn answered(s: &mut App, which: WindowId, reply: Reply, tx: &mut Tx) -> bool {
    if matches!(&reply.answer, Answer::FolderWritten(Ok(_))) {
        // The Projects place may still hold the list from before the change.
        crate::shown::Shown::quiet(&mut s.data.projects).refresh_due = true;
    }
    if !opened(s, which).is_some_and(|opened| opened.opening == reply.opening) {
        return false;
    }
    let now = crate::gate::now(s);
    let cannot_ask = match &reply.answer {
        Answer::Supervisor(_, Err(failure)) => failure.cannot_ask(),
        Answer::Identity(saved) => saved.cannot_ask(),
        Answer::FolderWritten(Err(failure)) => failure.cannot_ask(),
        Answer::ComputerMoved(Err(failure)) | Answer::ComputerStopped(Err(failure)) => {
            failure.cannot_ask()
        }
        Answer::Moved(Err(alfonso_core::wire::harness_switch::StartFailure::Other(failure)))
        | Answer::Stopped(Err(failure)) => {
            failure.cannot_ask()
                && opened(s, which).is_some_and(|opened| local_agent(s, opened.agent()))
        }
        _ => false,
    };
    let prompt = s.data.operator_prompt_after_refusal(cannot_ask).cloned();
    if cannot_ask {
        s.wake_for_poll();
    }
    // A Fonso on another computer moves to a program there, of which this
    // computer knows nothing.
    let new_program = matches!(&reply.answer, Answer::Models(harness, _)
        if alfonso_core::panes::harness_install::chat_program(harness)
            .is_some_and(|program| s.data.harness_programs.programs.just_ready(program, now)))
        && opened(s, which).is_some_and(|opened| {
            matches!(s.data.shown_source(opened.agent()), ShownSource::Local)
        });
    let edit_moved = matches!(&reply.answer, Answer::PersonaSaved(_))
        && opened(s, which)
            .is_some_and(|opened| opened.edit_leaves(&s.data.shown_source(opened.agent())));
    let routing = s
        .data
        .module_names
        .running_version(alfonso_core::wire::Op::RoutingSettingsPage.module())
        .filter(|_| new_program)
        .map(str::to_owned);
    let hand_over =
        *s.windows.get(which).window_active && tx.focused() == Some(harness::MODELS_OPEN);
    let opened = opened_mut(s, which).expect("the dialog taking its reply");
    let answer = reply.answer;
    match answer {
        Answer::Pack(result) => {
            opened.pack.finish(result);
            return true;
        }
        Answer::Folders(result) => {
            opened.folders.listing.finish(result);
            return true;
        }
        Answer::FolderWritten(result) => {
            let added = result.is_ok() && opened.folders.picked().is_some();
            opened.folders.finish_change(result);
            if opened.phase == reply.phase && added && tx.focused() == Some(folders::ADD) {
                crate::ui::focus_when_shown(tx, folders::PICK);
            }
            return true;
        }
        // What a paired holder lists and resolves belongs to the Folders
        // row, whichever page shows when it answers.
        Answer::FoldersThere(at, proofs, result) => {
            let landed = folders::listed_there(s, which, at, proofs, result);
            if landed {
                browse::refocus(s, which, tx);
            }
            return landed;
        }
        Answer::Resolved(request, result) => {
            return folders::resolved(opened, request, result);
        }
        // The folder picker's reads belong to the page visit that sent
        // them, which it checks itself.
        Answer::Browsed(request, browsed) => {
            return browse::browsed(s, which, reply.phase, request, browsed, tx);
        }
        Answer::PendingApplied(serial, result) => {
            return pending_persona::answered(s, which, serial, result, tx);
        }
        Answer::Applied(result) => return applied(s, which, reply.phase, result, tx),
        Answer::PersonaSaved(result) => {
            if !edit_moved
                && reply.phase == opened.phase
                && let Page::Persona(browser) = &mut opened.page
            {
                return browser.read_saved(result);
            }
            return false;
        }
        Answer::Refreshed(result) => {
            // A list read again reaches the picker with what is known of its
            // versions, which keeps the pick on its persona.
            if !opened.persona_choices.rereading()
                && let Page::Persona(browser) = &mut opened.page
                && browser.saved().is_none()
            {
                browser.finish_read(result.clone(), &opened.edit.text);
            }
            opened.persona_choices.finish(result);
            let private = opened.persona_choices.has_private();
            follow_versions(s, which);
            if private {
                // Another part of the step reads the list of versions.
                s.wake_for_poll();
            }
            return true;
        }
        Answer::Models(harness, result) => {
            let result = match new_program {
                true => result.map(|list| list.of_a_new_program(routing.as_deref())),
                false => result,
            };
            return harness::listed(opened, &harness, result, new_program, now, hand_over, tx);
        }
        // Where a move may go belongs to the opening, whichever page shows.
        Answer::Targets(result) => return harness::targets_read(s, which, result),
        // A move's start, stop and status belong to the move, whichever
        // page the dialog shows when they answer.
        Answer::Moved(result) => return harness::moved(s, which, result, tx),
        Answer::Stopped(result) => return harness::stopped(s, which, result),
        Answer::Status(result) => {
            opened.status_reading = false;
            return harness::status(s, which, result);
        }
        // So do a move to another computer's, and its list of computers.
        Answer::ComputerMoved(result) => return computer::moved(s, which, result, prompt, tx),
        Answer::ComputerStopped(result) => {
            opened.computer.stopped(result);
            return true;
        }
        Answer::MoveRead(at, proof, answer) => {
            return computer::read(s, which, at, proof, *answer, tx);
        }
        Answer::ComputerStatus(result) => return opened.computer.read(result),
        Answer::ComputerMoves(result) => {
            let agent = opened.agent().to_owned();
            return opened.computer.found(&agent, result);
        }
        Answer::ComputerTargets(result) => return computer::listed(opened, result, tx),
        // A move a press here asked of a paired computer belongs to the
        // opening it was pressed in, whichever page it shows now. Every
        // change's conflict key was settled by its own outcome already.
        // A retirement's belongs to the page it was pressed on.
        Answer::Changed(changed) if changed.action == RetireHold => {
            return retire::finished(s, which, *changed, now, tx);
        }
        // A removal from the Folders row belongs to that row.
        Answer::Changed(changed) if changed.action == Remove => {
            return folders::changed_there(s, which, *changed);
        }
        // So does an addition from its folder picker, which the picker
        // follows while it is open.
        Answer::Changed(changed) if changed.action == AddFolder => {
            return browse::changed(s, which, *changed, tx);
        }
        Answer::Changed(changed) => return computer::changed(s, which, *changed, tx),
        // An attempt of the Questions row's change belongs to that row,
        // whichever page shows when it answers.
        Answer::Questions(saved) => return questions::answered(s, which, *saved, tx),
        // The change of whom it reports to belongs to the Alfonso, whichever
        // page shows when Prefrontal answers. The fleet row, which the tree
        // is drawn from, says what changed once Prefrontal has it.
        Answer::Supervisor(request, result) => {
            if opened
                .supervisor
                .finish_with_prompt(&request, result, prompt.as_ref())
                && tx.focused().is_none()
            {
                crate::ui::focus_when_shown(tx, place::CHANGE);
            }
            return true;
        }
        _ => {}
    }
    if opened.phase != reply.phase {
        return false;
    }
    match (&mut opened.page, answer) {
        (_, Answer::Work(result)) if opened.archive.is_some() => {
            let form = opened.archive.as_mut().unwrap();
            if form.work == Reading::InFlight {
                form.work.finish(result);
            }
        }
        (_, Answer::ArchiveList(result)) if opened.archive.is_some() => {
            opened.archive.as_mut().unwrap().finish_protection(result);
        }
        (_, Answer::ArchiveTargets(result)) if opened.archive.is_some() => {
            let agent = opened.original.id.clone();
            opened
                .archive
                .as_mut()
                .unwrap()
                .finish_holder(&agent, result);
        }
        (Page::Identity(_), Answer::Identity(saved)) => {
            return avatar::answered(s, which, *saved, tx);
        }
        (Page::Purpose(change), Answer::Purpose(req, result)) => {
            if let Some(stored) = change.finish(&req, result) {
                opened.change_page(Page::Rows);
                let id = opened.original.id.clone();
                // The reply says what Prefrontal stored; the details reader
                // supersedes it whenever it next answers.
                crate::shown::ShownBy::apply_key(&mut s.data.details, &id, |held| {
                    let detail = held.by_agent.entry(id.clone()).or_default();
                    if detail.purpose == stored {
                        return false;
                    }
                    detail.purpose = stored;
                    true
                });
                crate::ui::focus_when_shown(tx, PURPOSE_CHANGE);
            }
        }
        (Page::Retire(retire), Answer::Work(result)) => {
            if retire.work == Reading::InFlight {
                retire.work.finish(result);
            }
        }
        (Page::Retire(retire), Answer::Checked(result)) => return retire.finish_check(result),
        // What a paired computer says of the Alfonso's open work: its
        // holder's preview, or the cleanup where it was retired from.
        (Page::Retire(retire), Answer::RetireRead(At::Holder, result)) => {
            retire.finish_preview(result);
        }
        (Page::Retire(retire), Answer::RetireRead(At::Origin(link), result)) => {
            return retire.finish_check_there(&link, result);
        }
        (Page::Retire(retire), Answer::ArchiveTargets(result)) => {
            retire.finish_protection(&opened.original.id, result);
        }
        (Page::Retire(retire), Answer::Retired(req, result)) => {
            if retire.finish(&req, result, now)
                && let Some(due) = retire.deadline()
            {
                tx.wake_after(due.saturating_duration_since(now));
            }
            crate::ui::focus_when_shown(tx, super::CLOSE_BUTTON);
        }
        _ => return false,
    }
    true
}

fn applied(
    s: &mut App,
    which: WindowId,
    phase: usize,
    result: Result<wire::PersonaChanged, wire::PersonaFailure>,
    tx: &mut Tx,
) -> bool {
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    // Only the answer to the change on its way, which comes back with the
    // page visit it was sent from, is that change's.
    if !opened
        .persona_write
        .as_ref()
        .is_some_and(|(_, sent)| *sent == phase)
    {
        return false;
    }
    let Some((to, _)) = opened.persona_write.take() else {
        return false;
    };
    let result = result.and_then(|reply| match reply.persona {
        Some(taken) if reply.agent_id == opened.agent() && taken.is(&to) => Ok(Some(to)),
        None if reply.agent_id == opened.agent() => Ok(None),
        _ => Err(wire::PersonaFailure::Other(Failure::Unanswered)),
    });
    if opened.phase == phase
        && let Page::Persona(browser) = &mut opened.page
    {
        browser.finish(result.as_ref().map(|_| ()).map_err(Clone::clone));
        if matches!(browser.saved(), Some((_, rules::SavedPersona::Checking))) {
            read_saved_persona(s, which);
            return true;
        }
        if let Err(wire::PersonaFailure::Other(failure)) = &result {
            opened.persona_choices.refused(failure);
        }
    }
    if let Ok(persona) = result {
        opened.persona_choices = rules::ChoiceRead::default();
        opened.change_page(Page::Rows);
        let id = opened.original.id.clone();
        note_pending_persona(s, &id, persona);
        crate::ui::focus_when_shown(tx, PERSONA);
    }
    true
}

pub(in crate::dialog) fn instructions_saved(
    s: &mut App,
    which: WindowId,
    id: &str,
    persona: Persona,
) {
    if let Some(opened) = opened_mut(s, which).filter(|opened| opened.agent() == id) {
        opened.persona_choices = rules::ChoiceRead::default();
    }
    pending_persona::saved_instructions(s, which, id, &persona);
    note_pending_persona(s, id, Some(persona));
}

fn note_pending_persona(s: &mut App, id: &str, persona: Option<Persona>) {
    // The change confirms a selection, not that the runner took it. Only a
    // newer details read can replace the active persona and the waiting one.
    crate::shown::ShownBy::apply_key(&mut s.data.details, id, |held| {
        held.forget(id);
        let detail = held.by_agent.entry(id.to_owned()).or_default();
        let pending = persona.filter(|chosen| Some(chosen) != detail.persona.as_ref());
        if detail.persona_pending == pending {
            return false;
        }
        detail.persona_pending = pending;
        true
    });
    read_afresh(s, id);
}

/// The details in a window whose room for a dialog is `room`.
pub(super) fn draw(s: &InWindow, opened: &Opened, room: [f32; 2]) -> Drawing {
    window::surface(s, opened, &opened.window, room).into()
}

/// The name field's text on the Rename page, for dialog tests under a sheet.
#[cfg(test)]
pub(in crate::dialog) fn edit_text(opened: &Opened) -> &str {
    &opened.edit.text
}

/// Drops the window's local refusals that happened only because this
/// computer couldn't check the person, in an open or covered Details
/// dialog. Called once `server.describe` says this computer can ask again.
/// Returns whether anything was dropped.
pub(crate) fn drop_cannot_ask_refusals(s: &mut App, window: crate::state::WindowId) -> bool {
    let state = &mut *s.windows.get_mut(window);
    let mut changed = false;
    for dialog in state
        .dialog
        .iter_mut()
        .chain(state.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
    {
        if let crate::dialog::Dialog::Details(opened) = dialog {
            let page_cleared = match &mut opened.page {
                Page::Identity(edit) => edit.clear_cannot_ask(),
                Page::Computer(picker) => picker.clear_cannot_ask(),
                Page::Harness(chooser) => chooser.clear_cannot_ask(),
                _ => false,
            };
            let folders_cleared = opened.folders.clear_cannot_ask();
            let supervisor_cleared = opened.supervisor.clear_cannot_ask();
            let harness_cleared = opened.presses.clear_cannot_ask();
            let before = crate::shown::write_stamp();
            crate::shown::Shown::apply(&mut s.data.archives, |archives| {
                archives.clear_cannot_ask(opened.agent())
            });
            changed |= crate::shown::write_stamp() != before;
            changed |= page_cleared || folders_cleared || supervisor_cleared || harness_cleared;
        }
    }
    changed
}
