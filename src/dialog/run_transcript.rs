//! A run's transcript, opened from the detail of a Runs execution in
//! Analytics: the read-only chat the run's runner recorded, brought to the
//! run's own first message, over the detail, which stays as it was beneath.
//!
//! The detail offers Open transcript only for a run whose first message
//! what this window holds names ([`offer`]), and checks again when it is
//! pressed: a press drawn for another execution, or for a run whose
//! message is no longer named, opens nothing, and one drawn before the
//! first message changed opens the run at the message named now. Nothing
//! is read for a transcript before the person opens it. While the chat is
//! read, and read back page by page until it holds that message, the
//! reader says it is finding the run rather than showing the chat's newest
//! messages; a chat that can't be read, or that doesn't hold the message
//! back to its start, says the message isn't available, and so does a
//! message that turns out not to be the model's own reply, unless it is
//! the entry the service recorded the run opening with.
//!
//! Until the reader reaches the row of that message, the message is worked
//! out again whenever the calls or the steps it comes from change, and the
//! reader goes to the new one; from that row on it stays where it is
//! ([`poll`]).
//!
//! The reader belongs to the detail under it. Close or Escape gives the
//! keyboard back to Open transcript there. Both are readings of the
//! window's history: Back closes the reader and gives the keyboard to Open
//! transcript, then closes the detail; Forward opens them again while the
//! list, the execution and the step feed still offer the same run. When
//! the detail loses its execution, or a replacement takes the execution's
//! place, while the reader is open, both close together, the keyboard goes
//! to the row the list selects instead, and history forgets both. When the
//! run's place or the name its chat is read under changes, or the
//! connection to the daemon does, the reader alone closes, also under a
//! dialog over it, and history forgets it.
//!
//! Beside the chat stands Delegated work's side, open or shut and on the
//! tab every such side shares: the execution's whole figures under
//! Details, and the run's whole session under Steps. A line marks where
//! the run starts, in both, and the steps first pick the step it stands
//! over ([`draw`]).

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};

use alfonso_core::analytics::runs::live::{Link, Window};
use alfonso_core::history::{RunIdentity, RunTranscriptReading, RunView, Shown as Reading};
use alfonso_core::panes::work_side as hints;
use alfonso_core::wire::runs::v2::{Attribution, DetailPages, Execution, ExecutionKey, RunnerKind};
use alfonso_core::wire::transcript::Key;
use rune::{KeyEvent, Tx, row};

use super::{Dialog, FootAction, Weight, form_button, run_detail};
use crate::chat::pane as chat;
use crate::chat::subject::{Speaker, Subject};
use crate::holder::pane_key;
use crate::panes::work_side::{self as side, Side};
use crate::source::runs_tab;
use crate::state::{App, InWindow, Which, WindowId};

mod draw;
pub(crate) mod offer;
mod poll;

pub(super) use draw::draw;
use offer::{Held, Offer, Target};
use poll::Proof;
pub(crate) use poll::poll;

/// The modal reader's pane, outside the view's numbered panes. Only the
/// dialog on top draws a reader, so it shares the key the other modal
/// readers use.
pub(crate) const PANE: u64 = super::work::PANE;
/// Open transcript in the detail's foot, which takes the keyboard back when
/// the reader closes.
pub(crate) const OPEN_KEY: &str = "run-detail-open-transcript";

