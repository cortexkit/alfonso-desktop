use serde_json::{Value, json};

use super::*;
use crate::wire::agent_configuration::{agent_configuration_reply, configuration};

const SAMPLES: &str = include_str!("../../../../../fixtures/agent-configuration-v1.5/samples.json");
const TEMPLATES: &str = include_str!("../../../../../fixtures/flows-phone-v1/templates.json");

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples[name].clone()
}

fn sample(name: &str) -> Configuration {
    configuration(&serde_json::to_vec(&case(name)["reply"]).unwrap()).unwrap()
}

fn fresh() -> Draft {
    Draft::new(sample("fresh"))
}

/// No plugin switched, and none on its way.
const NO_PLUGINS: PluginSave = PluginSave {
    changes: 0,
    sending: false,
};

fn templates() -> Vec<Template> {
    crate::wire::flows::templates(&serde_json::from_str(TEMPLATES).unwrap()).unwrap()
}

/// The Alfonso the sections are drawn for.
const NAME: &str = "Mae";

/// Draws the sections of `tab` with nothing open and no batch sent.
fn drawn_in(
    tab: Tab,
    draft: &Draft,
    runs: &dyn Fn(&str) -> Option<bool>,
    save: &Save,
) -> Vec<Section> {
    let names = ModuleNames::default();
    let templates = templates();
    let opened = BTreeSet::new();
    sections(
        tab,
        draft,
        &Context {
            name: NAME,
            names: &names,
            runs,
            templates: &templates,
            opened: &opened,
            save,
        },
    )
}

/// The sections of every tab, in the tabs' order, with nothing open and no
/// batch sent.
fn drawn(draft: &Draft, runs: &dyn Fn(&str) -> Option<bool>, save: &Save) -> Vec<Section> {
    Tab::ALL
        .into_iter()
        .flat_map(|tab| drawn_in(tab, draft, runs, save))
        .collect()
}

/// Each section's title and count.
fn headings(sections: &[Section]) -> Vec<(&str, Option<&str>)> {
    sections
        .iter()
        .map(|section| (section.title.as_str(), section.count.as_deref()))
        .collect()
}

/// A recorded `agent.configure` batch with obsolete flow settings and
/// checked skill changes removed.
fn recorded_supported_batch(name: &str) -> Value {
    let mut params = case(name)["request"]["params"].clone();
    let changes = params["changes"].as_array_mut().unwrap();
    changes.retain(|change| change["kind"] != "skill");
    for change in changes {
        if change["kind"] == "flow" {
            change.as_object_mut().unwrap().remove("settings");
        }
    }
    params
}

/// The pinned `fresh` read with Prefrontal's mark of how a flow runs set on
/// the rows `runs` names by package: synthetic, since the samples were
/// recorded before flows were marked. A flow it doesn't name keeps no mark.
fn marked(runs: &[(&str, &str)]) -> Draft {
    let mut reply = case("fresh")["reply"].clone();
    for flow in reply["result"]["flows"].as_array_mut().unwrap() {
        let package = flow["package"].as_str().unwrap().to_owned();
        if let Some((_, mark)) = runs.iter().find(|(named, _)| *named == package) {
            flow["runs"] = json!(mark);
        }
    }
    Draft::new(configuration(&serde_json::to_vec(&reply).unwrap()).unwrap())
}

fn unknown_roster(_: &str) -> Option<bool> {
    None
}

fn row<'a>(sections: &'a [Section], id: &str) -> &'a Row {
    sections
        .iter()
        .flat_map(|section| &section.rows)
        .find(|row| row.item.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

/// A mandatory or locked item stays as the persona has it, whatever the
/// person presses; a recommended or optional one changes.
#[test]
fn only_items_the_persona_leaves_open_may_be_checked() {
    let mut draft = fresh();
    assert!(!draft.toggle(&Item::capability("board/v1"), false));
    assert!(!draft.toggle(&Item::skill("fixture-skill"), false));
    assert!(draft.changes().is_empty());
    assert!(draft.toggle(&Item::capability("code.read/v1"), false));
    assert!(draft.toggle(&Item::capability("shell.exec/v1"), false));
    assert!(draft.toggle(&Item::skill("fixture-notes"), false));
    assert_eq!(draft.changes().len(), 3);
    // An unlocked item this computer can't serve can't be checked either.
    assert!(!draft.toggle(&Item::flow("phone-template"), true));
    let shown = drawn(&draft, &unknown_roster, &Save::default());
    let board = row(&shown, "board/v1");
    assert_eq!((board.check, board.checkable), (Check::Locked, false));
    assert_eq!(board.fixed, Some(ALWAYS));
    assert_eq!(board.tag, Some(Tag::Mandatory));
    assert!(!board.opens, "a mandatory capability doesn't open");
    let read = row(&shown, "code.read/v1");
    assert_eq!((read.check, read.checkable), (Check::Off, true));
    assert_eq!(read.tag, Some(Tag::Recommended));
    assert_eq!(row(&shown, "fixture-skill").check, Check::Locked);
    assert_eq!(row(&shown, "fixture-notes").tag, Some(Tag::Optional));
}

/// Legacy skill checks cannot be sent, even alongside ordinary changes.
/// Undoing the check still leaves all the supported edits ready to send.
#[test]
fn a_legacy_skill_check_blocks_the_batch_until_undone() {
    let mut draft = fresh();
    assert!(draft.toggle_tool("code.read/v1", "outline"));
    assert!(draft.toggle(&Item::capability("web.search/v1"), false));
    assert!(draft.pick_delivery("web.search/v1", Delivery::Pinned));
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert!(draft.toggle(&Item::skill("fixture-notes"), false));
    assert!(
        Save::default()
            .request_batch("agent_00000002", &draft.batch().unwrap(), || "change"
                .into())
            .is_none()
    );
    // Undoing an edit takes its item back out of the batch.
    assert!(draft.toggle(&Item::skill("fixture-notes"), false));
    assert_eq!(draft.changes().len(), 3);
    assert!(!draft.changed(&Item::skill("fixture-notes")));
    let sent = configure("agent_00000002", &draft.changes(), 0, "change").unwrap();
    assert_eq!(sent.params(), &recorded_supported_batch("configure"));
}

/// After a saved batch, Prefrontal's newer read holds the changes, so they
/// are no longer changes; an edit it doesn't hold stays.
#[test]
fn a_newer_read_keeps_only_the_changes_it_doesnt_hold() {
    let mut draft = fresh();
    draft.toggle_tool("code.read/v1", "outline");
    draft.toggle(&Item::capability("shell.exec/v1"), false);
    assert!(draft.reread(sample("after_changes")));
    let left = draft.changes();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, "shell.exec/v1");
    assert_eq!(left[0].checked, Some(true));
    assert_eq!(draft.read().revision, Some(1));
}

