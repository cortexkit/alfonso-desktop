use serde_json::{Value, json};

use super::*;
use crate::model::{Model, Workspace};
use crate::panes::rail::Choice;
use crate::wire::artifacts::{Fetch, decode_artifact_list, decode_review_list};

use super::super::PlaceFilter;
use super::super::plan::plan;

/// The sample fleet with its first Alfonso in project `p` of workspace `v`;
/// the others stand in no workspace and no project.
fn fleet() -> Model {
    let mut model = Model::sample(0);
    model.agents[0].workspace = Some(Workspace {
        id: "v".into(),
        name: "V".into(),
    });
    model.agents[0].project_id = Some("p".into());
    model
}

/// Prefrontal's recorded artifact row, as `id` of `agent` in `project`.
fn item(id: &str, agent: &str, project: Option<&str>, at: i64) -> Value {
    let vector: Value = serde_json::from_str(fixture!(
        "content-list-for-user-v1/artifact-workspace-filter.json"
    ))
    .unwrap();
    let mut item = vector["reply"]["result"]["items"][0].clone();
    for (field, value) in [
        ("artifact_id", json!(id)),
        ("title", json!(id)),
        ("agentId", json!(agent)),
        ("agentName", json!(agent)),
        ("owner_agent_id", json!(agent)),
        ("projectId", json!(project)),
        ("project_id", json!(project)),
        ("created_at", json!(at)),
        ("copies", json!([{ "artifactId": id }])),
    ] {
        item[field] = value;
    }
    item
}

/// Prefrontal's recorded review row, as review `id` of `artifact`.
fn review_of(id: &str, artifact: &str, agent: &str, at: i64) -> Value {
    let vector: Value =
        serde_json::from_str(fixture!("content-list-for-user-v1/review-first-page.json")).unwrap();
    let mut review = vector["reply"]["result"]["reviews"][0].clone();
    for (field, value) in [
        ("id", json!(id)),
        ("title", json!(id)),
        ("agentId", json!(agent)),
        ("agentName", json!(agent)),
        ("updatedAtMs", json!(at)),
        (
            "subject",
            json!({ "kind": "artifact", "artifact": artifact, "mime": "text/markdown" }),
        ),
    ] {
        review[field] = value;
    }
    review
}

/// The list `key` answered with `items` and `reviews`, its artifacts
/// continuing from `next`.
fn answer(
    held: &mut Artifacts,
    key: &str,
    items: Vec<Value>,
    reviews: Vec<Value>,
    next: Option<&str>,
) {
    let body = |result: Value| serde_json::to_vec(&json!({ "result": result })).unwrap();
    let (files, _) =
        decode_artifact_list(&body(json!({ "items": items, "nextCursor": next }))).unwrap();
    let (notes, _) =
        decode_review_list(&body(json!({ "reviews": reviews, "nextCursor": null }))).unwrap();
    held.apply_page(key, true, Ok(files), &[]);
    held.apply_page(key, true, Ok(notes), &[]);
}

fn ids<'a>(joined: &'a Joined<'_>) -> Vec<&'a str> {
    joined.rows.iter().map(|row| row.id.as_str()).collect()
}

fn title<'a>(joined: &'a Joined<'_>, id: &str) -> &'a str {
    &joined.rows.iter().find(|row| row.id == id).unwrap().title
}

#[test]
fn a_row_two_lists_hold_shows_once_as_this_computer_and_then_the_first_key_hold_it() {
    let model = fleet();
    let a = model.agents[0].id.clone();
    let facts = Facts::new(&model, None, false);
    let choices = [Choice::Workspace("v".into()), Choice::Project("q".into())];
    let plan = plan(&choices, &PlaceFilter::Everything, &facts);
    let mut here = Artifacts::default();
    let mut there = Artifacts::default();
    let named = |id: &str, title: &str, at| {
        let mut item = item(id, &a, Some("p"), at);
        item["title"] = json!(title);
        item
    };
    // The paired computer answers first; which answered first never
    // decides whose row shows.
    answer(
        &mut there,
        "@v||",
        vec![named("shared", "there", 300)],
        vec![],
        None,
    );
    answer(
        &mut there,
        "@|q|",
        vec![named("only-there", "only-there", 100)],
        vec![],
        None,
    );
    answer(
        &mut here,
        "@|q|",
        vec![named("shared", "here, q", 300)],
        vec![],
        None,
    );
    answer(
        &mut here,
        "@v||",
        vec![named("shared", "here, v", 300)],
        vec![],
        None,
    );
    let joined = join(&plan, &here, &[&there], &facts);
    assert_eq!(ids(&joined), ["shared", "only-there"]);
    assert_eq!(
        title(&joined, "shared"),
        "here, v",
        "this computer's, from the list whose key sorts first"
    );
    // Without this computer's copy, the paired computer's shows.
    let nothing_here = Artifacts::default();
    let joined = join(&plan, &nothing_here, &[&there], &facts);
    assert_eq!(title(&joined, "shared"), "there");
    assert!(joined.pending, "this computer's lists are still awaited");
}

#[test]
fn a_review_stands_in_for_its_artifact_held_by_another_list_or_computer() {
    let model = fleet();
    let a = model.agents[0].id.clone();
    let facts = Facts::new(&model, None, false);
    let plan = plan(
        &[Choice::Workspace("v".into()), Choice::Project("q".into())],
        &PlaceFilter::Everything,
        &facts,
    );
    let mut here = Artifacts::default();
    let mut there = Artifacts::default();
    answer(
        &mut here,
        "@v||",
        vec![item("art_x", &a, Some("p"), 100)],
        vec![],
        None,
    );
    answer(&mut here, "@|q|", vec![], vec![], None);
    answer(
        &mut there,
        "@|q|",
        vec![],
        vec![review_of("rev_x", "art_x", &a, 400)],
        None,
    );
    let joined = join(&plan, &here, &[&there], &facts);
    assert_eq!(ids(&joined), ["rev_x"], "the bare artifact left");
    let review = &joined.rows[0];
    assert_eq!(
        review
            .artifact
            .as_ref()
            .map(|record| record.artifact_id.as_str()),
        Some("art_x"),
        "the review took the artifact's record"
    );
}

