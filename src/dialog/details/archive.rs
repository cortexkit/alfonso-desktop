//! The archive page holds only the current form. The source retains a start
//! request and its progress independently of the dialog.
//!
//! For an Alfonso a paired computer holds, the form reads that computer's
//! open work and how it would protect the file, never this computer's own
//! archives. The start goes there as one paired change (`details::remote`,
//! `change`), and the archive is then followed, and cancelled, on the
//! computer it started on, whoever holds the Alfonso later. Its file stays
//! there: this computer offers no copy of it.

use std::fmt;
use std::time::Duration;

use alfonso_core::panes::archive::{self as rules, BeforeArchive, BlockedAtPress, PasswordEntry};
use alfonso_core::panes::details_dialog::Reading;
use alfonso_core::panes::details_dialog::elsewhere::{ANOTHER_COMPUTER, Change, Control};
use alfonso_core::panes::details_dialog::remote_actions::{Action as Paired, Pair, Reads, Review};
use alfonso_core::panes::details_dialog::remote_archive::{self as there, Verdict};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, ShownSource};
use alfonso_core::wire::agent_details::{self, OpenWork};
use alfonso_core::wire::agent_move::{self, Failure};
use alfonso_core::wire::archive::{
    self as wire, Error, Kind, Protection, TargetProtection, Targets,
};
use alfonso_core::wire::{Op, call_options, outbox};
use rune::{FileDialogOptions, TextEdit, Tx};
use subc_client_rs::CallOptions;

use super::remote::{self, Subject};
use super::{Call, Opened, Page, local_agent, opened, opened_mut};
use crate::source::agent_dialogs::details::change::{Change as PairedChange, Destination};
use crate::state::{Which, WindowId};
use crate::{source::archive as source, state::App};
use source::{Accepted, Entry, State};

mod draw;
mod stop;
mod work;
pub(super) use draw::{content, instead};
pub(crate) use stop::{STOP, Target as StopTarget, target as stop_target};

pub(super) const ROW: &str = "details-archive";
const INSTEAD: &str = "details-archive-instead";
const START: &str = "details-archive-start";
const CANCEL: &str = "details-archive-cancel";
const SAVE: &str = "details-archive-copy";
const PASSWORD: &str = "details-archive-password";
const AGAIN: &str = "details-archive-again";

pub(super) struct Form {
    pub(super) work: Reading<OpenWork>,
    pub(super) protection: Reading<Protection>,
    /// The holder's reply names any open archive. For a paired holder it
    /// also says how that computer would protect a new file.
    holder: Reading<TargetProtection>,
    open_cut: Option<String>,
    /// What a start that computer refused since said about protection.
    verdict: Option<Verdict>,
    /// Where the Alfonso was shown from when the reads above were made. A
    /// change makes them again, and drops what was typed.
    read_for: Option<ReadFor>,
    password: TextEdit,
    again: TextEdit,
    refusal_seen: Option<String>,
    save_panel: bool,
    picker_problem: Option<&'static str>,
}

/// Where the archive form's reads were made.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ReadFor {
    Here,
    Paired(Pair),
    Unavailable,
}

impl ReadFor {
    fn of(source: &ShownSource) -> Self {
        match source {
            ShownSource::Local => Self::Here,
            ShownSource::Paired(holder) => Self::Paired(holder.pair()),
            ShownSource::Unavailable(_) => Self::Unavailable,
        }
    }
}

impl Default for Form {
    fn default() -> Self {
        Self {
            work: Reading::Queued,
            protection: Reading::Queued,
            holder: Reading::Queued,
            open_cut: None,
            verdict: None,
            read_for: None,
            password: TextEdit::default().secure(),
            again: TextEdit::default().secure(),
            refusal_seen: None,
            save_panel: false,
            picker_problem: None,
        }
    }
}

impl fmt::Debug for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchiveForm")
            .field("work", &self.work)
            .field("protection", &self.protection)
            .field("holder", &self.holder)
            .field("verdict", &self.verdict)
            .finish_non_exhaustive()
    }
}

