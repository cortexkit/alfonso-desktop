//! The reader opened from a row of a pane's list of artifacts, by Return
//! or a double click on the row. Its head says where the row stands among
//! the list's rows the reader can show, and ← and → step to the row before
//! or after, in the list's order, moving the list's pick with them, so the
//! list has the last row shown picked when the reader closes. At an end the
//! arrows do nothing: the list doesn't wrap. The keys, the hint and the
//! arrows' spoken labels are those of the files beside a question.

use alfonso_core::artifacts_list::{self, Steps};
use alfonso_core::history::{Document, ListedReading, Shown};
use alfonso_core::panes::document as rules;
use alfonso_core::panes::words::LinkOrigin;
use rune::{El, Key, KeyEvent, Mods, Tx, row};

use super::Opened;
use crate::dialog::{Dialog, Hint, SURFACE, frame_text, head_icon_button, line_width};
use crate::icons;
use crate::state::App;
use crate::ui::REGULAR;
use crate::ui::scale::S2;

/// The list a reader was opened from, and the row of it the reader shows.
#[derive(Clone, Debug)]
pub(crate) struct Listed {
    /// The pane that draws the list, which gets the keyboard back when the
    /// reader closes.
    pub(crate) pane: u64,
    /// The list's key: an Alfonso's id, or the key of the Artifacts place's
    /// list, one scope's or a union's, from which the same list is made
    /// again when history reopens the reader.
    pub(crate) list: String,
    /// The row shown, by its id.
    pub(crate) row: String,
}

/// The room the arrows and the count take in the reader's head, beside the
/// count's own words: two buttons, the gaps between the three and the gap
/// before them.
const ARROWS: f32 = 2. * 28. + 2. * 2. + 2. * 4. + 12.;

impl Opened {
    /// How history opens the reader again: on the row of its list it shows
    /// now, when it was opened from a list.
    pub(crate) fn reading(&self) -> Shown {
        match &self.listed {
            Some(listed) => Shown::Listed(ListedReading {
                pane: listed.pane,
                list: listed.list.clone(),
                row: listed.row.clone(),
                document: self.original.clone(),
            }),
            None => Shown::Document(self.original.clone()),
        }
    }
}

/// What `with` takes of the steps around the reader's row in its list,
/// while the list holds the row and another the reader can show.
fn steps<R>(s: &App, listed: &Listed, with: impl FnOnce(Steps<'_>) -> R) -> Option<R> {
    let listing = crate::panes::artifacts::held(s, &listed.list)?;
    let rows = artifacts_list::rows(&listed.list, &listing.rows, &s.data.seen_reviews);
    artifacts_list::steps(&rows, &listed.row).map(with)
}

/// The list of the reader on top of the window `tx` runs in, when it was
/// opened from one.
fn on_top(s: &App, tx: &Tx) -> Option<Listed> {
    match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Document(view)) => view.listed.clone(),
        _ => None,
    }
}

/// Picks the reader's row in its list, in sight.
fn pick(s: &mut App, listed: &Listed, tx: &mut Tx) {
    let own = &mut s.windows.get_mut(tx.window_key()).panes.artifacts;
    if own.held(&listed.list) != Some(listed.row.as_str()) {
        own.pick(&listed.list, &listed.row);
    }
    tx.scroll_into_view_in(
        crate::panes::artifacts::viewport(listed.pane, &listed.list),
        crate::panes::artifacts::card_key(listed.pane, &listed.row),
    );
}

/// `document`, which row `row` of a list shows. A review of a file by its
/// path is listed by the computer that the file is on.
fn on_its_computer(s: &App, row: &str, document: Document) -> Document {
    let origin = LinkOrigin {
        computer: s.data.review_computer(row).map(str::to_owned),
        ..LinkOrigin::default()
    };
    s.data.readable_here(document, &origin)
}

/// Opens `document`, which row `listed.row` of the list shows, in the
/// reader, and picks the row in the list.
pub(crate) fn open(s: &mut App, document: Document, listed: Listed, tx: &mut Tx) {
    let document = on_its_computer(s, &listed.row, document);
    pick(s, &listed, tx);
    super::open(s, document, Some(&mut *tx));
    if let Some(Dialog::Document(view)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
        view.return_to_pane = Some(listed.pane);
        view.listed = Some(listed);
    }
}

