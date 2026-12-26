use cortexkit_agent_identity::{AgentFleetIdentityReply, FleetAgentIdentity, Presence};
use serde_json::{Value, json};

use super::*;
use crate::model::{Agent, Workspace};
use crate::placement::WindowRecord;
use crate::views::{Axis, ClosePage};
use crate::wire::fleet::IdentityUpdate;

const FOCUS: &str = "Focus";
const X: &str = "agent_0000000000000040";
const Y: &str = "agent_0000000000000041";
const Z: &str = "agent_0000000000000042";

fn identities() -> Vec<FleetAgentIdentity> {
    let responses: Value =
        serde_json::from_str(fixture!("agent-identity-reads-v1/fleet-identity-hub.json")).unwrap();
    let reply: AgentFleetIdentityReply =
        crate::wire::decode(&serde_json::to_vec(&responses[0]["reply"]).unwrap()).unwrap();
    let Presence::Present(agents) = reply.agents else {
        panic!("the two-agent fixture lists its identities")
    };
    assert_eq!(
        agents
            .iter()
            .map(|agent| agent.agent_id.as_str())
            .collect::<Vec<_>>(),
        [X, Y]
    );
    agents
}

fn missing_y() -> IdentityUpdate {
    IdentityUpdate::Listed(
        identities()
            .into_iter()
            .filter(|agent| agent.agent_id != Y)
            .collect(),
    )
}

/// A fleet read's outcome arrives, and every window and the closed pages follow
/// the list held then, as the app has them do.
fn apply_identities<'a>(
    fleet: &mut Fleet,
    update: IdentityUpdate,
    pages: &mut Pages,
    windows: impl IntoIterator<Item = &'a mut WindowPages>,
) {
    fleet.apply(update);
    pages.drop_unlisted_picks(fleet);
    for window in windows {
        window.drop_unlisted_picks(fleet);
    }
}

fn group(pages: &Pages) -> u64 {
    pages.get(FOCUS).unwrap().root.groups()[0].0
}

fn default_to_x(pages: &mut Pages) -> u64 {
    let first = group(pages);
    pages
        .get_mut(FOCUS)
        .unwrap()
        .edit_root(|root| root.set_agent(first, X));
    first
}

fn saved_pick(first: u64) -> WindowRecord {
    let mut record = WindowRecord {
        page: FOCUS.into(),
        ..WindowRecord::default()
    };
    record.choices.for_page(FOCUS).picks.insert(first, Y.into());
    record
}

fn window(record: WindowRecord) -> WindowPages {
    let mut window = WindowPages::new(record.page);
    window.choices = record.choices;
    window
}

fn effective<'a>(
    pages: &'a Pages,
    choices: &'a WindowChoices,
    fleet: &Fleet,
    group: u64,
) -> &'a str {
    let root = &pages.get(FOCUS).unwrap().root;
    if let Some(choices) = choices.get(FOCUS) {
        choices
            .shown_agent(root, group, |agent| fleet.agents.contains_key(agent))
            .unwrap()
    } else {
        root.group_defaults()
            .into_iter()
            .find(|(id, _)| *id == group)
            .unwrap()
            .1
    }
}

#[test]
fn identity_list_before_restore_discards_a_pick_that_cannot_come_back() {
    let mut pages = Pages::initial(None);
    let first = default_to_x(&mut pages);
    let mut fleet = Fleet::default();
    fleet.apply(missing_y());
    let mut a = window(saved_pick(first).restore(&pages, &fleet));
    assert!(a.choices.is_empty());
    apply_identities(
        &mut fleet,
        IdentityUpdate::Listed(identities()),
        &mut pages,
        [&mut a],
    );
    assert_eq!(effective(&pages, &a.choices, &fleet, first), X);
}

