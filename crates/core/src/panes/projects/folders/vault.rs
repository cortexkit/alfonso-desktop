//! Choosing a GitHub repository for a new project folder. The accounts and
//! their repositories are read from this computer's own vault, whichever
//! computer the folder is made on ([`crate::wire::projects::github`]); a
//! repository in the list says nothing about whether that computer can
//! clone it, so nothing here infers that it is connected.
//!
//! A read that is out, failed or came back late is told apart from what the
//! vault answered. Each read carries a [`Ticket`]; an answer whose ticket is
//! no longer the one out is dropped unseen. Reads go only when the person
//! asks for them: opening the GitHub choice reads the accounts, choosing an
//! account reads its first page, More repositories… reads the next, and
//! Check again repeats only the read that failed. Nothing is read again on
//! its own, and nothing is read while GitHub asked to wait
//! ([`super::cooldown`]).
//!
//! Every read and choice is dropped when the person signed in, the form,
//! the computer, the Start with choice or the connection changes
//! ([`Picker::drop_all`]), and the repositories with their choice when the
//! account changes.

use std::{collections::HashSet, time::Instant};

use super::{
    NewSource, Note,
    cooldown::{CooldownKey, Cooldowns, VaultRead, wait_words},
};
use crate::sign_ins::connect_github;
use crate::wire::projects::{
    Request,
    github::{self, AccountType, Declined, Installation, Page, Read, Repository, Transport},
};

/// The account choice's label.
pub const ACCOUNT: &str = "GitHub App";
/// The repository choice's label.
pub const REPOSITORY: &str = "Repository";
/// The account choice before one is chosen.
pub const CHOOSE_ACCOUNT: &str = "Choose an account";
/// The repository choice before an account is chosen.
pub const CHOOSE_ACCOUNT_FIRST: &str = "Choose an account first";
/// The repository choice before one is chosen.
pub const CHOOSE_REPOSITORY: &str = "Choose a repository";
/// The last row of the repositories while a further page is there.
pub const MORE: &str = "More repositories\u{2026}";
/// Beside an account the vault can't read files through.
pub const NEEDS_PERMISSION: &str = "Needs permission";
pub const READING_ACCOUNTS: &str = "Reading GitHub accounts\u{2026}";
pub const READING_REPOSITORIES: &str = "Reading repositories\u{2026}";
pub const ACCOUNTS_FAILED: &str = "Couldn\u{2019}t read GitHub accounts.";
pub const REPOSITORIES_FAILED: &str = "Couldn\u{2019}t read repositories.";
pub const CHECK_AGAIN: &str = "Check again";

/// An account's kind, beside its name.
pub fn account_type(kind: AccountType) -> &'static str {
    match kind {
        AccountType::User => "Personal",
        AccountType::Organization => "Organization",
    }
}

/// The line beside an account in the menu: its kind, or that the vault
/// can't read files through it.
pub fn account_detail(account: &Installation) -> &'static str {
    if account.contents_read {
        account_type(account.account_type)
    } else {
        NEEDS_PERMISSION
    }
}

/// The line beside a repository in the menu.
pub fn visibility(repository: &Repository) -> &'static str {
    if repository.private {
        "Private"
    } else {
        "Public"
    }
}

/// One read sent, to match its answer against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    generation: u64,
    number: u64,
}

/// A read of this computer's vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// `github.installations`.
    Accounts,
    /// One page of `github.installation_repositories`: the first without a
    /// cursor, a later one with the cursor the account's page before it
    /// returned.
    Repositories {
        installation_id: u64,
        cursor: Option<String>,
    },
}

impl Call {
    /// The request as it is sent.
    pub fn request(&self) -> Request {
        match self {
            Self::Accounts => github::installations(),
            Self::Repositories {
                installation_id,
                cursor,
            } => github::installation_repositories(*installation_id, cursor.as_deref()),
        }
    }

    /// The wait that holds this read back.
    pub fn key(&self, caller: &str) -> CooldownKey {
        let (read, installation) = match self {
            Self::Accounts => (VaultRead::Accounts, None),
            Self::Repositories {
                installation_id, ..
            } => (VaultRead::Repositories, Some(*installation_id)),
        };
        CooldownKey {
            caller: caller.to_owned(),
            read,
            installation,
        }
    }
}