impl Form {
    pub(super) fn scene_mismatch(&mut self) {
        self.password = TextEdit::new("example").secure();
        self.again = TextEdit::new("short").secure();
    }

    /// Whether a password was typed that leaving the form drops.
    pub(super) fn typed(&self) -> bool {
        !self.password.text.is_empty() || !self.again.text.is_empty()
    }

    fn protection(&self) -> Option<Protection> {
        match self.protection {
            Reading::Read(value) => Some(value),
            _ => None,
        }
    }

    fn before(&self) -> BeforeArchive<'_> {
        let Reading::Read(work) = &self.work else {
            return BeforeArchive::CheckingWork;
        };
        rules::before_archive_with_confirmation(
            Some(work),
            self.protection(),
            PasswordEntry::fields_confirmed(&self.password.text, &self.again.text),
            false,
        )
    }

    /// What a paired holder's confirmation may start with: that computer's
    /// own protection read, unless a refusal overruled it, and its open
    /// work read.
    fn holder_reads(&self) -> Reads<'_> {
        Reads {
            protection: there::confirmed(&self.holder, self.verdict),
            work: match &self.work {
                Reading::Read(work) => Some(work),
                _ => None,
            },
            ..Reads::default()
        }
    }

    /// The reads due now, made of the paired holder for one it holds, or
    /// of this computer.
    pub(super) fn begin_reads(
        &mut self,
        calls: &mut Vec<(Call, usize)>,
        agent: &str,
        paired: bool,
        phase: usize,
    ) {
        if self.holder.start() {
            let req = agent_move::targets(agent);
            calls.push((
                if paired {
                    Call::ArchiveRead(req)
                } else {
                    Call::ArchiveHere(req)
                },
                phase,
            ));
        }
        if paired {
            if self.work.start() {
                calls.push((Call::ArchiveRead(agent_details::open_work(agent)), phase));
            }
            return;
        }
        if self.work.start() {
            calls.push((Call::Agent(agent_details::open_work(agent)), phase));
        }
        if self.protection.start() {
            calls.push((Call::ArchiveList, phase));
        }
    }

    pub(super) fn finish_protection(&mut self, result: Result<wire::Listing, Error>) {
        if self.protection == Reading::InFlight {
            self.protection
                .finish(result.map(|listing| listing.protection));
        }
    }

    /// The paired holder's list of computers, which says how it would
    /// protect an archive of `agent`; one about another Alfonso says
    /// nothing.
    pub(super) fn finish_holder(&mut self, agent: &str, result: Result<Targets, Failure>) {
        if self.holder == Reading::InFlight {
            let read = result.ok().and_then(|targets| {
                let protection = there::protection(&targets, agent)?;
                if let Some(open) = targets.open_archive {
                    if open.cut_id.trim().is_empty() {
                        return None;
                    }
                    self.open_cut = Some(open.cut_id);
                }
                Some(protection)
            });
            self.holder.finish(read.ok_or(()));
        }
    }

    /// Reads that will never land, through a binding since replaced, are
    /// made again.
    pub(super) fn requeue(&mut self) {
        self.work.requeue();
        self.holder.requeue();
    }

    fn clear_passwords(&mut self) {
        self.password = TextEdit::default().secure();
        self.again = TextEdit::default().secure();
    }
}

fn form_mut(s: &mut App, which: impl Which) -> Option<&mut Form> {
    opened_mut(s, which)?.archive.as_mut()
}

fn visible(s: &App, which: impl Which) -> Option<(&Opened, &Form)> {
    let opened = opened(s, which)?;
    Some((opened, opened.archive.as_ref()?))
}

fn accepted<'a>(s: &'a App, agent: &str) -> Option<&'a Accepted> {
    let State::Accepted(held) = &s.data.archives.get(agent)?.state else {
        return None;
    };
    Some(held)
}

/// Whether a paired computer holds the Alfonso now, so the form reads and
/// starts there.
fn paired(s: &App, agent: &str) -> bool {
    matches!(s.data.shown_source(agent), ShownSource::Paired(_))
}

