use alfonso_core::{
    model::Agent,
    wire::{agent_details::Avatar, avatars::StoredGenome},
};
use rune::{KeyEvent, LiveRegion, Tx};

use super::{Call, Opened, Page, opened, opened_mut, rules, send};
use crate::dialog::avatar_picker::{self as shared, Actions, Artwork, Keys, fill, random_result};
use crate::state::Which;
use crate::{
    creatures::{AVATAR_KINDS, Drawn, PickerSize, avatar_kind},
    state::App,
};

mod draw;
pub(super) use draw::{editor, kind, large, small};

pub(super) const CHANGE: &str = "details-change-avatar";
const RANDOMIZE: &str = "details-avatar-randomize";
const CANCEL: &str = "details-avatar-cancel";
const USE: &str = "details-avatar-use";

/// The keys of the picker's parts in an Alfonso's details.
const KEYS: Keys = Keys {
    prefix: "details-avatar",
    randomize: RANDOMIZE,
    cancel: CANCEL,
    use_it: USE,
};

/// What the picker's controls do in an Alfonso's details: Use this avatar
/// sends the change, and Cancel goes back to the rows.
const ACTIONS: Actions = Actions {
    pick: picked,
    randomize,
    recall,
    cancel,
    use_it: use_avatar,
};

#[derive(Default)]
pub(super) struct State {
    picker: Option<PickerArt>,
    saved: Option<Saved>,
    /// The large picture in the column of the window with pages, at both its
    /// sizes. No other pane shows an Alfonso as large, so it isn't among the
    /// pictures the app draws of each.
    large: Artwork,
    large_of: Option<Avatar>,
}

struct PickerArt {
    old_fingerprint: Option<String>,
    art: Artwork,
    scene: bool,
}

struct Saved {
    old_fingerprint: Option<String>,
    avatar: Avatar,
    art: Artwork,
}

impl State {
    pub(super) fn close_picker(&mut self) {
        self.picker = None;
    }
}

fn genome<'a>(s: &'a App, agent: &Agent) -> Option<&'a StoredGenome> {
    let (fingerprint, genome) = s.data.genomes.by_agent.get(&agent.id)?;
    (agent.creature.as_ref() == Some(fingerprint)).then_some(genome)
}

fn current(s: &App, opened: &Opened, agent: &Agent) -> Option<Avatar> {
    if let Some(saved) = &opened.avatar.saved {
        return Some(saved.avatar.clone());
    }
    let genome = genome(s, agent)?;
    Some(Avatar {
        wire: genome.avatar_type.clone(),
        version: genome.version?,
        genome: hex::decode(genome.genome.trim()).ok()?.into(),
    })
}

pub(super) fn can_change(s: &App, opened: &Opened) -> bool {
    let agent = s.agent(opened.agent()).unwrap_or(&opened.original);
    opened.avatar.saved.is_some() || genome(s, agent).is_some_and(|one| one.version.is_some())
}

pub(super) fn open(s: &mut App, tx: &mut Tx) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let Some(present) = current(s, held, agent) else {
        return;
    };
    let old_fingerprint = held.avatar.saved.as_ref().map_or_else(
        || agent.creature.clone(),
        |saved| saved.old_fingerprint.clone(),
    );
    let Some(picker) = random_result(rules::AvatarPicker::new(present, &AVATAR_KINDS, |bytes| {
        fill(bytes, 19)
    })) else {
        return;
    };
    let first = picker.picked().unwrap_or(0);
    let held = opened_mut(s, tx.window_key()).expect("the avatar row is open");
    held.change_page(Page::Avatar(picker));
    held.avatar.picker = Some(PickerArt {
        old_fingerprint,
        art: Artwork::default(),
        scene: false,
    });
    refresh(s, tx.window_key());
    crate::ui::focus_when_shown(tx, tile_key(first));
    tx.instant();
}

