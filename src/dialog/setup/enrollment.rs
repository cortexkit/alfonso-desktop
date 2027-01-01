//! The new computer's page in the Setup frame. The flow is owned by core;
//! this frame translates a press into the matching operation and draws it.

use alfonso_core::add_computer::{self as rules, Action, Flow, Page, lines};
use alfonso_core::gate::Operation;
use alfonso_core::panes::setup::{self as setup, Step};
use lines::Zeroizing;
use rune::text::Span;
use rune::{El, ScrollSpec, Tx, col, row, text};

use crate::dialog::{FootAction, Weight, foot_action};
use crate::shown::Shown;
use crate::source::setup::enrollment::{self, Session};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{
    BODY, COMPUTER_ADD_CODE, META, PAGE, RADIUS_PANEL, S4, S8, S12, S16, S24, TITLE,
};
use crate::ui::{pressable, qr};

mod hub;
#[cfg(any(feature = "tooling", test))]
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { dialogs: mod tests; }

const BACK: &str = "Back";
const SKIP: &str = "Skip for now";
const TITLE_ADD: &str = "Add this computer";
const TITLE_ADDED: &str = "This computer is added";
const WORKS: &str =
    "It works together with your other computers now. Alfonso here shows all your Fonsos.";
const READY: &str = "Getting a code ready…";
const VERIFY_CODE: &str = "Verify it’s you to show the code.";
const CONNECTING: &str = "Connecting this computer…";
const GETTING_OTHERS_READY: &str = "Getting your other computers ready…";
const MAC_NETWORK: &str = "macOS may ask whether “ck-callosum” can find devices on your network. That’s CortexKit. Allow it, so that your computers find each other directly.";
const RENEWING: &str = "Getting a new code…";
const ALLOW: &str = "Now allow it on your device.";
const ADDING: &str = "Adding this computer…";
const LEAVING: &str = "Taking this computer out of the account…";
const LEFT: &str = "This computer is out of the account again.";
const LAST_APPROVER: &str = "None of your other devices can add a computer after this.";
const COPIES: &str =
    "If this computer shared sign-ins or keys, the copies stay on your other computers.";
const LATER: &str = "You can do this later on the Computers page in Alfonso.";
const PLATE: f32 = 200.;
const REOPEN: &str = "Add this computer…";
const REOPEN_KEY: &str = "setup-add-reopen";
const MAIN: &str = "setup-add-main";

pub(super) fn page<'a>(s: &'a InWindow, step: &Step<'_>) -> Option<&'a Session> {
    page_for(s, s.id(), step)
}

pub(super) fn page_for<'a>(s: &'a App, owner: WindowId, step: &Step<'_>) -> Option<&'a Session> {
    let read = s.data.setup.as_ref()?;
    let session = read.enrollment.as_ref()?;
    if session.owner != owner
        || (!session.flow.resumed_only()
            && !matches!(
                step,
                Step::Working
                    | Step::Starting
                    | Step::Done
                    | Step::Question(_)
                    | Step::Checklist(_)
                    | Step::Unanswerable(_)
                    | Step::Words(_)
            ))
        || (session.finish_installing && read.state.running())
        || matches!(
            session.flow.page(),
            Page::AlreadyAdded | Page::SignInDone | Page::UsePreviousPage | Page::Closed
        )
    {
        return None;
    }
    Some(session)
}

pub(super) fn hides_join_note(s: &App) -> bool {
    s.data
        .setup
        .as_ref()
        .and_then(|read| read.enrollment.as_ref())
        .is_some_and(|session| session.hide_join_note || session.flow.is_added())
}

fn reopen_operation(s: &App, owner: WindowId, step: &Step<'_>) -> Option<Operation> {
    let read = s.data.setup.as_ref()?;
    let session = read.enrollment.as_ref()?;
    if read.state.add_computer != Some(alfonso_core::setup::AddComputerWay::Code)
        || session.owner != owner
        || session.hide_join_note
        || session.flow.page() != &Page::Closed
        || !matches!(step, Step::Working | Step::Done)
    {
        return None;
    }
    Some(Operation {
        kind: if s.run().is_setup() {
            "setup.add_computer.reopen"
        } else {
            "add_computer.reopen"
        },
        target: format!("{}:{}", read.run, session.restart_number),
        choice: REOPEN.to_owned(),
    })
}

