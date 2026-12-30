//! The creature picker an Alfonso's avatar is chosen with: a preview of the
//! candidate, the types in rows of four, Randomize for another creature of
//! the type, and the earlier candidates to go back to. Details, New Alfonso
//! and chat import offer the same types. Each keeps its own picker and
//! pictures and decides what to do with the chosen creature.

use std::io;
use std::sync::Arc;

use alfonso_core::panes::details_dialog::{self as rules, AvatarPicker};
use alfonso_core::wire::agent_details::Avatar;
use alfonso_core::wire::import_run::NewAvatar;
use rune::{Align, El, Key, KeyEvent, TextStyle, Tx, Waker, col, el, row, text};

use crate::creatures::{AVATAR_KINDS, PickerSize, avatar_kind};
use crate::dialog::{BODY_TAB, Weight, foot_action, words};
use crate::state::App;
use crate::ui::scale::{RADIUS_CARD, S2, S6, S8, S12, S16};
use crate::ui::{MEDIUM, REGULAR};

mod art;
pub(in crate::dialog) use art::{Artwork, Picture, wanted};

/// The keys of one place's picker: `prefix` names its parts, and the three
/// buttons have keys of their own.
pub(in crate::dialog) struct Keys {
    pub prefix: &'static str,
    pub randomize: &'static str,
    pub cancel: &'static str,
    pub use_it: &'static str,
}

impl Keys {
    fn part(&self, part: &str) -> String {
        format!("{}-{part}", self.prefix)
    }

    /// The key of the tile of the type at `at`.
    pub(in crate::dialog) fn tile(&self, at: usize) -> String {
        self.part(&format!("type-{at}"))
    }

    /// A card can open its picker below the visible part of the sheet.
    /// The focused tile alone doesn't include the buttons below it.
    pub(in crate::dialog) fn reveal(&self, tx: &mut Tx) {
        tx.scroll_into_view_in("dialog-content", self.part("editor"));
    }

    /// Whether the control `key` is one of the picker's own, so the
    /// picker's keys act on it.
    pub(in crate::dialog) fn holds(&self, key: Option<&str>) -> bool {
        key.is_some_and(|key| {
            key == self.randomize
                || key == self.cancel
                || key == self.use_it
                || key
                    .strip_prefix(self.prefix)
                    .is_some_and(|rest| rest.starts_with('-'))
        })
    }
}

/// What the picker's controls do, in the place that shows it. Each acts on
/// the picker open in the window the press or key came from.
#[derive(Clone, Copy)]
pub(in crate::dialog) struct Actions {
    /// A type's tile: its creature becomes the candidate.
    pub pick: fn(&mut App, usize, &mut Tx),
    /// Randomize: another creature of the candidate's type.
    pub randomize: fn(&mut App, &mut Tx),
    /// An earlier candidate, back as the candidate.
    pub recall: fn(&mut App, usize, &mut Tx),
    pub cancel: fn(&mut App, &mut Tx),
    /// Use this avatar.
    pub use_it: fn(&mut App, &mut Tx),
}

/// A picker inside another review can outlive that review or its connection.
/// Check the exact opening carried by its controls, never just the window.
pub(in crate::dialog) type Guard = std::rc::Rc<dyn Fn(&App, &Tx) -> bool>;

fn checked(
    guard: &Option<Guard>,
    act: fn(&mut App, &mut Tx),
) -> impl Fn(&mut App, &mut Tx) + use<> {
    let guard = guard.clone();
    move |s, tx| {
        if guard.as_ref().is_none_or(|current| current(s, tx)) {
            act(s, tx);
        }
    }
}

/// One place's picker, its pictures, its keys and what its controls do.
pub(in crate::dialog) struct Editor<'a> {
    pub guard: Option<Guard>,
    pub prompt: Option<&'a alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
    pub selectable: bool,
    pub picker: &'a AvatarPicker,
    pub art: &'a Artwork,
    pub keys: &'a Keys,
    pub actions: Actions,
}

const PREVIEW_RADIUS: f32 = 16.;
const PICKER_LABEL_SIZE: f32 = 11.;
pub(in crate::dialog) const PICKER_HEADLINE: TextStyle =
    TextStyle::new(PICKER_LABEL_SIZE, MEDIUM).lh(14.);

