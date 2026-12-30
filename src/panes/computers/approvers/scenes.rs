use crate::state::App;
use alfonso_core::wire::approvers::{
    ApproverDevice, ApproverList, ApproverOp, ApproverRow, Failure,
};

const EPOCH: u64 = 1;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-approver-list", waiting),
    ("computers-approver-list-verifying", verifying),
    ("computers-approver-list-unread", unread),
    ("computers-approver-list-long", long),
];

pub(super) fn waiting(s: &mut App) {
    setup(s, Some("Juniper Phone"), "1");
}

pub(super) fn setup(s: &mut App, name: Option<&str>, revision: &str) {
    super::super::approvals_scenes::new_key(s);
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory.name = Some("Studio".into());
    }
    let list = &mut s.data.approvers;
    list.offer(Some(EPOCH));
    let serial = list.reading();
    list.read(
        EPOCH,
        serial,
        Ok(ApproverList {
            op: ApproverOp::List,
            revision: revision.into(),
            keys: vec![
                device("juniper", name, "phone", "waiting"),
                device("fern", Some("Fern Laptop"), "computer", "taken"),
                device("old", Some("Old Phone"), "phone", "removed"),
            ],
        }),
    );
}

fn device(id: &str, name: Option<&str>, kind: &str, state: &str) -> ApproverRow {
    ApproverRow {
        id: id.into(),
        device: ApproverDevice {
            id: id.into(),
            name: name.map(str::to_owned),
            kind: Some(kind.into()),
        },
        state: state.into(),
        this_computer: false,
        // Midday UTC makes the sample date 28 December in the picture runner.
        since_ms: Some(1798459200000),
        last_used_ms: None,
    }
}

fn verifying(s: &mut App) {
    waiting(s);
    let press = s.data.approvers.rows(s.zone())[0].actions[0].clone();
    s.data.approvers.deciding(press);
}

fn unread(s: &mut App) {
    waiting(s);
    let serial = s.data.approvers.reading();
    s.data
        .approvers
        .read(EPOCH, serial, Err(Failure::LostAnswer));
}

pub(super) fn long(s: &mut App) {
    setup(
        s,
        Some("JuniperPhoneWithAnUnusuallyLongUnbrokenNameThatMustLeaveRoomForBothControls"),
        "1",
    );
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory.name =
            Some("StudioWithAnUnusuallyLongUnbrokenNameThatMustLeaveRoomForRename".into());
    }
}
