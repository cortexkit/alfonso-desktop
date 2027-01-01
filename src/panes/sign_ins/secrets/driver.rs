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

use super::{Question, edit, fleet, form};
use crate::state::WindowId;
use crate::{shown::Shown, state::App};

pub(super) enum Call {
    Plain(Request),
    Put(PutRequest),
}

pub(super) enum Purpose {
    Home,
    List,
    FollowList,
    Store,
    Edit {
        opening: u64,
        window: WindowId,
    },
    Revoke(Option<Revoke>),
    RevokeReport(Box<words::ReportRow>),
    PreviewThere(Box<rules::there::Removal>, WindowId),
    CommitThere {
        subject: String,
        approval: ApprovalRequest,
    },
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
        matches!(
            self,
            Self::Commit { .. } | Self::CommitThere { .. } | Self::Edit { .. } | Self::Mark { .. }
        )
    }

    /// What the page says of a write that got no answer, so that nobody knows
    /// whether it was done; none for a read.
    fn doubt(&self) -> Option<Doubt> {
        let unanswered = || rules::refusal(&Failure::Unanswered);
        Some(match self {
            Self::Store => Doubt::Page(rules::STORE_UNANSWERED.into()),
            Self::RevokeReport(_) => Doubt::Page(super::reported::UNCONFIRMED.into()),
            Self::Commit { entry, .. } => Doubt::Page(rules::delete_unanswered(&entry.name)),
            Self::CommitThere { subject, .. } => Doubt::Page(rules::delete_unanswered(subject)),
            Self::PreviewThere(..) => {
                Doubt::Page("The vault didn’t answer. Nothing was deleted.".into())
            }
            Self::Mark { name } => Doubt::Row(name.clone(), unanswered()),
            Self::Revoke(_) | Self::Preview { .. } | Self::Resolve => {
                Doubt::Page(unanswered().into())
            }
            Self::Home | Self::List | Self::FollowList | Self::Edit { .. } | Self::Flow(_) => {
                return None;
            }
        })
    }

    pub(super) fn options(&self) -> CallOptions {
        if self.asks_person() {
            wire::operation_options(
                match self {
                    Self::Commit { approval, .. } | Self::CommitThere { approval, .. } => {
                        approval.op
                    }
                    _ => wire::Op::VaultOperator,
                },
                wire::call_options(),
                Some(true),
            )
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
enum Answer {
    Ordinary(Reply),
    Edited(secrets::edit::Reply),
}
type Inbox = (
    mpsc::UnboundedSender<(Purpose, Answer)>,
    mpsc::UnboundedReceiver<(Purpose, Answer)>,
);

#[derive(Default)]
pub(super) struct Driver {
    /// The connection the page was read over, by its number.
    pub(super) epoch: Option<u64>,
    inbox: Option<Inbox>,
    /// Whether a window showed the page at the last poll.
    pub(super) shown: bool,
    was_active: bool,
    minute: Option<i64>,
    pub(super) reading: bool,
    /// The read under way only looks again at what the page shows. The page's
    /// controls go on meanwhile: what they send names the versions shown, and
    /// the vault checks those.
    pub(super) quiet: bool,
    pub(super) retry: Option<Retry>,
    /// The list shown was read over this connection.
    pub(super) listed: bool,
    /// A delete refused because the person's computers hold different
    /// values of the secret: its name, and the window the press was made
    /// in. The chooser of its values opens there once the list read after
    /// the refusal shows them.
    choose: Option<(String, WindowId, bool)>,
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
    /// The connection a test says there is.
    #[cfg(test)]
    pub(super) test_link: Option<u64>,
}

const RETRY_WAKE: rune::WakeKey = rune::WakeKey::new(0x5345_4352_4554_5259);

/// A retry reads the home first, then its list. Keep the last refusal in
/// sight until both reads have answered, not just until the home is known.
pub(super) struct Retry {
    pub(super) home_failed: bool,
    pub(super) note: String,
    pub(super) waiting: crate::ui::action::Waiting,
}

impl Driver {
    /// Keep the warning across a disconnect until the person leaves the page
    /// or starts a new write. A list entry with the same name is not a receipt.
    fn write_result<T>(&mut self, result: Result<T, Failure>) -> Result<T, Failure> {
        if !matches!(&result, Err(error) if error.write_uncertain()) {
            self.doubt = None;
        }
        result
    }

    fn is_open(&self) -> bool {
        self.epoch.is_some()
    }

    /// Whether a read is under way that the page waits for.
    pub(super) fn is_reading(&self) -> bool {
        self.reading && !self.quiet
    }

    /// No window shows the page any more: the answers still to come belong to
    /// presses and looks of a page that is gone.
    pub(super) fn leave(&mut self) {
        self.answers_go();
        self.shown = false;
        self.was_active = false;
        self.doubt = None;
        self.look_at = None;
        self.looks = 0;
    }

    fn answers_go(&mut self) {
        self.inbox = None;
        self.reading = false;
        self.quiet = false;
        self.retry = None;
        self.choose = None;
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
        edit::disconnected(self);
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
    if page.preview.is_some() {
        return false;
    }
    let shown = showing && page.selected;
    let mut changed = false;
    if !shown && (page.driver.shown || page.notice.is_some()) {
        super::leave(s);
        changed = true;
    }
    let opened = shown && !Shown::peek(&s.panes.sign_ins).secrets.driver.shown;
    if opened {
        Shown::quiet(&mut s.panes.sign_ins).secrets.driver.shown = true;
    }
    let page = &Shown::peek(&s.panes.sign_ins).secrets;
    // The page's add form forgets its typed values once no window showing
    // the place is active; another window's frame says nothing of that.
    let active = shown
        && super::super::windows_showing(s)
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
    let epoch = link(s);
    if Shown::peek(&s.panes.sign_ins).secrets.driver.epoch != epoch {
        let page = &mut s.panes.sign_ins.secrets;
        // Not when a connection comes after a while with none: what was lost
        // with the last one still stands to be read.
        if page.driver.is_open() && shown {
            page.connection_lost();
        }
        page.driver.answers_go();
        page.driver.epoch = epoch;
        page.driver.listed = false;
        page.driver.looks = 0;
        page.driver.look_at = None;
        // The rows stay in sight. Until the list is read over the new
        // connection their controls send nothing.
        page.book.leave();
        page.busy = false;
        page.add = None;
        page.question = None;
        // Whether or not the page is in sight: the person who opens it finds
        // the list there instead of watching it being read.
        if epoch.is_some() && (shown || reads_early(s)) {
            refresh(s, tx);
        }
        changed = true;
    } else if opened && has_transport(s) {
        look(s, tx);
    }
    while let Some((purpose, reply)) = Shown::quiet(&mut s.panes.sign_ins)
        .secrets
        .driver
        .inbox
        .as_mut()
        .and_then(|(_, inbox)| inbox.try_recv().ok())
    {
        match (purpose, reply) {
            (Purpose::FollowList, Answer::Ordinary(reply)) => {
                changed |= followed(s, reply, tx);
                continue;
            }
            (Purpose::Edit { opening, window }, Answer::Edited(reply)) => {
                edit::answered(s, opening, window, reply, tx);
            }
            (purpose, Answer::Ordinary(reply)) => receive(s, purpose, reply, tx),
            _ => unreachable!("an edit answer only belongs to an edit"),
        }
        changed = true;
    }
    // A new list can supersede an open statement. A press also rechecks
    // the row, the connection and the declaring vault before it can send.
    if changed {
        super::there_delete::close_stale(s);
    }
    let changed = changed
        | retry_feedback(s, shown, tx)
        | edit::poll_feedback(s, shown, tx)
        | super::detail::poll_feedback(s, shown, tx)
        | super::reported::close_stale(s)
        | look_again(s, shown, came_forward && !opened, tx);
    follow(s, active, tx);
    changed
}

fn retry_feedback(s: &mut App, shown: bool, tx: &mut Tx) -> bool {
    let driver = &Shown::peek(&s.panes.sign_ins).secrets.driver;
    let Some(retry) = driver.retry.as_ref() else {
        tx.cancel_wake(RETRY_WAKE);
        return false;
    };
    if !shown || !driver.is_reading() {
        s.panes.sign_ins.secrets.driver.retry = None;
        tx.cancel_wake(RETRY_WAKE);
        return true;
    }
    let now = crate::gate::now(s);
    let next = retry.waiting.advance(now);
    next.wake(now, RETRY_WAKE, tx);
    if next == retry.waiting {
        return false;
    }
    if let Some(retry) = &mut s.panes.sign_ins.secrets.driver.retry {
        retry.waiting = next;
    }
    true
}

/// Looks again at what the page shows, while the page goes on.
fn look(s: &mut App, tx: &mut Tx) {
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    if page.driver.reading {
        return;
    }
    page.driver.quiet = page.driver.listed;
    send(s, Call::Plain(secrets::home_request()), Purpose::Home, tx);
}

/// Reads the list again where nothing else would: once this computer may have
/// caught up with the others, and when a window that shows the page comes
/// forward, since the vault reports no change of its secrets to an open page.
///
/// Out of sight only a list that couldn't be read is asked for again, as when
/// the vault starts after the app.
fn look_again(s: &mut App, shown: bool, came_forward: bool, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    let due = page.driver.look_at.is_some_and(|at| at <= now);
    if !(due || came_forward) || page.driver.reading || page.busy {
        return false;
    }
    match page.book.home {
        rules::HomeState::Local(_) if shown || page.book.list_error.is_some() => {
            page.driver.look_at = None;
            page.driver.quiet = page.driver.listed;
            send(s, Call::Plain(secrets::list_request()), Purpose::List, tx);
        }
        rules::HomeState::Failed(_) => {
            page.driver.look_at = None;
            refresh(s, tx);
        }
        _ => return false,
    }
    true
}

/// The vault doesn't send change notifications for saved keys. Only look at an open
/// key in the foreground, using the clock that already wakes the app.
fn follow(s: &mut App, active: bool, tx: &mut Tx) {
    let minute = s.model.now.div_euclid(60_000);
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    let previous = page.driver.minute.replace(minute);
    if previous.is_none_or(|previous| previous == minute)
        || !active
        || page.driver.reading
        || page.busy
        || !page.driver.listed
        || !page
            .opened
            .as_deref()
            .is_some_and(|name| page.book.entry(name).is_some())
        || !has_transport(s)
    {
        return;
    }
    Shown::quiet(&mut s.panes.sign_ins).secrets.driver.quiet = true;
    send(
        s,
        Call::Plain(secrets::list_request()),
        Purpose::FollowList,
        tx,
    );
}

fn followed(s: &mut App, reply: Reply, tx: &mut Tx) -> bool {
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    page.driver.reading = false;
    page.driver.quiet = false;
    let Ok(list) = reply.and_then(|body| secrets::decode_list(&body)) else {
        return false;
    };
    if page.book.shows_list(&list) {
        return false;
    }
    s.panes.sign_ins.secrets.book.set_list(Ok(list));
    edit::listed(s, true, tx);
    plan_look(s);
    true
}

/// The most a page out of sight asks for a list that can't be read.
const HIDDEN_LOOKS: u32 = 6;

/// Plans another try at a read that failed while nobody looks at the page.
fn plan_retry(s: &mut App) {
    let now = crate::gate::now(s);
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    if page.driver.shown || page.driver.looks >= HIDDEN_LOOKS {
        return;
    }
    page.driver.looks += 1;
    let wait = wire::retry_wait(page.driver.looks);
    page.driver.look_at = Some(now + wait);
    if let Some(live) = s.live.as_ref() {
        live.wake_in(wait);
    }
}

/// Plans the next read of a list that says this computer is still catching
/// up with the person's other computers, further away each time it says so.
fn plan_look(s: &mut App) {
    let now = crate::gate::now(s);
    let page = &mut Shown::quiet(&mut s.panes.sign_ins).secrets;
    page.driver.look_at = None;
    if page.book.list_error.is_some() {
        plan_retry(s);
        return;
    }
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
        s.panes.sign_ins.secrets.driver.quiet = false;
        send(s, Call::Plain(secrets::home_request()), Purpose::Home, tx);
    }
}

pub(super) fn retry(s: &mut App, tx: &mut Tx) {
    let page = &s.panes.sign_ins.secrets;
    let home_failed = matches!(page.book.home, rules::HomeState::Failed(_));
    let note = match &page.book.home {
        rules::HomeState::Failed(error) => rules::refusal(error).to_owned(),
        _ if page.book.list_error.is_some() => super::draw::list_refusal(s),
        _ => return,
    };
    if page.driver.reading {
        return;
    }
    refresh(s, tx);
    if s.panes.sign_ins.secrets.driver.is_reading() {
        let now = crate::gate::now(s);
        let waiting = crate::ui::action::Waiting::start(now);
        waiting.wake(now, RETRY_WAKE, tx);
        s.panes.sign_ins.secrets.driver.retry = Some(Retry {
            home_failed,
            note,
            waiting,
        });
    }
}

pub(super) fn receive(s: &mut App, purpose: Purpose, reply: Reply, tx: &mut Tx) {
    if matches!(purpose, Purpose::FollowList) {
        followed(s, reply, tx);
        return;
    }
    let page = &mut s.panes.sign_ins.secrets;
    // Save and Delete must decode the vault's inner result first.
    if !matches!(
        purpose,
        Purpose::Store | Purpose::Commit { .. } | Purpose::CommitThere { .. }
    ) && purpose.doubt().is_some()
        && !matches!(reply, Err(Failure::Unanswered))
    {
        page.driver.doubt = None;
    }
    match purpose {
        Purpose::Home => {
            page.driver.reading = false;
            page.book
                .set_home(reply.and_then(|body| secrets::decode_home(&body)));
            match page.book.home {
                // As quiet as the read of the computer was.
                rules::HomeState::Local(_) => {
                    send(s, Call::Plain(secrets::list_request()), Purpose::List, tx);
                }
                rules::HomeState::Failed(_) => {
                    page.driver.quiet = false;
                    plan_retry(s);
                }
                _ => page.driver.quiet = false,
            }
        }
        Purpose::List => {
            page.driver.reading = false;
            page.driver.quiet = false;
            let list = reply.and_then(|body| secrets::decode_list(&body));
            let read = list.is_ok();
            page.book.set_list(list);
            page.driver.listed = page.book.writable();
            let choose = page.driver.choose.take();
            edit::listed(s, read, tx);
            plan_look(s);
            if let Some((name, window, deleted)) = choose {
                choose_version(s, &name, window, deleted);
            }
        }
        Purpose::FollowList => unreachable!("background list replies are handled quietly"),
        Purpose::Edit { opening, window } => {
            let reply = reply.map_or(secrets::edit::Reply::Unanswered, |body| {
                secrets::edit::Reply::decode(&body)
            });
            edit::answered(s, opening, window, reply, tx);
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
            match page
                .driver
                .write_result(reply.and_then(|body| secrets::decode_put(&body)))
            {
                Ok(()) => {
                    page.add = None;
                    crate::ui::focus(tx, super::draw::ADD_KEY);
                    read_list(s, tx);
                }
                // The vault may have kept it all the same: the list, read
                // again, is what says so.
                Err(error) if error.write_uncertain() => {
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
        Purpose::RevokeReport(row) => {
            page.busy = false;
            let reply = reply.and_then(|body| secrets::decode_report_revoke(&body));
            page.notice = match &reply {
                Ok(secrets::ReportRemoval::Started) => {
                    page.book.took_report_revoke(&row.report);
                    None
                }
                // An absent report doesn't establish what the other computer permits.
                Ok(secrets::ReportRemoval::NotFound) => {
                    Some("The vault couldn’t find that permission. Review the latest list.".into())
                }
                Ok(secrets::ReportRemoval::Unavailable) => {
                    Some("Connected Devices is unavailable. Revocation didn’t start.".into())
                }
                Err(_) => Some(super::reported::UNCONFIRMED.into()),
            };
            if !reply.is_err_and(|error| page.book.change_home(&error)) {
                read_list(s, tx);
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
                Ok(secrets::Revoked::Now) => match &revoke {
                    Some(revoke) => {
                        page.book.took_revoke(revoke);
                        words::revoked(&revoke.grant.holder, elsewhere.as_deref())
                    }
                    None => words::REVOKED_FONSO.into(),
                },
                Ok(secrets::Revoked::AlreadyEnded) => "That grant had already ended.".into(),
                Err(ref error) => rules::refusal(error).into(),
            });
            if !reply.is_err_and(|error| page.book.change_home(&error)) {
                read_list(s, tx);
            }
        }
        Purpose::PreviewThere(removal, window) => {
            page.busy = false;
            super::there_delete::prepared(s, window, *removal, reply, tx);
        }
        Purpose::CommitThere { subject, approval } => {
            page.busy = false;
            let result = page
                .driver
                .write_result(reply.and_then(|body| secrets::decode_delete(&approval, &body)));
            page.notice = Some(match &result {
                Ok(()) => format!(
                    "Deleted the saved password {subject}. Other computers will remove the reviewed copies when they sync."
                ),
                Err(error) if error.write_uncertain() => rules::delete_unanswered(&subject),
                Err(error) => super::there_delete::failure(error).into(),
            });
            if !result.is_err_and(|error| page.book.change_home(&error)) {
                read_list(s, tx);
            }
        }
        Purpose::Preview { entry, window } => {
            page.busy = false;
            if let Some(home) = page.book.local() {
                match reply.and_then(|body| DeleteStatement::decode(&body, &entry, home)) {
                    Ok(statement) => {
                        page.question = Some(Question::Delete { entry, statement });
                        super::draw::show_question(s, tx);
                    }
                    Err(error) => {
                        page.book.change_home(&error);
                        match rules::delete_refused(&entry.name, &error, false) {
                            Some((words, next)) => {
                                page.notice = Some(words);
                                if next == rules::DeleteRefused::ChooseVersion {
                                    page.driver.choose = Some((entry.name, window, true));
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
            let result = page
                .driver
                .write_result(reply.and_then(|body| secrets::decode_delete(&approval, &body)));
            let refused = result
                .as_ref()
                .err()
                .and_then(|error| rules::delete_refused(&entry.name, error, true));
            page.notice = Some(match (&result, refused) {
                (Ok(()), _) => format!("Deleted {}.", entry.name),
                (_, Some((words, next))) => {
                    if next == rules::DeleteRefused::ChooseVersion {
                        page.driver.choose = Some((entry.name.clone(), window, true));
                    }
                    words
                }
                (Err(error), None) if error.write_uncertain() => {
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
                page.notice = Some("The automation could not be read. Try again.".into());
                return;
            };
            if !overview.flows.iter().any(|entry| {
                entry.id == flow.flow_id
                    && entry.version == Some(flow.version)
                    && entry.state != "removed"
            }) {
                let notice = format!(
                    "This automation isn’t installed on {} anymore.",
                    super::draw::computer(s)
                );
                s.panes.sign_ins.secrets.notice = Some(notice);
                return;
            }
            s.data.flows.lists.insert(None, Ok(overview));
            alfonso_core::panes::flows::change_scope(&mut s.data.flows, None);
            s.data.flows.tab = wire::flows::Tab::Flows;
            alfonso_core::panes::flows::pick(&mut s.data.flows, flow.flow_id);
            s.open_view_keyed(alfonso_core::panes::flows::SAVED_PLACE_ID, tx);
        }
    }
}

use alfonso_core::wire::secrets::DeleteStatement;

/// Opens the chooser of the secret `name`'s values over `window`, after a
/// delete was refused because the person's computers hold different
/// values. Only while that window still shows the Secrets tab, and only
/// when the list now shows the values; opening sends nothing.
fn choose_version(s: &mut App, name: &str, window: WindowId, deleted: bool) {
    if !s.panes.sign_ins.secrets.selected || !super::super::windows_showing(s).contains(&window) {
        return;
    }
    let key = if deleted {
        super::detail::DELETE.into()
    } else {
        let Some((pane, _)) = s
            .shown_panes(window)
            .into_iter()
            .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
        else {
            return;
        };
        super::draw::versions_key(pane, name)
    };
    super::super::versions::open_over(s, window, super::super::versions::Book::Secrets, key, |s| {
        s.panes.sign_ins.secrets.book.open_versions(name)
    });
}

pub(super) fn choose_after_read(s: &mut App, name: String, window: WindowId, tx: &mut Tx) {
    s.panes.sign_ins.secrets.driver.choose = Some((name, window, false));
    read_list(s, tx);
}

pub(super) fn read_list(s: &mut App, tx: &mut Tx) {
    s.panes.sign_ins.secrets.driver.quiet = false;
    send(s, Call::Plain(secrets::list_request()), Purpose::List, tx);
}

pub(super) fn has_transport(s: &App) -> bool {
    let page = &s.panes.sign_ins.secrets;
    #[cfg(test)]
    if page.driver.run.is_some() {
        return true;
    }
    page.driver.epoch.is_some() && page.driver.epoch == link(s)
}

/// The number of the connection the page's calls go over now.
fn link(s: &App) -> Option<u64> {
    #[cfg(test)]
    if let Some(link) = Shown::peek(&s.panes.sign_ins).secrets.driver.test_link {
        return Some(link);
    }
    super::super::route::consumer(s).map(|(_, epoch)| epoch)
}

#[cfg(not(test))]
fn reads_early(_: &App) -> bool {
    true
}

/// The stand-in services of this crate's tests list every call they get, so
/// there only a test that says itself which connection there is reads early.
#[cfg(test)]
fn reads_early(s: &App) -> bool {
    Shown::peek(&s.panes.sign_ins)
        .secrets
        .driver
        .test_link
        .is_some()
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
        || s.panes.sign_ins.secrets.waits()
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
    let following = matches!(purpose, Purpose::FollowList);
    let write = !matches!(
        purpose,
        Purpose::List | Purpose::FollowList | Purpose::Home | Purpose::Flow(_)
    );
    if write && s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let now = crate::gate::now(s);
    let driver = &mut Shown::quiet(&mut s.panes.sign_ins).secrets.driver;
    if driver.quiet && !matches!(purpose, Purpose::List | Purpose::FollowList | Purpose::Home) {
        // The list on its way is older than what this press does, so it is
        // read again afterwards.
        driver.answers_go();
        driver.look_at = Some(now);
    }
    #[cfg(test)]
    if let Some(run) = Shown::peek(&s.panes.sign_ins).secrets.driver.run {
        if write {
            s.panes.sign_ins.secrets.write_begins(&purpose);
        } else if following {
            Shown::quiet(&mut s.panes.sign_ins).secrets.driver.reading = true;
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
    let page = if following {
        &mut Shown::quiet(&mut s.panes.sign_ins).secrets
    } else {
        &mut s.panes.sign_ins.secrets
    };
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
            Call::Put(put) => put_once(&consumer, epoch, put, options).await,
        };
        let reply = if matches!(purpose, Purpose::Edit { .. }) {
            // The edit only needs typed fields from either reply shape.
            // Don't retain a raw error from an operation carrying material.
            let decoded = match reply {
                Ok(body) => secrets::edit::Reply::decode(&body),
                Err(error) => secrets::edit::Reply::from_call(&error),
            };
            Answer::Edited(decoded)
        } else {
            Answer::Ordinary(reply.map_err(|error| Failure::from_call(&error)))
        };
        if send.send((purpose, reply)).is_ok() {
            wake();
        }
    });
}

async fn put_once(
    consumer: &subc_client_rs::SubcConsumer,
    epoch: u64,
    (target, identity, body): PutRequest,
    options: CallOptions,
) -> Result<Vec<u8>, CallError> {
    use super::super::route::same_epoch;
    same_epoch(consumer, epoch)?;
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    same_epoch(consumer, epoch)?;
    // The transport takes its own Vec. Erase our copy before awaiting its reply.
    let send = consumer.request(&route, body.as_ref().to_vec(), options);
    drop(body);
    send.await
}
