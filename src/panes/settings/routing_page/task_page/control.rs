//! How a task's page draws one setting: as choices side by side, or as a
//! field that opens a list of them ([`super::picker`]). Either shows the
//! value asked for at once, dimmed until routing has answered, and says
//! under it why it can't be changed or why routing refused the last change.

use alfonso_core::panes::settings::ABSENT;
use alfonso_core::panes::settings::routing_page::draft::{Control as Setting, Shut};
use alfonso_core::panes::settings::routing_page::tasks::{Choice, Control};
use alfonso_core::panes::settings::routing_page::words;
use alfonso_core::wire::routing_page::{AskedChange, Change};
use rune::{El, Key, Mods, col, text};

use super::super::asks::asks;
use super::super::{SMALL, STRONG, part_key, unpressable, wrapping};
use super::picker::{self, What};
use crate::palette::Palette;
use crate::panes::settings::fields;
use crate::source::routing_page::presses;
use crate::state::{App, WindowId};
use crate::ui::scale::S4;

/// How strong a control is drawn while its press waits for the reply, and
/// while it takes none.
const WAITS: f32 = 0.65;
const OFF: f32 = 0.55;

/// Whether a control takes a press now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Live {
    On,
    /// An earlier press on the same setting has no reply yet. The control
    /// takes no other one, but keeps the keyboard meanwhile.
    Waits,
    /// Nothing on the page takes a press now, or what this control needs
    /// isn't read yet. It keeps the keyboard too.
    Off,
    /// The setting is locked, or the control would lead nowhere.
    Locked,
}

impl Live {
    /// `face` as it is drawn while it takes no press.
    pub(super) fn shut(self, face: El) -> El {
        unpressable(face, self == Self::Locked).opacity(self.strength())
    }

    /// How strong a control is drawn.
    fn strength(self) -> f32 {
        match self {
            Self::On => 1.,
            Self::Waits => WAITS,
            Self::Off | Self::Locked => OFF,
        }
    }
}

pub(super) fn own(change: &Change) -> AskedChange {
    AskedChange::Own(change.clone())
}

/// Whether the page takes `change` now.
pub(super) fn live(s: &App, change: &Change) -> Live {
    if presses::advanced_in_use(&s.data) {
        return Live::Off;
    }
    match s.data.routing_page.draft().takes(&own(change)) {
        Ok(()) => Live::On,
        Err(Shut::Waiting) => Live::Waits,
        Err(_) => Live::Off,
    }
}

/// The value last asked for on the setting `change` writes, while it has no
/// reply yet.
pub(super) fn asked<'a>(s: &'a App, change: &Change) -> Option<&'a AskedChange> {
    let setting = Setting::of(&own(change));
    s.data.routing_page.draft().pending(&setting)
}

/// Why routing refused the last change of the setting `change` writes.
pub(super) fn refused(s: &App, change: &Change) -> Option<&'static str> {
    let setting = Setting::of(&own(change));
    let refusal = s.data.routing_page.draft().refusal(&setting)?;
    Some(words::invalid(refusal.reason.as_ref()))
}

/// A line under a control.
pub(super) fn under(why: &'static str, p: &Palette) -> El {
    wrapping(why, SMALL, p.ink_3).role("status").label(why)
}

/// A setting as it is shown now: with the value asked for, if one is.
struct Shown<'a> {
    control: &'a Control,
    asked: Option<&'a AskedChange>,
    live: Live,
    why: Option<&'static str>,
}

impl<'a> Shown<'a> {
    fn of(s: &'a App, control: &'a Control) -> Self {
        let any = control.choices.first().map(|choice| &choice.change);
        Self {
            control,
            asked: any.and_then(|change| asked(s, change)),
            live: match any {
                Some(_) if control.locked.is_some() => Live::Locked,
                Some(change) => live(s, change),
                None => Live::Locked,
            },
            why: control
                .locked
                .or_else(|| any.and_then(|change| refused(s, change))),
        }
    }

    fn picked(&self, choice: &Choice) -> bool {
        match self.asked {
            Some(AskedChange::Own(asked)) => *asked == choice.change,
            _ => choice.chosen,
        }
    }

