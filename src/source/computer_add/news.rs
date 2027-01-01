//! News about another device's approval. The service keeps the addition;
//! the app only remembers which requests it announced or the person put away.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use alfonso_core::panes::computers::add_computer::{
    Now, TakeBackAnswer as TakenBack, clock_text,
    news::{self, Action, Card, Saved},
    take_back_standing, words,
};
use alfonso_core::wire::{self, Op, computer_add as add};
use rune::Tx;
use sentences::{Language, text};
use serde_json::json;
use subc_client_rs::SubcConsumer;

use crate::shown::Shown;
use crate::state::{App, WindowId};

use super::Data;

#[derive(Default)]
pub(crate) struct Driver {
    saved: Saved,
    file: Option<(PathBuf, crate::snapshot_writer::Saves)>,
    rows: Vec<add::Row>,
    cards: BTreeMap<String, Card>,
    selected: Option<String>,
    pressed_in: BTreeMap<String, WindowId>,
    taking_back: BTreeSet<String>,
    online_epoch: Option<u64>,
    replies: Vec<Reply>,
}

enum Reply {
    Read(String, Weak<SubcConsumer>, u64, Option<add::Adds>),
    Took(String, Result<add::Reply, add::Refusal>),
    Navigate(String, Option<String>),
}

fn took(s: &mut App, id: &str, answer: TakenBack, row: Option<&add::Row>, now: Now, tx: &mut Tx) {
    s.data.computer_add_news.taking_back.remove(id);
    let fingerprint = row
        .filter(|row| present(&s.data, row) == Some(true))
        .and_then(|row| row.fingerprint.clone());
    let next = if let Some(card) = s.data.computer_add_news.cards.get_mut(id) {
        card.taken_back(now, answer, fingerprint)
    } else if answer == TakenBack::Joined {
        vec![Action::OpenRemoval(fingerprint)]
    } else {
        Vec::new()
    };
    actions(s, id, next, tx, None);
}

impl Driver {
    pub(crate) fn open(&mut self, dir: &Path, saves: &crate::snapshot_writer::Saves) {
        let file = dir.join(news::FILE);
        if let Some(saved) = std::fs::read(&file)
            .ok()
            .and_then(|bytes| Saved::from_bytes(&bytes))
        {
            self.saved = saved;
        }
        self.file = Some((file, saves.clone()));
    }

    fn save(&self) {
        if let Some((file, saves)) = self.file.as_ref()
            && let Ok(bytes) = serde_json::to_vec(&self.saved)
        {
            saves.save(file, bytes);
        }
    }

    pub(crate) fn announcements(&self) -> impl Iterator<Item = &add::Row> {
        self.rows.iter()
    }

    pub(crate) fn announced(&self, request: &str) -> bool {
        self.saved.announced(request)
    }

    pub(crate) fn announce(&mut self, request: &str) {
        if self.saved.announce(request) {
            self.save();
        }
    }

    pub(crate) fn shown(&self) -> Option<&Card> {
        self.selected
            .as_ref()
            .and_then(|request| self.cards.get(request))
            .filter(|card| card.is_shown())
            .or_else(|| {
                self.rows
                    .iter()
                    .find_map(|row| self.cards.get(&row.request).filter(|card| card.is_shown()))
            })
    }

    pub(crate) fn select(&mut self, request: &str) {
        if self.cards.contains_key(request) && self.selected.as_deref() != Some(request) {
            self.selected = Some(request.into());
        }
    }

    pub(crate) fn card(&self, request: &str) -> Option<&Card> {
        self.cards.get(request)
    }

    pub(crate) fn taking_back(&self, request: &str) -> bool {
        self.taking_back.contains(request)
    }

    fn apply_rows(&mut self, rows: Vec<add::Row>, now: Now) -> bool {
        if self.rows == rows {
            return false;
        }
        for row in &rows {
            if !self.saved.dismissed(&row.request) {
                self.cards
                    .entry(row.request.clone())
                    .or_insert_with(|| Card::new(row.clone(), now));
            }
        }
        self.rows = rows;
        true
    }

