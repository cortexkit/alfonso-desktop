//! One window's receiving editor. Assignments and pending commits outlive
//! this editor and are shared with other windows that show the same Fonso.

mod draw;
mod rule_box;
mod scenes;
#[cfg(test)]
tests_in! { details: mod tests; }

use alfonso_core::gate::Operation;
use alfonso_core::panes::details_dialog::mail::{
    self as rules, Action, Address, Change, Editing, Facts, GapSeen, Outcome, Prepare, Prepared,
    Refusal, Request, Review, Status, Target,
};
use alfonso_core::panes::details_dialog::window::{self as detail, Part};
use rune::{TextEdit, Tx};

use super::{Opened, opened, opened_mut};
use crate::dialog::{Confirmation, Dialog};
use crate::source::mail::{self, SignInIntent};
use crate::state::{App, Which, WindowId};
use crate::ui::picker;

pub(in crate::dialog) use draw::draw_help;
pub(super) use draw::{assign, content, inside};
pub(in crate::dialog::details) use scenes::SCENES;

const ASSIGN: &str = "mail-assign-address";
const FINAL: &str = "mail-final";
const RETRY: &str = "mail-retry-review";
const COUNTS: &str = "mail-what-counts";
const COUNTS_SHEET: &str = "mail-what-counts-sheet";
const COMMIT_WAKE: rune::WakeKey = rune::WakeKey::new(0x4d41_494c_434f_4d4d);

#[derive(Default)]
pub(super) struct Page {
    editor: Option<Editor>,
    picker_facts: Option<u64>,
}

struct Editor {
    change: Editing,
    from: TextEdit,
    subject: TextEdit,
    attempt: Option<(u64, Facts, Prepare)>,
    review: Option<Review>,
    refusal: Option<Refusal>,
    help: bool,
    sent: Option<String>,
    feedback: crate::ui::action::Waiting,
}

impl Editor {
    fn new(target: Target) -> Self {
        let change = Editing::new(target);
        Self {
            subject: TextEdit::new(change.draft.subject.as_deref().unwrap_or("")),
            from: TextEdit::new(""),
            change,
            attempt: None,
            review: None,
            refusal: None,
            help: false,
            sent: None,
            feedback: Default::default(),
        }
    }

    fn invalidate(&mut self) {
        self.attempt = None;
        self.review = None;
        self.refusal = None;
    }
}

impl Page {
    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }

    pub fn dirty(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.sent.is_none() && editor.change.dirty())
    }
}

pub(super) fn local(s: &App, opened: &Opened) -> bool {
    s.data.mail.available() && !opened.left(s) && mail::held_here(s, opened.agent())
}

fn shown(s: &App, which: impl Which) -> Option<&Opened> {
    let opened = opened(s, which)?;
    (opened.window.part == Part::Mail && local(s, opened)).then_some(opened)
}

pub(crate) fn result_agent(s: &App, window: WindowId) -> Option<&str> {
    shown(s, window)
        .filter(|opened| opened.window.closing.is_none())
        .map(Opened::agent)
}

pub(crate) fn list_shown(s: &App, window: WindowId, agent: &str, opening: &str) -> bool {
    s.windows.has(window)
        && !s.windows.get(window).gate.looks_only()
        && shown(s, window).is_some_and(|shown| {
            shown.agent() == agent && shown.opening == opening && shown.window.mail.editor.is_none()
        })
}

fn editor_mut(s: &mut App, which: impl Which) -> Option<&mut Editor> {
    shown(s, which)?;
    opened_mut(s, which)?.window.mail.editor.as_mut()
}

fn name<'a>(s: &'a App, opened: &'a Opened) -> &'a str {
    &s.agent(opened.agent()).unwrap_or(&opened.original).name
}

