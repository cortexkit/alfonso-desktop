//! The paired computers' own lists, read beside this computer's: the asks
//! and approval cards waiting on the person there, and the artifacts and
//! reviews it lists.
//!
//! Each paired computer whose link is ready has its asks and its approval
//! cards followed over that link, one watch each per computer, and its
//! artifacts and reviews watched by one watch each while some artifact list
//! is in sight, as Callosum keeps at most 16 live watches on a link. Those
//! two watches say only that the computer's lists changed; every list in
//! sight is then read again from there, and on a timer besides, the
//! Artifacts place's lists no more than a few at once from each computer. A
//! computer's lists are read through one binding at a time
//! (`ComputerBindings`), and what lands after its link was replaced is
//! dropped. A computer whose link goes keeps its last rows, as any failed
//! read keeps the last good value; its rows go when it is no longer paired.
//!
//! An ask or an approval card belongs to the computer whose list holds it:
//! reading it whole, answering it, asking about it, dismissing it and
//! keeping it for later all go there, whichever computer holds the Alfonso
//! that asked. An artifact or review belongs to the computer that listed
//! it, this one first, and reading it, or sending a review round, goes
//! there.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Duration;

use alfonso_chat::list::shared::View;
use alfonso_core::approval_registration::LiveRoute;
use alfonso_core::artifacts_list::is_place;
use alfonso_core::computer_labels::Called;
use alfonso_core::history::Document;
use alfonso_core::wire::artifacts::{self, Address, Artifacts, Fetch, REREAD, Scope, Start};
use alfonso_core::wire::bindings::{Binding, Computer, ComputerBindings, LinkAnswer};
use alfonso_core::wire::conn::{CancelWrite, Conn, PairedLink, Write};
use alfonso_core::wire::{Op, asks, consent, snapshot};
use serde_json::Value;
use subc_client_rs::SubscribeOptions;
use tokio::task::AbortHandle;

use super::reach::{ChatAt, WritePlace};
use super::{Data, Live};
use crate::shown::Shown;

#[cfg(test)]
tests_in! { source: mod consent_watch; }

/// What each paired computer lists of the artifacts and reviews, by
/// fingerprint, under the same keys as this computer's lists.
pub(crate) type RemoteArtifacts = BTreeMap<String, Artifacts>;

/// The app's bookkeeping of the paired computers' lists, which no draw
/// reads.
#[derive(Default)]
pub(crate) struct ComputerLists {
    /// Each computer's asks watch, closed when its binding is replaced.
    watches: HashMap<String, AbortHandle>,
    /// Each computer's approval cards watch, closed when its binding is
    /// replaced.
    approval_watches: HashMap<String, AbortHandle>,
    /// Each computer's artifact and review watches while an artifact list
    /// is in sight, with the binding they were opened under.
    artifact_watches: HashMap<String, (u64, [AbortHandle; 2])>,
    /// What runs each read of the Artifacts place's lists under way on each
    /// computer, by the read's number, so that a read let go is stopped.
    place_reads: HashMap<String, HashMap<u64, AbortHandle>>,
    /// The writes made over each computer's link, stopped when the link
    /// is replaced: what was shown for one link must not go over another.
    writes: HashMap<String, Vec<Weak<CancelWrite>>>,
    /// The links' revision when the lists were last followed.
    seen: Option<u64>,
}

impl Data {
    /// Where what the person does with ask or approval card `id` goes: the
    /// computer whose list holds it, over the link it is read through now.
    /// One of a paired computer whose link is not ready waits for it.
    pub(crate) fn ask_place(&self, id: &str) -> WritePlace {
        let computer = match self.asks.computer_of(id) {
            Some(computer) => computer,
            None => self.approvals.computer_of(id),
        };
        self.listing_place(computer)
    }

    /// Keep an action on a listed question, approval or review on the link
    /// that supplied it, even when the same computer connects again.
    pub(crate) fn listing_place(&self, computer: Option<&str>) -> WritePlace {
        match computer {
            None => WritePlace::Here,
            Some(computer) => match self.computer_bindings.get(computer) {
                Some(binding) => WritePlace::Paired {
                    fingerprint: computer.to_owned(),
                    number: binding.number,
                },
                None => WritePlace::Waiting(computer.to_owned()),
            },
        }
    }

