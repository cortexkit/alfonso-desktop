//! Each open computer row owns its read, even when two windows show the same computer.

use std::collections::HashMap;
use std::sync::Arc;

use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::harness_programs::{self as wire, PairedUnread, Program};

use super::{App, Data, Shown, WindowId};

type Row = (WindowId, u64);

#[derive(Default)]
pub(super) struct Opened {
    number: u64,
    rows: HashMap<Row, Read>,
    #[cfg(test)]
    requests: Option<Vec<(Row, u64)>>,
}

struct Read {
    id: String,
    number: u64,
    link: Option<Arc<dyn PairedLink>>,
    line: Line,
}

pub(crate) enum Line {
    Reading,
    Update,
    Programs(Vec<Program>),
}

fn store(data: &mut Data) -> &mut Shown<Opened> {
    &mut Shown::quiet(&mut data.harness_programs).paired
}

pub(crate) fn line<'a>(s: &'a App, window: WindowId, pane: u64, id: &str) -> Option<&'a Line> {
    let rows = &Shown::peek(&s.data.harness_programs).paired.rows;
    rows.get(&(window, pane))
        .filter(|read| read.id == id)
        .map(|read| &read.line)
}

pub(crate) fn close(s: &mut App, window: WindowId, pane: u64) {
    Shown::apply(store(&mut s.data), |opened| {
        opened.rows.remove(&(window, pane)).is_some()
    });
}

pub(crate) fn open(s: &mut App, window: WindowId, pane: u64, id: &str) {
    if s.windows.get(window).gate.looks_only() {
        return;
    }
    let LinkAnswer::Ready(link) = s.data.links.link_for(id) else {
        return;
    };
    let row = (window, pane);
    #[cfg(test)]
    if Shown::peek(store(&mut s.data)).requests.is_some() {
        let ticket = begin(&mut s.data, row, id, link);
        Shown::quiet(store(&mut s.data))
            .requests
            .as_mut()
            .unwrap()
            .push((row, ticket));
        return;
    }
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let conn = Conn::Paired {
        fingerprint: id.to_owned(),
        name: s.data.computer_label(id).map(str::to_owned),
        link: link.clone(),
    };
    let ticket = begin(&mut s.data, row, id, link);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let answer = wire::read_paired(&conn).await;
        out.change(move |data| answered(data, row, ticket, answer));
    });
}

fn begin(data: &mut Data, row: Row, id: &str, link: Arc<dyn PairedLink>) -> u64 {
    let opened = &mut **store(data);
    opened.number += 1;
    opened.rows.insert(
        row,
        Read {
            id: id.into(),
            number: opened.number,
            link: Some(link),
            line: Line::Reading,
        },
    );
    opened.number
}

fn current(data: &Data, read: &Read) -> bool {
    read.link.as_ref().is_none_or(|link| {
        matches!(data.links.link_for(&read.id), LinkAnswer::Ready(current) if Arc::ptr_eq(link, &current))
    })
}

fn answered(data: &mut Data, row: Row, ticket: u64, answer: Result<Vec<Program>, PairedUnread>) {
    let opened = &Shown::peek(&data.harness_programs).paired;
    if !Shown::peek(opened).rows.get(&row).is_some_and(|read| {
        read.number == ticket && matches!(read.line, Line::Reading) && current(data, read)
    }) {
        return;
    }
    let opened = &mut **store(data);
    let line = match answer {
        Ok(rows) => Line::Programs(rows),
        Err(PairedUnread::UpdateComputer) => Line::Update,
        Err(PairedUnread::Unavailable) => {
            opened.rows.remove(&row);
            return;
        }
    };
    if let Some(read) = opened.rows.get_mut(&row) {
        read.line = line;
    }
}

pub(super) fn retire(s: &mut App) {
    let opened = &Shown::peek(&s.data.harness_programs).paired;
    let gone: Vec<_> = Shown::peek(opened)
        .rows
        .iter()
        .filter_map(|(&row, read)| {
            (!s.windows.has(row.0) || !current(&s.data, read)).then_some(row)
        })
        .collect();
    if !gone.is_empty() {
        let opened = &mut **store(&mut s.data);
        for row in gone {
            opened.rows.remove(&row);
        }
    }
}

/// A test scene supplies the answer without making a call.
pub(crate) fn scene(s: &mut App, window: WindowId, pane: u64, id: &str, line: Line) {
    store(&mut s.data).rows.insert(
        (window, pane),
        Read {
            id: id.into(),
            number: 0,
            link: None,
            line,
        },
    );
}

#[cfg(test)]
pub(crate) mod playback {
    use super::*;

    pub(crate) fn record(s: &mut App) {
        Shown::quiet(store(&mut s.data)).requests = Some(Vec::new());
    }

    pub(crate) fn tickets(s: &App) -> Vec<(Row, u64)> {
        let opened = &Shown::peek(&s.data.harness_programs).paired;
        Shown::peek(opened).requests.clone().unwrap()
    }

    pub(crate) fn answer(
        s: &mut App,
        (row, ticket): (Row, u64),
        reply: Result<Vec<Program>, PairedUnread>,
    ) {
        answered(&mut s.data, row, ticket, reply);
    }
}
