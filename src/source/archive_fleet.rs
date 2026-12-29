//! This computer's archive list and the bring-back operations following it.

use std::{collections::BTreeMap, future::Future, path::PathBuf, sync::Arc};

use alfonso_core::panes::archive::{Phase, Progress};
use alfonso_core::wire::archive::{self as wire, Error, Kind, Listing, Status};
use alfonso_core::wire::{ask_again::AskAgain, conn::Conn, outbox};
use tokio::task::JoinHandle;

use super::{Data, archive};
use crate::{dialog::Dialog, shown::Shown, state::App, views::Component};

mod transfer;
pub(crate) use transfer::{Import, ImportState, begin_import, pick, upload};
use wire::Imported as WireImport;

pub(crate) fn can_pick(s: &App) -> bool {
    !s.sample() && s.data.link.is_connected()
}

#[derive(Default)]
pub(crate) struct FleetArchives {
    pub(crate) listing: Option<Listing>,
    list_due: bool,
    /// The last read of the list failed, and the next poll notes when: the
    /// answer lands without the clock all windows share.
    list_failed: bool,
    /// The link the list is read over was replaced since the last poll.
    link_new: bool,
    /// When a read of the list that failed goes again.
    again: AskAgain<(), f64>,
    list_task: Option<JoinHandle<()>>,
    list_generation: u64,
    visible: bool,
    pub(crate) restores: BTreeMap<String, Restore>,
    pub(crate) deletes: BTreeMap<String, Write>,
    pub(crate) copies: BTreeMap<String, archive::Copy>,
    pub(crate) import: Option<Import>,
    pub(crate) delete_preview: Option<String>,
    #[cfg(test)]
    pub(crate) calls: Option<super::agent_dialogs::Calls>,
}

impl FleetArchives {
    pub(crate) fn clear_cannot_ask(&mut self, file: &str) -> bool {
        let Some(restore) = self.restores.get_mut(file) else {
            return false;
        };
        if let RestoreStart::Tracking(track) = &mut restore.start {
            return track.cancel.clear_cannot_ask(&mut track.cancel_key);
        }
        if !restore.error.as_ref().is_some_and(Error::cannot_ask) {
            return false;
        }
        restore.error = None;
        true
    }

    /// Whether the archive files here were never read because reading them
    /// failed. A list read before stays, and a later failure is only logged.
    pub(crate) fn unread(&self) -> bool {
        self.listing.is_none() && self.again.has_failed(&())
    }

    /// Seeds a list that couldn't be read, for a scene.
    pub(crate) fn seed_unread(&mut self) {
        self.listing = None;
        self.again.failed((), 0.);
    }
}

pub(crate) struct Restore {
    pub(crate) file: wire::File,
    opening_id: String,
    pub(crate) label: Option<wire::Label>,
    pub(crate) origin_name: Option<String>,
    pub(crate) known_agent: Option<String>,
    pub(crate) targets: Option<Result<wire::Targets, Error>>,
    pub(crate) opening: bool,
    pub(crate) error: Option<Error>,
    pub(crate) start: RestoreStart,
    ticket: Option<Arc<wire::Ticket>>,
    target_task: Option<JoinHandle<()>>,
    watch_task: Option<JoinHandle<()>>,
}

pub(crate) enum RestoreStart {
    /// Reopening after a lost reply checks for a running restore just like
    /// opening a fresh file, but must keep the original request key.
    Finding(Option<String>),
    Unread(Option<String>),
    Ready,
    Sending {
        key: String,
        was_uncertain: bool,
    },
    CheckFleet(String),
    Unanswered(String),
    Tracking(Box<Track>),
}

pub(crate) struct Track {
    pub(crate) progress: Progress,
    pub(crate) earlier: Vec<wire::Stage>,
    pub(crate) cancel: archive::Cancel,
    cancel_key: Option<String>,
    #[cfg(test)]
    recorded_status_read: bool,
}

impl Track {
    pub(crate) fn new(cut: String, agent: String) -> Self {
        Self {
            progress: Progress::new(Kind::Restore, cut, agent),
            earlier: Vec::new(),
            cancel: archive::Cancel::Idle,
            cancel_key: None,
            #[cfg(test)]
            recorded_status_read: false,
        }
    }

    pub(crate) fn can_cancel(&self) -> bool {
        self.progress.stage().is_some()
            && self.progress.offers_cancel()
            && !matches!(self.cancel, archive::Cancel::Pending)
    }
}

