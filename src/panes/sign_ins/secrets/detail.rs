use alfonso_core::panes::permissions::display;
use alfonso_core::sign_ins::secrets as rules;
use alfonso_core::wire;
use alfonso_core::wire::secrets::{Entry, FlowGrant, Grant, SecretState};
use rune::{El, GrowthSpec, Tx, col, row};

use super::{
    Question,
    draw::{self, CONFIRM},
    driver::{self, Call, Purpose},
};
use crate::panes::flows::line;
use crate::panes::permissions::cards;
use crate::panes::sign_ins::{list::command, note};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S4, S6, S8, S12, S16};
use crate::{
    state::App,
    ui::{REGULAR, SEMIBOLD, avatar},
};

pub(super) fn draw(
    s: &App,
    window: crate::state::WindowId,
    pane: u64,
    entry: &Entry,
    destination: &str,
    no_access: Option<&str>,
) -> El {
    let page = &s.panes.sign_ins.secrets;
    let now = s.fleet_model().now;
    let name = &entry.name;
    // The first active permission replaces the summary at the top of the
    // key. Leave its old line's room so the permission list below keeps still.
    let no_access = match no_access {
        Some(words) => Some(note(s, words)),
        None if page
            .book
            .own_grants(entry)
            .is_some_and(|grants| !grants.is_empty()) =>
        {
            Some(note(s, rules::NONE_LISTED_HERE).opacity(0.).a11y_hidden())
        }
        None => None,
    };
    let mut details = column()
        .child(super::edit::view::used_on(s, window, entry, destination))
        .children(rules::location(entry).map(|location| fact(s, "Key goes", &location)))
        .children(super::edit::view::key_fact(s, window, entry))
        .children(no_access.map(|line| line.key("secrets-access-summary")));
    let asked = match &page.question {
        Some(Question::Delete {
            entry: chosen,
            statement,
        }) if chosen.name == *name => Some(statement),
        _ => None,
    };
    let wait = page.delete_face.as_ref().filter(|face| face.name == *name);
    let held = wait.and_then(|face| {
        face.confirmation
            .as_ref()
            .map(|question| (question, face.wait))
    });
    if page.preview == Some(super::scenes::Preview::Delete) || asked.is_some() || held.is_some() {
        let computer = draw::computer(s);
        let button = alfonso_core::panes::computer_check::verify_to("Delete");
        let ((title, words), feedback) = held.map_or_else(
            || {
                (
                    rules::delete_question(name, computer, asked),
                    Default::default(),
                )
            },
            |(question, feedback)| (question.clone(), feedback),
        );
        let control = super::super::list::waiting_command(
            s,
            (&button, "Deleting…"),
            (Weight::Danger, Size::Form),
            true,
            feedback,
            commit,
        )
        .key(CONFIRM);
        return details.child(draw::question_feedback(
            s,
            &title,
            Some(&words),
            control,
            feedback,
        ));
    }
    if page.book.fleet().is_some() && entry.state != SecretState::Corrupt {
        details = super::fleet::access(s, pane, entry, details);
    } else if !entry.grants.is_empty() || !entry.flow_grants.is_empty() {
        details = details.child(heading(s, "WHO MAY USE IT"));
        let label = name.clone();
        let lookup = label.clone();
        details = details.child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    entry.grants.len() + entry.flow_grants.len(),
                    40.,
                    move |_: &App, i| format!("secrets-access-{label}-{i}").into(),
                    move |s: &App, i| {
                        let Some(entry) = s.panes.sign_ins.secrets.book.entry(&lookup) else {
                            return rune::el();
                        };
                        if let Some(grant) = entry.grants.get(i) {
                            ordinary(s, pane, entry, grant, now)
                        } else {
                            entry
                                .flow_grants
                                .get(i.saturating_sub(entry.grants.len()))
                                .map_or_else(rune::el, |grant| flow(s, pane, entry, grant, now))
                        }
                    },
                )
                .virtual_overscan(0.5, 0.25),
        );
        details = details.child(note(s, "Revoking works at once; the Fonso has to ask again. An automation’s access can be revoked under Permissions."));
    } else if entry.state == SecretState::Corrupt && !draw::warned(s, entry) {
        details =
            details.child(line(rules::CORRUPT, 12.5, REGULAR, s.palette.danger).wrap_anywhere());
    }
    if let Some(Question::Revoke {
        entry: chosen,
        grant,
    }) = &page.question
        && chosen.name == *name
    {
        let who = holder(s, grant);
        return details.child(draw::confirm_panel(
            s,
            &format!("Revoke access to {name}?"),
            Some(&format!("{who} will have to ask again.")),
            "Revoke",
            false,
            revoke,
        ));
    }
    if let Some(Question::RevokeFleet(revoke)) = &page.question
        && revoke.name == *name
    {
        return details.child(super::fleet::confirm(s, revoke));
    }
    // Keeping it here alone, or sharing it again, stands before Delete.
    let keep = keep_here(s, entry);
    if page.book.may_delete() && entry.kind != rules::Kind::Unknown {
        let entry = entry.clone();
        details.child(
            row().min_w(0.).gap(S8).children(keep).child(
                super::super::list::waiting_command(
                    s,
                    (&format!("Delete {name}…"), "Checking…"),
                    (Weight::Plain, Size::Compact),
                    !(page.busy || page.waits() || page.fills_in()),
                    wait.map(|face| face.wait).unwrap_or_default(),
                    move |s: &mut App, tx: &mut Tx| preview(s, &entry, tx),
                )
                .key(DELETE),
            ),
        )
    } else if page
        .book
        .local()
        .is_some_and(|home| !home.authority().confirms())
    {
        details
            .children(keep.map(|keep| row().min_w(0.).child(keep)))
            .child(note(s, rules::DELETE_ON_PHONE))
    } else {
        details.children(keep.map(|keep| row().min_w(0.).child(keep)))
    }
}

