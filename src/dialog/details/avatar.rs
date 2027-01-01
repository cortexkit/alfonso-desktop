use alfonso_core::{
    model::{Agent, Place},
    wire::{agent_details::Avatar, avatars::StoredGenome},
};
use rune::{Key, KeyEvent, LiveRegion, TextEdit, Tx};

use super::{AboutFace, Call, NAME, Opened, Page, RENAME, SAVE, opened, opened_mut, rules, send};
use crate::dialog::avatar_picker::{self as shared, Actions, Artwork, Keys, fill, random_result};
use crate::state::Which;
use crate::ui::setup_offer::OfferedLine;
use crate::{
    creatures::{AVATAR_KINDS, Drawn, PickerSize, avatar_kind},
    state::App,
};

mod draw;
pub(super) use draw::{editor, kind, large, small};

const RANDOMIZE: &str = "details-avatar-randomize";
const CANCEL: &str = "details-cancel-name";

/// The keys of the picker's parts in an Alfonso's details.
const KEYS: Keys = Keys {
    prefix: "details-avatar",
    randomize: RANDOMIZE,
    cancel: CANCEL,
    use_it: SAVE,
};

const ACTIONS: Actions = Actions {
    pick: picked,
    randomize,
    recall,
    cancel,
    use_it: |_, _| {},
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
    edit_place: Option<Place>,
    observed_name: String,
    edit_revision: usize,
}

struct PickerArt {
    old_fingerprint: Option<String>,
    art: Artwork,
    scene: bool,
}