/// The picker: the preview beside the types, then Randomize and the
/// earlier candidates, then the refusal, if any, Cancel and Use this
/// avatar.
pub(in crate::dialog) fn editor(s: &App, parts: Editor<'_>) -> El {
    let Editor {
        ref guard,
        prompt,
        selectable,
        picker,
        art: _,
        keys,
        actions,
    } = parts;
    let preview = preview(s, &parts);
    let types = types(s, &parts, false);
    let earlier = picker.earlier();
    let options = row()
        .key(keys.part("options"))
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S8)
        .child(button(
            s,
            keys.randomize,
            rules::RANDOMIZE,
            Weight::Plain,
            picker.picked().is_some() && !picker.sending(),
            checked(guard, actions.randomize),
        ))
        .child(if earlier.is_empty() {
            wrap(rules::RANDOMIZE_NOTE, 12., s.palette.ink_3)
                .grow(1.)
                .shrink()
        } else {
            row()
                .key(keys.part("earlier"))
                .min_w(0.)
                .shrink()
                .center_y()
                .gap(S8)
                .child(line(rules::EARLIER, PICKER_LABEL_SIZE, s.palette.ink_3))
                .children(
                    earlier
                        .iter()
                        .enumerate()
                        .map(|(at, one)| previous(s, &parts, at, one)),
                )
        });
    let draw_note = |words: &str| {
        crate::ui::refusal_text(words, selectable, |words| {
            wrap(words, 12., s.palette.danger)
        })
        .key(keys.part("notice"))
    };
    let note_el = match picker.note_with_prompt(prompt) {
        Some(note) if picker.cannot_ask() => {
            let first = alfonso_core::wire::projects::presence_words(
                alfonso_core::wire::projects::PRESENCE_UNAVAILABLE,
            )
            .unwrap_or("");
            let line = crate::ui::setup_offer::cannot_ask(s, first, &note);
            crate::ui::setup_offer::element(
                s,
                "avatar-picker-setup-operator-prompt",
                &line,
                draw_note,
            )
        }
        other => other.map_or_else(el, |note| draw_note(&note)),
    };
    let foot = row()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S8)
        .child(note_el.grow(1.).min_w(0.).shrink())
        .child(button(
            s,
            keys.cancel,
            rules::CANCEL,
            Weight::Plain,
            true,
            actions.cancel,
        ))
        .child(button(
            s,
            keys.use_it,
            picker.button(),
            Weight::Primary,
            picker.enabled(),
            checked(guard, actions.use_it),
        ));
    col()
        .key(keys.part("editor"))
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S12)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .gap(S16)
                .child(preview)
                .child(types),
        )
        .child(options)
        .child(foot)
}

pub(in crate::dialog) const PREVIEW_SIDE: f32 = 132.;

pub(in crate::dialog) fn preview(s: &App, parts: &Editor<'_>) -> El {
    row()
        .key(parts.keys.part("preview"))
        .size(PREVIEW_SIDE, PREVIEW_SIDE)
        .center()
        .radius(PREVIEW_RADIUS)
        .fill(s.palette.sheet_2)
        .child(
            parts
                .art
                .paint(parts.picker.candidate(), PickerSize::Preview)
                .key(parts.keys.part("preview-picture")),
        )
}

/// With one Tab stop, arrows move focus and the selected tile together.
pub(in crate::dialog) fn types(s: &App, parts: &Editor<'_>, one_stop: bool) -> El {
    col()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .gap(S6)
        .child(
            text(rules::TYPE.to_uppercase())
                .font(PICKER_HEADLINE)
                .color(s.palette.ink_3),
        )
        .child(
            col()
                .key(parts.keys.part("types"))
                .role("radiogroup")
                .label(rules::TYPE)
                .min_w(0.)
                .gap(S6)
                .children((0..parts.picker.kinds().len()).step_by(4).map(|start| {
                    row()
                        .min_w(0.)
                        .gap(S6)
                        .children((start..start + 4).map(|at| {
                            let Some(one) = parts.picker.tile(at) else {
                                return tile_box(s, false).opacity(0.).a11y_hidden();
                            };
                            tile(s, parts, at, &one, one_stop)
                        }))
                })),
        )
}

fn line(value: impl Into<String>, size: f32, ink: rune::Color) -> El {
    words(value, size, REGULAR, ink)
        .min_w(0.)
        .shrink()
        .truncate()
}