/// Direct, Pinned and Search show only while a capability is checked, and a
/// capability that allows only Direct offers only Direct.
#[test]
fn a_delivery_is_picked_only_among_those_allowed_while_checked() {
    let mut draft = fresh();
    let shown = drawn(&draft, &unknown_roster, &Save::default());
    assert_eq!(row(&shown, "web.search/v1").delivery, None, "unchecked");
    assert_eq!(row(&shown, "board/v1").delivery, None, "mandatory");
    assert_eq!(
        row(&shown, "code.read/v1").delivery,
        Some(DeliveryChoice {
            picked: Some(0),
            allowed: [true, true, true]
        })
    );
    assert!(
        !draft.pick_delivery("web.search/v1", Delivery::Pinned),
        "unchecked"
    );
    draft.toggle(&Item::capability("shell.exec/v1"), false);
    assert!(!draft.pick_delivery("shell.exec/v1", Delivery::Search));
    let shown = drawn(&draft, &unknown_roster, &Save::default());
    assert_eq!(
        row(&shown, "shell.exec/v1").delivery,
        Some(DeliveryChoice {
            picked: Some(0),
            allowed: [true, false, false]
        })
    );
}

/// Served by shows only where two modules could serve the capability, and
/// picking the other one is a change of its own.
#[test]
fn served_by_shows_only_where_two_modules_could_serve() {
    let mut draft = fresh();
    let shown = drawn(&draft, &unknown_roster, &Save::default());
    let read = row(&shown, "code.read/v1").served_by.clone().unwrap();
    assert_eq!(read.picked, Some(1));
    assert_eq!(read.choices.len(), 2);
    assert!(read.enabled);
    assert_eq!(row(&shown, "shell.exec/v1").served_by, None);
    assert!(!draft.pick_served_by("code.read/v1", "not-a-candidate"));
    assert!(draft.pick_served_by("code.read/v1", "fixture-conflict"));
    let sent = configure("agent_00000002", &draft.changes(), 1, "tool_name_clash").unwrap();
    assert_eq!(sent.params(), &case("tool_name_clash")["request"]["params"]);
}

/// Two checked capabilities that would put one tool name in the tool list
/// hold Save back, and the row the person changed says which.
#[test]
fn a_tool_name_in_two_capabilities_holds_save_back() {
    let mut read = sample("fresh");
    read.other.as_mut().unwrap().capabilities[0].tools[0].name = "read".into();
    let mut draft = Draft::new(read);
    assert!(clashes(draft.edited()).is_empty());
    draft.toggle(&Item::capability("code.search/v1"), false);
    assert_eq!(
        clashes(draft.edited()),
        [Clash {
            tool: "read".into(),
            capabilities: vec!["code.read/v1".into(), "code.search/v1".into()]
        }]
    );
    let save = Save::default();
    assert!(!can_save(Mode::Alfonso, &draft, &save, NO_PLUGINS));
    assert_eq!(
        foot_note(Mode::Alfonso, &draft, &save, NO_PLUGINS),
        Some(("Uncheck one read first".into(), true))
    );
    let shown = drawn(&draft, &unknown_roster, &save);
    assert_eq!(
        row(&shown, "code.search/v1").note,
        Some(Note {
            text: "fixture-search\u{2019}s read and fixture-read\u{2019}s read (Code reading) can\u{2019}t both be in the tool list. Uncheck one.".into(),
            tone: Tone::Danger,
        })
    );
    assert_eq!(
        row(&shown, "code.read/v1").note,
        None,
        "only the changed row says it"
    );
    draft.toggle_tool("code.read/v1", "read");
    assert!(clashes(draft.edited()).is_empty());
    assert!(can_save(Mode::Alfonso, &draft, &save, NO_PLUGINS));
}