fn reading_only(s: &App, tx: &Tx) -> bool {
    s.run().looks_only()
        || s.run().draws_pictures()
        || s.windows.get(tx.window_key()).gate.looks_only()
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = shown(s, which) else {
        tx.cancel_wake(COMMIT_WAKE);
        return false;
    };
    if reading_only(s, tx) {
        return false;
    }
    let agent = opened.agent().to_owned();
    if s.data
        .mail
        .inbox(&agent)
        .is_none_or(|inbox| matches!(inbox.assignments, rules::Read::Unread))
    {
        mail::refresh(s, &agent);
        return false;
    }
    let Some(inbox) = s.data.mail.inbox(&agent) else {
        return false;
    };
    let Some(overview) = inbox.overview.as_ref() else {
        return false;
    };
    let facts = inbox.facts;
    if opened.window.mail.picker_facts != Some(facts.addresses)
        && picker::open_from(s, which, ASSIGN)
    {
        let picker = draw::addresses(s, opened, which);
        picker::refresh(s, picker, Some, tx);
        if let Some(opened) = opened_mut(s, which) {
            opened.window.mail.picker_facts = Some(facts.addresses);
        }
        return true;
    }
    let Some(editor) = &opened.window.mail.editor else {
        tx.cancel_wake(COMMIT_WAKE);
        return false;
    };
    if let Some(id) = &editor.sent {
        let now = crate::gate::now(s);
        let previous = editor.feedback;
        return match inbox.result.as_ref().filter(|(result, _)| id == result) {
            Some((_, Outcome::Done)) if inbox.sent.is_none() => {
                tx.cancel_wake(COMMIT_WAKE);
                return_to_list(s, tx);
                true
            }
            Some((_, Outcome::NotDone(refusal))) => {
                tx.cancel_wake(COMMIT_WAKE);
                let refusal = refusal.clone().unwrap_or(Refusal::Other);
                if let Some(editor) = editor_mut(s, which) {
                    editor.sent = None;
                    editor.feedback = Default::default();
                    editor.invalidate();
                    editor.refusal = Some(refusal);
                }
                true
            }
            _ => {
                let feedback = if draw::commit_waits(inbox) {
                    previous.advance(now)
                } else {
                    Default::default()
                };
                feedback.wake(now, COMMIT_WAKE, tx);
                if feedback != previous
                    && let Some(editor) = editor_mut(s, which)
                {
                    editor.feedback = feedback;
                    true
                } else {
                    false
                }
            }
        };
    }
    let changed = editor.change.target.changed(overview, &inbox.addresses);
    if changed.is_some()
        && !editor.change.dirty()
        && !editor.change.unassign
        && let Target::Existing(old) = &editor.change.target
    {
        if let Some(current) = overview.assignment(&old.key.assignment_id).cloned() {
            if let Some(editor) = editor_mut(s, which) {
                *editor = Editor::new(Target::Existing(Box::new(current)));
            }
        } else {
            return_to_list(s, tx);
        }
        return true;
    }
    let request = (changed.is_none() && inbox.sent.is_none() && inbox.assignments.known())
        .then(|| editor.change.prepare(&agent, overview.limits))
        .flatten();
    let previous = editor
        .attempt
        .as_ref()
        .map(|(_, held, request)| (*held, request));
    // A retry is one read for this draft. If the facts change while it is
    // pending, let the person ask again instead of sending a replacement.
    let current = request.as_ref().map(|request| (facts, request));
    if editor.refusal == Some(Refusal::Other) && previous.is_some() && previous == current {
        return false;
    }
    let request = request.filter(|_| editor.refusal.is_none());
    if previous == request.as_ref().map(|request| (facts, request)) {
        return false;
    }
    if request.is_none() && editor.attempt.is_none() && editor.review.is_none() {
        return false;
    }
    let attempt = request.map(|request| {
        let ticket = s
            .data
            .mail
            .send(&agent, Request::Prepare(request.clone()), Some(which));
        (ticket, facts, request)
    });
    if let Some(editor) = editor_mut(s, which) {
        editor.attempt = attempt;
        editor.review = None;
    }
    true
}

fn retry_review(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = shown(s, window) else {
        return;
    };
    if reading_only(s, tx) || opened.window.closing.is_some() {
        return;
    }
    let agent = opened.agent().to_owned();
    let Some(editor) = &opened.window.mail.editor else {
        return;
    };
    let Some(inbox) = s.data.mail.inbox(&agent) else {
        return;
    };
    let Some(overview) = inbox.overview.as_ref() else {
        return;
    };
    if editor.refusal != Some(Refusal::Other)
        || editor.attempt.is_some()
        || editor.sent.is_some()
        || editor.help
        || inbox.sent.is_some()
        || !inbox.assignments.known()
        || editor
            .change
            .target
            .changed(overview, &inbox.addresses)
            .is_some()
    {
        return;
    }
    let Some(request) = editor.change.prepare(&agent, overview.limits) else {
        return;
    };
    let facts = inbox.facts;
    let ticket = s
        .data
        .mail
        .send(&agent, Request::Prepare(request.clone()), Some(window));
    if let Some(editor) = editor_mut(s, window) {
        editor.attempt = Some((ticket, facts, request));
    }
    tx.instant();
}

