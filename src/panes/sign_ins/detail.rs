use alfonso_core::gate::Press;
use alfonso_core::sign_ins::state::RowKey;
use alfonso_core::sign_ins::uses::{self, Listing, Part, Shared};
use alfonso_core::sign_ins::{
    gateway, plans,
    rows::{self, CopyFacts, RowAction, RowButton, RowStatus},
};
use alfonso_core::spoken;
use alfonso_core::wire::connectors::{Connector, Kind};
use rune::{Cursor, El, Key, Mods, Phase, PhysicalInput, col, el, row, text};

use super::{
    actions,
    list::{TITLE_INSET, command},
    note, row_key, session,
};
use crate::panes::flows::line;
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{CONTROL_REGULAR, RADIUS_CONTROL, S4, S6, S8, S10, S12, TEXT};
use crate::ui::{REGULAR, SEMIBOLD, key_cap};

const GIVEN: &str = "Only access you gave by hand is listed. Taking it away works at once; giving it back needs your approving device.";
const ARM_SIGN_OUT: &str = "Press again to sign out";
pub(super) const SIGN_OUT_NOTE: &str = "Nothing can use it until you turn it back on.";

/// The button of a plan that is shown beside it.
pub(super) const CHANGE_PLAN: &str = "Change plan…";

pub(super) struct Detail<'a> {
    pub connector: &'a Connector,
    /// The open listing: the row under one of the sections that list it.
    pub listing: &'a Listing,
    /// The plan's name, on the listing that shows the plan.
    pub plan: Option<&'a str>,
    pub provider_name: Option<&'a str>,
    pub status: &'a RowStatus,
    pub copy: Option<CopyFacts>,
    pub narrow: bool,
}