/// A read to send now, with the ticket its answer must bring back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Out {
    pub ticket: Ticket,
    pub call: Call,
}

/// How a read ended without listing anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    Declined(Declined),
    NotTrusted,
    Failed,
}

impl Ended {
    fn of<T>(read: &Read<T>) -> Option<Self> {
        Some(match read {
            Read::Listed(_) => return None,
            Read::Declined(declined) => Self::Declined(*declined),
            Read::Transport(Transport::NotTrusted) => Self::NotTrusted,
            Read::Unreadable | Read::Transport(Transport::Failed) => Self::Failed,
        })
    }
}

#[derive(Clone, Debug, Default)]
enum Accounts {
    #[default]
    NotRead,
    Reading(Ticket),
    Listed(Vec<Installation>),
    Ended(Ended),
}

#[derive(Clone, Debug)]
enum Pages {
    NotRead,
    Reading {
        ticket: Ticket,
        cursor: Option<String>,
    },
    Listed,
    /// The read of the page at `cursor` ended without a page.
    Ended {
        ended: Ended,
        cursor: Option<String>,
    },
}

/// The repositories of one account, as far as they were paged.
#[derive(Clone, Debug)]
struct Repos {
    installation: u64,
    rows: Vec<Repository>,
    /// The cursor of the next page; none on the last page, and none once
    /// paging stopped.
    next: Option<String>,
    /// Every cursor sent for this account.
    used: HashSet<String>,
    status: Pages,
}

impl Repos {
    fn new(installation: u64) -> Self {
        Self {
            installation,
            rows: Vec::new(),
            next: None,
            used: HashSet::new(),
            status: Pages::NotRead,
        }
    }

    /// Adds a page read with `sent`. Paging stops, and the page is left
    /// out, when it repeats a cursor, lists a repository already shown, or
    /// promises more after listing none.
    fn take(&mut self, page: Page, sent: Option<&str>) {
        let repeated = page
            .cursor
            .as_deref()
            .is_some_and(|next| self.used.contains(next) || Some(next) == sent);
        let duplicate = page.repositories.iter().any(|row| {
            self.rows
                .iter()
                .any(|shown| shown.full_name == row.full_name)
        });
        let inconsistent = page.repositories.is_empty() && page.cursor.is_some();
        if repeated || duplicate || inconsistent {
            self.next = None;
            return;
        }
        self.rows.extend(page.repositories);
        self.next = page.cursor;
    }
}

/// Add pressed on a GitHub repository: the accounts are read again first.
#[derive(Clone, Copy, Debug)]
struct Recheck {
    ticket: Ticket,
    review: u64,
}

/// What a recheck's answer allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rechecked {
    /// The answer was issued after the last change the person reviewed,
    /// lists the same account with permission to read files, and the
    /// review is unchanged: `project.folder_add` may go with this source.
    Send(NewSource),
    /// The form changed since Add was pressed: nothing goes, and the form
    /// asks for a fresh review.
    Changed,
    /// The account is gone, lost its permission, or the read failed:
    /// nothing goes, and the picker shows why.
    Refused,
    /// Not the answer to the recheck out: dropped unseen.
    Ignored,
}

/// The GitHub accounts and repositories one form has read and chosen.
#[derive(Clone, Debug, Default)]
pub struct Picker {
    /// Moves on whenever what was read is dropped, so an answer to a read
    /// sent before is dropped too.
    generation: u64,
    issued: u64,
    accounts: Accounts,
    account: Option<u64>,
    /// Present once an account the vault can read files through is chosen.
    repos: Option<Repos>,
    repository: Option<String>,
    recheck: Option<Recheck>,
}

impl Picker {
    fn ticket(&mut self) -> Ticket {
        self.issued += 1;
        Ticket {
            generation: self.generation,
            number: self.issued,
        }
    }

    /// Drops every read, row and choice, and every answer still to come:
    /// the person signed in, the form, the computer, the Start with choice
    /// or the connection changed.
    pub fn drop_all(&mut self) {
        let issued = self.issued;
        *self = Self {
            generation: self.generation + 1,
            issued,
            ..Self::default()
        };
    }