pub(crate) fn prepared(
    s: &mut App,
    window: WindowId,
    ticket: u64,
    answer: Result<Prepared, Refusal>,
) {
    if !s.windows.has(window) {
        return;
    }
    let Some(opened) = shown(s, window) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let Some(inbox) = s.data.mail.inbox(&agent) else {
        return;
    };
    let Some(editor) = &opened.window.mail.editor else {
        return;
    };
    let Some((sent, facts, request)) = &editor.attempt else {
        return;
    };
    if *sent != ticket || *facts != inbox.facts || inbox.sent.is_some() {
        return;
    }
    let answer = answer.and_then(|prepared| {
        Review::take(prepared, request, &editor.change.target, *facts, ticket)
            .ok_or(Refusal::Changed)
    });
    let refresh = matches!(answer, Err(Refusal::Changed | Refusal::AddressTaken { .. }));
    if let Some(editor) = editor_mut(s, window) {
        match answer {
            Ok(review) => {
                editor.refusal = None;
                editor.review = Some(review);
            }
            Err(refusal) => {
                editor.invalidate();
                editor.refusal = Some(refusal);
            }
        }
    }
    if refresh {
        mail::refresh(s, &agent);
    }
}

fn review_press(s: &mut App, drawn: &Review, drawn_name: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = shown(s, which) else {
        return;
    };
    if opened.window.closing.is_some() || reading_only(s, tx) || name(s, opened) != drawn_name {
        return;
    }
    let agent = opened.agent().to_owned();
    let Some(editor) = &opened.window.mail.editor else {
        return;
    };
    let Some(inbox) = s.data.mail.inbox(&agent) else {
        return;
    };
    let current =
        editor
            .review
            .as_ref()
            .zip(inbox.overview.as_ref())
            .filter(|(current, overview)| {
                inbox.sent.is_none()
                    && inbox.assignments.known()
                    && !editor.help
                    && editor
                        .change
                        .target
                        .changed(overview, &inbox.addresses)
                        .is_none()
                    && editor.change.prepare(&agent, overview.limits).as_ref()
                        == Some(&current.prepared.request)
            });
    let Some((review, _)) = current else { return };
    let Some(commit) = review.commit(
        drawn,
        inbox.facts,
        s.app_clock_ms(),
        alfonso_core::wire::outbox::new_id,
    ) else {
        if s.app_clock_ms() >= drawn.prepared.expires_ms
            && let Some(editor) = editor_mut(s, which)
        {
            editor.invalidate();
            tx.instant();
        }
        return;
    };
    let verb = match &review.prepared.request.change {
        Change::Assign { .. } if review.prepared.limit.is_some() => "limit",
        Change::Assign { .. } => "assign",
        Change::Move { .. } => "move",
        Change::Rules { .. } => "save",
        Change::Unassign { .. } => "unassign",
        Change::LiftLimit => return,
    };
    let operation = Operation {
        kind: "desktop.mail_review",
        target: agent.clone(),
        choice: format!(
            "{verb}\n{:?}",
            (
                s.windows.number(which),
                &opened.opening,
                review.visit,
                &commit.review
            )
        ),
    };
    if !s.allows(FINAL, &operation, tx) {
        return;
    }
    let now = crate::gate::now(s);
    if let Some(editor) = editor_mut(s, which) {
        editor.sent = Some(commit.request_id.clone());
        editor.feedback = crate::ui::action::Waiting::start(now);
        editor.feedback.wake(now, COMMIT_WAKE, tx);
    }
    s.data.mail.commit(&agent, commit);
    tx.instant();
}

fn start_new(s: &mut App, drawn: &Address, tx: &mut Tx) {
    let Some(opened) = shown(s, tx.window_key()) else {
        return;
    };
    let agent = opened.agent();
    let Some(inbox) = s.data.mail.inbox(agent) else {
        return;
    };
    if inbox.sent.is_some()
        || opened.window.mail.editing()
        || inbox.addresses.get(&drawn.id) != Some(drawn)
        || !drawn.selectable(agent)
    {
        return;
    }
    install(s, Target::New(Box::new(drawn.clone())), tx);
}

fn open_assignment(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(opened) = shown(s, tx.window_key()) else {
        return;
    };
    if opened.window.mail.editing() {
        return;
    }
    let Some(row) = s
        .data
        .mail
        .inbox(opened.agent())
        .and_then(|inbox| inbox.overview.as_ref())
        .and_then(|overview| overview.assignment(id))
        .cloned()
    else {
        return;
    };
    install(s, Target::Existing(Box::new(row)), tx);
}

fn install(s: &mut App, target: Target, tx: &mut Tx) {
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.window.mail.editor = Some(Editor::new(target));
        crate::ui::focus_when_shown(tx, super::BACK);
        tx.instant();
    }
}

