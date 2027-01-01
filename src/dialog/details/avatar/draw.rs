use alfonso_core::model::Agent;
use rune::{El, Key, Mods, col, row, text};

use super::{
    ACTIONS, CANCEL, DrawnEdit, KEYS, NAME, RANDOMIZE, SAVE, for_save, genome, save, shared,
};
use crate::{
    creatures::{Drawn, PickerSize, avatar_kind},
    state::App,
};

use super::super::{AboutFace, Opened, Page, draw, opened_mut, rules};
use super::EditNotes;
use crate::dialog::Weight;
use crate::state::InWindow;
use crate::ui::scale::{S2, S4, S6, S8, S10, S16, TEXT};
use crate::ui::setup_offer::{self, OfferedLine};

const NAME_SETUP: &str = "details-rename-setup-operator-prompt";
const AVATAR_SETUP: &str = "avatar-picker-setup-operator-prompt";

/// The avatar at the start of a card's row: the one just saved until the
/// app's usual picture of the Alfonso has caught up with it.
pub(in super::super) fn small(s: &App, opened: &Opened, agent: &Agent) -> El {
    match &opened.avatar.saved {
        Some(saved) => saved
            .art
            .paint(&saved.avatar, PickerSize::Rest)
            .size(36., 36.),
        None => crate::ui::avatar(s, agent, 36.).a11y_hidden(),
    }
}

/// The large avatar over the list of pages. Until it is drawn at its size,
/// and for an Alfonso whose avatar this app can't draw anew, the app's usual
/// picture stands in.
pub(in super::super) fn large(s: &App, opened: &Opened, agent: &Agent, size: PickerSize) -> El {
    let side = f32::from(size.points());
    let avatar = super::drawn_anew(s, opened, agent);
    if let Some(avatar) = avatar.filter(|avatar| opened.avatar.large.has(avatar, size)) {
        return opened.avatar.large.paint(&avatar, size);
    }
    let usual = s.creatures.of(
        agent,
        s.avatar_mood(agent),
        s.fleet_model().source,
        f32::from(PickerSize::Rest.points()),
    );
    match usual {
        Drawn::Picture(image) => crate::ui::avatar_picture(image, side).a11y_hidden(),
        Drawn::NotYet | Drawn::None | Drawn::Cannot => row()
            .size(side, side)
            .center()
            .child(crate::ui::avatar(s, agent, 46.))
            .a11y_hidden(),
    }
}

/// What kind of creature the Alfonso is, by its avatar.
pub(in super::super) fn kind(s: &App, opened: &Opened, agent: &Agent) -> Option<&'static str> {
    let kind = match &opened.avatar.saved {
        Some(saved) => avatar_kind(&saved.avatar.wire),
        None => genome(s, agent).and_then(|one| avatar_kind(&one.avatar_type)),
    };
    kind.map(|kind| kind.label)
}

/// A name field and radio group share the right column; the preview sits to
/// their left visually but its button comes after them in Tab order.
pub(in super::super) fn editor(s: &InWindow, opened: &Opened, edit: &rules::IdentityEdit) -> El {
    let drawn = for_save(s, opened, edit);
    let parts = edit
        .avatar
        .as_ref()
        .zip(opened.avatar.picker.as_ref())
        .map(|(picker, art)| shared::Editor {
            guard: None,
            prompt: s.data.operator_prompt(),
            selectable: !edit.sending(),
            picker,
            art: &art.art,
            keys: &KEYS,
            actions: ACTIONS,
        });
    let current;
    let (notes, feedback) = match &opened.about_face {
        Some(AboutFace::Identity(notes)) if edit.sending() => (notes, opened.about_feedback),
        _ => {
            current = notes(s, &opened.edit.text, edit);
            (&current, crate::ui::action::Waiting::Ready)
        }
    };
    let name = edit
        .name
        .as_ref()
        .map(|_| name_field(s, opened, edit, notes.name.as_ref(), drawn.clone()));
    let types = parts.as_ref().map(|parts| {
        let drawn = drawn.clone();
        shared::types(s, parts, true)
            .on_key(move |s, ev, tx| save_on_return(s, ev, tx, drawn.as_ref()))
    });
    let preview = parts.as_ref().map(|parts| {
        col()
            .w(shared::PREVIEW_SIDE)
            .items_center()
            .gap(S10)
            .child(shared::preview(s, parts))
            .child(
                draw::button(
                    s,
                    RANDOMIZE,
                    rules::RANDOMIZE,
                    Weight::Plain,
                    parts.picker.picked().is_some() && !edit.sending(),
                    super::randomize,
                )
                .control,
            )
            .pin(Some(0.), Some(0.), None, None)
    });
    let content = row()
        .w_full()
        .min_w(0.)
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(S6)
                .pl(if preview.is_some() {
                    shared::PREVIEW_SIDE + S16
                } else {
                    0.
                })
                .children(name)
                .children(types),
        )
        .children(preview);
    col()
        .key("details-name-row")
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S16)
        .gap(S8)
        .child(content)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .child(
                    avatar_notice(s, notes.name_saved, notes.avatar.as_ref())
                        .opacity(if edit.sending() { 0.55 } else { 1. })
                        .grow(1.)
                        .shrink()
                        .min_w(0.),
                )
                .children(
                    [(&notes.name, NAME_SETUP), (&notes.avatar, AVATAR_SETUP)]
                        .into_iter()
                        .find(|(note, _)| note.as_ref().is_some_and(|note| note.button))
                        .map(|(_, key)| setup_button(s, key, !edit.sending())),
                )
                .child(
                    draw::button(s, CANCEL, rules::CANCEL, Weight::Plain, true, super::cancel)
                        .control,
                )
                .child(
                    draw::feedback_action(
                        s,
                        SAVE,
                        (
                            alfonso_core::panes::hire::SAVE,
                            alfonso_core::panes::persona_config::SAVING,
                        ),
                        Weight::Primary,
                        drawn.is_some(),
                        feedback,
                        move |s, tx| save(s, tx, drawn.as_ref()),
                    )
                    .control,
                ),
        )
}