    /// The read the picker needs on its own: the accounts when none were
    /// read, then the first page of a chosen account's repositories. Never
    /// a read that failed or was declined, a further page, or one GitHub
    /// asked to wait for, even past its deadline.
    pub fn next_read(&mut self, caller: &str, cooldowns: &Cooldowns) -> Option<Out> {
        match self.accounts {
            Accounts::NotRead => {
                let call = Call::Accounts;
                if cooldowns.held(&call.key(caller)) {
                    return None;
                }
                let ticket = self.ticket();
                self.accounts = Accounts::Reading(ticket);
                return Some(Out { ticket, call });
            }
            Accounts::Listed(_) => {}
            Accounts::Reading(_) | Accounts::Ended(_) => return None,
        }
        self.usable_account()?;
        let repos = self.repos.as_ref()?;
        if !matches!(repos.status, Pages::NotRead) {
            return None;
        }
        let call = Call::Repositories {
            installation_id: repos.installation,
            cursor: None,
        };
        if cooldowns.held(&call.key(caller)) {
            return None;
        }
        Some(self.send_page(call))
    }

    fn send_page(&mut self, call: Call) -> Out {
        let ticket = self.ticket();
        let repos = self
            .repos
            .as_mut()
            .expect("a page is read for a chosen account");
        let Call::Repositories { cursor, .. } = &call else {
            unreachable!("a page is a repositories read")
        };
        if let Some(cursor) = cursor {
            repos.used.insert(cursor.clone());
        }
        repos.status = Pages::Reading {
            ticket,
            cursor: cursor.clone(),
        };
        Out { ticket, call }
    }

    /// The person chose the account `installation_id` from the accounts
    /// read last. A different account drops the repositories read and
    /// chosen, and any answer to come for them. `false` for an account
    /// that read doesn't list.
    pub fn choose_account(&mut self, installation_id: u64) -> bool {
        let Accounts::Listed(rows) = &self.accounts else {
            return false;
        };
        let Some(row) = rows
            .iter()
            .find(|row| row.installation_id == installation_id)
        else {
            return false;
        };
        let readable = row.contents_read;
        if self.account != Some(installation_id) {
            self.generation += 1;
            self.recheck = None;
            self.account = Some(installation_id);
            self.repository = None;
            self.repos = readable.then(|| Repos::new(installation_id));
        }
        true
    }

    /// The person chose `full_name` from the repositories shown. `false`
    /// for one not shown, or while a read is out.
    pub fn choose_repository(&mut self, full_name: &str) -> bool {
        let Some(repos) = &self.repos else {
            return false;
        };
        if self.usable_account() != Some(repos.installation)
            || matches!(repos.status, Pages::Reading { .. })
            || !repos.rows.iter().any(|row| row.full_name == full_name)
        {
            return false;
        }
        if self.repository.as_deref() != Some(full_name) {
            self.recheck = None;
            self.repository = Some(full_name.to_owned());
        }
        true
    }

    /// Whether More repositories… is offered: the last page read returned
    /// a cursor, and paging hasn't stopped.
    pub fn more_offered(&self) -> bool {
        self.repos
            .as_ref()
            .is_some_and(|repos| repos.next.is_some() && matches!(repos.status, Pages::Listed))
            && self.usable_account().is_some()
    }

    /// More repositories… pressed: the next page, with the cursor the
    /// chosen account's last page returned.
    pub fn more(&mut self, caller: &str, cooldowns: &mut Cooldowns, now: Instant) -> Option<Out> {
        if !self.more_offered() {
            return None;
        }
        let repos = self.repos.as_ref()?;
        let call = Call::Repositories {
            installation_id: repos.installation,
            cursor: repos.next.clone(),
        };
        let key = call.key(caller);
        if cooldowns.waiting(&key, now) {
            return None;
        }
        cooldowns.release(&key);
        Some(self.send_page(call))
    }