    fn dismiss(&mut self, request: &str) {
        self.cards.remove(request);
        if self.saved.dismiss(request) {
            self.save();
        }
    }
}

pub(crate) fn words_of(
    row: &add::Row,
    now: i64,
    zone: &impl chrono::TimeZone,
) -> (String, String, String) {
    let news = news::news_of(row, now);
    let words = words::notice(
        Language::English,
        &news.name,
        news.by.as_ref(),
        news.works_at,
    );
    let mut body = text(&words.text);
    if let Some(later) = words.later {
        body.push(' ');
        body.push_str(&clock_text(&later, zone));
    }
    (text(&words.title), body, text(&words.remove))
}

pub(crate) fn wants_account(s: &App) -> bool {
    s.data.computer_add.adds.as_ref().is_some_and(|adds| {
        adds.adds.iter().any(|row| {
            row.step == add::Step::Added
                && news::from_another_device(row)
                && row.fingerprint.is_some()
                && !s.data.computer_add_news.saved.dismissed(&row.request)
        })
    })
}

fn present(data: &Data, row: &add::Row) -> Option<bool> {
    let id = row.fingerprint.as_deref()?;
    let list = data.computers.read.as_ref()?.as_ref().ok()?;
    (list.registry == "synced").then(|| {
        list.devices
            .iter()
            .any(|one| one.fingerprint == id && one.state != "unavailable")
    })
}

pub(crate) fn open(s: &mut App, request: &str, tx: &mut Tx) {
    if s.data.computer_add_news.card(request).is_some() {
        s.data.computer_add_news.select(request);
    }
    crate::panes::computers::open_list(s, tx);
}

pub(crate) fn press(
    s: &mut App,
    request: &str,
    button: alfonso_core::panes::computers::add_computer::Button,
    tx: &mut Tx,
) {
    let Some(card) = s.data.computer_add_news.card(request) else {
        return;
    };
    if let Some(operation) = card.press_operation(button.key) {
        if !s.allows("computer-add-news-review", &operation, tx) {
            return;
        }
    } else if s.windows.get(tx.window_key()).gate.looks_only() || crate::gate::strays(s, tx) {
        return;
    }
    let now = super::now(s);
    s.data.computer_add_news.select(request);
    let Some(card) = s.data.computer_add_news.cards.get_mut(request) else {
        return;
    };
    let actions = card.press(button.key, now);
    let window = s.windows.id_of(tx.window_key());
    for action in actions {
        match action {
            Action::Read => {
                Shown::quiet(&mut s.data.computer_add_news)
                    .pressed_in
                    .insert(request.into(), window);
                read(s, request);
            }
            Action::Done => s.data.computer_add_news.dismiss(request),
            Action::Computers => crate::panes::computers::open_list(s, tx),
            _ => {}
        }
    }
    tx.instant();
}

fn read(s: &mut App, request: &str) {
    let route = s
        .live
        .as_ref()
        .and_then(|live| Some((live, live.consumer.get()?.clone())));
    let Some((live, consumer)) = route else {
        let now = super::now(s);
        if let Some(card) = s.data.computer_add_news.cards.get_mut(request) {
            card.read(now, None, None);
        }
        return;
    };
    let epoch = consumer.current_epoch();
    let connection = Arc::downgrade(&consumer);
    let request = request.to_owned();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let (target, identity, body) = wire::request(Op::CallosumComputerAddRead, &json!({}));
        let adds = wire::call(&consumer, target, identity, body, wire::call_options())
            .await
            .ok()
            .and_then(|body| add::adds(&body));
        out.change(move |data| {
            Shown::quiet(&mut data.computer_add_news)
                .replies
                .push(Reply::Read(request, connection, epoch, adds))
        });
    });
}

