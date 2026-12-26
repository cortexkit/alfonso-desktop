//! The sheet that changes the three personas a computer offers for new quick
//! sessions, opened by Change personas… in the form that starts one.
//!
//! It shows a draft of the three, each with what it is for and, once the
//! draft differs, which saved one it replaces. Restore starters puts the
//! three starters in the draft, Save stores exactly the three shown, and
//! Cancel, the cross and Escape close the sheet and store nothing; a save
//! already sent goes on. What the draft holds, when Save may be pressed and
//! what became of a press is [`crate::source::quick_sessions::saves`]'s to
//! say.
//!
//! Replace… on a persona shows the list of what can stand in its place, in
//! the same sheet ([`super::quick_replace`]).

use rune::{Color, Cursor, El, TextStyle, Tx, col, row, text};

use super::quick_form::{READING_PERSONAS, again_button, on, subject};
use super::quick_replace;
use crate::chat::quick_deleted::notice;
use crate::dialog::{self, Chrome, Ground, Surface};
use crate::icons;
use crate::palette::Palette;
use crate::source::quick_sessions::saves::{self, Line, Problem, Row, SAVE, Sheet, replace};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{ACTION_LABEL, ACTION_ROW_INSET, BODY, RADIUS_CONTROL, S2, S10, TEXT};
use crate::ui::{REGULAR, SEMIBOLD};

/// The sheet's own keys; its Save's is [`SAVE`].
pub(crate) const RESTORE: &str = "quick-personas-restore";
pub(crate) const CANCEL: &str = "quick-personas-cancel";
pub(crate) const LINE: &str = "quick-personas-line";
pub(crate) const AGAIN: &str = "quick-personas-again";

/// The keys of the persona at `at` of the three, of what it is for and of
/// its Replace….
pub(crate) fn row_key(at: usize) -> String {
    format!("quick-personas-row-{at}")
}
pub(crate) fn about_key(at: usize) -> String {
    format!("quick-personas-about-{at}")
}
pub(crate) fn replace_key(at: usize) -> String {
    format!("quick-personas-replace-{at}")
}

/// What the sheet says.
pub(crate) const SHEET: &str = "Change personas";
pub(crate) const EXPLAINS: &str = "Choose the three personas to offer for new quick sessions. Existing chats keep their original persona.";
pub(crate) const REPLACE_WORDS: &str = "Replace\u{2026}";
pub(crate) const RESTORE_WORDS: &str = "Restore starters";
pub(crate) const CANCEL_WORDS: &str = "Cancel";
pub(crate) const SAVE_WORDS: &str = "Save";
pub(crate) const SAVING_WORDS: &str = "Saving\u{2026}";
pub(crate) const SAME: &str = "Choose three different personas.";
const CLOSE_WORDS: &str = "Close";

/// The sheet's measures: its width; its head's room and title; the room in its
/// body, and each persona's lines and button; and its foot. A hairline around the
/// sheet that takes a point at each edge, which the outer room holds here.
pub(super) const WIDTH: f32 = 534.;
const HEAD_X: f32 = 20.;
const HEAD_HEIGHT: f32 = 52.;
const TITLE_SIZE: f32 = 14.;
const TITLE: TextStyle = TextStyle::new(TITLE_SIZE, SEMIBOLD).lh(TITLE_LINE);
const TITLE_LINE: f32 = 20.;
/// The cross stands in a button wider than it, whose edge is this near the
/// sheet's.
const CROSS_ROOM: f32 = 14.;
pub(super) const BODY_X: f32 = 22.;
pub(super) const BODY_Y: f32 = 16.;
const EXPLAINS_STYLE: TextStyle = BODY.lh(EXPLAINS_LINE);
const EXPLAINS_LINE: f32 = 19.;
const EXPLAINS_BELOW: f32 = 11.;
const ROW_GAP: f32 = 14.;
const ROW_Y: f32 = 12.;
const NAME_SIZE: f32 = 13.;
const NAME: TextStyle = TextStyle::new(NAME_SIZE, SEMIBOLD).lh(NAME_LINE);
const NAME_LINE: f32 = 18.7;
/// Which saved persona a changed one replaces, beside its name.
const REPLACES_SIZE: f32 = 11.;
const REPLACES: TextStyle = TextStyle::new(REPLACES_SIZE, REGULAR).lh(NAME_LINE);
const REPLACES_BEFORE: f32 = 9.;
const ABOUT: TextStyle = TEXT.lh(ABOUT_LINE);
const ABOUT_LINE: f32 = 17.;
const ABOUT_ABOVE: f32 = 3.;
const REPLACE_WIDTH: f32 = 82.4;
const FOOT_X: f32 = 19.;
const FOOT_TOP: f32 = 13.;
const FOOT_BOTTOM: f32 = 14.;
const RESTORE_HEIGHT: f32 = 28.;
/// The foot's buttons, each wider only if its words need it.
const CANCEL_WIDTH: f32 = 63.;
const SAVE_WIDTH: f32 = 52.5;
/// How much of Save shows while it takes no press.
const SAVE_DIM: f32 = 0.45;