/// One module giving the same tool to two checked capabilities puts it in
/// the tool list once, so nothing clashes: Prefrontal's built-in personas
/// list one module's shell tool under both running commands and waiting on
/// them.
#[test]
fn one_module_giving_a_tool_to_two_capabilities_is_no_clash() {
    let mut read = sample("fresh");
    let source = read
        .listed
        .capabilities
        .iter()
        .find(|row| row.tag == "code.read/v1")
        .unwrap();
    let module = source.served_by.clone();
    let tool = source.tools[0].name.clone();
    let other = &mut read.other.as_mut().unwrap().capabilities[0];
    other.served_by = module;
    other.tools[0].name = tool;
    other.checked = true;
    let draft = Draft::new(read);
    assert!(clashes(draft.edited()).is_empty());
    assert!(
        foot_note(Mode::Alfonso, &draft, &Save::default(), NO_PLUGINS)
            .is_none_or(|(note, _)| !note.starts_with("Uncheck one"))
    );
}

/// One press sends once; saving the same batch again after any failure
/// sends the same request under the same key, and a different batch gets a
/// new key.
#[test]
fn a_retry_keeps_its_request_key() {
    let mut draft = fresh();
    draft.toggle(&Item::capability("shell.exec/v1"), false);
    let mut save = Save::default();
    let batch = draft.batch().unwrap();
    let (operation, first) = save
        .request_batch("agent_00000002", &batch, || "first".into())
        .unwrap();
    assert_eq!(operation, first.operation());
    save.start_batch(batch.clone(), first.clone());
    assert!(save.sending());
    assert_eq!(
        save.request_batch("agent_00000002", &batch, || "x".into()),
        None
    );
    let lost = Refused::Unknown("Agent Coordination didn\u{2019}t answer in time.".into());
    assert_eq!(
        save.finish_batch(&mut draft, &first, Err(lost.clone())),
        Some(Err(lost))
    );
    let (_, again) = save
        .request_batch("agent_00000002", &batch, || "second".into())
        .unwrap();
    assert_eq!(again, first, "the retry is the same request");
    assert_eq!(again.params()["requestKey"], "first");
    draft.toggle(&Item::capability("code.read/v1"), false);
    let (_, other) = save
        .request_batch("agent_00000002", &draft.batch().unwrap(), || {
            "second".into()
        })
        .unwrap();
    assert_eq!(other.params()["requestKey"], "second");
    // An answer to a request that isn't on its way is not this batch's.
    assert_eq!(
        save.finish_batch(&mut draft, &other, Ok(Configured { revision: 1 })),
        None
    );
}

/// Nothing is sent before a read has given the revision to save against,
/// nor an empty batch.
#[test]
fn save_waits_for_a_change_and_a_revision() {
    let mut draft = fresh();
    let save = Save::default();
    assert!(!can_save(Mode::Alfonso, &draft, &save, NO_PLUGINS));
    assert_eq!(draft.batch(), None);
    draft.toggle(&Item::capability("code.read/v1"), false);
    assert!(can_save(Mode::Alfonso, &draft, &save, NO_PLUGINS));
    let batch = draft.batch().expect("a change over a read's revision");
    assert!(save.request_batch("a", &batch, || "k".into()).is_some());
    let mut hire = sample("fresh");
    hire.revision = None;
    let mut hire = Draft::new(hire);
    hire.toggle(&Item::capability("code.read/v1"), false);
    assert_eq!(hire.batch(), None);
    assert!(!can_save(Mode::Alfonso, &hire, &save, NO_PLUGINS));
    assert!(
        can_save(Mode::Hire, &hire, &save, NO_PLUGINS),
        "Done takes the choices back to the form"
    );
}

/// While Prefrontal takes no configuration changes, Save says so plainly
/// in the foot; the batch and every row stay as the person made them.
#[test]
fn the_disabled_gate_refusal_reads_plainly() {
    let mut draft = fresh();
    draft.toggle(&Item::capability("code.read/v1"), false);
    let mut save = Save::default();
    let batch = draft.batch().unwrap();
    let (_, request) = save.request_batch("a", &batch, || "k".into()).unwrap();
    save.start_batch(batch, request.clone());
    save.finish_batch(&mut draft, &request, Err(Refused::WritesUnavailable));
    assert_eq!(
        foot_note(Mode::Alfonso, &draft, &save, NO_PLUGINS),
        Some((
            "Saving waits for an update to Agent Coordination.".into(),
            true
        ))
    );
    assert_eq!(draft.changes().len(), 1);
    // Another change is another batch, which the refusal didn't answer.
    draft.toggle(&Item::capability("shell.exec/v1"), false);
    assert_eq!(
        foot_note(Mode::Alfonso, &draft, &save, NO_PLUGINS),
        Some(("2 changes".into(), false))
    );
}