pub(crate) enum Write {
    Sending,
    Failed(Error),
}

impl Restore {
    pub(crate) fn new(file: wire::File, place: Option<&alfonso_core::model::Place>) -> Self {
        Self {
            opening_id: outbox::new_id(),
            label: (!file.locked).then(|| file.label.clone()).flatten(),
            origin_name: place.and_then(|place| place.archived_on_name.clone()),
            known_agent: place.map(|place| place.agent_id.clone()),
            file,
            targets: None,
            opening: false,
            error: None,
            start: RestoreStart::Finding(None),
            ticket: None,
            target_task: None,
            watch_task: None,
        }
    }

    fn forget_ticket(&mut self) {
        self.ticket = None;
        self.label = None;
        self.targets = None;
    }
}

/// A read may run in a scripted window. To change a file or the fleet, the
/// caller must first authorize the exact operation through the input gate.
fn run<T, F>(
    s: &App,
    call: impl FnOnce(Conn) -> F,
    finish: impl FnOnce(&mut Data, Result<T, Error>) + Send + 'static,
) -> Option<JoinHandle<()>>
where
    F: Future<Output = Result<T, Error>> + Send + 'static,
    T: Send + 'static,
{
    let live = s.live.as_ref()?;
    let conn = archive::local(live)?;
    let call = call(conn);
    let out = live.out.clone();
    Some(live.runtime.spawn(async move {
        let result = call.await;
        out.change(move |data| finish(data, result));
    }))
}

fn edit_restore(data: &mut Data, file: &str, edit: impl FnOnce(&mut Restore) -> bool) {
    Shown::apply(&mut data.archive_fleet, |state| {
        state.restores.get_mut(file).is_some_and(edit)
    });
}

pub(crate) fn local_file<'a>(s: &'a App, file: &str) -> Option<&'a wire::File> {
    s.data
        .archive_fleet
        .listing
        .as_ref()?
        .archives
        .iter()
        .find(|row| row.archive_id == file)
}

pub(crate) fn leave(s: &mut App, file: &str) {
    Shown::apply(&mut s.data.archive_fleet, |state| {
        let Some(restore) = state.restores.get_mut(file) else {
            return false;
        };
        if let Some(task) = restore.target_task.take() {
            task.abort();
        }
        match &restore.start {
            RestoreStart::Ready | RestoreStart::Finding(None) | RestoreStart::Unread(None) => {
                state.restores.remove(file);
            }
            RestoreStart::CheckFleet(key)
            | RestoreStart::Unanswered(key)
            | RestoreStart::Finding(Some(key))
            | RestoreStart::Unread(Some(key)) => {
                // A reply already in the window queue belongs to the old opening.
                restore.opening_id = outbox::new_id();
                restore.start = RestoreStart::Finding(Some(key.clone()));
            }
            _ => return false,
        }
        true
    });
}

pub(crate) fn refresh(data: &mut Data) {
    Shown::quiet(&mut data.archive_fleet).list_due = true;
}

fn listed(data: &mut Data, generation: u64, result: Result<Listing, Error>) {
    Shown::apply(&mut data.archive_fleet, |state| {
        if state.list_generation != generation || state.list_task.take().is_none() {
            return false;
        }
        read(state, result)
    });
}

/// Takes the answer to a read of the list; whether what Fleet shows changed.
fn read(state: &mut FleetArchives, result: Result<Listing, Error>) -> bool {
    let listing = match result {
        Ok(listing) => listing,
        Err(error) => {
            alfonso_core::log_line!("archive: the files here couldn't be listed: {error:?}");
            state.list_failed = true;
            return false;
        }
    };
    let was_unread = state.unread();
    state.again.answered(&());
    if state.listing.as_ref() == Some(&listing) {
        return was_unread;
    }
    state.listing = Some(listing);
    true
}

/// A press on Try again where the archive files here couldn't be read.
pub(crate) fn try_list_again(s: &mut App) {
    Shown::apply(&mut s.data.archive_fleet, |state| {
        let was_unread = state.unread();
        state.again.at_once(&());
        was_unread
    });
    s.wake_for_poll();
}

/// The link to the archives is another one: a list that couldn't be read is
/// read again at once, one whose failure the next poll is still to take
/// included.
pub(super) fn link_changed(data: &mut Data) {
    Shown::quiet(&mut data.archive_fleet).link_new = true;
}

