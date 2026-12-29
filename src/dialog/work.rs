//! A Delegated work reading over the window, with the selected task's transcript.

use std::{cell::Cell, rc::Rc};

use alfonso_core::{
    history::{Shown, WorkReading},
    model::Work,
    panes::{
        ask_dialog::{Edge, WidthChange},
        work_side::{self as rules, Opening, SideTab, WorkLayout, WorkSession, Worker},
    },
    wire::transcript::Key,
};
use rune::{El, KeyEvent, Tx, col, row, text};

use super::{BODY_TAB, Dialog, FOOT_HEIGHT, Foot, Frame, Ground, Head, Hint, resize};
use crate::state::{InWindow, Which, WindowId};
use crate::ui::scale::{self, CONTROL_SMALL, RADIUS_CONTROL, S6, S8};
use crate::{
    chat::{pane as chat, subject::Subject},
    holder::pane_key,
    panes::{
        self,
        work_side::{self, Side},
    },
    state::App,
};

mod controls;
pub(crate) mod lookup;
pub(crate) mod scene;

/// The modal reader has a pane key outside the view's numbered panes.
pub(crate) const PANE: u64 = u64::MAX;
const BODY: &str = "work-dialog-body";
const NOT_KEPT: &str = " · not kept";

pub struct Opened {
    pub(crate) agent: String,
    work: WorkSession,
    snapshot: Option<Rc<Work>>,
    drawn_width: Cell<f32>,
    resizing: Option<resize::Drag<Edge, WorkLayout>>,
    pub(crate) side: Side,
    controls: Option<controls::Preview>,
    opening: u64,
    cancelling: Option<controls::Review>,
}

impl Opened {
    pub(crate) fn attempt(&self, s: &App) -> Option<crate::source::worker_control::Attempt> {
        let held = self.snapshot.as_ref()?;
        let row = listed(s, &self.agent, &held.id).unwrap_or(held);
        let worker = rules::current_execution(row)?;
        if rules::current_execution(held) != Some(worker)
            || self.work.title != row.title
            || self.work.readable_session()? != &row.session.as_ref()?.chat_key()
        {
            return None;
        }
        crate::source::worker_control::Attempt::current(&s.data, &self.agent, worker)
    }

    pub(super) fn reading(&self) -> Shown {
        Shown::Work(WorkReading {
            agent: self.agent.clone(),
            item: self.work.facts.id.clone(),
            snapshot: self.snapshot.clone(),
        })
    }

    pub(crate) fn reader(&self) -> Option<(Subject, Key)> {
        let session = self.work.readable_session()?;
        Some((
            Subject::work(&self.agent, &self.work.facts.id, session, &self.work.kind),
            session.clone(),
        ))
    }

    fn worker(&self) -> Option<Worker> {
        Worker::from_work(&self.work)
    }

    /// Takes the work's row as it is now, and keeps the session being read.
    fn take_row(&mut self, item: Work) {
        if let Some(Opening::Transcript(mut work)) = rules::opening(&item) {
            let read = self.work.session.take();
            if let Some(read) = read.filter(|key| work.tasks.iter().any(|task| task.key == *key)) {
                work.session = Some(read);
            }
            self.work = *work;
        }
        self.snapshot = Some(Rc::new(item));
    }
}

pub(crate) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Work(opened)) => Some(opened),
        _ => None,
    }
}

/// The selected session of either transcript dialog, only once its side is in sight.
pub(crate) fn side_in_sight(s: &App, which: impl Which) -> Option<(SideTab, Worker)> {
    if let Some(opened) = opened(s, which) {
        let worker = opened.worker()?;
        Some((opened.side.wanted(&s.work_side, &worker)?, worker))
    } else {
        panes::run_chart::side_in_sight(s, which)
    }
}

/// The sides in sight in every open window ([`side_in_sight`]), each
/// session and tab once.
pub(crate) fn sides_in_sight(s: &App) -> Vec<(SideTab, Worker)> {
    let mut sides: Vec<(SideTab, Worker)> = Vec::new();
    for side in s
        .windows
        .ids()
        .into_iter()
        .filter_map(|window| side_in_sight(s, window))
    {
        if !sides
            .iter()
            .any(|(tab, worker)| *tab == side.0 && worker.key == side.1.key)
        {
            sides.push(side);
        }
    }
    sides
}

