use std::rc::Rc;

use alfonso_core::computer_labels::Machines;
use alfonso_core::{
    panes::spending::{Scope, Span, day_start, money, shared::Change},
    wire::{
        setting_status::{RecordKey, RecordStatus, TargetState, TargetStatus},
        spend_limits::Computer,
    },
};
use rune::{El, GrowthSpec, Tx, col, row};

use super::{REVIEW_INSET_X, headline, period, scope_words, status, words_in};
use crate::{
    dialog::{Foot, FootAction, Frame, Ground, Head, Weight, form_button},
    panes::analytics::{
        budget_shared::{restore, result_override},
        budgets::warning,
    },
    source::settings_reads::shared::{
        delivery::{self, Published, Results, Saved, Section, Unit, Visit},
        zones,
    },
    state::{App, InWindow},
    ui::scale::{BUDGETS_DIALOG, LABEL, META, RADIUS_CARD, S4, S8, S12, S16, S24, TEXT},
};

const UNAVAILABLE: &str = "Results aren’t available for this change.";

/// `left` is what the confirmation behind these results didn't save.
pub(in crate::dialog::budget) fn draw(
    s: &InWindow,
    pane: u64,
    pin: Option<&Published>,
    left: Option<&str>,
) -> Frame {
    let visit = Visit::current(s, s.id(), pane);
    let view = delivery::results(s, pin);
    let mut body = col().w_full().min_w(0.).px(REVIEW_INSET_X).py(S16).gap(S12);
    let mut foot = Foot::new([]);
    body = body.children(left.map(|words| warning(words, &s.palette).w_full()));
    let single = view.sections.len() == 1;
    for (at, section) in view.sections.iter().enumerate() {
        let limit = section.unit.limit();
        let label = match &limit {
            Some((scope, span)) => format!("{} · {}", period(*span), scope_words(scope)),
            None => day_start::TITLE.to_owned(),
        };
        let mut block = col().w_full().min_w(0.).gap(S8).child(
            words_in(&label, TEXT, s.palette.ink_3)
                .wrap()
                .role("heading")
                .label(label.clone()),
        );
        if section.newer {
            block = block.child(headline(s, "Newer change"));
        }
        if let Some(value) = section.value {
            let words = match value {
                Saved::Limit(Change::Set(cents)) => money::dollars(*cents),
                Saved::Limit(Change::Remove) => "Shared limit removed".to_owned(),
                Saved::Zone(zone) => zone.clone(),
            };
            block = block.child(headline(s, &words));
        }
        if let Some(snapshot) = section.status {
            let local = (section.accepted || section.value.is_some())
                .then(|| own_value(s, limit.as_ref()))
                .flatten();
            let span = limit.as_ref().map(|(_, span)| *span);
            block = block.child(card(s, at, snapshot, span, local, &view));
            if !snapshot.targets_complete {
                block = block.child(status(s, "Some computers haven’t reported yet."));
            }
        } else {
            block = block.child(status(s, UNAVAILABLE));
        }
        if let Some(action) = restore_action(s, visit, section) {
            if single {
                foot.actions.push(action);
            } else {
                block = block.child(
                    row().child(
                        action
                            .into_control()
                            .key(format!("budget-results-restore-{at}")),
                    ),
                );
            }
        }
        body = body.child(block);
    }
    if view.sections.is_empty() {
        body = body.child(status(
            s,
            if view.checking {
                "Checking the shared budget…"
            } else {
                UNAVAILABLE
            },
        ));
    } else {
        body = body.child(status(s, "These are the last results each computer sent. Spending totals are shown separately in Budgets."));
    }
    if view.retry {
        foot.actions.push(form_button(
            s,
            "budget-results-retry",
            "Check again",
            Weight::Plain,
            move |s, tx| {
                if s.windows.id_of(tx.window_key()) == visit.window && !tx.key_repeat() {
                    delivery::retry(s, visit);
                }
            },
        ));
    }
    foot.escape_action("Done");
    foot.actions.push(form_button(
        s,
        "budget-results-done",
        "Done",
        Weight::Primary,
        move |s, tx| {
            if s.windows.id_of(tx.window_key()) == visit.window && delivery::current(s, visit) {
                crate::dialog::close(s, tx);
            }
        },
    ));
    Frame {
        width: BUDGETS_DIALOG,
        label: "Shared budget".into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, "Shared budget"),
        body,
        foot,
    }
}

/// What this computer uses in place of the shared value of `limit`, or of the
/// zone where that is none.
fn own_value(s: &App, limit: Option<&(Scope, Span)>) -> Option<String> {
    let uses = match limit {
        Some((scope, span)) => {
            let amount = money::dollars(result_override(s, scope, *span)?);
            match span {
                Span::Day => format!("{amount} per day"),
                Span::Month => format!("{amount} per month"),
            }
        }
        None => zones(s)?.local?,
    };
    Some(format!("This computer now uses {uses}."))
}