/// Whether some window on the screen shows Fleet or brings a Fonso back. All
/// windows share the list and the watches, so one that shows neither must not
/// end what another one reads.
fn in_sight(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        let state = s.windows.get(window);
        state.on_screen
            && (s
                .dialog_in(window, |dialog| matches!(dialog, Dialog::Restore(_)))
                .is_some()
                || s.shown_panes(window)
                    .iter()
                    .any(|&(_, pane)| pane == Component::Fleet))
    })
}

/// Reads what Fleet and the dialog on the archive file `dialog` show, at
/// `now` on the clock all windows share. Returns when a list that couldn't be read
/// goes again.
pub(crate) fn poll(s: &mut App, dialog: Option<&str>, now: f64) -> Option<f64> {
    let visible = in_sight(s);
    let state = Shown::quiet(&mut s.data.archive_fleet);
    if visible != state.visible {
        state.visible = visible;
        state.list_due |= visible;
        if !visible {
            if let Some(task) = state.list_task.take() {
                task.abort();
            }
            for restore in state.restores.values_mut() {
                if let Some(task) = restore.watch_task.take() {
                    task.abort();
                }
            }
        }
    }
    if !visible {
        return None;
    }
    note_failure(s, now);
    poll_list(s, now);
    if let Some(file) = dialog {
        find_restore(s, file);
        poll_targets(s, file);
    }
    poll_watches(s);
    Shown::peek(&s.data.archive_fleet).again.pause_ends(&())
}

/// Takes note, at `now`, of a read of the list that failed and of a new link.
fn note_failure(s: &mut App, now: f64) {
    if std::mem::take(&mut Shown::quiet(&mut s.data.archive_fleet).list_failed) {
        Shown::apply(&mut s.data.archive_fleet, |state| {
            let was_unread = state.unread();
            state.again.failed((), now);
            state.unread() != was_unread
        });
    }
    if std::mem::take(&mut Shown::quiet(&mut s.data.archive_fleet).link_new) {
        Shown::apply(&mut s.data.archive_fleet, |state| {
            let was_unread = state.unread();
            state.again.all_at_once();
            was_unread
        });
    }
}

fn poll_list(s: &mut App, now: f64) {
    let state = Shown::peek(&s.data.archive_fleet);
    if state.list_task.is_some() || !(state.list_due || state.again.is_due(&(), now)) {
        return;
    }
    let generation = state.list_generation.wrapping_add(1);
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
        let result = wire::reply(calls(
            alfonso_core::wire::Op::ArchiveList,
            wire::list_params(),
        ));
        Shown::apply(&mut s.data.archive_fleet, |state| {
            state.list_due = false;
            state.again.begin(&());
            read(state, result)
        });
        note_failure(s, now);
        return;
    }
    if let Some(task) = run(
        s,
        |conn| async move { wire::list(&conn).await },
        move |data, answer| {
            listed(data, generation, answer);
        },
    ) {
        let state = Shown::quiet(&mut s.data.archive_fleet);
        state.list_due = false;
        state.again.begin(&());
        state.list_generation = generation;
        state.list_task = Some(task);
    }
}

/// A locked file has no readable label. Its archive ID still identifies the
/// operation, so reopening a running restore does not need another password.
fn find_restore(s: &mut App, file: &str) {
    let Some(restore) = s.data.archive_fleet.restores.get(file) else {
        return;
    };
    if !matches!(restore.start, RestoreStart::Finding(_)) || restore.target_task.is_some() {
        return;
    }
    let opening = restore.opening_id.clone();
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
        let result = wire::reply(calls(
            alfonso_core::wire::Op::AgentArchives,
            wire::operations_params(),
        ));
        return found_restore(&mut s.data, file, &opening, result);
    }
    let key = file.to_owned();
    if let Some(task) = run(
        s,
        |conn| async move { wire::operations(&conn).await },
        move |data, answer| {
            found_restore(data, &key, &opening, answer);
        },
    ) {
        Shown::quiet(&mut s.data.archive_fleet)
            .restores
            .get_mut(file)
            .unwrap()
            .target_task = Some(task);
    }
}