fn wrap(value: impl Into<String>, size: f32, ink: rune::Color) -> El {
    words(value, size, REGULAR, ink).min_w(0.).wrap_anywhere()
}

fn button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    foot_action(
        s,
        key,
        label,
        if enabled { weight } else { Weight::Preparing },
    )
    .bind(|el| {
        el.focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(crate::ui::hand_if(enabled))
            .on_press(action)
    })
    .into_control()
}

// Every tile reserves two lines even when its label fits on one.
const TILE_HEIGHT: f32 = 78.;
const TILE_TOP: f32 = 5.;
const TILE_PAD: f32 = 3.;
const TILE_LABEL_LINE: f32 = 13.;
const TILE_LABEL_HEIGHT: f32 = 2. * TILE_LABEL_LINE;
const TILE_LABEL_SIZE: f32 = 11.5;

fn tile_box(s: &App, picked_type: bool) -> El {
    let p = &s.palette;
    col()
        .w(0.)
        .grow(1.)
        .min_w(0.)
        .h(TILE_HEIGHT)
        .items_center()
        .gap(S2)
        .pt(TILE_TOP)
        .pb(TILE_PAD)
        .px(TILE_PAD)
        .radius(RADIUS_CARD)
        .fill(if picked_type { p.sheet } else { p.sheet_2 })
        .border(
            1.,
            if picked_type {
                p.picked_rule_strong
            } else {
                p.sheet_2
            },
        )
        .border_layout()
}

fn tile(s: &App, parts: &Editor<'_>, at: usize, one: &Avatar, one_stop: bool) -> El {
    let p = &s.palette;
    let picked_type = parts.picker.picked() == Some(at);
    let enabled = !parts.picker.sending() && (!one_stop || parts.selectable);
    let kind = parts.picker.kinds()[at];
    let pick = parts.actions.pick;
    let guard = parts.guard.clone();
    let tile = tile_box(s, picked_type)
        .key(parts.keys.tile(at))
        .role("radio")
        .label(kind.label)
        .checked(picked_type)
        .focusable(enabled)
        .disabled(!enabled)
        .tab_index(if !one_stop || parts.picker.picked().unwrap_or(0) == at {
            BODY_TAB
        } else {
            -1
        })
        .keyboard_focus_only()
        .cursor(crate::ui::hand_if(enabled))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if guard.as_ref().is_none_or(|current| current(s, tx)) {
                pick(s, at, tx);
            }
        })
        .child(
            parts
                .art
                .paint(one, PickerSize::Tile)
                .key(parts.keys.part(&format!("type-picture-{at}"))),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .h(TILE_LABEL_HEIGHT)
                .center()
                .child(
                    text(kind.label)
                        .font(
                            TextStyle::new(
                                TILE_LABEL_SIZE,
                                if picked_type { MEDIUM } else { REGULAR },
                            )
                            .lh(TILE_LABEL_LINE),
                        )
                        .color(if picked_type { p.ink } else { p.ink_2 })
                        .w_full()
                        .min_w(0.)
                        .shrink()
                        .wrap()
                        .align(Align::Center)
                        .a11y_hidden(),
                ),
        );
    if one_stop {
        tile
    } else {
        tile.press_on_return()
    }
}

fn previous(s: &App, parts: &Editor<'_>, at: usize, one: &Avatar) -> El {
    let label = avatar_kind(&one.wire).map_or("", |kind| kind.label);
    let enabled = !parts.picker.sending();
    let recall = parts.actions.recall;
    let guard = parts.guard.clone();
    row()
        .key(parts.keys.part(&format!("earlier-{at}")))
        .role("button")
        .label(format!("An earlier candidate, {label}"))
        .size(36., 36.)
        .center()
        .radius(RADIUS_CARD)
        .fill(s.palette.sheet_2)
        .focusable(enabled)
        .disabled(!enabled)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .press_on_return()
        .cursor(crate::ui::hand_if(enabled))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if guard.as_ref().is_none_or(|current| current(s, tx)) {
                recall(s, at, tx);
            }
        })
        .child(
            parts
                .art
                .paint(one, PickerSize::Earlier)
                .key(parts.keys.part(&format!("earlier-picture-{at}"))),
        )
}