pub(super) struct EditNotes {
    name: Option<OfferedLine>,
    avatar: Option<OfferedLine>,
    name_saved: bool,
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
    if let Some(saved) = &opened.avatar.saved
        && (agent.creature == saved.old_fingerprint || genome(s, agent).is_none())
    {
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
    s.agent(opened.agent()).is_some() || current(s, opened, &opened.original).is_some()
}

pub(super) fn open(s: &mut App, tx: &mut Tx) {
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    // Both changes go to the hub, including for paired Fonsos. A name
    // needs a fleet identity; an avatar also needs a versioned genome.
    let name = s.agent(held.agent()).map(|agent| agent.name.clone());
    let picker = current(s, held, agent).and_then(|present| {
        random_result(rules::AvatarPicker::new(present, &AVATAR_KINDS, |bytes| {
            fill(bytes, 19)
        }))
    });
    if name.is_none() && picker.is_none() {
        return;
    }
    let place = agent.place.clone();
    let observed = agent.name.clone();
    let old_fingerprint = held.avatar.saved.as_ref().map_or_else(
        || agent.creature.clone(),
        |saved| saved.old_fingerprint.clone(),
    );
    let first = picker.as_ref().map(|picker| picker.picked().unwrap_or(0));
    let held = opened_mut(s, tx.window_key()).expect("the avatar row is open");
    held.edit = TextEdit::new(name.as_deref().unwrap_or_default());
    held.edit.anchor = 0;
    held.edit.focus = held.edit.text.len();
    held.change_page(Page::Identity(Box::new(rules::IdentityEdit::new(
        name.is_some(),
        picker,
    ))));
    held.avatar.edit_place = place;
    held.avatar.observed_name = observed;
    held.avatar.picker = first.map(|_| PickerArt {
        old_fingerprint,
        art: Artwork::default(),
        scene: false,
    });
    refresh(s, tx.window_key());
    if name.is_some() {
        crate::ui::focus_when_shown(tx, NAME);
    } else if let Some(at) = first {
        crate::ui::focus_when_shown(tx, tile_key(at));
    }
    tx.instant();
}

fn picker(s: &App, which: impl Which) -> Option<&rules::AvatarPicker> {
    match &opened(s, which)?.page {
        Page::Identity(edit) if !edit.sending() => edit.avatar.as_ref(),
        _ => None,
    }
}

fn picker_mut(s: &mut App, which: impl Which) -> Option<&mut rules::AvatarPicker> {
    match &mut opened_mut(s, which)?.page {
        Page::Identity(edit) if !edit.sending() => edit.avatar.as_mut(),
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
    if let Some(held) = opened_mut(s, tx.window_key()) {
        held.avatar.edit_revision += 1;
    }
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
    if !tx
        .focused()
        .is_some_and(|key| key.starts_with("details-avatar-type-"))
    {
        return false;
    }
    // Up and Down choose the same column in the other row.
    let by = match ev.key {
        Key::Up => -4,
        Key::Down => 4,
        _ => 0,
    };
    if by != 0 {
        if let Some(at) = picker(s, which).and_then(|picker| picker.step(by)) {
            picked(s, at, tx);
            crate::ui::focus(tx, tile_key(at));
        }
        return true;
    }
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

#[derive(Clone, PartialEq, Eq)]
struct DrawnEdit {
    opening: String,
    phase: usize,
    revision: usize,
    place: Option<Place>,
    name: String,
    draft: String,
    fingerprint: Option<String>,
    candidate: Option<Avatar>,
}

fn for_save(s: &App, held: &Opened, edit: &rules::IdentityEdit) -> Option<DrawnEdit> {
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let present = current(s, held, agent);
    let avatar_known = edit.avatar.as_ref().is_none_or(|picker| {
        present.as_ref() == Some(picker.present())
            || held.avatar.picker.as_ref().is_some_and(|art| art.scene)
    });
    let name = edit.current_name(&agent.name);
    if agent.place != held.avatar.edit_place
        || !edit.ready(&held.edit.text, &agent.name, avatar_known)
    {
        return None;
    }
    Some(DrawnEdit {
        opening: held.opening.clone(),
        phase: held.phase,
        revision: held.avatar.edit_revision,
        place: agent.place.clone(),
        name: name.to_owned(),
        draft: held.edit.text.trim().to_owned(),
        fingerprint: agent.creature.clone(),
        candidate: edit.avatar.as_ref().map(|p| p.candidate().clone()),
    })
}

fn save(s: &mut App, tx: &mut Tx, drawn: Option<&DrawnEdit>) {
    let Some(drawn) = drawn else { return };
    let Some(held) = opened(s, tx.window_key()) else {
        return;
    };
    let Page::Identity(edit) = &held.page else {
        return;
    };
    if for_save(s, held, edit).as_ref() != Some(drawn) {
        return;
    }
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let observed_name = agent.name.clone();
    let Some(write) = edit.write(
        held.agent(),
        &held.edit.text,
        &observed_name,
        true,
        super::outbox::new_id,
    ) else {
        return;
    };
    let notes = draw::notes(s, &held.edit.text, edit);
    if !s.allows(SAVE, &write.operation(), tx) {
        return;
    }
    let held = opened_mut(s, tx.window_key()).expect("the identity editor is open");
    held.avatar.observed_name = observed_name;
    held.avatar.edit_revision += 1;
    if let Page::Identity(edit) = &mut held.page {
        edit.start(&held.edit.text, &write);
    }
    let which = s.windows.id_of(tx.window_key());
    super::start_about_feedback(s, which, AboutFace::Identity(notes), tx);
    send(s, Call::Identity(Box::new(write)), tx);
}

fn refresh(s: &mut App, which: impl Which) {
    let Some(held) = opened(s, which) else { return };
    let Page::Identity(edit) = &held.page else {
        return;
    };
    let Some(picker) = &edit.avatar else { return };
    let plans = shared::wanted(picker);
    let scale = s.creatures.drawn_scale();
    let wake = s.poll_waker();
    if let Some(picker) = opened_mut(s, which).and_then(|held| held.avatar.picker.as_mut()) {
        picker.art.start(plans, scale, wake);
    }
}

fn applied(s: &mut App, which: impl Which, avatar: Avatar) {
    let scale = s.creatures.drawn_scale();
    let wake = s.poll_waker();
    let held = opened_mut(s, which).expect("the dialog received the avatar reply");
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
}

pub(super) fn answered(
    s: &mut App,
    which: impl Which,
    answer: super::source::SavedIdentity,
    tx: &mut Tx,
) -> bool {
    let Some(held) = opened(s, which) else {
        return false;
    };
    let observed = held.avatar.observed_name.clone();
    let complete = answer.saved();
    let held = opened_mut(s, which).expect("the dialog received its identity reply");
    let Page::Identity(edit) = &mut held.page else {
        return false;
    };
    if let Some((req, result)) = answer.write.name.zip(answer.name) {
        edit.finish_name(&req, result, &observed);
    }
    let avatar = answer
        .write
        .avatar
        .and_then(|req| edit.finish_avatar(&req, answer.avatar));
    if let Some(avatar) = avatar {
        applied(s, which, avatar);
    }
    if complete {
        opened_mut(s, which)
            .expect("the identity editor is open")
            .change_page(Page::Rows);
        crate::ui::focus_when_shown(tx, RENAME);
    }
    true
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
    let observed = observe(s, which);
    let large = poll_large(s, which);
    poll_small(s, which) || large || observed
}

fn observe(s: &mut App, which: impl Which) -> bool {
    let Some(held) = opened(s, which) else {
        return false;
    };
    let Page::Identity(edit) = &held.page else {
        return false;
    };
    if edit.sending() || held.avatar.picker.as_ref().is_some_and(|art| art.scene) {
        return false;
    }
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let place_changed = agent.place != held.avatar.edit_place;
    let present = current(s, held, agent).filter(|present| {
        edit.avatar
            .as_ref()
            .is_some_and(|picker| picker.present() != present)
    });
    let name = &agent.name;
    let name_changed = *name != held.avatar.observed_name || edit.name_needs_observation(name);
    if !name_changed && !place_changed && present.is_none() {
        return false;
    }
    let (name, fingerprint, place) = (name.clone(), agent.creature.clone(), agent.place.clone());
    let held = opened_mut(s, which).expect("the identity editor is open");
    let Page::Identity(edit) = &mut held.page else {
        unreachable!()
    };
    // Both writes still belong to the same hub after a move, but a Save
    // drawn for the previous place must not spend its press.
    held.avatar.edit_place = place;
    held.avatar.edit_revision += 1;
    if name_changed {
        let untouched = !edit.name_differs(&held.edit.text, &held.avatar.observed_name);
        edit.observed_name(&name);
        if untouched && edit.name.is_some() && held.edit.text != edit.current_name(&name) {
            held.edit = TextEdit::new(edit.current_name(&name));
            held.edit.anchor = 0;
            held.edit.focus = held.edit.text.len();
        }
        held.avatar.observed_name = name;
    }
    if let Some(present) = present {
        edit.avatar
            .as_mut()
            .expect("the editor has a picker")
            .observed(present);
        if let Some(art) = &mut held.avatar.picker {
            art.old_fingerprint = fingerprint;
        }
        refresh(s, which);
    }
    true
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
    let Some(before) = opened(s, s.windows.first_id()) else {
        return;
    };
    let agent = s.agent(before.agent()).unwrap_or(&before.original);
    let name = agent.name.clone();
    let place = agent.place.clone();
    let held = opened_mut(s, s.windows.first_id()).expect("the scene opened the details dialog");
    let mut art = Artwork::default();
    if ready {
        art.scene(shared::wanted(&picker));
    }
    held.edit = TextEdit::new(name);
    held.change_page(Page::Identity(Box::new(rules::IdentityEdit::new(
        true,
        Some(picker),
    ))));
    held.avatar.edit_place = place;
    held.avatar.picker = Some(PickerArt {
        old_fingerprint: None,
        art,
        scene: true,
    });
}

#[cfg(test)]
tests_in! { details: mod tests; }