fn found_restore(
    data: &mut Data,
    file: &str,
    opening: &str,
    answer: Result<wire::Operations, Error>,
) {
    edit_restore(data, file, |restore| {
        let RestoreStart::Finding(retry) = &restore.start else {
            return false;
        };
        if restore.opening_id != opening {
            return false;
        }
        restore.target_task = None;
        let expected = restore
            .known_agent
            .as_deref()
            .or_else(|| restore.label.as_ref().map(|l| l.agent_id.as_str()));
        restore.start = match wire::restore_in_progress(answer, file, expected) {
            Ok(Some(found))
                if restore
                    .label
                    .as_ref()
                    .is_none_or(|l| l.agent_id == found.agent_id) =>
            {
                let mut track = Track::new(found.cut_id, found.agent_id);
                if found.cancel_requested {
                    track.cancel = archive::Cancel::Pending;
                }
                RestoreStart::Tracking(Box::new(track))
            }
            Ok(None) => retry
                .clone()
                .map_or(RestoreStart::Ready, RestoreStart::Unanswered),
            _ => RestoreStart::Unread(retry.clone()),
        };
        true
    });
}

fn poll_targets(s: &mut App, file: &str) {
    let Some(restore) = s.data.archive_fleet.restores.get(file) else {
        return;
    };
    if !matches!(restore.start, RestoreStart::Ready)
        || restore.targets.is_some()
        || restore.target_task.is_some()
        || restore.file.spent
    {
        return;
    }
    let Some(label) = &restore.label else { return };
    let (file, agent, opening_id) = (
        file.to_owned(),
        label.agent_id.clone(),
        restore.opening_id.clone(),
    );
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
        let result = wire::reply(calls(
            alfonso_core::wire::Op::AgentArchiveTargets,
            wire::targets_params(&agent),
        ));
        return got_targets(&mut s.data, &file, &agent, &opening_id, result);
    }
    let args = agent.clone();
    let key = file.clone();
    if let Some(task) = run(
        s,
        |conn| async move { wire::targets(&conn, &args).await },
        move |data, answer| {
            got_targets(data, &key, &agent, &opening_id, answer);
        },
    ) {
        Shown::quiet(&mut s.data.archive_fleet)
            .restores
            .get_mut(&file)
            .unwrap()
            .target_task = Some(task);
    }
}

fn got_targets(
    data: &mut Data,
    file: &str,
    agent: &str,
    opening_id: &str,
    answer: Result<wire::Targets, Error>,
) {
    edit_restore(data, file, |restore| {
        if restore.opening_id != opening_id {
            return false;
        }
        restore.target_task = None;
        if restore
            .label
            .as_ref()
            .is_none_or(|label| label.agent_id != agent)
        {
            return false;
        }
        restore.targets = Some(answer.and_then(|rows| {
            if rows.agent_id == agent {
                Ok(rows)
            } else {
                Err(Error::UnreadableReply)
            }
        }));
        true
    });
}

pub(crate) fn open_file(s: &mut App, file: String, password: wire::Password) {
    let opening_id = s.data.archive_fleet.restores[&file].opening_id.clone();
    edit_restore(&mut s.data, &file, |restore| {
        restore.opening = true;
        restore.error = None;
        true
    });
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
        let result = wire::recorded_restore_ticket(&file, password, calls);
        return opened(&mut s.data, &file, &opening_id, result);
    }
    let archive_id = file.clone();
    let result_file = file.clone();
    let result_opening = opening_id.clone();
    if run(
        s,
        |conn| async move { wire::restore_ticket(&conn, &archive_id, password).await },
        move |data, answer| {
            opened(data, &result_file, &result_opening, answer);
        },
    )
    .is_none()
    {
        opened(
            &mut s.data,
            &file,
            &opening_id,
            Err(archive::disconnected()),
        );
    }
}

fn opened(
    data: &mut Data,
    file: &str,
    opening_id: &str,
    result: Result<wire::RestoreTicket, Error>,
) {
    edit_restore(data, file, |restore| {
        if restore.opening_id != opening_id {
            return false;
        }
        restore.opening = false;
        match result {
            Ok(open) => {
                restore.label = Some(open.label);
                restore.ticket = Some(Arc::new(open.ticket));
            }
            Err(error) => restore.error = Some(error),
        }
        true
    });
}