/// The button that keeps the secret `entry` on this computer alone, or
/// shares it again, while keys and secrets sync. A secret whose computers
/// hold different values takes no change until one is kept.
fn keep_here(s: &App, entry: &Entry) -> Option<El> {
    use crate::panes::sign_ins::this_computer_only::{Press, button};
    use alfonso_core::sign_ins::this_computer_only::{Change, offer};
    if !s.panes.sign_ins.secrets.book.writable()
        || entry.kind == rules::Kind::Unknown
        || entry.sync_conflict.is_some()
        || !rules::may_share(entry)
    {
        return None;
    }
    let change = offer(entry.this_computer_only, super::super::sync_setting::on(s))?;
    let key = mark_key(&entry.name);
    // The secret as drawn: a press made over a list that changed since
    // sends nothing.
    let drawn = entry.clone();
    let keep = change == Change::Keep;
    Some(button(
        s,
        key,
        entry,
        Press {
            change,
            name: entry.name.clone(),
            synced: entry.sync.is_some(),
            send: std::rc::Rc::new(move |s: &mut App, control: &str, tx: &mut Tx| {
                mark(s, &drawn, keep, control, tx);
            }),
        },
    ))
}

/// The key of the button that keeps the secret `name` here alone.
pub(super) fn mark_key(name: &str) -> String {
    format!("secrets-this-computer-only-{name}")
}

/// A press that keeps the secret `entry`, as the page drew it, on this
/// computer alone (`keep`) or lets it sync again, on the control keyed
/// `control`: its own button, or the question's Keep only here. Core
/// allows the one request through this window's gate, and the driver
/// sends it once.
pub(super) fn mark(s: &mut App, entry: &Entry, keep: bool, control: &str, tx: &mut Tx) {
    let sync = super::super::sync_setting::on(s);
    let Some(Some(request)) = driver::control(s, control, tx, |page, input| {
        page.book.set_this_computer_only(entry, keep, sync, input)
    }) else {
        return;
    };
    s.panes.sign_ins.secrets.mark_refused = None;
    driver::send(
        s,
        Call::Plain(request),
        Purpose::Mark {
            name: entry.name.clone(),
        },
        tx,
    );
}

pub(super) fn fact(s: &App, label: &str, value: &str) -> El {
    fact_with(s, label, value, None)
}