fn picker(s: &App, which: impl Which) -> Option<&rules::AvatarPicker> {
    match &opened(s, which)?.page {
        Page::Avatar(picker) => Some(picker),
        _ => None,
    }
}

fn picker_mut(s: &mut App, which: impl Which) -> Option<&mut rules::AvatarPicker> {
    match &mut opened_mut(s, which)?.page {
        Page::Avatar(picker) => Some(picker),
        _ => None,
    }
}

fn tile_key(at: usize) -> String {
    KEYS.tile(at)
}

fn picked(s: &mut App, at: usize, tx: &mut Tx) {
    if picker(s, tx.window_key()).is_some_and(|held| !held.sending() && held.picked() != Some(at))
        && picker_mut(s, tx.window_key()).is_some_and(|picker| picker.pick(at))
    {
        changed(s, tx);
    }
}

fn randomize(s: &mut App, tx: &mut Tx) {
    let Some(held) =
        picker(s, tx.window_key()).filter(|held| held.picked().is_some() && !held.sending())
    else {
        return;
    };
    let seed = held.candidate().genome[0].wrapping_add(1);
    let picker = picker_mut(s, tx.window_key()).expect("the picker is open");
    if random_result(picker.randomize(|bytes| fill(bytes, seed))) == Some(true) {
        changed(s, tx);
    }
}

fn recall(s: &mut App, at: usize, tx: &mut Tx) {
    if picker(s, tx.window_key()).is_some_and(|held| !held.sending() && at < held.earlier().len())
        && picker_mut(s, tx.window_key()).is_some_and(|picker| picker.recall(at))
    {
        changed(s, tx);
    }
}

fn cancel(s: &mut App, tx: &mut Tx) {
    super::back(s, tx);
}

fn changed(s: &mut App, tx: &mut Tx) {
    if let Some(kind) =
        picker(s, tx.window_key()).and_then(|held| avatar_kind(&held.candidate().wire))
    {
        tx.announce(
            format!("{}: {}", rules::AVATAR, kind.label),
            LiveRegion::Polite,
        );
    }
    refresh(s, tx.window_key());
    tx.instant();
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    shared::key(
        s,
        ev,
        tx,
        |s, by| {
            picker(s, which)
                .filter(|held| !held.sending())
                .and_then(|held| held.step(by))
        },
        &KEYS,
        ACTIONS,
    )
}

fn use_avatar(s: &mut App, tx: &mut Tx) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    let Some((op, request)) = picker(s, tx.window_key())
        .and_then(|picker| picker.request(held.agent(), super::outbox::new_id))
    else {
        return;
    };
    if !s.allows(USE, &op, tx) {
        return;
    }
    picker_mut(s, tx.window_key())
        .expect("the picker is open")
        .start(request.clone());
    send(s, Call::Agent(request), tx);
}

fn refresh(s: &mut App, which: impl Which) {
    let Some(held) = picker(s, which) else { return };
    let plans = shared::wanted(held);
    let scale = s.creatures.drawn_scale();
    let wake = s.poll_waker();
    if let Some(picker) = opened_mut(s, which).and_then(|held| held.avatar.picker.as_mut()) {
        picker.art.start(plans, scale, wake);
    }
}

pub(super) fn applied(s: &mut App, avatar: Avatar, tx: &mut Tx) {
    let scale = s.creatures.drawn_scale();
    let wake = s.poll_waker();
    let held = opened_mut(s, tx.window_key()).expect("the dialog received the avatar reply");
    let picker = held
        .avatar
        .picker
        .as_ref()
        .expect("the picker sent the write");
    let picture = shared::Picture(avatar.clone(), PickerSize::Rest);
    let mut art = Artwork::default();
    art.start(vec![picture], scale, wake);
    held.avatar.saved = Some(Saved {
        old_fingerprint: picker.old_fingerprint.clone(),
        avatar,
        art,
    });
    held.change_page(Page::Rows);
    crate::ui::focus_when_shown(tx, CHANGE);
}