/// The sheet over window `s`: the three, or the list of what can stand in
/// place of one of them.
pub(crate) fn draw(s: &InWindow, sheet: &Sheet) -> Surface {
    if let Some(at) = sheet.replacing() {
        return quick_replace::draw(s, sheet, at);
    }
    let p = &s.palette;
    let place = on(s, &sheet.owner);
    let body = col()
        .w_full()
        .min_w(0.)
        .px(BODY_X)
        .py(BODY_Y)
        .child(
            text(EXPLAINS)
                .font(EXPLAINS_STYLE)
                .color(p.ink_2)
                .wrap()
                .w_full()
                .min_w(0.)
                .mb(EXPLAINS_BELOW),
        )
        .children(
            sheet
                .rows()
                .iter()
                .enumerate()
                .map(|(at, row)| persona(p, at, row, &place, sheet.editable())),
        )
        .children(line(s, sheet, &place));
    Surface {
        width: WIDTH,
        label: SHEET.to_owned(),
        ground: Ground::Flat(p.raised),
        chrome: Chrome {
            padding: 0.,
            scroll: true,
            focus_surface: true,
        },
        body: col()
            .w_full()
            .child(head(s, SHEET))
            .child(body)
            .child(foot(s, sheet)),
    }
}

/// The sheet's head: its title `words` and the cross, which closes it whole.
pub(super) fn head(s: &InWindow, words: &str) -> El {
    let p = &s.palette;
    row()
        .key(dialog::HEAD)
        .w_full()
        .h(HEAD_HEIGHT)
        .pl(HEAD_X)
        .pr(CROSS_ROOM)
        .gap(S10)
        .center_y()
        .justify_between()
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .child(
            text(words)
                .font(TITLE)
                .color(p.ink)
                .role("heading")
                .label(words)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(dialog::head_icon_button(
            s,
            dialog::CLOSE_BUTTON,
            CLOSE_WORDS,
            &icons::X,
            false,
            dialog::close_pressed,
        ))
}

/// The persona at `at` of the three, on the computer a sentence names
/// `place`: its name, which saved one it replaces, what it is for or why the
/// person has to choose there again, and Replace…, which takes a press while
/// the draft can be changed (`on`).
fn persona(p: &Palette, at: usize, shown: &Row, place: &str, on: bool) -> El {
    let (about, ink) = match (&shown.changed_to, shown.problem) {
        (Some(to), _) => (changed_words(to), p.ask_ink),
        (None, Some(problem)) => (problem_words(problem, place), p.ask_ink),
        (None, None) => (shown.about.clone(), p.ink_3),
    };
    let replaces = shown.replaces.as_ref().map(|replaced| {
        text(replaces_words(replaced))
            .font(REPLACES)
            .color(p.hues.magenta.color())
            .min_w(0.)
            .shrink()
            .truncate()
    });
    let replace = action::button(p, REPLACE_WORDS, Weight::Plain, Size::Form, on)
        .key(replace_key(at))
        .label(format!("Replace {}\u{2026}", shown.title))
        .w(REPLACE_WIDTH)
        .px(S10);
    let replace = if on {
        replace
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| replace::open_list(s, at, tx))
    } else {
        replace
    };
    Entry {
        key: row_key(at),
        about_key: about_key(at),
        title: &shown.title,
        beside: replaces,
        about,
        ink,
        button: replace,
    }
    .draw(p)
}

