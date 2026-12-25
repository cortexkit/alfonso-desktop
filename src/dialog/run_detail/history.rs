//! The Runs detail and the transcript over it in a window's history. Each
//! is a reading, so opening or closing it is a step that Back and Forward
//! retrace, and reopening shows only what the window can still show: the
//! very execution while the list still holds it, and the very run while the
//! detail and this computer's step feed still offer it. When an execution
//! goes away by itself (it leaves the list, the service no longer has it,
//! or a replacement takes its place), every place that showed it is
//! forgotten, so no step tries to show it again.

use alfonso_core::analytics::runs::live::Window;
use alfonso_core::history::{RunDetailReading, RunTranscriptReading, Shown as Reading};
use alfonso_core::wire::runs::v2::ExecutionKey;
use rune::Tx;

use super::Opened;
use crate::shown::Shown;
use crate::source::runs_tab;
use crate::state::{App, WindowId};

impl Opened {
    /// How history shows the detail again.
    pub(in crate::dialog) fn reading(&self) -> Reading {
        Reading::RunDetail(RunDetailReading {
            pane: self.pane,
            key: self.key.clone(),
        })
    }
}

/// Opens the detail history kept, over the list in its pane, as a press on
/// its row opens it: it selects that execution and the keyboard goes to the
/// detail's title. Only while the window shows that list and the list holds
/// the very execution; returns whether it opened.
pub(crate) fn reopen(s: &mut App, reading: &RunDetailReading, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let listed = crate::panes::analytics::runs_filters::shown(s, window, reading.pane)
        && runs_tab::window(s, window)
            .and_then(Window::listing)
            .is_some_and(|listing| listing.row(&reading.key).is_some());
    if !listed {
        return false;
    }
    let key = reading.key.clone();
    runs_tab::edit(s, window, |runs| runs.select(key));
    super::open(s, reading.pane, tx)
}

/// Whether `reading` showed execution `key`: its detail, or the
/// transcript of one of its runs.
fn shows(reading: &Reading, key: &ExecutionKey) -> bool {
    match reading {
        Reading::RunDetail(detail) => detail.key == *key,
        Reading::RunTranscript(transcript) => transcript.execution == *key,
        _ => false,
    }
}

/// Forgets, in window `window`'s history, every place that showed
/// execution `lost`, now that it has gone from the window's detail by
/// itself. Where the window is now takes the place last noted, so the
/// readings closing is no step, and places left the same side by side
/// merge.
pub(in crate::dialog) fn forget(s: &mut App, window: WindowId, lost: &ExecutionKey) {
    forget_readings(s, window, |reading| shows(reading, lost));
}

/// Forgets, in window `window`'s history, every place that showed the
/// transcript of `run` in this chat, now that its reader closed because it
/// is no longer read where it was. The detail under it stays.
pub(in crate::dialog) fn forget_run(s: &mut App, window: WindowId, run: &RunTranscriptReading) {
    forget_readings(s, window, |reading| {
        matches!(reading, Reading::RunTranscript(shown) if shown.execution == run.execution
            && shown.runner == run.runner
            && shown.identity == run.identity
            && shown.chat == run.chat)
    });
}

/// Forgets every place in window `window`'s history that shows a reading
/// `lost` picks. Where the window is now becomes the place last noted, so
/// the readings closing by themselves adds no history step, and places
/// left next to each other in the history that now show the same are
/// merged into one.
fn forget_readings(s: &mut App, window: WindowId, lost: impl Fn(&Reading) -> bool) {
    let here = s.place_of(window);
    let held = s.windows.get_mut(window);
    Shown::apply(&mut held.pages, |pages| {
        let arrows = |history: &alfonso_core::history::History| {
            (history.can_go_back(), history.can_go_forward())
        };
        let was = arrows(&pages.history);
        pages.history.forget_readings(&lost, here);
        arrows(&pages.history) != was
    });
}

/// After Back or Forward from the readings `from` to `to` in the window
/// whose frame this is: a step that closed a run's transcript gives the
/// keyboard back to Open transcript in the detail under it, and one that
/// closed the detail gives it to the list, on its selection.
pub(crate) fn arrived(s: &App, from: &[Reading], to: &[Reading], tx: &mut Tx) {
    let detail = |readings: &[Reading]| {
        readings.iter().find_map(|reading| match reading {
            Reading::RunDetail(detail) => Some(detail.pane),
            _ => None,
        })
    };
    let transcript = |readings: &[Reading]| {
        readings
            .iter()
            .any(|reading| matches!(reading, Reading::RunTranscript(_)))
    };
    match (detail(from), detail(to)) {
        (Some(_), Some(_)) if transcript(from) && !transcript(to) => {
            crate::ui::focus(tx, crate::dialog::run_transcript::OPEN_KEY);
        }
        (Some(pane), None) => super::closed(s, pane, tx),
        _ => {}
    }
}
