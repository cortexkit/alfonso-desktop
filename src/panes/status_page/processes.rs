//! A module's processes in its details: its own process first, then the
//! others by memory, as the daemon sends them, each with its pid, CPU now
//! and memory. The list scrolls in the room of a few rows and builds only
//! the rows near sight: a module can run hundreds.

use std::rc::Rc;

use alfonso_core::status_page::details as says;
use alfonso_core::status_page::figures::{self, Figure, ProcessKey};
use rune::{Align, El, GrowthSpec, ScrollSpec, Span, TextStyle, col, el, rich, row};

use super::details::{caption, note, scrolled_by_keys, section_key};
use super::{READING, words};
use crate::source::status_page::WindowReads;
use crate::state::{App, InWindow, WindowId};
use crate::ui::REGULAR;
use crate::ui::scale::{CLEAR, S8};

/// Each row's height.
const ROW: f32 = 22.;

/// How many rows show before the list scrolls.
const SHOWN: usize = 5;

/// One process's row, as the draw has it.
struct Line {
    key: String,
    name: String,
    note: Option<&'static str>,
    pid: String,
    cpu: Figure,
    memory: Figure,
    spoken: String,
}

/// The scrolling list's key.
pub(super) fn viewport(pane: u64) -> String {
    format!("status-processes-{pane}")
}

/// Whether the list holds more rows than it shows at once, so that it scrolls
/// and takes the keyboard.
pub(super) fn scrolls(reads: Option<&WindowReads<WindowId>>) -> bool {
    reads
        .filter(|reads| reads.processes_notice.is_none())
        .and_then(|reads| reads.processes.value.as_ref())
        .is_some_and(|held| held.processes.len() > SHOWN)
}

/// The section, from the window's reads of the open module: a line saying
/// it is being read until the first reply, and in place of the rows the
/// daemon's word when it doesn't report processes.
pub(super) fn draw(s: &InWindow, pane: u64, reads: Option<&WindowReads<WindowId>>) -> El {
    let p = &s.palette;
    let section = col()
        .key(section_key("processes", pane))
        .w_full()
        .min_w(0.)
        // The caption keeps clear of the first row, which fills under the
        // pointer.
        .gap(CLEAR)
        .child(caption(says::ITS_PROCESSES, p));
    let Some(reads) = reads else {
        return section.child(note(READING, p));
    };
    if let Some(notice) = reads.processes_notice {
        return section.child(note(notice.line(), p));
    }
    let failed = reads.processes.failed.as_deref();
    let Some(held) = &reads.processes.value else {
        return section.child(note(failed.unwrap_or(READING), p));
    };
    let section = if held.processes.is_empty() {
        section.child(note(says::NO_PROCESSES, p))
    } else {
        let cpu = &*reads.process_cpu;
        let lines: Vec<Line> = held
            .processes
            .iter()
            .map(|process| {
                let key = process.start_time_ms.and_then(|start| {
                    Some(ProcessKey {
                        pid: process.pid,
                        start_time_ms: start.try_into().ok()?,
                    })
                });
                let cpu = key
                    .and_then(|key| cpu.figure(&key))
                    .cloned()
                    .unwrap_or_default();
                let memory = figures::memory(process.memory_bytes);
                Line {
                    key: format!(
                        "status-process-{pane}-{}-{}",
                        process.pid,
                        process.start_time_ms.unwrap_or_default()
                    ),
                    name: process.name.clone(),
                    note: says::process_note(&process.role),
                    pid: says::pid(process.pid),
                    spoken: says::process_spoken(process, &cpu, &memory),
                    cpu,
                    memory,
                }
            })
            .collect();
        section.child(list(pane, lines))
    };
    section
        .children(held.truncated.then(|| note(&says::first_shown(), p)))
        .children(failed.map(|why| note(why, p)))
}

fn list(pane: u64, lines: Vec<Line>) -> El {
    let count = lines.len();
    let lines = Rc::new(lines);
    let keys = lines.clone();
    let key = viewport(pane);
    let viewport = col()
        .key(key.clone())
        .role("list")
        .label(says::ITS_PROCESSES)
        .w_full()
        .min_w(0.)
        .h(count.min(SHOWN) as f32 * ROW)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key(format!("status-processes-rows-{pane}"))
                .w_full()
                .min_w(0.)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    ROW,
                    move |_: &App, at| keys[at].key.clone().into(),
                    move |s: &App, at| line(&lines[at], at + 1 == count, s),
                )
                .virtual_overscan(1., 0.5),
        );
    if count > SHOWN {
        scrolled_by_keys(viewport, key, ROW)
    } else {
        viewport
    }
}

/// A process's row: its name with what it is to the module, its pid, CPU
/// now and memory, over a rule unless it is the last.
fn line(line: &Line, last: bool, s: &App) -> El {
    let p = &s.palette;
    let mut name = line.name.clone();
    let mut spans = Vec::new();
    if let Some(note) = line.note {
        let start = name.len();
        name.push_str(&format!(" \u{b7} {note}"));
        spans.push(Span::new(start, name.len()).color(p.ink_3));
    }
    let figure = |said: &str, width: f32| {
        words(said.to_owned(), 12., REGULAR, p.ink)
            .w(width)
            .align(Align::End)
    };
    col()
        .role("label")
        .label(line.spoken.clone())
        .w_full()
        .min_w(0.)
        .h(ROW)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .grow(1.)
                .gap(S8)
                .center_y()
                .child(
                    rich(name.clone(), spans)
                        .font(TextStyle::new(12., REGULAR))
                        .color(p.ink)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .help_when_truncated(name),
                )
                .child(words(line.pid.clone(), 12., REGULAR, p.ink_3))
                .child(figure(line.cpu.text(), 48.))
                .child(figure(line.memory.text(), 64.)),
        )
        .children((!last).then(|| el().w_full().h(1.).fill(p.rule)))
}
