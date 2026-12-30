//! The question over an update, while the named part still accepts a drain.

use alfonso_core::panes::update::drain::{self as rules, Key, Pressed, Words};
use rune::{El, LiveRegion, Tx, col, el, row, text};

use crate::dialog::{self, BODY_TAB, Dialog, Foot, Frame, Ground, Head, SURFACE};
use crate::palette::Palette;
use crate::shared_clock::{self, Now};
use crate::shown::Shown;
use crate::source::update::WaitingRow;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CONTROL, S4, S8, S10, S12, S16, TEXT};

pub(super) const CONFIRM: &str = "update-drain-confirm";
const KEEP: &str = "update-drain-keep";
const LIST: &str = "update-drain-list";

#[cfg(any(test, feature = "tooling"))]
pub(super) mod scenes;

pub struct Opened {
    key: Key,
    title: String,
    view: View,
}

#[derive(PartialEq, Eq)]
struct View {
    words: Words,
    pressed: Pressed,
    attempt: u64,
    enabled: bool,
}

fn linked(s: &App) -> bool {
    Shown::peek(&s.data.link).is_connected() && !Shown::peek(&s.data.health).link_dropped()
}

fn words_at<'a>(s: &'a App, key: &Key, now_ms: u64) -> Option<(&'a rules::Wait, View)> {
    let (_, wait) = Shown::peek(&s.data.update).run.as_ref()?.drain(key)?;
    Some((
        wait,
        View {
            words: wait.words(now_ms),
            pressed: wait.pressed(),
            attempt: wait.attempt(),
            enabled: wait.can_press(now_ms),
        },
    ))
}

pub(super) fn row_key(key: &Key) -> String {
    format!("update-drain-{}-{}", key.run, key.seq)
}

pub(super) fn row_action(p: &Palette, key: &Key) -> El {
    let button = action::button(p, rules::OPEN, Weight::Plain, Size::Compact, true)
        .key(row_key(key))
        .tab_index(BODY_TAB);
    let key = key.clone();
    crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
        if !crate::gate::strays(s, tx) {
            open(s, &key, tx);
        }
    })
}

fn held(dialog: &Dialog) -> bool {
    matches!(dialog, Dialog::RestartPart(_))
}

fn elsewhere(s: &App) -> bool {
    s.windows.ids().into_iter().any(|which| {
        let window = s.windows.get(which);
        Shown::peek(&window.dialog)
            .iter()
            .chain(
                Shown::peek(&window.covered_dialogs)
                    .iter()
                    .map(|(dialog, _)| dialog),
            )
            .any(held)
    })
}

pub(super) fn open(s: &mut App, key: &Key, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if super::opened(s, which).is_none()
        || elsewhere(s)
        || !linked(s)
        || !s.update_run.drain_supported(&s.data)
    {
        return;
    }
    let now_ms = (shared_clock::now(s, tx).seconds() * 1000.).round() as u64;
    let Some((part, wait)) = Shown::peek(&s.data.update)
        .run
        .as_ref()
        .and_then(|run| run.drain(key))
    else {
        return;
    };
    if !wait.fresh(now_ms) {
        return;
    }
    let title = format!("Restart {} now?", part.plan.name);
    let (_, view) = words_at(s, key, now_ms).unwrap();
    announce(&view.words, tx);
    s.cover_with_reader(
        which,
        Dialog::RestartPart(Box::new(Opened {
            key: key.clone(),
            title,
            view,
        })),
        Some(row_key(key)),
    );
    tx.instant();
}

fn announce(words: &Words, tx: &mut Tx) {
    let mut paragraphs = vec![words.lead.clone()];
    paragraphs.extend(words.rows.iter().map(|row| {
        [row.kind, row.phase, &row.age]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
            + "."
    }));
    paragraphs.extend(words.more.as_ref().map(|more| format!("{more}.")));
    paragraphs.push(rules::COMMANDS.into());
    paragraphs.push(words.limit.clone());
    tx.announce(paragraphs.join(" "), LiveRegion::Polite);
}