#[test]
fn restore_before_identity_list_keeps_a_hidden_pick_until_a_list_removes_it() {
    let mut pages = Pages::initial(None);
    let first = default_to_x(&mut pages);
    let mut fleet = Fleet::default();
    let mut a = window(saved_pick(first).restore(&pages, &fleet));
    assert_eq!(effective(&pages, &a.choices, &fleet, first), X);
    let saved = WindowRecord {
        page: FOCUS.into(),
        choices: a.choices.clone(),
        ..WindowRecord::default()
    };
    let between: WindowRecord =
        serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
    assert_eq!(between.choices.get(FOCUS).unwrap().picks[&first], Y);

    apply_identities(
        &mut fleet,
        IdentityUpdate::Listed(identities()),
        &mut pages,
        [&mut a],
    );
    assert_eq!(effective(&pages, &a.choices, &fleet, first), Y);
    apply_identities(&mut fleet, missing_y(), &mut pages, [&mut a]);
    assert!(
        a.choices.is_empty(),
        "a complete list without Y must remove its pick"
    );
    apply_identities(
        &mut fleet,
        IdentityUpdate::Listed(identities()),
        &mut pages,
        [&mut a],
    );
    assert_eq!(effective(&pages, &a.choices, &fleet, first), X);
}

#[test]
fn unchanged_failed_and_disconnected_identity_reads_do_not_remove_picks() {
    let mut pages = Pages::initial(None);
    let first = default_to_x(&mut pages);
    let mut fleet = Fleet::default();
    let record = saved_pick(first);
    let mut a = window(record.clone().restore(&pages, &fleet));
    for update in [
        IdentityUpdate::Unchanged,
        IdentityUpdate::Failed("read refused".into()),
        IdentityUpdate::Failed("daemon disconnected".into()),
    ] {
        apply_identities(&mut fleet, update, &mut pages, [&mut a]);
        assert_eq!(a.choices, record.choices);
        assert!(!fleet.read);
    }
    apply_identities(
        &mut fleet,
        IdentityUpdate::Listed(identities()),
        &mut pages,
        [&mut a],
    );
    apply_identities(
        &mut fleet,
        IdentityUpdate::Failed("daemon disconnected".into()),
        &mut pages,
        [&mut a],
    );
    apply_identities(&mut fleet, IdentityUpdate::Unchanged, &mut pages, [&mut a]);
    assert_eq!(effective(&pages, &a.choices, &fleet, first), Y);
}

fn agent(id: &str, workspace: &str) -> Agent {
    Agent {
        id: id.into(),
        workspace: Some(Workspace {
            id: workspace.into(),
            name: workspace.into(),
        }),
        ..crate::dnd::test_agent()
    }
}

#[test]
fn a_workspace_filter_does_not_remove_a_pick_outside_that_workspace() {
    let mut pages = Pages::initial(None);
    let first = default_to_x(&mut pages);
    let mut fleet = Fleet::default();
    fleet.apply(IdentityUpdate::Listed(identities()));
    let model = Model::live(
        0,
        vec![agent(X, "one"), agent(Y, "two")],
        Default::default(),
    );
    let candidates = group_candidates(
        &model,
        X,
        &crate::panes::rail::RailList {
            choices: vec![crate::panes::rail::Choice::Workspace("one".into())],
            ..Default::default()
        },
    );
    assert!(!candidates.iter().any(|agent| agent == Y));
    let record = WindowRecord {
        scope: Some(Some("one".into())),
        ..saved_pick(first)
    }
    .restore(&pages, &fleet);
    pages.fill_groups(&record.choices, &candidates, &fleet);
    assert_eq!(record.choices.get(FOCUS).unwrap().picks[&first], Y);
    assert_eq!(effective(&pages, &record.choices, &fleet, first), Y);
}

