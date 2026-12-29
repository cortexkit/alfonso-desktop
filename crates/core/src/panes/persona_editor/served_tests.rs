//! The read of what the persona editor's tabs name and offer, replayed
//! from Agent Coordination's recorded `agent.configuration` answers.

use super::*;
use crate::panes::persona_editor::lists::Kind;
use crate::wire::agent_configuration::{ForNew, for_new};
use crate::wire::persona_authoring::PackageName;
use serde_json::Value;

const SAMPLES: &str =
    include_str!("../../../../../fixtures/agent-configuration-v1.12/samples.json");

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples
        .get(name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .clone()
}

/// The answer the samples record for `name`, as the reader decodes it.
fn answer(name: &str) -> ForNew {
    for_new(&serde_json::to_vec(&case(name)["reply"]).unwrap()).unwrap()
}

fn on(base: &str) -> About {
    let base = Base::Catalog(PackageName::parse(base).unwrap());
    about(Some(Some(&base))).unwrap()
}

/// Two bases a persona may build on, each with a recorded answer of its own
/// in the tests below.
fn private() -> About {
    on("@example/persona-notes")
}

fn catalog_base() -> About {
    on("@example/configuration-checked-served")
}

fn ids(served: &[Served]) -> Vec<&str> {
    served.iter().map(|served| served.id.as_str()).collect()
}

/// A new persona, an edit and a copy all ask what a persona on their base may
/// list, and none asks before its base is known.
#[test]
fn each_opening_asks_for_the_base_it_builds_on() {
    let base = Base::Catalog(PackageName::parse("@cortexkit/persona-base").unwrap());
    let params = |about: Option<About>| about.unwrap().params();
    assert_eq!(
        params(about(Some(Some(&base)))),
        serde_json::json!({"extends": "@cortexkit/persona-base", "newPersona": true})
    );
    assert_eq!(
        params(about(Some(None))),
        serde_json::json!({"newPersona": true})
    );
    assert_eq!(about(None), None);
}

/// The names take every entry the service serves, the persona's own and
/// the others; the offer takes only the others.
#[test]
fn names_take_every_served_entry_and_the_offer_only_the_others() {
    let inputs = inputs(&answer("private_persona_configuration"));
    assert_eq!(
        ids(inputs.names.of(Kind::Tools)),
        [
            "code.read/v1",
            "code.search/v1",
            "shell.exec/v1",
            "web.search/v1"
        ]
    );
    assert_eq!(
        ids(inputs.names.of(Kind::Flows)),
        ["@example/flow-inherited", "phone-template"]
    );
    assert_eq!(ids(inputs.names.of(Kind::Skills)), ["fixture-extra"]);
    assert_eq!(
        ids(inputs.offered.of(Kind::Tools)),
        ["code.search/v1", "shell.exec/v1", "web.search/v1"]
    );
    assert_eq!(ids(inputs.offered.of(Kind::Flows)), ["phone-template"]);
    assert_eq!(ids(inputs.offered.of(Kind::Skills)), ["fixture-extra"]);
    assert_eq!(ids(inputs.inherited.of(Kind::Tools)), ["code.read/v1"]);
    assert_eq!(
        ids(inputs.inherited.of(Kind::Flows)),
        ["@example/flow-inherited"]
    );
    assert!(inputs.inherited.of(Kind::Skills).is_empty());
    let read = &inputs.names.of(Kind::Tools)[0];
    assert_eq!(read.title, "Code reading");
    assert_eq!(
        read.summary.as_deref(),
        Some("Reads file contents, whole or by line range.")
    );
    assert_eq!(
        inputs.names.of(Kind::Skills)[0].title,
        "Extra fixture skill"
    );
    assert_eq!(inputs.names.of(Kind::Skills)[0].summary, None);
}

#[test]
fn an_inherited_tool_with_no_title_uses_the_tool_names_from_details() {
    let mut reply = case("private_persona_configuration")["reply"].take();
    let capability = reply["result"]["capabilities"][0].as_object_mut().unwrap();
    assert_eq!(capability.remove("title").unwrap(), "Code reading");
    capability.insert(
        "tools".into(),
        serde_json::json!([
            {"name": "read", "unticked": false}, {"name": "disabled", "unticked": true},
            {"name": "outline", "unticked": false}
        ]),
    );
    let read = for_new(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let inputs = inputs(&read);
    assert_eq!(inputs.inherited.of(Kind::Tools)[0].title, "read · outline");
}

#[test]
fn a_skill_can_be_found_by_its_package_summary_without_changing_its_id() {
    let mut reply = case("private_persona_configuration")["reply"].take();
    let skill = &mut reply["result"]["other"]["skills"][0];
    assert_eq!(skill["id"], "fixture-extra");
    skill["title"] = "Review changes".into();
    skill["summary"] = "Checks proposed edits before publication.".into();
    let read = for_new(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let shown = inputs(&read);
    let offered: Vec<_> = shown.offered.of(Kind::Skills).iter().collect();
    let matches = super::super::lists::matching(&offered, "publication");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id, "fixture-extra");
    assert_eq!(matches[0].title, "Review changes");
    assert_eq!(shown.names.of(Kind::Skills)[0].summary, matches[0].summary);
}

#[test]
fn the_picker_keeps_all_offered_flows_even_when_their_provider_is_missing() {
    let earlier: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-configuration-v1.10/samples.json"
    ))
    .unwrap();
    let reply = &earlier["catalog_persona_catalog_unavailable"]["reply"];
    let read = for_new(&serde_json::to_vec(reply).unwrap()).unwrap();
    let offered = inputs(&read).offered;
    assert_eq!(
        ids(offered.of(Kind::Flows)),
        ["board-tidy", "phone-template", "remind-at"]
    );
}