pub(in crate::dialog) fn focus_after(s: &App, opened: &Opened) -> String {
    if Shown::peek(&s.data.update)
        .waiting
        .iter()
        .any(|row| row.key.as_ref() == Some(&opened.key))
    {
        row_key(&opened.key)
    } else {
        SURFACE.into()
    }
}

fn press(s: &mut App, key: &Key, attempt: u64, tx: &mut Tx) {
    let now_ms = (shared_clock::now(s, tx).seconds() * 1000.).round() as u64;
    let mode = s.run();
    if !matches!(Shown::peek(&s.windows.get(tx.window_key()).dialog), Some(Dialog::RestartPart(opened)) if &opened.key == key)
        || !linked(s)
        || !s.update_run.drain_available(&s.data, s.live.as_ref(), mode)
        || !Shown::peek(&s.data.update)
            .run
            .as_ref()
            .and_then(|run| run.drain(key))
            .is_some_and(|(_, wait)| wait.attempt() == attempt && wait.can_press(now_ms))
        || !s.allows(CONFIRM, &key.operation(attempt), tx)
    {
        return;
    }
    if s.update_run.drain_now(
        &mut s.data,
        s.live.as_ref(),
        mode,
        key.clone(),
        attempt,
        now_ms,
    ) {
        crate::ui::focus(tx, SURFACE);
        tx.instant();
    }
}

pub(super) fn poll(
    s: &mut App,
    which: WindowId,
    clock: Now,
    now_ms: u64,
    shown: bool,
    tx: &mut Tx,
) -> bool {
    let offered = linked(s) && s.update_run.drain_supported(&s.data);
    let read = Shown::peek(&s.data.update);
    let mut wake = None;
    let waits: Vec<_> = read
        .run
        .as_ref()
        .filter(|run| !run.over() && !run.out_of_sight())
        .into_iter()
        .flat_map(|run| {
            run.state
                .parts
                .iter()
                .filter_map(move |part| run.drain_for(part).map(|wait| (run, part, wait)))
        })
        .enumerate()
        .map(|(at, (run, part, wait))| {
            let identity = wait.key(run.id().unwrap_or_default());
            let key =
                (offered && wait.fresh(now_ms) && run.id().is_some()).then(|| identity.clone());
            let line = wait.line(now_ms);
            if let Some(at_ms) = wait.expires_at(now_ms)
                && ((shown && key.is_some()) || ((shown || at == 0) && wait.line(at_ms) != line))
            {
                wake = Some(wake.map_or(at_ms, |earliest: u64| earliest.min(at_ms)));
            }
            WaitingRow {
                part: part.plan.component.clone(),
                line,
                key,
                appearance: identity.seq,
            }
        })
        .collect();
    let changed = waits != read.waiting;
    if changed {
        s.data.update.waiting = waits;
    }
    if let Some(at) = wake {
        tx.wake_at(clock.wake(at as f64 / 1000.));
    }
    announce_row(s, which, tx);
    let over = |opened: &Opened| {
        !offered
            || Shown::peek(&s.data.update)
                .run
                .as_ref()
                .and_then(|run| run.drain(&opened.key))
                .is_none()
    };
    let window = s.windows.get(which);
    if let Some(Dialog::RestartPart(opened)) = Shown::peek(&window.dialog) {
        if over(opened) {
            dialog::close_now(s, tx);
            return true;
        }
        let (wait, view) = words_at(s, &opened.key, now_ms).unwrap();
        if let Some(at) = wait.words_at(now_ms) {
            tx.wake_at(clock.wake(at as f64 / 1000.));
        }
        if view != opened.view {
            if !view.enabled && tx.focused() == Some(CONFIRM) {
                crate::ui::focus(tx, SURFACE);
            }
            if view.pressed == Pressed::Failed && opened.view.pressed != Pressed::Failed {
                tx.announce(rules::FAILED, LiveRegion::Polite);
            }
            if let Some(Dialog::RestartPart(opened)) = &mut *s.windows.get_mut(which).dialog {
                opened.view = view;
            }
            return true;
        }
    } else if Shown::peek(&window.covered_dialogs)
        .iter()
        .any(|(dialog, _)| matches!(dialog, Dialog::RestartPart(opened) if over(opened)))
    {
        s.close_dialog_that(which, held);
        return true;
    }
    changed
}