pub(crate) fn start(s: &mut App, file: String, agent: String) {
    let restore = &s.data.archive_fleet.restores[&file];
    let (key, was_uncertain) = match &restore.start {
        RestoreStart::Ready => (outbox::new_id(), false),
        RestoreStart::Unanswered(key) => (key.clone(), true),
        _ => return,
    };
    let ticket = restore.ticket.clone();
    edit_restore(&mut s.data, &file, |restore| {
        restore.start = RestoreStart::Sending {
            key: key.clone(),
            was_uncertain,
        };
        restore.error = None;
        true
    });
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
        let answer = wire::reply(calls(
            alfonso_core::wire::Op::AgentRestore,
            wire::restore_params(&agent, &file, &key, ticket.as_deref()),
        ));
        return started(&mut s.data, &file, &agent, &key, answer);
    }
    let (asked_file, asked_agent, asked_key) = (file.clone(), agent.clone(), key.clone());
    let (result_file, result_agent, result_key) = (file.clone(), agent.clone(), key.clone());
    if run(
        s,
        |conn| async move {
            wire::start_restore(
                &conn,
                &asked_agent,
                &asked_file,
                &asked_key,
                ticket.as_deref(),
            )
            .await
        },
        move |data, answer| {
            started(data, &result_file, &result_agent, &result_key, answer);
        },
    )
    .is_none()
    {
        started(
            &mut s.data,
            &file,
            &agent,
            &key,
            Err(archive::disconnected()),
        );
    }
}

fn started(
    data: &mut Data,
    file: &str,
    agent: &str,
    key: &str,
    answer: Result<wire::Started, Error>,
) {
    if answer.as_ref().is_err_and(Error::cannot_ask) {
        data.operator_prompt_after_refusal(true);
    }
    let mut check_file = false;
    edit_restore(data, file, |restore| {
        let RestoreStart::Sending {
            key: id,
            was_uncertain,
        } = &restore.start
        else {
            return false;
        };
        if id != key {
            return false;
        }
        restore.start = match answer {
            Ok(started) => {
                restore.ticket = None;
                RestoreStart::Tracking(Box::new(Track::new(started.cut_id, agent.to_owned())))
            }
            Err(error) => {
                let uncertain = error.may_have_landed()
                    || matches!(&error, Error::Refused(r) if r.code == "storage_error")
                    || (*was_uncertain && error == archive::disconnected());
                if matches!(&error, Error::Refused(refusal) if alfonso_core::panes::archive::asks_for_password_again(refusal))
                {
                    restore.forget_ticket();
                }
                restore.error = Some(error);
                if uncertain {
                    check_file = true;
                    RestoreStart::CheckFleet(key.into())
                } else {
                    RestoreStart::Ready
                }
            }
        };
        true
    });
    if check_file {
        refresh(data);
    }
}

pub(crate) fn cancel(s: &mut App, file: String) {
    let mut args = None;
    edit_restore(&mut s.data, &file, |restore| {
        let RestoreStart::Tracking(track) = &mut restore.start else {
            return false;
        };
        if !track.can_cancel() {
            return false;
        }
        track.cancel = archive::Cancel::Pending;
        args = Some((
            track.progress.cut_id.clone(),
            track.cancel_key.get_or_insert_with(outbox::new_id).clone(),
        ));
        true
    });
    let Some((cut, key)) = args else { return };
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
        let result = wire::reply(calls(
            Kind::Restore.cancel_op(),
            wire::cancel_params(&cut, &key),
        ));
        return cancelled(&mut s.data, &file, &cut, result);
    }
    let (call_cut, result_cut, result_file) = (cut.clone(), cut.clone(), file.clone());
    if run(
        s,
        |conn| async move { wire::cancel(&conn, Kind::Restore, &call_cut, &key).await },
        move |data, answer| {
            cancelled(data, &result_file, &result_cut, answer);
        },
    )
    .is_none()
    {
        cancelled(&mut s.data, &file, &cut, Err(archive::disconnected()));
    }
}

fn cancelled(data: &mut Data, file: &str, cut: &str, result: Result<wire::Cancelled, Error>) {
    if result.as_ref().is_err_and(Error::cannot_ask) {
        data.operator_prompt_after_refusal(true);
    }
    edit_restore(data, file, |restore| {
        let RestoreStart::Tracking(track) = &mut restore.start else {
            return false;
        };
        if track.progress.cut_id != cut || !matches!(track.cancel, archive::Cancel::Pending) {
            return false;
        }
        track.cancel = match result {
            Ok(reply) => {
                track.progress.apply_cancel(reply);
                archive::Cancel::Idle
            }
            Err(error) => {
                if let Error::Refused(refusal) = &error {
                    track.progress.apply_cancel_refusal(refusal);
                }
                archive::Cancel::Failed(error)
            }
        };
        true
    });
}

