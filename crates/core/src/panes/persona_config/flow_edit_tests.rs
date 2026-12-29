//! Checking and unchecking flows on an existing Alfonso's page, on the
//! pinned agent-configuration-v1.8 samples: which checks a press, a newer
//! read and Save's batch may give a flow, where each row stands meanwhile,
//! and how long a refusal of Save's batch still answers the person's
//! changes.

use serde_json::{Value, json};

use super::flow_groups::{FlowGroups, FlowRow, flow_groups};
use super::*;
use crate::wire::agent_configuration::configuration;

const SAMPLES: &str = include_str!("../../../../../fixtures/agent-configuration-v1.8/samples.json");

/// The Catalog flow several samples record unchecked among this computer's
/// other flows, which Automations sets up once it is checked.
const KEEPER: &str = "@cortexkit/flow-memory-keeper-list";

const AGENT: &str = "agent_00000002";

/// No plugin switched, and none on its way.
const NO_PLUGINS: PluginSave = PluginSave {
    changes: 0,
    sending: false,
};

/// The words Save's foot says when the batch asks to be sent again.
const PRESS_AGAIN: &str =
    "Turning this automation on is still waiting for setup. Press Save again to check.";

fn recorded(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples[name]["reply"].clone()
}

fn read(reply: &Value) -> Configuration {
    configuration(&serde_json::to_vec(reply).unwrap()).unwrap()
}

fn sample(name: &str) -> Draft {
    Draft::new(read(&recorded(name)))
}

fn unknown_roster(_: &str) -> Option<bool> {
    None
}

/// The Flows tab's groups of `draft` on an existing Alfonso's page, before
/// the roster or the templates are read and with nothing turned off.
fn groups(draft: &Draft) -> FlowGroups {
    let names = ModuleNames::default();
    let opened = BTreeSet::new();
    let save = Save::default();
    flow_groups(
        Mode::Alfonso,
        draft,
        &Context {
            name: "Clio",
            names: &names,
            runs: &unknown_roster,
            templates: &[],
            opened: &opened,
            save: &save,
        },
        &BTreeSet::new(),
    )
}

fn ids(rows: &[FlowRow]) -> Vec<&str> {
    rows.iter().map(|row| row.row.item.id.as_str()).collect()
}

/// Every group's rows, in the tab's order.
fn every_group(groups: &FlowGroups) -> [&Vec<FlowRow>; 7] {
    let available = &groups.available;
    [
        &groups.ready,
        &available.automatic,
        &available.on_demand,
        &available.other,
        &groups.off,
        &groups.other_choices,
        &groups.unavailable,
    ]
}

/// Where every row stands, whatever its check: each group's packages in
/// order, and the Available count.
fn layout(groups: &FlowGroups) -> (Vec<Vec<&str>>, Option<usize>) {
    let places = every_group(groups)
        .into_iter()
        .map(|rows| ids(rows))
        .collect();
    (places, groups.available.count)
}

/// Every row of `package`, in whichever group it stands.
fn rows_of<'a>(groups: &'a FlowGroups, package: &str) -> Vec<&'a FlowRow> {
    every_group(groups)
        .into_iter()
        .flatten()
        .filter(|row| row.row.item.id == package)
        .collect()
}

/// The one row of `package`.
fn find<'a>(groups: &'a FlowGroups, package: &str) -> &'a FlowRow {
    let rows = rows_of(groups, package);
    assert_eq!(rows.len(), 1, "{package} shown once");
    rows[0]
}

fn flow_change(package: &str, checked: bool) -> Change {
    let mut change = Change::new(Kind::Flow, package);
    change.checked = Some(checked);
    change
}

/// Sends the draft's batch under `key`, as one press on Save does, and
/// takes `answer` to it. Returns the request sent.
fn send(
    save: &mut Save,
    draft: &mut Draft,
    key: &str,
    answer: Result<Configured, Refused>,
) -> Request {
    let batch = draft.batch().expect("a batch to send");
    let (_, request) = save
        .request_batch(AGENT, &batch, || key.to_owned())
        .expect("no batch on its way");
    save.start_batch(batch, request.clone());
    assert!(save.finish_batch(draft, &request, answer).is_some());
    request
}

/// The words of Save's foot.
fn foot(draft: &Draft, save: &Save) -> Option<String> {
    foot_note(Mode::Alfonso, draft, save, NO_PLUGINS).map(|(words, _)| words.into_owned())
}

/// What Save would send for the draft now, under `key` if it is a new
/// request.
fn next_request(save: &Save, draft: &Draft, key: &str) -> Option<Request> {
    save.request_batch(AGENT, &draft.batch()?, || key.to_owned())
        .map(|(_, request)| request)
}

