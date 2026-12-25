use alfonso_core::model::Agent;
use rune::{El, row};

use super::{ACTIONS, KEYS, genome, shared};
use crate::{
    creatures::{PickerSize, avatar_kind},
    state::App,
};

use super::super::{
    Opened,
    draw::{caption, line},
    rules,
};
use crate::ui::scale::{S4, S12, S16};

pub(in super::super) fn portrait(s: &App, opened: &Opened, agent: &Agent) -> El {
    let (picture, kind) = match &opened.avatar.saved {
        Some(saved) => (
            saved.art.paint(&saved.avatar, PickerSize::Rest),
            avatar_kind(&saved.avatar.wire),
        ),
        None => (
            crate::ui::avatar(s, agent, 46.).label(rules::AVATAR),
            genome(s, agent).and_then(|one| avatar_kind(&one.avatar_type)),
        ),
    };
    row()
        .min_w(0.)
        .shrink()
        .h(48.)
        .center_y()
        .gap(S12)
        .child(picture)
        .children(kind.map(|kind| line(kind.label, 13., s.palette.ink)))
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
        .px(20.)
        .py(S12)
        .gap(S16)
        .child(caption(s, rules::AVATAR).pt(S4))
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
