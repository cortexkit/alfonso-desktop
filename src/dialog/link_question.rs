//! The question before a link opens whose words name another site than the one
//! it leads to. It shows both names and the whole address, and only its button
//! opens the link. It stands over whatever the link was in, which has the
//! window and the keyboard back once it closes.

use alfonso_core::link_text::{CANCEL as CANCEL_WORDS, Misled};
use rune::{Color, El, TextStyle, Tx, col, text};

use super::{Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::state::{App, InWindow};
use crate::ui::scale::{BODY, QUESTION, S8, S16};

pub(crate) const OPEN: &str = "link-question-open";
pub(crate) const CANCEL: &str = "link-question-cancel";

type Go = Box<dyn FnOnce(&mut App, &mut Tx)>;

pub struct Opened {
    misled: Misled,
    /// Opens the link, as a press on it would have.
    go: Go,
}

/// Asks whether to open the link that `misled` tells of; `go` opens it.
pub(crate) fn ask(
    s: &mut App,
    misled: Misled,
    go: impl FnOnce(&mut App, &mut Tx) + 'static,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    let back = tx.focused().map(str::to_owned);
    let go = Box::new(go);
    s.cover_with_reader(
        window,
        Dialog::LinkQuestion(Box::new(Opened { misled, go })),
        back,
    );
    // The keyboard starts on the question itself, so that a Return on its way
    // to something else opens nothing.
    crate::ui::focus_when_shown(tx, super::SURFACE);
    tx.instant();
}

/// The button's press: the question goes, and the link opens.
fn open(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if !matches!(
        &*s.windows.get(window).dialog,
        Some(Dialog::LinkQuestion(_))
    ) {
        return;
    }
    let Some(Dialog::LinkQuestion(asked)) = s.windows.get_mut(window).dialog.take() else {
        return;
    };
    // With nothing on top, closing brings back what was covered.
    s.close_dialog(window);
    tx.instant();
    (asked.go)(s, tx);
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let question = opened.misled.question();
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.actions = vec![
        super::form_button(s, CANCEL, CANCEL_WORDS, Weight::Plain, |s, tx| {
            s.close_dialog(tx.window_key());
            tx.instant();
        }),
        foot_action(s, OPEN, &opened.misled.open(), Weight::Plain).bind(|button| {
            button
                .cursor(rune::Cursor::Pointer)
                .focusable(true)
                .tab_index(super::BODY_TAB)
                .press_on_return()
                .on_press(open)
        }),
    ];
    Frame {
        width: 460.,
        label: question.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, "Open this link?"),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S8)
            .child(words(&question, BODY, p.ink))
            .child(words(opened.misled.address(), QUESTION, p.ink_2)),
        foot,
    }
}

fn words(words: &str, style: TextStyle, ink: Color) -> El {
    text(words.to_owned())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

/// The question over what a picture shows. Its button opens nothing.
pub(crate) fn picture(s: &mut App, misled: Misled) {
    if s.sample() {
        let go = Box::new(|_: &mut App, _: &mut Tx| {});
        let opened = Dialog::LinkQuestion(Box::new(Opened { misled, go }));
        s.open_dialog(s.windows.first_id(), opened);
    }
}