/// The reader open over a Runs execution's detail.
pub struct Opened {
    /// The Analytics pane whose list opened the detail under the reader.
    pane: u64,
    /// The run, and the message it starts at as last worked out.
    target: Target,
    subject: Subject,
    /// Where the run's first message stands in the chat, as the window's
    /// poll last found it. Once its row is found the search ends.
    found: Found,
    /// What that search has asked for so far.
    search: crate::chat::going::listed::Search,
    /// Whether what the window holds still names the target's message.
    /// While nothing does, the reader says the message isn't available and
    /// looks for no row.
    named: bool,
    /// The list that supplied this detail, before the reader covered it.
    visit: Visit,
    /// What the message was last worked out from.
    seen: Proof,
    /// The input right before the run's first message, when the reader
    /// proved, as it found the message's row, that the run starts by
    /// answering it ([`hints::paired_input`]). The line marking the run's
    /// start stands over it, and the steps beside the chat open on it.
    paired: Option<String>,
    /// Details and steps beside the chat, as beside a delegated transcript.
    pub(crate) side: Side,
    /// Where the person was when history last showed this run, given back
    /// once the reader finds its row, as history keeps it only for the
    /// very message the reader opened at now.
    restore: Option<RunView>,
    /// Where the person is in the reader, as the window's poll last noted
    /// it, for history to keep. Noting it changes nothing drawn.
    view: RefCell<RunView>,
}

/// Where the run's first message stands in the reader's chat.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Found {
    /// The chat is still being read, or read back towards the message.
    Finding,
    /// The chat can't be read, or holds everything back to its start and
    /// no row of it shows the message, or the message is neither the
    /// model's own reply nor the run's recorded opening entry, or nothing
    /// names the message any more.
    Missing,
    /// The row that shows the message, which the chat opens at.
    At(String),
}

impl Opened {
    /// How history shows the reader again: the run, with the message it
    /// went to last, which tells only whether the run still starts there
    /// when it reopens at the message named then.
    pub(super) fn reading(&self) -> Reading {
        Reading::RunTranscript(self.run())
    }

    fn run(&self) -> RunTranscriptReading {
        RunTranscriptReading {
            pane: self.pane,
            execution: self.target.execution.clone(),
            runner: self.target.runner,
            identity: self.target.identity.clone(),
            chat: self.target.chat.clone(),
            message: self.target.message.clone(),
            view: self.view.borrow().clone(),
        }
    }

    /// The name the steps of the run's chat are shown with: whoever
    /// answers in it.
    fn name(&self, s: &App) -> String {
        self.subject
            .reader(s)
            .map_or_else(|| self.target.name.clone(), |reader| reader.name)
    }

    /// The message whose row the line marking the run's start stands over,
    /// and whose step the steps beside the chat first pick: the paired
    /// input, else the run's first message itself.
    fn start(&self) -> &str {
        self.paired.as_deref().unwrap_or(&self.target.message)
    }
}

/// The reader open on top of window `which`, if any.
pub(crate) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::RunTranscript(opened)) => Some(opened),
        _ => None,
    }
}

/// The chat the reader on top of window `which` shows, under its subject,
/// which the window's poll reads while the reader is open. A reader whose
/// run is no longer read where it opened shows none, so nothing is read
/// for it before its window's poll closes it.
pub(crate) fn shown_chat(s: &App, which: impl Which) -> Option<(Subject, Key)> {
    let window = s.windows.id_of(which);
    opened(s, window)
        .filter(|opened| poll::holds(s, window, opened))
        .map(|opened| (opened.subject.clone(), opened.target.chat.clone()))
}

/// The chat whose steps the side beside the reader on top of window
/// `which` lists, once the reader has found its run, and the message whose
/// step the list opens at.
pub(crate) fn steps_in_sight(s: &App, which: impl Which) -> Option<(Key, &str)> {
    let window = s.windows.id_of(which);
    let opened = opened(s, window)?;
    if Visit::current(s, window) != Some(opened.visit) {
        return None;
    }
    let chat = &opened.target.chat;
    let steps = opened.side.wanted_chat(&s.work_side, chat) == Some(hints::SideTab::Steps);
    (steps && matches!(opened.found, Found::At(_))).then(|| (chat.clone(), opened.start()))
}