/// The control of Archive… in the details: the shared rule for an
/// Alfonso a paired computer holds, the row's own rule otherwise.
pub(super) fn row_control(s: &App, agent: &str) -> Control {
    remote::control_for(s, agent, Paired::OpenArchive, &Subject::default())
        .unwrap_or_else(|| super::elsewhere::holder_control(s, agent, Change::Archive))
}

/// The request key of a start on a paired computer whose answer was lost,
/// while the Alfonso is shown from that same pairing: an explicit retry
/// sends it again, to that computer alone.
fn paired_retry<'a>(s: &'a App, agent: &str) -> Option<&'a str> {
    let entry = s.data.archives.get(agent)?;
    let origin = entry.origin.as_ref()?;
    let State::Rejected(rejection) = &entry.state else {
        return None;
    };
    let shown = matches!(s.data.shown_source(agent),
        ShownSource::Paired(holder) if holder.pair() == origin.link.pair);
    (rejection.retry.is_some() && shown).then_some(entry.request.as_str())
}

/// The holder's name, for the confirmation's words.
fn holder_name(s: &App, agent: &str) -> String {
    match s.data.shown_source(agent) {
        ShownSource::Paired(holder) => holder.name,
        ShownSource::Local | ShownSource::Unavailable(_) => None,
    }
    .unwrap_or_else(|| ANOTHER_COMPUTER.into())
}

/// Use the same computer name as the rest of the dialog.
pub(super) fn row_offer(s: &App, agent: &str) -> std::borrow::Cow<'static, str> {
    match s.data.shown_source(agent) {
        ShownSource::Paired(_) => there::row_offer(&holder_name(s, agent)).into(),
        // Its computer can't be reached now, but the file will still be saved
        // there.
        ShownSource::Unavailable(_) => match s.data.write_place(agent).computer() {
            Some(computer) => there::row_offer(
                s.data
                    .serving_name(agent, Some(computer))
                    .as_deref()
                    .unwrap_or(ANOTHER_COMPUTER),
            )
            .into(),
            None => rules::ARCHIVE_OFFER.into(),
        },
        ShownSource::Local => rules::ARCHIVE_OFFER.into(),
    }
}

/// The control of the start on a paired holder's confirmation: that
/// computer's offers and approvals, its protection and open work reads, and
/// the changes in flight decide it. A retry of a start whose answer was
/// lost follows its own request key.
fn start_control(s: &App, opened: &Opened, form: &Form) -> Option<Control> {
    let subject = Subject {
        reads: form.holder_reads(),
        own: paired_retry(s, opened.agent()),
        ..Subject::default()
    };
    remote::control(s, opened, Paired::ConfirmArchive, &subject)
}

/// The control of Cancel under an archive on a paired computer: that
/// computer's offers and approvals over the link the archive is followed
/// on, and the archive's own state, decide it.
fn cancel_control(s: &App, opened: &Opened) -> Option<Control> {
    let entry = s.data.archives.get(opened.agent())?;
    let origin = entry.origin.as_ref()?;
    let State::Accepted(held) = &entry.state else {
        return None;
    };
    let subject = Subject {
        reads: Reads {
            archive_cancellable: held.can_cancel(),
            ..Reads::default()
        },
        own: held.cancel_key(),
        origin: Some(&origin.link),
        root: None,
    };
    remote::control(s, opened, Paired::Cancel, &subject)
}

pub(super) fn can_resume(s: &App, agent: &str) -> bool {
    s.data
        .archives
        .get(agent)
        .is_some_and(|entry| match &entry.state {
            State::Starting | State::Accepted(_) => true,
            State::Rejected(rejection) => rejection.retry.is_some(),
        })
}

/// Whether the archive is made: only its result is left to show.
pub(super) fn done(s: &App, agent: &str) -> bool {
    accepted(s, agent)
        .is_some_and(|held| held.progress.phase() == alfonso_core::panes::archive::Phase::Done)
}

pub(super) fn keeps_open(s: &App, opened: &Opened) -> bool {
    opened.archive.is_some() && can_resume(s, opened.agent())
}

