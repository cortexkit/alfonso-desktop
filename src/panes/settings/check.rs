//! Check a task: which model the running routing provider's saved rules
//! give a typical task at a chosen reasoning and judgment level, without
//! running a model or choosing a sign-in. A Settings page of its own,
//! reached from the link beside the Routing page's Accounts heading, under
//! Settings' bar and beside the list of pages.
//!
//! Each window keeps its own task, levels and visit ([`Check`]) with its
//! place in Settings, never saved. A visit reads the provider's list of
//! tasks and then checks the chosen task once, when the window opens the
//! page or comes back to it; after that only Check again or Try again
//! reads. Which rows show and what they say is core's ([`rules`]); the
//! reads themselves are [`crate::source::settings_check`]'s.

use std::rc::Rc;

use alfonso_core::panes::settings::preview::{
    self as rules, Report, ResultState, Selection, Visit as Read,
};
use alfonso_core::panes::settings::{self as settings_rules, Page};
use alfonso_core::wire::route_preview::{Query, Task};
use alfonso_core::wire::settings::Level;
use rune::{Align, El, GrowthSpec, Tx, col, row};

use super::toolbar::styled;
use super::{Edge, fields, frame, scroll, set_level, settings_pane, views, views_mut};
use crate::shown::Shown;
use crate::source::settings_check::{self as reads, Answer, Call, Reply};
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::action::{Waiting as ButtonWait, longer_label, waiting_face, width};
use crate::ui::picker::{self, Lead, Opened, Words};
use crate::ui::scale::{
    HEADING, LABEL, S2, S4, S6, S8, S10, S12, S16, SETTINGS_ROW_MIN, SETTINGS_SCOPE_WIDTH, TEXT,
};
use crate::ui::{hand_if, icon};

/// The size of the small marks beside the link, the notes and View rule.
const GLYPH: f32 = 14.;
/// How high a line of the page is taken to stand before it is laid out.
const LINE_GUESS: f32 = 62.;
/// How faint a control looks while it can't be used.
const DIMMED: f32 = 0.5;
const RETRY_WAKE: rune::WakeKey = rune::WakeKey::new(0x524f_5554_4552_5459);
const CHECK_WAKE: rune::WakeKey = rune::WakeKey::new(0x524f_5554_4543_484b);

/// What one window keeps of Check a task.
#[derive(Default)]
pub(crate) struct Check {
    /// The task and levels the window shows. They stay as the window goes
    /// back and forward, and outlast a visit whose list lacks the task.
    selection: Selection,
    /// The visit while the window shows the page.
    visit: Option<Visit>,
    /// The row the window left by View rule, by its model, which the next
    /// result brings back into sight.
    returning: Option<String>,
    /// That result is in: the window's next poll brings the row into sight.
    reveal_due: bool,
}

/// One visit: from the window coming to the page until it leaves.
struct Visit {
    id: u64,
    /// The routing provider the page is for.
    module: String,
    /// The connection the visit began over.
    epoch: Option<u64>,
    /// How many catalog lists had been published when the provider was
    /// last seen running.
    confirmed: u64,
    read: Read,
    /// The read the visit waits for, if any.
    waiting: Option<Waiting>,
    list_retry: ButtonWait,
    model_check: Option<ModelCheck>,
    /// The task and levels the result shown answers.
    answered: Option<Query>,
    /// Counts results, so View rule acts only on the result it was drawn on.
    evaluation: u64,
}

/// A report or refusal stays visible until this check answers. Only the
/// current result can open a setting for the rule that excluded a model.
struct ModelCheck {
    previous: ResultState,
    from_retry: bool,
    feedback: ButtonWait,
}

/// A read that is out.
struct Waiting {
    request: u64,
    /// The catalog as the window saw it when the read went out.
    names: u64,
    /// What a check asks; None for the list of tasks.
    query: Option<Query>,
}

impl Visit {
    /// The provider is gone or changed, or the connection broke: the list
    /// and any result go, and only Try again reads again.
    fn drop_all(&mut self) {
        self.read = Read::ListFailed;
        self.waiting = None;
        self.list_retry = ButtonWait::Ready;
        self.model_check = None;
        self.answered = None;
    }

    fn dropped(&self) -> bool {
        matches!(self.read, Read::ListFailed) && self.waiting.is_none() && self.answered.is_none()
    }

    /// The read out can't be trusted any more: it fails as a read with no
    /// answer does.
    fn refuse(&mut self, now: std::time::Instant) {
        self.waiting = None;
        if matches!(self.read, Read::ReadingTasks | Read::ListFailed) {
            self.read = Read::ListFailed;
            self.list_retry = self.list_retry.answered(now, true, true);
        } else {
            self.model_check = None;
            self.read.finish(Err(()));
        }
    }
}

/// The catalog and connection as the window sees them now.
struct Now {
    names: u64,
    epoch: Option<u64>,
    catalogs: u64,
    routing: Option<String>,
}