#[test]
fn every_refusal_reads_in_words_of_the_apps_own() {
    let all = [
        Refused::WritesUnavailable,
        Refused::Changed(Some(1)),
        Refused::Moving,
        Refused::DeliveryNotAllowed,
        Refused::Locked,
        Refused::ServedByUnknown,
        Refused::ToolNameClash,
        Refused::FlowUnconfirmed,
        Refused::FlowPending,
        Refused::FlowAlone,
        Refused::FlowNotInstalled,
        Refused::FlowRefused,
        Refused::OperatorOnly,
        Refused::Busy,
        Refused::Other,
        Refused::Unreached("This computer can\u{2019}t reach it.".into()),
        Refused::Unknown("No answer came.".into()),
    ];
    let mut seen = BTreeSet::new();
    for refused in all {
        let words = refusal_words(&refused);
        for raw in ["_", "prefrontal", "configure", "revision"] {
            assert!(!words.to_lowercase().contains(raw), "{refused:?}: {words}");
        }
        assert!(
            seen.insert(words.to_string()),
            "{refused:?} shares its words"
        );
    }
    assert!(
        refusal_words(&Refused::Unknown("No answer came.".into())).contains("may have been saved")
    );
}

/// Prefrontal doesn't say which capability made the clash it refused, so
/// each row whose module the batch changed says it.
#[test]
fn a_refused_clash_marks_the_rows_whose_module_changed() {
    let mut draft = fresh();
    draft.pick_served_by("code.read/v1", "fixture-conflict");
    let mut save = Save::default();
    let batch = draft.batch().unwrap();
    let (_, request) = save.request_batch("a", &batch, || "k".into()).unwrap();
    save.start_batch(batch, request.clone());
    save.finish_batch(&mut draft, &request, Err(Refused::ToolNameClash));
    let shown = drawn(&draft, &unknown_roster, &save);
    let read = row(&shown, "code.read/v1");
    assert!(read.refused && read.changed);
    assert_eq!(
        read.note.as_ref().map(|note| note.text.as_str()),
        Some(CLASH_REFUSED)
    );
    assert!(!row(&shown, "web.search/v1").refused);
}

/// A flow whose module this computer doesn't run is greyed, says which, and
/// can't be checked; until the roster is read, nothing is greyed.
#[test]
fn a_flow_whose_module_isnt_running_is_greyed() {
    let draft = fresh();
    let runs_mock_only = |module: &str| Some(module == "mock");
    let shown = drawn(&draft, &runs_mock_only, &Save::default());
    let flow = row(&shown, "phone-template");
    assert_eq!((flow.check, flow.checkable), (Check::Greyed, false));
    assert_eq!(
        flow.note,
        Some(Note {
            text: "Needs plexus, which this computer doesn\u{2019}t run.".into(),
            tone: Tone::Warn
        })
    );
    assert_eq!(flow.install.as_deref(), Some("plexus"));
    let shown = drawn(&draft, &unknown_roster, &Save::default());
    let flow = row(&shown, "phone-template");
    assert_eq!(
        (flow.check, flow.checkable, flow.note.clone()),
        (Check::Off, true, None)
    );
    assert_eq!(
        needs_modules(&["A", "B", "C"]),
        "Needs A, B and C, which this computer doesn\u{2019}t run."
    );
}

/// A flow's row says what its template is for and nothing of the
/// template's inputs. Checking or unchecking it is a change of its check
/// alone, which Save takes on its own, even where Prefrontal holds values
/// for those inputs: the batch never names them, so they stay as they are.
#[test]
fn a_flow_changes_by_its_check_alone() {
    let mut draft = Draft::new(sample("after_changes"));
    let shown = drawn(&draft, &unknown_roster, &Save::default());
    assert_eq!(
        row(&shown, "phone-template").summary.as_deref(),
        Some("A test flow.")
    );
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert!(can_save(
        Mode::Alfonso,
        &draft,
        &Save::default(),
        NO_PLUGINS
    ));
    let sent = configure("agent_00000002", &draft.changes(), 1, "flow-off").unwrap();
    assert_eq!(
        sent.params()["changes"],
        json!([{"kind": "flow", "id": "phone-template", "checked": false}])
    );
    assert_eq!(sent.params()["expectedRevision"], json!(1));
    assert_eq!(sent.params()["requestKey"], json!("flow-off"));
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert!(draft.changes().is_empty(), "checked again, as read");
}