pub(super) fn back(s: &mut App, tx: &mut Tx) -> bool {
    let Some((opened, _)) = visible(s, tx.window_key()) else {
        return false;
    };
    if can_resume(s, opened.agent()) {
        return false;
    }
    super::opened_mut(s, tx.window_key())
        .unwrap()
        .change_page(Page::Rows);
    crate::ui::focus_when_shown(tx, ROW);
    tx.instant();
    true
}

pub(super) fn enter(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    if opened.retirement_sent() || !can_enter(s, opened.agent()) {
        return;
    }
    let agent = opened.agent().to_owned();
    s.cancel_stop_everything(tx.window_key());
    source::clear_finished_attempt(s, &agent);
    let opened = opened_mut(s, tx.window_key()).expect("details is open");
    opened.change_page(Page::Rows);
    opened.archive = Some(Form::default());
    crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
    tx.instant();
}

pub(super) fn can_enter(s: &App, agent: &str) -> bool {
    match remote::control_for(s, agent, Paired::OpenArchive, &Subject::default()) {
        Some(control) => control.button() == Some(true),
        None => local_agent(s, agent),
    }
}

pub(super) fn reads_due(s: &App, opened: &Opened) -> bool {
    let agent = opened.agent();
    opened.archive.as_ref().is_some_and(|form| {
        if paired(s, agent) {
            // Nothing is read over the holder's link before its offers are
            // known, and a retry of a start whose answer was lost is
            // pressed only after the holder's own protection and work are
            // read again.
            holder_offers_known(s, agent)
                && (!can_resume(s, agent) || paired_retry(s, agent).is_some())
                && (form.work == Reading::Queued || form.holder == Reading::Queued)
        } else {
            !can_resume(s, agent)
                && (form.work == Reading::Queued
                    || form.protection == Reading::Queued
                    || form.holder == Reading::Queued)
        }
    })
}

/// Whether the offers of the paired computer that holds `agent` are known
/// over its current link.
pub(super) fn holder_offers_known(s: &App, agent: &str) -> bool {
    let ShownSource::Paired(holder) = s.data.shown_source(agent) else {
        return false;
    };
    s.data
        .computer_bindings
        .get(&holder.fingerprint)
        .is_some_and(|link| {
            s.data
                .details_actions
                .offers
                .catalog(&holder.fingerprint, link)
                .is_some()
        })
}

pub(super) fn poll(s: &mut App, which: impl Which) -> bool {
    let id = visible(s, which).map(|(opened, _)| opened.agent().to_owned());
    source::poll(s, id.as_deref());
    let Some((opened, form)) = visible(s, which) else {
        return false;
    };
    // Reads made for where the Alfonso was shown from before don't stand
    // for where it is shown from now.
    let read_for = ReadFor::of(&s.data.shown_source(opened.agent()));
    let mut changed = false;
    if form.read_for.as_ref() != Some(&read_for) {
        let form = form_mut(s, which).unwrap();
        if form.read_for.is_some() {
            let save_panel = form.save_panel;
            *form = Form {
                save_panel,
                ..Form::default()
            };
        }
        form.read_for = Some(read_for);
        changed = true;
    }
    let Some((opened, form)) = visible(s, which) else {
        return changed;
    };
    if let Some(cut) = &form.open_cut
        && s.data.archives.get(opened.agent()).is_none()
    {
        let origin = match s.data.shown_source(opened.agent()) {
            ShownSource::Local => None,
            ShownSource::Paired(holder) => {
                let Some(link) = s.data.computer_bindings.get(&holder.fingerprint) else {
                    return changed;
                };
                Some(source::Origin {
                    link: ComputerLink {
                        pair: holder.pair(),
                        generation: link.number,
                    },
                    name: holder.name.clone(),
                })
            }
            ShownSource::Unavailable(_) => return changed,
        };
        let name = origin
            .as_ref()
            .map_or_else(|| computer(s, opened), source::Origin::computer)
            .to_owned();
        let agent = opened.original.clone();
        let cut = cut.clone();
        form_mut(s, which).unwrap().open_cut = None;
        s.data.archives.follow_existing(agent, name, origin, cut);
        source::poll(s, id.as_deref());
        return true;
    }
    let Some(Entry {
        request,
        state: State::Rejected(rejection),
        origin,
        ..
    }) = s.data.archives.get(opened.agent())
    else {
        return changed;
    };
    if form.refusal_seen.as_ref() == Some(request) {
        return changed;
    }
    let Error::Refused(refusal) = &rejection.error else {
        return changed;
    };
    // A paired holder's refusal about protection is said once, in place of
    // what its earlier read said.
    if let Some(verdict) = Verdict::of(refusal).filter(|_| origin.is_some()) {
        let request = request.clone();
        let form = form_mut(s, which).unwrap();
        form.refusal_seen = Some(request);
        form.verdict = Some(verdict);
        return true;
    }
    let Some(blocked) = rules::blocked_at_press(refusal) else {
        return changed;
    };
    let request = request.clone();
    let form = form_mut(s, which).unwrap();
    form.refusal_seen = Some(request);
    form.work = match blocked {
        BlockedAtPress::ReadOpenWork => Reading::Queued,
        BlockedAtPress::Show(work) => Reading::Read(work),
    };
    true
}