pub(super) fn reopen(s: &InWindow, step: &Step<'_>) -> Option<FootAction> {
    let owner = s.id();
    let displayed = reopen_operation(s, owner, step)?;
    Some(
        foot_action(s, REOPEN_KEY, REOPEN, Weight::Plain).bind(|control| {
            pressable(control.focusable(true), move |s: &mut App, tx| {
                if s.run().own_window(|| ()).is_some()
                    && super::opened(s, owner).is_some()
                    && reopen_operation(s, owner, &super::step(s)).as_ref() == Some(&displayed)
                    && s.allows(REOPEN_KEY, &displayed, tx)
                {
                    enrollment::reopen(s, owner);
                    crate::ui::focus(tx, super::SURFACE);
                }
            })
        }),
    )
}

fn key(action: Action) -> &'static str {
    match action {
        Action::Continue => "setup-add-continue",
        Action::SignIn => "setup-add-sign-in",
        Action::Undo => "setup-add-undo",
        Action::Retry => "setup-add-retry",
        Action::OpenBrowser => "setup-add-open-browser",
    }
}

fn setup_operation(s: &App, operation: &Operation) -> Operation {
    let mut scoped = operation.clone();
    if s.run().is_setup() {
        scoped.kind = match operation.kind {
            "add_computer.continue" => "setup.add_computer.continue",
            "add_computer.sign_in" => "setup.add_computer.sign_in",
            "add_computer.undo" => "setup.add_computer.undo",
            "add_computer.retry" => "setup.add_computer.retry",
            "add_computer.open_browser" => "setup.add_computer.open_browser",
            _ => operation.kind,
        };
    }
    scoped
}

fn act(s: &mut App, owner: WindowId, action: Action, displayed: &Operation, tx: &mut Tx) {
    let Some(read) = Shown::peek(&s.data.setup).as_ref() else {
        return;
    };
    let Some(open) = read.enrollment.as_ref() else {
        return;
    };
    if open.owner != owner
        || open.hub_review.is_some()
        || super::opened(s, owner).is_none()
        || page_for(s, owner, &super::step(s)).is_none()
        || s.run().own_window(|| ()).is_none()
        || open.flow.operation(action, read.run).as_ref() != Some(displayed)
    {
        return;
    }
    let number = read.run;
    let scoped = setup_operation(s, displayed);
    if !s.allows(key(action), &scoped, tx) {
        return;
    }
    Shown::apply(&mut s.data.setup, |read| {
        let Some(read) = read else { return false };
        let Some(session) = read.enrollment.as_mut() else {
            return false;
        };
        if !session.flow.press(action, number, displayed) {
            return false;
        }
        if action == Action::Continue {
            session.finish_installing = read.state.open().is_some() || read.state.prompt.is_some();
        }
        true
    });
    s.wake_for_poll();
}

fn control(s: &InWindow, flow: &Flow, action: Action, label: &str, weight: Weight) -> FootAction {
    let key = key(action);
    let operation = s
        .data
        .setup
        .as_ref()
        .and_then(|read| flow.operation(action, read.run));
    let button = foot_action(s, key, label, weight);
    if matches!(
        (action, flow.page()),
        (Action::Continue, Page::Accepting | Page::EarlierWork)
    ) {
        return button.bind(|control| crate::ui::action::dim_waiting(control.focusable(true)));
    }
    let Some(operation) = operation else {
        return button.bind(|control| control.focusable(true).disabled(true));
    };
    let owner = s.id();
    button.bind(move |control| {
        let control = if matches!(action, Action::Continue) {
            control.focus_on_press()
        } else {
            control
        };
        pressable(control.focusable(true), move |s, tx| {
            act(s, owner, action, &operation, tx)
        })
    })
}

fn leave(s: &InWindow, label: &str) -> FootAction {
    let owner = s.id();
    let weight = if label == "Done" {
        Weight::Primary
    } else {
        Weight::Plain
    };
    foot_action(s, "setup-add-back", label, weight)
        .bind(move |control| pressable(control.focusable(true), move |s, tx| back(s, owner, tx)))
}

fn link(s: &App, key: &'static str, words: &str) -> El {
    text(words)
        .key(key)
        .font(META)
        .color(s.palette.ink)
        .spans(vec![Span::new(0, words.len()).underline(s.palette.ink_3)])
        .role("link")
        .label(words)
        .shrink_by(0.)
}

