//! The reader of a run's transcript as a window draws it: Delegated work's
//! dialog, its size and its side, over the run's chat. A line marks where
//! the run starts, over the input it answers when that is proven, else
//! over the row of its first message; the chat opens with that line in
//! sight, and the steps beside it with the step it stands over picked.

use alfonso_core::analytics::runs::detail;
use alfonso_core::panes::work_side as hints;
use alfonso_core::wire::runs::v2::Execution;
use rune::{Align, El, Tx, col, row, text};

use super::{Found, Opened, PANE, offer};
use crate::chat::pane::{self as chat, Marked};
use crate::dialog::{BODY_TAB, FOOT_HEIGHT, Foot, Frame, Ground, Head, run_detail};
use crate::holder::pane_key;
use crate::panes::step_log::{self, RunSteps};
use crate::panes::work_side as side;
use crate::state::{App, InWindow};
use crate::ui::scale::{CONTROL_REGULAR, HEADING, S16, TEXT};

pub(super) const TITLE_KEY: &str = "run-transcript-title";
const READER: &str = "run-transcript-reader";
/// The row that holds the chat and the side, whose width the side's room
/// is measured in.
const BODY: &str = "run-transcript-body";

/// Words that stand where the chat goes.
fn notice(s: &App, words: &'static str) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.)
        .center()
        .padding(S16)
        .child(
            text(words)
                .font(TEXT)
                .color(s.palette.ink_2)
                .role("status")
                .wrap()
                .align(Align::Center)
                .min_w(0.),
        )
}

/// The line marking where the run starts, over the row of the paired
/// input, or of the run's first message (`anchor`) when no input is
/// paired with it. Its words name the run's start only for a run of its
/// own whose start the service gave.
fn marked(s: &InWindow, opened: &Opened, execution: Option<&Execution>, anchor: &str) -> Marked {
    let row = opened
        .paired
        .as_deref()
        .and_then(|input| s.chat_of(s.id(), PANE, &opened.subject)?.row_for(input))
        .unwrap_or(anchor);
    Marked {
        row: row.to_owned(),
        words: execution.map_or_else(
            || hints::SELECTED_RUN.to_owned(),
            |execution| hints::run_divider(execution, s.zone()),
        ),
    }
}

/// The row the chat opens at: the one history kept at its top, when
/// history kept this very run at this very message and the chat still
/// has that row, else the row the run's line stands over.
fn opening_row(s: &InWindow, opened: &Opened, marked: &Marked) -> String {
    opened
        .restore
        .as_ref()
        .and_then(|view| view.top.as_deref())
        .filter(|top| {
            s.chat_of(s.id(), PANE, &opened.subject)
                .is_some_and(|chat| chat.row_index(top).is_some())
        })
        .unwrap_or(&marked.row)
        .to_owned()
}

/// The reader over window `s`.
pub(crate) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let [wide, high] = window;
    let p = &s.palette;
    let width = s.work_side.layout.work_in(wide);
    let body_width = rune::memo::layout_size(BODY).map_or(width, |[w, _]| w);
    let chat_key = &opened.target.chat;
    opened.side.saw_chat(s, body_width, Some(chat_key));
    let tab = opened.side.wanted_chat(&s.work_side, chat_key);
    let execution = run_detail::shown(s, s.id());
    // The chat shows only once the poll found the row of the run's first
    // message. It mounts there: the list is placed at the run's line as it
    // mounts, so no frame paints the chat's newest messages first. Placing
    // it is done once, when it mounts: pages read in before it, and a
    // dialog over it closing, leave it where the person has it.
    let anchor = match &opened.found {
        Found::At(row) => Some(row.as_str()),
        Found::Finding | Found::Missing => None,
    };
    let marked = anchor.map(|anchor| marked(s, opened, execution, anchor));
    let reader = marked.and_then(|marked| {
        let to = format!("rows-{PANE}/{}", opening_row(s, opened, &marked));
        chat::marked_reader(s, PANE, opened.subject.clone(), Some(marked)).map(|body| {
            col()
                .key(READER)
                .w_full()
                .h_full()
                .min_h(0.)
                .child(body)
                .on_mount(move |_: &mut App, tx: &mut Tx| {
                    tx.scroll_key_to(to.clone(), 0.);
                })
        })
    });
    let shows_chat = reader.is_some();
    let content = reader.unwrap_or_else(|| {
        let words = match opened.found {
            Found::Missing => offer::NO_MESSAGE,
            Found::Finding | Found::At(_) => offer::FINDING,
        };
        notice(s, words)
    });
    let title = execution.map_or_else(|| offer::TITLE.to_owned(), detail::title);
    let heading = text(title.clone())
        .font(HEADING)
        .color(p.ink)
        .key(TITLE_KEY)
        .role("heading")
        .min_w(0.)
        .shrink()
        .truncate();
    let mut head = Head::new(s, title.clone()).title_content(heading);
    head.subtitle = Some(execution.map_or_else(
        || offer::TITLE.to_owned(),
        |execution| hints::run_subtitle(execution, s.zone()),
    ));
    if opened.side.fits() {
        head.commands.push(side::switch(s).h(CONTROL_REGULAR));
    }
    let mut foot = Foot::new([]);
    // Every scrolling key of the chat works; the foot names only the
    // chat's two ends, then the side's keys.
    if shows_chat {
        foot.hints.push((&["Home", "End"], hints::ENDS_HINT));
    }
    side::run_hints(s, &opened.side, chat_key, &mut foot);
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
        .role("group")
        .label(offer::TITLE)
        .child(content);
    let steps = || match &opened.found {
        Found::At(_) => {
            let run = RunSteps {
                at: opened.start().to_owned(),
                words: hints::SELECTED_RUN.to_owned(),
            };
            step_log::run_rows(s, PANE, chat_key, &opened.name(s), run).map(|(rows, _)| rows)
        }
        Found::Finding => Err(offer::FINDING.to_owned()),
        Found::Missing => Err(offer::NO_MESSAGE.to_owned()),
    };
    let figures = execution
        .map(|execution| hints::run_details(execution, &s.data.model_names, s.model.now, s.zone()));
    let body = row()
        .key(BODY)
        .w_full()
        .h((hints::dialog_height(high) - head.height(width) - FOOT_HEIGHT).max(0.))
        .min_h(0.)
        .shrink()
        .child(main)
        .children(tab.map(|_| side::run_side(s, figures, steps, body_width)));
    Frame {
        width,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: false,
        head,
        body,
        foot,
    }
}