fn can_start(s: &App, opened: &Opened, form: &Form) -> bool {
    let entry = s.data.archives.get(opened.agent());
    if entry.is_none() && (form.open_cut.is_some() || !matches!(form.holder, Reading::Read(_))) {
        return false;
    }
    if paired(s, opened.agent()) {
        let pressable =
            || start_control(s, opened, form).and_then(|control| control.button()) == Some(true);
        return match entry.map(|entry| &entry.state) {
            Some(State::Starting | State::Accepted(_)) => false,
            Some(State::Rejected(rejected)) if rejected.retry.is_some() => {
                paired_retry(s, opened.agent()).is_some() && pressable()
            }
            Some(State::Rejected(rejected)) if matches!(&rejected.error, Error::Refused(refusal) if rules::blocked_at_press(refusal).is_some()) => {
                form.refusal_seen.is_some() && pressable()
            }
            _ => pressable(),
        };
    }
    if !local_agent(s, opened.agent()) {
        return false;
    }
    match entry.map(|entry| &entry.state) {
        Some(State::Starting | State::Accepted(_)) => false,
        // Only this computer's own attempt is tried again here.
        Some(State::Rejected(rejected)) if rejected.retry.is_some() => {
            entry.is_some_and(|entry| entry.origin.is_none())
        }
        Some(State::Rejected(rejected)) if matches!(&rejected.error, Error::Refused(refusal) if rules::blocked_at_press(refusal).is_some()) => {
            form.refusal_seen.is_some() && matches!(form.before(), BeforeArchive::Ready { .. })
        }
        _ => matches!(form.before(), BeforeArchive::Ready { .. }),
    }
}

/// What the words call the computer that holds the file. It has no name of
/// its own while it is in no account.
fn computer<'a>(s: &'a App, opened: &'a Opened) -> &'a str {
    let agent = s.agent(opened.agent()).unwrap_or(&opened.original);
    s.data
        .this_computer
        .as_deref()
        .or_else(|| super::rules::home_computer(agent, None))
        .unwrap_or("this computer")
}

/// A press on the start, drawn as `drawn` for an Alfonso a paired computer
/// holds; this computer's own start otherwise.
fn press_start(s: &mut App, tx: &mut Tx, drawn: Option<&Review<WindowId>>) {
    let which = s.windows.id_of(tx.window_key());
    match drawn {
        Some(drawn) => start_there(s, tx, drawn),
        None if visible(s, which).is_some_and(|(opened, _)| !paired(s, opened.agent())) => {
            start(s, tx);
        }
        None => {}
    }
}

