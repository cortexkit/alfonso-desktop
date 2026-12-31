//! Restore reviews sit with the automation list, sharing its scroll viewport.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
};

use alfonso_core::{
    panes::flows::{
        self as rules,
        restore::{self, *},
    },
    wire::flows::{Scope, Tab},
};
use rune::{El, Tx, col, el, row};
use sentences::{Piece, Sentence, text};

use crate::{
    icons,
    source::flow_reads::restore::{self as source, Route},
    state::{App, InWindow},
    ui::{
        self,
        action::{self, Painted, Size, Weight},
        scale::{RADIUS_CARD, S4, S6, S8, S12, S16},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Row {
    CanGoOn,
    Reminders,
}

#[derive(Default)]
pub(super) struct Window {
    open: BTreeMap<Option<String>, Open>,
    painted: RefCell<PaintedChoices>,
}

struct Open {
    key: Key,
    row: Row,
}

#[derive(Default)]
struct PaintedChoices {
    revision: u64,
    last: BTreeMap<String, Weak<Painted<ChoiceAt>>>,
}

#[derive(PartialEq)]
struct ChoiceAt {
    route: Option<Route>,
    key: Key,
    choice: Choice,
}

fn same_review(a: &Key, b: &Key) -> bool {
    a.run() == b.run() && a.review_id() == b.review_id()
}

pub(super) fn cards(
    s: &InWindow,
    pane: u64,
    sources: &rules::Sources<'_>,
    scope: &Scope,
) -> Vec<El> {
    sources
        .list
        .iter()
        .filter_map(|computer| {
            let (review, route) = s.data.flow_restore.review(computer.computer)?;
            let open = s
                .window()
                .panes
                .flows
                .restore
                .open
                .get(&computer.computer.map(str::to_owned));
            let mut page = review.page().clone();
            if let Status::Pending(card) = &mut page.status {
                card.detail = match open
                    .filter(|open| same_review(&open.key, &card.key))
                    .map(|open| open.row)
                {
                    Some(Row::CanGoOn) => Some(Detail::CanGoOn),
                    Some(Row::Reminders) => Some(
                        card.detail
                            .take()
                            .filter(|detail| matches!(detail, Detail::Reminders(_)))
                            .unwrap_or_else(|| Detail::Reminders(Default::default())),
                    ),
                    None => None,
                };
            }
            let words = restore::words(&page, computer.computer.map(|_| computer.name), &s.model);
            let body =
                if let (Some(words_card), Status::Pending(facts)) = (words.card, &page.status) {
                    card(
                        s,
                        pane,
                        *computer,
                        scope,
                        review,
                        route,
                        words_card,
                        facts,
                        words.notice,
                    )
                } else {
                    notice(s, pane, computer.computer, words.notice?)
                };
            Some(
                col()
                    .w_full()
                    .min_w(0.)
                    .px(super::GUTTER)
                    .pb(S8)
                    .child(body),
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn card(
    s: &InWindow,
    pane: u64,
    computer: rules::Source<'_>,
    scope: &Scope,
    review: &Review,
    route: Option<Route>,
    words: ReviewCardWords,
    facts: &Card,
    news: Option<ReviewNoticeWords>,
) -> El {
    let p = &s.palette;
    let name = computer.computer;
    let opened = match &words.detail {
        Some(ReviewDetailWords::CanGoOn { .. }) => Some(Row::CanGoOn),
        Some(ReviewDetailWords::Reminders(_)) => Some(Row::Reminders),
        None => s
            .window()
            .panes
            .flows
            .restore
            .open
            .get(&name.map(str::to_owned))
            .filter(|open| same_review(&open.key, &words.key))
            .map(|open| open.row),
    };
    let detail = |row| {
        (opened == Some(row)).then(|| match &words.detail {
            Some(ReviewDetailWords::CanGoOn { intro, count, .. }) => {
                can_go_on(s, computer, scope, review, intro, *count)
            }
            Some(ReviewDetailWords::Reminders(list)) => reminders(s, pane, name, &words.key, list),
            None => col(),
        })
    };
    let action =
        |choice, weight| choice_button(s, pane, name, &words.key, route, facts, choice, weight);
    let buttons: Vec<_> = match words.buttons {
        Some(ReviewButtons::Choices {
            switch_back_on,
            keep_all_off,
        }) => vec![
            action(switch_back_on, Weight::Primary),
            action(keep_all_off, Weight::Plain),
        ],
        Some(ReviewButtons::Done(done)) => vec![action(done, Weight::Primary)],
        None => Vec::new(),
    };
    col()
        .key(key(pane, name, "card"))
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S16)
        .radius(RADIUS_CARD)
        .fill(p.sheet)
        .child(line(s, text(&words.heading), true).role("heading"))
        .children(
            words
                .intro
                .as_ref()
                .map(|intro| line(s, text(intro), false).pt(S4)),
        )
        .children(news.map(|news| notice(s, pane, name, news).pt(S8)))
        .child(
            col()
                .pt(S12)
                .child(rule(s))
                .child(disclosure(
                    s,
                    pane,
                    name,
                    &words.key,
                    Row::CanGoOn,
                    &words.can_go_on,
                    opened,
                ))
                .children(detail(Row::CanGoOn))
                .child(rule(s))
                .child(disclosure(
                    s,
                    pane,
                    name,
                    &words.key,
                    Row::Reminders,
                    &words.reminders,
                    opened,
                ))
                .children(detail(Row::Reminders))
                .child(rule(s)),
        )
        .children((!buttons.is_empty()).then(|| {
            row()
                .pt(S12)
                .min_w(0.)
                .gap(S8)
                .flex_wrap()
                .children(buttons)
        }))
        .children(words.advice.as_ref().map(|words| {
            rune::text(text(words))
                .font(ui::scale::FLOW_RESTORE_NOTE)
                .color(p.ink_3)
                .min_w(0.)
                .wrap()
                .pt(S12)
        }))
}

fn line(s: &App, words: String, emphasized: bool) -> El {
    let (font, color) = if emphasized {
        (ui::scale::TITLE, s.palette.ink)
    } else {
        (ui::scale::FLOW_RESTORE_TEXT, s.palette.ink_2)
    };
    rune::text(words).font(font).color(color).min_w(0.).wrap()
}

fn rule(s: &App) -> El {
    el().w_full().h(1.).fill(s.palette.rule)
}

fn key(pane: u64, computer: Option<&str>, control: &str) -> String {
    let place = computer.map_or_else(|| "here".into(), |id| format!("there-{id}"));
    format!("flow-restore-{pane}-{place}-{control}")
}

fn in_sight(s: &App, pane: u64, tx: &Tx) -> bool {
    s.view_of(tx.window_key()).id == rules::SAVED_PLACE_ID
        && s.data.flows.tab == Tab::Flows
        && s.shown_panes(tx.window_key())
            .contains(&(pane, crate::views::Component::Flows))
}

pub(crate) fn settle_focus(s: &mut App, tx: &mut Tx) {
    let which = tx.window_key();
    if s.view_of(which).id != rules::SAVED_PLACE_ID || s.data.flows.tab != Tab::Flows {
        if !s.windows.get(which).panes.flows.restore.open.is_empty() {
            s.windows.get_mut(which).panes.flows.restore.open.clear();
        }
        return;
    }
    let Some(pane) = tx
        .focused()
        .and_then(|id| id.strip_prefix("flow-restore-"))
        .and_then(|suffix| suffix.split_once('-'))
        .and_then(|(pane, _)| pane.parse::<u64>().ok())
    else {
        return;
    };
    if !in_sight(s, pane, tx) {
        return;
    }
    let sources = super::sources(s, &s.data.flows.scope);
    let held = sources.list.iter().any(|computer| {
        let Some((review, _)) = s.data.flow_restore.review(computer.computer) else {
            return false;
        };
        let has = |name| {
            tx.focused()
                .is_some_and(|id| id == key(pane, computer.computer, name))
        };
        let page = review.page();
        if matches!(page.notice, Some(Notice::Unknown { can_check: true })) && has("check") {
            return true;
        }
        let Status::Pending(card) = &page.status else {
            return false;
        };
        has("ready")
            || has("reminders")
            || (card.buttons.is_some() && has("keep-off"))
            || (card.count > 0 && card.buttons.is_some() && has("switch-on"))
    });
    if !held {
        ui::focus(tx, super::controls::search_key(pane));
    }
}

fn disclosure(
    s: &App,
    pane: u64,
    computer: Option<&str>,
    review: &Key,
    which: Row,
    link: &CountedLink,
    opened: Option<Row>,
) -> El {
    let expanded = opened == Some(which);
    let words = text(&link.label);
    let spoken = format!(
        "{words}, {}, {}",
        link.count,
        if expanded { "Expanded" } else { "Collapsed" }
    );
    let (review, computer) = (review.clone(), computer.map(str::to_owned));
    row()
        .key(key(
            pane,
            computer.as_deref(),
            if which == Row::CanGoOn {
                "ready"
            } else {
                "reminders"
            },
        ))
        .role("button")
        .label(spoken)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .py(S8)
        .child(line(s, words, true).grow(1.).shrink())
        .child(line(s, link.count.to_string(), false))
        .child(
            ui::icon(
                if expanded {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                12.,
                s.palette.ink_3,
            )
            .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if !in_sight(s, pane, tx) || tx.key_repeat() {
                return;
            }
            let Some((current, _)) = s.data.flow_restore.review(computer.as_deref()) else {
                return;
            };
            let Status::Pending(card) = &current.page().status else {
                return;
            };
            if card.key != review {
                return;
            }
            let already_read = matches!(card.detail, Some(Detail::Reminders(_)));
            let own = &mut s.windows.get_mut(tx.window_key()).panes.flows.restore.open;
            if own
                .get(&computer)
                .is_some_and(|open| open.row == which && same_review(&open.key, &review))
            {
                own.remove(&computer);
                return;
            }
            own.insert(
                computer.clone(),
                Open {
                    key: review.clone(),
                    row: which,
                },
            );
            // A window can open the ready list without discarding reminders
            // another window may already have read or still show.
            if !already_read {
                let event = match which {
                    Row::CanGoOn => Event::OpenCanGoOn(review.clone()),
                    Row::Reminders => Event::OpenReminders(review.clone()),
                };
                source::inspect(s, computer.as_deref(), event);
            }
        })
}

#[allow(clippy::too_many_arguments)]
fn choice_button(
    s: &InWindow,
    pane: u64,
    computer: Option<&str>,
    review: &Key,
    route: Option<Route>,
    facts: &Card,
    choice: ChoiceWords,
    weight: Weight,
) -> El {
    let id = key(
        pane,
        computer,
        if choice.choice == Choice::SwitchBackOn {
            "switch-on"
        } else {
            "keep-off"
        },
    );
    let drawn = {
        let mut buttons = s.window().panes.flows.restore.painted.borrow_mut();
        let PaintedChoices { last, revision } = &mut *buttons;
        Painted::bind(
            last.entry(id.clone()).or_default(),
            revision,
            ChoiceAt {
                route,
                key: review.clone(),
                choice: choice.choice,
            },
            "",
        )
    };
    let words = text(&choice.label);
    let computer = computer.map(str::to_owned);
    let enabled = facts.can_press;
    let sleeping = if facts.sending == Some(choice.choice) {
        Weight::Preparing
    } else {
        weight
    };
    let button = action::pointer_focus(&s.palette, &words, sleeping, Size::Form, None, enabled)
        .key(id.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .drawn_rect_into(&drawn.rect)
        .on_press({
            let drawn = drawn.clone();
            move |s: &mut App, tx: &mut Tx| {
                if !enabled || !in_sight(s, pane, tx) || tx.key_repeat() || !drawn.painted() {
                    return;
                }
                if let Some(route) = drawn.action.route {
                    source::choose(
                        s,
                        computer.as_deref(),
                        route,
                        drawn.action.key.clone(),
                        drawn.action.choice,
                        &id,
                        tx,
                    );
                }
            }
        });
    row()
        .key(format!("restore-choice-{}", drawn.revision))
        .min_w(0.)
        .child(button)
}

fn notice(s: &App, pane: u64, computer: Option<&str>, words: ReviewNoticeWords) -> El {
    let button = words.check_again.as_ref().map(|label| {
        let control = key(pane, computer, "check");
        let computer = computer.map(str::to_owned);
        action::pointer_focus(
            &s.palette,
            &text(label),
            Weight::Plain,
            Size::Compact,
            None,
            true,
        )
        .key(control)
        .focus_on_press()
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if in_sight(s, pane, tx) && !tx.key_repeat() {
                source::inspect(s, computer.as_deref(), Event::Check);
            }
        })
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(super::note(&text(&words.notice.text), &s.palette))
        .children(words.notice.causes.into_iter().flat_map(|cause| {
            std::iter::once(cause.text)
                .chain(cause.advice)
                .map(|sentence| line(s, text(&sentence), false))
        }))
        .children(button)
}

fn can_go_on(
    s: &InWindow,
    computer: rules::Source<'_>,
    scope: &Scope,
    review: &Review,
    intro: &Sentence,
    count: usize,
) -> El {
    let at = rules::NameClock {
        now: s.fleet_model().now,
        zone: s.zone(),
    };
    let rows = restore::can_go_on(review, computer, scope, at, &s.model, &s.data.module_names);
    let missing = restore::some_not_listed(rows.len(), count);
    let item = |s: &App, item: &restore::CanGoOnRow| {
        col()
            .min_w(0.)
            .pl(S12)
            .child(line(s, item.title.clone(), true))
            .child(line(s, item.when_and_reach.clone(), false))
    };
    let rows = detail_rows(s, rows, 40., item);
    col()
        .min_w(0.)
        .gap(S6)
        .pb(S8)
        .child(line(s, text(intro), false))
        .child(rows)
        .children(missing.map(|words| line(s, words, false)))
}

fn reminders(
    s: &InWindow,
    pane: u64,
    computer: Option<&str>,
    review: &Key,
    words: &RemindersWords,
) -> El {
    col()
        .min_w(0.)
        .gap(S6)
        .pb(S8)
        .child(line(s, text(&words.intro), false))
        .child(detail_rows(s, words.rows.clone(), 72., reminder_line))
        .children(words.incomplete.as_ref().map(|incomplete| {
            let mark = line(s, text(incomplete), false);
            let Some(next) = words.next_offset else {
                return mark;
            };
            let (review, computer) = (review.clone(), computer.map(str::to_owned));
            mark.key(key(pane, computer.as_deref(), &format!("more-{next}")))
                .on_visible(move |s: &mut App, on, tx: &mut Tx| {
                    tx.live_only();
                    if !on || !in_sight(s, pane, tx) {
                        return;
                    }
                    let Some(open) = s
                        .windows
                        .get(tx.window_key())
                        .panes
                        .flows
                        .restore
                        .open
                        .get(&computer)
                    else {
                        return;
                    };
                    if open.row == Row::Reminders && same_review(&open.key, &review) {
                        source::more_reminders(s, computer.as_deref(), &review, next);
                    }
                })
        }))
}

fn detail_rows<T: 'static>(
    s: &App,
    rows: Vec<T>,
    estimate: f32,
    item: impl Fn(&App, &T) -> El + 'static,
) -> El {
    if rows.len() <= 16 {
        return col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .children(rows.iter().map(|row| item(s, row)));
    }
    let rows = Rc::new(rows);
    col()
        .w_full()
        .min_w(0.)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            estimate,
            |_: &App, i| format!("restore-row-{i}").into(),
            move |s: &App, i| col().w_full().pb(S6).child(item(s, &rows[i])),
        )
        .virtual_rows_version((
            crate::shown::Shown::version(&s.data.flow_restore),
            crate::shown::Shown::version(&s.data.flows),
            crate::shown::ShownBy::version(&s.data.flows_there),
            s.model.now,
        ))
}

fn reminder_line(s: &App, reminder: &ReminderWords) -> El {
    let heading = reminder.heading.as_ref().map(|words| {
        let mut words = words.clone();
        for piece in &mut words.pieces {
            if let Piece::Time { at, .. } = piece {
                let time = chrono::DateTime::from_timestamp_millis(*at).map_or_else(
                    || "—".into(),
                    |moment| {
                        moment
                            .with_timezone(&s.zone())
                            .format("%-d %b at %H:%M")
                            .to_string()
                    },
                );
                *piece = Piece::Words(time);
            }
        }
        line(s, text(&words), true)
    });
    col()
        .min_w(0.)
        .pl(S12)
        .children(heading)
        .children(
            reminder
                .title
                .as_ref()
                .map(|title| line(s, text(title), false)),
        )
        .children(
            reminder
                .note
                .as_ref()
                .map(|note| line(s, text(note), false)),
        )
        .child(
            row()
                .min_w(0.)
                .gap(S6)
                .pt(S4)
                .child(
                    super::dot(super::Tone::Warning, s.palette.warn, 4., &s.palette)
                        .mt(S6)
                        .a11y_hidden(),
                )
                .child(line(s, text(&reminder.outcome), false).shrink()),
        )
}

pub(super) fn scene(s: &mut App, open: Option<Row>, changed: bool, paired: bool) {
    use serde_json::json;

    let computer = if paired {
        Some(super::there_scenes::restore_sample(s))
    } else {
        super::scenes::story(s, "rest");
        None
    };
    let run = "restored-computer";
    let id = "current-review";
    let status = json!({"restore": {"run": run, "review_id": id, "count": 5, "missed": 3}});
    let now = s.model.now;
    let names = |name| {
        s.model
            .agents
            .iter()
            .find(|agent| agent.name == name)
            .map(|agent| agent.id.clone())
    };
    let reminder = |name, hours, note, outcome| {
        json!({
            "flow_id": format!("reminder-{hours}"), "agent_id": names(name), "at_ms": now - hours * 3_600_000_i64,
            "note": note, "outcome": outcome,
        })
    };
    let reminders = (open == Some(Row::Reminders)).then(|| json!({
        "restore": status["restore"], "next_offset": null,
        "reminders": [
            reminder("Clio", 12, "Ask the printer whether the handout is ready.", "not_started"),
            reminder("Colin", 20, "Check the wind before the walk.", "not_started"),
            reminder("Mae", 33, "Close the books of December.", "started_unknown"),
        ],
    }));
    let key = source::scene(&mut s.data, computer, status, reminders, changed);
    let mark_rows = |held: &mut alfonso_core::wire::flows::Flows| {
        let Some(Ok(list)) = held.lists.get_mut(&None) else {
            return;
        };
        for (flow, trigger) in list
            .flows
            .iter_mut()
            .filter(|flow| flow.state == "enabled")
            .take(5)
            .zip([
                "cron 0 8 * * *, UTC",
                "every 4h",
                "cron 0 18 * * *, UTC",
                "cron 0 21 * * *, UTC",
                "on plexus pull_request_review",
            ])
        {
            flow.state = "disabled".into();
            flow.trigger = trigger.into();
            flow.restore = Some(json!({"run": run, "review_id": id, "would_resume": true}));
        }
    };
    s.data.change_flows(computer, mark_rows);
    s.data.flows.picked = None;
    if let Some(row) = open {
        s.windows
            .get_mut(None)
            .panes
            .flows
            .restore
            .open
            .insert(computer.map(str::to_owned), Open { key, row });
    }
}