fn now(s: &App) -> Now {
    Now {
        names: Shown::version(&s.data.module_names),
        epoch: s.data.sign_ins_transport_epoch,
        catalogs: Shown::peek(&s.data.settings_check).catalogs(),
        routing: s.data.module_names.routing().map(str::to_owned),
    }
}

/// The provider whose Check a task window `window` shows, while a Settings
/// pane of the window shows it.
fn shown(s: &App, window: WindowId) -> Option<String> {
    match &views(s, window).page {
        Page::Check(module) if settings_pane(s, window).is_some() => Some(module.clone()),
        _ => None,
    }
}

/// The window leaves the page: an answer still out then finds no visit.
pub(super) fn leave(own: &mut Check) {
    own.visit = None;
}

/// Check a task's part of each frame's poll: ends the visit of a window
/// that left the page and begins one for a window that came to it, drops
/// what a changed provider or connection makes stale, hands each window
/// the answer to the read it waits for, and brings back into sight the
/// row this window left by View rule once its fresh result is in.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        changed |= follow(s, window);
    }
    for answer in Shown::quiet(&mut s.data.settings_check).take() {
        changed |= land(s, answer);
    }
    let window = s.windows.id_of(tx.window_key());
    let now = crate::gate::now(s);
    let mut feedback = ButtonWait::Ready;
    if let Some(visit) = &views(s, window).check.visit {
        feedback = visit.list_retry.advance(now);
        if feedback != visit.list_retry {
            views_mut(s, window)
                .check
                .visit
                .as_mut()
                .unwrap()
                .list_retry = feedback;
            changed = true;
        }
    }
    feedback.wake(now, RETRY_WAKE, tx);
    let check = views(s, window)
        .check
        .visit
        .as_ref()
        .and_then(|visit| visit.model_check.as_ref());
    let old = check.map_or(ButtonWait::Ready, |check| check.feedback);
    let next = old.advance(now);
    if next != old {
        if let Some(check) = views_mut(s, window)
            .check
            .visit
            .as_mut()
            .and_then(|visit| visit.model_check.as_mut())
        {
            check.feedback = next;
        }
        changed = true;
    }
    next.wake(now, CHECK_WAKE, tx);
    reveal(s, tx);
    changed
}

fn follow(s: &mut App, window: WindowId) -> bool {
    let module = shown(s, window);
    let held = views(s, window)
        .check
        .visit
        .as_ref()
        .map(|visit| visit.module.clone());
    match module {
        None if held.is_some() => {
            leave(&mut views_mut(s, window).check);
            true
        }
        None => false,
        Some(module) if held.as_ref() != Some(&module) => {
            start(s, window, module);
            true
        }
        Some(_) => verify(s, window),
    }
}

/// A visit begins: the list of tasks is read, when the page's module is
/// the running provider and the window may send; otherwise the page says
/// the list couldn't be read and offers Try again.
fn start(s: &mut App, window: WindowId, module: String) {
    let now = now(s);
    let send = now.routing.as_deref() == Some(module.as_str()) && reads::can_send(s, window);
    let inbox = Shown::quiet(&mut s.data.settings_check);
    let id = inbox.next();
    let request = send.then(|| inbox.next());
    views_mut(s, window).check.visit = Some(Visit {
        id,
        module,
        epoch: now.epoch,
        confirmed: now.catalogs,
        read: if send {
            Read::ReadingTasks
        } else {
            Read::ListFailed
        },
        waiting: request.map(|request| Waiting {
            request,
            names: now.names,
            query: None,
        }),
        list_retry: ButtonWait::Ready,
        model_check: None,
        answered: None,
        evaluation: 0,
    });
    if let Some(request) = request {
        reads::send(
            s,
            Call::Tasks {
                window,
                visit: id,
                request,
            },
        );
    }
}

/// Keeps window `window`'s visit true to the provider and connection. A
/// list published without the page's module running, another provider or
/// another connection drops the list and any result. Any catalog change
/// while a read is out refuses its answer, since it may come from a
/// provider that restarted. A result already shown stays across a catalog
/// change that finds the same provider running over the same connection.
fn verify(s: &mut App, window: WindowId) -> bool {
    let now = now(s);
    let Some(visit) = views(s, window).check.visit.as_ref() else {
        return false;
    };
    let here = now.routing.as_deref() == Some(visit.module.as_str());
    let lost = visit.epoch != now.epoch
        || (!here && (now.routing.is_some() || now.catalogs != visit.confirmed));
    let stale = visit
        .waiting
        .as_ref()
        .is_some_and(|waiting| waiting.names != now.names);
    let dropped = visit.dropped();
    if here && visit.confirmed != now.catalogs {
        // Only the poll reads this count; no line of the page shows it.
        let own = Shown::quiet(&mut s.windows.get_mut(window).panes.settings);
        if let Some(visit) = own.check.visit.as_mut() {
            visit.confirmed = now.catalogs;
        }
    }
    let feedback_time = crate::gate::now(s);
    let Some(visit) = ((lost && !dropped) || stale)
        .then(|| views_mut(s, window).check.visit.as_mut())
        .flatten()
    else {
        return false;
    };
    if lost {
        visit.drop_all();
    } else {
        visit.refuse(feedback_time);
    }
    true
}

