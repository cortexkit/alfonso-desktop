//! What the person reads before a new sign-in the vault warns about, such as
//! one with a plan its provider doesn't allow in other apps: the vault's own
//! sentence, the provider's rules, and the choice between an API key and
//! signing in anyway. The provider's page opens only after the second.

use alfonso_core::gate::Press;
use alfonso_core::sign_ins::links::PageLink;
use alfonso_core::sign_ins::state::Effect;
use alfonso_core::sign_ins::words;
use alfonso_core::wire::login::{ProviderMode, Rules, Warning};
use rune::{El, TextEdit, Tx, col, row, text};

use super::super::actions;
use super::super::list::command;
use super::{
    BACK, Drawn, Pick, Picker, SEARCH, body, entry, foot_action, go_on, primary_button, selected,
    step_frame,
};
use crate::dialog::{FootAction, Frame, Weight};
use crate::icons::TRIANGLE_ALERT;
use crate::state::App;
use crate::ui::action::Size;
use crate::ui::icon;
use crate::ui::scale::{BODY, S12};

/// Sign in anyway.
pub(in crate::panes::sign_ins) const ANYWAY: &str = "sign-ins-add-anyway";
/// Use an API key instead.
pub(in crate::panes::sign_ins) const INSTEAD: &str = "sign-ins-add-key-instead";
/// The provider's rules.
pub(in crate::panes::sign_ins) const RULES: &str = "sign-ins-add-rules";

/// Whether the app shows the vault's warnings before a sign-in.
const SHOWN: bool = false;

/// [`SHOWN`], and always in tests.
fn on() -> bool {
    SHOWN || cfg!(any(test, feature = "test-support"))
}

/// Whether Continue leads to the picked entry's warning first.
pub(super) fn comes_first(s: &App, picker: &Picker) -> bool {
    on() && selected(s, picker).is_some_and(|entry| entry.warning.is_some())
}

/// How big the sign beside the sentence stands, a line of it tall.
const SIGN: f32 = 18.;

/// The warning that stands in the list's place: the picked entry's, as the
/// vault's newest list has it. None once that list has the entry or its
/// warning no more, and the list shows again.
pub(super) fn shown(s: &App) -> Option<&Warning> {
    let picker = s.panes.sign_ins.add.as_ref()?;
    picker
        .warned
        .then(|| selected(s, picker)?.warning.as_ref())?
}

/// Shows the picked entry's warning, with the keyboard on Back.
pub(super) fn open(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if let Some(picker) = s.panes.sign_ins.add.as_mut() {
        picker.warned = true;
        crate::ui::focus_when_shown(tx, BACK);
    }
}

pub(super) fn frame(s: &App) -> Option<Frame> {
    let warning = shown(s)?;
    let picker = s.panes.sign_ins.add.as_ref()?;
    let entry = selected(s, picker)?;
    let title = words::add_step_title(entry.mode == ProviderMode::Key, &entry.display_name);
    let (says, rules, instead) = match warning {
        Warning::Says {
            text,
            rules,
            instead,
        } => (text.as_str(), rules.as_ref(), instead.as_deref()),
        Warning::Unreadable => (words::UNREADABLE_WARNING, None, None),
    };
    let p = &s.palette;
    let lines = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(S12)
        .child(
            text(says)
                .font(BODY)
                .color(p.ink)
                .w_full()
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(rules.and_then(|rules| link(s, rules)));
    let sign = icon(&TRIANGLE_ALERT, SIGN, p.warn).a11y_hidden();
    let mut frame = step_frame(
        s,
        title,
        body([row().w_full().min_w(0.).gap(S12).child(sign).child(lines)]),
        words::CANCEL,
        None,
    );
    if *warning != Warning::Unreadable {
        frame.foot.actions.push(anyway(s, picker, warning));
    }
    // Only an entry the list still offers can be chosen instead.
    if let Some(key) =
        instead.filter(|id| super::picks(s, "").contains(&Pick::Provider((*id).into())))
    {
        let key = key.to_owned();
        frame.foot.actions.push(primary_button(
            s,
            INSTEAD,
            words::KEY_INSTEAD,
            true,
            move |s: &mut App, tx: &mut Tx| use_key(s, &key, tx),
        ));
    }
    Some(frame)
}

/// The button that opens the provider's rules in the browser.
fn link(s: &App, rules: &Rules) -> Option<El> {
    let page = PageLink::rules(rules).filter(|_| !rules.title.trim().is_empty())?;
    Some(
        row().child(
            command(
                s,
                &rules.title,
                crate::ui::action::Weight::Plain,
                Size::Compact,
                true,
                move |s: &mut App, tx: &mut Tx| {
                    if !tx.key_repeat() {
                        actions::emit(s, Some(Effect::OpenPage(page.clone())), tx);
                    }
                },
            )
            .key(RULES),
        ),
    )
}

/// Sign in anyway: goes on exactly as Continue does for an entry without a
/// warning, while the same pick and the same warning are still shown.
fn anyway(s: &App, picker: &Picker, warning: &Warning) -> FootAction {
    let drawn = (Drawn::of(picker), warning.clone());
    foot_action(s, ANYWAY, words::SIGN_IN_ANYWAY, Weight::Plain).bind(move |button| {
        button
            .focusable(true)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let now = s.panes.sign_ins.add.as_ref().map(Drawn::of);
                if now.as_ref() == Some(&drawn.0) && shown(s) == Some(&drawn.1) {
                    go_on(s, ANYWAY, tx);
                }
            })
    })
}

/// Use an API key instead: the list again, with that entry picked.
fn use_key(s: &mut App, id: &str, tx: &mut Tx) {
    // The second half of a double click on Continue lands here too.
    if tx.key_repeat() || actions::pressed(s, INSTEAD, tx) == Press::Refused {
        return;
    }
    let Some(name) = entry(s, id).map(|entry| entry.display_name.clone()) else {
        return;
    };
    s.panes.sign_ins.add = Some(Picker {
        query: TextEdit::new(name),
        entry: Some(Pick::Provider(id.to_owned())),
        ..Picker::default()
    });
    super::fill_name(s);
    crate::ui::focus_when_shown(tx, SEARCH);
}