fn action_link(s: &InWindow, flow: &Flow, action: Action, label: &str) -> El {
    let owner = s.id();
    let control = link(s, key(action), label);
    let Some(operation) = s
        .data
        .setup
        .as_ref()
        .and_then(|read| flow.operation(action, read.run))
    else {
        return control.disabled(true);
    };
    pressable(control.focusable(true), move |s, tx| {
        act(s, owner, action, &operation, tx)
    })
}

fn leave_link(s: &InWindow, label: &str) -> El {
    let owner = s.id();
    pressable(
        link(s, "setup-add-back", label).focusable(true),
        move |s, tx| back(s, owner, tx),
    )
}

pub(super) fn back(s: &mut App, owner: WindowId, tx: &mut Tx) {
    if crate::gate::strays(s, tx) {
        return;
    }
    if super::resumed_addition(s) {
        crate::dialog::close(s, tx);
        return;
    }
    enrollment::close(s, owner);
    crate::ui::focus(tx, super::SURFACE);
}

fn p(s: &App, words: impl Into<String>) -> El {
    text(words.into())
        .font(BODY)
        .color(s.palette.ink_2)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

fn quiet(s: &App, words: impl Into<String>) -> El {
    text(words.into())
        .font(META)
        .color(s.palette.ink_3)
        .min_w(0.)
        .shrink()
        .truncate()
}

fn spoken(s: &App, words: impl Into<String>) -> El {
    p(s, words).key("setup-add-status")
}

fn continue_status(s: &App, page: &Page) -> El {
    let message = match page {
        Page::Accepting => Some(CONNECTING),
        Page::EarlierWork => Some(rules::EARLIER_WORK),
        _ => None,
    };
    // Let the question's wrapped text size the slot before Continue is pressed.
    col()
        .min_w(0.)
        .w_full()
        .child(p(s, rules::EARLIER_WORK).opacity(0.).inert().a11y_hidden())
        .children(message.map(|words| spoken(s, words).pin(Some(0.), Some(0.), Some(0.), None)))
}

fn title(s: &App, words: &str) -> El {
    text(words)
        .font(PAGE)
        .color(s.palette.ink)
        .role("heading")
        .min_w(0.)
        .wrap()
}

fn code_stage(flow: &Flow) -> bool {
    matches!(
        flow.page(),
        Page::Preparing
            | Page::Code(_)
            | Page::Renewing
            | Page::Confirm
            | Page::Taken
            | Page::WaitingForDevice(_)
            | Page::Adding
    )
}

fn may_draw_secret(s: &App, session: &Session) -> bool {
    #[cfg(any(test, feature = "tooling"))]
    if session.sample {
        return true;
    }
    #[cfg(not(test))]
    {
        s.run().own_window(|| ()).is_some() && !s.run().draws_pictures()
    }
    #[cfg(test)]
    {
        let _ = s;
        false
    }
}

fn grouped(digits: &str) -> Zeroizing<String> {
    let mut result = Zeroizing::new(String::with_capacity(digits.len() + 2));
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && i % 4 == 0 {
            result.push(' ');
        }
        result.push(digit);
    }
    result
}

fn spoken_digits(digits: &str) -> Zeroizing<String> {
    let mut result = Zeroizing::new(String::with_capacity(digits.len() * 2 + 2));
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 {
            result.push_str(if i % 4 == 0 { ", " } else { " " });
        }
        result.push(digit);
    }
    result
}