/// Hands window `answer.window` the answer to the read it waits for, over
/// the catalog that read went out over. Any other answer is dropped.
fn land(s: &mut App, answer: Answer) -> bool {
    let Answer {
        window,
        visit,
        request,
        reply,
    } = answer;
    if !s.windows.has(window) {
        return false;
    }
    let names = Shown::version(&s.data.module_names);
    let own = &views(s, window).check;
    let Some(waiting) = own
        .visit
        .as_ref()
        .filter(|held| held.id == visit)
        .and_then(|held| held.waiting.as_ref())
        .filter(|waiting| waiting.request == request && waiting.names == names)
    else {
        return false;
    };
    let asked = waiting.query.clone();
    let selection = own.selection.clone();
    match (reply, asked) {
        (Reply::Tasks(tasks), None) => {
            let (read, query) = Read::listed(tasks.map_err(drop), &selection);
            let failed = matches!(read, Read::ListFailed);
            let now = crate::gate::now(s);
            let next = query.map(|query| (Shown::quiet(&mut s.data.settings_check).next(), query));
            let held = views_mut(s, window).check.visit.as_mut();
            if let Some(held) = held {
                held.list_retry = held.list_retry.answered(now, failed, failed);
                held.read = read;
                held.waiting = next.as_ref().map(|(request, query)| Waiting {
                    request: *request,
                    names,
                    query: Some(query.clone()),
                });
            }
            if let Some((request, query)) = next {
                reads::send(
                    s,
                    Call::Check {
                        window,
                        visit,
                        request,
                        query,
                    },
                );
            }
        }
        (Reply::Check(decision), Some(asked)) => {
            let ok = decision.is_ok();
            let check = &mut views_mut(s, window).check;
            if let Some(held) = check.visit.as_mut() {
                held.waiting = None;
                held.model_check = None;
                if held.read.finish(decision.map(Report::from).map_err(drop)) && ok {
                    held.answered = Some(asked);
                    held.evaluation += 1;
                    check.reveal_due = check.returning.is_some();
                }
            }
        }
        _ => return false,
    }
    true
}

/// Brings the row this window left by View rule back into sight once the
/// fresh result is in, where that result still has a row for its model.
fn reveal(s: &mut App, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    if !views(s, window).check.reveal_due {
        return;
    }
    let Some(pane) = settings_pane(s, window) else {
        return;
    };
    let own = &views(s, window).check;
    let at = own
        .returning
        .as_deref()
        .zip(current(own))
        .and_then(|(route, report)| report.position(route));
    // Neither is drawn: they only say what to bring into sight.
    let own = &mut Shown::quiet(&mut s.windows.get_mut(window).panes.settings).check;
    own.reveal_due = false;
    own.returning = None;
    if let Some(at) = at {
        tx.scroll_into_view_in(scroll(pane, "page"), line_key(pane, Line::Other(at)));
    }
}

/// The result window state `own` shows: only the answer to the task and
/// levels it shows now.
fn current(own: &Check) -> Option<&Report> {
    let visit = own.visit.as_ref()?;
    let Read::Listed {
        tasks,
        result: ResultState::Ready(report),
    } = &visit.read
    else {
        return None;
    };
    (visit.answered.is_some() && visit.answered == own.selection.query(tasks)).then_some(report)
}

fn displayed(own: &Check) -> Option<&Report> {
    match own.visit.as_ref()?.model_check.as_ref() {
        Some(ModelCheck {
            previous: ResultState::Ready(report),
            ..
        }) => Some(report),
        _ => current(own),
    }
}

/// Whether window `window` may read for the page of `module` now: that
/// module is the running provider, and the window is one the person uses,
/// with a connection to read over.
fn may_read(s: &App, window: WindowId, module: &str) -> bool {
    s.data.module_names.routing() == Some(module) && reads::can_send(s, window)
}

/// Whether Check again would check something now: the list is read, the
/// window's task is on it and no check is out; or the list couldn't be
/// read, when it starts the visit again.
fn checkable(own: &Check) -> bool {
    let Some(visit) = &own.visit else {
        return false;
    };
    if visit.waiting.is_some() || visit.list_retry.busy() {
        return false;
    }
    match &visit.read {
        Read::ListFailed => true,
        Read::Listed { tasks, result } => {
            !matches!(result, ResultState::Checking) && own.selection.query(tasks).is_some()
        }
        Read::ReadingTasks => false,
    }
}