    /// The place a control about ask `id` is drawn for.
    pub(crate) fn ask_at(&self, id: &str) -> ChatAt {
        ChatAt {
            place: self.ask_place(id),
            key: None,
        }
    }

    /// Whether a control drawn for ask `id` at `shown` may still act: the
    /// ask is where it was, and that computer can be reached.
    pub(crate) fn ask_ready(&self, id: &str, shown: &ChatAt) -> bool {
        !self.question_move_pending(id)
            && !self.moved_question_gone(id)
            && !matches!(shown.place, WritePlace::Waiting(_))
            && self.ask_at(id) == *shown
    }

    /// Takes what the asks watch of paired computer `computer`, opened under
    /// binding `number`, sent: dropped when that binding was replaced.
    fn apply_asks_there(
        &mut self,
        computer: &str,
        number: u64,
        update: snapshot::Update<asks::Pending>,
    ) {
        if self.computer_bindings.is_current(computer, number) {
            let full = matches!(&update, snapshot::Update::All { .. });
            Shown::apply(&mut self.asks, |held| held.apply_there(computer, update));
            // An unchanged list still confirms what this exact link holds.
            if full {
                crate::panes::ask_dialog::proposal::full_listing(self, Some(computer));
            }
        }
    }

    /// Takes what a paired computer's approval cards watch delivered, while
    /// this computer's clock says `now_ms`.
    fn apply_approvals_there(
        &mut self,
        watch: &ApprovalWatch,
        delivery: consent::WatchDelivery,
        now_ms: i64,
    ) {
        if !watch.is_current(&self.computer_bindings) {
            return;
        }
        let computer = watch.computer.as_str();
        // An explicit departure ends a waiting press. Absence from a full
        // read is not proof: the read could have skipped an unreadable card.
        if let Some(id) = delivery.departed() {
            self.approval_card_left(computer, id);
        }
        let issuer = (self.approval_keys.current_device().is_some()
            && self
                .approval_keys
                .registration
                .pairing_identity(computer)
                .is_some())
        .then_some(computer);
        // The very link this delivery came over, which the check above
        // found the binding holds: what a fleet card's signed Allow binds
        // to, so a link that replaces it, even under the same number,
        // serves nothing an earlier delivery captured.
        let route = self
            .computer_bindings
            .get(computer)
            .and_then(|binding| paired_conn(self, binding))
            .and_then(|conn| LiveRoute::paired(watch.number, conn));
        Shown::apply(&mut self.approvals, |held| {
            let clock = held.learn_clock(Some(computer), delivery.clock(), now_ms);
            let applied = match &route {
                Some(route) => held.apply_paired_watch_delivery(route, issuer, delivery),
                None => held.apply_watch_delivery_at(
                    Some(computer),
                    issuer,
                    Some(watch.number),
                    delivery,
                ),
            };
            clock || applied
        });
    }

    fn approval_card_left(&mut self, computer: &str, id: &str) {
        self.approval_keys
            .cards_left
            .push((computer.to_owned(), id.to_owned()));
    }

    /// What the approval cards watch of paired computer `computer` sends
    /// over its current link, for a test.
    #[cfg(test)]
    pub(crate) fn test_approvals_there(&mut self, computer: &str, update: consent::Update) {
        assert!(
            self.computer_bindings.get(computer).is_some(),
            "the computer's link"
        );
        match &update {
            consent::Update::Changed(card) if card.state != "pending" => {
                self.approval_card_left(computer, &card.id)
            }
            consent::Update::Removed(id) => self.approval_card_left(computer, id),
            _ => {}
        }
        Shown::apply(&mut self.approvals, |held| {
            held.apply_there(computer, update)
        });
    }

    /// For a picture: paired computer `fingerprint` reached through a link
    /// that answers nothing, so its cards draw as they do while its link is
    /// ready. A scene has no connection: nothing is read or sent.
    pub(crate) fn scene_paired(&mut self, fingerprint: &str) {
        let ready = [(fingerprint.to_owned(), super::reach::scene_link())];
        Shown::apply(&mut self.computer_bindings, |held| {
            !held.resolve(ready).is_empty()
        });
    }