/// Shows the work in window `which` as its row `item` says now.
fn show_row(s: &mut App, which: impl Which, item: Work) {
    if let Some(Dialog::Work(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.take_row(item);
    }
}

/// Opens only work with a transcript, not a consult or campaign's chart of its run.
pub(crate) fn open(s: &mut App, which: impl Which, agent: &str, item: &Work) -> bool {
    let Some(dialog) = transcript_dialog(agent, item, snapshot(item)) else {
        return false;
    };
    s.open_dialog(which, dialog);
    true
}

/// The row a reading keeps for Back: the list may have let go of the page it
/// stood on by then.
fn snapshot(item: &Work) -> Option<Rc<Work>> {
    Some(Rc::new(item.clone()))
}

fn transcript_dialog(agent: &str, item: &Work, snapshot: Option<Rc<Work>>) -> Option<Dialog> {
    let Some(Opening::Transcript(work)) = rules::opening(item) else {
        return None;
    };
    Some(Dialog::Work(Box::new(Opened {
        agent: agent.to_owned(),
        work: *work,
        snapshot,
        drawn_width: Cell::default(),
        resizing: None,
        side: Side::default(),
        controls: None,
        opening: super::next_opening(),
        cancelling: None,
    })))
}

/// Opens the reading that the row in Delegated work offers.
pub(crate) fn open_item(s: &mut App, agent: &str, item: &Work, tx: &mut Tx) -> bool {
    if let Some(Opening::Chart { run, title }) = rules::opening(item) {
        crate::panes::run_chart::open(s, run, agent, title, tx);
        true
    } else {
        open(s, tx.window_key(), agent, item)
    }
}

/// A call can open a worker's transcript, but not a consult or campaign chart.
pub(crate) fn can_open_item_over(item: &Work) -> bool {
    matches!(rules::opening(item), Some(Opening::Transcript(_)))
}

/// Open the work without discarding the call the reader came from.
pub(crate) fn open_item_over(s: &mut App, agent: &str, item: &Work, tx: &mut Tx) -> bool {
    let Some(dialog) = transcript_dialog(agent, item, snapshot(item)) else {
        return false;
    };
    cover(s, dialog, tx);
    true
}

fn cover(s: &mut App, dialog: Dialog, tx: &mut Tx) {
    s.cover_with_reader(tx.window_key(), dialog, tx.focused().map(str::to_owned));
    tx.instant();
    crate::ui::focus(tx, super::SURFACE);
}

/// Reuses a fresher list row when one is held, without making a history
/// step depend on whether the lookup cache still has the row.
pub(crate) fn reopen(s: &mut App, reading: &WorkReading, over: bool, tx: &mut Tx) -> bool {
    let Some(item) = listed(s, &reading.agent, &reading.item).or(reading.snapshot.as_deref())
    else {
        return false;
    };
    let Some(dialog) = transcript_dialog(&reading.agent, item, reading.snapshot.clone()) else {
        return false;
    };
    if over {
        cover(s, dialog, tx);
    } else {
        s.open_dialog(tx.window_key(), dialog);
    }
    true
}

fn listed<'a>(s: &'a App, agent: &str, item: &str) -> Option<&'a Work> {
    s.model
        .work
        .get(agent)
        .and_then(|rows| rows.iter().find(|row| row.id == item))
}