#[test]
fn a_mandatory_flow_that_was_off_can_be_restored_but_not_turned_off_again() {
    let samples: Value =
        serde_json::from_str(fixture!("agent-configuration-v1.10/samples.json")).unwrap();
    let mut draft = Draft::new(read(&samples["mandatory_flow_previously_off"]["reply"]));
    let item = Item::flow("board-tidy");
    assert!(find(&groups(&draft), "board-tidy").row.checkable);
    assert!(draft.toggle(&item, false));
    assert_eq!(draft.changes(), [flow_change("board-tidy", true)]);
    assert!(draft.toggle(&item, false), "cancel the unsaved change");
    assert!(draft.changes().is_empty());
    let mut restored = Draft::new(read(&samples["mandatory_flow_restored"]["reply"]));
    assert!(!find(&groups(&restored), "board-tidy").row.checkable);
    assert!(!restored.toggle(&item, false));
    assert!(restored.changes().is_empty());
}

/// Checking `phone-template` among the other choices of the default head
/// configuration leaves it where it stood, checked and marked changed, with
/// the Available count as saved. A refusal of the batch moves nothing
/// either, and taking the check back returns every row to the read.
#[test]
fn a_checked_other_choice_stays_put_through_a_refusal_and_back() {
    let mut draft = sample("default_head_configuration");
    let before = groups(&draft);
    assert_eq!(ids(&before.other_choices), ["phone-template"]);
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert_eq!(draft.changes(), [flow_change("phone-template", true)]);
    let mut save = Save::default();
    send(&mut save, &mut draft, "pick", Err(Refused::FlowRefused));
    assert_eq!(
        foot(&draft, &save).as_deref(),
        Some("Automations refused to turn on this automation.")
    );
    let refused = groups(&draft);
    assert_eq!(layout(&refused), layout(&before));
    let phone = &find(&refused, "phone-template").row;
    assert_eq!(
        (phone.check, phone.checkable, phone.changed),
        (Check::On, true, true)
    );
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert_eq!(groups(&draft), before);
    assert_eq!(foot(&draft, &save), None, "nothing left to save");
}

/// Unchecking the saved, served `phone-template` of `after_changes` leaves
/// it under On demand, unchecked and marked changed, and the Available
/// count as saved, through a refusal and back.
#[test]
fn an_unchecked_saved_flow_stays_put_through_a_refusal_and_back() {
    let mut draft = sample("after_changes");
    let before = groups(&draft);
    assert_eq!(ids(&before.available.on_demand), ["phone-template"]);
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert_eq!(draft.changes(), [flow_change("phone-template", false)]);
    let mut save = Save::default();
    send(&mut save, &mut draft, "drop", Err(Refused::Locked));
    assert!(foot(&draft, &save).is_some_and(|words| words.contains("Nothing was saved")));
    let refused = groups(&draft);
    assert_eq!(layout(&refused), layout(&before));
    let phone = &find(&refused, "phone-template").row;
    assert_eq!(
        (phone.check, phone.checkable, phone.changed),
        (Check::Off, true, true)
    );
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert_eq!(groups(&draft), before);
}

/// A Catalog flow checked from Ready to add stays there, checked and
/// marked changed, through a refusal, and its check can be taken back.
#[test]
fn a_staged_ready_check_stays_ready_and_reversible_through_a_refusal() {
    let mut draft = sample("installed_unlisted_catalog_flow");
    let before = groups(&draft);
    assert_eq!(ids(&before.ready), [KEEPER]);
    assert!(draft.toggle(&Item::flow(KEEPER), false));
    let mut save = Save::default();
    send(&mut save, &mut draft, "add", Err(Refused::FlowNotInstalled));
    let refused = groups(&draft);
    assert_eq!(layout(&refused), layout(&before));
    let keeper = &refused.ready[0].row;
    assert_eq!(
        (keeper.check, keeper.checkable, keeper.changed),
        (Check::On, true, true)
    );
    assert!(draft.toggle(&Item::flow(KEEPER), false));
    assert_eq!(groups(&draft), before);
}