    /// Keep a known pairing name. The name on a broadcast lets the person
    /// identify the computer even before its inventory has arrived.
    pub(crate) fn confirmation_name(
        &self,
        fingerprint: &str,
        request: &alfonso_core::wire::paired_approval::presence::PresenceRequest,
    ) -> String {
        self.known_computer_name(fingerprint)
            .or_else(|| request.broadcast_name().map(str::to_owned))
            .unwrap_or_else(|| alfonso_core::panes::ask_dialog::approval::ANOTHER_COMPUTER.into())
    }

    /// What the computer with this fingerprint is called, or by the name this
    /// computer's places give it as the holder of an Alfonso. Words that say it
    /// is another computer until either has been read.
    pub(crate) fn approval_computer_name(&self, fingerprint: &str) -> String {
        self.known_computer_name(fingerprint)
            .unwrap_or_else(|| alfonso_core::panes::ask_dialog::approval::ANOTHER_COMPUTER.into())
    }

    /// That name, if either has been read.
    pub(crate) fn known_computer_name(&self, fingerprint: &str) -> Option<String> {
        if let Some(label) = self.computer_label(fingerprint) {
            return Some(label.to_owned());
        }
        let held = self.places.by_agent.values().find_map(|place| {
            place
                .holder_name
                .as_deref()
                .filter(|_| self.links.holder(Some(place)).as_deref() == Some(fingerprint))
        });
        self.computer_names()
            .or_sent(fingerprint, held)
            .map(Called::into_label)
    }
}

/// The connection over a paired computer's binding.
pub(super) fn paired_conn(data: &Data, binding: &Binding) -> Option<Conn> {
    match &binding.computer {
        Computer::Paired { fingerprint, link } => Some(Conn::Paired {
            fingerprint: fingerprint.clone(),
            link: link.clone(),
            name: data.computer_label(fingerprint).map(str::to_owned),
        }),
        Computer::Here => None,
    }
}

#[derive(Clone)]
struct ApprovalWatch {
    computer: String,
    number: u64,
    link: Weak<dyn PairedLink>,
}

impl ApprovalWatch {
    fn new(conn: &Conn, number: u64) -> Self {
        let Conn::Paired {
            fingerprint, link, ..
        } = conn
        else {
            unreachable!("paired approval watch without a paired link");
        };
        Self {
            computer: fingerprint.clone(),
            number,
            link: Arc::downgrade(link),
        }
    }

    fn is_current(&self, bindings: &ComputerBindings) -> bool {
        bindings.get(&self.computer).is_some_and(|binding| {
            binding.number == self.number
                && matches!(&binding.computer, Computer::Paired { link, .. } if self.link.ptr_eq(&Arc::downgrade(link)))
        })
    }

    fn delivery(self, out: super::Out) -> impl FnMut(consent::WatchDelivery) -> bool {
        move |delivery| {
            let watch = self.clone();
            out.change_at(move |data, now| data.apply_approvals_there(&watch, delivery, now))
        }
    }
}

impl Live {
    /// The write that sends what the person does with ask `id` to the
    /// computer whose list holds it. None while that computer's link is not
    /// ready, or there is no connection.
    pub(crate) fn write_for_ask(&self, data: &mut Data, id: &str) -> Option<Write> {
        if data.question_move_pending(id) || data.moved_question_gone(id) {
            return None;
        }
        self.write_at(data, &data.ask_place(id))
    }

    /// Keep a proposal on the link the person reviewed, including the
    /// outcome read after the answer removes it from the pending list.
    pub(crate) fn write_at(&self, data: &mut Data, place: &WritePlace) -> Option<Write> {
        match place {
            WritePlace::Here => Some(Write::new(self.here_conn()?, Arc::default())),
            WritePlace::Waiting(_) => None,
            WritePlace::Paired {
                fingerprint,
                number,
            } => self.write_to_computer(data, fingerprint, *number, &Arc::default()),
        }
    }