#[test]
fn identity_removal_reaches_closed_pages_and_reset_undo() {
    let mut pages = Pages::initial(None);
    let first = default_to_x(&mut pages);
    let returning = pages
        .get_mut(FOCUS)
        .unwrap()
        .add_group(first, X, Axis::Row)
        .unwrap();
    let other = pages.new_page(FOCUS, "Blank").unwrap();
    let closed = pages.get(&other).unwrap().root.groups()[0].0;
    pages
        .get_mut(&other)
        .unwrap()
        .edit_root(|root| root.set_agent(closed, X));
    let mut fleet = Fleet::default();
    fleet.apply(IdentityUpdate::Listed(identities()));
    let mut a = WindowPages::<(), (), ()>::new(FOCUS.into());
    a.choices.for_page(FOCUS).picks.insert(returning, Y.into());
    a.choices.for_page(&other).picks.insert(closed, Y.into());
    let visible = |id: &str| fleet.agents.contains_key(id);
    assert!(matches!(
        pages.close(&other, [(1, &mut a)]),
        ClosePage::Closed(..)
    ));
    assert!(pages.reset(FOCUS, 1, visible, &[], [(1, &mut a)]));
    assert!(a.layouts[FOCUS].can_take(false));

    apply_identities(&mut fleet, missing_y(), &mut pages, [&mut a]);
    apply_identities(
        &mut fleet,
        IdentityUpdate::Listed(identities()),
        &mut pages,
        [&mut a],
    );
    assert_eq!(
        pages.reopen(1, [(1, &mut a)]).as_deref(),
        Some(other.as_str())
    );
    assert!(
        a.choices
            .get(&other)
            .is_none_or(|choices| choices.picks.is_empty()),
        "reopen revived the missing Fonso's pick"
    );
    let page = pages.get_mut(FOCUS).unwrap();
    let choices = a.choices.for_page(FOCUS);
    assert!(
        a.layouts
            .get_mut(FOCUS)
            .unwrap()
            .take(false, page, choices, |id| fleet.agents.contains_key(id))
    );
    assert_eq!(
        choices.shown_agent(&page.root, returning, |_| true),
        Some(X),
        "Reset undo revived the missing Fonso's pick"
    );
}

#[test]
fn fill_uses_the_first_windows_effective_alfonsos_with_the_two_agent_fixture() {
    let mut pages = Pages::initial(None);
    let first = default_to_x(&mut pages);
    let second = pages
        .get_mut(FOCUS)
        .unwrap()
        .add_group(first, "", Axis::Row)
        .unwrap();
    let mut fleet = Fleet::default();
    fleet.apply(IdentityUpdate::Listed(identities()));
    let model = Model::live(
        0,
        vec![agent(X, "one"), agent(Y, "one")],
        Default::default(),
    );
    let candidates = group_candidates(&model, Y, &crate::panes::rail::RailList::default());
    let first_window = saved_pick(first);
    assert!(pages.fill_groups(&first_window.choices, &candidates, &fleet));
    let groups = pages.get(FOCUS).unwrap().root.groups();
    assert_eq!(groups, [(first, X.into()), (second, X.into())]);
    assert_eq!(effective(&pages, &first_window.choices, &fleet, first), Y);
    assert!(!pages.fill_groups(&first_window.choices, &candidates, &fleet));
}

#[test]
fn fill_never_fills_an_empty_default_under_a_pick_even_with_a_spare_candidate() {
    let mut pages = Pages::initial(None);
    let first = group(&pages);
    let second = pages
        .get_mut(FOCUS)
        .unwrap()
        .add_group(first, "", Axis::Row)
        .unwrap();
    let mut fleet = Fleet::default();
    let mut listed = identities();
    listed.push(
        serde_json::from_value(
            json!({"agentId":Z,"displayName":"Spare","tag":"","labels":[],"role":"assistant"}),
        )
        .unwrap(),
    );
    fleet.apply(IdentityUpdate::Listed(listed));
    let first_window = saved_pick(first);
    assert!(pages.fill_groups(
        &first_window.choices,
        &[Y.into(), X.into(), Z.into()],
        &fleet
    ));
    assert_eq!(
        pages.get(FOCUS).unwrap().root.groups(),
        [(first, String::new()), (second, X.into())]
    );
}

#[test]
fn fill_reserves_the_default_under_a_retained_pick_before_the_first_list() {
    let mut pages = Pages::initial(None);
    let first = default_to_x(&mut pages);
    let second = pages
        .get_mut(FOCUS)
        .unwrap()
        .add_group(first, "", Axis::Row)
        .unwrap();
    let fleet = Fleet::default();
    let mut a = window(saved_pick(first).restore(&pages, &fleet));
    pages.fill_groups(&a.choices, &[X.into()], &fleet);
    assert_eq!(
        pages.get(FOCUS).unwrap().root.groups(),
        [(first, X.into()), (second, String::new())]
    );
    assert_eq!(a.choices.get(FOCUS).unwrap().picks[&first], Y);
    assert!(pages.reset(
        FOCUS,
        1,
        |id| fleet.agents.contains_key(id),
        &[],
        [(1, &mut a)]
    ));
    assert_eq!(effective(&pages, &a.choices, &fleet, first), X);
}