    /// The read Check again repeats, when a read failed, was declined or
    /// was held back by a wait: only that read, never a page dropped before.
    fn failed_call(&self, caller: &str, cooldowns: &Cooldowns) -> Option<Call> {
        let rows = match &self.accounts {
            Accounts::Ended(_) => return Some(Call::Accounts),
            Accounts::NotRead => {
                return cooldowns
                    .held(&Call::Accounts.key(caller))
                    .then_some(Call::Accounts);
            }
            Accounts::Reading(_) => return None,
            Accounts::Listed(rows) => rows,
        };
        let chosen = self
            .account
            .and_then(|id| rows.iter().find(|row| row.installation_id == id));
        match chosen {
            // No account to choose, or the chosen one can't read files: the
            // accounts are read again to see whether that changed.
            None if rows.is_empty() => return Some(Call::Accounts),
            Some(row) if !row.contents_read => return Some(Call::Accounts),
            None => return None,
            Some(_) => {}
        }
        let repos = self.repos.as_ref()?;
        let cursor = match &repos.status {
            Pages::Ended { cursor, .. } => cursor.clone(),
            Pages::NotRead => None,
            Pages::Reading { .. } | Pages::Listed => return None,
        };
        let call = Call::Repositories {
            installation_id: repos.installation,
            cursor,
        };
        (matches!(repos.status, Pages::Ended { .. }) || cooldowns.held(&call.key(caller)))
            .then_some(call)
    }

    /// Check again pressed: the read that failed, once, unless GitHub's
    /// wait for it hasn't passed.
    pub fn check_again(
        &mut self,
        caller: &str,
        cooldowns: &mut Cooldowns,
        now: Instant,
    ) -> Option<Out> {
        let call = self.failed_call(caller, cooldowns)?;
        let key = call.key(caller);
        if cooldowns.waiting(&key, now) {
            return None;
        }
        cooldowns.release(&key);
        Some(match call {
            Call::Accounts => {
                let ticket = self.ticket();
                self.accounts = Accounts::Reading(ticket);
                Out { ticket, call }
            }
            call @ Call::Repositories { .. } => self.send_page(call),
        })
    }

    /// Check GitHub access after a clone refusal. Keep the chosen account and
    /// repository until the answer replaces what the form knows about them.
    pub fn check_clone_access(
        &mut self,
        caller: &str,
        cooldowns: &Cooldowns,
        now: Instant,
    ) -> Option<Out> {
        let call = Call::Accounts;
        if self.recheck.is_some()
            || !matches!(self.accounts, Accounts::Listed(_))
            || cooldowns.waiting(&call.key(caller), now)
        {
            return None;
        }
        let ticket = self.ticket();
        self.accounts = Accounts::Reading(ticket);
        Some(Out { ticket, call })
    }

    /// The answer to an accounts read. `false` when it isn't the answer to
    /// the read out, and was dropped.
    pub fn answer_accounts(
        &mut self,
        ticket: Ticket,
        read: Read<Vec<Installation>>,
        caller: &str,
        cooldowns: &mut Cooldowns,
        now: Instant,
    ) -> bool {
        if !matches!(self.accounts, Accounts::Reading(out) if out == ticket) {
            return false;
        }
        self.take_accounts(read, caller, cooldowns, now);
        true
    }

    fn take_accounts(
        &mut self,
        read: Read<Vec<Installation>>,
        caller: &str,
        cooldowns: &mut Cooldowns,
        now: Instant,
    ) {
        if let Read::Declined(Declined::RateLimited { retry_after }) = read {
            cooldowns.hold(Call::Accounts.key(caller), retry_after, now);
        }
        self.accounts = match Ended::of(&read) {
            // Nothing listed: the choice and its repositories go too, and a
            // later read that lists the account again doesn't bring them back.
            Some(ended) => {
                if self.account.is_some() {
                    self.generation += 1;
                    self.account = None;
                    self.repos = None;
                    self.repository = None;
                }
                Accounts::Ended(ended)
            }
            None => {
                let Read::Listed(rows) = read else {
                    unreachable!("a read that didn't end listed its rows")
                };
                let chosen = self
                    .account
                    .and_then(|id| rows.iter().find(|row| row.installation_id == id));
                match chosen {
                    None if self.account.is_some() => {
                        self.generation += 1;
                        self.account = None;
                        self.repos = None;
                        self.repository = None;
                    }
                    Some(row) if !row.contents_read => {
                        self.generation += 1;
                        self.repos = None;
                        self.repository = None;
                    }
                    Some(row) if self.repos.is_none() => {
                        self.repos = Some(Repos::new(row.installation_id));
                    }
                    _ => {}
                }
                Accounts::Listed(rows)
            }
        };
    }