fn start(s: &mut App, tx: &mut Tx) {
    let Some((opened, form)) = visible(s, tx.window_key()) else {
        return;
    };
    if !can_start(s, opened, form) {
        return;
    }
    let agent = s.agent(opened.agent()).unwrap_or(&opened.original).clone();
    let computer = computer(s, opened).to_owned();
    let retry = matches!(s.data.archives.get(&agent.id).map(|entry| &entry.state), Some(State::Rejected(rejection)) if rejection.retry.is_some());
    let protection = form.protection();
    if !s.allows(START, &wire::archive_operation(&agent.id), tx) {
        return;
    }
    let form = form_mut(s, tx.window_key()).unwrap();
    let request = if retry {
        source::Start::Retry
    } else if protection == Some(Protection::Password) {
        let password = PasswordEntry::typed(
            std::mem::take(&mut form.password.text),
            std::mem::take(&mut form.again.text),
        )
        .take_confirmed()
        .expect("only a matching password may start an archive");
        source::Start::Password(password)
    } else {
        source::Start::AccountKeys
    };
    form.clear_passwords();
    source::start(s, agent, computer, request, tx);
}

/// How long a paired start or Cancel may take: the paired computer may ask
/// the person here to confirm it, which can take up to 270 seconds.
fn paired_options() -> CallOptions {
    CallOptions {
        timeout: Duration::from_secs(300),
        ..call_options()
    }
}

/// The start of an archive of an Alfonso a paired computer holds, drawn as
/// `drawn`: one paired change to that holder, which the input gate lets
/// through once. Where it starts is kept from this moment, so its answer
/// and any retry of it find that computer whatever happens to this dialog.
/// A retry of a start whose answer was lost sends the same request key.
fn start_there(s: &mut App, tx: &mut Tx, drawn: &Review<WindowId>) {
    let which = s.windows.id_of(tx.window_key());
    let ShownSource::Paired(holder) = &drawn.source else {
        return;
    };
    let Some((opened, form)) = visible(s, which) else {
        return;
    };
    if !can_start(s, opened, form) {
        return;
    }
    let agent = s.agent(opened.agent()).unwrap_or(&opened.original).clone();
    let attempt = paired_retry(s, &agent.id).map_or_else(outbox::new_id, str::to_owned);
    let Some(key) = Paired::ConfirmArchive.conflict_key(&holder.pair(), &agent.id, None) else {
        return;
    };
    let press = s.press_kind(START, tx);
    let Some(pressed) = remote::press(
        s,
        which,
        START,
        drawn,
        Paired::ConfirmArchive,
        None,
        |s, opened| {
            let form = opened.archive.as_ref()?;
            Some(Control::Button {
                enabled: can_start(s, opened, form),
            })
        },
        wire::archive_operation(&agent.id),
        press,
    ) else {
        return;
    };
    let origin = source::Origin {
        link: ComputerLink {
            pair: holder.pair(),
            generation: pressed.catalog.binding_number(),
        },
        name: holder.name.clone(),
    };
    let params = wire::archive_params(&agent.id, &attempt, None);
    source::start_paired(s, agent, origin, attempt.clone());
    let change = PairedChange {
        pressed,
        destination: Destination::Holder,
        op: Op::AgentArchive,
        params,
        options: alfonso_core::wire::operation_options(Op::AgentArchive, call_options(), None),
        key,
        attempt,
        reads: start_still_holds,
    };
    super::send(s, Call::Change(Box::new(change)), tx);
}

/// Whether a paired start still stands as it was reviewed: the form still
/// shows the holder's account-keys protection and no open work, read
/// through the binding the Alfonso is read through now.
fn start_still_holds(s: &App, review: &Review<WindowId>) -> bool {
    visible(s, review.window).is_some_and(|(_, form)| {
        let reads = form.holder_reads();
        reads.protection == Some(TargetProtection::AccountKeys)
            && reads
                .work
                .is_some_and(|work| work.total == 0 && work.open_work.is_empty())
    })
}

/// What a Cancel was drawn for: the archive's id, and where it started,
/// with the link its last status came by (none for this computer's own).
#[derive(Clone, Debug, PartialEq, Eq)]
struct CancelTarget {
    cut: String,
    origin: Option<ComputerLink>,
}

/// The archive of `agent` as a Cancel would act on it now.
fn cancel_target(s: &App, agent: &str) -> Option<CancelTarget> {
    let entry = s.data.archives.get(agent)?;
    let State::Accepted(held) = &entry.state else {
        return None;
    };
    Some(CancelTarget {
        cut: held.progress.cut_id.clone(),
        origin: entry.origin.as_ref().map(|origin| origin.link.clone()),
    })
}