fn open_picker(s: &mut App, tx: &mut Tx) {
    let Some(opened) = shown(s, tx.window_key()) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let Some(inbox) = s.data.mail.inbox(&agent) else {
        return;
    };
    if inbox.sent.is_some() || inbox.overview.is_none() || opened.window.mail.editing() {
        return;
    }
    let facts = inbox.facts.addresses;
    let window = s.windows.id_of(tx.window_key());
    let picker = draw::addresses(s, opened, window);
    if !reading_only(s, tx) {
        s.data.mail.reopen_addresses(&agent, window);
    }
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.window.mail.picker_facts = Some(facts);
    }
    picker::open(s, picker, tx);
}

fn return_to_list(s: &mut App, tx: &mut Tx) {
    let focus = opened(s, tx.window_key())
        .and_then(|opened| opened.window.mail.editor.as_ref())
        .and_then(|editor| match &editor.change.target {
            Target::Existing(row) => Some(draw::row_key(&row.key.assignment_id)),
            Target::New(_) => None,
        })
        .unwrap_or_else(|| ASSIGN.into());
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        opened.window.mail.editor = None;
    }
    crate::ui::focus_when_shown(tx, focus);
    tx.instant();
}

pub(in crate::dialog::details) fn back(s: &mut App, tx: &mut Tx) -> bool {
    let Some(opened) = shown(s, tx.window_key()) else {
        return false;
    };
    let Some(editor) = &opened.window.mail.editor else {
        return false;
    };
    if editor.help {
        help(s, false, tx);
    } else if editor.change.unassign {
        unassign(s, false, tx);
    } else if editor.change.dirty() && editor.sent.is_none() {
        let opening = opened.opening.clone();
        let question = Confirmation {
            title: detail::LEAVE_TITLE.into(),
            detail: detail::LEAVE_DETAIL.into(),
            cancel: detail::KEEP_EDITING,
            confirm: detail::THROW_AWAY,
            action: Box::new(move |s, tx| {
                s.close_dialog(tx.window_key());
                if shown(s, tx.window_key()).is_some_and(|opened| opened.opening == opening) {
                    return_to_list(s, tx);
                }
            }),
        };
        s.cover_with_reader(
            tx.window_key(),
            Dialog::Confirm(question),
            tx.focused().map(str::to_owned),
        );
        tx.instant();
    } else {
        return_to_list(s, tx);
    }
    true
}

fn unassign(s: &mut App, yes: bool, tx: &mut Tx) {
    if let Some(editor) = editor_mut(s, tx.window_key())
        && matches!(editor.change.target, Target::Existing(_))
    {
        editor.change.unassign = yes;
        editor.invalidate();
        crate::ui::focus_when_shown(tx, super::BACK);
        tx.instant();
    }
}

fn help(s: &mut App, show: bool, tx: &mut Tx) {
    if let Some(editor) = editor_mut(s, tx.window_key()) {
        editor.help = show;
        crate::ui::focus_when_shown(tx, if show { COUNTS_SHEET } else { COUNTS });
        tx.instant();
    }
}

fn sign_in(s: &mut App, key: &rules::Revision, action: &Action, tx: &mut Tx) {
    if reading_only(s, tx) {
        return;
    }
    let Some(opened) = shown(s, tx.window_key()) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let (expected, credential) = match action {
        Action::SignIn {
            credential,
            address,
        } => (address, Some(credential.clone())),
        Action::ReconnectGmail { address } => (address, None),
        _ => return,
    };
    s.data.mail.ask_sign_in(SignInIntent {
        agent,
        assignment: key.clone(),
        expected_address: expected.clone(),
        credential,
    });
    let window = crate::windows::open_place_beside(s, tx, crate::panes::sign_ins::TITLE);
    s.data.mail.sign_in_here(window);
}

fn dismiss(s: &mut App, gap: &GapSeen, tx: &mut Tx) {
    if reading_only(s, tx) {
        return;
    }
    let Some(opened) = shown(s, tx.window_key()) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let Some(inbox) = s.data.mail.inbox(&agent) else {
        return;
    };
    let row = inbox
        .overview
        .as_ref()
        .and_then(|overview| overview.assignment(&gap.assignment.assignment_id));
    if inbox.gaps.contains(gap)
        || !row.is_some_and(|row| {
            row.key == gap.assignment
                && matches!(&row.state, Status::Missed(shown) if shown.id == gap.gap_id)
        })
    {
        return;
    }
    let operation = Operation {
        kind: "desktop.mail_gap",
        target: agent.clone(),
        choice: format!(
            "{:?}",
            (s.windows.number(tx.window_key()), &opened.opening, gap)
        ),
    };
    if s.allows(rules::DISMISS_GAP, &operation, tx) {
        s.data.mail.dismiss_gap(&agent, gap.clone());
        tx.instant();
    }
}