fn restore_action(s: &App, visit: Visit, section: &Section<'_>) -> Option<FootAction> {
    if !section.accepted || !restore::available(s, visit.window) {
        return None;
    }
    let unit = section.unit;
    let key = section.key?;
    let (scope, span) = unit.limit()?;
    let shown = restore::preview(s, &scope, span)?;
    if !delivery::accepts(s, visit, unit, key, shown.shared()) {
        return None;
    }
    let key = key.clone();
    Some(form_button(
        s,
        "budget-results-restore",
        "Use shared limit here",
        Weight::Plain,
        move |s, tx| restore_press(s, tx, visit, unit, &key, &shown),
    ))
}

fn restore_press(
    s: &mut App,
    tx: &mut Tx,
    visit: Visit,
    unit: Unit,
    key: &RecordKey,
    shown: &restore::Preview,
) {
    if s.windows.id_of(tx.window_key()) == visit.window
        && delivery::accepts(s, visit, unit, key, shown.shared())
        && restore::available(s, visit.window)
        && unit
            .limit()
            .and_then(|(scope, span)| restore::preview(s, &scope, span))
            .as_ref()
            == Some(shown)
    {
        // The local editor replaces the dialog only if the restore can open.
        restore::open(s, visit.pane, shown, tx);
    }
}

/// `span` is a limit's, and none for the zone.
fn target_words(target: &TargetStatus, span: Option<Span>) -> &'static str {
    match target.state {
        TargetState::Applied => "Applied",
        TargetState::AppliedOverridden => match span {
            Some(Span::Day) => "Daily limit overridden",
            Some(Span::Month) => "Monthly limit overridden",
            None => "Own time zone",
        },
        TargetState::Pending | TargetState::Unconfirmed | TargetState::UnconfirmedReported(_) => {
            "No confirmation yet"
        }
        TargetState::Queued => "Confirmation queued",
        TargetState::Unverifiable => "Can’t verify the result",
        TargetState::Waiting => match target.reason.as_deref() {
            Some("signer_unknown") => "Waiting for approval key",
            Some("guard_unavailable") => "Waiting for this computer",
            _ => "Waiting",
        },
        TargetState::Refused => "Refused",
        TargetState::Superseded => match target.reason.as_deref() {
            Some("generation_conflict") => "Another change took precedence",
            _ => "Replaced by a newer change",
        },
        TargetState::Expired => "Expired",
        TargetState::Removed => "Removed",
    }
}

/// The computers of `result`, this one first. A list that names one twice
/// says nothing sure of it, so its name counts only where Connected Devices
/// has none and the list gives it once.
fn sorted<'a>(
    result: &'a RecordStatus,
    machine: Option<&str>,
    computers: &[Computer],
    called: &Machines<'_>,
) -> Vec<(bool, String, &'a TargetStatus)> {
    let sent = |key: &str| {
        let mut matching = computers
            .iter()
            .filter(|computer| computer.id.as_deref() == Some(key));
        let named = matching.next()?.name.as_deref();
        named.filter(|_| matching.next().is_none())
    };
    let keys = result.targets.keys().map(String::as_str);
    let labels = called.list(keys.map(|key| (key, sent(key))));
    let mut rows: Vec<_> = result
        .targets
        .iter()
        .map(|(key, target)| {
            let here = machine == Some(key.as_str());
            let name = match labels.get(key) {
                _ if here => "This computer",
                Some(called) => called.label(),
                None => "Name unavailable",
            };
            (here, name.to_owned(), key, target)
        })
        .collect();
    rows.sort_unstable_by(|a, b| (!a.0, &a.1, a.2).cmp(&(!b.0, &b.1, b.2)));
    rows.into_iter()
        .map(|(here, name, _, target)| (here, name, target))
        .collect()
}

struct TargetRow {
    name: String,
    words: &'static str,
    state: TargetState,
    exception: Option<String>,
}

fn card(
    s: &App,
    at: usize,
    snapshot: &RecordStatus,
    span: Option<Span>,
    local: Option<String>,
    view: &Results<'_>,
) -> El {
    let rows: Vec<_> = sorted(snapshot, view.machine, view.computers, &s.data.machines())
        .into_iter()
        .map(|(here, name, target)| {
            let applied = matches!(
                target.state,
                TargetState::Applied | TargetState::AppliedOverridden
            );
            let exception = local.clone().filter(|_| here && applied);
            TargetRow {
                name,
                words: target_words(target, span),
                state: target.state.clone(),
                exception,
            }
        })
        .collect();
    let key = format!("budget-results-targets-{at}");
    let card = col()
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .border(1., s.palette.rule)
        .border_layout()
        .role("list")
        .label("Computers");
    if rows.len() <= 12 {
        return card.children(
            rows.iter()
                .enumerate()
                .map(|(i, item)| target_row(s, item, i > 0)),
        );
    }
    let count = rows.len();
    let rows = Rc::new(rows);
    card.child(
        col()
            .key(key.clone())
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                S24 + S16,
                move |_: &App, i| format!("{key}-{i}").into(),
                move |s: &App, i| target_row(s, &rows[i], i > 0),
            ),
    )
}