/// The open part and whether it names a service or purpose that isn't working.
pub(super) fn draw(s: &App, pane: u64, d: Detail<'_>) -> (El, bool) {
    let view = &s.panes.sign_ins;
    let vault = &view.vault;
    let r = d.connector;
    let at = d.listing;
    let id = r.id.as_str();
    let key = vault
        .row_key(id)
        .expect("an open row belongs to the inventory");
    let content = col().min_w(0.).gap(S8).pl(TITLE_INSET).pr(S12).pb(S12);
    if let Some(face) = session::row_face(s, id) {
        // A new key takes the old one's place under every section.
        return (
            content
                .children(uses::replace_scope(r).map(|scope| note(s, &scope)))
                .children(uses::replace_running(r).map(|running| note(s, running)))
                .child(session::draw(s, pane, face)),
            false,
        );
    }
    if vault.plan_picker_row() == Some(id)
        && uses::shows_plan(r, at.section)
        && let Some(provider) = r.fusiform_provider_id.as_deref()
        && let Some(picker) = plans::plan_picker(r, vault.price_read(provider))
    {
        return (
            content.child(plan_panel(s, pane, key, r, d.plan, picker, d.narrow)),
            false,
        );
    }
    let removing = view
        .row_feedback
        .remove
        .as_ref()
        .is_some_and(|remove| remove.at == *at);
    if !vault.unrecognised() && (view.remove.as_ref() == Some(&key) || removing) {
        return (
            content.child(remove_panel(
                s,
                pane,
                at,
                key,
                r,
                RemoveQuestion::here(s, r),
                d.narrow,
            )),
            false,
        );
    }
    let shared = uses::shared(r, at.section).map(|shared| shared_note(s, pane, at, &key, &shared));
    if let Some(copy) = &d.copy {
        return (
            super::at_home::draw::draw(s, pane, &d, copy, content, shared),
            false,
        );
    }
    let buttons = if vault.unrecognised() {
        Vec::new()
    } else {
        uses::buttons(r, at.section, true, d.provider_name)
    };
    let set_plan = buttons
        .iter()
        .find(|b| b.action == RowAction::SetPlan)
        .cloned();
    let (linked, not_working) = super::services::linked(s, pane, at, r, d.narrow)
        .map_or((None, false), |(lines, not_working)| {
            (Some(lines), not_working)
        });
    let content = if linked.is_some() {
        content.pr(S12 + S8)
    } else {
        content
    };
    let choices = if d.narrow {
        col().items_start()
    } else {
        row().center_y()
    };
    let grants: Vec<_> = view.grants.iter().map(|grant| grant.grant()).collect();
    let grants = vault.row_grants(id, &grants);
    let provider = vault.names().provider(r, d.provider_name);
    let content = content
        .children(shared)
        .children(
            vault
                .names()
                .account(r)
                .map(|who| fact(s, "Signed in as", who, None)),
        )
        .children(gateway::facts(r, vault.gateway_choices()).map(|facts| gateway_facts(s, &facts)))
        .children((d.plan.is_some() || set_plan.is_some()).then(|| {
            let control = set_plan.map(|mut button| {
                if d.plan.is_some() {
                    button.label = CHANGE_PLAN.into();
                }
                row_button(s, pane, at, button, false)
            });
            match d.plan {
                Some(plan) => fact(s, "Plan", &plan_fact(r, plan), control),
                None => row().min_w(0.).justify_end().children(control),
            }
        }))
        .children(view.cost.row(s, r).map(|cost| cost_fact(s, pane, at, cost)))
        .children(super::moving::fact(s, pane, at, r, &key))
        .children(super::outside::search_section(s, pane, at, r, provider))
        .children(condition_since(s, r).map(|time| fact(s, "Since", &time, None)))
        .children(
            d.status
                .opened_note
                .as_deref()
                .map(|message| note(s, message)),
        )
        .children(vault.done_notes(id).iter().map(|message| note(s, message)))
        .children(
            (view.preview == Some(super::scenes::Preview::Added) && id == "openrouter").then(
                || {
                    note(
                        s,
                        &alfonso_core::sign_ins::words::done_notes(
                            &[alfonso_core::wire::login::Note::KeyUnvalidated],
                            &r.name,
                        )[0],
                    )
                },
            ),
        );
    let choices = if linked.is_some() {
        row()
            .center_y()
            .flex_wrap()
            .pt(S12)
            .pb(S4)
            .border_sides([1., 0., 0., 0.], s.palette.rule)
            .border_layout()
    } else {
        choices
    };
    let content = content.children(linked);
    let drawn = content
        .children((!grants.is_empty()).then(|| {
            col()
                .min_w(0.)
                .gap(S4)
                .child(line("Access you gave", 11., SEMIBOLD, s.palette.ink_3).role("heading"))
                .children(grants.into_iter().map(|grant| {
                    let control = (!vault.unrecognised()).then(|| {
                        hold_control(
                            s,
                            pane,
                            at,
                            HoldTarget {
                                row: key.clone(),
                                grant: Some(grant.id.into()),
                            },
                            Some(grant.label),
                        )
                    });
                    row()
                        .min_w(0.)
                        .center_y()
                        .gap(S8)
                        .justify_between()
                        .child(
                            line(grant.label, 12.5, REGULAR, s.palette.ink)
                                .min_w(0.)
                                .shrink()
                                .wrap_anywhere(),
                        )
                        .children(control)
                }))
                .child(note(s, GIVEN))
        }))
        .child({
            // Remove stays last: keeping it here alone stands before it.
            let (remove, rest): (Vec<_>, Vec<_>) = buttons
                .into_iter()
                .filter(|b| b.action != RowAction::SetPlan)
                .partition(|b| b.action == RowAction::Remove);
            button_row(choices)
                .children(
                    rest.into_iter()
                        .map(|button| row_button(s, pane, at, button, true)),
                )
                .children(keep_here(s, pane, at, r))
                .children(
                    remove
                        .into_iter()
                        .map(|button| row_button(s, pane, at, button, true)),
                )
        })
        .children(armed_out(s, id).then(|| note(s, SIGN_OUT_NOTE)));
    (drawn, not_working)
}

/// `row` with the room between the buttons of an open listing: the same
/// whether they change a login here or on the computer that keeps it.
pub(super) fn button_row(row: El) -> El {
    row.gap(7.).min_w(0.)
}