/// Each flow stands under the heading its mark names, in the order
/// Automatic, Started by the Alfonso when needed, then the plain heading
/// for the flows Prefrontal doesn't mark either way. The marks are
/// synthetic.
#[test]
fn flows_stand_under_the_heading_their_mark_names() {
    let draft = marked(&[
        ("board-tidy", "automatic"),
        ("phone-template", "on_demand"),
        ("remind-at", "synthetic_unknown_mark"),
    ]);
    let shown = drawn_in(Tab::Flows, &draft, &unknown_roster, &Save::default());
    assert_eq!(
        headings(&shown),
        [
            (AUTOMATIC, Some("1")),
            ("Started by Mae when needed", Some("1")),
            (FLOWS, Some("1")),
        ]
    );
    let ids = |section: &Section| -> Vec<String> {
        section.rows.iter().map(|row| row.item.id.clone()).collect()
    };
    assert_eq!(ids(&shown[0]), ["board-tidy"]);
    assert_eq!(ids(&shown[1]), ["phone-template"]);
    assert_eq!(
        ids(&shown[2]),
        ["remind-at"],
        "an unknown mark says nothing"
    );
    assert_eq!(
        shown[0].about.as_ref().map(|about| about.words.as_str()),
        Some(
            "CortexKit sets these up for Mae. They use Mae\u{2019}s project when a project is needed."
        )
    );
    assert_eq!(
        shown[1].about.as_ref().map(|about| about.words.as_str()),
        Some("Mae supplies the details, such as a repository or branch, each time.")
    );
    assert_eq!(shown[2].about, None);
    // Two marked one way stand together, in the read's order.
    let both = marked(&[("board-tidy", "on_demand"), ("remind-at", "on_demand")]);
    let shown = drawn_in(Tab::Flows, &both, &unknown_roster, &Save::default());
    assert_eq!(
        headings(&shown),
        [
            ("Started by Mae when needed", Some("2")),
            (FLOWS, Some("1"))
        ]
    );
    assert_eq!(ids(&shown[0]), ["board-tidy", "remind-at"]);
}

/// A read from before flows were marked groups every flow under the plain
/// heading: a mandatory flow with no inputs is not taken to run by itself,
/// nor is any flow placed by its name.
#[test]
fn unmarked_flows_are_never_taken_to_run_by_themselves() {
    let shown = drawn_in(Tab::Flows, &fresh(), &unknown_roster, &Save::default());
    assert_eq!(headings(&shown), [(FLOWS, Some("3"))]);
    let board = row(&shown, "board-tidy");
    assert_eq!(
        (board.check, board.tag),
        (Check::Locked, Some(Tag::Mandatory))
    );
}

/// The pinned `fresh` read marked as `marked` marks it, with every flow
/// also saved checked and served on this computer: synthetic, because no
/// flow of the older agent-configuration-v1.5 samples is one the Alfonso can
/// use.
fn marked_and_served(runs: &[(&str, &str)]) -> Draft {
    let mut reply = case("fresh")["reply"].clone();
    for flow in reply["result"]["flows"].as_array_mut().unwrap() {
        let package = flow["package"].as_str().unwrap().to_owned();
        if let Some((_, mark)) = runs.iter().find(|(named, _)| *named == package) {
            flow["runs"] = json!(mark);
        }
        flow["checked"] = json!(true);
        flow["state"] = json!("served");
    }
    Draft::new(configuration(&serde_json::to_vec(&reply).unwrap()).unwrap())
}

/// The Flows tab's groups of `draft` on an existing Alfonso's page, with
/// nothing turned off by the persona.
fn grouped(draft: &Draft) -> flow_groups::FlowGroups {
    let names = ModuleNames::default();
    let templates = templates();
    let opened = BTreeSet::new();
    let save = Save::default();
    flow_groups::flow_groups(
        Mode::Alfonso,
        draft,
        &Context {
            name: NAME,
            names: &names,
            runs: &unknown_roster,
            templates: &templates,
            opened: &opened,
            save: &save,
        },
        &BTreeSet::new(),
    )
}

fn grouped_ids(rows: &[flow_groups::FlowRow]) -> Vec<&str> {
    rows.iter().map(|row| row.row.item.id.as_str()).collect()
}

/// The groups that follow the headings above, from the same
/// agent-configuration-v1.5 samples and marks. A mark places only a flow the Alfonso can use: as read,
/// board-tidy and remind-at aren't served here and phone-template isn't
/// checked, so whatever their marks none is available, and each keeps its
/// check or lock. Saved checked and served, each stands in Available
/// under the group its mark names, an unknown mark under Other, in the
/// read's order.
#[test]
fn flows_stand_in_the_available_group_their_mark_names() {
    let marks = [
        ("board-tidy", "automatic"),
        ("phone-template", "on_demand"),
        ("remind-at", "synthetic_unknown_mark"),
    ];
    let as_read = grouped(&marked(&marks));
    assert_eq!(as_read.available.count, Some(0));
    assert_eq!(
        grouped_ids(&as_read.unavailable),
        ["board-tidy", "remind-at"]
    );
    assert_eq!(grouped_ids(&as_read.other_choices), ["phone-template"]);
    let board = &as_read.unavailable[0].row;
    assert_eq!(
        (board.check, board.checkable, board.tag),
        (Check::Locked, false, Some(Tag::Mandatory))
    );
    let phone = &as_read.other_choices[0].row;
    assert_eq!((phone.check, phone.checkable), (Check::Off, true));
    let served = grouped(&marked_and_served(&marks));
    let available = &served.available;
    assert_eq!(available.count, Some(3));
    assert_eq!(grouped_ids(&available.automatic), ["board-tidy"]);
    assert_eq!(grouped_ids(&available.on_demand), ["phone-template"]);
    assert_eq!(
        grouped_ids(&available.other),
        ["remind-at"],
        "an unknown mark says nothing"
    );
    assert!(
        !available.set_up_by_persona(),
        "a row of the older samples doesn't say the persona declares it"
    );
    let board = &available.automatic[0].row;
    assert_eq!(
        (board.check, board.checkable, board.tag),
        (Check::Locked, false, Some(Tag::Mandatory))
    );
    let phone = &available.on_demand[0].row;
    assert_eq!(
        (phone.check, phone.checkable, phone.tag),
        (Check::On, true, Some(Tag::Optional))
    );
    // Two marked one way stand together, in the read's order.
    let both = grouped(&marked_and_served(&[
        ("board-tidy", "on_demand"),
        ("remind-at", "on_demand"),
    ]));
    assert!(both.available.automatic.is_empty());
    assert_eq!(
        grouped_ids(&both.available.on_demand),
        ["board-tidy", "remind-at"]
    );
    assert_eq!(grouped_ids(&both.available.other), ["phone-template"]);
    assert_eq!(both.available.count, Some(3));
}