pub(super) fn notes(s: &App, draft: &str, edit: &rules::IdentityEdit) -> EditNotes {
    let prompt = s.data.operator_prompt();
    let name = edit.name.as_ref().and_then(|name| {
        let error = name.error_with_prompt(draft, prompt)?;
        Some(offered_note(s, &error, name.cannot_ask(), false))
    });
    let avatar = edit.avatar.as_ref().and_then(|picker| {
        let error = picker.note_with_prompt(prompt)?;
        Some(offered_note(
            s,
            &error,
            picker.cannot_ask(),
            edit.name_saved,
        ))
    });
    EditNotes {
        name,
        avatar,
        name_saved: edit.name_saved,
    }
}

fn name_field(
    s: &InWindow,
    opened: &Opened,
    edit: &rules::IdentityEdit,
    note: Option<&OfferedLine>,
    drawn: Option<DrawnEdit>,
) -> El {
    let which = s.id();
    let field = draw::field(s, opened, NAME, rules::NAME, "")
        .disabled(edit.sending())
        .on_input_key(move |s, ev, tx| save_on_return(s, ev, tx, drawn.as_ref()))
        .on_input_change(move |s: &mut App, _| {
            if let Some(held) = opened_mut(s, which)
                && let Page::Identity(edit) = &mut held.page
                && let Some(name) = &mut edit.name
            {
                name.edited(&held.edit.text);
                held.avatar.edit_revision += 1;
            }
        });
    col()
        .min_w(0.)
        .gap(S4)
        .child(
            text(rules::NAME.to_uppercase())
                .font(shared::PICKER_HEADLINE)
                .color(s.palette.ink_3),
        )
        .child(row().w_full().min_w(0.).child(field))
        .child(
            col()
                .h(S8 + S6)
                .shrink_by(0.)
                .min_w(0.)
                .opacity(if edit.sending() { 0.55 } else { 1. })
                .children(note.map(|note| notice(s, "details-name-notice", &note.words))),
        )
}

fn avatar_notice(s: &InWindow, name_saved: bool, note: Option<&OfferedLine>) -> El {
    col()
        .h(S16 + S16)
        .shrink_by(0.)
        .gap(S2)
        .children(name_saved.then(|| draw::line(rules::NAME_SAVED, TEXT.size, s.palette.ink_2)))
        .children(note.map(|note| notice(s, "details-avatar-notice", &note.words)))
}

fn offered_note(s: &App, error: &str, cannot_ask: bool, name_saved: bool) -> OfferedLine {
    let mut line = if cannot_ask {
        let first = alfonso_core::wire::projects::presence_words(
            alfonso_core::wire::projects::PRESENCE_UNAVAILABLE,
        )
        .unwrap_or("");
        setup_offer::cannot_ask(s, first, error)
    } else {
        OfferedLine::unchanged(error)
    };
    if name_saved {
        line.words = line
            .words
            .replace("nothing was changed", "the avatar wasn’t changed");
    }
    line
}

fn notice(s: &InWindow, key: &'static str, words: &str) -> El {
    crate::ui::refusal_text(words, !s.windows.get(s.id()).gate.looks_only(), |words| {
        draw::line(words, TEXT.size, s.palette.danger)
    })
    .key(key)
    .help(words)
}

fn setup_button(s: &InWindow, key: &'static str, enabled: bool) -> El {
    use alfonso_core::{panes::setup::operator_prompt, setup::inputs::Entry};

    // Keep the offer by the footer buttons so it can't displace the name
    // field or the types when the computer first refuses the request.
    draw::button(
        s,
        key,
        operator_prompt::BUTTON,
        Weight::Plain,
        enabled,
        move |s, tx| {
            crate::dialog::setup::start(s, Entry::OperatorPrompt, key, tx);
        },
    )
    .control
}

fn save_on_return(
    s: &mut App,
    ev: &rune::KeyEvent,
    tx: &mut rune::Tx,
    drawn: Option<&DrawnEdit>,
) -> bool {
    if ev.key != Key::Enter || ev.mods != Mods::default() {
        return false;
    }
    if !tx.key_repeat() {
        save(s, tx, drawn);
    }
    true
}