/// What window `window` holds that says where `execution`'s runs are read
/// and where each begins: this computer's step feed, the calls of the
/// detail while they are this execution's as the service last gave them,
/// and the chat of the execution's Alfonso.
fn held<'a>(
    s: &'a App,
    window: WindowId,
    execution: &Execution,
) -> Held<'a, impl Fn(&Key) -> bool + 'a> {
    let calls = runs_tab::window(s, window)
        .and_then(Window::detail)
        .filter(|pages| *pages.key() == execution.key)
        .and_then(DetailPages::current)
        .map_or(&[][..], |(_, detail)| detail.items.as_slice());
    let home = execution
        .attribution
        .alfonso
        .as_deref()
        .and_then(|agent| Some((s.data.chat_of(agent)?, s.data.away(agent).is_some())));
    Held {
        steps: &s.data.steps,
        calls,
        home,
        elsewhere: move |chat: &Key| s.data.chat_elsewhere(chat),
    }
}

/// What the detail of `execution`, open in window `window`, offers for
/// its transcript.
pub(super) fn detail_offer(s: &App, window: WindowId, execution: &Execution) -> Offer {
    if Visit::current(s, window).is_none() {
        return Offer::Nothing(offer::ELSEWHERE);
    }
    offer::offer(execution, &held(s, window, execution))
}

/// A second window can switch computers and back before this one polls.
/// The same run and chat on the same connection then belong to a new visit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Visit {
    link: Link,
    listing: u64,
}

impl Visit {
    fn current(s: &App, window: WindowId) -> Option<Self> {
        let runs = runs_tab::window(s, window)?;
        Some(Self {
            link: runs.local_transcript_link(&s.data.analytics)?,
            listing: runs.listing()?.visit_number(),
        })
    }
}

/// What a press on Open transcript was drawn for: the detail's execution
/// over one connection to the daemon, and the one run the button opens, by
/// where that run's chat is read (not by the message the run starts at,
/// which may be found anew before the press lands), or no run for the
/// button that opens the menu of runs. A press counts only while the
/// detail offers the very same.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Drawn {
    execution: ExecutionKey,
    visit: Visit,
    run: Option<(RunnerKind, RunIdentity, Key)>,
}

impl Drawn {
    /// What Open transcript stands for in window `window` with `offer`, the
    /// offer of the detail of `execution`: nothing when it offers nothing.
    fn of(s: &App, window: WindowId, execution: &ExecutionKey, offer: &Offer) -> Option<Drawn> {
        let run = match offer {
            Offer::Nothing(_) => return None,
            Offer::One(target) => {
                Some((target.runner, target.identity.clone(), target.chat.clone()))
            }
            Offer::Menu(_) => None,
        };
        Some(Drawn {
            execution: execution.clone(),
            visit: Visit::current(s, window)?,
            run,
        })
    }

    /// The key of the element the button is drawn in. Rune releases a held
    /// pointer on the handler drawn last at the path it was pressed on, so
    /// the path differs whenever the button stands for something else: a
    /// pointer held down while it is drawn again for another run, or for
    /// the menu in place of one run, releases on nothing. The key carries
    /// a hash, so no id the service sent goes into it.
    fn key(&self) -> String {
        let mut hash = DefaultHasher::new();
        self.hash(&mut hash);
        format!("{OPEN_KEY}-for-{:016x}", hash.finish())
    }
}

/// Open transcript for the detail of `key`, when `offer` has a run to open:
/// it opens that run, or with several runs the menu of them.
pub(super) fn button(s: &InWindow, key: &ExecutionKey, offer: &Offer) -> Option<FootAction> {
    let drawn = Drawn::of(s, s.id(), key, offer)?;
    let menu = drawn.run.is_none();
    let open = menu && matches!(&*s.window().menu, Some(menu) if menu.anchored_to(OPEN_KEY));
    let held = drawn.key();
    Some(
        form_button(s, OPEN_KEY, offer::OPEN, Weight::Primary, move |s, tx| {
            press_open(s, &drawn, tx);
        })
        .bind(|button| {
            let button = if menu {
                crate::menu::trigger(button, open)
            } else {
                button
            };
            row().key(held).child(button)
        }),
    )
}