    /// The write over `computer`'s own link, while its computer link
    /// generation is still `generation`: the link an operation's starting
    /// computer was captured on. `cancel` stops it, and so does the link's
    /// replacement, before it is sent.
    pub(crate) fn write_to_computer(
        &self,
        data: &mut Data,
        computer: &str,
        generation: u64,
        cancel: &Arc<CancelWrite>,
    ) -> Option<Write> {
        let binding = data
            .computer_bindings
            .get(computer)
            .filter(|binding| binding.number == generation)?;
        let conn = paired_conn(data, binding)?;
        let writes = data
            .computer_lists
            .writes
            .entry(computer.to_owned())
            .or_default();
        writes.retain(|write| write.strong_count() > 0);
        writes.push(Arc::downgrade(cancel));
        Some(Write::new(conn, cancel.clone()))
    }

    /// Follows the asks of every paired computer whose link is ready, over
    /// that link, once the links have changed. A link replaced closes the
    /// watch over the old one and stops its writes; a computer no longer
    /// paired takes its asks with it.
    pub(crate) fn follow_computers(&self, data: &mut Data) {
        let revision = data.links.revision();
        if data.computer_lists.seen == Some(revision) {
            return;
        }
        data.computer_lists.seen = Some(revision);
        let ready: Vec<(String, Arc<dyn PairedLink>)> = data
            .links
            .ready_computers()
            .into_iter()
            .filter_map(|computer| match data.links.link_for(&computer) {
                LinkAnswer::Ready(link) => Some((computer, link)),
                LinkAnswer::NoLink | LinkAnswer::NotYet => None,
            })
            .collect();
        let mut changes = Vec::new();
        Shown::apply(
            &mut data.computer_bindings,
            |held: &mut ComputerBindings| {
                changes = held.resolve(ready);
                !changes.is_empty()
            },
        );
        for change in changes {
            data.stop_media_approvals(Some(&change.fingerprint));
            let lists = &mut data.computer_lists;
            if let Some(watch) = lists.watches.remove(&change.fingerprint) {
                watch.abort();
            }
            if let Some(watch) = lists.approval_watches.remove(&change.fingerprint) {
                watch.abort();
            }
            if let Some((_, watches)) = lists.artifact_watches.remove(&change.fingerprint) {
                watches.iter().for_each(AbortHandle::abort);
            }
            // What was read over the old link is dropped when it lands, so
            // its reads stop and give up their turns.
            for read in lists
                .place_reads
                .remove(&change.fingerprint)
                .unwrap_or_default()
                .into_values()
            {
                read.abort();
            }
            if Shown::peek(&data.remote_artifacts).contains_key(&change.fingerprint) {
                Shown::quiet(&mut data.remote_artifacts)
                    .get_mut(&change.fingerprint)
                    .expect("held")
                    .place_demand(&HashSet::new());
            }
            let lists = &mut data.computer_lists;
            for write in lists.writes.remove(&change.fingerprint).unwrap_or_default() {
                if let Some(write) = write.upgrade() {
                    write.cancel();
                }
            }
            let Some(number) = change.new else {
                continue;
            };
            data.links_opened += 1;
            // A new link to a computer reads its artifacts again. What was
            // read stays in sight until that answers or the computer is
            // unpaired.
            if let Some(held) =
                Shown::quiet(&mut data.remote_artifacts).get_mut(&change.fingerprint)
            {
                held.relink();
            }
            let Some(conn) = data
                .computer_bindings
                .get(&change.fingerprint)
                .and_then(|binding| paired_conn(data, binding))
            else {
                continue;
            };
            let watch = self.follow_asks_there(conn.clone(), change.fingerprint.clone(), number);
            data.computer_lists
                .watches
                .insert(change.fingerprint.clone(), watch);
            Shown::apply(&mut data.approvals, |held| {
                held.link_opened(&change.fingerprint)
            });
            let watch = self.follow_approvals_there(conn, number);
            data.computer_lists
                .approval_watches
                .insert(change.fingerprint, watch);
        }
        let paired: HashSet<String> = data.links.paired_computers();
        if data
            .asks
            .computers()
            .any(|computer| !paired.contains(computer))
        {
            Shown::apply(&mut data.asks, |held| {
                held.keep_computers(|computer| paired.contains(computer))
            });
        }
        if data
            .approvals
            .computers()
            .any(|computer| !paired.contains(computer))
        {
            Shown::apply(&mut data.approvals, |held| {
                held.keep_computers(|computer| paired.contains(computer))
            });
        }
        if Shown::peek(&data.remote_artifacts)
            .keys()
            .any(|computer| !paired.contains(computer))
        {
            Shown::apply(&mut data.remote_artifacts, |held| {
                held.retain(|computer, _| paired.contains(computer));
                true
            });
        }
    }

