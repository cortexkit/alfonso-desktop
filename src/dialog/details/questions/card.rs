//! The card the level stands on. It is there all the time, laid out as the
//! number's row in Settings, and what follows a change opens under it, so
//! nothing moves under the pointer. What may be saved, and Save itself, are the
//! editor's.

use alfonso_core::panes::autonomy_level::{Change, Draft, Level};
use alfonso_core::panes::details_dialog::window as words;
use alfonso_core::wire::agent_configuration::Autonomy;
use rune::{El, Tx, col, row};

use super::super::draw::{line, wrap};
use super::super::{Opened, opened};
use super::{
    DESCRIPTION, DETAILS, INHERIT, INVALID, INVALID_NOTE, LABEL, LEVEL, ROW, bound_save,
    configurations, edit, from_settings, inherit, number_box, parts, settle_idle, shown, start,
    unset_words, writable,
};
use crate::state::{App, InWindow, WindowId};
use crate::ui::level::{self, Edit};
use crate::ui::scale::{DETAILS_CARD_PAD, S2, S8, S10, S12, S16, TEXT};

/// How wide the words beside the box get, as in Settings.
const WORDS_WIDTH: f32 = 440.;

/// The card, or nothing while the read doesn't support the number and no
/// editor is open. Typing, moving the slider or taking Settings' level only
/// stages the choice; Cancel and Save then come up at the card's lower edge,
/// so nothing above them moves.
pub(in crate::dialog::details) fn card_of(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    let editor = opened.questions.editor.as_ref();
    let saved = shown(s, opened.agent());
    let staged = editor.filter(|editor| editor.holds());
    if staged.is_none() && saved.is_none() {
        return None;
    }
    let p = &s.palette;
    let window = s.id();
    // A picture reads nothing, so it has no read to wait for; a press on it
    // still changes nothing.
    // The box that has the keyboard keeps it while a newer read is on its way:
    // as mere words it would lose it, and the next digit would go to the
    // window's own keys.
    let typing = editor.is_some_and(|editor| editor.field.focused);
    let changes = staged.is_some()
        || typing
        || writable(s, opened.agent()).is_some()
        || configurations::pictured(s);
    let drawn_for = editor.map(|editor| editor.number);
    let saved_level = match saved {
        Some(Autonomy::Override(level)) => Some(level),
        _ => None,
    };
    let at = match editor {
        Some(editor) => editor.preview.or(editor.anchor),
        None => saved_level,
    };
    let draft = editor.map_or(Draft::Untouched, |editor| editor.draft());
    let inheriting = draft.change() == Some(Change::Inherit)
        || (draft == Draft::Untouched && saved == Some(Autonomy::Inherited));
    let settings = if inheriting {
        Some(line(words::FROM_SETTINGS, TEXT.size, p.ink_3))
    } else {
        changes.then(|| {
            quiet(s, INHERIT, words::USE_SETTINGS, move |s, tx| {
                start(s, window);
                if let Some(number) = opened_number(s, window) {
                    inherit(s, window, number, tx);
                    settle_idle(s, window);
                }
            })
            .tab_index(tab)
        })
    };
    let followed = inheriting.then(|| from_settings(s, opened)).flatten();
    let unset = match followed {
        Some(level) => words::from_settings_at(level),
        None => unset_words(editor),
    };
    let painted = bound_save(s, opened, window);
    let number = number_box(s, opened, at, followed, changes, &painted, tab);
    let slider = level::control(
        s,
        LEVEL,
        LABEL,
        at,
        followed,
        &unset,
        changes,
        tab,
        move |s: &mut App, change, tx: &mut Tx| slide(s, window, drawn_for, change, tx),
    );
    let info = crate::ui::more_info::Info {
        id: "details-questions-about".into(),
        label: "About When you don’t answer a question",
        paragraphs: vec![DETAILS.into()],
    };
    let said = col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S2)
        .child(info.heading(s, super::super::window::cards::title(s, words::QUESTIONS)))
        .child(
            wrap(DESCRIPTION, TEXT.size, p.ink_3)
                .max_w(WORDS_WIDTH)
                .key(info.line_key()),
        )
        .children(super::invalid(&draft).then(|| {
            wrap(INVALID, TEXT.size, p.danger)
                .key(INVALID_NOTE)
                .role("status")
                .label(INVALID)
        }));
    let mut card = col()
        .key(ROW)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(DETAILS_CARD_PAD)
        .gap(S12)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S16)
                .center_y()
                .child(said)
                .child(
                    row()
                        .shrink_by(0.)
                        .gap(S10)
                        .center_y()
                        .children(settings)
                        .child(number),
                ),
        )
        .child(slider);
    if let Some(editor) = staged {
        let parts = parts(s, opened, editor, painted, tab);
        card = card.children(parts.notice).child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .justify_end()
                .child(parts.cancel)
                .child(parts.save),
        );
    }
    Some(card)
}

/// A button without a frame, for what stands beside a card's title.
fn quiet(
    s: &App,
    key: &'static str,
    words: &'static str,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    crate::ui::pressable(
        row()
            .key(key)
            .center_y()
            .shrink_by(0.)
            .role("button")
            .label(words)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(rune::Cursor::Pointer)
            .child(
                rune::text(words)
                    .font(TEXT)
                    .color(s.palette.link_ink)
                    .nowrap(),
            ),
        press,
    )
}

fn opened_number(s: &App, window: WindowId) -> Option<u64> {
    Some(opened(s, window)?.questions.editor.as_ref()?.number)
}

/// What the card's slider did, drawn while the editor numbered `drawn_for`
/// was open or none was. The first move opens one, also after the press itself
/// took the keyboard from the box, whose untouched editor went with it.
fn slide(s: &mut App, window: WindowId, drawn_for: Option<u64>, change: Edit, tx: &mut Tx) {
    let open = opened_number(s, window);
    let number = if open.is_none() && !matches!(change, Edit::Release(_) | Edit::Cancel) {
        start(s, window);
        opened_number(s, window)
    } else {
        open.filter(|number| drawn_for.is_none_or(|drawn_for| drawn_for == *number))
    };
    let Some(number) = number else {
        return;
    };
    // Until a number is chosen, the slider shows the one from Settings, so a
    // key goes on from there.
    match (change, followed_from(s, window)) {
        // At an end a key has nowhere to go, and chooses nothing.
        (Edit::Step { up, far }, Some(level)) if level.step(up, far) == level => {}
        (Edit::Step { up, far }, Some(level)) => {
            edit(s, window, number, Edit::Set(level.step(up, far)), tx);
        }
        (change, _) => edit(s, window, number, change, tx),
    }
    settle_idle(s, window);
}

/// The level from Settings that the slider shows in the window's open editor.
fn followed_from(s: &App, window: WindowId) -> Option<Level> {
    let opened = opened(s, window)?;
    let editor = opened.questions.editor.as_ref()?;
    editor.anchor.is_none().then(|| from_settings(s, opened))?
}
