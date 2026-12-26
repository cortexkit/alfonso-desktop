//! Pictures of the details of an Alfonso that lives on another computer, a
//! paired one whose answers they show. Five cases: everything read; that
//! computer's link down; a read that computer refuses; a change of whom the
//! Alfonso reports to, sent there and waiting; every name at its longest.

use super::{heads, opened_mut, start};
use crate::shown::Shown;
use crate::state::App;

/// The name of the paired computer that holds the Alfonso in these
/// pictures.
const COMPUTER: &str = "vm-scratch";

/// Makes the open details' Alfonso one held on the paired computer
/// `computer`, read from there when `read`, or waiting for its link.
/// Returns its id.
pub(in crate::dialog::details) fn away(s: &mut App, computer: &str, read: bool) -> Option<String> {
    let id = super::super::opened(s, s.windows.first_id())?
        .agent()
        .to_owned();
    let home = s
        .data
        .chat_of(&id)
        .unwrap_or_else(|| ("opencode".into(), "ses_elsewhere".into()));
    s.data.scene_away(&id, computer, read, &home);
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id)
        && let Some(place) = agent.place.as_mut()
    {
        place.status = "held_elsewhere".into();
        place.holder_name = Some(computer.into());
        place.holder_box = Some("5ce5ce5ce5ce5ce5ce5ce5ce5ce5ce00".into());
    }
    Some(id)
}

/// Names the open details' Alfonso `name`, as the dialog and the fleet
/// show it.
pub(in crate::dialog::details) fn rename(s: &mut App, id: &str, name: &str) {
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.name = name.into();
    }
    if let Some(opened) = opened_mut(s, s.windows.first_id()) {
        opened.original.name = name.into();
    }
}

/// What the other computer's Prefrontal answered for what it is made of.
fn made_of(
    s: &mut App,
    id: &str,
    read: Result<alfonso_core::wire::agent_configuration::Configuration, String>,
) {
    Shown::apply(&mut s.data.configurations, |held| {
        held.set(id, read);
        true
    });
}

/// The details as they rest once every read has come from the computer that
/// holds the Alfonso.
pub(in crate::dialog::details) fn rest(s: &mut App) {
    start(s, false, false);
    let Some(id) = away(s, COMPUTER, true) else {
        return;
    };
    rename(s, &id, "BAKERYTEST-B");
    made_of(
        s,
        &id,
        Ok(crate::dialog::persona_config::scenes::sample("fresh")),
    );
}

/// The other computer's link hasn't answered: nothing is read or sent
/// there, so what reads from there waits and its changes are off.
pub(in crate::dialog::details) fn waiting(s: &mut App) {
    start(s, false, false);
    let Some(id) = away(s, COMPUTER, false) else {
        return;
    };
    rename(s, &id, "BAKERYTEST-B");
}

/// The other computer doesn't share what it is made of with this app.
pub(in crate::dialog::details) fn refused(s: &mut App) {
    start(s, false, false);
    let Some(id) = away(s, COMPUTER, true) else {
        return;
    };
    rename(s, &id, "BAKERYTEST-B");
    made_of(s, &id, Err(alfonso_core::wire::not_shared(Some(COMPUTER))));
}

/// A change of whom it reports to, sent to the other computer, waits for
/// the person to confirm it there.
pub(in crate::dialog::details) fn sending(s: &mut App) {
    heads(s, "confirming");
    let Some(id) = away(s, COMPUTER, true) else {
        return;
    };
    made_of(
        s,
        &id,
        Ok(crate::dialog::persona_config::scenes::sample("fresh")),
    );
}

/// Every name at its longest: the Alfonso's and the other computer's.
pub(in crate::dialog::details) fn long(s: &mut App) {
    start(s, false, true);
    let Some(id) = away(s, "build-server-in-the-intercontinental-lab-04", true) else {
        return;
    };
    made_of(
        s,
        &id,
        Ok(crate::dialog::persona_config::scenes::sample("fresh")),
    );
}