/// The groups from the same read from before flows were marked: no flow
/// is taken to run by itself or on demand. As read, none is available;
/// saved checked and served, all three stand under Other, and the
/// mandatory one keeps its lock.
#[test]
fn unmarked_flows_stand_under_other_never_automatic() {
    let as_read = grouped(&fresh());
    assert_eq!(
        as_read.available,
        flow_groups::Available {
            count: Some(0),
            ..Default::default()
        }
    );
    let served = grouped(&marked_and_served(&[]));
    let available = &served.available;
    assert!(available.automatic.is_empty() && available.on_demand.is_empty());
    assert_eq!(
        grouped_ids(&available.other),
        ["board-tidy", "phone-template", "remind-at"]
    );
    assert_eq!(available.count, Some(3));
    let board = &available.other[0].row;
    assert_eq!(
        (board.check, board.checkable, board.tag),
        (Check::Locked, false, Some(Tag::Mandatory))
    );
}

#[test]
fn a_capability_whose_provider_is_down_says_so() {
    let draft = Draft::new(sample("provider_down"));
    let shown = drawn(&draft, &unknown_roster, &Save::default());
    assert_eq!(
        row(&shown, "web.search/v1").note,
        Some(Note {
            text: "fixture-web isn\u{2019}t running right now.".into(),
            tone: Tone::Warn
        })
    );
    assert_eq!(row(&shown, "code.read/v1").note, None);
}

/// Each tab's sections and counts, the line under the persona's tools, and
/// the tag of what the persona doesn't list: a tool keeps it, a skill under
/// Other skills goes without, its heading saying as much.
#[test]
fn each_tab_lists_the_persona_then_the_others() {
    let draft = fresh();
    let tab = |tab| drawn_in(tab, &draft, &unknown_roster, &Save::default());
    let tools = tab(Tab::Tools);
    assert_eq!(
        headings(&tools),
        [
            (FROM_PERSONA, Some("15 capabilities")),
            (OTHER_TOOLS, Some("1"))
        ]
    );
    assert_eq!(headings(&tab(Tab::Flows)), [(FLOWS, Some("3"))]);
    let skills = tab(Tab::Skills);
    assert_eq!(
        headings(&skills),
        [(FROM_PERSONA, Some("2")), (OTHER_SKILLS, Some("1"))]
    );
    assert_eq!(
        skills[1].about.as_ref().map(|about| about.words.as_str()),
        Some(OTHER_SKILLS_ABOUT)
    );
    for other in [Tab::Workers, Tab::Plugins, Tab::Abilities, Tab::Memory] {
        assert!(
            tab(other).is_empty(),
            "{other:?} is drawn from its own read"
        );
    }
    let about = tools[0]
        .about
        .clone()
        .expect("the persona's tools say how they reach the model");
    assert_eq!(
        about.words,
        "Direct lists the tools in the prompt. Pinned adds a short note so Mae can call them from \
         code. Search lets Mae find them when needed. These choices don\u{2019}t grant permission \
         or change what workers can use."
    );
    let strong: Vec<&str> = about
        .strong
        .iter()
        .map(|range| &about.words[range.clone()])
        .collect();
    assert_eq!(strong, ["Direct", "Pinned", "Search"]);
    assert_eq!(row(&tools, "code.search/v1").tag, Some(Tag::NotInPersona));
    assert_eq!(row(&skills, "fixture-extra").tag, None);
    assert_eq!(row(&skills, "fixture-notes").tag, Some(Tag::Optional));
    assert_eq!(
        row(&tools, "code.read/v1").tools.as_deref(),
        Some("read \u{b7} outline")
    );
    let after = drawn(
        &Draft::new(sample("after_changes")),
        &unknown_roster,
        &Save::default(),
    );
    assert_eq!(row(&after, "code.read/v1").tools.as_deref(), Some("read"));
}