/// The press of a Cancel drawn now in `which` under the archive of `agent`,
/// with what it was drawn for; none when there is no archive to cancel.
pub(super) fn cancel_action(
    s: &App,
    which: WindowId,
    agent: &str,
) -> Option<impl Fn(&mut App, &mut Tx) + 'static> {
    let target = cancel_target(s, agent)?;
    let drawn = target
        .origin
        .as_ref()
        .and_then(|_| remote::review(s, which));
    Some(move |s: &mut App, tx: &mut Tx| press_cancel(s, tx, &target, drawn.as_ref()))
}

/// A Cancel's press, kept as a stale control would keep it, for a test.
#[cfg(test)]
pub(crate) type CancelPress = Box<dyn Fn(&mut App, &mut Tx)>;

/// The press of the Cancel drawn now under the archive the details in
/// `which` show, kept as a stale control would be, for a test.
#[cfg(test)]
pub(crate) fn drawn_cancel(s: &App, which: WindowId) -> Option<CancelPress> {
    let (opened, _) = visible(s, which)?;
    let action = cancel_action(s, which, opened.agent())?;
    Some(Box::new(action))
}

/// A press on a Cancel drawn for `target`: as a paired change to the
/// computer the archive started on (`drawn` is the dialog as it was drawn),
/// or as this computer's own. It acts only while the dialog shows that
/// same archive from that same place: a control drawn for one archive never
/// cancels another, a paired one never a local one, and the reverse.
fn press_cancel(s: &mut App, tx: &mut Tx, target: &CancelTarget, drawn: Option<&Review<WindowId>>) {
    let which = s.windows.id_of(tx.window_key());
    let Some((opened, _)) = visible(s, which) else {
        return;
    };
    if cancel_target(s, opened.agent()).as_ref() != Some(target) {
        alfonso_core::log_line!("details: a Cancel drawn for another archive did nothing");
        return;
    }
    match (&target.origin, drawn) {
        (Some(origin), Some(drawn)) => cancel_there(s, tx, &target.cut, origin, drawn),
        (None, None) => cancel(s, tx, &target.cut),
        _ => {}
    }
}

/// Cancel under the archive `cut` that started on a paired computer, at
/// `origin`: one paired change to that computer, over the link the archive
/// is followed on, whoever holds the Alfonso now. A Cancel pressed again
/// after its answer was lost sends the same request key.
fn cancel_there(
    s: &mut App,
    tx: &mut Tx,
    cut: &str,
    origin: &ComputerLink,
    drawn: &Review<WindowId>,
) {
    let which = s.windows.id_of(tx.window_key());
    let Some((opened, _)) = visible(s, which) else {
        return;
    };
    let agent = opened.agent().to_owned();
    if !accepted(s, &agent).is_some_and(Accepted::can_cancel) {
        return;
    }
    let Some(key) = Paired::Cancel.conflict_key(&origin.pair, &agent, None) else {
        return;
    };
    let press = s.press_kind(CANCEL, tx);
    let Some(pressed) = remote::press(
        s,
        which,
        CANCEL,
        drawn,
        Paired::Cancel,
        Some(origin),
        cancel_control,
        Kind::Archive.cancel_operation(cut),
        press,
    ) else {
        return;
    };
    let Some(request) = source::cancel_paired(s, &agent, cut) else {
        return;
    };
    let change = PairedChange {
        pressed,
        destination: Destination::Origin(origin.clone()),
        op: Op::AgentArchiveCancel,
        params: wire::cancel_params(cut, &request),
        options: paired_options(),
        key,
        attempt: request,
        reads: cancel_still_holds,
    };
    super::send(s, Call::Change(Box::new(change)), tx);
}

