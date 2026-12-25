//! The page a server is set up on, for both types: which type it is, the field
//! a configuration is pasted in, and below them the fields of the type picked.
//! Those of a program draw in `stdio`, from the sections, cards and lines made
//! here. Everything narrows with the window: what doesn't fit beside another
//! part goes below it. Drawing reads only; every press goes back to `super`.

use alfonso_core::panes::catalog::add_server::dialog::{Field, Method};
use alfonso_core::panes::catalog::add_server::import::{Entry, Row, UNSUPPORTED};
use rune::{El, TextEdit, Tx, col, row, text};

use super::draw::{
    FIELD_HEIGHT, LABEL_COLUMN, body, boxed, button, foot, frame, input, note, plain,
    primary_action, problem, status, strong, words,
};
use super::{Opened, keys};
use crate::dialog::Frame;
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::choice_card::{Card, Mark, choice_card};
use crate::ui::scale::{BODY, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S8, S10, S12, S24, TEXT};
use crate::ui::{action, icon};

/// How wide the page stands.
const WIDTH: f32 = 640.;
/// The least a type's card and the paste field stand before what is beside
/// them goes below.
const CARD_LEAST: f32 = 240.;
/// The same of a field beside its label.
const FIELD_LEAST: f32 = 220.;
/// How big the arrow stands on a server to pick.
const ENTRY_ICON: f32 = 16.;

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let program = opened.program();
    let page = body()
        .gap(S24)
        .child(types(s, program))
        .child(paste(s, opened));
    let (page, ready) = if program {
        let page = page.children(super::stdio::sections(s, opened));
        (page, !opened.stdio.waits())
    } else {
        let page = page.child(address(s, opened)).child(sign_in(s, opened));
        (page, true)
    };
    frame(
        s,
        words::TITLE.into(),
        WIDTH,
        page,
        foot(
            s,
            false,
            (keys::CANCEL, words::CANCEL),
            Some(primary_action(
                s,
                keys::CONTINUE,
                words::CONTINUE,
                ready,
                super::go_on,
            )),
        ),
    )
}

/// One part of the page under its heading, with the sentence below that when
/// it has one.
pub(super) fn section(s: &App, title: &str, about: Option<&str>) -> El {
    col()
        .key(format!("add-server-section-{title}"))
        .role("group")
        .label(title.to_owned())
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S2)
                .child(strong(s, title))
                .children(about.map(|words| note(s, words))),
        )
}

/// Rows in a frame, a hairline between each two.
pub(super) fn card(s: &App, rows: Vec<El>) -> El {
    let p = &s.palette;
    let last = rows.len().saturating_sub(1);
    col()
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .border(1., p.rule)
        .border_layout()
        .children(rows.into_iter().enumerate().map(|(at, one)| {
            let below = if at < last { 1. } else { 0. };
            row()
                .w_full()
                .min_w(0.)
                .px(S12)
                .py(S10)
                .border_sides([0., 0., below, 0.], p.rule)
                .border_layout()
                .child(one)
        }))
}

/// `control` with its label before it, or above it where both don't fit on
/// one line. What stands `under` the control lines up with it.
pub(super) fn line(s: &App, label: &str, control: El, under: impl IntoIterator<Item = El>) -> El {
    line_of(s, label, LABEL_COLUMN, FIELD_LEAST, control, under)
}

/// The same with a label's column `column` wide, and at least `least` for the
/// control beside it.
pub(super) fn line_of(
    s: &App,
    label: &str,
    column: f32,
    least: f32,
    control: El,
    under: impl IntoIterator<Item = El>,
) -> El {
    row()
        .key(format!("add-server-line-{label}"))
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S8)
        .items_start()
        .child(
            row()
                .w(column)
                .min_w(0.)
                .min_h(FIELD_HEIGHT)
                .center_y()
                .a11y_hidden()
                .child(
                    text(label.to_owned())
                        .font(BODY)
                        .color(s.palette.ink_2)
                        .min_w(0.)
                        .shrink()
                        .wrap(),
                ),
        )
        .child(
            col()
                .min_w(least)
                .grow(1.)
                .gap(S4)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .min_h(FIELD_HEIGHT)
                        .center_y()
                        .gap(S8)
                        .child(control),
                )
                .children(under),
        )
}