pub(super) fn announce(s: &mut App, owner: WindowId, tx: &mut Tx) {
    let Some(session) = page_for(s, owner, &super::step(s)) else {
        return;
    };
    let words = match session.flow.page() {
        Page::Preparing => READY.to_owned(),
        Page::Code(_) => "The code is ready.".to_owned(),
        Page::Renewing => RENEWING.to_owned(),
        Page::Confirm => VERIFY_CODE.to_owned(),
        Page::Taken => ALLOW.to_owned(),
        Page::WaitingForDevice(by) => format!("Waiting for {by}. Open Alfonso there once more."),
        Page::Adding => ADDING.to_owned(),
        Page::Review => format!(
            "{TITLE_ADDED}. {}",
            identity(&session.flow).unwrap_or_default()
        ),
        Page::Accepting => CONNECTING.to_owned(),
        Page::EarlierWork => rules::EARLIER_WORK.to_owned(),
        Page::Accepted => GETTING_OTHERS_READY.to_owned(),
        Page::Joining(sentence) => sentence
            .clone()
            .unwrap_or_else(|| GETTING_OTHERS_READY.to_owned()),
        Page::ConnectionRefused { sentence, .. } => sentence.clone(),
        Page::ConnectionPending => rules::CONNECTS_BY_ITSELF.to_owned(),
        Page::Connected => TITLE_ADDED.to_owned(),
        Page::Done(done) => {
            let mut words = done
                .hub
                .sentence
                .as_deref()
                .unwrap_or(TITLE_ADDED)
                .replace('\'', "’");
            if done.work_stays_apart {
                if !words.ends_with(['.', '!', '?']) {
                    words.push('.');
                }
                words.push(' ');
                words.push_str(rules::WORK_STAYS_APART);
            }
            words
        }
        Page::Leaving => LEAVING.to_owned(),
        Page::VerifyLeave {
            last_approver: false,
        } => "Verify it’s you to undo this.".to_owned(),
        Page::VerifyLeave {
            last_approver: true,
        } => format!("Verify it’s you to undo this. {LAST_APPROVER}"),
        Page::Refused(failure) if failure.no_result => {
            "Setup couldn’t finish adding this computer.".to_owned()
        }
        Page::Refused(failure) => failure.sentence.clone(),
        Page::SigningIn => "Getting sign-in ready…".to_owned(),
        Page::SignInLink {
            browser_failed: true,
            ..
        } => "The browser didn’t open.".to_owned(),
        Page::SignInLink { .. } => "Continue in your browser.".to_owned(),
        Page::SignedIn(account) => format!(
            "This computer joins {}.",
            account.as_deref().unwrap_or("your account")
        ),
        Page::SignInCode(_) => "Type the code on another device in your account.".to_owned(),
        _ => return,
    };
    if session.announced.as_ref() == Some(&words) {
        return;
    }
    if let Some(session) = Shown::quiet(&mut s.data.setup)
        .as_mut()
        .and_then(|read| read.enrollment.as_mut())
    {
        session.announced = Some(words.clone());
    }
    crate::source::screen_reader::announce(s, tx, &words);
}

fn code_panel(s: &App, session: &Session) -> El {
    let flow = &session.flow;
    let show = may_draw_secret(s, session);
    let code = match flow.page() {
        Page::Code(code) if show => Some(code),
        _ => None,
    };
    let plate = row()
        .size(PLATE, PLATE)
        .shrink_by(0.)
        .center()
        .radius(RADIUS_PANEL)
        .fill(s.palette.sheet_2)
        .border(1., s.palette.rule)
        .border_layout()
        .children(
            code.and_then(|code| qr::Code::new(code.qr.expose()))
                .map(|picture| {
                    picture
                        .draw()
                        .role("image")
                        .label("Code to scan with your phone")
                }),
        );
    let headings = |heading: &str, body: &str| {
        col()
            .min_w(0.)
            .gap(S8)
            .child(
                text(heading)
                    .font(TITLE)
                    .color(s.palette.ink)
                    .min_w(0.)
                    .wrap(),
            )
            .child(p(s, body))
    };
    let right = if let Some(code) = code {
        let digits = grouped(code.digits.expose());
        col()
            .min_w(0.)
            .gap(S16)
            .child(headings(
                "With your phone",
                "Point its camera at this picture.",
            ))
            .child(headings(
                "With another computer",
                "In Alfonso there, press “Add a computer…” and type:",
            ))
            .child(
                text(digits.as_str())
                    .key("setup-add-digits")
                    .label(spoken_digits(code.digits.expose()).as_str())
                    .font(COMPUTER_ADD_CODE)
                    .color(s.palette.ink)
                    .min_w(0.),
            )
    } else {
        let status = match flow.page() {
            Page::Preparing => READY.to_owned(),
            Page::Code(_) => "The code is shown in your own window.".to_owned(),
            Page::Renewing => RENEWING.to_owned(),
            Page::Confirm => VERIFY_CODE.to_owned(),
            Page::Taken => ALLOW.to_owned(),
            Page::WaitingForDevice(by) => {
                format!("Waiting for {by}. Open Alfonso there once more.")
            }
            Page::Adding => ADDING.to_owned(),
            _ => String::new(),
        };
        col().min_w(0.).child(spoken(s, status))
    };
    row()
        .key("setup-add-code-place")
        .h(PLATE)
        .min_w(0.)
        .w_full()
        .center_y()
        .gap(S24)
        .child(plate)
        .child(right.grow(1.).shrink())
}