/// A read with no flows and no skills at all leaves those tabs without
/// sections, and each says so for the Alfonso, or before a hire for the
/// persona.
#[test]
fn a_tab_with_nothing_says_so() {
    let mut read = sample("fresh");
    read.listed.flows.clear();
    read.listed.skills.clear();
    if let Some(other) = &mut read.other {
        other.flows.clear();
        other.skills.clear();
    }
    let draft = Draft::new(read);
    for tab in [Tab::Flows, Tab::Skills] {
        assert!(drawn_in(tab, &draft, &unknown_roster, &Save::default()).is_empty());
    }
    assert_eq!(
        nothing_in(Tab::Flows, Some("Mae")).as_deref(),
        Some("No flows are available for Mae.")
    );
    assert_eq!(
        nothing_in(Tab::Skills, None).as_deref(),
        Some("No skills are available for this persona.")
    );
    assert_eq!(nothing_in(Tab::Tools, Some("Mae")), None);
}

/// An Alfonso's page has every tab, in order; before a hire only Tools,
/// Flows and Skills. The arrows step along them and wrap; Home and End go to
/// the ends.
#[test]
fn the_tabs_follow_the_mode_and_the_keys_move_round() {
    assert_eq!(tabs(Mode::Alfonso), Tab::ALL);
    let words: Vec<&str> = Tab::ALL.iter().map(|tab| tab.words()).collect();
    assert_eq!(
        words,
        [
            "Tools",
            "Flows",
            "Skills",
            "Workers",
            "Plugins",
            "Abilities",
            "Memory"
        ]
    );
    for mode in [Mode::Hire, Mode::Preview] {
        assert_eq!(tabs(mode), [Tab::Tools, Tab::Flows, Tab::Skills]);
    }
    assert_eq!(Tab::default(), Tab::Tools);
    let all = tabs(Mode::Alfonso);
    assert_eq!(moved(all, Tab::Tools, Move::Next), Tab::Flows);
    assert_eq!(moved(all, Tab::Memory, Move::Next), Tab::Tools);
    assert_eq!(moved(all, Tab::Tools, Move::Previous), Tab::Memory);
    assert_eq!(moved(all, Tab::Skills, Move::First), Tab::Tools);
    assert_eq!(moved(all, Tab::Skills, Move::Last), Tab::Memory);
    let hire = tabs(Mode::Preview);
    assert_eq!(moved(hire, Tab::Skills, Move::Next), Tab::Tools);
    assert_eq!(moved(hire, Tab::Tools, Move::Last), Tab::Skills);
    assert_eq!(moved(hire, Tab::Workers, Move::Next), Tab::Tools);
}

/// A tool can be off in the current plan without anyone editing the list.
#[test]
fn an_opened_capability_lists_its_tools() {
    let draft = Draft::new(sample("after_changes"));
    let names = ModuleNames::default();
    let opened = BTreeSet::from([
        Item::capability("code.read/v1"),
        Item::capability("board/v1"),
    ]);
    let save = Save::default();
    let shown = sections(
        Tab::Tools,
        &draft,
        &Context {
            name: NAME,
            names: &names,
            runs: &unknown_roster,
            templates: &[],
            opened: &opened,
            save: &save,
        },
    );
    let read = row(&shown, "code.read/v1");
    assert!(read.open);
    assert_eq!(
        read.tool_rows,
        [
            ToolRow {
                name: "read".into(),
                on: true,
                enabled: true,
                note: None
            },
            ToolRow {
                name: "outline".into(),
                on: false,
                enabled: true,
                note: Some("Off".into())
            },
        ]
    );
    assert!(
        row(&shown, "board/v1").tool_rows.is_empty(),
        "a mandatory row stays closed"
    );
}

#[test]
fn the_foot_counts_the_changes_or_names_the_defaults() {
    let mut draft = fresh();
    let save = Save::default();
    assert_eq!(foot_note(Mode::Alfonso, &draft, &save, NO_PLUGINS), None);
    assert_eq!(
        foot_note(Mode::Hire, &draft, &save, NO_PLUGINS),
        Some((DEFAULTS.into(), false))
    );
    draft.toggle(&Item::skill("fixture-notes"), false);
    assert_eq!(
        foot_note(Mode::Alfonso, &draft, &save, NO_PLUGINS),
        Some(("1 change".into(), false))
    );
    assert!(draft.reset());
    assert!(draft.changes().is_empty());
}

/// The details row counts what is checked.
#[test]
fn made_of_counts_what_is_checked() {
    assert_eq!(
        made_of(&sample("fresh"), true),
        "13 capabilities, 2 flows, 1 skill, its memory profile"
    );
    assert_eq!(
        made_of(&sample("after_changes"), false),
        "14 capabilities, 3 flows, 2 skills"
    );
}