pub(super) fn fact_with(s: &App, label: &str, value: &str, control: Option<El>) -> El {
    let row = if control.is_some() {
        row().center_y()
    } else {
        row()
    };
    row.min_w(0.)
        .gap(S8)
        .child(note(s, label).w(100.).shrink())
        .child(
            line(value, 12.5, REGULAR, s.palette.ink_2)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
        .children(control)
}

fn holder(s: &App, grant: &Grant) -> String {
    let name = grant
        .agent_id
        .as_deref()
        .and_then(|id| s.agent(id))
        .map(|agent| agent.name.as_str());
    rules::holder(grant, name)
}

/// What Revoke in a grant's row does, to a screen reader. One agent can hold
/// several grants of a secret, which their rows tell apart by how long they last
/// and, on another computer, by how they stand there. Only the first part of
/// `timing` is said: the others are a countdown and the last use, which change.
pub(super) fn revoke_name(secret: &str, who: &str, timing: &str, state: Option<&str>) -> String {
    let lasts = timing.split(" \u{b7} ").next().unwrap_or_default();
    let mut spoken = format!("Revoke {secret} for {who}: {lasts}");
    if let Some(state) = state {
        spoken.push_str(", ");
        spoken.push_str(state);
    }
    spoken
}

fn ordinary(s: &App, pane: u64, entry: &Entry, grant: &Grant, now: i64) -> El {
    let page = &s.panes.sign_ins.secrets;
    let who = holder(s, grant);
    let timing = rules::timing(grant, now);
    let coverage = grant
        .covers
        .as_ref()
        .and_then(|covers| rules::edit::coverage(covers, Some(entry)));
    let spoken = revoke_name(&entry.name, &who, &timing, None);
    let entry = entry.clone();
    let grant = grant.clone();
    let id = format!("secrets-revoke-{}", grant.grant_id);
    let eligible = rules::grant_live(&grant, now) && page.book.writable();
    let face = grant
        .agent_id
        .as_deref()
        .and_then(|id| s.agent(id))
        .map(|agent| {
            avatar(s, agent, S16)
                .key(format!("secret-grant-avatar-{}", grant.grant_id))
                .a11y_hidden()
        });
    let key = format!("secret-grant-{}", grant.grant_id);
    let mark =
        face.unwrap_or_else(|| crate::ui::icon(&crate::icons::KEY_ROUND, S16, s.palette.ink_3));
    let control = eligible.then(|| {
        let control = id.clone();
        command(
            s,
            display::REVOKE_REVIEW,
            Weight::Plain,
            Size::Compact,
            !(page.busy || page.waits() || page.fills_in() || page.question.is_some()),
            move |s: &mut App, tx: &mut Tx| ask_revoke(s, &control, &entry, &grant, tx),
        )
        .key(id)
        .label(spoken)
    });
    listed(s, pane, key, mark, (&who, &timing), coverage, control)
}

fn flow(s: &App, pane: u64, entry: &Entry, grant: &FlowGrant, now: i64) -> El {
    let coverage = grant
        .covers
        .as_ref()
        .and_then(|covers| rules::edit::coverage(covers, Some(entry)));
    listed(
        s,
        pane,
        format!("secret-flow-grant-{}", grant.flow.flow_id),
        crate::ui::icon(&crate::icons::WORKFLOW, S16, s.palette.ink_3),
        (
            &format!("The automation {}", grant.flow.flow_id),
            &rules::flow_timing(grant, now),
        ),
        coverage,
        Some(open_flow(s, &grant.flow)),
    )
}

/// A permission's row, as every list of permissions draws it: who may use the
/// secret, and for how long.
fn listed(
    s: &App,
    pane: u64,
    key: String,
    mark: El,
    (who, timing): (&str, &str),
    coverage: Option<String>,
    control: Option<El>,
) -> El {
    let copy = [Some(who), Some(timing), coverage.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
    cards::listed(
        &s.palette,
        mark,
        super::fleet::listed_width(s, pane),
        cards::Part {
            key,
            line: display::Line {
                title: Some(who),
                scope: rules::listed_timing(timing),
                date: None,
                notes: coverage
                    .into_iter()
                    .map(|words| display::Note {
                        words,
                        warning: false,
                    })
                    .collect(),
            },
            control,
            help: None,
            copy,
            reached: false,
            focusable: true,
        },
    )
}

/// The button that opens the flow holding a grant in the Flows place.
pub(super) fn open_flow(s: &App, flow: &alfonso_core::wire::secrets::Flow) -> El {
    let page = &s.panes.sign_ins.secrets;
    let id = flow.flow_id.clone();
    let flow = flow.clone();
    command(
        s,
        "Open the automation",
        Weight::Plain,
        Size::Compact,
        !(page.busy || page.waits() || page.fills_in()),
        move |s: &mut App, tx: &mut Tx| {
            if s.windows.get(tx.window_key()).gate.looks_only() {
                return;
            }
            let request = wire::request(
                wire::Op::BasalFlowOverview,
                &wire::flows::overview_params(&None),
            );
            driver::send(s, Call::Plain(request), Purpose::Flow(flow.clone()), tx);
        },
    )
    .key(format!("secrets-flow-{id}"))
    .label(format!("Open automation {id}"))
}

/// The column an opened secret's details stand in, under its name.
pub(super) fn column() -> El {
    col().min_w(0.).w_full().gap(S6).pl(58.).pr(S12).pb(S12)
}

/// A heading inside an opened secret's details.
pub(super) fn heading(s: &App, words: &str) -> El {
    line(words, 11., SEMIBOLD, s.palette.ink_3)
        .role("heading")
        .pt(5.)
}

fn ask_revoke(s: &mut App, control: &str, entry: &Entry, grant: &Grant, tx: &mut Tx) {
    let ready = driver::control(s, control, tx, |page, input| {
        if !page.book.writable() || input.gate.check_press(input.press, input.now).is_err() {
            return false;
        }
        page.question = Some(Question::Revoke {
            entry: entry.clone(),
            grant: grant.clone(),
        });
        true
    });
    if ready == Some(true) {
        draw::show_question(s, tx);
    }
}

fn revoke(s: &mut App, tx: &mut Tx) {
    let now = s.fleet_model().now;
    let request = driver::control(s, CONFIRM, tx, |page, input| {
        let Some(Question::Revoke { entry, grant }) = &page.question else {
            return None;
        };
        page.book.revoke(entry, grant, now, input)
    })
    .flatten();
    if let Some(request) = request {
        s.panes.sign_ins.secrets.question = None;
        driver::send(s, Call::Plain(request), Purpose::Revoke(None), tx);
    }
}

/// The open secret's Delete button.
pub(super) const DELETE: &str = "secrets-delete";

const DELETE_WAKE: rune::WakeKey = rune::WakeKey::new(0x5345_4352_4554_444c);

pub(super) struct DeleteFace {
    name: String,
    pub(super) previous_note: Option<String>,
    pub(super) confirmation: Option<(String, String)>,
    wait: crate::ui::action::Waiting,
}

impl DeleteFace {
    fn begin(s: &mut App, name: String, confirmation: Option<(String, String)>, tx: &mut Tx) {
        let now = crate::gate::now(s);
        let wait = crate::ui::action::Waiting::start(now);
        let page = &mut s.panes.sign_ins.secrets;
        page.delete_face = Some(Self {
            name,
            previous_note: page.notice.clone(),
            confirmation,
            wait,
        });
        wait.wake(now, DELETE_WAKE, tx);
    }
}

pub(super) fn poll_feedback(s: &mut App, shown: bool, tx: &mut Tx) -> bool {
    use crate::ui::action::Waiting;
    let page = &s.panes.sign_ins.secrets;
    let Some(face) = &page.delete_face else {
        tx.cancel_wake(DELETE_WAKE);
        return false;
    };
    let now = crate::gate::now(s);
    let next = if shown && page.busy && page.opened.as_deref() == Some(face.name.as_str()) {
        face.wait.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, DELETE_WAKE, tx);
    if next == face.wait {
        return false;
    }
    let page = &mut s.panes.sign_ins.secrets;
    if next.busy() {
        page.delete_face.as_mut().unwrap().wait = next;
    } else {
        page.delete_face = None;
    }
    true
}

fn preview(s: &mut App, entry: &Entry, tx: &mut Tx) {
    let request = driver::control(s, DELETE, tx, |page, input| {
        page.book.delete_preview(entry, input)
    })
    .flatten();
    if let Some(request) = request {
        let window = s.windows.id_of(tx.window_key());
        DeleteFace::begin(s, entry.name.clone(), None, tx);
        driver::send(
            s,
            Call::Plain(request),
            Purpose::Preview {
                entry: entry.clone(),
                window,
            },
            tx,
        );
    }
}

pub(super) fn delete_time(_s: &App) -> i64 {
    let now = crate::state::now_ms();
    #[cfg(test)]
    let now = _s.panes.sign_ins.secrets.driver.test_now.unwrap_or(now);
    now
}

fn commit(s: &mut App, tx: &mut Tx) {
    let now = delete_time(s);
    let request = driver::control(s, CONFIRM, tx, |page, input| {
        let Some(Question::Delete { entry, statement }) = &page.question else {
            return Ok(None);
        };
        page.book
            .delete_commit(entry, statement, now, input)
            .map(|approval| approval.map(|approval| (entry.clone(), approval)))
    });
    match request {
        Some(Ok(Some((entry, approval)))) => {
            let confirmation = match &s.panes.sign_ins.secrets.question {
                Some(Question::Delete { statement, .. }) => {
                    let (title, words) =
                        rules::delete_question(&entry.name, draw::computer(s), Some(statement));
                    Some((title, words))
                }
                _ => None,
            };
            DeleteFace::begin(s, entry.name.clone(), confirmation, tx);
            s.panes.sign_ins.secrets.question = None;
            let request = wire::request(approval.op, &approval.params);
            let window = s.windows.id_of(tx.window_key());
            driver::send(
                s,
                Call::Plain(request),
                Purpose::Commit {
                    entry,
                    approval,
                    window,
                },
                tx,
            );
        }
        Some(Err(error)) => {
            let page = &mut s.panes.sign_ins.secrets;
            page.question = None;
            page.notice = Some(rules::refusal(&error).into());
        }
        _ => {}
    }
}