/// stdio and HTTP, one of them picked.
fn types(s: &App, program: bool) -> El {
    let one = |key: &'static str, label: &'static str, about: &str, to_program: bool| {
        let picked = program == to_program;
        col().min_w(CARD_LEAST).grow(1.).child(choice_card(
            s,
            Card {
                key: key.to_owned(),
                label,
                detail: &[about.to_owned()],
                mark: Mark::Radio(picked),
                current: picked,
                aside: None,
                note: None,
                danger: false,
            },
            move |s: &mut App, tx: &mut Tx| super::choose_type(s, to_program, tx),
        ))
    };
    section(s, words::TYPE, None).child(
        row()
            .key("add-server-types")
            .role("radiogroup")
            .label(words::TYPE)
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .gap(S8)
            .on_key(super::type_key)
            .child(one(keys::STDIO, words::STDIO, words::STDIO_NOTE, true))
            .child(one(keys::HTTP, words::HTTP, words::HTTP_NOTE, false)),
    )
}

/// The field a configuration is pasted in, Open file… beside it, and what the
/// last paste or file came to.
fn paste(s: &InWindow, opened: &Opened) -> El {
    let window = s.id();
    let p = &s.palette;
    let field = input(
        s,
        &opened.paste,
        keys::PASTE.to_owned(),
        words::PASTE,
        false,
        move |s| super::held_mut(s, window).map(|opened| &mut opened.paste),
        move |s, _| super::paste_typed(s, window),
    )
    .placeholder(words::PASTE, p.ink_4)
    .on_input_paste(
        move |s: &mut App, content: &rune::ClipboardContent, _: &mut Tx| {
            super::pasted(s, window, content.text())
        },
    );
    let import = &opened.import;
    let rows = import.rows();
    section(s, words::FILL_IN, None)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .gap(S8)
                .center_y()
                .child(row().min_w(CARD_LEAST).grow(1.).child(boxed(s, field)))
                .child(button(
                    s,
                    keys::OPEN_FILE,
                    words::OPEN_FILE,
                    action::Size::Compact,
                    true,
                    super::open_file,
                )),
        )
        .children(import.problem().map(|words| problem(s, words)))
        .children(import.filled().map(|words| status(s, &words)))
        .children((!rows.is_empty()).then(|| entries(s, rows)))
}

/// The servers of a pasted configuration, to pick one. One that can't be
/// installed says so, quoting nothing it holds.
fn entries(s: &App, rows: &[Row]) -> El {
    let one = |(index, entry): (usize, &Row)| {
        let label = entry.label(index).words();
        let takes = entry.takes();
        let detail = match (&entry.entry, &entry.program) {
            (Entry::Http(http), _) => plain(s, &http.url),
            (_, Some(program)) => plain(s, &program.command),
            _ => note(s, UNSUPPORTED),
        };
        let p = &s.palette;
        let title = strong(s, &label);
        let line = row()
            .key(keys::entry(index))
            .role("button")
            .label(label)
            .focusable(takes)
            .disabled(!takes)
            .cursor(crate::ui::hand_if(takes))
            .w_full()
            .min_w(0.)
            .px(S8)
            .py(S4)
            .gap(S8)
            .center_y()
            .radius(RADIUS_CONTROL)
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(S2)
                    .child(if takes { title } else { title.color(p.ink_3) })
                    .child(detail.font(TEXT).color(p.ink_2)),
            )
            .children(
                takes.then(|| icon(&icons::CHEVRON_RIGHT, ENTRY_ICON, p.ink_3).a11y_hidden()),
            );
        if takes {
            crate::ui::pressable(line.hover(p.sheet_2), move |s: &mut App, tx: &mut Tx| {
                super::choose_entry(s, index, tx)
            })
        } else {
            line
        }
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(status(s, words::CHOOSE_ENTRY))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .padding(S4)
                .gap(S2)
                .radius(RADIUS_CARD)
                .border(1., s.palette.rule)
                .border_layout()
                .children(rows.iter().enumerate().map(one)),
        )
}

