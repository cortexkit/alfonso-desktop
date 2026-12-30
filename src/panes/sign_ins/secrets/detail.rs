use alfonso_core::sign_ins::secrets as rules;
use alfonso_core::wire;
use alfonso_core::wire::secrets::{Entry, FlowGrant, Grant, SecretState};
use rune::{El, GrowthSpec, Tx, col, el, row};

use super::{
    Question,
    draw::{self, CONFIRM},
    driver::{self, Call, Purpose},
};
use crate::panes::flows::line;
use crate::panes::sign_ins::{list::command, note};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S6, S8, S12};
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
    let mut details = column()
        .child(super::edit::view::used_on(s, window, entry, destination))
        .children(rules::location(entry).map(|location| fact(s, "Key goes", &location)))
        .children(super::edit::view::key_fact(s, window, entry))
        .children(no_access.map(|words| note(s, words)));
    let asked = match &page.question {
        Some(Question::Delete {
            entry: chosen,
            statement,
        }) if chosen.name == *name => Some(statement),
        _ => None,
    };
    if page.preview == Some(super::scenes::Preview::Delete) || asked.is_some() {
        let computer = draw::computer(s);
        let button = alfonso_core::panes::computer_check::verify_to("Delete");
        let (title, words) = rules::delete_question(name, computer, asked);
        return details.child(draw::confirm_panel(
            s,
            &title,
            Some(words.as_str()),
            &button,
            true,
            commit,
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
                .gap(3.)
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
                            ordinary(s, entry, grant, now)
                        } else {
                            entry
                                .flow_grants
                                .get(i.saturating_sub(entry.grants.len()))
                                .map_or_else(rune::el, |grant| flow(s, entry, grant, now))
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
                command(
                    s,
                    &if page.busy {
                        "Deleting…".into()
                    } else {
                        format!("Delete {name}…")
                    },
                    Weight::Plain,
                    Size::Compact,
                    !(page.busy || page.waits() || page.fills_in()),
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

fn ordinary(s: &App, entry: &Entry, grant: &Grant, now: i64) -> El {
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
            avatar(s, agent, 16.)
                .key(format!("secret-grant-avatar-{}", grant.grant_id))
                .a11y_hidden()
        });
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .justify_between()
        .child(
            grant_words(s, &who, &timing, face)
                .children(coverage.as_deref().map(|words| note(s, words))),
        )
        .children(eligible.then(|| {
            let control = id.clone();
            command(
                s,
                "Revoke",
                Weight::Plain,
                Size::Compact,
                !(page.busy || page.waits() || page.fills_in() || page.question.is_some()),
                move |s: &mut App, tx: &mut Tx| ask_revoke(s, &control, &entry, &grant, tx),
            )
            .key(id)
            .label(spoken)
        }))
}

fn flow(s: &App, entry: &Entry, grant: &FlowGrant, now: i64) -> El {
    let coverage = grant
        .covers
        .as_ref()
        .and_then(|covers| rules::edit::coverage(covers, Some(entry)));
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .justify_between()
        .child(
            grant_words(
                s,
                &rules::flow_holder(grant),
                &rules::flow_timing(grant, now),
                None,
            )
            .children(coverage.as_deref().map(|words| note(s, words))),
        )
        .child(open_flow(s, &grant.flow))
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

pub(super) fn grant_words(s: &App, who: &str, timing: &str, face: Option<El>) -> El {
    /// The name's first-line box, which centres its avatar.
    const NAME_LINE: f32 = 13. * crate::panes::LINE_HEIGHT;

    col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(1.)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S6)
                .children(face.map(|face| el().h(NAME_LINE).center_y().child(face)))
                .child(
                    line(who, 13., REGULAR, s.palette.ink)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                ),
        )
        .child(note(s, timing))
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

fn preview(s: &mut App, entry: &Entry, tx: &mut Tx) {
    let request = driver::control(s, DELETE, tx, |page, input| {
        page.book.delete_preview(entry, input)
    })
    .flatten();
    if let Some(request) = request {
        let window = s.windows.id_of(tx.window_key());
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