/// Shows the reader on `listed`'s row in the window a scene draws, with no
/// keyboard to move, for the pictures.
pub(crate) fn stage(s: &mut App, document: Document, listed: Listed) {
    let window = s.windows.first_id();
    s.windows
        .get_mut(window)
        .panes
        .artifacts
        .pick(&listed.list, &listed.row);
    super::open(s, document, None);
    if let Some(Dialog::Document(view)) = &mut *s.windows.get_mut(window).dialog {
        view.return_to_pane = Some(listed.pane);
        view.listed = Some(listed);
    }
}

/// Opens the reader again as going back or forward reaches it, on the row
/// it showed then, even if the list no longer holds that row.
pub(crate) fn reopen(s: &mut App, reading: &ListedReading, tx: &mut Tx) -> bool {
    let listed = Listed {
        pane: reading.pane,
        list: reading.list.clone(),
        row: reading.row.clone(),
    };
    open(s, reading.document.clone(), listed, tx);
    true
}

/// Shows the row after (`forward`) or before the one the reader on top
/// shows, among the rows of its list the reader can show, and picks it in
/// the list. At an end nothing changes. Returns whether the reader on top
/// was opened from a list.
pub(crate) fn step(s: &mut App, forward: bool, tx: &mut Tx) -> bool {
    let Some(listed) = on_top(s, tx) else {
        return false;
    };
    let next = steps(s, &listed, |steps| {
        let row = if forward { steps.next } else { steps.previous }?;
        Some((row.id.clone(), artifacts_list::reading(row)?))
    })
    .flatten();
    let Some((row, document)) = next else {
        return true;
    };
    let document = on_its_computer(s, &row, document);
    let listed = Listed { row, ..listed };
    let window = s.windows.id_of(tx.window_key());
    let mut next = Opened::new(s, window, document);
    next.return_to_pane = Some(listed.pane);
    pick(s, &listed, tx);
    next.listed = Some(listed);
    super::notes::keep_replies(s, window, super::notes::Closing::OnTop);
    if let Some(Dialog::Document(view)) = &mut *s.windows.get_mut(window).dialog {
        **view = next;
    }
    // An arrow button or the picture that had the keyboard went with the
    // row before; the reader itself keeps the keys working.
    crate::ui::focus(tx, SURFACE);
    tx.instant();
    true
}

/// ← and → while the reader itself, or its picture, holds the keyboard. A
/// picture larger than its frame takes them first, to move it.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Left | Key::Right) {
        return false;
    }
    if tx.focused() != Some(SURFACE) && !super::picture::has_focus(s, tx) {
        return false;
    }
    step(s, ev.key == Key::Right, tx)
}

/// The arrows and the count the reader's head shows while its list holds
/// another row it can show, with the room they take there.
pub(super) fn head(s: &App, view: &Opened) -> Option<(El, f32)> {
    let (count, first, last) = steps(s, view.listed.as_ref()?, |steps| {
        (
            steps.label(),
            steps.previous.is_none(),
            steps.next.is_none(),
        )
    })?;
    let width = ARROWS + line_width(&count, 12., 16., REGULAR);
    let arrow = |key: &'static str,
                 label: &'static str,
                 glyph: &'static rune::Icon,
                 forward: bool,
                 end: bool| {
        head_icon_button(s, key, label, glyph, end, move |s, tx| {
            step(s, forward, tx);
        })
    };
    let control = row()
        .gap(S2)
        .center_y()
        .child(arrow(
            "previous-file",
            rules::PREVIOUS_FILE,
            &icons::CHEVRON_LEFT,
            false,
            first,
        ))
        .child(
            frame_text(count, 12., 16., REGULAR, s.palette.ink_3)
                .key("document-place")
                .mx(4.),
        )
        .child(arrow(
            "next-file",
            rules::NEXT_FILE,
            &icons::CHEVRON_RIGHT,
            true,
            last,
        ));
    Some((control, width))
}

/// The foot's hint for the arrows, while they have somewhere to go.
pub(super) fn hint(s: &App, view: &Opened) -> Option<Hint> {
    steps(s, view.listed.as_ref()?, |_| ())?;
    Some((&["←", "→"], alfonso_core::panes::ask_dialog::OTHER_FILES))
}