/// The provider_missing `board-tidy` and `remind-at` among this computer's
/// other flows in `existing_alfonso_catalog_unavailable` take no check from
/// a press, and neither does the Catalog flow beside them once its state
/// says this computer can't serve it. Save's batch never gives such a flow
/// a check, even where the person's copy holds one, while an unrelated
/// pick still goes.
#[test]
fn an_unchecked_unavailable_flow_takes_no_check_by_press_or_save() {
    let mut draft = sample("existing_alfonso_catalog_unavailable");
    for package in ["board-tidy", "remind-at"] {
        assert!(!find(&groups(&draft), package).row.checkable, "{package}");
        assert!(!draft.toggle(&Item::flow(package), false), "{package}");
    }
    assert!(draft.changes().is_empty());
    for state in [
        "provider_missing",
        "provider_down",
        "unknown",
        "catalog_unavailable",
        "synthetic_unknown_state",
    ] {
        let mut reply = recorded("existing_alfonso_catalog_unavailable");
        let keeper = &mut reply["result"]["other"]["flows"][3];
        assert_eq!(keeper["package"], KEEPER);
        keeper["state"] = json!(state);
        let mut draft = Draft::new(read(&reply));
        assert!(!find(&groups(&draft), KEEPER).row.checkable, "{state}");
        assert!(!draft.toggle(&Item::flow(KEEPER), false), "{state}");
        assert!(draft.changes().is_empty(), "{state}");
    }
    // A copy that holds a check on every one of this computer's flows.
    let was = read(&recorded("existing_alfonso_catalog_unavailable"));
    let mut edited = was.clone();
    for flow in &mut edited.other.as_mut().unwrap().flows {
        flow.checked = true;
    }
    assert_eq!(
        diff(&was, &edited),
        [
            flow_change("phone-template", true),
            flow_change(KEEPER, true)
        ]
    );
    let applied = apply(&was, &[flow_change("board-tidy", true)]);
    assert_eq!(applied, was, "a newer read takes no such check either");
}

/// A newer read that says a flow the person checked can't be served here
/// drops the check: the row stands under Unavailable unchecked with no
/// change mark, and Save has nothing to send for it.
#[test]
fn a_newer_read_that_cant_serve_a_checked_flow_drops_the_check() {
    let mut draft = sample("installed_unlisted_catalog_flow");
    assert!(draft.toggle(&Item::flow(KEEPER), false));
    let mut reply = recorded("installed_unlisted_catalog_flow");
    reply["result"]["revision"] = json!(2);
    reply["result"]["other"]["flows"][0]["state"] = json!("provider_missing");
    assert!(draft.reread(read(&reply)));
    assert!(draft.changes().is_empty());
    let shown = groups(&draft);
    assert_eq!(ids(&shown.unavailable).last(), Some(&KEEPER));
    let keeper = &find(&shown, KEEPER).row;
    assert_eq!(
        (keeper.check, keeper.checkable, keeper.changed),
        (Check::Off, false, false)
    );
}

/// A flow this computer can't serve that was saved checked may lose its
/// check and get it back, in place; a newer read that still has it checked
/// keeps the person's uncheck.
#[test]
fn a_saved_check_on_an_unavailable_flow_may_be_taken_off_and_put_back() {
    let mut reply = recorded("existing_alfonso_catalog_unavailable");
    reply["result"]["other"]["flows"][0]["checked"] = json!(true);
    let mut draft = Draft::new(read(&reply));
    let before = groups(&draft);
    assert!(draft.toggle(&Item::flow("board-tidy"), false));
    assert_eq!(draft.changes(), [flow_change("board-tidy", false)]);
    let unchecked = groups(&draft);
    assert_eq!(layout(&unchecked), layout(&before));
    let tidy = &find(&unchecked, "board-tidy").row;
    assert_eq!(
        (tidy.check, tidy.checkable, tidy.changed),
        (Check::Off, true, true)
    );
    reply["result"]["revision"] = json!(3);
    assert!(draft.reread(read(&reply)));
    assert_eq!(draft.changes(), [flow_change("board-tidy", false)]);
    assert!(draft.toggle(&Item::flow("board-tidy"), false), "put back");
    assert!(draft.changes().is_empty());
}

/// The default head configuration with `phone-template` listed among the
/// persona's flows, saved checked, as well as unchecked among this
/// computer's others: synthetic. Neither row takes a press, and Save's
/// batch has no flow change, though the second row, paired with the
/// first, would look unchecked; an unrelated pick saves alone.
#[test]
fn a_package_listed_twice_takes_no_press_and_sends_no_flow_change() {
    let mut twice = recorded("default_head_configuration");
    let mut phone = twice["result"]["other"]["flows"][0].clone();
    phone["checked"] = json!(true);
    twice["result"]["flows"].as_array_mut().unwrap().push(phone);
    let mut draft = Draft::new(read(&twice));
    assert!(draft.changes().is_empty(), "no change nobody made");
    assert!(!draft.toggle(&Item::flow("phone-template"), false));
    assert!(draft.toggle(&Item::skill("fixture-extra"), false));
    let changes = draft.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(
        (changes[0].kind, changes[0].id.as_str()),
        (Kind::Skill, "fixture-extra")
    );
    let shown = groups(&draft);
    let twins = rows_of(&shown, "phone-template");
    assert_eq!(twins.len(), 2);
    for twin in twins {
        assert_eq!((twin.row.checkable, twin.row.changed), (false, false));
    }
}

