use alfonso_core::model::Agent;
use rune::{El, row};

use super::{ACTIONS, KEYS, genome, shared};
use crate::{
    creatures::{Drawn, PickerSize, avatar_kind},
    state::App,
};

use super::super::{Opened, rules};
use crate::ui::scale::S16;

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

/// The avatar row opened into the picker, which the hire form and the
/// import's project page share.
pub(in super::super) fn editor(
    s: &crate::state::InWindow,
    opened: &Opened,
    picker: &rules::AvatarPicker,
) -> El {
    let art = &opened
        .avatar
        .picker
        .as_ref()
        .expect("the avatar page has artwork")
        .art;
    row()
        .key("details-avatar-row")
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S16)
        .child(shared::editor(
            s,
            shared::Editor {
                guard: None,
                prompt: s.data.operator_prompt(),
                selectable: !s.windows.get(s.id()).gate.looks_only(),
                picker,
                art,
                keys: &KEYS,
                actions: ACTIONS,
            },
        ))
}