fn poll_watches(s: &mut App) {
    let plans: Vec<_> = s
        .data
        .archive_fleet
        .restores
        .iter()
        .filter_map(|(file, restore)| {
            let RestoreStart::Tracking(track) = &restore.start else {
                return None;
            };
            #[cfg(test)]
            if track.recorded_status_read {
                return None;
            }
            (restore.watch_task.is_none()
                && matches!(track.progress.phase(), Phase::Working | Phase::Cancelling))
            .then(|| {
                (
                    file.clone(),
                    track.progress.agent_id.clone(),
                    track.progress.cut_id.clone(),
                )
            })
        })
        .collect();
    for (file, agent, cut) in plans {
        #[cfg(test)]
        if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
            let result = wire::reply(calls(Kind::Restore.status_op(), wire::cut_params(&cut)));
            let restore = Shown::quiet(&mut s.data.archive_fleet)
                .restores
                .get_mut(&file)
                .unwrap();
            if let RestoreStart::Tracking(track) = &mut restore.start {
                track.recorded_status_read = true;
            }
            if let Ok(status) = result {
                frame(&mut s.data, &file, status);
            }
            continue;
        }
        let Some(live) = s.live.as_ref() else {
            continue;
        };
        let Some(conn) = archive::local(live) else {
            continue;
        };
        let out = live.out.clone();
        let key = file.clone();
        let task = live.runtime.spawn(async move {
            archive::watch_cut(&conn, Kind::Restore, &agent, &cut, |status| {
                let key = key.clone();
                out.change(move |data| frame(data, &key, status));
            })
            .await;
        });
        Shown::quiet(&mut s.data.archive_fleet)
            .restores
            .get_mut(&file)
            .unwrap()
            .watch_task = Some(task);
    }
}

pub(crate) fn frame(data: &mut Data, file: &str, status: Status) {
    let agent = status.agent_id.clone();
    let mut done = false;
    edit_restore(data, file, |restore| {
        let RestoreStart::Tracking(track) = &mut restore.start else {
            return false;
        };
        let earlier = track.progress.stage().cloned();
        if !track.progress.apply_status(status) {
            return false;
        }
        if let Some(earlier) = earlier
            && !track.earlier.contains(&earlier)
            && !matches!(earlier, wire::Stage::Releasing { .. })
        {
            track.earlier.push(earlier);
        }
        done = track.progress.phase() == Phase::Done;
        if let Some(wire::Stage::Failed { code, detail, .. }) = track.progress.stage() {
            let refusal = wire::Refusal {
                code: code.clone(),
                detail: detail.clone(),
            };
            if alfonso_core::panes::archive::asks_for_password_again(&refusal) {
                restore.forget_ticket();
                restore.start = RestoreStart::Ready;
                restore.watch_task = None;
                restore.error = Some(Error::Refused(refusal));
            }
        }
        true
    });
    if done {
        refresh(data);
        crate::shown::ShownBy::quiet(&mut data.places).read_again();
        data.want_places();
        if let Some(chat) = data.chat_of(&agent) {
            data.chat_is_back(&chat, Some(file));
        }
    }
}

pub(crate) fn delete(s: &mut App, file: String) {
    s.data
        .archive_fleet
        .deletes
        .insert(file.clone(), Write::Sending);
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.archive_fleet).calls {
        let result = wire::reply(calls(
            alfonso_core::wire::Op::ArchiveDelete,
            wire::file_params(&file),
        ));
        return deleted(&mut s.data, &file, result);
    }
    let key = file.clone();
    let sent = run(s, |conn| async move { wire::delete(&conn, &key).await }, {
        let file = file.clone();
        move |data, answer| deleted(data, &file, answer)
    })
    .is_some();
    if !sent {
        deleted(&mut s.data, &file, Err(archive::disconnected()));
    }
}

fn deleted(data: &mut Data, file: &str, result: Result<wire::Deleted, Error>) {
    match result {
        Ok(_) => {
            let state = &mut *data.archive_fleet;
            // A list read that started before the delete cannot put the file back.
            if let Some(task) = state.list_task.take() {
                task.abort();
            }
            if let Some(listing) = &mut state.listing {
                listing.archives.retain(|row| row.archive_id != file);
            }
            state.deletes.remove(file);
            state.copies.remove(file);
            refresh(data);
        }
        Err(error) => {
            // A missing reply is not a refusal. Ask for the file list again,
            // never for another deletion.
            if error.may_have_landed()
                || matches!(&error, Error::Refused(r) if r.code == "archive_not_found")
            {
                refresh(data);
            }
            data.archive_fleet
                .deletes
                .insert(file.into(), Write::Failed(error));
        }
    }
}