/// Try again leaves the reason the list couldn't be read in sight until
/// there's a new answer. Otherwise it checks the selected task at the
/// selected reasoning and judgment levels.
fn check_again(s: &mut App, from_retry: bool, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let Some(module) = shown(s, window) else {
        return;
    };
    if !may_read(s, window, &module) || !checkable(&views(s, window).check) {
        return;
    }
    if views(s, window)
        .check
        .visit
        .as_ref()
        .is_some_and(|visit| matches!(visit.read, Read::ListFailed))
    {
        start(s, window, module);
        let now = crate::gate::now(s);
        if let Some(visit) = views_mut(s, window).check.visit.as_mut()
            && visit.waiting.is_some()
        {
            visit.read = Read::ListFailed;
            visit.list_retry = ButtonWait::start(now);
            visit.list_retry.wake(now, RETRY_WAKE, tx);
        }
        return;
    }
    let names = Shown::version(&s.data.module_names);
    let request = Shown::quiet(&mut s.data.settings_check).next();
    let now = crate::gate::now(s);
    let check = &mut views_mut(s, window).check;
    let Some(visit) = check.visit.as_mut() else {
        return;
    };
    let Some((query, previous)) = visit.read.check_with_previous(&check.selection) else {
        return;
    };
    let feedback = ButtonWait::start(now);
    feedback.wake(now, CHECK_WAKE, tx);
    visit.model_check = Some(ModelCheck {
        previous,
        from_retry,
        feedback,
    });
    visit.waiting = Some(Waiting {
        request,
        names,
        query: Some(query.clone()),
    });
    visit.answered = None;
    let id = visit.id;
    reads::send(
        s,
        Call::Check {
            window,
            visit: id,
            request,
            query,
        },
    );
}

/// The person picked another task or level: the page shows it at once,
/// and the result shown or the check out no longer answers it. The list
/// still being read is kept; it checks the new choice when it lands.
fn choose(s: &mut App, tx: &mut Tx, change: impl FnOnce(&mut Selection)) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    if shown(s, window).is_none() {
        return;
    }
    let mut selection = views(s, window).check.selection.clone();
    change(&mut selection);
    if selection == views(s, window).check.selection {
        return;
    }
    let check = &mut views_mut(s, window).check;
    check.selection = selection;
    if let Some(visit) = &mut check.visit {
        if visit
            .waiting
            .as_ref()
            .is_some_and(|waiting| waiting.query.is_some())
        {
            visit.waiting = None;
        }
        visit.read.changed(&check.selection);
        visit.model_check = None;
        visit.answered = None;
    }
}

/// The menu a level is chosen in.
#[derive(Clone, Copy)]
enum Menu {
    Reasoning,
    Judgment,
}

impl Menu {
    fn name(self) -> &'static str {
        match self {
            Self::Reasoning => rules::REASONING,
            Self::Judgment => rules::JUDGMENT,
        }
    }

    fn of(self, selection: &Selection) -> u8 {
        match self {
            Self::Reasoning => selection.reasoning,
            Self::Judgment => selection.judgment,
        }
    }

    fn set(self, selection: &mut Selection, level: u8) {
        match self {
            Self::Reasoning => selection.reasoning = level,
            Self::Judgment => selection.judgment = level,
        }
    }

    fn key(self, pane: u64) -> String {
        let name = match self {
            Self::Reasoning => "reasoning",
            Self::Judgment => "judgment",
        };
        format!("settings-check-{name}-{pane}")
    }
}

/// The key of the link beside the Routing page's Accounts heading.
pub(super) fn link_key(pane: u64) -> String {
    format!("settings-check-link-{pane}")
}

pub(super) fn task_key(pane: u64) -> String {
    format!("settings-check-task-{pane}")
}

pub(super) fn check_key(pane: u64) -> String {
    format!("settings-check-again-{pane}")
}

pub(super) fn retry_key(pane: u64) -> String {
    format!("settings-check-retry-{pane}")
}

/// The key of View rule on the `at`th of the other models.
pub(super) fn rule_key(pane: u64, at: usize) -> String {
    format!("settings-check-rule-{pane}-{at}")
}

fn list_key(pane: u64) -> String {
    format!("settings-check-list-{pane}")
}

/// The link beside the Routing page's Accounts heading, which opens Check
/// a task for that page's module while it is the running provider.
pub(super) fn link(s: &App, pane: u64, module: &str) -> El {
    let p = &s.palette;
    let module = module.to_owned();
    let face = row()
        .role("link")
        .label(rules::TITLE)
        .focusable(true)
        .min_w(0.)
        .gap(S6)
        .center_y()
        .child(icon(&crate::icons::SEARCH, GLYPH, p.link_ink).a11y_hidden())
        .child(styled(rules::TITLE, LABEL, p.link_ink).nowrap());
    fields::activate(face, link_key(pane), move |s: &mut App, tx: &mut Tx| {
        if super::routing::role(s, &module).page() {
            super::go(s, pane, Page::Check(module.clone()), tx);
        }
    })
}

/// One line of the page, built only near sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// What the page checks, under its title.
    About,
    /// The three menus and Check again.
    Menus,
    /// What the page says in place of a result.
    Status,
    /// The heading over a card: Model choice or Other models.
    Heading(&'static str),
    /// The model chosen.
    Choice,
    /// A completed check that chose no model.
    NoPick,
    /// The sign-in, which is chosen only when a request starts.
    Account,
    /// Another model, by its place among them.
    Other(usize),
    /// What an estimate covers, under a result that shows one.
    Estimate,
}