/// One persona's lines in the sheet and its button, set off by a rule from
/// what is above it.
pub(super) struct Entry<'a> {
    pub(super) key: String,
    pub(super) about_key: String,
    pub(super) title: &'a str,
    /// What stands beside its name.
    pub(super) beside: Option<El>,
    /// The words under its name, and their colour.
    pub(super) about: String,
    pub(super) ink: Color,
    pub(super) button: El,
}

impl Entry<'_> {
    pub(super) fn draw(self, p: &Palette) -> El {
        let name = row()
            .w_full()
            .min_w(0.)
            .gap(REPLACES_BEFORE)
            .center_y()
            .child(
                text(self.title.to_owned())
                    .font(NAME)
                    .color(p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .children(self.beside);
        let about = text(self.about)
            .key(self.about_key)
            .font(ABOUT)
            .color(self.ink)
            .wrap()
            .w_full()
            .min_w(0.)
            .mt(ABOUT_ABOVE);
        row()
            .key(self.key)
            .w_full()
            .min_w(0.)
            .py(ROW_Y)
            .gap(ROW_GAP)
            .center_y()
            .border_sides([1., 0., 0., 0.], p.rule)
            .border_layout()
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .w(0.)
                    .min_w(0.)
                    .child(name)
                    .child(about),
            )
            .child(self.button)
    }
}

pub(crate) fn replaces_words(replaced: &str) -> String {
    format!("Replaces {replaced}")
}

/// What a position says where the persona titled `to` was saved from
/// elsewhere while the person was in the persona editor.
pub(crate) fn changed_words(to: &str) -> String {
    format!("Changed elsewhere to {to}. Replace it.")
}

pub(crate) fn problem_words(problem: Problem, place: &str) -> String {
    match problem {
        Problem::Missing => format!("Not installed on {place}. Replace it."),
        Problem::Unfit => {
            format!("Can\u{2019}t be used in a quick session on {place}. Replace it.")
        }
    }
}

/// What the sheet says in `line` of the computer a sentence names `place`,
/// and `subject` where it starts one.
pub(crate) fn line_words(line: &Line, place: &str, subject: &str) -> String {
    match line {
        Line::Away => format!("{subject} can\u{2019}t be reached."),
        Line::Reading => READING_PERSONAS.to_owned(),
        Line::Unread => format!("Couldn\u{2019}t read the personas on {place}."),
        Line::UnconfirmedReading => {
            format!("{subject} didn\u{2019}t confirm the change. Reading its personas\u{2026}")
        }
        Line::Unconfirmed => {
            format!("{subject} didn\u{2019}t confirm the change. These are its three personas now.")
        }
        Line::UnconfirmedUnread => format!(
            "{subject} didn\u{2019}t confirm the change, and its personas couldn\u{2019}t be read."
        ),
        Line::Elsewhere => format!("Another window is changing the personas on {place}."),
        Line::Same => SAME.to_owned(),
        Line::NotSent => {
            format!("The change didn\u{2019}t reach {place}. Nothing was saved.")
        }
        Line::RefusedOne { persona, problem } => {
            let why = match problem {
                Problem::Missing => "isn\u{2019}t installed on",
                Problem::Unfit => "can\u{2019}t be used in a quick session on",
            };
            format!("{persona} {why} {place}. Replace it and save again.")
        }
        Line::Refused(said) => {
            let refused = format!("{subject} didn\u{2019}t take these three personas.");
            match said {
                Some(said) => format!("{refused} {said}"),
                None => refused,
            }
        }
    }
}