/// Whether a paired Cancel still stands as it was reviewed: the archive it
/// was pressed under, which the press marked as cancelling, can still be
/// cancelled.
fn cancel_still_holds(s: &App, review: &Review<WindowId>) -> bool {
    let Some(entry) = s.data.archives.get(&review.agent) else {
        return false;
    };
    let (Some(_), State::Accepted(held)) = (&entry.origin, &entry.state) else {
        return false;
    };
    matches!(held.cancel, source::Cancel::Pending)
        && held.progress.stage().is_some()
        && held.progress.offers_cancel()
}

/// This computer's own Cancel under its archive `cut`.
fn cancel(s: &mut App, tx: &mut Tx, cut: &str) {
    let Some((opened, _)) = visible(s, tx.window_key()) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let cancellable =
        accepted(s, &agent).is_some_and(|held| held.can_cancel() && held.progress.cut_id == cut);
    let cut = cut.to_owned();
    if cancellable && s.allows(CANCEL, &Kind::Archive.cancel_operation(&cut), tx) {
        source::cancel(s, agent, cut, tx);
    }
}

fn read_again(s: &mut App, tx: &mut Tx) {
    if let Some(form) = form_mut(s, tx.window_key()) {
        if form.work == Reading::Failed {
            form.work = Reading::Queued;
        }
        if form.protection == Reading::Failed {
            form.protection = Reading::Queued;
        }
        // Check again on a paired holder only reads it again; a start it
        // refused is never sent again from here.
        let unknown = matches!(
            form.holder,
            Reading::Failed
                | Reading::Read(
                    TargetProtection::Missing | TargetProtection::Null | TargetProtection::Unknown
                )
        );
        if form.verdict == Some(Verdict::Unavailable) {
            form.verdict = None;
            form.holder = Reading::Queued;
        } else if unknown && form.verdict.is_none() {
            form.holder = Reading::Queued;
        }
        tx.instant();
    }
}

fn choose_copy(s: &mut App, tx: &mut Tx) {
    let Some((opened, _)) = visible(s, tx.window_key()).filter(|(_, form)| !form.save_panel) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let Some(held) = accepted(s, &agent) else {
        return;
    };
    let Reading::Read(file) = &held.file else {
        return;
    };
    if matches!(held.copy, source::Copy::Saving { .. }) {
        return;
    }
    let (opening, phase) = (opened.opening.clone(), opened.phase);
    let (cut, file) = (held.progress.cut_id.clone(), file.clone());
    if !s.allows(SAVE, &wire::save_copy_operation(&file), tx) {
        return;
    }
    let form = form_mut(s, tx.window_key()).unwrap();
    form.save_panel = true;
    form.picker_problem = None;
    tx.save_file(
        FileDialogOptions {
            title: rules::SAVE_COPY.into(),
            ..Default::default()
        },
        move |s: &mut App, result, tx| {
            use crate::ui::file_dialog::{Kind, answer};
            let result = answer(result, Kind::Save, "archive: save window");
            if s.windows.get(tx.window_key()).gate.looks_only()
                || !visible(s, tx.window_key()).is_some_and(|(opened, form)| {
                    opened.opening == opening && opened.phase == phase && form.save_panel
                })
            {
                return;
            }
            let form = form_mut(s, tx.window_key()).unwrap();
            form.save_panel = false;
            match result {
                Ok(Some(path)) => source::copy_to(s, agent, cut, file, path, tx),
                Ok(None) => {}
                Err(words) => form.picker_problem = Some(words),
            }
            tx.instant();
        },
    );
}

fn find_file_again(s: &mut App, tx: &mut Tx) {
    if let Some((opened, _)) = visible(s, tx.window_key()) {
        let agent = opened.agent().to_owned();
        source::retry_file(s, &agent);
        tx.instant();
    }
}

pub(in crate::dialog) fn leave(s: &mut App, which: impl Which) {
    let Some((opened, _)) = visible(s, which) else {
        return;
    };
    let agent = opened.agent().to_owned();
    if let Some(held) = accepted(s, &agent) {
        let cut = held.progress.cut_id.clone();
        source::cancel_copy(s, &agent, &cut);
    }
}

fn cancel_copy(s: &mut App, tx: &mut Tx) {
    leave(s, tx.window_key());
    tx.instant();
}

#[cfg(test)]
tests_in! { details: mod tests; }