/// The sentence on an open listing of an entry other sections list too,
/// each other section's name a link to the entry's listing there. Each
/// word is a piece of its own so the sentence wraps as words do; a link
/// keeps the punctuation right after it on its line.
fn shared_note(s: &App, pane: u64, at: &Listing, target: &RowKey, shared: &Shared) -> El {
    let p = &s.palette;
    let mut pieces: Vec<Vec<El>> = Vec::new();
    // Whether the next piece joins the last with no space between.
    let mut joined = false;
    let mut push = |piece: El, joined: &mut bool| {
        match pieces.last_mut() {
            Some(last) if *joined => last.push(piece),
            _ => pieces.push(vec![piece]),
        }
        *joined = true;
    };
    for part in &shared.parts {
        match part {
            Part::Words(words) => {
                for (n, word) in words.split(' ').enumerate() {
                    if n > 0 {
                        joined = false;
                    }
                    if !word.is_empty() {
                        push(
                            text(word).font(TEXT).color(p.ink_3).a11y_hidden(),
                            &mut joined,
                        );
                    }
                }
            }
            Part::Section(section) => {
                let to = Listing::new(*section, at.id.as_str());
                let key = format!("{}-to-{}", row_key(pane, at), section.slug());
                let (pointer, keyboard) = ((to.clone(), target.clone()), (to, target.clone()));
                let control = key.clone();
                push(
                    text(section.heading())
                        .font(TEXT)
                        .color(p.link_ink)
                        .key(key)
                        .role("link")
                        .label(section.heading())
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                            actions::jump(s, pane, &pointer.0, &pointer.1, tx)
                        })
                        .on_key(move |s: &mut App, event, tx| {
                            if tx.focused() != Some(control.as_str())
                                || event.key != Key::Enter
                                || event.mods != Mods::default()
                            {
                                return false;
                            }
                            if !tx.key_repeat() {
                                actions::jump(s, pane, &keyboard.0, &keyboard.1, tx);
                            }
                            true
                        }),
                    &mut joined,
                );
            }
        }
    }
    row()
        .key(format!("{}-shared", row_key(pane, at)))
        .role("group")
        .label(shared.sentence())
        .min_w(0.)
        .flex_wrap()
        .gap(S4)
        .children(
            pieces
                .into_iter()
                .map(|piece| row().center_y().children(piece)),
        )
}

pub(super) fn condition_since(s: &App, row: &Connector) -> Option<String> {
    let ms = i64::try_from(rows::shown_condition(row)?.since_ms).ok()?;
    let zone = s.zone();
    let now = s.fleet_model().now;
    let words = alfonso_core::model::written_at(ms, now, zone);
    let today = zone.at(ms)?.date_naive() == zone.at(now)?.date_naive();
    Some(if today {
        format!("Today, {words}")
    } else {
        words
    })
}

/// A gateway's settings as the vault reads them back. They can't be changed
/// once added, so they are shown as facts, not fields.
fn gateway_facts(s: &App, facts: &gateway::Facts) -> El {
    col()
        .min_w(0.)
        .gap(S8)
        .child(fact(s, gateway::ADDRESS_FACT, &facts.address, None))
        .child(fact(s, gateway::KEY_SENT_FACT, &facts.key_sent, None))
        .child(fact(s, gateway::HEADERS_FACT, &facts.headers, None))
        .child(fact(s, gateway::MODELS_FACT, &facts.models, None))
}

pub(super) fn fact(s: &App, label: &str, value: &str, action: Option<El>) -> El {
    fact_row(
        s,
        label,
        text(value.to_owned())
            .font(TEXT)
            .color(s.palette.ink_2)
            .wrap_anywhere(),
        action,
    )
}