/// The picker's keys: Left and Right move along the types, and R makes
/// another creature of the candidate's type. `step` gives the type a move
/// by its argument reaches from the picker open in the window, none while
/// the picker can't change. Returns whether the key was the picker's;
/// any other the place handles as its own.
pub(in crate::dialog) fn key(
    s: &mut App,
    ev: &KeyEvent,
    tx: &mut Tx,
    step: impl FnOnce(&App, isize) -> Option<usize>,
    keys: &Keys,
    actions: Actions,
) -> bool {
    let by = match &ev.key {
        Key::Left => -1,
        Key::Right => 1,
        Key::Text(letter) if letter == "r" => {
            if !tx.key_repeat() {
                (actions.randomize)(s, tx);
            }
            return true;
        }
        _ => return false,
    };
    if let Some(at) = step(s, by) {
        (actions.pick)(s, at, tx);
        crate::ui::focus(tx, keys.tile(at));
    }
    true
}

/// Random bytes for a new genome. A test fills them with `seed`, so each
/// run makes the same creatures.
pub(in crate::dialog) fn fill(bytes: &mut [u8], _seed: u8) -> io::Result<()> {
    #[cfg(not(any(test, feature = "test-support")))]
    {
        rules::avatar_os_bytes(bytes)
    }
    #[cfg(any(test, feature = "test-support"))]
    {
        bytes.fill(_seed);
        Ok(())
    }
}

/// `result`'s value, with a failure to read the computer's randomness
/// logged.
pub(in crate::dialog) fn random_result<T>(result: io::Result<T>) -> Option<T> {
    result
        .map_err(|why| alfonso_core::log_line!("random avatar bytes were not available: {why}"))
        .ok()
}

/// A new Alfonso's creature being chosen, on the hire form or an import's
/// project page: the picker over the creature shown, and its pictures.
/// Nothing is sent from it; Use this avatar puts the candidate on the form
/// or the card, and Hire or Import sends it from there.
pub(in crate::dialog) struct Choosing {
    pub(in crate::dialog) picker: AvatarPicker,
    pub(in crate::dialog) art: Artwork,
}

impl Choosing {
    /// The picker over `present`. None when `present` has no avatar version, which
    /// the picker needs to show it.
    pub(in crate::dialog) fn open(present: &NewAvatar) -> Option<Self> {
        let present = Avatar {
            wire: present.kind.clone(),
            version: present.version?,
            genome: Arc::clone(&present.genome),
        };
        let picker = random_result(AvatarPicker::new(present, &AVATAR_KINDS, |bytes| {
            fill(bytes, 19)
        }))?;
        Some(Self {
            picker,
            art: Artwork::default(),
        })
    }

    /// The tile the keyboard starts on: the type picked, or the first.
    pub(in crate::dialog) fn first(&self) -> usize {
        self.picker.picked().unwrap_or(0)
    }

    /// The candidate as a new Alfonso is made with it, once it is a type
    /// the picker offers.
    pub(in crate::dialog) fn chosen(&self) -> Option<NewAvatar> {
        self.picker.picked()?;
        let candidate = self.picker.candidate();
        Some(NewAvatar {
            kind: candidate.wire.clone(),
            genome: Arc::clone(&candidate.genome),
            version: Some(candidate.version),
        })
    }

    /// Another creature of the candidate's type. Returns whether it changed.
    pub(in crate::dialog) fn randomize(&mut self) -> bool {
        let Some(&first) = self.picker.candidate().genome.first() else {
            return false;
        };
        let seed = first.wrapping_add(1);
        random_result(self.picker.randomize(|bytes| fill(bytes, seed))) == Some(true)
    }

    /// Check for work before borrowing the dialog mutably: even a borrow
    /// that finds no picker would otherwise invalidate the dialog every frame.
    pub(in crate::dialog) fn update(
        &self,
        scale: f32,
    ) -> Option<impl FnOnce(&mut Choosing, Option<Waker>) -> bool + use<>> {
        let arrived = self.art.arrivals();
        let pictures = wanted(&self.picker);
        if arrived.is_empty() && self.art.matches(&pictures, scale) {
            return None;
        }
        Some(move |choosing: &mut Choosing, wake| {
            let changed = !arrived.is_empty();
            choosing.art.take(arrived);
            choosing.art.start(pictures, scale, wake);
            changed
        })
    }

    /// Draws every picture at once, for a scene.
    pub(in crate::dialog) fn draw_now(&mut self, scale: f32) {
        self.art.draw_now(wanted(&self.picker), scale);
    }
}