/// A field of a server at an address on its line, with what is wrong with it
/// once it says so.
fn field(
    s: &App,
    opened: &Opened,
    which: Field,
    window: WindowId,
    of: fn(&mut Opened) -> &mut TextEdit,
) -> El {
    let (edit, key, label, faint, edited): (_, _, _, _, fn(&mut App, WindowId)) = match which {
        Field::Url => (
            &opened.url,
            keys::URL,
            words::ADDRESS,
            Some(words::URL_EXAMPLE),
            super::url_edited,
        ),
        Field::Name => (
            &opened.name,
            keys::NAME,
            words::PROGRAM_NAME,
            None,
            super::name_edited,
        ),
        Field::Header => (
            &opened.header,
            keys::HEADER,
            words::HEADER,
            None,
            super::header_edited,
        ),
        Field::Key => (
            &opened.key,
            keys::KEY,
            words::KEY_FIELD,
            None,
            super::key_edited,
        ),
    };
    let editor = input(
        s,
        edit,
        key.to_owned(),
        label,
        which == Field::Key,
        move |s| super::held_mut(s, window).map(of),
        move |s, _| edited(s, window),
    )
    .chain_on_focus_change(move |s: &mut App, on, _: &mut Tx| {
        if !on {
            super::field_left(s, window, key);
        }
    });
    let editor = match faint {
        Some(words) => editor.placeholder(words, s.palette.ink_4),
        None => editor,
    };
    let said = opened
        .core
        .problem(which)
        .filter(|_| opened.seen.says(key, edit.text.is_empty()))
        .map(|words| problem(s, words));
    line(s, label, boxed(s, editor), said)
}

/// Where the server is, and its name.
fn address(s: &InWindow, opened: &Opened) -> El {
    let window = s.id();
    section(s, words::SERVER, None).child(card(
        s,
        vec![
            field(s, opened, Field::Url, window, |opened| &mut opened.url),
            field(s, opened, Field::Name, window, |opened| &mut opened.name),
        ],
    ))
}

/// How the server is signed in to, with the header's name and key under the
/// way that needs them.
fn sign_in(s: &InWindow, opened: &Opened) -> El {
    let window = s.id();
    let method = opened.core.method();
    let way = |which: Method, label: &'static str, about: &str| {
        let key = super::WAYS
            .iter()
            .find_map(|(key, way)| (*way == which).then_some(*key))
            .unwrap_or(keys::BROWSER);
        choice_card(
            s,
            Card {
                key: key.to_owned(),
                label,
                detail: &[about.to_owned()],
                mark: Mark::Radio(method == which),
                current: method == which,
                aside: None,
                note: None,
                danger: false,
            },
            move |s: &mut App, tx: &mut Tx| super::choose_method(s, which, tx),
        )
    };
    let key = (method == Method::Key).then(|| {
        card(
            s,
            vec![
                field(s, opened, Field::Header, window, |opened| {
                    &mut opened.header
                }),
                field(s, opened, Field::Key, window, |opened| &mut opened.key),
            ],
        )
    });
    section(s, words::SIGN_IN_ROW, None).child(
        col()
            .key("add-server-ways")
            .role("radiogroup")
            .label(words::SIGN_IN_ROW)
            .w_full()
            .min_w(0.)
            .gap(S8)
            .on_key(super::way_key)
            .child(way(Method::Browser, words::BROWSER, words::BROWSER_NOTE))
            .child(way(Method::Key, words::KEY, words::KEY_NOTE))
            .children(key)
            .child(way(Method::Anonymous, words::NONE, words::NONE_NOTE)),
    )
}
