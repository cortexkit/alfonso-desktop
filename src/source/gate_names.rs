//! The names the app shows for the ids an operation carries, for the
//! question the computer asks before an assistive press may do it
//! ([`alfonso_core::gate_words`]).

use alfonso_core::gate_words::{Names as Words, Thing, names};
use alfonso_core::wire::device_approvals::Kind;

use crate::state::App;

pub(super) struct Names<'a>(pub(super) &'a App);

impl Words for Names<'_> {
    fn name(&self, thing: Thing, target: &str) -> Option<String> {
        let s = self.0;
        let data = &s.data;
        match thing {
            Thing::Computer => computer(s, target),
            Thing::Fonso => s
                .model
                .agents
                .iter()
                .find(|agent| names(target, &agent.id))
                .map(|agent| agent.name.clone()),
            Thing::Project => data
                .projects
                .registry
                .as_ref()?
                .projects
                .as_ref()?
                .iter()
                .find(|project| project.id().is_some_and(|id| names(target, id)))
                .map(|project| project.name.clone()),
            Thing::Workspace => data
                .projects
                .registry
                .as_ref()?
                .workspaces
                .as_ref()?
                .iter()
                .find(|workspace| {
                    workspace
                        .workspace_id
                        .as_deref()
                        .is_some_and(|id| names(target, id))
                })
                .map(|workspace| workspace.name.clone()),
            // A room without a title has its id in the title's place.
            Thing::Room => data
                .rooms
                .rows
                .values()
                .find(|room| names(target, &room.id) && room.title != room.id)
                .map(|room| room.title.clone()),
            Thing::Request => data
                .device_approvals
                .read
                .as_ref()?
                .as_ref()
                .ok()?
                .iter()
                .find(|card| card.id == target)
                .map(|card| match card.kind {
                    Kind::Join => card.device_name.clone(),
                    Kind::Removal => format!("the removal of {}", card.device_name),
                }),
        }
    }
}

/// The computer or other device that `target` names first, as the Computers
/// page calls it.
fn computer(s: &App, target: &str) -> Option<String> {
    let held = &s.data.computers;
    let listed = held
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .into_iter()
        .flat_map(|list| &list.devices)
        .map(|device| (device.fingerprint.as_str(), device.name.as_str()));
    let known = held
        .inventory
        .iter()
        .flat_map(|inventory| &inventory.devices)
        .filter_map(|device| Some((device.fingerprint.as_str(), device.name.as_deref()?)));
    let open = s
        .data
        .remote_pairing
        .candidates
        .iter()
        .flatten()
        .map(|candidate| (candidate.fingerprint.as_str(), candidate.name.as_str()));
    listed
        .chain(known)
        .chain(open)
        .filter(|(id, name)| names(target, id) && !name.is_empty())
        .min_by_key(|(id, _)| target.find(id))
        .map(|(_, name)| name.to_owned())
}
