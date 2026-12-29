//! Template inputs…: the groups of what a template may read, as the last
//! preview served them for the template kind it previewed, each with what
//! it holds. It is the same list Insert value and Insert condition offer.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_template::condition::TEMPLATE_INPUTS_TITLE;
use alfonso_core::panes::persona_template::vocabulary::{
    DONE, INPUTS_INTRO, INPUTS_NOTE, NOT_READ, group_words,
};
use rune::{ScrollSpec, TextStyle, col, el, row};

use super::{
    BUTTON_MAX, Form, Opened as Dialog, cover, editor_on_top, editor_under, scene_editor, words,
};
use crate::dialog::persona_editor::Step;
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::{REGULAR, SEMIBOLD};

/// The dialog's width: 886 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
const WIDTH: f32 = 934.;
/// The body's height and insets.
const BODY_HEIGHT: f32 = 482.;
const INSET: f32 = 22.;
const BODY_ABOVE: f32 = 17.5;
const INTRO_SIZE: f32 = 13.;
const INTRO: TextStyle = TextStyle::new(INTRO_SIZE, REGULAR).lh(17.);
/// The rows: the room above the first, a row's height, the room above its
/// words, and the width of the group's title.
const ROWS_ABOVE: f32 = 7.5;
const ROW_HEIGHT: f32 = 27.;
const ROW_WORDS_ABOVE: f32 = 9.8;
const TITLE_WIDTH: f32 = 169.;
const ROW_SIZE: f32 = 12.5;
const ROW: TextStyle = TextStyle::new(ROW_SIZE, REGULAR).lh(16.);
const ROW_TITLE_SIZE: f32 = 12.5;
const ROW_TITLE: TextStyle = TextStyle::new(ROW_TITLE_SIZE, SEMIBOLD).lh(16.);
const NOTE_SIZE: f32 = 12.;
const NOTE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(16.);

/// The dialog as it is open: for which opening of the editor.
pub(in crate::dialog) struct Opened {
    token: OpeningToken,
}

fn key(token: OpeningToken, control: &str) -> String {
    format!("persona-inputs-{}-{control}", token.0)
}

/// Opens the list of template inputs over the editor of opening `token`
/// in window `window`, when that editor is on top. Closing it gives the
/// keyboard back to `back`.
pub(crate) fn open(s: &mut App, window: WindowId, token: OpeningToken, back: String) {
    if editor_on_top(s, window, token).is_none() {
        return;
    }
    let step = Step::new(TEMPLATE_INPUTS_TITLE, WIDTH);
    cover(
        s,
        window,
        token,
        Dialog::with(step, Form::Inputs(Opened { token })),
        back,
    );
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let token = opened.token;
    let served = editor_under(s, token).and_then(|editor| editor.served.as_ref());
    let body = col()
        .key(key(token, "list"))
        .w_full()
        .min_w(0.)
        .h(BODY_HEIGHT)
        .px(INSET)
        .pt(BODY_ABOVE);
    let body = match served {
        None => body.child(words(NOT_READ, INTRO, p.ink_3).min_w(0.).shrink().wrap()),
        Some(served) => {
            let rows = served.groups().into_iter().map(|group| {
                let said = group_words(served, &group);
                col()
                    .w_full()
                    .min_w(0.)
                    .child(el().w_full().h(1.).fill(p.rule))
                    .child(
                        row()
                            .w_full()
                            .min_w(0.)
                            .min_h(ROW_HEIGHT)
                            .items_start()
                            .pt(ROW_WORDS_ABOVE)
                            .role("group")
                            .label(format!("{}, {said}", group.title))
                            .child(
                                row().w(TITLE_WIDTH).child(
                                    words(group.title.clone(), ROW_TITLE, p.ink)
                                        .min_w(0.)
                                        .shrink()
                                        .truncate()
                                        .a11y_hidden(),
                                ),
                            )
                            .child(
                                words(said, ROW, p.ink)
                                    .min_w(0.)
                                    .shrink()
                                    .wrap()
                                    .a11y_hidden(),
                            ),
                    )
            });
            body.child(
                words(INPUTS_INTRO, INTRO, p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            )
            .child(
                col()
                    .key(key(token, "groups"))
                    .w_full()
                    .min_w(0.)
                    .grow(1.)
                    .pt(ROWS_ABOVE)
                    .scroll(ScrollSpec::default())
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .focus_visible_within_ring(2., 0., p.control_ring)
                    .role("list")
                    .label(TEMPLATE_INPUTS_TITLE)
                    .children(rows),
            )
            .child(words(INPUTS_NOTE, NOTE, p.ink_3).min_w(0.).shrink().wrap())
        }
    };
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(done_button(s, token));
    Frame {
        width: WIDTH,
        label: TEMPLATE_INPUTS_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, TEMPLATE_INPUTS_TITLE),
        body,
        foot,
    }
}

/// Done: closes the list.
fn done_button(s: &InWindow, token: OpeningToken) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, DONE, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, DONE, Weight::Plain, Size::Form, true)
                .key(key(token, "done"))
                .tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    )
}

/// Template inputs open over the editor.
pub(crate) fn vocabulary_scene(s: &mut App) {
    let window = s.windows.first_id();
    if let Some(token) = scene_editor(s).map(|editor| editor.token()) {
        open(s, window, token, String::new());
    }
}

#[cfg(test)]
pub(super) fn open_as_drawn(s: &mut App, window: WindowId, token: OpeningToken) {
    open(s, window, token, String::new());
}

#[cfg(test)]
impl Opened {
    pub(super) fn token(&self) -> OpeningToken {
        self.token
    }
}