/// The key's cost and, where it can be changed here, Change cost…, which
/// opens the cost dialog for the key.
fn cost_fact(
    s: &App,
    pane: u64,
    at: &Listing,
    cost: alfonso_core::sign_ins::cost::words::Row,
) -> El {
    let view: &super::State = &s.panes.sign_ins;
    let said = match cost.detail.as_str() {
        "" => cost.basis.to_owned(),
        detail => format!("{} · {detail}", cost.basis),
    };
    let value = text(said)
        .font(TEXT)
        .color(s.palette.ink_2)
        .spans(vec![rune::Span::new(0, cost.basis.len()).weight(SEMIBOLD)])
        .min_w(0.)
        .wrap_anywhere();
    let warning = |message: String| {
        text(message)
            .font(TEXT)
            .color(s.palette.page_warning)
            .min_w(0.)
            .wrap_anywhere()
    };
    let key = format!("{}-cost-warning", row_key(pane, at));
    let under = if cost.unsaid {
        Some(super::cost::unsaid_line(cost.warning, key, warning))
    } else {
        cost.warning.map(|message| warning(message).key(key))
    };
    let change =
        (!view.vault.unrecognised() && super::cost_edit::can_open(view, &at.id)).then(|| {
            let control = format!("{}-change-cost", row_key(pane, at));
            let (key, from) = (at.id.clone(), control.clone());
            command(
                s,
                alfonso_core::sign_ins::cost::face::CHANGE_COST,
                Weight::Plain,
                Size::Compact,
                true,
                move |s: &mut App, tx: &mut rune::Tx| {
                    super::cost_edit::open(s, &key, from.clone(), tx);
                },
            )
            .key(control)
        });
    // The warning, and the room kept for one, stand under the line and not in
    // it: beside the value they would lift it above its label and its button.
    col()
        .key(format!("{}-cost", row_key(pane, at)))
        .min_w(0.)
        .gap(S4)
        .child(fact_row(s, "Cost", value, change))
        .children(under.map(|under| col().w_full().min_w(0.).pl(FACT_VALUE).child(under)))
}

/// How wide the labels of the facts are, and the room to their values.
const FACT_LABEL: f32 = 98.;
const FACT_GAP: f32 = S10;
/// Where the values start, for a line under one.
pub(super) const FACT_VALUE: f32 = FACT_LABEL + FACT_GAP;

pub(super) fn fact_row(s: &App, label: &str, value: El, action: Option<El>) -> El {
    // The label has the value's font, so that both stand on one line, with a
    // button in the middle of it.
    row()
        .min_w(0.)
        .center_y()
        .gap(FACT_GAP)
        .child(
            text(label.to_owned())
                .font(TEXT)
                .color(s.palette.ink_3)
                .w(FACT_LABEL),
        )
        .child(value.grow(1.).shrink().min_w(0.))
        .children(action)
}

pub(super) fn plan_fact(r: &Connector, plan: &str) -> String {
    match r.plan.as_ref().map(|plan| plan.source.as_str()) {
        Some("operator") => format!("{plan}, set by you"),
        Some("detected") => format!("{plan}, found by the vault"),
        _ => plan.into(),
    }
}

pub(super) fn armed_out(s: &App, id: &str) -> bool {
    let view = &s.panes.sign_ins;
    view.preview == Some(super::scenes::Preview::SignOut) && id == "claude"
        || view.vault.armed().is_some_and(|(row, op)| {
            row == id && matches!(op.kind, "admin.logout" | "manage.logout")
        })
}

/// The button that keeps the open row on this computer alone, or shares it
/// again, while keys and secrets sync. A row whose computers hold different
/// values takes no change until one is kept, and a copy kept on another
/// computer is changed there.
fn keep_here(s: &App, pane: u64, at: &Listing, r: &Connector) -> Option<El> {
    use super::this_computer_only::{Press, button};
    use alfonso_core::sign_ins::this_computer_only::{Change, offer};
    let view = &s.panes.sign_ins;
    if view.vault.unrecognised()
        || r.kind == Kind::Unknown
        || r.home_computer.is_some()
        || r.sync_conflict.is_some()
        // It is about to be kept on another computer.
        || r.moving.is_some()
    {
        return None;
    }
    let change = offer(r.this_computer_only, super::sync_setting::on(s))?;
    // The row as drawn: a press made over a list that changed since sends
    // nothing.
    let row = view.vault.row_key(&r.id)?;
    let listing = at.clone();
    let keep = change == Change::Keep;
    Some(button(
        s,
        keep_key(pane, at),
        &row.clone(),
        Press {
            change,
            name: view.vault.names().name(r).to_owned(),
            synced: r.sync.is_some(),
            send: std::rc::Rc::new(move |s: &mut App, control: &str, tx: &mut rune::Tx| {
                actions::mark(s, &listing, &row, keep, control, tx);
            }),
        },
    ))
}