#[test]
fn one_read_goes_out_for_the_persona_followed_and_its_answer_fills_the_inputs() {
    let mut read = InputsRead::default();
    let mut held = Inputs::default();
    assert!(read.due(Some(&private()), true));
    assert!(read.follow(Some(private()), &mut held));
    let ticket = read.issue().expect("a read is due");
    assert_eq!(ticket.about(), &private());
    assert_eq!(
        ticket.params(),
        serde_json::json!({"extends": "@example/persona-notes", "newPersona": true})
    );
    // Nothing more goes out while it is out, or once it has answered.
    assert!(!read.due(Some(&private()), true));
    assert_eq!(read.issue(), None);
    assert!(read.landed(
        &ticket,
        Ok(answer("private_persona_configuration")),
        &mut held
    ));
    assert_eq!(held, inputs(&answer("private_persona_configuration")));
    assert!(!read.due(Some(&private()), true));
    assert_eq!(read.issue(), None);
    // The same answer again is no longer for a read out.
    assert!(!read.landed(
        &ticket,
        Ok(answer("private_persona_configuration")),
        &mut held
    ));
}

#[test]
fn a_new_base_drops_the_old_names_and_reads_again() {
    let mut read = InputsRead::default();
    let mut held = Inputs::default();
    read.follow(Some(private()), &mut held);
    let first = read.issue().unwrap();
    read.landed(
        &first,
        Ok(answer("private_persona_configuration")),
        &mut held,
    );
    assert!(!held.names.capabilities.is_empty());
    assert!(read.due(Some(&catalog_base()), true));
    assert!(read.follow(Some(catalog_base()), &mut held));
    assert_eq!(held, Inputs::default(), "the old base's names go");
    let second = read.issue().expect("the new base is read");
    assert_eq!(second.about(), &catalog_base());
    // A base of nothing reads nothing, and holds nothing.
    read.landed(
        &second,
        Ok(answer("catalog_persona_checked_served")),
        &mut held,
    );
    assert!(read.follow(None, &mut held));
    assert_eq!(held, Inputs::default());
    assert!(!read.due(None, true));
    assert_eq!(read.issue(), None);
}

/// A late answer for the base followed before never fills the names of the
/// base followed now, whether the new base's read has gone out or not.
#[test]
fn a_late_answer_for_the_old_base_never_fills_the_new_one() {
    let mut read = InputsRead::default();
    let mut held = Inputs::default();
    read.follow(Some(private()), &mut held);
    let old = read.issue().unwrap();
    read.follow(Some(catalog_base()), &mut held);
    assert!(!read.landed(&old, Ok(answer("private_persona_configuration")), &mut held));
    assert_eq!(held, Inputs::default());
    let new = read.issue().unwrap();
    assert!(!read.landed(&old, Ok(answer("private_persona_configuration")), &mut held));
    assert_eq!(held, Inputs::default());
    assert!(read.landed(
        &new,
        Ok(answer("catalog_persona_checked_served")),
        &mut held
    ));
    assert_eq!(held, inputs(&answer("catalog_persona_checked_served")));
    // Back on the first base, its earlier read is still not the newest.
    read.follow(Some(private()), &mut held);
    let again = read.issue().unwrap();
    assert!(!read.landed(&old, Ok(answer("private_persona_configuration")), &mut held));
    assert!(read.landed(
        &again,
        Ok(answer("private_persona_configuration")),
        &mut held
    ));
}

#[test]
fn a_failed_read_leaves_the_inputs_empty_until_the_person_asks_again() {
    let mut read = InputsRead::default();
    let mut held = Inputs::default();
    read.follow(Some(private()), &mut held);
    let ticket = read.issue().unwrap();
    assert!(!read.failed() && !read.can_retry());
    assert!(read.landed(&ticket, Err("refused".into()), &mut held));
    assert_eq!(held, Inputs::default());
    assert!(read.failed() && read.can_retry());
    // Nothing goes out again by itself.
    assert!(!read.due(Some(&private()), true));
    assert_eq!(read.issue(), None);
    assert!(read.retry());
    assert!(!read.retry(), "one press asks once");
    assert!(
        read.failed() && !read.can_retry(),
        "the failure shows until an answer"
    );
    let again = read.issue().expect("the read goes out again");
    assert!(!read.can_retry(), "not while it is out");
    assert!(read.landed(
        &again,
        Ok(answer("private_persona_configuration")),
        &mut held
    ));
    assert!(!read.failed());
    assert_eq!(held, inputs(&answer("private_persona_configuration")));
}

/// With no connection, a read isn't due, but what the editor is about is
/// still followed.
#[test]
fn without_a_connection_nothing_is_due_but_a_new_persona() {
    let mut read = InputsRead::default();
    let mut held = Inputs::default();
    assert!(read.due(Some(&private()), false));
    read.follow(Some(private()), &mut held);
    assert!(!read.due(Some(&private()), false));
    assert!(read.due(Some(&private()), true));
}

#[path = "installed_run_tests.rs"]
mod installed_run;
