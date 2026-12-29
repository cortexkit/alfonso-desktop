use rune::{El, Tx, auto_grow, col, text, text_input};

use super::{AGAIN, CHECK, FIELD, Opened, SAVE, Stage, again, get_mut, plan, save, source};
use crate::dialog::{Foot, FootAction, Frame, Ground, Head, Weight};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size};
use crate::ui::scale::{RADIUS_CONTROL, S10, S16, S24, TEXT};

// The sheet covers About, so the stack takes one inset off each side.
const WIDTH: f32 = 746. + 2. * S24;
const HEIGHT: f32 = 154.;

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let title = format!("Change {}’s instructions", opened.name);
    let mut body = col().w_full().min_w(0.).padding(S24).pt(S16).gap(S16);
    let window = s.id();
    let id = &opened.id;
    let line = |words: String| {
        text(words)
            .font(TEXT)
            .color(p.ink)
            .min_w(0.)
            .wrap_anywhere()
    };
    if let Some(ready) = &opened.ready {
        if !matches!(opened.stage, Stage::HalfDone(_) | Stage::Assigning) {
            body = body.child(line(ready.loaded.note(&opened.name)));
        }
        let editable = matches!(opened.stage, Stage::Ready);
        let edit = text_input(&opened.edit, TEXT)
            .key(FIELD)
            .label(format!("Instructions for {}", opened.name))
            .w_full()
            .min_w(0.)
            .color(p.ink)
            .caret(p.ink, p.text_selection)
            .return_inserts_newline(true)
            .read_only(!editable)
            .no_focus_ring()
            .on_edit({
                let id = id.clone();
                move |s: &mut App| {
                    s.editor_or_spare(|s| {
                        get_mut(s, window, &id)
                            .filter(|opened| matches!(opened.stage, Stage::Ready))
                            .map(|opened| &mut opened.edit)
                    })
                }
            });
        body = body.child(
            col()
                .w_full()
                .min_w(0.)
                .h(HEIGHT)
                .padding(S10)
                .radius(RADIUS_CONTROL)
                .fill(p.raised)
                .border(1., p.control_rule)
                .border_layout()
                .focus_visible_within_ring(2., 0., p.control_ring)
                .child(auto_grow(edit, 7, 7)),
        );
    }
    let notice = match &opened.stage {
        Stage::Reading => Some("Reading the instructions…".into()),
        Stage::ReadFailed => Some("Alfonso couldn’t read the instructions.".into()),
        Stage::Ready => opened.problem.map(str::to_owned),
        Stage::Saving => Some("Saving the instructions…".into()),
        Stage::Checking => Some("Checking whether the instructions were saved…".into()),
        Stage::Unconfirmed(_) => {
            Some("Alfonso couldn’t confirm that the instructions were saved.".into())
        }
        Stage::HalfDone(_) => opened
            .ready
            .as_ref()
            .map(|ready| ready.loaded.half_done(&opened.name)),
        Stage::Assigning => Some(format!("Giving {} the saved instructions…", opened.name)),
        Stage::Done => None,
    };
    if let Some(notice) = notice {
        body = body.child(line(notice).role("status"));
    }
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.actions.push(button(
        s,
        "fonso-instructions-cancel",
        "Cancel",
        Weight::Plain,
        true,
        super::super::close_pressed,
    ));
    let action = match &opened.stage {
        Stage::ReadFailed | Stage::HalfDone(_) => {
            let id = id.clone();
            button(
                s,
                AGAIN,
                "Try again",
                Weight::Primary,
                true,
                move |s, tx| again(s, window, &id, tx),
            )
        }
        Stage::Unconfirmed(_) | Stage::Checking => {
            let id = id.clone();
            button(
                s,
                CHECK,
                "Check again",
                Weight::Primary,
                matches!(opened.stage, Stage::Unconfirmed(_)),
                move |s, _| source::check(s, window, &id),
            )
        }
        _ => {
            let id = id.clone();
            let drawn = opened.edit.text.clone();
            button(
                s,
                SAVE,
                &format!("Save for {}", opened.name),
                Weight::Primary,
                plan(s, opened).is_some(),
                move |s, tx| save(s, window, &id, &drawn, tx),
            )
        }
    };
    foot.actions.push(action);
    Frame {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

fn button(
    s: &InWindow,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, label, weight, Size::Form, None, 280.);
    let control = action::button(p, label, weight, Size::Form, enabled).key(key);
    let control: El = if enabled {
        crate::ui::pressable(control, press)
    } else {
        control
    };
    FootAction::fixed(control, width)
}