/// A press on Open transcript drawn as `drawn`: it goes ahead only while the
/// detail offers the same, so a press drawn for another execution, another
/// run or another chat of the run, over another connection, or for the menu
/// where one run is offered now (or the other way round) opens nothing. One
/// run opens at the message it starts at now.
fn press_open(s: &mut App, drawn: &Drawn, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !run_detail::current(s, window, &drawn.execution) {
        return;
    }
    let Some(execution) = run_detail::shown(s, window) else {
        return;
    };
    let attribution = execution.attribution.clone();
    let offer = detail_offer(s, window, execution);
    if Drawn::of(s, window, &drawn.execution, &offer).as_ref() != Some(drawn) {
        return;
    }
    match offer {
        Offer::Nothing(_) => {}
        Offer::One(target) => {
            if cover(s, window, target, attribution, None) {
                tx.instant();
                crate::ui::focus_when_shown(tx, pane_key(PANE));
            }
        }
        Offer::Menu(entries) => runs_menu(drawn, entries).highlight_first().show(s, tx),
    }
}

/// The menu of the runs Open transcript drawn as `drawn` opens, in the
/// service's order, with each run that can't be opened disabled and its
/// reason beneath.
fn runs_menu(drawn: &Drawn, entries: Vec<offer::Entry>) -> crate::menu::Opened {
    let reasons = entries
        .iter()
        .enumerate()
        .filter_map(|(at, entry)| Some((at, entry.run.as_ref().err()?.words().to_owned())))
        .collect();
    let items = entries
        .into_iter()
        .map(|offer::Entry { label, run }| {
            let disabled = run.is_err();
            let drawn = drawn.clone();
            let mut item = crate::menu::Item::action(label, move |s, tx| {
                if let Ok(chosen) = &run {
                    pick(s, &drawn, chosen, tx);
                }
            });
            item.disabled = disabled;
            item
        })
        .collect();
    crate::menu::Opened::new(OPEN_KEY.into(), offer::OPEN, items).descriptions(reasons)
}

/// A run picked from the menu Open transcript drawn as `drawn` opened. It
/// opens only while the detail still offers a menu holding the same run, in
/// the same chat, over the same connection to the daemon.
fn pick(s: &mut App, drawn: &Drawn, chosen: &Target, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !run_detail::current(s, window, &drawn.execution)
        || Visit::current(s, window) != Some(drawn.visit)
    {
        return;
    }
    let Some(execution) = run_detail::shown(s, window) else {
        return;
    };
    let attribution = execution.attribution.clone();
    let Offer::Menu(entries) = detail_offer(s, window, execution) else {
        return;
    };
    let target = entries
        .into_iter()
        .find_map(|entry| entry.run.ok().filter(|run| run.same_run(chosen)));
    if let Some(target) = target
        && cover(s, window, target, attribution, None)
    {
        tx.instant();
        crate::ui::focus_when_shown(tx, pane_key(PANE));
    }
}

/// Opens the reader of `target` over the detail in window `window`, which
/// it covers without closing; the keyboard goes back to Open transcript
/// when the reader closes. `attribution` is the execution's: its Alfonso
/// answers in the transcript when this computer knows it, and its kind of
/// work tells whether the run is a worker's. `restore` is where the
/// person was when history kept this very run at this very message.
/// Returns whether it opened: not without a detail to cover.
fn cover(
    s: &mut App,
    window: WindowId,
    target: Target,
    attribution: Attribution,
    restore: Option<RunView>,
) -> bool {
    let Some(pane) = run_detail::opened(s, window).map(|opened| opened.pane) else {
        return false;
    };
    let Some(visit) = Visit::current(s, window) else {
        return false;
    };
    let seen = poll::proof(s, window, &target.execution);
    let subject = subject(&target, attribution.alfonso, attribution.workload);
    s.cover_with_reader(
        window,
        Dialog::RunTranscript(Box::new(Opened {
            pane,
            target,
            subject,
            found: Found::Finding,
            search: Default::default(),
            named: true,
            visit,
            seen,
            paired: None,
            side: Side::default(),
            restore,
            view: RefCell::default(),
        })),
        Some(OPEN_KEY.to_owned()),
    );
    true
}