    /// Follows the asks waiting on the person on the computer `conn`
    /// reaches, as binding `number` of that computer.
    fn follow_asks_there(&self, conn: Conn, computer: String, number: u64) -> AbortHandle {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = self
            .runtime
            .spawn(snapshot::follow(conn, asks::source(), tx));
        let out = self.out.clone();
        // Ends when the watch's task does, which drops its sender.
        self.runtime.spawn(async move {
            while let Some(update) = rx.recv().await {
                let computer = computer.clone();
                if !out.change(move |data| data.apply_asks_there(&computer, number, update)) {
                    return;
                }
            }
        });
        task.abort_handle()
    }

    /// Follows the approval cards waiting on the person on the computer
    /// `conn` reaches, as binding `number` of that computer, the way a
    /// paired phone follows them there.
    fn follow_approvals_there(&self, conn: Conn, number: u64) -> AbortHandle {
        let deliver = ApprovalWatch::new(&conn, number).delivery(self.out.clone());
        self.runtime
            .spawn(consent::watch_on(conn, self.received.clone(), deliver))
            .abort_handle()
    }
}

/// Whether something of a chat's entry sends artifact `id` or links to it.
fn names(value: &Value, id: &str) -> bool {
    match value {
        Value::String(text) => text.contains(id),
        Value::Array(values) => values.iter().any(|value| names(value, id)),
        Value::Object(members) => members.values().any(|value| names(value, id)),
        _ => false,
    }
}

impl Data {
    /// The paired computer that listed artifact or review `id`, when no list
    /// of this computer's holds it: what reads it goes there. An id two
    /// computers list is this computer's, or else the first computer's by
    /// fingerprint, as the lists show it once. An id that no list holds, but a
    /// shown quick session names, is read from that session's computer.
    pub(crate) fn artifact_computer(&self, id: &str) -> Option<&str> {
        let holds = |held: &Artifacts| {
            held.by_agent
                .values()
                .any(|listing| listing.rows.iter().any(|row| row.names(id)))
        };
        if holds(&self.artifacts) {
            return None;
        }
        self.remote_artifacts
            .iter()
            .find(|(_, held)| holds(held))
            .map(|(computer, _)| computer.as_str())
            .or_else(|| self.quick_artifact_computer(id))
    }

    /// The paired computer whose quick session, shown in some window, names
    /// artifact `id`. No list says where a quick session's artifacts are: its
    /// own chat alone does.
    fn quick_artifact_computer(&self, id: &str) -> Option<&str> {
        let mut shown = self.quick_sessions.chats.shown();
        let chat = shown.find(|chat| {
            let held = self.held_chat_list(&chat.listed());
            let runs = held.map(|follow| follow.held().runs(View::Full));
            let mut entries = runs.iter().flatten().flat_map(|run| &run.entries);
            entries.any(|entry| entry.content.values().any(|value| names(value, id)))
        })?;
        let mut paired = self.links.paired_entries().into_iter();
        paired
            .find(|paired| paired.box_id == Some(chat.computer()))
            .map(|paired| paired.fingerprint)
    }

    /// The paired computer that keeps ask `id` and its files: the one that lists it
    /// as waiting on the person, or while another Fonso has it, or had it when it
    /// ended, the one it was read from. None for this computer.
    pub(crate) fn ask_computer(&self, id: &str) -> Option<&str> {
        match self.asks.computer_of(id) {
            Some(computer) => computer,
            None => self.ask_calls.apart(id).flatten(),
        }
    }

    /// Whether another Fonso has ask `id` instead of the person, or had it when it
    /// ended.
    pub(crate) fn ask_is_apart(&self, id: &str) -> bool {
        self.ask_calls.apart(id).is_some() && self.asks.computer_of(id).is_none()
    }

