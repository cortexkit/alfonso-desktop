//! Preview settings: whose values a preview renders with (the sample
//! setup, or a named Fonso's own setup, read and never changed), and the
//! sample setup's provider, model, effort and harness. Nothing set here is
//! saved or reaches a Fonso: Preview asks again with it, and Back leaves
//! the preview as it was.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_template::preview::{
    Against, BACK, CHOOSE_FONSO, NOT_AVAILABLE_YET, PARTS, PREVIEW, SAMPLE_SETUP, SETTINGS_NOTE,
    SETTINGS_TITLE, Setting, Setup, USE_VALUES_FROM, setting, setting_choices, subjects,
    with_setting,
};
use alfonso_core::wire::persona_authoring::preview::AgentId;
use rune::{El, TextStyle, Tx, col, row};

use super::{
    BUTTON_MAX, MenuItem, Opened, View, ask, dialog_mut, editor_of, first_pair, key, own, picker,
    show_menu, words,
};
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::{REGULAR, SEMIBOLD};

/// The dialog's width: 555 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
const WIDTH: f32 = 603.;
/// The body's insets and the room above its first row.
const INSET: f32 = 21.;
const BODY_ABOVE: f32 = 17.5;
const BODY_BELOW: f32 = 15.;
/// A row: its label's room and words, and the room between rows.
const LABEL_ROOM: f32 = 155.;
const LABEL_SIZE: f32 = 13.;
const LABEL: TextStyle = TextStyle::new(LABEL_SIZE, SEMIBOLD).lh(17.);
const ROW_GAP: f32 = 12.;
/// The sentence under "Use values from", and the room around it.
const NOTE_ABOVE: f32 = 11.75;
const NOTE_BELOW: f32 = 21.75;
const NOTE_SIZE: f32 = 12.5;
const NOTE_STYLE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(16.);
/// The row of the sample's other parts, and the note under it.
const PARTS_ABOVE: f32 = 17.;
const PARTS_GAP: f32 = 10.;
const LAST_ABOVE: f32 = 15.;

pub(super) fn draw(s: &InWindow, opened: &Opened, setup: &Setup) -> Frame {
    let p = &s.palette;
    let (token, serial, window) = (opened.token, opened.serial, s.id());
    let against = labelled(
        s,
        USE_VALUES_FROM,
        picker(
            s,
            key(serial, "against"),
            USE_VALUES_FROM,
            setup.against_words(),
            move |s: &mut App, tx: &mut Tx| open_against(s, window, token, serial, tx),
        ),
    );
    let note = row()
        .w_full()
        .min_w(0.)
        .pt(NOTE_ABOVE)
        .pb(NOTE_BELOW)
        .child(
            words(CHOOSE_FONSO, NOTE_STYLE, p.ink_3)
                .min_w(0.)
                .shrink()
                .wrap(),
        );
    let sample = setup.compares().then(|| {
        let rows = Setting::ALL.into_iter().map(|which| {
            let shown = setting(&setup.sample, which).unwrap_or_default().to_owned();
            let control = setting_key(which);
            row().w_full().min_w(0.).pb(ROW_GAP).child(labelled(
                s,
                which.words(),
                picker(
                    s,
                    key(serial, control),
                    which.words(),
                    &shown,
                    move |s: &mut App, tx: &mut Tx| {
                        open_setting(s, window, token, serial, which, tx)
                    },
                ),
            ))
        });
        // Parts this dialog doesn't offer: each says it isn't available.
        let parts = PARTS.into_iter().map(|part| {
            action::button(p, part, Weight::Plain, Size::Form, false)
                .key(key(serial, part))
                .label(format!("{part}, {NOT_AVAILABLE_YET}"))
                .tab_index(BODY_TAB)
        });
        col().w_full().min_w(0.).children(rows).child(
            row()
                .pt(PARTS_ABOVE - ROW_GAP)
                .gap(PARTS_GAP)
                .children(parts),
        )
    });
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(back_button(s, token, serial));
    foot.actions.push(preview_button(s, token, serial));
    Frame {
        width: WIDTH,
        label: SETTINGS_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, SETTINGS_TITLE),
        body: col()
            .key(key(serial, "settings"))
            .w_full()
            .min_w(0.)
            .px(INSET)
            .pt(BODY_ABOVE)
            .pb(BODY_BELOW)
            .child(against)
            .child(note)
            .children(sample)
            .child(
                row().w_full().min_w(0.).pt(LAST_ABOVE).child(
                    words(SETTINGS_NOTE, NOTE_STYLE, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .wrap(),
                ),
            ),
        foot,
    }
}

fn setting_key(which: Setting) -> &'static str {
    match which {
        Setting::Provider => "provider",
        Setting::Model => "model",
        Setting::Effort => "effort",
        Setting::Harness => "harness",
    }
}

/// A row: `label` in its column, then `control` taking the rest.
fn labelled(s: &InWindow, label: &str, field: El) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .child(
            row()
                .w(LABEL_ROOM)
                .child(words(label, LABEL, p.ink).a11y_hidden()),
        )
        .child(field.grow(1.).min_w(0.).shrink())
}

/// Back: the preview as it was, with nothing set here kept.
fn back_button(s: &InWindow, token: OpeningToken, serial: u64) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let (_, width) = action::draw(p, BACK, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, BACK, Weight::Plain, Size::Form, true)
                .key(key(serial, "back"))
                .tab_index(BODY_TAB),
            move |s: &mut App, _: &mut Tx| back(s, window, token, serial),
        ),
        width,
    )
}