/// The subject the chat of `target` is read under, which names the
/// message the reader goes to, so that one run opened at two messages in
/// two windows keeps two chats. `agent` is the execution's Alfonso, and
/// `workload` the kind of work the execution recorded.
fn subject(target: &Target, agent: Option<String>, workload: Option<String>) -> Subject {
    Subject::execution_run(
        &target.execution,
        target.runner,
        &target.identity,
        &target.chat,
        &target.message,
        Speaker {
            agent,
            runner: target.name.clone(),
            workload,
        },
    )
}

/// Opens the reader history kept over the detail open on top of the window
/// whose frame this is, as a pick of the same run opens it: only while that
/// detail still shows the reader's execution and the detail, with this
/// computer's step feed, still offers the very run. It opens at the
/// message the run starts at now; only when that is the message history
/// kept does where the person was come back with it. Returns whether it
/// opened.
pub(crate) fn reopen(s: &mut App, reading: &RunTranscriptReading, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let pane = run_detail::opened(s, window).map(|opened| opened.pane);
    if pane != Some(reading.pane) || !run_detail::current(s, window, &reading.execution) {
        return false;
    }
    let Some(execution) = run_detail::shown(s, window) else {
        return false;
    };
    let attribution = execution.attribution.clone();
    let offered = match detail_offer(s, window, execution) {
        Offer::One(target) => vec![target],
        Offer::Menu(entries) => entries
            .into_iter()
            .filter_map(|entry| entry.run.ok())
            .collect(),
        Offer::Nothing(_) => Vec::new(),
    };
    let target = offered.into_iter().find(|target| {
        target.execution == reading.execution
            && target.runner == reading.runner
            && target.identity == reading.identity
            && target.chat == reading.chat
    });
    let opened = target.is_some_and(|target| {
        let restore = (target.message == reading.message).then(|| reading.view.clone());
        cover(s, window, target, attribution, restore)
    });
    if opened {
        crate::ui::focus_when_shown(tx, pane_key(PANE));
    }
    opened
}

/// For a picture: the menu of runs open from Open transcript over the
/// detail open in window `window`, when the detail offers one.
pub(crate) fn menu_for_scene(s: &mut App, window: WindowId) {
    let Some(execution) = run_detail::shown(s, window) else {
        return;
    };
    let key = execution.key.clone();
    let offer = detail_offer(s, window, execution);
    let drawn = Drawn::of(s, window, &key, &offer);
    if let (Offer::Menu(entries), Some(drawn)) = (offer, drawn) {
        *s.windows.get_mut(window).menu = Some(runs_menu(&drawn, entries));
    }
}

/// For a picture: the reader of run `at`, counted from zero in the
/// service's order, open over the detail open in window `window`, as a
/// pick from the menu opens it.
pub(crate) fn open_for_scene(s: &mut App, window: WindowId, at: usize) {
    let Some(execution) = run_detail::shown(s, window) else {
        return;
    };
    let attribution = execution.attribution.clone();
    let target = match detail_offer(s, window, execution) {
        Offer::One(target) => (at == 0).then_some(target),
        Offer::Menu(entries) => entries.into_iter().nth(at).and_then(|entry| entry.run.ok()),
        Offer::Nothing(_) => None,
    };
    if let Some(target) = target {
        cover(s, window, target, attribution, None);
    }
}

/// Moves through the chat, or picks and opens steps beside it, while the
/// reader holds the keyboard. The side's keys come first, as beside a
/// delegated transcript.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.focused() != Some(pane_key(PANE).as_str())
        && !crate::panes::step_log::row_has_focus(PANE, tx)
    {
        return false;
    }
    let Some(opened) = opened(s, tx.window_key()) else {
        return false;
    };
    let (subject, chat) = (opened.subject.clone(), opened.target.chat.clone());
    let found = matches!(opened.found, Found::At(_));
    let name = opened.name(s);
    side::run_key(s, PANE, (&chat, &name), found, ev, tx)
        || chat::read_key(s, PANE, &subject, ev, tx)
}

#[cfg(all(test, tests_in = "dialogs"))]
mod tests;