    /// The answer to a page of repositories. `false` when it isn't the
    /// answer to the read out, and was dropped.
    pub fn answer_repositories(
        &mut self,
        ticket: Ticket,
        read: Read<Page>,
        caller: &str,
        cooldowns: &mut Cooldowns,
        now: Instant,
    ) -> bool {
        let Some(repos) = self.repos.as_mut() else {
            return false;
        };
        let Pages::Reading {
            ticket: out,
            cursor,
        } = &repos.status
        else {
            return false;
        };
        if *out != ticket {
            return false;
        }
        let cursor = cursor.clone();
        if let Read::Declined(Declined::RateLimited { retry_after }) = read {
            let key = Call::Repositories {
                installation_id: repos.installation,
                cursor: None,
            }
            .key(caller);
            cooldowns.hold(key, retry_after, now);
        }
        repos.status = match Ended::of(&read) {
            Some(ended) => Pages::Ended { ended, cursor },
            None => {
                let Read::Listed(page) = read else {
                    unreachable!("a read that didn't end listed its page")
                };
                repos.take(page, cursor.as_deref());
                Pages::Listed
            }
        };
        true
    }

    /// Add pressed with a repository chosen, on the form's review numbered
    /// `review`: the accounts are read again before anything is sent.
    /// `None` while another read is out, nothing is chosen, or GitHub's
    /// wait for the accounts hasn't passed.
    pub fn recheck(
        &mut self,
        review: u64,
        caller: &str,
        cooldowns: &mut Cooldowns,
        now: Instant,
    ) -> Option<Out> {
        self.chosen()?;
        let reading = matches!(self.accounts, Accounts::Reading(_))
            || self
                .repos
                .as_ref()
                .is_some_and(|repos| matches!(repos.status, Pages::Reading { .. }))
            || self.recheck.is_some();
        let call = Call::Accounts;
        let key = call.key(caller);
        if reading || cooldowns.waiting(&key, now) {
            return None;
        }
        cooldowns.release(&key);
        let ticket = self.ticket();
        self.recheck = Some(Recheck { ticket, review });
        Some(Out { ticket, call })
    }

    /// Whether Add was pressed and its recheck hasn't answered.
    pub fn rechecking(&self) -> bool {
        self.recheck.is_some()
    }

    /// The recheck's answer, on the form's review numbered `review` now.
    /// Whatever it allows, it is also the accounts as read last.
    pub fn answer_recheck(
        &mut self,
        ticket: Ticket,
        read: Read<Vec<Installation>>,
        review: u64,
        caller: &str,
        cooldowns: &mut Cooldowns,
        now: Instant,
    ) -> Rechecked {
        let Some(recheck) = self.recheck.take_if(|recheck| recheck.ticket == ticket) else {
            return Rechecked::Ignored;
        };
        self.take_accounts(read, caller, cooldowns, now);
        if review != recheck.review {
            return Rechecked::Changed;
        }
        self.chosen().map_or(Rechecked::Refused, Rechecked::Send)
    }

    /// The account chosen, when the accounts read last lists it with
    /// permission to read files.
    fn usable_account(&self) -> Option<u64> {
        let Accounts::Listed(rows) = &self.accounts else {
            return None;
        };
        let id = self.account?;
        rows.iter()
            .any(|row| row.installation_id == id && row.contents_read)
            .then_some(id)
    }

    /// The source chosen: an account the vault can read files through and
    /// one of its repositories shown.
    pub fn chosen(&self) -> Option<NewSource> {
        let installation_id = self.usable_account()?;
        let repository = self.repository.as_ref()?;
        let repos = self.repos.as_ref()?;
        (repos.installation == installation_id
            && repos.rows.iter().any(|row| row.full_name == *repository))
        .then(|| NewSource::Github {
            installation_id,
            repository: repository.clone(),
        })
    }