fn add_title(flow: &Flow) -> &'static str {
    if flow.connect_only() {
        "Connect with your other computers"
    } else {
        TITLE_ADD
    }
}

fn next_time(s: &App, membership: &lines::Membership) -> Option<String> {
    let when = i64::try_from(membership.waits_until_ms?).ok()?;
    Some(format!(
        "For your safety, it works with your other computers from {}.",
        alfonso_core::model::clock(when, s.zone())
    ))
}

fn computer_names(
    membership: &lines::Membership,
    added: Option<&lines::Added>,
) -> (Vec<String>, Option<String>) {
    use alfonso_core::computer_labels::{Known, Names};

    let rows = &membership.works_with;
    let missing: Vec<String> = (0..=rows.len()).map(|i| format!("missing-{i}")).collect();
    let row_ids: Vec<&str> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| row.fingerprint.as_deref().unwrap_or(&missing[i]))
        .collect();
    let by_id = added.map(|by| by.by_fingerprint.as_deref().unwrap_or(&missing[rows.len()]));
    let known = rows
        .iter()
        .zip(&row_ids)
        .map(|(row, id)| Known {
            id,
            name: Some(&row.name),
            live: true,
        })
        .chain(added.zip(by_id).map(|(by, id)| Known {
            id,
            name: Some(&by.by),
            live: true,
        }));
    let names = Names::new(None, known);
    let labels = rows
        .iter()
        .zip(row_ids)
        .map(|(row, id)| {
            if row.fingerprint.is_some() {
                names.label(id).unwrap_or(&row.name).to_owned()
            } else {
                row.name.clone()
            }
        })
        .collect();
    let by = added.zip(by_id).map(|(added, id)| {
        if added.by_fingerprint.is_some() {
            names.label(id).unwrap_or(&added.by).to_owned()
        } else {
            added.by.clone()
        }
    });
    (labels, by)
}

fn identity(flow: &Flow) -> Option<String> {
    let added = flow.added()?;
    let account = added
        .membership
        .account
        .account_name
        .as_deref()
        .unwrap_or("your account");
    let membership = match flow.page() {
        Page::Done(done) => &done.membership,
        _ => &added.membership,
    };
    let (_, by) = computer_names(membership, Some(added));
    Some(format!("Added to {account}, allowed on {}.", by?))
}

fn identity_line(s: &App, flow: &Flow) -> Option<El> {
    identity(flow).map(|who| {
        text(who)
            .font(META)
            .color(s.palette.ink_2)
            .min_w(0.)
            .shrink()
            .wrap()
            .wrap_anywhere()
    })
}

fn devices(
    s: &App,
    membership: &lines::Membership,
    added: Option<&lines::Added>,
    after: bool,
) -> El {
    let p = &s.palette;
    let timed = membership.waits_until_ms.is_some();
    let (labels, _) = computer_names(membership, added);
    col()
        .key("setup-add-computers")
        .min_w(0.)
        .w_full()
        .clip_rounded(RADIUS_PANEL)
        .radius(RADIUS_PANEL)
        .border(1., p.rule)
        .border_layout()
        .children(
            membership
                .works_with
                .iter()
                .enumerate()
                .map(|(i, computer)| {
                    let state = match (after, computer.connected, timed) {
                        (true, true, _) => "connected",
                        (true, false, false) => "connects by itself when it’s on again",
                        (false, _, false) => "connects after Continue",
                        _ => "waiting to connect",
                    };
                    let mark = if after {
                        &crate::icons::CHECK
                    } else {
                        &crate::icons::MINUS
                    };
                    let item = row()
                        .min_w(0.)
                        .shrink()
                        .gap(S12)
                        .px(S16)
                        .py(S8)
                        .center_y()
                        .child(
                            crate::ui::icon(
                                mark,
                                S16,
                                if after && computer.connected {
                                    p.ok
                                } else {
                                    p.ink_3
                                },
                            )
                            .shrink_by(0.)
                            .a11y_hidden(),
                        )
                        .child(
                            text(&labels[i])
                                .font(TITLE)
                                .color(p.ink)
                                .min_w(0.)
                                .shrink()
                                .wrap_anywhere(),
                        )
                        .child(text(state).font(META).color(p.ink_3).shrink_by(0.));
                    if i == 0 {
                        item
                    } else {
                        item.border_sides([1., 0., 0., 0.], p.rule).border_layout()
                    }
                }),
        )
}