fn lines(own: &Check) -> Vec<Line> {
    let mut lines = vec![Line::About, Line::Menus];
    let Some(report) = displayed(own) else {
        lines.push(Line::Status);
        return lines;
    };
    lines.push(Line::Heading(rules::MODEL_CHOICE));
    if report.choice(&[]).is_some() {
        lines.extend([Line::Choice, Line::Account]);
    } else {
        lines.push(Line::NoPick);
    }
    let others = report.other_count();
    if others > 0 {
        lines.push(Line::Heading(rules::OTHER_MODELS));
        lines.extend((0..others).map(Line::Other));
    }
    if report.estimates() {
        lines.push(Line::Estimate);
    }
    lines
}

fn line_key(pane: u64, line: Line) -> String {
    match line {
        Line::About => format!("settings-check-about-{pane}"),
        Line::Menus => format!("settings-check-menus-{pane}"),
        Line::Status => format!("settings-check-status-{pane}"),
        Line::Heading(title) if title == rules::MODEL_CHOICE => {
            format!("settings-check-choice-heading-{pane}")
        }
        Line::Heading(_) => format!("settings-check-others-heading-{pane}"),
        Line::Choice => format!("settings-check-choice-{pane}"),
        Line::NoPick => format!("settings-check-no-pick-{pane}"),
        Line::Account => format!("settings-check-account-{pane}"),
        Line::Other(at) => format!("settings-check-other-{pane}-{at}"),
        Line::Estimate => format!("settings-check-estimate-{pane}"),
    }
}

/// The page under its title: its lines in one list, built only near
/// sight, so a result with thousands of excluded models mounts a few rows.
pub(super) fn page(s: &InWindow, pane: u64, module: &str) -> El {
    let window = s.id();
    let own = &views(s, window).check;
    let lines = Rc::new(lines(own));
    let keys = lines.clone();
    let visit = own.visit.as_ref().map(|visit| (visit.id, visit.evaluation));
    let version = format!("check#{module}#{visit:?}#{}", lines.len());
    let module = module.to_owned();
    col()
        .key(list_key(pane))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            LINE_GUESS,
            move |_: &App, i| line_key(pane, keys[i]).into(),
            move |s, i| draw(s, window, pane, &module, lines[i]),
        )
        .virtual_rows_version(&version)
}

fn draw(s: &App, window: WindowId, pane: u64, module: &str, line: Line) -> El {
    let p = &s.palette;
    let own = &views(s, window).check;
    let models = Driver::models(&s.data).unwrap_or_default();
    let face = match line {
        Line::About => styled(rules::EXPLANATION, TEXT, p.ink_2)
            .min_w(0.)
            .wrap()
            .pb(S12),
        Line::Menus => menus(s, window, pane, module),
        Line::Status => status(s, window, pane, module),
        Line::Heading(title) => styled(title, HEADING, p.ink)
            .role("heading")
            .label(title)
            .min_w(0.)
            .wrap_anywhere()
            .pt(super::pages::SECTION_GAP)
            .pb(S10),
        Line::Choice => displayed(own)
            .and_then(|report| report.choice(models))
            .map_or_else(rune::el, |choice| {
                frame(
                    model_row(
                        choice.name,
                        &choice.explanation,
                        end_words(choice.label, s),
                        s,
                    ),
                    Edge::at(0, 2),
                    p,
                )
            }),
        Line::Account => frame(
            model_row(
                rules::ACCOUNT_TITLE,
                rules::ACCOUNT,
                end_words(rules::NOT_PREDICTED, s),
                s,
            ),
            Edge::at(1, 2),
            p,
        ),
        Line::NoPick => frame(
            row()
                .w_full()
                .min_w(0.)
                .min_h(SETTINGS_ROW_MIN)
                .px(S16)
                .py(S12)
                .center_y()
                .child(styled(rules::NO_PICK, TEXT, p.ink_2).min_w(0.).wrap()),
            Edge::at(0, 1),
            p,
        ),
        Line::Other(at) => other(s, window, pane, module, at),
        Line::Estimate => row()
            .w_full()
            .min_w(0.)
            .pt(S12)
            .gap(S8)
            .items_start()
            .child(icon(&crate::icons::INFO, GLYPH, p.ink_3).a11y_hidden())
            .child(
                styled(rules::PRICING, TEXT, p.ink_2)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            ),
    };
    if !matches!(line, Line::About | Line::Menus | Line::Status)
        && own
            .visit
            .as_ref()
            .is_some_and(|visit| visit.model_check.is_some())
    {
        face.opacity(0.55)
    } else {
        face
    }
}

/// A model's row on its card: its name and what it says, with its billing,
/// Excluded or View rule at its end.
fn model_row(name: &str, about: &str, end: Option<El>, s: &App) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .pl(S16)
        .pr(S16)
        .py(S12)
        .gap(S16)
        .center_y()
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                // A model's name is never cut short: two can differ only
                // at their ends.
                .child(styled(name, LABEL, p.ink).min_w(0.).wrap_anywhere())
                .children(
                    (!about.is_empty()).then(|| styled(about, TEXT, p.ink_3).min_w(0.).wrap()),
                ),
        )
        .children(end)
}