/// The avatar the large picture is drawn from. The sample's creatures are
/// finished drawings that no stored avatar gives, except one just picked.
fn drawn_anew(s: &App, opened: &Opened, agent: &Agent) -> Option<Avatar> {
    let sample = s.fleet_model().source == alfonso_core::model::Source::Sample;
    (!sample || opened.avatar.saved.is_some())
        .then(|| current(s, opened, agent))
        .flatten()
}

/// Has the large picture follow the Alfonso's avatar and the screen's scale.
fn poll_large(s: &mut App, which: impl Which) -> bool {
    let Some(held) = opened(s, which) else {
        return false;
    };
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let now = drawn_anew(s, held, agent);
    let scale = s.creatures.drawn_scale();
    let state = &held.avatar;
    let arrivals = state.large.arrivals();
    let due = now.is_some() && (now != state.large_of || state.large.scale() != scale);
    if !due && arrivals.is_empty() {
        return false;
    }
    let wake = s.poll_waker();
    let state = &mut opened_mut(s, which).expect("the details are open").avatar;
    state.large.take(arrivals);
    if let Some(avatar) = now.filter(|_| due) {
        let sizes = [PickerSize::Portrait, PickerSize::LowPortrait];
        let wanted = sizes.map(|size| shared::Picture(avatar.clone(), size));
        state.large.start(wanted.into(), scale, wake);
        state.large_of = Some(avatar);
    }
    true
}

pub(super) fn poll(s: &mut App, which: impl Which) -> bool {
    let large = poll_large(s, which);
    poll_small(s, which) || large
}

fn poll_small(s: &mut App, which: impl Which) -> bool {
    let Some(held) = opened(s, which) else {
        return false;
    };
    let picker_images = held
        .avatar
        .picker
        .as_ref()
        .map_or_else(Vec::new, |picker| picker.art.arrivals());
    let saved = held.avatar.saved.as_ref();
    let caught_up = saved.is_some_and(|saved| {
        s.agent(held.agent()).is_some_and(|agent| {
            // The row shows the avatar the write's reply returned until the
            // app's usual path has caught up: Entorhinal's identity watch
            // reports the Alfonso's new avatar, the app reads its genome, and
            // the picture every pane uses is drawn from it.
            agent.creature != saved.old_fingerprint
                && genome(s, agent).is_some()
                && matches!(
                    s.creatures.of(
                        agent,
                        s.avatar_mood(agent),
                        s.fleet_model().source,
                        f32::from(PickerSize::Rest.points())
                    ),
                    Drawn::Picture(_) | Drawn::Cannot
                )
        })
    });
    let saved_images = saved
        .filter(|_| !caught_up)
        .map_or_else(Vec::new, |saved| saved.art.arrivals());
    let rescale = held
        .avatar
        .picker
        .as_ref()
        .is_some_and(|picker| !picker.scene && picker.art.scale() != s.creatures.drawn_scale());
    let changed = !picker_images.is_empty() || !saved_images.is_empty() || caught_up;
    if changed {
        let held = opened_mut(s, which).expect("the dialog received pictures");
        if let Some(picker) = &mut held.avatar.picker {
            picker.art.take(picker_images);
        }
        if caught_up {
            held.avatar.saved = None;
        } else if let Some(saved) = &mut held.avatar.saved {
            saved.art.take(saved_images);
        }
    }
    if rescale {
        refresh(s, which);
    }
    changed || rescale
}

pub(super) fn scene(s: &mut App, picker: rules::AvatarPicker, ready: bool) {
    let held = opened_mut(s, s.windows.first_id()).expect("the scene opened the details dialog");
    let mut art = Artwork::default();
    if ready {
        art.scene(shared::wanted(&picker));
    }
    held.change_page(Page::Avatar(picker));
    held.avatar.picker = Some(PickerArt {
        old_fingerprint: None,
        art,
        scene: true,
    });
}

#[cfg(all(test, tests_in = "details"))]
mod tests;
