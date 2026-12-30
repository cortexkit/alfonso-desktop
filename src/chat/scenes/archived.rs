use alfonso_core::model::Place;
use alfonso_core::wire::archive::{File, Listing, Protection};

use crate::state::App;

pub(crate) const FILE: &str = "quinn-archive";
pub(crate) const WHEN: i64 = 1_794_578_880_000; // 13 November 2026, 14:08 UTC
pub(crate) const COMPUTER: &str = "Kitchen table";

pub(crate) enum FilePlace {
    Here,
    Elsewhere,
    NoFile,
}

pub(crate) fn place(agent: &str, file: &str, origin: Option<&str>) -> Place {
    Place {
        agent_id: agent.into(),
        status: "archived".into(),
        holder_name: None,
        holder_box: None,
        archive_id: Some(file.into()),
        archived_on: None,
        archived_on_name: origin.map(str::to_owned),
        stale: false,
        moving: None,
    }
}

pub(crate) fn file(id: &str) -> File {
    File {
        archive_id: id.into(),
        created_at: WHEN,
        size: 1024,
        protection: Protection::AccountKeys,
        locked: false,
        label: None,
        reason: None,
        spent: false,
    }
}

pub(crate) fn listing(archives: Vec<File>) -> Listing {
    Listing {
        protection: Protection::AccountKeys,
        archives,
    }
}

pub(crate) fn scene(s: &mut App, file_place: FilePlace) {
    if !s.sample() {
        return;
    }
    s.pin_sample_time(WHEN + 3_600_000);
    let Some(id) = super::show(s) else {
        return;
    };
    let origin = match file_place {
        FilePlace::Here => Some(COMPUTER),
        FilePlace::Elsewhere => Some("Workshop"),
        FilePlace::NoFile => None,
    };
    let archives = match file_place {
        FilePlace::Here => vec![file(FILE)],
        _ => vec![],
    };
    let place = place(&id, FILE, origin);
    s.data.places.by_agent.insert(id.clone(), place.clone());
    s.data.archive_fleet.listing = Some(listing(archives));
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.name = if matches!(file_place, FilePlace::NoFile) {
            "Quinn from the extraordinarily long Orchard project at the far end of the kitchen table"
        } else {
            "Quinn"
        }.into();
        agent.project = "Orchard".into();
        agent.place = Some(place);
    }
}