    /// The paired computer a stored file at `address` is read from: an
    /// ask's attachment from the ask's, an artifact from the one that
    /// listed it. None for this computer.
    pub(crate) fn address_computer(&self, address: &Address) -> Option<&str> {
        match address {
            Address::Artifact(id) => self.artifact_computer(id),
            Address::Attachment { ask, .. } | Address::AskArtifact { ask, .. } => {
                self.ask_computer(ask)
            }
        }
    }

    /// The paired computer the reader reads `document` from, as
    /// [`Self::address_computer`] says for a stored file. None for this
    /// computer, and for anything not stored there.
    pub(crate) fn document_computer(&self, document: &Document) -> Option<&str> {
        match document {
            Document::Artifact { id } => self.artifact_computer(id),
            Document::Changes { media } => self.artifact_computer(media.artifact.as_deref()?),
            Document::Attachment { ask, .. } => self.ask_computer(ask),
            Document::File { .. }
            | Document::Elsewhere { .. }
            | Document::ChatFile { .. }
            | Document::Held { .. } => None,
        }
    }

    /// Takes a paired computer's read of list `key`, made under binding
    /// `number`: dropped when that binding was replaced.
    fn apply_artifacts_there(
        &mut self,
        computer: &str,
        number: u64,
        key: &str,
        fresh: bool,
        result: Result<artifacts::Page, String>,
    ) {
        if !self.computer_bindings.is_current(computer, number) {
            return;
        }
        let waiting: Vec<String> = self
            .asks
            .waiting()
            .iter()
            .map(|pending| pending.ask.id.clone())
            .collect();
        Shown::apply(&mut self.remote_artifacts, |held| {
            held.entry(computer.to_owned())
                .or_default()
                .apply_page(key, fresh, result, &waiting)
        });
    }

    /// Takes what read `ticket` of the Artifacts place's list `key` answered
    /// on paired computer `computer` under binding `number`, `fresh` when it
    /// read from the first page. Dropped when the binding was replaced: what
    /// an old link answered must not end the turn of the new one's read.
    /// Dropped too when the list left sight after the read began, even if it
    /// has come back and been asked again since. Says whether it was taken.
    pub(crate) fn take_place_read_there(
        &mut self,
        computer: &str,
        number: u64,
        key: &str,
        (ticket, fresh): (u64, bool),
        result: Result<artifacts::Page, String>,
    ) -> bool {
        if !self.computer_bindings.is_current(computer, number) {
            return false;
        }
        let current = Shown::quiet(&mut self.remote_artifacts)
            .get_mut(computer)
            .is_some_and(|held| held.place_finish(key, ticket));
        if current {
            self.apply_artifacts_there(computer, number, key, fresh, result);
        }
        current
    }
}

impl Live {
    /// The connection a stored file or a review listed by `computer` is
    /// read through: this computer's own connection, or that paired
    /// computer's link. None while there is none.
    pub(crate) fn files_conn(&self, data: &Data, computer: Option<&str>) -> Option<Conn> {
        match computer {
            None => self.document_consumer().map(Conn::Here),
            Some(computer) => paired_conn(data, data.computer_bindings.get(computer)?),
        }
    }

    /// The write a review round goes out as, to `computer`: none for this
    /// computer. Stopped if that computer's link is replaced first.
    pub(crate) fn files_write(&self, data: &mut Data, computer: Option<&str>) -> Option<Write> {
        let conn = self.files_conn(data, computer)?;
        let cancel = Arc::<CancelWrite>::default();
        if let Some(computer) = computer {
            let writes = data
                .computer_lists
                .writes
                .entry(computer.to_owned())
                .or_default();
            writes.retain(|write| write.strong_count() > 0);
            writes.push(Arc::downgrade(&cancel));
        }
        Some(Write::new(conn, cancel))
    }