/// The key of the open listing `at`'s button for keeping it here alone.
pub(super) fn keep_key(pane: u64, at: &Listing) -> String {
    format!("{}-this-computer-only", row_key(pane, at))
}

pub(super) fn action_key(pane: u64, at: &Listing, action: &RowAction) -> String {
    format!("{}-{}", row_key(pane, at), actions::shortcut(action).1)
}

/// The button `face` on the listing `at`. Its key names the listing, so a
/// press on one listing's button is never taken for another's.
pub(super) fn row_button(s: &App, pane: u64, at: &Listing, face: RowButton, hint: bool) -> El {
    let target = s
        .panes
        .sign_ins
        .vault
        .row_key(&at.id)
        .expect("a row action has an inventory row");
    row_button_on(s, pane, at, face, hint, Some(target))
}

/// The same, acting on `target`: the listing's own row, or its login as the
/// computer that keeps it lists it. Without one it stands grey.
pub(super) fn row_button_on(
    s: &App,
    pane: u64,
    at: &Listing,
    face: RowButton,
    hint: bool,
    target: Option<RowKey>,
) -> El {
    let id = at.id.as_str();
    let key = action_key(pane, at, &face.action);
    let action = face.action;
    let shortcut = actions::shortcut(&action).0;
    let armed = action == RowAction::SignOut && armed_out(s, id);
    let label = if armed { ARM_SIGN_OUT } else { &face.label };
    let listing = at.clone();
    let control_key = key.clone();
    let weight = if armed || hint && matches!(action, RowAction::OpenPage(_)) {
        Weight::Primary
    } else {
        Weight::Plain
    };
    let wait = s.panes.sign_ins.row_feedback.row_start(at).filter(|start| {
        matches!(&start.from, super::row_feedback::From::Row(started) if started == &action)
    }).map(|start| start.wait).unwrap_or_default();
    let starts = matches!(action, RowAction::SignInAgain | RowAction::ReplaceKey);
    let pending = "Opening…";
    let enabled = target.is_some();
    let press = move |s: &mut App, tx: &mut rune::Tx| {
        if let Some(target) = &target {
            actions::action(s, pane, &listing, target, &action, &control_key, tx);
        }
    };
    let control = if starts {
        super::list::waiting_command(
            s,
            (label, pending),
            (weight, Size::Compact),
            enabled,
            wait,
            press,
        )
    } else {
        command(s, label, weight, Size::Compact, enabled, press)
    }
    .key(key);
    let vault = &s.panes.sign_ins.vault;
    let connector = vault
        .rows()
        .and_then(|rows| rows.iter().find(|row| row.id == at.id));
    let control = match connector {
        Some(connector) => control.label(spoken::about(
            wait.words(label, pending),
            &super::list::called(s, connector, at),
            sentences::Language::English,
        )),
        None => control,
    };
    row()
        .min_w(0.)
        .center_y()
        .gap(5.)
        .child(control)
        .children(hint.then(|| key_cap(shortcut, &s.palette).a11y_hidden()))
}

pub(super) fn panel_surface(s: &App) -> El {
    col()
        .min_w(0.)
        .gap(S8)
        .px(S12)
        .py(S10)
        .radius(8.)
        .fill(s.palette.sheet_2)
}

/// What the open listing asks in place of its details: whether to remove the
/// row, or which plan it is on.
pub(super) const QUESTION_KEY: &str = "sign-ins-question";

fn panel(s: &App, title: &str) -> El {
    panel_surface(s).child(
        line(title, 13., SEMIBOLD, s.palette.ink)
            .min_w(0.)
            .wrap_anywhere(),
    )
}

fn cancel(s: &App, pane: u64, label: &str) -> El {
    row()
        .center_y()
        .gap(5.)
        .child(
            command(
                s,
                label,
                Weight::Plain,
                Size::Form,
                true,
                move |s: &mut App, tx: &mut rune::Tx| actions::cancel_panel(s, pane, tx),
            )
            .key("sign-ins-cancel"),
        )
        .child(key_cap("Esc", &s.palette).a11y_hidden())
}