fn target_row(s: &App, item: &TargetRow, separated: bool) -> El {
    let p = &s.palette;
    let ink = match item.state {
        TargetState::Applied => p.ok,
        TargetState::AppliedOverridden => p.ask_ink,
        _ => p.ink_3,
    };
    let detail = item
        .exception
        .as_ref()
        .map(|words| words_in(words, META, p.ink_3).wrap().min_w(0.));
    col()
        .w_full()
        .min_w(0.)
        .role("listitem")
        .children(separated.then(|| rune::el().w_full().h(1.).fill(p.rule)))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gaps(S4, S12)
                .px(S12)
                .py(S12)
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(S4)
                        .child(words_in(&item.name, LABEL, p.ink).wrap().min_w(0.))
                        .children(detail),
                )
                .child(words_in(item.words, TEXT, ink).wrap().min_w(0.).shrink()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::wire::spend_limits::Stamp;

    fn target(state: TargetState, reason: Option<&str>) -> TargetStatus {
        TargetStatus {
            state,
            reason: reason.map(str::to_owned),
            result_at_ms: None,
            revision: None,
            superseded_by: None,
        }
    }

    #[test]
    fn budget_delivery_target_words_do_not_infer_application_or_show_raw_reasons() {
        use TargetState::*;
        for (state, reason, expected) in [
            (Applied, None, "Applied"),
            (AppliedOverridden, None, "Monthly limit overridden"),
            (Pending, None, "No confirmation yet"),
            (Unconfirmed, None, "No confirmation yet"),
            (Queued, None, "Confirmation queued"),
            (Unverifiable, Some("not_paired"), "Can’t verify the result"),
            (Waiting, Some("signer_unknown"), "Waiting for approval key"),
            (
                Waiting,
                Some("guard_unavailable"),
                "Waiting for this computer",
            ),
            (Waiting, None, "Waiting"),
            (Refused, Some("private"), "Refused"),
            (Superseded, None, "Replaced by a newer change"),
            (
                Superseded,
                Some("generation_conflict"),
                "Another change took precedence",
            ),
            (Expired, None, "Expired"),
            (Removed, None, "Removed"),
            (
                UnconfirmedReported("new reason".into()),
                Some("private"),
                "No confirmation yet",
            ),
        ] {
            assert_eq!(
                target_words(&target(state, reason), Some(Span::Month)),
                expected
            );
        }
        for (span, words) in [
            (Some(Span::Day), "Daily limit overridden"),
            (None, "Own time zone"),
        ] {
            assert_eq!(target_words(&target(AppliedOverridden, None), span), words);
        }
    }

    fn computer(id: &str, name: &str) -> Computer {
        Computer {
            id: Some(id.into()),
            this: None,
            name: Some(name.into()),
            time_zone: None,
            written_at_ms: Stamp::Absent,
            stale: None,
            limits_match: None,
            differs: None,
        }
    }

    #[test]
    fn budget_delivery_names_require_one_exact_match_and_sort_after_this_computer() {
        use TargetState::*;
        let result = RecordStatus {
            kind: "fleet-setting/v1".into(),
            targets_complete: false,
            targets: [
                ("a".into(), target(Applied, None)),
                ("b".into(), target(Pending, None)),
                ("c".into(), target(Queued, None)),
                ("d".into(), target(Removed, None)),
                ("e".into(), target(Refused, None)),
                ("f".into(), target(Unconfirmed, None)),
            ]
            .into(),
        };
        let computers = [
            computer("c", "Studio"),
            computer("b", "Studio"),
            computer("a", "Office"),
            computer("d", "Portable"),
            computer("e", "   "),
            computer("f", "One"),
            computer("f", "Two"),
            computer("D", "Not Portable"),
        ];
        let names = |machine| {
            sorted(&result, machine, &computers, &Machines::default())
                .into_iter()
                .map(|(_, name, target)| (name, target.state.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(Some("a")),
            [
                ("This computer", Applied),
                ("Name unavailable", Refused),
                ("Name unavailable", Unconfirmed),
                ("Portable", Removed),
                ("Studio \u{b7} b", Pending),
                ("Studio \u{b7} c", Queued)
            ]
            .map(|(name, state)| (name.to_owned(), state))
        );
        assert!(
            !names(Some("A"))
                .iter()
                .any(|(name, _)| *name == "This computer")
        );
        assert!(
            sorted(&result, None, &[], &Machines::default())
                .iter()
                .all(|(_, name, _)| *name == "Name unavailable")
        );
    }
}