    /// The accounts the menu lists: those the last read listed.
    pub fn accounts(&self) -> &[Installation] {
        match &self.accounts {
            Accounts::Listed(rows) => rows,
            _ => &[],
        }
    }

    /// The account chosen, as the last read lists it.
    pub fn account(&self) -> Option<&Installation> {
        let id = self.account?;
        self.accounts().iter().find(|row| row.installation_id == id)
    }

    /// The repositories shown, every page read so far for the chosen
    /// account: kept while a further page is read or fails.
    pub fn repositories(&self) -> &[Repository] {
        match &self.repos {
            Some(repos) if self.usable_account() == Some(repos.installation) => &repos.rows,
            _ => &[],
        }
    }

    pub fn repository(&self) -> Option<&str> {
        self.repository.as_deref()
    }

    /// What the picker shows now.
    pub fn state(&self, caller: &str, cooldowns: &Cooldowns, now: Instant) -> State {
        let wait = |call: Call, ended: bool, more: bool| {
            let key = call.key(caller);
            (ended || cooldowns.held(&key)).then(|| State::Wait {
                words: cooldowns
                    .words(&key)
                    .map_or_else(|| wait_words(Default::default()), str::to_owned),
                ready: !cooldowns.waiting(&key, now),
                more,
            })
        };
        let rows = match &self.accounts {
            Accounts::NotRead => {
                return wait(Call::Accounts, false, false).unwrap_or(State::ReadingAccounts);
            }
            Accounts::Reading(_) => return State::ReadingAccounts,
            Accounts::Ended(Ended::Declined(Declined::RateLimited { .. })) => {
                return wait(Call::Accounts, true, false).expect("an ended wait shows");
            }
            Accounts::Ended(ended) => return ended_state(*ended, VaultRead::Accounts),
            Accounts::Listed(rows) => rows,
        };
        if rows.is_empty() {
            return State::NoAccounts;
        }
        let Some(row) = self.account() else {
            return State::ChooseAccount;
        };
        if !row.contents_read {
            return State::Access {
                login: row.account_login.clone(),
            };
        }
        let Some(repos) = &self.repos else {
            return State::ReadingRepositories;
        };
        let first = Call::Repositories {
            installation_id: repos.installation,
            cursor: None,
        };
        let more = !repos.rows.is_empty();
        match &repos.status {
            Pages::NotRead => wait(first, false, more).unwrap_or(State::ReadingRepositories),
            Pages::Reading { .. } => State::ReadingRepositories,
            Pages::Ended {
                ended: Ended::Declined(Declined::RateLimited { .. }),
                ..
            } => wait(first, true, more).expect("an ended wait shows"),
            Pages::Ended { ended, .. } => ended_state(*ended, VaultRead::Repositories),
            Pages::Listed if self.repository.is_some() => State::Chosen,
            Pages::Listed => State::ChooseRepository,
        }
    }
}

fn ended_state(ended: Ended, read: VaultRead) -> State {
    match (ended, read) {
        (Ended::Declined(Declined::SignInRequired), _) => State::SignIn,
        (Ended::Declined(Declined::Unavailable), _) => State::Offline,
        (Ended::NotTrusted, _) => State::NotTrusted,
        (Ended::Failed, VaultRead::Accounts) => State::AccountsFailed,
        (Ended::Failed, VaultRead::Repositories) => State::RepositoriesFailed,
        (Ended::Declined(Declined::RateLimited { retry_after }), _) => State::Wait {
            words: wait_words(retry_after),
            ready: false,
            more: false,
        },
    }
}