/// The one line under the three, if the sheet has anything to say there, with
/// Check again where a read of the personas failed. That only reads.
pub(super) fn line(s: &InWindow, sheet: &Sheet, place: &str) -> Option<El> {
    let p = &s.palette;
    let line = sheet.line()?;
    let words = line_words(line, place, &subject(s, &sheet.owner));
    let again = matches!(line, Line::Unread | Line::UnconfirmedUnread).then(|| {
        again_button(p, true)
            .key(AGAIN)
            .press_on_return()
            .on_press(|s: &mut App, tx: &mut Tx| {
                saves::read_again(s, tx);
                // The button goes while the personas are read, so the sheet
                // itself holds the keyboard meanwhile.
                crate::ui::focus(tx, dialog::SURFACE);
                tx.instant();
            })
    });
    Some(
        notice(p, words)
            .key(LINE)
            .gap(S10)
            .center_y()
            .children(again),
    )
}

/// Restore starters, which only changes the draft, Cancel, which closes the
/// sheet, and Save.
fn foot(s: &InWindow, sheet: &Sheet) -> El {
    let p = &s.palette;
    let restores = sheet.editable();
    let restore = row()
        .key(RESTORE)
        .role("button")
        .label(RESTORE_WORDS)
        .h(RESTORE_HEIGHT)
        .center_y()
        .radius(RADIUS_CONTROL)
        .focusable(restores)
        .keyboard_focus_only()
        .disabled(!restores)
        .cursor(crate::ui::hand_if(restores))
        .press_on_return()
        .child(
            text(RESTORE_WORDS)
                .font(BODY)
                .color(if restores { p.ink_2 } else { p.faint_words() })
                .a11y_hidden(),
        );
    let restore = if restores {
        restore.on_press(saves::restore_starters)
    } else {
        restore
    };
    let cancel = button(p, CANCEL_WORDS, Weight::Plain, CANCEL_WIDTH)
        .key(CANCEL)
        .on_press(dialog::close_pressed);
    let words = if sheet.saving() {
        SAVING_WORDS
    } else {
        SAVE_WORDS
    };
    let review = sheet.review();
    // Dimmed rather than greyed as the app's other main buttons are.
    let save = button(p, words, Weight::Primary, SAVE_WIDTH).key(SAVE);
    let save = match review {
        Some(review) => save.on_press(move |s: &mut App, tx: &mut Tx| {
            if saves::press(s, review, tx) {
                // Save takes no press until the answer comes, so the sheet
                // itself holds the keyboard meanwhile.
                crate::ui::focus(tx, dialog::SURFACE);
            }
        }),
        None => save
            .focusable(false)
            .disabled(true)
            .cursor(Cursor::Default)
            .hover_fill(p.main_fill)
            .press_fill(p.main_fill)
            .opacity(SAVE_DIM),
    };
    foot_row(p)
        .child(restore)
        .child(rune::el().grow(1.).min_w(S2))
        .child(cancel)
        .child(
            // A button drawn for another review is another element, so a
            // press begun on one never ends on the other.
            row()
                .key(format!("quick-personas-review-{review:?}"))
                .child(save),
        )
}

/// The row at the sheet's foot its buttons stand in.
pub(super) fn foot_row(p: &Palette) -> El {
    row()
        .key(dialog::FOOT)
        .w_full()
        .px(FOOT_X)
        .pt(FOOT_TOP)
        .pb(FOOT_BOTTOM)
        .gap(S10)
        .center_y()
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
}

/// A button of the sheet, at least `least` wide and wider only if its words
/// need it.
pub(super) fn button(p: &Palette, words: &str, weight: Weight, least: f32) -> El {
    let wide = rune::text::measure(words, &[], ACTION_LABEL, None).0.ceil();
    action::button(p, words, weight, Size::Form, true)
        .w(least.max(wide + 2. * ACTION_ROW_INSET + 2.))
        .px(ACTION_ROW_INSET)
        .press_on_return()
}