    /// Reads each artifact list in sight, `keys`, from every paired
    /// computer whose link is ready, beside this computer's own reads, and
    /// the next page where `more` asks for it. The Artifacts place's lists
    /// take turns on each computer as they do on this one, no more than
    /// [`artifacts::MAX_READS`] at once; an Alfonso's own list is read
    /// whenever it is due. Each computer's two watches stay open while any
    /// list is in sight.
    pub(crate) fn read_artifacts_there(
        &self,
        data: &mut Data,
        keys: &HashSet<String>,
        more: &HashSet<String>,
    ) {
        let computers: Vec<(String, u64, Conn)> = data
            .computer_bindings
            .iter()
            .filter_map(|(computer, binding)| {
                Some((
                    computer.to_owned(),
                    binding.number,
                    paired_conn(data, binding)?,
                ))
            })
            .collect();
        self.watch_artifacts_there(data, &computers, !keys.is_empty());
        let (places, agents): (HashSet<String>, HashSet<String>) =
            keys.iter().cloned().partition(|key| is_place(key));
        for (computer, number, conn) in computers {
            self.read_places_there(data, (&computer, number, &conn), &places, more);
            for key in &agents {
                let held = Shown::peek(&data.remote_artifacts).get(&computer);
                let fetch = held.and_then(|held| held.read_request(key));
                let Some(fetch) = held.map_or(Some(Fetch::Fresh(1)), |_| fetch) else {
                    continue;
                };
                Shown::quiet(&mut data.remote_artifacts)
                    .entry(computer.clone())
                    .or_default()
                    .begin(key, &fetch);
                // Core measures from the start of the read; if it hasn't
                // answered by then, the answer itself wakes the window.
                self.wake_in(REREAD);
                let fresh = matches!(fetch, Fetch::Fresh(_));
                let (out, conn, computer, key) = (
                    self.out.clone(),
                    conn.clone(),
                    computer.clone(),
                    key.clone(),
                );
                self.runtime.spawn(async move {
                    let result = artifacts::fetch_list_there(&conn, &key, fetch).await;
                    out.change(move |data| {
                        data.apply_artifacts_there(&computer, number, &key, fresh, result);
                    });
                });
            }
        }
    }

    /// Reads the Artifacts place's lists in sight, `places`, from the paired
    /// `computer` reached through `conn` as binding `number`: each read that
    /// can take a turn now, the next pages asked for first. The reads of
    /// lists that left sight are stopped.
    fn read_places_there(
        &self,
        data: &mut Data,
        (computer, number, conn): (&str, u64, &Conn),
        places: &HashSet<String>,
        more: &HashSet<String>,
    ) {
        if places.is_empty() && !Shown::peek(&data.remote_artifacts).contains_key(computer) {
            return;
        }
        // The turns are bookkeeping no draw reads; a read's listing shows
        // only once it answers.
        let held = Shown::quiet(&mut data.remote_artifacts)
            .entry(computer.to_owned())
            .or_default();
        let gone = held.place_demand(places);
        held.place_more(more);
        let starts = held.place_starts();
        let running = data
            .computer_lists
            .place_reads
            .entry(computer.to_owned())
            .or_default();
        for ticket in gone {
            if let Some(read) = running.remove(&ticket) {
                read.abort();
            }
        }
        running.retain(|_, read| !read.is_finished());
        if !starts.is_empty() {
            // Core measures from the start of the read; if it hasn't
            // answered by then, the answer itself wakes the window.
            self.wake_in(REREAD);
        }
        for Start { key, ticket, fetch } in starts {
            let fresh = matches!(fetch, Fetch::Fresh(_));
            let (out, conn, computer) = (self.out.clone(), conn.clone(), computer.to_owned());
            let read = self.runtime.spawn(async move {
                let result = artifacts::fetch_list_there(&conn, &key, fetch).await;
                out.change(move |data| {
                    data.take_place_read_there(&computer, number, &key, (ticket, fresh), result);
                });
            });
            running.insert(ticket, read.abort_handle());
        }
    }