pub(crate) fn take_back(s: &mut App, request: String, origin: WindowId, epoch: Option<u64>) {
    let route = s
        .live
        .as_ref()
        .and_then(|live| Some((live, live.consumer.get()?.clone())))
        .filter(|(_, consumer)| epoch.is_none_or(|epoch| consumer.current_epoch() == epoch));
    let Some((live, consumer)) = route else {
        take_back_not_sent(s, &request);
        return;
    };
    let current = consumer.current_epoch();
    if Shown::peek(&s.data.computer_add_news).taking_back(&request) {
        return;
    }
    s.data.computer_add_news.taking_back.insert(request.clone());
    Shown::quiet(&mut s.data.computer_add_news)
        .pressed_in
        .insert(request.clone(), origin);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let answer = add::Write::TakeBack(request.clone())
            .send(&consumer, current)
            .await;
        out.change(move |data| {
            Shown::quiet(&mut data.computer_add_news)
                .replies
                .push(Reply::Took(request, answer))
        });
    });
}

fn take_back_not_sent(s: &mut App, request: &str) {
    let now = super::now(s);
    if let Some(card) = s.data.computer_add_news.cards.get_mut(request) {
        card.taken_back(now, TakenBack::NotSent, None);
    }
}

fn actions(s: &mut App, id: &str, actions: Vec<Action>, tx: &mut Tx, epoch: Option<u64>) {
    if actions.contains(&Action::Read) {
        read(s, id);
    }
    let origin = Shown::peek(&s.data.computer_add_news)
        .pressed_in
        .get(id)
        .copied()
        .filter(|window| {
            s.windows.ids().contains(window) && !s.windows.get(*window).gate.looks_only()
        });
    let Some(window) = origin else {
        if actions
            .iter()
            .any(|action| matches!(action, Action::TakeBack(_)))
        {
            take_back_not_sent(s, id);
        }
        return;
    };
    for action in actions {
        match action {
            Action::TakeBack(id) => take_back(s, id, window, epoch),
            Action::OpenRemoval(fingerprint) => {
                if window == s.windows.id_of(tx.window_key()) {
                    let exact = fingerprint.as_deref().filter(|id| {
                        s.data
                            .computers
                            .read
                            .as_ref()
                            .and_then(|list| list.as_ref().ok())
                            .is_some_and(|list| {
                                list.registry == "synced"
                                    && list.devices.iter().any(|row| {
                                        row.fingerprint == *id && row.state != "unavailable"
                                    })
                            })
                    });
                    crate::panes::computers::added::open_removal(s, exact, tx);
                } else {
                    Shown::quiet(&mut s.data.computer_add_news)
                        .replies
                        .push(Reply::Navigate(id.into(), fingerprint));
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let now = super::now(s);
    let stamp = Shown::version(&s.data.computer_add_news);
    if s.data.computer_add.read_once
        && s.live.is_some()
        && s.windows.iter().any(|w| !w.gate.looks_only())
    {
        let held = Shown::quiet(&mut s.data.computer_add_news);
        if held.saved.first_read(now.wall) {
            held.save();
        }
    }
    if let Some(adds) = s.data.computer_add.adds.as_ref() {
        let news = Shown::peek(&s.data.computer_add_news);
        let settled: Vec<_> = adds
            .adds
            .iter()
            .filter_map(|row| {
                news.taking_back(&row.request)
                    .then(|| take_back_standing(row))
                    .flatten()
                    .map(|answer| (row.clone(), answer))
            })
            .collect();
        let mut removed = BTreeSet::new();
        let rows = adds
            .adds
            .iter()
            .filter(|row| {
                let present = present(&s.data, row);
                if (matches!(row.step, add::Step::Failed | add::Step::TakenBack)
                    || !row.can_take_back && present == Some(false))
                    && !news.taking_back(&row.request)
                {
                    removed.insert(row.request.clone());
                }
                news.saved.worth_telling(row, now.wall, present)
            })
            .cloned()
            .collect();
        Shown::apply(&mut s.data.computer_add_news, |held| {
            let mut changed = held.apply_rows(rows, now);
            for id in removed {
                changed |= held.taking_back.remove(&id);
                if let Some(card) = held.cards.get_mut(&id) {
                    let before = card.page();
                    card.removed(now);
                    changed |= card.is_over() || card.page() != before;
                    if card.is_over() {
                        held.cards.remove(&id);
                    }
                }
            }
            changed
        });
        for (row, answer) in settled {
            took(s, &row.request, answer, Some(&row), now, tx);
        }
    }
    let replies = std::mem::take(&mut Shown::quiet(&mut s.data.computer_add_news).replies);
    for reply in replies {
        match reply {
            Reply::Read(id, connection, epoch, result) => {
                let same_connection = s
                    .live
                    .as_ref()
                    .and_then(|live| live.consumer.get())
                    .is_some_and(|consumer| {
                        consumer.current_epoch() == epoch
                            && Weak::ptr_eq(&connection, &Arc::downgrade(consumer))
                    });
                let result = result
                    .as_ref()
                    .filter(|_| same_connection)
                    .map(|adds| adds.adds.iter().find(|row| row.request == id));
                let present = result.flatten().and_then(|row| present(&s.data, row));
                let Some(card) = s.data.computer_add_news.cards.get_mut(&id) else {
                    continue;
                };
                let next = card.read(now, result, present);
                actions(s, &id, next, tx, Some(epoch));
            }
            Reply::Took(id, result) => {
                if !Shown::peek(&s.data.computer_add_news).taking_back(&id) {
                    continue;
                }
                match result {
                    Ok(add::Reply::Row(row)) if row.request == id => {
                        if let Some(answer) = take_back_standing(&row) {
                            took(s, &id, answer, Some(&row), now, tx);
                        }
                    }
                    Err(error) if error.reason.as_deref() == Some("already_joined") => {
                        let row = Shown::peek(&s.data.computer_add)
                            .adds
                            .as_ref()
                            .and_then(|adds| adds.adds.iter().find(|row| row.request == id))
                            .cloned();
                        took(s, &id, TakenBack::Joined, row.as_ref(), now, tx);
                    }
                    Err(error) if error.kind == add::RefusalKind::NotSent => {
                        took(s, &id, TakenBack::NotSent, None, now, tx);
                    }
                    Err(error) if error.kind != add::RefusalKind::Unanswered => {
                        took(s, &id, TakenBack::NoAnswer, None, now, tx);
                    }
                    _ => {}
                }
            }
            Reply::Navigate(id, fingerprint) => {
                actions(s, &id, vec![Action::OpenRemoval(fingerprint)], tx, None)
            }
        }
    }
    let epoch = Shown::peek(&s.data.computer_add)
        .advertised
        .filter(|_| Shown::peek(&s.data.computer_add).read_once);
    let online = epoch.is_some() && Shown::peek(&s.data.computer_add_news).online_epoch != epoch;
    let mut due = Vec::new();
    Shown::apply(&mut s.data.computer_add_news, |held| {
        held.online_epoch = epoch;
        let mut changed = false;
        for (request, card) in &mut held.cards {
            let before = (card.is_shown(), card.page());
            if online {
                due.extend(
                    card.online(now)
                        .into_iter()
                        .map(|action| (request.clone(), action)),
                );
            }
            if card.wakes_at().is_some_and(|at| at <= now.steady) {
                due.extend(
                    card.woke(now)
                        .into_iter()
                        .map(|action| (request.clone(), action)),
                );
            }
            changed |= before != (card.is_shown(), card.page());
        }
        changed
    });
    for (request, action) in due {
        actions(s, &request, vec![action], tx, epoch);
    }
    if let Some(at) = Shown::peek(&s.data.computer_add_news)
        .cards
        .values()
        .filter_map(Card::wakes_at)
        .min()
    {
        tx.wake_after(Duration::from_millis(
            at.saturating_sub(now.steady).max(200),
        ));
    }
    stamp != Shown::version(&s.data.computer_add_news)
}