pub(super) fn plan_panel(
    s: &App,
    pane: u64,
    key: RowKey,
    row_data: &Connector,
    plan: Option<&str>,
    picker: plans::PlanPicker<'_>,
    narrow: bool,
) -> El {
    let p = &s.palette;
    let view = &s.panes.sign_ins;
    let showing = row_data.plan.as_ref();
    let picked = view
        .tier
        .as_deref()
        .filter(|tier| picker.plans.iter().any(|plan| plan.tier == *tier));
    let current = showing.map(|plan| plan.tier.as_str());
    let chosen = picked.or(current);
    let set = picked
        .filter(|tier| Some(*tier) != current)
        .map(str::to_owned);
    let words = if picker.empty.is_none() && picker.withdrawn.is_none() {
        plan.zip(showing)
            .map(|(plan, showing)| match showing.source.as_str() {
                "detected" => {
                    format!("The vault found {plan}. Set it yourself only if that is wrong.")
                }
                _ => plan_fact(row_data, plan),
            })
    } else {
        None
    };
    let mut surface = panel(s, &format!("{}’s plan", view.vault.names().name(row_data)))
        .key(QUESTION_KEY)
        .children(words.as_deref().map(|message| note(s, message)))
        .children(picker.withdrawn.map(|message| note(s, message)))
        .children(picker.failure.map(|message| note(s, message)))
        .children(picker.empty.map(|message| note(s, message)));
    if !picker.plans.is_empty() {
        surface = surface.child(
            col()
                .role("radiogroup")
                .label("Plans")
                .radius(8.)
                .clip_rounded(8.)
                .children(picker.plans.into_iter().map(|plan| {
                    let name = plans::plan_name(plan);
                    let label: &str = &name;
                    let selected = chosen == Some(plan.tier.as_str());
                    let tier = plan.tier.clone();
                    let keyboard = tier.clone();
                    let found = current == Some(&tier)
                        && showing.is_some_and(|plan| plan.source == "detected");
                    row()
                        .w_full()
                        .min_w(0.)
                        .center_y()
                        .gap(S8)
                        .px(S8)
                        .py(S6)
                        .key(format!("sign-ins-plan-{tier}"))
                        .role("radio")
                        .label(label)
                        .checked(selected)
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .fill(if selected { p.sheet_3 } else { p.sheet })
                        .children(label.chars().next().map(|initial| {
                            el().size(20., 20.)
                                .radius(5.)
                                .fill(p.sheet_2)
                                .center()
                                .a11y_hidden()
                                .child(line(initial.to_string(), 11., SEMIBOLD, p.ink_3))
                        }))
                        .child(
                            line(label, 12.5, REGULAR, p.ink)
                                .min_w(0.)
                                .shrink()
                                .grow(1.)
                                .truncate(),
                        )
                        .children(found.then(|| line("Found by the vault", 11.5, REGULAR, p.ink_3)))
                        .on_press(move |s: &mut App| actions::select_plan(s, &tier))
                        .on_key(move |s: &mut App, ev, tx| {
                            if ev.mods != Mods::default()
                                || !matches!(&ev.key, Key::Enter | Key::Text(_))
                            {
                                return false;
                            }
                            if matches!(&ev.key, Key::Text(letter) if letter != " ") {
                                return false;
                            }
                            if !tx.key_repeat() {
                                actions::select_plan(s, &keyboard);
                            }
                            true
                        })
                })),
        );
        let enabled = set.is_some() && picker.can_set;
        let plan_key = key.clone();
        surface = surface.child(
            (if narrow {
                col().items_start()
            } else {
                row().center_y()
            })
            .min_w(0.)
            .gap(S6)
            .child(
                row()
                    .center_y()
                    .gap(5.)
                    .child(
                        command(
                            s,
                            "Set this plan",
                            Weight::Primary,
                            Size::Form,
                            enabled,
                            move |s: &mut App, tx: &mut rune::Tx| {
                                if let Some(tier) = &set {
                                    actions::pick_plan(s, &plan_key, Some(tier), tx);
                                }
                            },
                        )
                        .key("sign-ins-set-this-plan"),
                    )
                    .child(key_cap("Return", p).a11y_hidden()),
            )
            .children(picker.clear.map(|label| {
                command(
                    s,
                    label,
                    Weight::Plain,
                    Size::Form,
                    true,
                    move |s: &mut App, tx: &mut rune::Tx| actions::pick_plan(s, &key, None, tx),
                )
            }))
            .child(cancel(s, pane, "Cancel")),
        );
    } else {
        surface = surface.child(
            row()
                .gap(S6)
                .children(picker.clear.map(|label| {
                    command(
                        s,
                        label,
                        Weight::Plain,
                        Size::Form,
                        true,
                        move |s: &mut App, tx: &mut rune::Tx| actions::pick_plan(s, &key, None, tx),
                    )
                }))
                .child(cancel(s, pane, "Close")),
        );
    }
    surface
}