pub(super) fn body(s: &InWindow, session: &Session) -> El {
    let flow = &session.flow;
    let page = flow.page();
    let inner = col().min_w(0.).w_full().gap(S16);
    let inner = if code_stage(flow) {
        inner
            .child(title(s, add_title(flow)))
            .child(code_panel(s, session))
            .children(flow.left().then(|| p(s, LEFT)))
    } else {
        match page {
            Page::Review | Page::Accepting | Page::EarlierWork => inner
                .child(title(s, TITLE_ADDED))
                .child(continue_status(s, page))
                .children(
                    flow.added()
                        .and_then(|added| next_time(s, &added.membership))
                        .map(|line| p(s, line)),
                )
                .children(
                    flow.added()
                        .filter(|added| !added.membership.works_with.is_empty())
                        .map(|added| devices(s, &added.membership, Some(added), false)),
                ),
            Page::Accepted => inner
                .child(title(s, TITLE_ADDED))
                .child(spoken(s, GETTING_OTHERS_READY)),
            Page::Joining(sentence) => inner.child(title(s, TITLE_ADDED)).child(spoken(
                s,
                sentence.as_deref().unwrap_or(GETTING_OTHERS_READY),
            )),
            Page::ConnectionRefused { sentence, .. } => inner
                .child(title(s, TITLE_ADDED))
                .child(spoken(s, sentence)),
            Page::ConnectionPending | Page::Connected => {
                let added = flow.added();
                inner
                    .child(title(s, TITLE_ADDED))
                    .children(
                        matches!(page, Page::ConnectionPending)
                            .then(|| spoken(s, rules::CONNECTS_BY_ITSELF)),
                    )
                    .children(
                        added
                            .and_then(|added| next_time(s, &added.membership))
                            .map(|line| p(s, line)),
                    )
                    .children(
                        added
                            .filter(|added| !added.membership.works_with.is_empty())
                            .map(|added| devices(s, &added.membership, Some(added), true)),
                    )
            }
            Page::Done(done) => {
                let ready = matches!(
                    done.hub.state,
                    lines::HubState::ThisComputer | lines::HubState::Shared
                ) && done.membership.waits_until_ms.is_none();
                let inner = inner
                    .child(title(s, TITLE_ADDED))
                    .children(ready.then(|| spoken(s, WORKS)))
                    .children(next_time(s, &done.membership).map(|line| p(s, line)))
                    .children(
                        (!done.membership.works_with.is_empty())
                            .then(|| devices(s, &done.membership, flow.added(), true)),
                    )
                    .children(done.work_stays_apart.then(|| p(s, rules::WORK_STAYS_APART)))
                    .children(
                        done.hub
                            .sentence
                            .as_ref()
                            .map(|line| p(s, line.replace('\'', "’"))),
                    );
                if flow.hub_choices().is_empty() {
                    inner
                } else if let Some(review) = &session.hub_review {
                    inner.children(hub::review(s, review))
                } else {
                    let inner = if flow.hub_choices().len() > 1 {
                        inner.child(title(s, "Which computer do your others work with?"))
                    } else {
                        inner
                    };
                    inner.child(hub::choices(s, session)).child(p(s, LATER))
                }
            }
            Page::Leaving | Page::VerifyLeave { .. } => {
                let (line, last) = match page {
                    Page::VerifyLeave { last_approver } => {
                        ("Verify it’s you to undo this.", *last_approver)
                    }
                    _ => (LEAVING, false),
                };
                inner
                    .child(title(s, "Undo adding this computer"))
                    .child(spoken(s, line))
                    .child(p(s, COPIES))
                    .child(col().min_h(S24).children(last.then(|| p(s, LAST_APPROVER))))
            }
            Page::Refused(failure) => {
                let heading = if failure.other_account {
                    "This computer is in another account now."
                } else if failure.not_added {
                    "Not added"
                } else {
                    add_title(flow)
                };
                inner.child(title(s, heading)).child(spoken(
                    s,
                    if failure.no_result {
                        "Setup couldn’t finish adding this computer.".to_owned()
                    } else {
                        failure.sentence.clone()
                    },
                ))
            }
            Page::SignInLink {
                link,
                browser_failed,
            } => {
                let mut inner = inner.child(title(s, "Sign in to CortexKit")).child(spoken(
                    s,
                    if *browser_failed {
                        "The browser didn’t open."
                    } else {
                        "Continue in your browser."
                    },
                ));
                if may_draw_secret(s, session) {
                    inner = inner
                        .child(p(s, "Check that the browser shows the same phrase:"))
                        .child(p(s, link.comparison_phrase.expose()));
                }
                inner
            }
            Page::SignedIn(account) => inner.child(title(s, "Sign in to CortexKit")).child(spoken(
                s,
                format!(
                    "This computer joins {}.",
                    account.as_deref().unwrap_or("your account")
                ),
            )),
            Page::SignInCode(code) => inner
                .child(title(s, "Allow this computer"))
                .child(spoken(
                    s,
                    "Type this code on another device in your account.",
                ))
                .children(may_draw_secret(s, session).then(|| p(s, code.expose()))),
            _ => inner
                .child(title(s, "Sign in to CortexKit"))
                .child(spoken(s, "Getting sign-in ready…")),
        }
    };
    let owner = s.id();
    let mac_network = session.is_mac
        && matches!(
            page,
            Page::Review | Page::Accepting | Page::EarlierWork | Page::Accepted | Page::Joining(_)
        );
    let inner = inner.children(mac_network.then(|| {
        text(MAC_NETWORK)
            .font(META)
            .color(s.palette.ink_3)
            .min_w(0.)
            .wrap()
            .wrap_anywhere()
    }));
    col()
        .key("setup-add-body")
        .on_mount(move |s, _| enrollment::presented(s, owner))
        .w_full()
        .min_w(0.)
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(inner.px(super::full::FOOT_INSET).py(S24))
}