fn end_words(words: &str, s: &App) -> Option<El> {
    (!words.is_empty()).then(|| styled(words, TEXT, s.palette.ink_2).nowrap())
}

/// The `at`th of the other models, eligible ones first. An exclusion whose
/// rule the editor can open offers View rule in place of Excluded.
fn other(s: &App, window: WindowId, pane: u64, module: &str, at: usize) -> El {
    let own = &views(s, window).check;
    let models = Driver::models(&s.data).unwrap_or_default();
    let (Some(visit), Some(report)) = (own.visit.as_ref(), displayed(own)) else {
        return rune::el();
    };
    let Some(shown) = report.other(at, models) else {
        return rune::el();
    };
    let end = match shown.rule.filter(|rule| offers(s, module, rule)) {
        Some(rule) => Some(rule_link(
            s,
            pane,
            Drawn {
                visit: visit.id,
                evaluation: visit.evaluation,
                at,
                route: shown.route.to_owned(),
                rule: rule.to_owned(),
            },
            shown.name,
        )),
        None => end_words(shown.label, s),
    };
    frame(
        model_row(shown.name, &shown.explanation, end, s),
        Edge::at(at, report.other_count()),
        &s.palette,
    )
}

/// The row View rule was drawn on: its visit and result, its place, and
/// its model and rule.
#[derive(Clone)]
struct Drawn {
    visit: u64,
    evaluation: u64,
    at: usize,
    route: String,
    rule: String,
}

/// Whether View rule may open `rule` on the page of `module`: the module is
/// the running provider, its settings are managed here, and its schema as
/// read now holds exactly one setting at that pointer, which Everywhere can
/// change.
fn offers(s: &App, module: &str, rule: &str) -> bool {
    s.data.module_names.routing() == Some(module)
        && settings_rules::module_row(&s.data.settings, module).is_some_and(|row| row.gated)
        && matches!(
            s.data.settings.schemas.get(module),
            Some(Ok(schema)) if rules::opens_rule(schema, rule)
        )
}

fn rule_link(s: &App, pane: u64, drawn: Drawn, name: &str) -> El {
    let p = &s.palette;
    let face = row()
        .role("link")
        .label(format!("{}: {name}", rules::VIEW_RULE))
        .focusable(true)
        .gap(S4)
        .center_y()
        .child(styled(rules::VIEW_RULE, LABEL, p.ink_2).nowrap())
        .child(icon(&crate::icons::CHEVRON_RIGHT, GLYPH, p.ink_3).a11y_hidden());
    fields::activate(
        face,
        rule_key(pane, drawn.at),
        move |s: &mut App, tx: &mut Tx| follow_rule(s, pane, &drawn, tx),
    )
}

/// View rule: opens the exact setting at Everywhere, revealed whatever the
/// depth switch shows, as one step in the window's history. Only while the
/// row still belongs to the result it was drawn on and the setting can
/// still be opened; Back then returns to the page, which checks again and
/// brings the row back into sight.
fn follow_rule(s: &mut App, pane: u64, drawn: &Drawn, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let Some(module) = shown(s, window) else {
        return;
    };
    let own = &views(s, window).check;
    let same = own
        .visit
        .as_ref()
        .is_some_and(|visit| visit.id == drawn.visit && visit.evaluation == drawn.evaluation)
        && current(own)
            .and_then(|report| report.other(drawn.at, &[]))
            .is_some_and(|row| row.route == drawn.route && row.rule == Some(drawn.rule.as_str()));
    if !same || !offers(s, &module, &drawn.rule) {
        return;
    }
    // Not drawn: it only says which row to bring back into sight.
    Shown::quiet(&mut s.windows.get_mut(window).panes.settings)
        .check
        .returning = Some(drawn.route.clone());
    super::places::keep(s, window);
    if views(s, window).level != Level::User {
        set_level(s, window, Level::User);
    }
    super::search_page::setting(s, pane, window, &module, &drawn.rule, tx);
}

/// The three menus, which wrap among themselves on a narrow page, and
/// Check again at the row's end.
fn menus(s: &App, window: WindowId, pane: u64, module: &str) -> El {
    let own = &views(s, window).check;
    let tasks = match own.visit.as_ref().map(|visit| &visit.read) {
        Some(Read::Listed { tasks, .. }) => Some(tasks),
        _ => None,
    };
    // A task the list lacks is never shown as chosen, nor replaced.
    let unlisted = tasks.is_some_and(|tasks| !tasks.iter().any(|t| t.id == own.selection.task));
    let (shown_task, spoken) = if unlisted {
        (rules::TASK.to_owned(), rules::TASK.to_owned())
    } else {
        // Before the list is read the task has no title yet.
        let untitled = Task {
            id: own.selection.task.clone(),
            title: None,
        };
        let task = tasks
            .and_then(|tasks| tasks.iter().find(|t| t.id == own.selection.task))
            .unwrap_or(&untitled);
        (rules::task_words(task).to_owned(), rules::task_spoken(task))
    };
    let task = menu(
        s,
        window,
        task_key(pane),
        &shown_task,
        spoken,
        tasks.is_some_and(|tasks| !tasks.is_empty()),
        move |s: &mut App, tx: &mut Tx| open_tasks(s, pane, tx),
    );
    let levels = [Menu::Reasoning, Menu::Judgment].map(|which| {
        let words = rules::level_words(which.name(), which.of(&own.selection));
        menu(
            s,
            window,
            which.key(pane),
            &words,
            words.clone(),
            true,
            move |s: &mut App, tx: &mut Tx| open_level(s, pane, which, tx),
        )
    });
    let enabled = may_read(s, window, module) && checkable(own);
    let waiting = model_feedback(own, false);
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            row()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .flex_wrap()
                .gap(S8)
                .center_y()
                .child(task)
                .children(levels),
        )
        .child(button(
            s,
            check_key(pane),
            rules::CHECK_AGAIN,
            enabled,
            false,
            waiting,
        ))
}