/// A newer read that lists a package twice drops the person's check of it,
/// which could land on either row, and keeps their other changes.
#[test]
fn a_package_a_newer_read_lists_twice_loses_its_staged_check() {
    let mut draft = sample("default_head_configuration");
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert!(draft.toggle(&Item::skill("fixture-extra"), false));
    let mut twice = recorded("default_head_configuration");
    twice["result"]["revision"] = json!(1);
    let phone = twice["result"]["other"]["flows"][0].clone();
    twice["result"]["flows"].as_array_mut().unwrap().push(phone);
    assert!(draft.reread(read(&twice)));
    let changes = draft.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(
        (changes[0].kind, changes[0].id.as_str()),
        (Kind::Skill, "fixture-extra")
    );
    assert!(
        draft
            .edited()
            .flows()
            .filter(|flow| flow.package == "phone-template")
            .all(|flow| !flow.checked),
        "no row holds the check"
    );
    for twin in rows_of(&groups(&draft), "phone-template") {
        assert_eq!(
            (twin.row.check, twin.row.checkable, twin.row.changed),
            (Check::Off, false, false)
        );
    }
}

/// A refusal shows in Save's foot only while the person's batch and its
/// revision are the ones sent; pressing Save meanwhile sends the same
/// request under the same key. A newer read that doesn't hold the check
/// moves the revision on: the refusal no longer shows, and the next press
/// is a new request at the new revision.
#[test]
fn a_refusal_shows_only_while_its_batch_and_revision_hold() {
    for refused in [
        Refused::FlowUnconfirmed,
        Refused::FlowRefused,
        Refused::Changed(Some(2)),
    ] {
        let mut draft = sample("installed_unlisted_catalog_flow");
        assert!(draft.toggle(&Item::flow(KEEPER), false));
        let mut save = Save::default();
        let first = send(&mut save, &mut draft, "first", Err(refused.clone()));
        assert_eq!(first.params()["expectedRevision"], json!(1));
        assert_eq!(
            foot(&draft, &save).as_deref(),
            Some(refusal_words(&refused).as_ref()),
            "{refused:?}"
        );
        assert_eq!(
            next_request(&save, &draft, "second"),
            Some(first),
            "{refused:?}: the same request, under the same key"
        );
        let mut newer = recorded("installed_unlisted_catalog_flow");
        newer["result"]["revision"] = json!(2);
        assert!(draft.reread(read(&newer)));
        assert_eq!(draft.changes(), [flow_change(KEEPER, true)]);
        assert_eq!(
            foot(&draft, &save).as_deref(),
            Some("1 change"),
            "{refused:?}"
        );
        let next = next_request(&save, &draft, "second").unwrap();
        assert_eq!(next.params()["requestKey"], "second", "{refused:?}");
        assert_eq!(next.params()["expectedRevision"], json!(2), "{refused:?}");
    }
}

/// A newer read that already holds the check settles a Save that waited
/// for its setup: no prompt to press again, nothing left to save, and the
/// flow stands where the newer read puts it, a saved kind.
#[test]
fn a_newer_read_holding_the_check_settles_an_unconfirmed_save() {
    let mut draft = sample("installed_unlisted_catalog_flow");
    assert!(draft.toggle(&Item::flow(KEEPER), false));
    let mut save = Save::default();
    send(
        &mut save,
        &mut draft,
        "first",
        Err(Refused::FlowUnconfirmed),
    );
    assert_eq!(foot(&draft, &save).as_deref(), Some(PRESS_AGAIN));
    let mut held = recorded("installed_unlisted_catalog_flow");
    held["result"]["revision"] = json!(2);
    held["result"]["other"]["flows"][0]["checked"] = json!(true);
    assert!(draft.reread(read(&held)));
    assert!(draft.changes().is_empty());
    assert_eq!(foot(&draft, &save), None);
    assert!(!can_save(Mode::Alfonso, &draft, &save, NO_PLUGINS));
    assert_eq!(next_request(&save, &draft, "second"), None);
    let shown = groups(&draft);
    assert_eq!(ids(&shown.available.automatic), [KEEPER]);
    assert!(shown.ready.is_empty());
}