/// An existing Alfonso's skills are counted from its skill inventory alone:
/// those its persona asks for, installed, that it can find now. The rows are
/// made up for this test; no service has recorded an inventory yet.
#[test]
fn made_of_counts_the_skills_of_an_inventory_that_the_persona_asks_for_and_reach_it() {
    let words = |inventory: Option<Value>| {
        let mut reply = case("fresh")["reply"].clone();
        if let Some(inventory) = inventory {
            reply["result"]["skillInventory"] = inventory;
        }
        let read = agent_configuration_reply(Ok(serde_json::to_vec(&reply).unwrap())).unwrap();
        made_of(&read, true)
    };
    let inventory = |rows: &[Value]| {
        let rows: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(at, over)| {
                let mut row = json!({
                    "id": format!("synthetic:{at}"), "title": "Synthetic skill",
                    "source": {"kind": "shared", "label": "Synthetic source"},
                    "effective": "search", "default": "search", "override": null,
                    "allowed": ["off", "search", "pinned"], "pinState": "absent",
                });
                for (name, value) in over.as_object().unwrap() {
                    row[name] = value.clone();
                }
                row
            })
            .collect();
        Some(json!({"revision": "synthetic-1", "items": rows, "unavailableSources": []}))
    };
    let none = "13 capabilities, 2 flows, its memory profile";
    let one = "13 capabilities, 2 flows, 1 skill, its memory profile";
    let two = "13 capabilities, 2 flows, 2 skills, its memory profile";

    assert_eq!(words(None), none, "no inventory: the older list isn't used");
    let recommended = json!({"personaNeed": "recommended"});
    let required = json!({
        "personaNeed": "mandatory", "effective": "pinned", "reasonCode": "persona_required",
    });
    assert_eq!(words(inventory(std::slice::from_ref(&recommended))), one);
    assert_eq!(words(inventory(&[recommended.clone(), required])), two);
    for (why, over) in [
        ("the persona says nothing of it", json!({})),
        ("optional", json!({"personaNeed": "optional"})),
        (
            "turned off",
            json!({"personaNeed": "recommended", "effective": "off", "override": "off"}),
        ),
        (
            "not installed",
            json!({"personaNeed": "recommended", "reasonCode": "not_installed"}),
        ),
        (
            "nothing known of whether it reaches the Alfonso",
            json!({"personaNeed": "recommended", "effective": null}),
        ),
        (
            "a choice this app doesn't know",
            json!({"personaNeed": "recommended", "effective": "synthetic_new_word"}),
        ),
    ] {
        assert_eq!(words(inventory(std::slice::from_ref(&over))), none, "{why}");
        assert_eq!(words(inventory(&[recommended.clone(), over])), one, "{why}");
    }
}

#[test]
fn the_head_names_the_alfonso_and_its_persona() {
    assert_eq!(title("Mae"), "What Mae is made of");
    assert_eq!(
        persona_line(Some("Engineer"), false).as_deref(),
        Some("Engineer persona")
    );
    assert_eq!(
        persona_line(Some("Engineer"), true).as_deref(),
        Some("Engineer persona \u{b7} nothing is made until you hire")
    );
    assert_eq!(persona_line(None, false), None);
    assert_eq!(capabilities(14), "14 capabilities");
    assert_eq!(capabilities(1), "1 capability");
}

/// A plugin switched on or off counts as a change in the foot, and is
/// enough for Save on its own, even before Prefrontal's read gave a
/// revision; while its call is on its way, the foot says Saving and Save
/// waits.
#[test]
fn a_plugin_switch_is_a_change_save_takes() {
    let draft = fresh();
    let save = Save::default();
    let switched = PluginSave {
        changes: 1,
        sending: false,
    };
    assert!(!can_save(Mode::Alfonso, &draft, &save, NO_PLUGINS));
    assert!(can_save(Mode::Alfonso, &draft, &save, switched));
    assert_eq!(
        foot_note(Mode::Alfonso, &draft, &save, switched),
        Some(("1 change".into(), false))
    );
    let mut unrevised = sample("fresh");
    unrevised.revision = None;
    assert!(can_save(
        Mode::Alfonso,
        &Draft::new(unrevised),
        &save,
        switched
    ));
    let sending = PluginSave {
        changes: 0,
        sending: true,
    };
    assert!(!can_save(Mode::Alfonso, &draft, &save, sending));
    assert_eq!(
        foot_note(Mode::Alfonso, &draft, &save, sending),
        Some((SAVING.into(), false))
    );
}

/// The hire form's preview shows a persona's defaults with nothing to
/// change: no check, choice, picker or single tool takes a press, nothing
/// offers an install, and there is nothing to save.
#[test]
fn the_hire_forms_preview_of_a_persona_changes_nothing() {
    let runs = |module: &str| Some(module != "mock");
    for name in ["fresh", "persona_defaults"] {
        let draft = Draft::new(sample(name));
        let before = drawn(&draft, &runs, &Save::default());
        assert!(
            before
                .iter()
                .flat_map(|section| &section.rows)
                .any(|row| row.checkable),
            "{name}: the page itself offers changes"
        );
        let shown = read_only(before);
        for row in shown.iter().flat_map(|section| &section.rows) {
            assert!(!row.checkable, "{name} {}", row.item.id);
            assert!(
                row.delivery
                    .as_ref()
                    .is_none_or(|choice| choice.allowed == [false; 3]),
                "{name} {}",
                row.item.id
            );
            assert!(row.served_by.as_ref().is_none_or(|served| !served.enabled));
            assert!(row.tool_rows.iter().all(|tool| !tool.enabled));
            assert_eq!(row.install, None, "{name} {}", row.item.id);
        }
        assert!(!can_save(
            Mode::Preview,
            &draft,
            &Save::default(),
            NO_PLUGINS
        ));
        assert_eq!(
            foot_note(Mode::Preview, &draft, &Save::default(), NO_PLUGINS).map(|(note, _)| note),
            Some(DEFAULTS.into())
        );
    }
}