/// Preview: asks again with what is set here.
fn preview_button(s: &InWindow, token: OpeningToken, serial: u64) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let (_, width) = action::draw(p, PREVIEW, Weight::Primary, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, PREVIEW, Weight::Primary, Size::Form, true)
                .key(key(serial, "apply"))
                .tab_index(BODY_TAB),
            move |s: &mut App, _: &mut Tx| apply(s, window, token, serial),
        ),
        width,
    )
}

// --- What the presses do ----------------------------------------------------------

/// The setup being set in preview `serial`, while its settings show.
fn form_mut(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) -> Option<&mut Setup> {
    match &mut dialog_mut(s, window, token, serial)?.view {
        View::Settings(setup) => Some(setup),
        _ => None,
    }
}

/// Opens "Use values from": the sample setup, then each Fonso.
fn open_against(s: &mut App, window: WindowId, token: OpeningToken, serial: u64, tx: &mut Tx) {
    let Some(held) = form_mut(s, window, token, serial).map(|setup| setup.against.clone()) else {
        return;
    };
    let fonsos = s.model.agents.iter().filter_map(|agent| {
        let id = AgentId::new(&agent.id)?;
        let name = if agent.name.is_empty() {
            agent.id.clone()
        } else {
            agent.name.clone()
        };
        Some(Against::Fonso { id, name })
    });
    let items: Vec<MenuItem> = std::iter::once(Against::Sample)
        .chain(fonsos)
        .map(|against| {
            let words = match &against {
                Against::Sample => SAMPLE_SETUP.to_owned(),
                Against::Fonso { name, .. } => name.clone(),
            };
            let checked = against == held;
            let act: Box<dyn Fn(&mut App)> = Box::new(move |s: &mut App| {
                pick_against(s, window, token, serial, against.clone())
            });
            (words, checked, act)
        })
        .collect();
    show_menu(s, tx, key(serial, "against"), USE_VALUES_FROM, items);
}

/// Renders preview `serial` with `against`'s values.
fn pick_against(s: &mut App, window: WindowId, token: OpeningToken, serial: u64, against: Against) {
    if let Some(setup) = form_mut(s, window, token, serial)
        && setup.against != against
    {
        setup.against = against;
    }
}

/// Opens `which`'s menu: what the sample holds, then what the app knows
/// this computer's Fonsos use.
fn open_setting(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    which: Setting,
    tx: &mut Tx,
) {
    let Some(sample) = form_mut(s, window, token, serial).map(|setup| setup.sample.clone()) else {
        return;
    };
    // The app knows each Fonso's harness; its model and reasoning level
    // come as one phrase, which names no provider, model or effort alone.
    let known: Vec<String> = match which {
        Setting::Harness => s
            .model
            .agents
            .iter()
            .map(|agent| agent.harness.clone())
            .collect(),
        _ => Vec::new(),
    };
    let held = setting(&sample, which).map(str::to_owned);
    let items: Vec<MenuItem> = setting_choices(&sample, which, known)
        .into_iter()
        .map(|value| {
            let checked = held.as_deref() == Some(value.as_str());
            let words = value.clone();
            let act: Box<dyn Fn(&mut App)> =
                Box::new(move |s: &mut App| set(s, window, token, serial, which, &value));
            (words, checked, act)
        })
        .collect();
    show_menu(s, tx, key(serial, setting_key(which)), which.words(), items);
}

/// Sets `which` of the sample being set in preview `serial` to `value`.
fn set(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    which: Setting,
    value: &str,
) {
    if let Some(setup) = form_mut(s, window, token, serial)
        && setting(&setup.sample, which) != Some(value)
    {
        setup.sample = with_setting(&setup.sample, which, value);
    }
}

/// Back: shows preview `serial` as it was.
fn back(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    if form_mut(s, window, token, serial).is_some()
        && let Some(opened) = dialog_mut(s, window, token, serial)
    {
        opened.view = View::Preview;
        super::answered(s, window, token, serial);
    }
}

/// Preview: preview `serial` renders against what is set, comparing what
/// it did when that is still offered, and asks again.
fn apply(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    let Some(setup) = form_mut(s, window, token, serial).map(|setup| setup.clone()) else {
        return;
    };
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    let options = own(&editor.options).to_vec();
    let Some(opened) = dialog_mut(s, window, token, serial) else {
        return;
    };
    let offered = subjects(&options, opened.keys.as_ref(), &setup.sample);
    let kept = opened
        .pair
        .as_ref()
        .is_some_and(|pair| setup.compares() && offered.contains(pair.subject()));
    if !kept {
        opened.pair = first_pair(&options, opened.keys.as_ref(), &setup);
    }
    opened.setup = Some(setup);
    opened.view = View::Preview;
    ask(s, window, token, serial);
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
pub(super) fn pick_against_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    against: Against,
) {
    pick_against(s, window, token, serial, against);
}

#[cfg(test)]
pub(super) fn set_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    which: Setting,
    value: &str,
) {
    set(s, window, token, serial, which, value);
}

#[cfg(test)]
pub(super) fn back_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    back(s, window, token, serial);
}

#[cfg(test)]
pub(super) fn apply_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    apply(s, window, token, serial);
}