enum Main {
    Leave(&'static str),
    Done,
    Act(Action, &'static str),
    Look,
    Waiting,
}

impl Main {
    fn for_page(session: &Session, ended: bool) -> Self {
        let flow = &session.flow;
        let leave = Self::Leave(if ended { SKIP } else { BACK });
        if code_stage(flow) {
            return leave;
        }
        match flow.page() {
            Page::Review | Page::Accepting | Page::EarlierWork => {
                Self::Act(Action::Continue, rules::CONTINUE)
            }
            Page::Done(_) if session.hub_review.is_some() => Self::Leave(SKIP),
            Page::Done(_) if !flow.hub_choices().is_empty() => Self::Look,
            Page::Done(_) | Page::Connected => Self::Done,
            Page::Refused(failure) if failure.retryable && failure.other_account => {
                Self::Act(Action::Undo, rules::REMOVE_OTHER)
            }
            Page::Refused(failure) if failure.retryable => Self::Act(Action::Retry, rules::RETRY),
            Page::ConnectionRefused { .. } => Self::Act(Action::Retry, rules::RETRY),
            Page::ConnectionPending => Self::Act(Action::Retry, rules::TRY_NOW),
            Page::SignInLink {
                browser_failed: true,
                ..
            } => Self::Act(Action::OpenBrowser, rules::OPEN_BROWSER),
            Page::Accepted | Page::Joining(_) | Page::Leaving | Page::VerifyLeave { .. } => {
                Self::Waiting
            }
            _ => leave,
        }
    }

    fn hint(&self, s: &App, session: &Session) -> Option<&'static str> {
        match *self {
            Self::Done => Some("Done"),
            Self::Act(action, label) => session
                .flow
                .operation(action, s.data.setup.as_ref()?.run)
                .map(|_| label),
            Self::Look => hub::ready_choice(session).map(|_| hub::LOOK),
            Self::Leave(_) | Self::Waiting => None,
        }
    }

    fn draw(&self, s: &InWindow, session: &Session) -> FootAction {
        match *self {
            Self::Leave(label) => leave(s, label),
            Self::Done => leave(s, "Done"),
            Self::Act(action, label) => control(s, &session.flow, action, label, Weight::Primary),
            Self::Look => hub::look(s, session),
            Self::Waiting => crate::dialog::restart::button(
                s,
                "setup-add-continue",
                rules::CONTINUE,
                Weight::Primary,
                None::<fn(&mut App, &mut Tx)>,
            ),
        }
    }
}

pub(super) fn return_key(s: &mut App, owner: WindowId, tx: &mut Tx) -> bool {
    if tx.key_repeat() {
        return true;
    }
    let Some(session) = page_for(s, owner, &super::step(s)) else {
        return false;
    };
    if matches!(session.flow.page(), Page::EarlierWork) {
        return true;
    }
    // Let a focused control, including the undo link, take its own Return.
    if tx.focused().unwrap_or(super::SURFACE) != super::SURFACE {
        return false;
    }
    match Main::for_page(session, !super::state(s).running()) {
        Main::Done => back(s, owner, tx),
        Main::Act(action, _) => {
            let Some(operation) = s
                .data
                .setup
                .as_ref()
                .and_then(|read| session.flow.operation(action, read.run))
            else {
                return true;
            };
            act(s, owner, action, &operation, tx);
        }
        Main::Look => {
            if let Some(choice) = hub::ready_choice(session) {
                let target = choice.to.clone();
                let setup = s.data.setup.as_ref().map(|read| read.run);
                hub::press_look(s, owner, setup, &target, tx);
            }
        }
        Main::Leave(_) | Main::Waiting => {}
    }
    true
}

pub(super) fn foot(s: &InWindow, session: &Session) -> El {
    let flow = &session.flow;
    let state = super::state(s);
    let progress = state.running().then(|| {
        if state.parts.is_empty() {
            "CortexKit is being installed".to_owned()
        } else {
            format!(
                "CortexKit is being installed, {} of {}",
                setup::done(state),
                state.parts.len()
            )
        }
    });
    let ended = !state.running();
    let mut left = row().min_w(0.).w_full().flex_wrap().gap(S4).center_y();
    match flow.page() {
        _ if code_stage(flow) => {
            left = left
                .child(quiet(s, "No device of yours at hand?"))
                .child(action_link(s, flow, Action::SignIn, rules::SIGN_IN));
        }
        Page::Review | Page::Accepting | Page::EarlierWork => {
            left = left.children(identity_line(s, flow));
            let undo = action_link(s, flow, Action::Undo, rules::UNDO);
            left = left.child(if flow.page() == &Page::EarlierWork {
                undo.opacity(0.).inert().a11y_hidden()
            } else {
                undo
            });
        }
        Page::Done(_) => {
            left = left.children(identity_line(s, flow));
            if flow.hub_choices().is_empty() {
                left = left.child(action_link(s, flow, Action::Undo, rules::UNDO));
            } else if session.hub_review.is_none() {
                left = left
                    .child(action_link(s, flow, Action::Undo, rules::UNDO))
                    .child(leave_link(s, SKIP));
            }
        }
        Page::Refused(failure) if failure.retryable => {
            left = left.child(leave_link(s, if ended { SKIP } else { BACK }));
        }
        Page::SignInLink {
            browser_failed: true,
            ..
        } => {
            left = left.child(leave_link(s, BACK));
        }
        Page::Accepted
        | Page::Joining(_)
        | Page::ConnectionRefused { .. }
        | Page::ConnectionPending
        | Page::Connected
        | Page::Leaving
        | Page::VerifyLeave { .. } => {
            left = left.children(identity_line(s, flow));
        }
        _ => {}
    }
    let main = Main::for_page(session, ended);
    let hint = main.hint(s, session);
    let progress_room = META.line_height + S4;
    row()
        .key(super::full::FOOT)
        .w_full()
        .px(super::full::FOOT_INSET)
        .pt(S12)
        .pb(S8)
        .gap(S16)
        .items_end()
        .border_sides([1., 0., 0., 0.], s.palette.rule)
        .border_layout()
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S4)
                .pb(if progress.is_some() || hint.is_some() {
                    0.
                } else {
                    progress_room
                })
                .child(left.min_h(crate::dialog::ACTION_HEIGHT))
                .children((progress.is_some() || hint.is_some()).then(|| {
                    row()
                        .gap(S16)
                        .center_y()
                        .children(
                            hint.map(|label| crate::dialog::hint_line(s, (&["Return"], label))),
                        )
                        .children(progress.map(|line| quiet(s, line)))
                })),
        )
        // Leave the same room below the button as the optional progress
        // line takes. Wrapped account names can grow up without moving it.
        .child(
            col()
                .shrink_by(0.)
                .pb(progress_room)
                .child(row().key(MAIN).child(main.draw(s, session).into_control())),
        )
}