fn announce_row(s: &mut App, which: WindowId, tx: &mut Tx) {
    let Some(opened) = super::opened(s, which) else {
        return;
    };
    let read = Shown::peek(&s.data.update);
    let keys: Vec<_> = read
        .waiting
        .iter()
        .map(|row| (row.part.clone(), row.appearance))
        .collect();
    if opened.heard_waits == keys {
        return;
    }
    for (row, key) in read.waiting.iter().zip(&keys) {
        if !opened.heard_waits.contains(key)
            && let Some(part) = read.run.as_ref().and_then(|run| {
                run.state
                    .parts
                    .iter()
                    .find(|part| part.plan.component == row.part)
            })
        {
            tx.announce(
                format!("{}. {}", part.plan.name, row.line),
                LiveRegion::Polite,
            );
        }
    }
    if let Some(Dialog::Update(opened)) = Shown::quiet(&mut s.windows.get_mut(which).dialog) {
        opened.heard_waits = keys;
    }
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let words = &opened.view.words;
    let paragraph = dialog::restart::paragraph;
    let mut foot = Foot::new([]);
    foot.escape_action(rules::KEEP_WAITING);
    foot.hide_escape_hint();
    foot.actions.push(dialog::restart::button(
        s,
        KEEP,
        rules::KEEP_WAITING,
        Weight::Plain,
        Some(dialog::close_pressed),
    ));
    let (label, enabled) = if opened.view.pressed == Pressed::Restarting {
        (rules::RESTARTING, false)
    } else {
        (rules::RESTART, opened.view.enabled)
    };
    let key = opened.key.clone();
    let attempt = opened.view.attempt;
    let action = dialog::foot_action(s, CONFIRM, label, Weight::Primary);
    foot.actions.push(action.bind(move |control| {
        if !enabled {
            return control.disabled(true);
        }
        row()
            .key(format!("{}-attempt-{attempt}", row_key(&key)))
            .child(crate::ui::pressable(
                control.focusable(true),
                move |s: &mut App, tx: &mut Tx| press(s, &key, attempt, tx),
            ))
    }));
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .child(paragraph(words.lead.clone(), p.ink))
        .children(work_list(p, words))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(paragraph(rules::COMMANDS.into(), p.ink_2))
                .child(paragraph(words.limit.clone(), p.ink_2)),
        )
        .children(
            (opened.view.pressed == Pressed::Failed)
                .then(|| paragraph(rules::FAILED.into(), p.danger)),
        );
    Frame {
        width: 500.,
        label: opened.title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, opened.title.clone()),
        body,
        foot,
    }
}

fn work_list(p: &Palette, words: &Words) -> Option<El> {
    if words.rows.is_empty() {
        return None;
    }
    let divider = || el().w_full().h(1.).fill(p.rule).a11y_hidden();
    let mut list = col()
        .key(LIST)
        .role("list")
        .min_w(0.)
        .w_full()
        .radius(RADIUS_CONTROL)
        .border(1., p.rule)
        .border_layout();
    for (at, entry) in words.rows.iter().enumerate() {
        if at > 0 {
            list = list.child(divider());
        }
        list = list.child(
            row()
                .role("listitem")
                .min_w(0.)
                .w_full()
                .items_center()
                .gap(S10)
                .px(S12)
                .py(S8)
                .child(
                    text(entry.kind)
                        .font(TEXT)
                        .color(p.ink)
                        .w(94.)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    text(entry.phase)
                        .font(TEXT)
                        .color(p.ink_2)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(text(entry.age.clone()).font(TEXT).color(p.ink_3)),
        );
    }
    if let Some(more) = &words.more {
        list = list.child(divider()).child(
            row()
                .role("listitem")
                .px(S12)
                .py(S8)
                .child(text(more.clone()).font(TEXT).color(p.ink_2)),
        );
    }
    Some(list)
}