/// A menu's button, which takes no press while it has nothing to offer.
fn menu(
    s: &App,
    window: WindowId,
    key: String,
    shown: &str,
    spoken: String,
    enabled: bool,
    open: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let expanded = picker::open_from(s, window, &key);
    let face = picker::button(s, key, shown, None, spoken, expanded, open);
    if enabled {
        face
    } else {
        face.disabled(true)
            .focusable(false)
            .cursor(hand_if(false))
            .opacity(DIMMED)
    }
}

/// Check again, or Try again beside a failure: both check, or read the
/// list again, and take no press while they can't.
fn button(
    s: &App,
    key: String,
    words: &'static str,
    enabled: bool,
    from_retry: bool,
    waiting: ButtonWait,
) -> El {
    let (weight, size) = (Weight::Plain, Size::Compact);
    let reserve = longer_label(words, rules::CHECKING, weight, size);
    if waiting.busy() {
        return waiting_face(
            &s.palette,
            reserve,
            waiting.words(words, rules::CHECKING),
            weight,
            size,
            240.,
        )
        .0
        .label(words)
        .focus_on_press()
        .min_w(0.)
        .shrink()
        .key(key);
    }
    let face = fields::command(&s.palette, words, weight, size, enabled)
        .w(width(reserve, weight, size, false));
    if enabled {
        fields::activate(face, key, move |s, tx| check_again(s, from_retry, tx))
    } else {
        face.key(key)
    }
}

fn model_feedback(own: &Check, from_retry: bool) -> ButtonWait {
    own.visit
        .as_ref()
        .and_then(|visit| visit.model_check.as_ref())
        .filter(|check| check.from_retry == from_retry)
        .map_or(ButtonWait::Ready, |check| check.feedback)
}

/// What the page says while it has no result to show.
fn status(s: &App, window: WindowId, pane: u64, module: &str) -> El {
    let p = &s.palette;
    let own = &views(s, window).check;
    let (words, retry) = said(own);
    let enabled = retry && may_read(s, window, module) && checkable(own);
    let list_wait = own
        .visit
        .as_ref()
        .map_or_else(ButtonWait::default, |visit| visit.list_retry);
    let model_wait = model_feedback(own, true);
    let wait = if list_wait.busy() {
        list_wait
    } else {
        model_wait
    };
    let held = own
        .visit
        .as_ref()
        .is_some_and(|visit| visit.model_check.is_some())
        || list_wait.busy();
    row()
        .w_full()
        .min_w(0.)
        .pt(S16)
        .gap(S12)
        .center_y()
        .flex_wrap()
        .child(
            styled(words, TEXT, p.ink_2)
                .role("status")
                .label(words)
                .min_w(0.)
                .shrink()
                .opacity(if held { 0.55 } else { 1. })
                .wrap(),
        )
        .children(retry.then(|| button(s, retry_key(pane), rules::TRY_AGAIN, enabled, true, wait)))
}

/// The words in place of a result, and whether Try again goes with them.
fn said(own: &Check) -> (&'static str, bool) {
    if let Some(check) = own
        .visit
        .as_ref()
        .and_then(|visit| visit.model_check.as_ref())
    {
        return match check.previous {
            ResultState::Failed => (rules::CHECK_FAILED, true),
            ResultState::Changed => (rules::CHANGED, false),
            _ => (rules::CHECKING, false),
        };
    }
    match own.visit.as_ref().map(|visit| &visit.read) {
        None | Some(Read::ReadingTasks) => (rules::CHECKING, false),
        Some(Read::ListFailed) => (rules::LIST_FAILED, true),
        Some(Read::Listed { tasks, result }) => match result {
            ResultState::Checking => (rules::CHECKING, false),
            ResultState::ChooseTask if tasks.is_empty() => (rules::NO_TASKS, false),
            ResultState::ChooseTask => (rules::CHOOSE_TASK, false),
            ResultState::Failed => (rules::CHECK_FAILED, true),
            ResultState::Changed | ResultState::Ready(_) => (rules::CHANGED, false),
        },
    }
}