fn pick(s: &mut App, key: &Key, tx: &mut Tx) {
    if let Some(Dialog::Work(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
        opened.work.session = Some(key.clone());
        opened.side.reset_session();
        crate::ui::focus(tx, pane_key(PANE));
    }
}

pub(super) fn back_from_cancel(s: &mut App, tx: &mut Tx) -> bool {
    if !opened(s, tx.window_key()).is_some_and(|o| o.cancelling.is_some()) {
        return false;
    }
    if let Some(Dialog::Work(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
        opened.cancelling = None;
        crate::ui::focus(tx, super::SURFACE);
        tx.instant();
    }
    true
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if opened(s, tx.window_key()).is_some_and(|o| o.cancelling.is_some()) {
        return false;
    }
    if tx.focused() != Some(pane_key(PANE).as_str()) && !panes::step_log::row_has_focus(PANE, tx) {
        return false;
    }
    let Some(opened) = opened(s, tx.window_key()) else {
        return false;
    };
    if opened.work.selected_released() {
        return false;
    }
    let reader = opened.reader();
    opened
        .worker()
        .is_some_and(|worker| work_side::key(s, PANE, &worker, ev, tx))
        || reader.is_some_and(|(subject, _)| chat::read_key(s, PANE, &subject, ev, tx))
}

pub(super) fn edges(window: WindowId, width: f32) -> [El; 2] {
    resize::edges(
        ["work-edge-left", "work-edge-right"],
        move |s, edge, event| {
            let Some(Dialog::Work(opened)) = &mut *s.windows.get_mut(window).dialog else {
                return;
            };
            let prefs = &mut s.work_side;
            if let Some(change) = resize::Drag::follow(
                &mut opened.resizing,
                &mut prefs.layout,
                (edge, width),
                event,
                |before, span, dx| before.with_work(edge.width(span, dx)),
                WorkLayout::reset_work,
                true,
            ) {
                prefs.save(&s.saves, change, s.windows.get(window).gate.looks_only());
            }
        },
    )
}

pub(super) fn resize_key(s: &mut App, which: impl Which, ev: &KeyEvent) -> bool {
    let Some(key) = resize::width_key(ev) else {
        return false;
    };
    let Some(opened) = opened(s, which) else {
        return false;
    };
    s.work_side.layout = s
        .work_side
        .layout
        .work_width_key(key, opened.drawn_width.get());
    s.work_side.save(
        &s.saves,
        WidthChange::Commit,
        s.windows.get(which).gate.looks_only(),
    );
    true
}

pub(super) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let [wide, high] = window;
    let width = s.work_side.layout.work_in(wide);
    opened.drawn_width.set(width);
    let body_width = rune::memo::layout_size(BODY).map_or(width, |[w, _]| w);
    let p = &s.palette;
    let work = &opened.work;
    let controls = controls::view(s, opened);
    if let Some(view) = &controls
        && view.review
    {
        return view.question(s, &work.title, width);
    }
    let released = work.selected_released();
    let worker = opened.worker();
    opened.side.saw(s, body_width, worker.as_ref());
    let reader = opened.reader();
    let content = if released {
        panes::transcript_notice(s, PANE, "This chat is no longer kept.").body
    } else if reader
        .as_ref()
        .is_some_and(|(_, key)| s.data.chat_refused(key))
    {
        panes::transcript_notice(
            s,
            PANE,
            &alfonso_core::wire::transcript::NotReadable::words(sentences::Language::English),
        )
        .body
    } else {
        reader
            .as_ref()
            .and_then(|(subject, _)| chat::reader(s, PANE, subject.clone()))
            .unwrap_or_else(|| {
                let chat = reader.as_ref().map(|(_, key)| key);
                let why = s.data.transcript_notice(chat, WorkSession::READING);
                panes::transcript_notice(s, PANE, &why).body
            })
    };
    let heading = work.heading();
    let mut head = Head::new(s, &heading).key_title("work-dialog-title");
    head.subtitle = Some(WorkSession::CAPTION.into());
    if let Some(preview) = &controls {
        preview.commands(s, &mut head);
    }
    if opened.side.fits() {
        head.commands.push(work_side::switch(s).h(28.));
    }
    let hints: [Hint; 2] = [alfonso_core::history::HISTORY_HINT, rules::WIDTH_HINT];
    let mut foot = Foot::new(hints);
    let side = worker
        .as_ref()
        .and_then(|worker| opened.side.wanted(&s.work_side, worker));
    let steps = side == Some(rules::SideTab::Steps);
    if reader.is_some() {
        if steps {
            foot.hints.push((&["j", "k"], rules::SCROLL_HINT));
        } else {
            foot.hints.push((&["↑", "↓", "j", "k"], rules::SCROLL_HINT));
        }
        foot.hints
            .push((&["Page Up", "Page Down", "Space"], rules::PAGE_HINT));
        foot.hints.push((&["Home", "End"], rules::ENDS_HINT));
    }
    if let Some(worker) = &worker {
        opened.side.hints(s, worker, &mut foot);
    }
    let main = col()
        .key(pane_key(PANE))
        .grow(1.)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .h_full()
        .focusable(true)
        .tab_index(BODY_TAB)
        .autofocus()
        .no_focus_ring()
        .child(content);
    let transcript = row()
        .key(BODY)
        .w_full()
        .h((rules::dialog_height(high) - head.height(width) - FOOT_HEIGHT).max(0.))
        .min_h(0.)
        .shrink()
        .child(main)
        .children(
            side.map(|_| work_side::draw(s, PANE, &opened.side, worker.as_ref(), body_width)),
        );
    Frame {
        width,
        label: heading,
        ground: Ground::Flat(p.sheet),
        scroll: false,
        focus_surface: false,
        head,
        body: col()
            .w_full()
            .min_h(0.)
            .shrink()
            .children(work.task_choices().then(|| tasks(work, p)))
            .child(transcript),
        foot,
    }
}

fn tasks(work: &WorkSession, p: &crate::palette::Palette) -> El {
    row()
        .key("work-tasks")
        .w_full()
        .px(14.)
        .pt(S8)
        .pb(S8)
        .gap(S6)
        .flex_wrap()
        .children(work.tasks.iter().enumerate().map(|(index, task)| {
            let key = task.key.clone();
            let selected = work.shows(task);
            let (label, attempt) = task.label_parts();
            let spoken = if task.released {
                format!("{}{NOT_KEPT}", task.label)
            } else {
                task.label.clone()
            };
            let style = scale::META;
            row()
                .key(format!("work-task-{index}"))
                .role("button")
                .label(spoken)
                .focusable(true)
                .tab_index(BODY_TAB)
                .keyboard_focus_only()
                .cursor(rune::Cursor::Pointer)
                .min_w(0.)
                .shrink()
                .h(CONTROL_SMALL)
                .px(S8)
                .gap(3.)
                .center_y()
                .radius(RADIUS_CONTROL)
                .fill(if selected {
                    p.sheet_3
                } else {
                    rune::Color::TRANSPARENT
                })
                .hover_fill(p.sheet_3)
                .child(
                    text(label)
                        .font(style)
                        .color(p.ink)
                        .truncate()
                        .min_w(0.)
                        .shrink(),
                )
                .children(
                    (!attempt.is_empty())
                        .then(|| text(attempt.trim_start()).font(style).color(p.ink).nowrap()),
                )
                .children(task.released.then(|| {
                    text(NOT_KEPT.trim_start())
                        .font(style)
                        .color(p.ink_3)
                        .nowrap()
                }))
                .on_press(move |s: &mut App, tx: &mut Tx| pick(s, &key, tx))
        }))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use alfonso_core::{
        links::WORK_NOT_STARTED,
        wire::{Link, work_row},
    };
    use rune::Runtime;
    use serde_json::{Value, json};

    use super::*;
    use crate::screen_tests::{settle, top_of, window_of};
    use crate::source::reader_reads::TEST_TIME;

    const WORK: &str = "wi_follow";

    /// Presses a link to work that no list holds.
    fn press(rt: &mut Runtime<App>) {
        rt.update(|s, tx| {
            lookup::open(s, None, lookup::Target::Item(WORK), lookup::Place::Link, tx)
        });
        settle(rt, 3);
    }

    /// Answers the oldest read of the work's row: with a session once it
    /// `started`, and with when it ended, if it did.
    fn answer(rt: &mut Runtime<App>, status: &str, started: bool, ended: Option<i64>) {
        let sample = include_str!("../../fixtures/work-row-v1/worker-by-item.json");
        let mut reply = serde_json::from_str::<Value>(sample).unwrap()["reply"].take();
        let row = reply["result"].as_object_mut().unwrap();
        let session = "alfonso:follow-session";
        row.insert("id".into(), json!(WORK));
        row.insert("status".into(), json!(status));
        row.remove("endedAtMs");
        if let Some(ended) = ended {
            row.insert("endedAtMs".into(), json!(ended));
        }
        row.insert("executions".into(), json!([]));
        if started {
            let place = json!({ "runner": "broca", "harness": "broca", "session": session });
            row.insert("session".into(), place);
        }
        let outcome = work_row::reply(Ok(serde_json::to_vec(&reply).unwrap()));
        rt.update(move |s, _| {
            let reads = s.work_row_reads.as_mut().unwrap();
            reads.replies.pop_front().unwrap().send(outcome).unwrap();
        });
        settle(rt, 3);
    }

    fn reads(rt: &Runtime<App>) -> usize {
        rt.state.work_row_reads.as_ref().unwrap().calls.len()
    }

    /// Work a link names can start after the first press and end while its
    /// window is open. What was found first says neither.
    #[test]
    fn a_link_to_work_asks_again_until_it_starts_and_its_window_until_it_ends() {
        let start = Instant::now();
        TEST_TIME.set(Some(start));
        let mut rt = window_of((1400., 1000.));
        rt.update(|s, _| s.work_row_reads = Some(Default::default()));
        settle(&mut rt, 3);
        press(&mut rt);
        answer(&mut rt, "queued", false, None);
        assert!(opened(&rt.state, crate::state::FIRST).is_none());
        assert!(top_of(&rt, WORK_NOT_STARTED).is_some());

        press(&mut rt);
        assert_eq!(reads(&rt), 2, "a press asks again");
        answer(&mut rt, "running", true, None);
        let ended = |rt: &Runtime<App>| {
            let opened = opened(&rt.state, crate::state::FIRST).expect("its window is open");
            (opened.work.facts.ended, opened.work.facts.state.clone())
        };
        assert_eq!(ended(&rt), (None, "running".into()));
        assert_eq!(reads(&rt), 2, "it was read just now");
        TEST_TIME.set(Some(start + Duration::from_secs(30)));
        settle(&mut rt, 3);
        assert_eq!(reads(&rt), 3);
        answer(&mut rt, "done", true, Some(900));
        assert_eq!(ended(&rt), (Some(900), "done".into()));
        TEST_TIME.set(Some(start + Duration::from_secs(90)));
        settle(&mut rt, 3);
        assert_eq!(reads(&rt), 3, "ended work is read no more");
        TEST_TIME.set(None);
    }

    /// A row of the Fonso's own list, which the app follows anyway, is what
    /// its open window shows.
    #[test]
    fn an_open_window_takes_its_works_row_as_the_list_brings_it() {
        let mut rt = window_of((1400., 1000.));
        rt.update(|s, _| {
            let agent = scene::seed(s, false);
            let item = &mut s.model.work.get_mut(&agent).unwrap()[0];
            item.state = "running".into();
            item.ended_at = None;
            item.run_state = None;
            let item = item.clone();
            assert!(open(s, crate::state::FIRST, &agent, &item));
            let row = &mut s.model.work.get_mut(&agent).unwrap()[0];
            row.state = "done".into();
            row.ended_at = Some(900);
        });
        settle(&mut rt, 3);
        let work = &opened(&rt.state, crate::state::FIRST).unwrap().work;
        assert_eq!(work.facts.ended, Some(900));
        assert_eq!(work.facts.state, "done");
    }

    #[test]
    fn a_chat_never_read_waits_or_says_that_there_is_no_link() {
        for (link, words) in [
            (Link::Connecting, WorkSession::READING),
            (
                Link::Unavailable("CortexKit isn’t running.".into()),
                "There is no link to CortexKit.",
            ),
        ] {
            let mut rt = window_of((1400., 1000.));
            rt.update(|s, _| {
                let agent = scene::seed(s, false);
                let item = &mut s.model.work.get_mut(&agent).unwrap()[0];
                item.session.as_mut().unwrap().session = "alfonso:never-read".into();
                let item = item.clone();
                *s.data.link = link.clone();
                assert!(open(s, crate::state::FIRST, &agent, &item));
            });
            settle(&mut rt, 4);
            assert!(top_of(&rt, words).is_some(), "{link:?}");
        }
    }
}
