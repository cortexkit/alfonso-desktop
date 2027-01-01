//! The app owns one setup process per Fonso. A dialog only displays its
//! progress, and a press is the only way to start a new process or continue one.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use alfonso_core::gate::Operation;
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::own_bot::{
    self as rules, Bot, End, NoticeIssue, Owner, Run, Standing, Step, Work,
};
use alfonso_core::setup::inputs::Ck;
use alfonso_core::wire::bot_setup::relay_retry;
use alfonso_core::wire::bot_setup::{BotState, Event, OpenPage, Outcome, install_slug};
use alfonso_core::wire::connections::bot as wire;
use rune::{Tx, Waker};
use tokio::sync::oneshot;

use super::ck;
use crate::shown::Shown;
use crate::state::App;

mod program;
mod reads;
use program::{Finished, Mode};

#[cfg(test)]
mod playback;
#[cfg(test)]
pub(crate) use playback::{
    finish, output, output_for, record, reply, run_number, starts, test_reads,
};

#[cfg(test)]
tests_in! { source: mod tests; }

const EVERY: Duration = Duration::from_secs(3);

enum Change {
    Event(Event),
    End(Finished),
    Read(Option<wire::Bot>),
    Accounts(rules::Accounts),
}

struct Arrived {
    agent: String,
    number: u64,
    change: Change,
}

#[derive(Clone)]
struct Out(Sender<Arrived>, Waker);

impl Out {
    fn send(&self, agent: &str, number: u64, change: Change) {
        if self
            .0
            .send(Arrived {
                agent: agent.into(),
                number,
                change,
            })
            .is_ok()
        {
            (self.1)();
        }
    }
}

pub(crate) struct Driver {
    send: Sender<Arrived>,
    arrived: Receiver<Arrived>,
    number: u64,
    runs: HashMap<String, Active>,
    reads: HashMap<String, u64>,
    opening: HashMap<crate::state::WindowId, String>,
    due: HashMap<String, Due>,
    auto_opened: HashSet<(String, String)>,
    accounts_read: u64,
    accounts_pending: Option<rules::Accounts>,
    #[cfg(test)]
    playback: Option<playback::Playback>,
}

struct Active {
    number: u64,
    mode: Mode,
    child: ck::Running,
    stop: Option<oneshot::Sender<()>>,
    page: Option<OpenPage>,
}

struct Due(Instant, Option<tokio::task::JoinHandle<()>>);

impl Drop for Due {
    fn drop(&mut self) {
        if let Some(task) = &self.1 {
            task.abort();
        }
    }
}

impl Default for Driver {
    fn default() -> Self {
        let (send, arrived) = channel();
        Self {
            send,
            arrived,
            number: 0,
            runs: HashMap::new(),
            reads: HashMap::new(),
            opening: HashMap::new(),
            due: HashMap::new(),
            auto_opened: HashSet::new(),
            accounts_read: 0,
            accounts_pending: None,
            #[cfg(test)]
            playback: None,
        }
    }
}

