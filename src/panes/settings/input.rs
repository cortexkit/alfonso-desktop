//! The Appearance page's Input section: what each key that sends from a
//! chat's message box does while a reply runs, and the microphone voice
//! input records from. Both are saved on this computer only.

use alfonso_core::input::{self as rules, SendKey};
use rune::{Cursor, El, col, row};

use super::{Edge, frame, heading, line};
use crate::menu::{Item, Opened};
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::scale::{CONTROL_LARGE, S4, S8, S10, S16, S24, SETTINGS_ROW_MIN};
use crate::ui::{MEDIUM, REGULAR};

/// The section's controls, in the order Tab visits them: one dropdown for
/// each sending key, then the microphone's.
pub(super) const CONTROLS: usize = SendKey::ALL.len() + 1;
/// The microphone's control, after the sending keys'.
pub(super) const MICROPHONE: usize = SendKey::ALL.len();

/// The key of the section's control number `at`.
pub(super) fn control_key(pane: u64, at: usize) -> String {
    format!("settings-input-{pane}-{at}")
}

/// The number of the section's control that has the keyboard, if one has.
pub(super) fn focused(pane: u64, focused: Option<&str>) -> Option<usize> {
    (0..CONTROLS).find(|at| focused == Some(control_key(pane, *at).as_str()))
}

/// The section under the page's look: a heading, what it is for, and one
/// row for each choice, each with its dropdown.
pub(super) fn section(s: &InWindow, pane: u64, width: f32) -> El {
    let p = &s.palette;
    let mac = s.panes.settings.input_mac;
    let keys = s.input.keys();
    let mut rows = col().w_full().min_w(0.).pt(S24);
    for (at, key) in SendKey::ALL.into_iter().enumerate() {
        let (label, value) = (key.label(mac), keys.of(key).name());
        let control = dropdown(s, pane, at, label, value, false, move |s, tx| {
            key_menu(s, pane, key).show(s, tx);
        });
        rows = rows.child(item(p, pane, at, label, key.about(mac), control, width));
    }
    let device = s
        .input
        .microphone
        .as_deref()
        .unwrap_or(rules::SYSTEM_DEFAULT);
    let control = dropdown(
        s,
        pane,
        MICROPHONE,
        rules::MICROPHONE_LABEL,
        device,
        true,
        move |s, tx| microphone_menu(s, pane).show(s, tx),
    );
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .pt(32.)
        .child(heading(rules::TITLE, p))
        .child(
            line(rules::CAPTION, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(rows.child(item(
            p,
            pane,
            MICROPHONE,
            rules::MICROPHONE_LABEL,
            rules::MICROPHONE_ABOUT,
            control,
            width,
        )))
}

/// One row of the section's card: the choice's name and what it is for,
/// and its dropdown at the end. Below 500 points the dropdown goes under
/// the words, as on the page's other cards. Its room and least height are
/// a setting's row's.
fn item(
    p: &Palette,
    pane: u64,
    at: usize,
    label: &str,
    about: &str,
    control: El,
    width: f32,
) -> El {
    let words = col()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .child(line(label, 14., MEDIUM, p.ink))
        .child(line(about, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere());
    let content = if width < 500. {
        col().gap(S8).child(words).child(control)
    } else {
        row().gap(S16).center_y().child(words).child(control)
    };
    let (across, down) = super::row_room(pane);
    frame(
        content
            .w_full()
            .min_w(0.)
            .min_h(SETTINGS_ROW_MIN)
            .px(across)
            .py(down)
            .fill(p.sheet),
        Edge::at(at, CONTROLS),
        p,
    )
}

/// The dropdown of control number `at`, showing `value`, that opens its
/// menu on a press or Return. The microphone's is `wide`, for a device's
/// name.
fn dropdown(
    s: &InWindow,
    pane: u64,
    at: usize,
    label: &str,
    value: &str,
    wide: bool,
    open: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> El {
    let p = &s.palette;
    let key = control_key(pane, at);
    let shown = s
        .windows
        .get(s.id())
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let face = row()
        .role("button")
        .label(format!("{label}, {value}"))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w(if wide { 240. } else { 150. })
        .min_w(0.)
        .shrink()
        .h(CONTROL_LARGE)
        .px(S10)
        .gap(S8)
        .center_y()
        .radius(8.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            line(value, 13., REGULAR, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(crate::ui::icon(&crate::icons::CHEVRON_DOWN, 14., p.ink_3).a11y_hidden());
    crate::menu::trigger(super::fields::activate(face, key, open), shown)
}

/// The menu of what `key` can do while a reply runs, opened on its current
/// choice, each choice with a line on what it does.
pub(super) fn key_menu(s: &App, pane: u64, key: SendKey) -> Opened {
    let mac = s.panes.settings.input_mac;
    let current = s.input.keys().of(key);
    let choices = key.choices();
    let items = choices
        .iter()
        .map(|&choice| {
            Item::action(choice.name(), move |s: &mut App, _| {
                s.pick_send_key(key, choice);
            })
        })
        .collect();
    let at = SendKey::ALL
        .iter()
        .position(|each| *each == key)
        .expect("every sending key has a row");
    Opened::new(control_key(pane, at), key.label(mac), items)
        .checked(choices.iter().position(|choice| *choice == current))
        .highlight_checked()
        .descriptions(
            choices
                .iter()
                .enumerate()
                .map(|(at, choice)| (at, choice.about(mac).to_owned()))
                .collect(),
        )
}

/// The microphone's menu: the system's default input, then each input
/// device the computer lists now. A device chosen before and not listed
/// now (unplugged, say) stays in the menu as the current choice.
pub(super) fn microphone_menu(s: &App, pane: u64) -> Opened {
    let saved = s.input.microphone.clone();
    let mut names = vec![None];
    names.extend((s.microphones)().into_iter().map(Some));
    if saved.is_some() && !names.contains(&saved) {
        names.push(saved.clone());
    }
    let checked = names.iter().position(|name| *name == saved);
    let items = names
        .into_iter()
        .map(|name| {
            let words = name
                .clone()
                .unwrap_or_else(|| rules::SYSTEM_DEFAULT.to_owned());
            Item::action(words, move |s: &mut App, _| s.pick_microphone(name))
        })
        .collect();
    Opened::new(
        control_key(pane, MICROPHONE),
        rules::MICROPHONE_LABEL,
        items,
    )
    .checked(checked)
    .highlight_checked()
}
