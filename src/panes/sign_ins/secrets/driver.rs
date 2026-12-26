use std::time::Instant;

use alfonso_core::sign_ins::{
    secrets::{
        self as rules,
        fleet::{self as words, Revoke},
    },
    state::{Input, WriteBody},
};
use alfonso_core::wire::{
    self, Request,
    secrets::{self, Entry, Failure, PutRequest},
    vault_cards::ApprovalRequest,
};
use rune::Tx;
use subc_client_rs::{CallError, CallOptions};
use tokio::sync::mpsc;

use super::{Question, fleet, form};
use crate::state::WindowId;
use crate::{shown::Shown, state::App};

pub(super) enum Call {
    Plain(Request),
    Put(PutRequest),
}

pub(super) enum Purpose {
    Home,
    List,
    Store,
    Revoke(Option<Revoke>),
    Preview {
        entry: Entry,
        /// The window the Delete press was made in.
        window: WindowId,
    },
    Commit {
        entry: Entry,
        approval: ApprovalRequest,
        /// The window the press that confirmed the delete was made in.
        window: WindowId,
    },
    Flow(secrets::Flow),
    /// Keeping one value of a secret whose computers disagree.
    Resolve,
    /// Keeping the secret `name` on this computer alone, or letting it sync
    /// again.
    Mark {
        name: String,
    },
}

impl Purpose {
    /// Whether the vault may ask the person at this computer before it
    /// answers: to delete a secret, and to keep a synced one here alone or
    /// let it sync again.
    fn asks_person(&self) -> bool {
        matches!(self, Self::Commit { .. } | Self::Mark { .. })
    }

    /// What the page says of a write that got no answer, so that nobody knows
    /// whether it was done; none for a read.
    fn doubt(&self) -> Option<Doubt> {
        let unanswered = || rules::refusal(&Failure::Unanswered);
        Some(match self {
            Self::Store => Doubt::Page(rules::STORE_UNANSWERED.into()),
            Self::Commit { entry, .. } => Doubt::Page(rules::delete_unanswered(&entry.name)),
            Self::Mark { name } => Doubt::Row(name.clone(), unanswered()),
            Self::Revoke(_) | Self::Preview { .. } | Self::Resolve => {
                Doubt::Page(unanswered().into())
            }
            Self::Home | Self::List | Self::Flow(_) => return None,
        })
    }

    pub(super) fn options(&self) -> CallOptions {
        if self.asks_person() {
            wire::confirmation_options()
        } else {
            wire::call_options()
        }
    }
}

/// The sentence about a write whose end nobody knows, and where it stands: on
/// the page, or under the row of the secret with this name.
enum Doubt {
    Page(String),
    Row(String, &'static str),
}

type Reply = Result<Vec<u8>, Failure>;
type Inbox = (
    mpsc::UnboundedSender<(Purpose, Reply)>,
    mpsc::UnboundedReceiver<(Purpose, Reply)>,
);

#[derive(Default)]
pub(super) struct Driver {
    /// The connection the page was read over, by its number.
    pub(super) epoch: Option<u64>,
    inbox: Option<Inbox>,
    was_active: bool,
    pub(super) reading: bool,
    /// A delete refused because the person's computers hold different
    /// values of the secret: its name, and the window the press was made
    /// in. The chooser of its values opens there once the list read after
    /// the refusal shows them.
    choose: Option<(String, WindowId)>,
    /// What to say of the newest write if its connection goes: from its press
    /// until its end is known.
    doubt: Option<Doubt>,
    /// When the list is read again because its last answer said that this
    /// computer is still catching up with the others, and how many answers
    /// in a row said so.
    look_at: Option<Instant>,
    looks: u32,
    #[cfg(test)]
    pub(super) run: Option<fn(&mut App, Call, Purpose, &mut Tx)>,
    #[cfg(test)]
    pub(super) test_now: Option<i64>,
}

impl Driver {
    pub(super) fn is_open(&self) -> bool {
        self.epoch.is_some()
    }