    /// The words of the value. Routing can serve one that is none of the
    /// choices.
    fn words(&self) -> &'a str {
        let picked = self.control.choices.iter().find(|c| self.picked(c));
        picked
            .map(|choice| choice.words.as_str())
            .or(self.control.value)
            .unwrap_or(ABSENT)
    }

    fn with_why(&self, face: El, p: &Palette) -> El {
        col()
            .min_w(0.)
            .gap(S4)
            .child(face)
            .children(self.why.map(|why| under(why, p)))
    }
}

/// The key of choice `at` of the choices called `part`.
pub(super) fn segment_part(part: &str, at: usize) -> String {
    format!("{part}-{at}")
}

/// A setting whose few choices stand side by side. `label` is what a screen
/// reader calls it.
pub(super) fn segments(s: &App, pane: u64, part: &str, label: &str, control: &Control) -> El {
    let p = &s.palette;
    let shown = Shown::of(s, control);
    let none_picked = !control.choices.iter().any(|choice| shown.picked(choice));
    let alone = none_picked.then(|| {
        let value = shown.words();
        wrapping(value, STRONG, p.ink_2)
            .role("label")
            .label(format!("{label}: {value}"))
    });
    let segments = control.choices.iter().enumerate().map(|(at, choice)| {
        let picked = shown.picked(choice);
        let part = segment_part(part, at);
        let face = rune::row()
            .role("radio")
            .label(choice.words.as_str())
            .checked(picked)
            .child(
                text(choice.words.clone())
                    .font(SMALL)
                    .color(if picked { p.ink } else { p.ink_3 })
                    .nowrap()
                    .a11y_hidden(),
            );
        let face = crate::ui::switch_segment(face, picked, p);
        match shown.live {
            // What is picked already asks for nothing, and still takes the
            // keyboard as the way into the choice.
            Live::On | Live::Waits if picked => face.key(part_key(pane, &part)).focusable(true),
            Live::On => asks(
                pane,
                &part,
                face.focusable(true)
                    .focus_on_press()
                    .cursor(rune::Cursor::Pointer),
                own(&choice.change),
            ),
            // The choices are dimmed together, below.
            live => unpressable(face, live == Live::Locked).key(part_key(pane, &part)),
        }
    });
    let track = (!control.choices.is_empty()).then(|| {
        crate::ui::wrapping_switch(p)
            .key(part_key(pane, part))
            .role("radiogroup")
            .label(label)
            .children(segments)
            .opacity(shown.live.strength())
    });
    let face = rune::row()
        .min_w(0.)
        .gap(S4)
        .center_y()
        .flex_wrap()
        .children(alone)
        .children(track);
    shown.with_why(face, p)
}

/// A setting whose choices open in a list: the field with its value, or
/// only the value where it is locked. `spoken` makes what a screen reader
/// says of the value.
pub(super) fn field(
    s: &App,
    window: WindowId,
    pane: u64,
    part: &str,
    control: &Control,
    spoken: impl Fn(&str) -> String,
    what: What,
) -> El {
    let p = &s.palette;
    let shown = Shown::of(s, control);
    let said = shown.words();
    if control.locked.is_some() {
        let face = wrapping(said, SMALL, p.ink_2)
            .key(part_key(pane, part))
            .role("label")
            .label(spoken(said));
        return shown.with_why(face, p);
    }
    let face = opens(s, window, pane, part, said, spoken(said), shown.live, what);
    shown.with_why(face, p)
}

/// A field that shows `said` and opens the list of what `what` offers.
#[allow(clippy::too_many_arguments)]
pub(super) fn opens(
    s: &App,
    window: WindowId,
    pane: u64,
    part: &str,
    said: &str,
    spoken: String,
    live: Live,
    what: What,
) -> El {
    let key = part_key(pane, part);
    let open = picker::is_open(s, window, &key);
    let face = fields::dropdown(said, &s.palette)
        .label(spoken)
        .w_full()
        .justify_between();
    let face = crate::menu::trigger(face, open);
    if live != Live::On {
        return live.shut(face).key(key);
    }
    let anchor = key.clone();
    let press = std::rc::Rc::new(move |s: &mut App, tx: &mut rune::Tx| {
        picker::open(s, &anchor, &what, tx);
    });
    let down = press.clone();
    fields::activate_with(
        face,
        key,
        move |s, tx| press(s, tx),
        move |s, ev, tx| {
            if ev.key != Key::Down || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                down(s, tx);
            }
            true
        },
    )
}