/// What the GitHub choice shows in each state it can have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The accounts are being read; the account choice is off.
    ReadingAccounts,
    /// The accounts read failed or its answer couldn't be read.
    AccountsFailed,
    /// No account is connected (`git-none`).
    NoAccounts,
    /// The person isn't signed in to the account the vault reads GitHub
    /// through (`git-account`).
    SignIn,
    /// GitHub access isn't available (`offline`). The form never switches
    /// to a public address on its own.
    Offline,
    /// The vault doesn't take reads from this copy of the app
    /// (`git-trust`).
    NotTrusted,
    /// GitHub asked to wait (`git-wait`), in `words` as said then. Check
    /// again turns on once the wait is `ready`. `more` when repositories
    /// are shown already.
    Wait {
        words: String,
        ready: bool,
        more: bool,
    },
    /// The accounts are listed and none is chosen (`git-accounts`).
    ChooseAccount,
    /// The account chosen can't read files (`git-access`).
    Access { login: String },
    /// A page of repositories is being read; the repository choice is off.
    ReadingRepositories,
    /// A page read failed or its answer couldn't be read.
    RepositoriesFailed,
    /// The repositories are listed and none is chosen (`git-first`,
    /// `git-last`).
    ChooseRepository,
    /// A repository is chosen.
    Chosen,
}

impl State {
    /// Only an answered, empty list of accounts offers a new connection.
    pub fn connection_offer<'a>(
        &self,
        state: &'a connect_github::State,
    ) -> Option<connect_github::Words<'a>> {
        match self {
            Self::NoAccounts => state.new_project(),
            _ => None,
        }
    }

    /// The line beside the choice while it reads.
    pub fn reading(&self) -> Option<&'static str> {
        match self {
            Self::ReadingAccounts => Some(READING_ACCOUNTS),
            Self::ReadingRepositories => Some(READING_REPOSITORIES),
            _ => None,
        }
    }

    /// The notice the state shows.
    pub fn note(&self) -> Option<Note> {
        Some(match self {
            Self::AccountsFailed => Note {
                title: ACCOUNTS_FAILED.into(),
                body: None,
                warning: true,
            },
            Self::RepositoriesFailed => Note {
                title: REPOSITORIES_FAILED.into(),
                body: None,
                warning: true,
            },
            Self::NoAccounts => Note::warning(
                "No GitHub accounts connected",
                "Install the CortexKit GitHub App on a personal account or organization. Then check again.",
            ),
            Self::SignIn => Note::warning(
                "Sign in to CortexKit first",
                "Sign in on this computer to list the GitHub accounts connected to CortexKit. Then check again.",
            ),
            Self::Offline => Note::warning(
                "GitHub repository access is off.",
                "For a public repository, choose Public HTTPS address under Start with.",
            ),
            Self::NotTrusted => Note::warning(
                "CortexKit doesn\u{2019}t recognize this copy of Alfonso.",
                "Open the installed Alfonso app on this computer to choose a repository.",
            ),
            Self::Wait { words, more, .. } => Note::warning(
                "GitHub asked us to wait.",
                if *more {
                    format!("{words} to see more repositories.")
                } else {
                    format!("{words}.")
                },
            ),
            Self::Access { login } => Note::warning(
                format!("The GitHub App can\u{2019}t read files in {login}."),
                "The account owner needs to accept the updated permissions on GitHub. Then check again or choose another account.",
            ),
            Self::ReadingAccounts
            | Self::ChooseAccount
            | Self::ReadingRepositories
            | Self::ChooseRepository
            | Self::Chosen => return None,
        })
    }

    /// Check again, when the state offers it: whether it is on.
    pub fn check_again(&self) -> Option<bool> {
        match self {
            Self::Wait { ready, .. } => Some(*ready),
            Self::AccountsFailed
            | Self::NoAccounts
            | Self::SignIn
            | Self::Offline
            | Self::NotTrusted
            | Self::Access { .. }
            | Self::RepositoriesFailed => Some(true),
            Self::ReadingAccounts
            | Self::ChooseAccount
            | Self::ReadingRepositories
            | Self::ChooseRepository
            | Self::Chosen => None,
        }
    }

    /// Whether the account choice takes a press.
    pub fn accounts_enabled(&self) -> bool {
        !matches!(self, Self::ReadingAccounts)
    }

    /// Whether the repository choice takes a press.
    pub fn repositories_enabled(&self) -> bool {
        matches!(self, Self::ChooseRepository | Self::Chosen)
    }
}

#[cfg(test)]
mod tests;