#[test]
fn a_list_is_known_empty_only_once_every_list_behind_it_answered_in_full() {
    let model = fleet();
    let facts = Facts::new(&model, None, false);
    let plan = plan(
        &[Choice::Workspace("v".into()), Choice::Project("q".into())],
        &PlaceFilter::Everything,
        &facts,
    );
    let state = |joined: Joined| {
        (
            joined.read,
            joined.pending,
            joined.partial,
            joined.continues,
            joined.whole,
        )
    };
    let mut here = Artifacts::default();
    answer(&mut here, "@v||", vec![], vec![], None);
    assert_eq!(
        state(join(&plan, &here, &[], &facts)),
        (true, true, false, false, false),
        "one list answered, the other not yet asked"
    );
    here.begin("@|q|", &Fetch::Fresh(1));
    assert_eq!(
        state(join(&plan, &here, &[], &facts)),
        (true, true, false, false, false),
        "the other's read is on its way"
    );
    here.apply_page("@|q|", true, Err("Agent Coordination is down.".into()), &[]);
    let failed = join(&plan, &here, &[], &facts);
    assert_eq!(
        failed.failed.as_deref(),
        Some("Agent Coordination is down.")
    );
    assert_eq!(state(failed), (true, false, true, false, false));
    answer(&mut here, "@|q|", vec![], vec![], Some("cursor"));
    assert_eq!(
        state(join(&plan, &here, &[], &facts)),
        (true, false, false, true, false),
        "a list with a page to read may still hold rows"
    );
    answer(&mut here, "@|q|", vec![], vec![], None);
    assert_eq!(
        state(join(&plan, &here, &[], &facts)),
        (true, false, false, false, true)
    );
    // A paired computer that never began this list is not waited on; one
    // whose read is on its way, or failed, is.
    let mut there = Artifacts::default();
    assert!(join(&plan, &here, &[&there], &facts).whole);
    there.begin("@v||", &Fetch::Fresh(1));
    assert!(join(&plan, &here, &[&there], &facts).pending);
    there.apply_page("@v||", true, Err("The link is down.".into()), &[]);
    let joined = join(&plan, &here, &[&there], &facts);
    assert!(joined.partial && !joined.whole);
}

#[test]
fn the_unrestricted_list_adds_only_rows_of_alfonsos_known_placed_nowhere() {
    let model = fleet();
    let a = model.agents[0].id.clone();
    let nowhere = model.agents[1].id.clone();
    let facts = Facts::new(&model, None, false);
    let plan = plan(
        &[Choice::Workspace("v".into()), Choice::NoProject(None)],
        &PlaceFilter::Everything,
        &facts,
    );
    let mut here = Artifacts::default();
    answer(
        &mut here,
        "@v||",
        vec![item("in-v", &a, Some("p"), 500)],
        vec![],
        None,
    );
    answer(
        &mut here,
        "@||",
        vec![
            item("in-v", &a, Some("p"), 500),
            item("placed", &a, None, 400),
            item("nowhere", &nowhere, None, 300),
            item("nowhere-in-p", &nowhere, Some("p"), 200),
            item("retired", "agent_retired", None, 100),
        ],
        vec![],
        None,
    );
    assert_eq!(ids(&join(&plan, &here, &[], &facts)), ["in-v", "nowhere"]);
}

/// A plan that reads no list, as No workspace narrowed to a project no one
/// places, waits while the registry is still to answer, says so when the
/// registry's read failed rather than reading forever, and is known empty
/// once a complete registry has answered.
#[test]
fn a_plan_that_reads_nothing_waits_on_placement_or_says_it_failed() {
    use super::super::{SeenReviews, list};
    use crate::clock::Zone;

    let model = fleet();
    let here = Artifacts::default();
    let retired = PlaceFilter::Project("retired".into());
    let key = super::super::view_key(&[Choice::NoWorkspace], &retired);
    let seen = SeenReviews::default();
    let shown = |facts: &Facts| {
        let plan = plan(&[Choice::NoWorkspace], &retired, facts);
        assert!(plan.members.is_empty());
        let joined = join(&plan, &here, &[], facts);
        let state = (joined.read, joined.pending, joined.partial, joined.whole);
        let drawn = list(
            &key,
            Some(&joined),
            &seen,
            None,
            &retired,
            (&model, Zone::Local),
        )
        .map(|list| (list.failed.is_some(), list.empty.is_some()));
        (state, drawn)
    };
    assert_eq!(
        shown(&Facts::new(&model, None, false)),
        (
            (true, true, false, false),
            Err("Reading artifacts\u{2026}".into())
        )
    );
    assert_eq!(
        shown(&Facts::new(&model, None, true)),
        ((true, false, true, false), Ok((true, false))),
        "the failure shows, and no claim that the list is empty"
    );
    let complete: crate::wire::projects::Listing =
        serde_json::from_value(json!({ "workspaces": [], "projects": [] })).unwrap();
    assert_eq!(
        shown(&Facts::new(&model, Some(&complete), false)),
        ((true, false, false, true), Ok((false, true)))
    );
}