/// What tells `r` from another sign-in to the same service: two may differ by
/// their labels alone.
pub(super) fn told_apart<'a>(s: &'a App, r: &'a Connector) -> Option<&'a str> {
    let names = s.panes.sign_ins.vault.names();
    names
        .account(r)
        .or_else(|| names.label(r).filter(|_| r.kind == Kind::Account))
}

/// What the question before a removal asks, and what it says the removal does.
pub(super) struct RemoveQuestion {
    pub title: String,
    pub explanation: std::borrow::Cow<'static, str>,
}

impl RemoveQuestion {
    /// For the row `r` of this computer's own vault.
    fn here(s: &App, r: &Connector) -> Self {
        let shown = s.panes.sign_ins.vault.names().name(r);
        Self {
            title: match told_apart(s, r) {
                Some(who) => format!("Remove {shown}, {who}?"),
                None => format!("Remove {shown}?"),
            },
            explanation: if r.kind == Kind::ApiKey {
                "This deletes the key from the vault on this computer. It can’t be brought back: to use it again, you add the key again."
            } else {
                "This deletes the sign-in from the vault on this computer. It can’t be brought back: to use it again, you sign in again."
            }
            .into(),
        }
    }
}

pub(super) fn remove_panel(
    s: &App,
    pane: u64,
    at: &Listing,
    key: RowKey,
    r: &Connector,
    question: RemoveQuestion,
    narrow: bool,
) -> El {
    let busy = s
        .panes
        .sign_ins
        .row_feedback
        .remove
        .as_ref()
        .is_some_and(|remove| remove.at == *at);
    panel(s, &question.title)
        .key(QUESTION_KEY)
        .child(note(s, &question.explanation).opacity(if busy { 0.55 } else { 1. }))
        // An entry listed under several sections goes from all of them.
        .children(uses::remove_scope(r).map(|scope| note(s, &scope)))
        .child(super::losers::sentence(s, r))
        .children(r.home_computer.is_none().then(|| {
            note(
                s,
                "After the hold, this computer asks you to verify it\u{2019}s you.",
            )
        }))
        .child(
            (if narrow {
                col().items_start()
            } else {
                row().center_y()
            })
            .gap(S8)
            .child(
                row()
                    .center_y()
                    .gap(5.)
                    .child(hold_control(
                        s,
                        pane,
                        at,
                        HoldTarget {
                            row: key,
                            grant: None,
                        },
                        None,
                    ))
                    .child(key_cap("r", &s.palette).a11y_hidden()),
            )
            .child(cancel(s, pane, "Cancel")),
        )
}

#[derive(Clone)]
pub(super) struct HoldTarget {
    pub row: RowKey,
    pub grant: Option<String>,
}

/// The key of the hold that removes the row, or takes away its `grant`,
/// on the listing `at`.
pub(super) fn hold_key(pane: u64, at: &Listing, grant: Option<&str>) -> String {
    let row = row_key(pane, at);
    grant.map_or_else(
        || format!("{row}-hold-remove"),
        |id| format!("{row}-hold-grant-{id}"),
    )
}