/// Opens the Task menu: the tasks Routing returned, by the title Routing
/// gave each exact id, else by its known name, else by the exact id, each
/// on as many lines as it needs.
fn open_tasks(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let own = &views(s, window).check;
    let Some(Read::Listed { tasks, .. }) = own.visit.as_ref().map(|visit| &visit.read) else {
        return;
    };
    let tasks = tasks.clone();
    let picked = tasks.iter().position(|task| task.id == own.selection.task);
    let rows = tasks
        .iter()
        .map(|task| picker::Row {
            line: None,
            label: rules::task_words(task).to_owned(),
            lead: Lead::Named {
                kind: rules::TASK,
                parent: None,
            },
            mark: None,
        })
        .collect();
    let opened = Opened::new(
        task_key(pane),
        Words {
            list: rules::TASKS_LIST,
            find: rules::FIND_TASK,
            none: rules::NO_TASK_MATCHES,
        },
        rows,
        picked,
        move |s, at, tx| {
            if let Some(task) = tasks.get(at).map(|task| task.id.clone()) {
                choose(s, tx, move |selection| selection.task = task);
            }
        },
    )
    .panel(SETTINGS_SCOPE_WIDTH, Align::Start);
    picker::open(s, opened, tx);
}

/// Opens a level menu: every whole number from 0 to 100.
fn open_level(s: &mut App, pane: u64, which: Menu, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let current = which.of(&views(s, window).check.selection);
    let levels: Vec<u8> = rules::LEVELS.collect();
    let rows = levels
        .iter()
        .map(|level| picker::Row {
            line: None,
            label: level.to_string(),
            lead: Lead::Mark(&super::nav::NO_GLYPH),
            mark: None,
        })
        .collect();
    let opened = Opened::new(
        which.key(pane),
        Words {
            list: which.name(),
            find: rules::FIND_LEVEL,
            none: rules::NO_LEVEL_MATCHES,
        },
        rows,
        levels.iter().position(|level| *level == current),
        move |s, at, tx| {
            if let Some(&level) = levels.get(at) {
                choose(s, tx, move |selection| which.set(selection, level));
            }
        },
    )
    .panel(SETTINGS_SCOPE_WIDTH, Align::Start);
    picker::open(s, opened, tx);
}

/// What a scene of Check a task shows in its one window: the list Routing
/// returned, the answer to the window's task and levels (or none yet, or a
/// failed check), then, with `then`, the choice the person moved to after
/// it. A scene sends nothing: its visit waits for no read.
pub(super) fn sample(
    s: &mut App,
    module: &str,
    selection: Selection,
    tasks: Result<Vec<Task>, ()>,
    answer: Option<Result<alfonso_core::wire::route_preview::Decision, ()>>,
    then: Option<Selection>,
) {
    let window = s.windows.first_id();
    let now = now(s);
    let (mut read, query) = Read::listed(tasks, &selection);
    let mut answered = None;
    if let Some(answer) = answer {
        let ok = answer.is_ok();
        if read.finish(answer.map(Report::from)) && ok {
            answered = query;
        }
    }
    let mut own = Check {
        selection,
        visit: Some(Visit {
            id: 0,
            module: module.to_owned(),
            epoch: now.epoch,
            confirmed: now.catalogs,
            read,
            waiting: None,
            list_retry: ButtonWait::Ready,
            model_check: None,
            answered,
            evaluation: 1,
        }),
        returning: None,
        reveal_due: false,
    };
    if let (Some(then), Some(visit)) = (then, own.visit.as_mut()) {
        own.selection = then;
        visit.read.changed(&own.selection);
        visit.answered = None;
    }
    views_mut(s, window).check = own;
}

#[cfg(test)]
impl Check {
    /// The task and levels the window shows.
    pub(super) fn selection(&self) -> &Selection {
        &self.selection
    }

    /// What the page shows in place of its lines under the menus: the
    /// sentence of [`said`], or Model choice once a result is shown.
    pub(super) fn showing(&self) -> &'static str {
        if current(self).is_some() {
            rules::MODEL_CHOICE
        } else {
            said(self).0
        }
    }
}

/// The keys of the two level menus' buttons.
#[cfg(test)]
pub(super) fn level_keys(pane: u64) -> [String; 2] {
    [Menu::Reasoning.key(pane), Menu::Judgment.key(pane)]
}

/// View rule as window `window` draws it on the `at`th other model now, to
/// press later as a press left over from that frame would arrive.
#[cfg(test)]
pub(super) struct HeldRule(Drawn);

#[cfg(test)]
pub(super) fn hold_rule(s: &App, window: WindowId, at: usize) -> Option<HeldRule> {
    let own = &views(s, window).check;
    let visit = own.visit.as_ref()?;
    let shown = current(own)?.other(at, &[])?;
    Some(HeldRule(Drawn {
        visit: visit.id,
        evaluation: visit.evaluation,
        at,
        route: shown.route.to_owned(),
        rule: shown.rule?.to_owned(),
    }))
}

#[cfg(test)]
pub(super) fn press_held(s: &mut App, pane: u64, held: &HeldRule, tx: &mut Tx) {
    follow_rule(s, pane, &held.0, tx);
}