    /// The person closed the form whose save may or may not have gone
    /// through, which it said itself.
    pub(super) fn forget_doubt(&mut self) {
        self.doubt = None;
    }
}

impl super::Page {
    /// The connection this page was read over is gone, and with it whatever
    /// answer was still to come. A write that never got one is named in place
    /// of the line that stood here, which spoke of something earlier.
    fn connection_lost(&mut self) {
        self.notice = None;
        match self.driver.doubt.take() {
            Some(Doubt::Page(words)) => self.notice = Some(words),
            Some(Doubt::Row(name, words)) => self.mark_refused = Some((name, words.into())),
            None => {}
        }
    }

    /// The write for `purpose` goes out: the line about an earlier one goes.
    fn write_begins(&mut self, purpose: &Purpose) {
        self.busy = true;
        self.asks_person = purpose.asks_person();
        self.notice = None;
        self.driver.doubt = purpose.doubt();
    }
}

pub(in super::super) fn poll(s: &mut App, showing: bool, tx: &mut Tx) -> bool {
    let page = &Shown::peek(&s.panes.sign_ins).secrets;
    if !showing && (page.driver.is_open() || page.notice.is_some()) {
        super::leave(s);
        return true;
    }
    if !showing || !page.selected || page.preview.is_some() {
        return false;
    }
    let mut changed = false;
    // The page's add form forgets its typed values once no window showing
    // the place is active; another window's frame says nothing of that.
    let active = super::super::windows_showing(s)
        .into_iter()
        .any(|window| *s.windows.get(window).window_active);
    let came_forward = active && !page.driver.was_active;
    if active != page.driver.was_active {
        let held = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
        held.driver.was_active = active;
        if !active && held.add.is_some() && !held.busy {
            let page = &mut s.panes.sign_ins.secrets;
            if let Some(add) = &mut page.add {
                add.clear_values();
            }
            page.question = None;
            changed = true;
        }
    }
    let epoch = super::super::route::consumer(s).map(|(_, epoch)| epoch);
    if Shown::peek(&s.panes.sign_ins).secrets.driver.epoch != epoch {
        let page = &mut s.panes.sign_ins.secrets;
        // Not when a connection comes after a while with none: what was lost
        // with the last one still stands to be read.
        if page.driver.is_open() {
            page.connection_lost();
        }
        page.driver.inbox = None;
        page.driver.epoch = epoch;
        page.driver.reading = false;
        page.driver.choose = None;
        page.book = Default::default();
        page.busy = false;
        page.add = None;
        page.question = None;
        if epoch.is_some() {
            refresh(s, tx);
        }
        changed = true;
    }
    while let Some((purpose, reply)) = Shown::quiet(&mut s.panes.sign_ins)
        .secrets
        .driver
        .inbox
        .as_mut()
        .and_then(|(_, inbox)| inbox.try_recv().ok())
    {
        receive(s, purpose, reply, tx);
        changed = true;
    }
    changed | look_again(s, came_forward, tx)
}

/// Reads the list again where nothing else would: once this computer may have
/// caught up with the others, and when a window that shows the page comes
/// forward, since the vault reports no change of its secrets to an open page.
fn look_again(s: &mut App, came_forward: bool, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    let due = page.driver.look_at.is_some_and(|at| at <= now);
    if !(due || came_forward) || page.driver.reading || page.busy {
        return false;
    }
    match page.book.home {
        rules::HomeState::Local(_) => {
            page.driver.look_at = None;
            read_list(s, tx);
        }
        rules::HomeState::Failed(_) => refresh(s, tx),
        _ => return false,
    }
    true
}

/// Plans the next read of a list that says this computer is still catching
/// up with the person's other computers, further away each time it says so.
fn plan_look(s: &mut App) {
    let now = crate::gate::now(s);
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    page.driver.look_at = None;
    if !page.book.catching_up() {
        page.driver.looks = 0;
        return;
    }
    page.driver.looks += 1;
    let wait = wire::retry_wait(page.driver.looks);
    page.driver.look_at = Some(now + wait);
    if let Some(live) = s.live.as_ref() {
        live.wake_in(wait);
    }
}

pub(super) fn refresh(s: &mut App, tx: &mut Tx) {
    if !s.panes.sign_ins.secrets.driver.reading {
        send(s, Call::Plain(secrets::home_request()), Purpose::Home, tx);
    }
}

pub(super) fn receive(s: &mut App, purpose: Purpose, reply: Reply, tx: &mut Tx) {
    let page = &mut s.panes.sign_ins.secrets;
    // An answer ends the doubt. A call that lost its connection can say so
    // just before the page sees the connection go.
    if purpose.doubt().is_some() && !matches!(reply, Err(Failure::Unanswered)) {
        page.driver.doubt = None;
    }
    match purpose {
        Purpose::Home => {
            page.driver.reading = false;
            page.book
                .set_home(reply.and_then(|body| secrets::decode_home(&body)));
            if page.book.local().is_some() {
                read_list(s, tx);
            }
        }
        Purpose::List => {
            page.driver.reading = false;
            page.book
                .set_list(reply.and_then(|body| secrets::decode_list(&body)));
            let choose = page.driver.choose.take();
            plan_look(s);
            if let Some((name, window)) = choose {
                choose_version(s, &name, window);
            }
        }
        Purpose::Mark { name } => {
            page.busy = false;
            use alfonso_core::sign_ins::this_computer_only::{self as mark, Reply};
            let refused = match &reply {
                Ok(body) => match mark::decode_reply(body) {
                    Reply::Set(_) => None,
                    Reply::Refused(code) => Some(mark::refusal(&code).map_or_else(
                        || {
                            rules::refusal(&Failure::Refused {
                                code: code.clone(),
                                remedy_member: None,
                                key_unusable: None,
                            })
                        },
                        |words| words,
                    )),
                    Reply::Unreadable => Some(rules::refusal(&Failure::Unreadable)),
                },
                Err(error) => Some(rules::refusal(error)),
            };
            page.mark_refused = refused.map(|words| (name, words.into()));
            // Whatever the answer, the list is read once again: it shows
            // the mark as the vault holds it. Nothing is sent again.
            if !reply.is_err_and(|error| page.book.change_home(&error)) {
                read_list(s, tx);
            }
        }
        Purpose::Store => {
            page.busy = false;
            match reply.and_then(|body| secrets::decode_put(&body)) {
                Ok(()) => {
                    page.add = None;
                    crate::ui::focus(tx, super::draw::ADD_KEY);
                    read_list(s, tx);
                }
                // The vault may have kept it all the same: the list, read
                // again, is what says so.
                Err(Failure::Unanswered | Failure::Unreadable) => {
                    if let Some(add) = &mut page.add {
                        add.refused(rules::STORE_UNANSWERED.into());
                    }
                    read_list(s, tx);
                }
                Err(error) => {
                    if page.book.change_home(&error) {
                        page.add = None;
                    } else if let Some(add) = &mut page.add {
                        let unusable =
                            add.service_key() && error.code() == Some("secret_key_unusable");
                        let refusal = rules::put_refusal(add.kind, &error);
                        // An unusable-key refusal says what to type next on its
                        // own. Nothing was stored and the name is still free:
                        // the field takes the keyboard and a corrected key can
                        // go under the same name on the next Save.
                        let words = if unusable {
                            refusal.into_owned()
                        } else {
                            format!(
                                "{refusal} The secret was cleared from this screen, so type it again to store it."
                            )
                        };
                        add.refused(words);
                        crate::ui::focus(tx, form::VALUE);
                    }
                }
            }
        }
        Purpose::Revoke(revoke) => {
            let elsewhere = revoke
                .as_ref()
                .and_then(|revoke| fleet::elsewhere(s, revoke));
            let page = &mut s.panes.sign_ins.secrets;
            page.busy = false;
            let reply = reply.and_then(|body| secrets::decode_revoke(&body));
            page.notice = Some(match reply {
                Ok(secrets::Revoked::Now) => {
                    if let Some(revoke) = &revoke {
                        page.book.took_revoke(revoke);
                    }
                    words::revoked(elsewhere.as_deref())
                }
                Ok(secrets::Revoked::AlreadyEnded) => "That grant had already ended.".into(),
                Err(ref error) => rules::refusal(error).into(),
            });
            if !reply.is_err_and(|error| page.book.change_home(&error)) {
                read_list(s, tx);
            }
        }
        Purpose::Preview { entry, window } => {
            page.busy = false;
            if let Some(home) = page.book.local() {
                match reply.and_then(|body| DeleteStatement::decode(&body, &entry, home)) {
                    Ok(statement) => {
                        page.question = Some(Question::Delete { entry, statement });
                        crate::ui::focus(tx, super::draw::CONFIRM);
                    }
                    Err(error) => {
                        page.book.change_home(&error);
                        match rules::delete_refused(&entry.name, &error, false) {
                            Some((words, next)) => {
                                page.notice = Some(words);
                                if next == rules::DeleteRefused::ChooseVersion {
                                    page.driver.choose = Some((entry.name, window));
                                }
                                // Read once, so a fresh Delete reviews
                                // what is there now, or the chooser shows
                                // the values the computers hold.
                                read_list(s, tx);
                            }
                            None => {
                                page.notice = Some(if error == Failure::Unreadable {
                                    "The computer’s delete request doesn’t match this secret, so nothing was deleted."
                                } else {
                                    rules::refusal(&error)
                                }.into());
                            }
                        }
                    }
                }
            }
        }
        Purpose::Commit {
            entry,
            approval,
            window,
        } => {
            page.busy = false;
            let result = reply.and_then(|body| secrets::decode_delete(&approval, &body));
            let refused = result
                .as_ref()
                .err()
                .and_then(|error| rules::delete_refused(&entry.name, error, true));
            page.notice = Some(match (&result, refused) {
                (Ok(()), _) => format!("Deleted {}.", entry.name),
                (_, Some((words, next))) => {
                    if next == rules::DeleteRefused::ChooseVersion {
                        page.driver.choose = Some((entry.name.clone(), window));
                    }
                    words
                }
                (Err(Failure::Unreadable | Failure::Unanswered), None) => {
                    rules::delete_unanswered(&entry.name)
                }
                (Err(error), None) => rules::refusal(error).into(),
            });
            // Whatever the answer, the list is read once again; a refused
            // delete is never sent again by itself.
            if !result.is_err_and(|error| page.book.change_home(&error)) {
                read_list(s, tx);
            }
        }
        Purpose::Resolve => {
            page.busy = false;
            let reply = reply.as_deref();
            // Kept, or refused because the values changed: the list is read
            // again. Nothing is sent again by itself.
            if page.book.resolve_reply(reply) {
                read_list(s, tx);
            }
        }
        Purpose::Flow(flow) => {
            page.driver.reading = false;
            let Ok((overview, _)) = reply.and_then(|body| {
                wire::flows::overview_reply(&body).map_err(|_| Failure::Unreadable)
            }) else {
                page.notice = Some("The flow could not be read. Try again.".into());
                return;
            };
            if !overview.flows.iter().any(|entry| {
                entry.id == flow.flow_id
                    && entry.version == Some(flow.version)
                    && entry.state != "removed"
            }) {
                let notice = format!(
                    "This flow isn’t installed on {} anymore.",
                    super::draw::computer(s)
                );
                s.panes.sign_ins.secrets.notice = Some(notice);
                return;
            }
            s.data.flows.lists.insert(None, Ok(overview));
            alfonso_core::panes::flows::change_scope(&mut s.data.flows, None);
            s.data.flows.tab = wire::flows::Tab::Flows;
            alfonso_core::panes::flows::pick(&mut s.data.flows, flow.flow_id);
            s.open_view_keyed(alfonso_core::panes::flows::LIST_TITLE, tx);
        }
    }
}

use alfonso_core::wire::secrets::DeleteStatement;

/// Opens the chooser of the secret `name`'s values over `window`, after a
/// delete was refused because the person's computers hold different
/// values. Only while that window still shows the Secrets tab, and only
/// when the list now shows the values; opening sends nothing.
fn choose_version(s: &mut App, name: &str, window: WindowId) {
    if !s.panes.sign_ins.secrets.selected || !super::super::windows_showing(s).contains(&window) {
        return;
    }
    super::super::versions::open_over(
        s,
        window,
        super::super::versions::Book::Secrets,
        super::detail::DELETE.into(),
        |s| s.panes.sign_ins.secrets.book.open_versions(name),
    );
}

fn read_list(s: &mut App, tx: &mut Tx) {
    send(s, Call::Plain(secrets::list_request()), Purpose::List, tx);
}

pub(super) fn has_transport(s: &App) -> bool {
    let page = &s.panes.sign_ins.secrets;
    #[cfg(test)]
    if page.driver.run.is_some() {
        return true;
    }
    page.driver.epoch.is_some()
        && page.driver.epoch == super::super::route::consumer(s).map(|(_, epoch)| epoch)
}

pub(super) fn control<T>(
    s: &mut App,
    key: &str,
    tx: &Tx,
    f: impl FnOnce(&mut super::Page, Input<'_>) -> T,
) -> Option<T> {
    if !tx.window_visible()
        || tx.key_repeat()
        || !has_transport(s)
        || s.panes.sign_ins.secrets.busy
        || s.panes.sign_ins.secrets.driver.reading
    {
        return None;
    }
    let press = super::super::actions::pressed(s, key, tx);
    let now = crate::gate::now(s);
    Some(f(
        &mut s.panes.sign_ins.secrets,
        Input {
            gate: &mut s.windows.get_mut(tx.window_key()).gate,
            press,
            now,
        },
    ))
}

pub(super) fn send(s: &mut App, request: Call, purpose: Purpose, tx: &mut Tx) {
    let write = !matches!(purpose, Purpose::List | Purpose::Home | Purpose::Flow(_));
    if write && s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    #[cfg(test)]
    if let Some(run) = Shown::peek(&s.panes.sign_ins).secrets.driver.run {
        if write {
            s.panes.sign_ins.secrets.write_begins(&purpose);
        } else {
            s.panes.sign_ins.secrets.driver.reading = true;
        }
        run(s, request, purpose, tx);
        return;
    }
    let Some((consumer, epoch)) = super::super::route::consumer(s) else {
        return;
    };
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let wake = live.poll_waker();
    let page = &mut s.panes.sign_ins.secrets;
    if page.driver.epoch != Some(epoch) {
        return;
    }
    if write {
        page.write_begins(&purpose);
    } else {
        page.driver.reading = true;
    }
    let options = purpose.options();
    let send = page
        .driver
        .inbox
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    live.launch(async move {
        let reply = match request {
            Call::Plain(request) => {
                super::super::route::request_with_reply_options(
                    &consumer,
                    epoch,
                    WriteBody::Plain(request),
                    options,
                )
                .await
            }
            Call::Put(put) => put_once(&consumer, epoch, put).await,
        }
        .map_err(|error| Failure::from_call(&error));
        if send.send((purpose, reply)).is_ok() {
            wake();
        }
    });
}

async fn put_once(
    consumer: &subc_client_rs::SubcConsumer,
    epoch: u64,
    (target, identity, body): PutRequest,
) -> Result<Vec<u8>, CallError> {
    use super::super::route::same_epoch;
    same_epoch(consumer, epoch)?;
    let options = wire::call_options();
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    same_epoch(consumer, epoch)?;
    // The transport takes its own Vec. Erase our copy before awaiting its reply.
    let send = consumer.request(&route, body.as_ref().to_vec(), options);
    drop(body);
    send.await
}
