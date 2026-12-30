use alfonso_core::{model::Source, wire::details};

use super::{App, Component, Filter, Kind, Page};

pub(crate) const FIRST: &str =
    include_str!("../../../fixtures/agent-details-v1/running-first-page.json");
pub(crate) const OLDER: &str =
    include_str!("../../../fixtures/agent-details-v1/slice-with-parent-off-page.json");
const MODEL_WAIT: &str = include_str!(
    "../../../fixtures/agent-details-waits-0115-pretag/waiting-launch-concurrency.json"
);

pub(crate) fn pinned_reply(fixture: &str) -> details::Read {
    let sample: serde_json::Value = serde_json::from_str(fixture).expect("pinned details sample");
    details::details(&sample["reply"].to_string().into_bytes()).expect("pinned details reply")
}

pub(crate) fn campaigns(s: &mut App) {
    let agent = s.windows.scene().focus.clone();
    s.data.details.apply(agent.clone(), Ok(pinned_reply(FIRST)));
    let kind = Some(Kind::Campaign.wire());
    // The older reply includes its campaign parent outside the work slice;
    // the shared decoder includes that parent among the work rows.
    s.data.details.begin_more(&agent, kind);
    Page::Work(agent.clone(), kind).apply(&mut s.data, Ok(pinned_reply(OLDER)));
    s.model.source = Source::Live;
    s.model
        .work
        .insert(agent.clone(), s.data.details.listed(&agent));
    s.show_pane_alone(agent, Component::Work);
    s.windows
        .scene_mut()
        .panes
        .work
        .select(2, Filter::Only(Kind::Campaign));
}

pub(crate) fn model_wait(s: &mut App) {
    show_model_wait(s, pinned_reply(MODEL_WAIT));
}

#[cfg(test)]
pub(super) fn waiting_for_model(s: &mut App, waits_for: Option<&str>) {
    let reply = match waits_for {
        None => pinned_reply(include_str!(
            "../../../fixtures/agent-details-waits-0115-pretag/waiting-launch-limit.json"
        )),
        Some("paid_choice") => pinned_reply(include_str!(
            "../../../fixtures/agent-details-waits-0115-pretag/waiting-launch.json"
        )),
        Some("concurrency_full") => pinned_reply(MODEL_WAIT),
        Some(waits_for) => {
            let mut sample: serde_json::Value = serde_json::from_str(MODEL_WAIT).unwrap();
            sample["reply"]["result"]["waiting"][0]["wait"]["causes"][0]["values"]["waits_for"] =
                waits_for.into();
            details::details(sample["reply"].to_string().as_bytes()).unwrap()
        }
    };
    show_model_wait(s, reply);
}

fn show_model_wait(s: &mut App, (mut details, _): details::Read) {
    details.work.retain(|row| row.id == "wi_bg_c_queued");
    let agent = s.windows.scene().focus.clone();
    s.model.work.insert(agent.clone(), details.work);
    s.show_pane_alone(agent, Component::Work);
}

pub(crate) fn failed(s: &mut App) {
    campaigns(s);
    fail(
        s,
        concat!(
            alfonso_core::module_name!(PREFRONTAL),
            " didn’t answer in time."
        ),
    );
}

fn fail(s: &mut App, reason: &str) {
    let agent = s.windows.scene().focus.clone();
    let kind = Some(Kind::Campaign.wire());
    s.data.details.begin_more(&agent, kind);
    Page::Work(agent, kind).apply(&mut s.data, Err((reason.into(), true)));
}

pub(crate) fn long(s: &mut App) {
    campaigns(s);
    let agent = s
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.id == *s.windows.scene().focus)
        .unwrap();
    agent.name = "The Fonso coordinating the observatory and all its neighbouring stations".into();
    let campaign = s
        .model
        .work
        .get_mut(&*s.windows.scene().focus)
        .unwrap()
        .iter_mut()
        .find(|item| Kind::of(item) == Some(Kind::Campaign))
        .unwrap();
    campaign.title = "An extended campaign to catalogue the observatory’s instruments, collect reports from every station across the northern ridge, compare every reading to last winter’s observations, and prepare a revised maintenance plan for the entire network".into();
    fail(
        s,
        "The connection closed before the service could gather the older campaign pages for this Fonso. It had not finished gathering the records from the observation stations across the ridge and could not return a complete page.",
    );
}