fn hold_control(s: &App, pane: u64, at: &Listing, target: HoldTarget, of: Option<&str>) -> El {
    let key = hold_key(pane, at, target.grant.as_deref());
    let row_id = target.row.id();
    let p = &s.palette;
    let view = &s.panes.sign_ins;
    let waiting = view
        .row_feedback
        .remove
        .as_ref()
        .filter(|remove| remove.at == *at && target.grant.is_none());
    let rest = "Hold to remove";
    let pending = "Removing…";
    if let Some(waiting) = waiting {
        let label = waiting.wait.words(rest, pending);
        return crate::ui::action::dim_waiting(
            row()
                .key(key)
                .role("button")
                .label(label)
                .focusable(true)
                .h(CONTROL_REGULAR)
                .radius(RADIUS_CONTROL)
                .px(S10)
                .center_y()
                .clip_rounded(6.)
                .fill(p.danger)
                .border(1., p.danger)
                .border_layout()
                .child(
                    line(
                        label,
                        crate::ui::scale::ACTION_LABEL.size,
                        SEMIBOLD,
                        p.sheet,
                    )
                    .nowrap(),
                )
                .w(hold_room()),
        );
    }
    let progress = actions::progress(view, &key);
    let armed = view.vault.armed().is_some_and(|(id, op)| {
        id == row_id
            && match &target.grant {
                Some(grant) => op.kind == "admin.grant_revoke_v2" && &op.target == grant,
                None => matches!(op.kind, "admin.remove" | "manage.remove"),
            }
    });
    let label = match (progress.is_some(), armed, target.grant.is_some()) {
        (true, _, _) => "Keep holding",
        (_, true, true) => "Press again to take away",
        (_, true, false) => "Press again to remove",
        (_, _, true) => "Hold to take away",
        (_, _, false) => "Hold to remove",
    };
    let grant = target.grant.is_some();
    let (pointer, activation) = (target.clone(), target.clone());
    let (pointer_key, assistive_key, keyboard_key) = (key.clone(), key.clone(), key.clone());
    let focus_key = key.clone();
    // Every grant of the row has the same words, so each says which it is.
    let spoken = match of {
        Some(of) => spoken::about(label, of, sentences::Language::English),
        None => label.to_owned(),
    };
    let control = row().key(key).role("button").label(spoken).focusable(true).cursor(Cursor::Pointer)
        .h(CONTROL_REGULAR).radius(RADIUS_CONTROL).px(S10).center_y().clip_rounded(6.)
        .fill(if grant { p.sheet } else { p.danger })
        .border(1., if grant { p.control_rule } else { p.danger }).border_layout()
        .children(progress.map(|progress| row().absolute(0., 0.).w_full().h_full().a11y_hidden()
            .children([el().grow(progress.max(0.001)).h_full().fill(p.ink.alpha(0.16)), el().grow((1. - progress).max(0.001)).h_full()])))
        .child(line(label, 12., SEMIBOLD, if grant { p.ink } else { p.sheet }).nowrap())
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down => actions::begin_hold(s, &pointer, &pointer_key, None, Press::of_pointer(false, drag.clicks as usize), tx),
            Phase::Up => { actions::release_hold(s, None); }
            Phase::Move => {}
        })
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            if tx.assistive_press() {
                let press = s.press_kind(&assistive_key, tx);
                actions::begin_hold(s, &activation, &assistive_key, None, press, tx);
            }
        })
        .on_key(move |s: &mut App, ev, tx| {
            if !matches!(&ev.key, Key::Enter) && !matches!(&ev.key, Key::Text(letter) if letter == " " || (!grant && letter == "r")) {
                return false;
            }
            if ev.mods == Mods::default() && !tx.key_repeat() {
                let press = s.press_kind(&keyboard_key, tx);
                actions::begin_hold(s, &target, &keyboard_key, Some(ev.key.clone()), press, tx);
            }
            true
        })
        .on_focus_change(move |s: &mut App, focused, _| {
            if !focused { actions::focus_lost(s, &focus_key); }
        })
        .on_physical_input(|s: &mut App, event, _| {
            if matches!(event, PhysicalInput::FocusLost) { actions::cancel_hold(s); }
            false
        });
    if grant {
        control
    } else {
        control.w(hold_room())
    }
}

fn hold_room() -> f32 {
    use crate::ui::action::{Size, Weight, width};
    width("Press again to remove", Weight::Danger, Size::Form, false)
}