    /// Opens each computer's artifact and review watches while `shown`, and
    /// closes them when nothing is: a notice from either reads every list
    /// held from that computer again.
    fn watch_artifacts_there(
        &self,
        data: &mut Data,
        computers: &[(String, u64, Conn)],
        shown: bool,
    ) {
        let watches = &mut data.computer_lists.artifact_watches;
        watches.retain(|computer, (number, held)| {
            let keep = shown
                && computers
                    .iter()
                    .any(|(listed, current, _)| listed == computer && current == number);
            if !keep {
                held.iter().for_each(AbortHandle::abort);
            }
            keep
        });
        if !shown {
            return;
        }
        for (computer, number, conn) in computers {
            if watches.contains_key(computer) {
                continue;
            }
            let held = [
                Op::CoreArtifactListForUserWatch,
                Op::CoreReviewListForUserWatch,
            ]
            .map(|op| {
                let (out, conn, computer, number) =
                    (self.out.clone(), conn.clone(), computer.clone(), *number);
                self.runtime
                    .spawn(follow_changes(conn, op, move || {
                        let computer = computer.clone();
                        out.change(move |data| {
                            if data.computer_bindings.is_current(&computer, number)
                                && Shown::peek(&data.remote_artifacts).contains_key(&computer)
                            {
                                Shown::quiet(&mut data.remote_artifacts)
                                    .get_mut(&computer)
                                    .expect("held")
                                    .read_again();
                            }
                        })
                    }))
                    .abort_handle()
            });
            watches.insert(computer.clone(), (*number, held));
        }
    }
}

/// Follows watch `op` over `conn`, everything the person may see on that
/// computer, and calls `changed` for each notice, until `changed` says the
/// window is gone. A watch that ends opens again after a growing wait.
async fn follow_changes(conn: Conn, op: Op, changed: impl Fn() -> bool) {
    let mut delay = Duration::from_secs(1);
    loop {
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        if let Ok(mut watch) = conn
            .watch(op, &Scope::default().params(None), options)
            .await
        {
            while watch.next().await.is_some() {
                delay = Duration::from_secs(1);
                if !changed() {
                    return;
                }
            }
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod paired_hire_listing {
    use super::*;
    use crate::dialog::{hire::scenes::sample, one_holder::By};
    use crate::panes::ask_dialog::{self, proposal};
    use crate::state::App;

    const COMPUTER: &str = "the-issuer";

    #[test]
    fn only_a_full_listing_confirms_the_current_link_even_when_its_rows_are_identical() {
        let mut s = App::with_config(Default::default(), None, false);
        let which = s.windows.first_id();
        let (rows, _) = asks::pending(
            &serde_json::to_vec(&sample("ask-list-open-proposals")["reply"]).unwrap(),
        )
        .unwrap();
        let id = rows[0].ask.id.clone();
        s.model.asks.push(rows[0].ask.clone());
        let full = || snapshot::Update::All {
            rows: rows.clone(),
            at: None,
        };
        let bind = |s: &mut App| {
            s.data.scene_paired(COMPUTER);
            s.data.computer_bindings.get(COMPUTER).unwrap().number
        };

        let old = bind(&mut s);
        s.data.apply_asks_there(COMPUTER, old, full());
        assert!(ask_dialog::open(&mut s, By::Itself(which), &id));
        // A valid opening also starts reads for the proposal's project and
        // persona. A redraw alone cannot tell us whether the link is current.
        assert!(proposal::proposal_poll(&mut s, which));
        assert!(
            proposal::review_for_test(&s, which).is_some(),
            "a full listing confirms the opening's link"
        );
        assert!(!proposal::proposal_poll(&mut s, which));
        s.close_dialog(which);

        let current = bind(&mut s);
        assert_ne!(old, current);
        s.data.apply_asks_there(COMPUTER, old, full());
        s.data.apply_asks_there(
            COMPUTER,
            current,
            snapshot::Update::Changes {
                at: snapshot::Point {
                    incarnation: "watch".into(),
                    seq: 1,
                },
                changed: Vec::new(),
                removed: Vec::new(),
                ids: None,
            },
        );
        assert!(ask_dialog::open(&mut s, By::Itself(which), &id));
        assert!(proposal::proposal_poll(&mut s, which));
        assert!(
            proposal::review_for_test(&s, which).is_none(),
            "an old full listing and a current delta do not confirm a new link"
        );
        assert!(!proposal::proposal_poll(&mut s, which));
        s.close_dialog(which);

        let same_since = Shown::version(&s.data.asks);
        s.data.apply_asks_there(COMPUTER, current, full());
        assert_eq!(Shown::version(&s.data.asks), same_since);
        assert!(ask_dialog::open(&mut s, By::Itself(which), &id));
        assert!(proposal::proposal_poll(&mut s, which));
        assert!(
            proposal::review_for_test(&s, which).is_some(),
            "an identical full listing confirms the current link"
        );
        assert!(!proposal::proposal_poll(&mut s, which));
    }
}
