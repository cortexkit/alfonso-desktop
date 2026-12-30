//! Pictures from the vault’s recorded list replies. The question is drawn
//! directly rather than pressed, so the picture never acts for a person.

use serde_json::Value;

use super::{
    Question, reported,
    scenes::{Preview, show_listing},
};
use crate::state::App;

pub(super) fn samples() -> Value {
    serde_json::from_str(include_str!(
        "../../../../fixtures/shown-grants-v1/routes.json"
    ))
    .expect("the recorded routes")
}

pub(super) fn computers(s: &mut App, records: &Value) {
    let peer = &records["studio_roster"]["peers"][0];
    super::fleet_scenes::computers(s, peer["label"].as_str().expect("Studio’s name"));
    let roster = s.data.computers.read.as_mut().unwrap().as_mut().unwrap();
    roster.devices[0].fingerprint = peer["fingerprint"].as_str().unwrap().into();
    *s.data.this_computer = Some("Desk".into());
}

fn show(s: &mut App, records: &Value, reply: &Value) {
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    computers(s, records);
    let holder = &mut s.model.agents[0];
    holder.id = "build-agent".into();
    holder.name = "Cedar".into();
    show_listing(s, Preview::Reports, reply, None);
}

pub(super) fn list(s: &mut App) {
    let records = samples();
    show(s, &records, &records["desktop"]["list"]["desktop"]);
}

pub(super) fn question(s: &mut App) {
    list(s);
    let groups = reported::groups(s);
    let row = &groups[0].2[0];
    let review = reported::Review::new(s.windows.first_id(), row);
    s.panes.sign_ins.secrets.question = Some(Question::RevokeReport(Box::new(review)));
}

pub(super) fn waiting(s: &mut App) {
    let records = samples();
    show(
        s,
        &records,
        &records["desktop_checked_revoke"]["restarted_page"],
    );
}

pub(super) fn incomplete(s: &mut App) {
    let records = samples();
    show(
        s,
        &records,
        &records["incomplete_kept_revocations"]["reply"],
    );
}
