//! The slider with its stops on the row of the number Fonsos go by for
//! unanswered questions ([`rules::eligible`]), under the row's words and its
//! ordinary number box. Every move stages through the same checks as a
//! press on any control of the row ([`super::act`]); nothing here writes the
//! settings, which only the review's plan does.

use alfonso_core::panes::autonomy_level::Level;
use alfonso_core::panes::settings::{NOT_SET, autonomy as rules, editing};
use alfonso_core::wire::settings::{DraftKey, Field};
use rune::{El, Tx};
use serde_json::Value;

use crate::source::settings_reads::Driver;
use crate::state::{App, WindowId};
use crate::ui::level::{self, Edit};

/// A pointer holding the slider's knob in one window, at the stop nearest
/// it, on the control drawn as `target`. The row's box and slider show that
/// stop, but nothing is staged until the pointer lets go there.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drag {
    target: editing::Target,
    at: Level,
}

/// The key the slider and its stops are drawn under, on the row at `path`.
pub(super) fn key(pane: u64, path: &str) -> String {
    format!("settings-autonomy-{pane}-{path}")
}

/// Whether the row of `field` at `path`, in `key`'s settings, is the
/// number's and draws the slider.
pub(super) fn drawn(key: &DraftKey, field: &Field, path: &str) -> bool {
    field.pointer == path && rules::eligible(&key.module_id, field)
}

/// The stop a pointer holds the knob at in `window`, on the control drawn
/// as `target`.
pub(super) fn held(s: &App, window: WindowId, target: &editing::Target) -> Option<Level> {
    super::views(s, window)
        .level_drag
        .as_ref()
        .filter(|drag| drag.target == *target)
        .map(|drag| drag.at)
}

/// The number `value` holds written out as the box shows it: every digit
/// it has, and never as a power of ten.
pub(super) fn text_of(value: &Value) -> Option<String> {
    rules::level_of(value).map(|level| level.to_string())
}

/// The slider for the row drawn as `target`, at `value` as the row shows
/// it, or where a pointer holds its knob. `enabled` false draws it and
/// takes no input, as the row's box is then drawn as words.
pub(super) fn slider(
    s: &App,
    window: WindowId,
    pane: u64,
    target: editing::Target,
    title: &str,
    value: Option<&Value>,
    enabled: bool,
) -> El {
    let at = held(s, window, &target).or_else(|| value.and_then(rules::level_of));
    let key = key(pane, &target.path);
    level::control(
        s,
        &key,
        title,
        at,
        NOT_SET,
        enabled,
        0,
        move |s: &mut App, edit, _: &mut Tx| changed(s, window, &target, edit),
    )
}

/// What the person did on the slider drawn as `target` in `window`. Window
/// tests call it with a control drawn earlier, as a press held across a
/// change reaches it.
pub(super) fn changed(s: &mut App, window: WindowId, target: &editing::Target, edit: Edit) {
    match edit {
        Edit::Preview(at) => {
            if held(s, window, target) != Some(at) && still_drawn(s, window, target) {
                hold(
                    s,
                    window,
                    Some(Drag {
                        target: target.clone(),
                        at,
                    }),
                );
            }
        }
        Edit::Cancel => {
            if held(s, window, target).is_some() {
                hold(s, window, None);
            }
        }
        // A release that no preview came before is a click on the knob
        // that never moved it: the exact number stays.
        Edit::Release(at) => {
            if held(s, window, target).is_some() {
                hold(s, window, None);
                stage(s, window, target, at);
            }
        }
        Edit::Limit(at) | Edit::Set(at) => stage(s, window, target, at),
        Edit::Step { up } => {
            super::act(s, window, target, |forms| {
                // From the exact number the row shows now, typed or saved.
                let from = forms
                    .preview(&target.path)
                    .as_ref()
                    .and_then(rules::level_of);
                let to = match from {
                    Some(from) => from.next_stop(up),
                    None if up => Level::MIN.next_stop(true),
                    None => return false,
                };
                forms.stage_level(&target.path, to)
            });
        }
    }
}

fn stage(s: &mut App, window: WindowId, target: &editing::Target, at: Level) {
    super::act(s, window, target, |forms| {
        forms.stage_level(&target.path, at)
    });
}

/// Whether a press on the control drawn as `target` would still reach its
/// row in `window`, as [`super::act`] asks before it stages anything.
fn still_drawn(s: &App, window: WindowId, target: &editing::Target) -> bool {
    let round = Driver::level_review(&s.data).round(&target.key);
    target.holds(&s.data.settings, round)
        && super::editable(s, window, &target.key)
        && super::drawn_here(s, window, target)
}

fn hold(s: &mut App, window: WindowId, drag: Option<Drag>) {
    if super::views(s, window).level_drag != drag {
        super::views_mut(s, window).level_drag = drag;
    }
}