impl Driver {
    fn next(&mut self) -> u64 {
        self.number += 1;
        self.number
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Create(Owner, Option<String>),
    Restart(Owner, Option<String>),
    StopCreate,
    Continue(String),
    ContinueDetails(String),
    RetryNotices(String),
    NoticeUpdates(String),
    Reopen(Step),
    Approval(String),
    AppPage(String),
    Repositories(String),
    AppsPage,
    Updates,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Intent {
    action: Action,
    agent: String,
    revision: u64,
}

impl Intent {
    pub(crate) fn new(agent: &str, bot: &Bot, action: Action) -> Self {
        Self {
            action,
            agent: agent.into(),
            revision: bot.revision,
        }
    }

    fn operation(&self) -> Operation {
        let (kind, choice) = match &self.action {
            Action::Create(owner, own) => ("own_bot.create", owner_choice(owner, own.as_deref())),
            Action::Restart(owner, own) => ("own_bot.restart", owner_choice(owner, own.as_deref())),
            Action::StopCreate => ("own_bot.stop_create", String::new()),
            Action::Continue(slug) => ("own_bot.continue", slug.clone()),
            Action::ContinueDetails(slug) => ("own_bot.continue_details", slug.clone()),
            Action::RetryNotices(slug) => ("own_bot.relay_retry", slug.clone()),
            Action::NoticeUpdates(slug) => ("own_bot.relay_updates", slug.clone()),
            Action::Reopen(step) => ("own_bot.reopen", format!("{step:?}")),
            Action::Approval(card) => ("own_bot.approval", card.clone()),
            Action::AppPage(slug) => ("own_bot.app", slug.clone()),
            Action::Repositories(slug) => ("own_bot.repositories", slug.clone()),
            Action::AppsPage => ("own_bot.apps", String::new()),
            Action::Updates => ("own_bot.updates", String::new()),
        };
        Operation {
            kind,
            target: self.agent.clone(),
            choice: format!("{choice}\n{}", self.revision),
        }
    }
}

fn owner_choice(owner: &Owner, own: Option<&str>) -> String {
    match owner {
        Owner::Own => own.map_or_else(
            || "your own account".into(),
            |login| format!("your own account, {login}"),
        ),
        Owner::Organization(org) => format!("the organization {org}"),
    }
}

fn live(s: &App) -> bool {
    #[cfg(test)]
    if s.own_bot.playback.is_some() {
        return !s.sample() && !s.run().looks_only();
    }
    !s.sample()
        && s.live.is_some()
        && s.run()
            .read_live(|| s.run().desktop(|| ()))
            .flatten()
            .is_some()
}

fn local(s: &App, agent: &str) -> bool {
    s.agent(agent).is_some() && s.data.shown_source(agent) == ShownSource::Local
}

pub(crate) fn running(s: &App, agent: &str) -> bool {
    s.data
        .own_bots
        .bots
        .get(agent)
        .is_some_and(|bot| bot.work.is_some())
}

pub(crate) fn has_page(s: &App, agent: &str) -> bool {
    s.data
        .own_bots
        .bots
        .get(agent)
        .is_some_and(|bot| bot.page_open)
}

/// A slug on a refused line takes precedence over the last state read:
/// the person is continuing exactly the bot the last command named.
pub(crate) fn slug(bot: &Bot) -> Option<&str> {
    bot.run
        .as_ref()
        .and_then(|run| run.end.as_ref())
        .and_then(|end| end.slug.as_deref())
        .or_else(|| bot.connection.as_ref()?.slug.as_deref())
}

pub(crate) fn card(s: &App, agent: &str, bot: &Bot) -> Option<String> {
    let connection = bot.connection.as_ref()?;
    if bot.run.is_some()
        && bot
            .run_slug
            .as_ref()
            .is_some_and(|slug| connection.slug.as_ref() != Some(slug))
    {
        return None;
    }
    let id = connection.waiting()?.card_id.as_ref()?;
    s.model
        .asks
        .iter()
        .any(|ask| {
            ask.id == *id
                && ask.agent == agent
                && ask.recipient.is_none()
                && ask.expires.is_none_or(|end| end > s.model.now)
                && ask
                    .approval
                    .as_ref()
                    .is_some_and(|approval| approval.computer.is_none())
        })
        .then(|| id.clone())
}

/// The caller checks that the exact intent is still drawn in this window.
/// The gate is used once, before any possible process or external page.
pub(crate) fn perform(s: &mut App, intent: &Intent, control: &str, tx: &mut Tx) -> bool {
    let agent = &intent.agent;
    let action = &intent.action;
    if !live(s)
        || !local(s, agent)
        || !s
            .data
            .own_bots
            .bots
            .get(agent)
            .is_some_and(|bot| bot.revision == intent.revision)
    {
        return false;
    }
    let mode = match action {
        Action::Create(owner, _) | Action::Restart(owner, _) => Some(Mode::Create(owner.clone())),
        Action::Continue(slug) | Action::ContinueDetails(slug) => {
            if github_install(slug).is_none() {
                return false;
            }
            Some(Mode::Continue(slug.clone()))
        }
        Action::RetryNotices(slug) => {
            if github_install(slug).is_none() {
                return false;
            }
            Some(Mode::RetryNotices(slug.clone()))
        }
        _ => None,
    };
    if (mode.is_some() && s.own_bot.runs.contains_key(agent))
        || (matches!(action, Action::StopCreate)
            && !s.own_bot.runs.get(agent).is_some_and(|run| {
                run.stop.is_some() && matches!(run.page, Some(OpenPage::Create { .. }))
            }))
        || !s.allows(control, &intent.operation(), tx)
    {
        return false;
    }
    if let Some(mode) = mode {
        start(s, agent, mode);
        tx.instant();
        return true;
    }
    match action {
        Action::StopCreate => {
            let run = s
                .own_bot
                .runs
                .get_mut(agent)
                .expect("the create page is open");
            run.child.process().stop();
            if let Some(stop) = run.stop.take() {
                let _ = stop.send(());
            }
            run.page = None;
            edit(s, agent, |bot| bot.page_open = false);
            tx.instant();
        }
        Action::Reopen(_) => {
            if let Some(page) = s.own_bot.runs.get(agent).and_then(|run| run.page.as_ref()) {
                open(page, tx);
            }
        }
        Action::Approval(id) => {
            crate::panes::ask_dialog::open_from_view_over(s, id, tx);
        }
        Action::AppPage(slug) => {
            if github_install(slug).is_some() {
                let _ = tx.open_url(&format!("https://github.com/apps/{slug}"));
            }
        }
        Action::Repositories(slug) => {
            // GitHub normally leads an existing installation to its repositories
            // from this page; the app tests don't exercise GitHub's redirect.
            if let Some(url) = github_install(slug) {
                let _ = tx.open_url(&url);
            }
        }
        Action::AppsPage => {
            let _ = tx.open_url("https://github.com/settings/apps");
        }
        Action::Updates => {
            edit(s, agent, |bot| {
                if let Some(run) = &mut bot.run {
                    let mut end = End::new("install_not_finished");
                    end.slug = bot.run_slug.clone();
                    run.end = Some(end);
                }
            });
            crate::shell::open_updates(s, tx);
        }
        Action::NoticeUpdates(_) => {
            edit(s, agent, |bot| {
                if let Some(NoticeIssue::NeedsUpdate { last }) = &bot.notice_issue {
                    bot.notice_issue = Some(NoticeIssue::Refused(last.clone()));
                }
            });
            crate::shell::open_updates(s, tx);
        }
        Action::Create(..)
        | Action::Restart(..)
        | Action::Continue(_)
        | Action::ContinueDetails(_)
        | Action::RetryNotices(_) => unreachable!(),
    }
    true
}

fn github_install(slug: &str) -> Option<String> {
    let url = format!("https://github.com/apps/{slug}/installations/new");
    (install_slug(&url) == Some(slug)).then_some(url)
}

fn open(page: &OpenPage, tx: &mut Tx) {
    // Neither the error nor the address of the loopback page is for the log.
    match page {
        OpenPage::Create { url, .. } => {
            let _ = tx.open_url_redacted(url.expose());
        }
        OpenPage::Install { url } => {
            let _ = tx.open_url(url);
        }
    }
}

fn start(s: &mut App, agent: &str, mode: Mode) {
    let number = s.own_bot.next();
    let child = ck::Running::default();
    let held = child.process();
    let (stop, stopped) = oneshot::channel();
    edit(s, agent, |bot| {
        bot.work = Some(if matches!(mode, Mode::RetryNotices(_)) {
            Work::Notices
        } else {
            Work::Setup
        });
        bot.page_open = false;
        match &mode {
            Mode::Create(_) => {
                bot.run = Some(Run::new());
                bot.run_slug = None;
                bot.notices = None;
                bot.notice_issue = None;
            }
            Mode::Continue(slug) => {
                bot.run = Some(Run::at(Step::Repositories));
                bot.run_slug = Some(slug.clone());
            }
            Mode::RetryNotices(_) => {}
        }
    });
    let name = agent.to_owned();
    let launch = mode.clone();
    s.own_bot.runs.insert(
        agent.into(),
        Active {
            number,
            mode,
            child,
            stop: Some(stop),
            page: None,
        },
    );
    #[cfg(test)]
    if let Some(playback) = &mut s.own_bot.playback {
        playback.started.push((name, launch.args(agent)));
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let runtime = live.runtime.handle().clone();
    let out = Out(s.own_bot.send.clone(), live.poll_waker());
    let program = ck::find_the(Ck::Installed).ok();
    runtime.spawn(async move {
        let end = match program {
            Some(program) => {
                program::follow(&held, &program, &launch, &name, stopped, |event| {
                    out.send(&name, number, Change::Event(event));
                })
                .await
            }
            None => Finished::NotStarted,
        };
        out.send(&name, number, Change::End(end));
    });
}

pub(crate) fn quitting(s: &mut App) {
    s.own_bot.runs.clear();
    s.own_bot.due.clear();
}

/// Update only what another frame would draw or whether its controls still
/// mean the same thing. Secrets are never in this state.
fn edit(s: &mut App, agent: &str, update: impl FnOnce(&mut Bot)) -> bool {
    let previous = Shown::peek(&s.data.own_bots).bots.get(agent);
    let mut bot = previous.cloned().unwrap_or_default();
    update(&mut bot);
    if previous.map_or(bot == Bot::default(), |previous| *previous == bot) {
        return false;
    }
    bot.revision = s.own_bot.next();
    s.data.own_bots.bots.insert(agent.into(), bot);
    true
}

fn event(s: &mut App, agent: &str, event: Event, tx: &mut Tx) -> bool {
    match event {
        Event::Open(page) => {
            let step = match page {
                OpenPage::Create { .. } => Step::Create,
                OpenPage::Install { .. } => Step::Repositories,
            };
            open(&page, tx);
            s.own_bot
                .runs
                .get_mut(agent)
                .expect("the run has not ended")
                .page = Some(page);
            edit(s, agent, |bot| {
                bot.page_open = true;
                if let Some(run) = &mut bot.run {
                    run.at = step;
                }
            })
        }
        Event::Created { slug, .. } => {
            s.own_bot
                .runs
                .get_mut(agent)
                .expect("the run has not ended")
                .page = None;
            edit(s, agent, |bot| {
                bot.page_open = false;
                bot.login = Some(slug.clone());
                bot.run_slug = Some(slug);
                bot.run = Some(Run::at(Step::Repositories));
            })
        }
        Event::Installed { slug } => {
            s.own_bot
                .runs
                .get_mut(agent)
                .expect("the run has not ended")
                .page = None;
            edit(s, agent, |bot| {
                bot.page_open = false;
                bot.login = Some(slug.clone());
                bot.run_slug = Some(slug);
                bot.run = Some(Run::at(Step::Allow));
            })
        }
        Event::Done(_) | Event::Refused(_) => false,
    }
}

fn ended(s: &mut App, agent: &str, mode: Mode, finish: Finished) -> bool {
    if let Mode::RetryNotices(slug) = &mode {
        return notices_ended(s, agent, slug, finish);
    }
    let computer = reads::computer(s, agent);
    let key = reads::key(s);
    edit(s, agent, |bot| {
        bot.work = None;
        bot.page_open = false;
        let Some(run) = &mut bot.run else { return };
        let end = match finish {
            Finished::Outcome(Outcome::Done(done)) => {
                if done.done.notices.is_some() {
                    bot.notices = done.done.notices;
                    bot.notice_issue = done.done.notice_issue.map(NoticeIssue::Refused);
                } else if let Some(issue) = done.done.notice_issue {
                    bot.notices = Some(false);
                    bot.notice_issue = Some(NoticeIssue::Refused(issue));
                }
                bot.login = Some(done.done.slug.clone());
                bot.run_slug = Some(done.done.slug);
                run.at = Step::Allow;
                if let Some(connection) = &bot.connection
                    && connection.slug == bot.run_slug
                {
                    bot.standing = Standing::from_connection(connection, key, None, bot.notices);
                }
                return;
            }
            Finished::Outcome(Outcome::Refused(refused)) => {
                let mut end =
                    End::new(&refused.refusal.code).with_message(&refused.refusal.message);
                end.computer = computer;
                match refused.bot {
                    BotState::Saved { slug } => {
                        end.slug = Some(slug).filter(|slug| github_install(slug).is_some());
                        if end.code.starts_with("relay_")
                            || matches!(
                                end.code.as_str(),
                                "github_app_no_relay" | "github_app_rotation_pending"
                            )
                        {
                            bot.notices = Some(false);
                            bot.notice_issue = Some(NoticeIssue::Refused(end.code.clone()));
                        }
                    }
                    BotState::RemovedFromVault => {
                        bot.connection = None;
                        bot.standing = Some(Standing::NoBot { key });
                    }
                    BotState::UnsavedAtGithub { .. }
                    | BotState::MayExistAtGithub
                    | BotState::NotOpenedToCreate => {}
                }
                if let Some(slug) = &end.slug {
                    bot.login = Some(slug.clone());
                }
                end
            }
            Finished::Outcome(Outcome::Unknown(_)) => match mode {
                Mode::Continue(slug) => {
                    let mut end = End::new("continuation_outcome_unknown");
                    end.slug = Some(slug);
                    end
                }
                Mode::Create(_) => End::new("github_app_conversion_unknown"),
                Mode::RetryNotices(_) => unreachable!(),
            },
            Finished::NeedsUpdate => End::new("continue_needs_update"),
            Finished::NotStarted => {
                let mut end = End::new("vault_unavailable");
                if let Mode::Continue(slug) = mode {
                    end.slug = Some(slug);
                }
                end
            }
            Finished::Notices(_) | Finished::Stopped => return,
        };
        run.end = Some(end);
        if let Some(connection) = &bot.connection {
            let notices = (connection.slug == bot.login)
                .then_some(bot.notices)
                .flatten();
            bot.standing = Standing::from_connection(connection, key, None, notices);
        }
    })
}

fn notices_ended(s: &mut App, agent: &str, slug: &str, finish: Finished) -> bool {
    let key = reads::key(s);
    edit(s, agent, |bot| {
        bot.work = None;
        let Finished::Notices(outcome) = finish else {
            return;
        };
        if bot.connection.as_ref().map_or_else(
            || bot.login.as_deref(),
            |connection| connection.slug.as_deref(),
        ) != Some(slug)
        {
            return;
        }
        match outcome {
            relay_retry::Outcome::Done => {
                bot.notices = Some(true);
                bot.notice_issue = None;
            }
            relay_retry::Outcome::Refused(code) => {
                bot.notice_issue = Some(NoticeIssue::Refused(code))
            }
            relay_retry::Outcome::NeedsUpdate => {
                if let Some(NoticeIssue::Refused(code)) = bot.notice_issue.take() {
                    bot.notice_issue = Some(NoticeIssue::NeedsUpdate { last: code });
                }
            }
            relay_retry::Outcome::Unknown => return,
        }
        if let Some(connection) = &bot.connection {
            bot.standing = Standing::from_connection(connection, key, None, bot.notices);
        }
    })
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if !live(s) {
        return false;
    }
    let mut changed = false;
    while let Ok(Arrived {
        agent,
        number,
        change,
    }) = s.own_bot.arrived.try_recv()
    {
        changed |= match change {
            Change::Read(answer) if s.own_bot.reads.get(&agent) == Some(&number) => {
                s.own_bot.reads.remove(&agent);
                reads::take(s, &agent, answer)
            }
            Change::Accounts(accounts) if s.own_bot.accounts_read == number => {
                s.own_bot.accounts_pending = Some(accounts);
                false
            }
            Change::Event(one)
                if s.own_bot
                    .runs
                    .get(&agent)
                    .is_some_and(|r| r.number == number && r.stop.is_some()) =>
            {
                event(s, &agent, one, tx)
            }
            Change::End(end)
                if s.own_bot
                    .runs
                    .get(&agent)
                    .is_some_and(|r| r.number == number) =>
            {
                let run = s.own_bot.runs.remove(&agent).expect("the run just ended");
                if run.stop.is_none() {
                    // The slot stays occupied until the child exits, and its
                    // queued output cannot move the sheet once stopping starts.
                    edit(s, &agent, |bot| {
                        bot.work = None;
                        bot.run = None;
                        bot.run_slug = None;
                    })
                } else {
                    ended(s, &agent, run.mode, end)
                }
            }
            _ => false,
        };
    }
    changed |= reads::poll(s, tx);
    changed
}

pub(crate) use reads::{elsewhere, opened, question};
