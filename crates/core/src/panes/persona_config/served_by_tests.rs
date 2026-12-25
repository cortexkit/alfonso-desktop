//! What the Tools tab shows and Save sends once the person picks another
//! module under Served by, over Agent Coordination's v1.12 reads,
//! whose capabilities list each candidate module's own tools.
//!
//! In `fresh`, Code reading (`code.read/v1`) is served by `fixture-read`
//! (`read`, `outline`) and could be by `fixture-conflict` (`web`). Web
//! search (`web.search/v1`) is served by `fixture-web` and could be by
//! `fixture-web-unreadable`, whose tools can't be read, so it has no entry.

use serde_json::{Value, json};

use super::*;
use crate::wire::agent_configuration::{agent_configuration_reply, configuration, configure_reply};

const SAMPLES: &str =
    include_str!("../../../../../fixtures/agent-configuration-v1.12/samples.json");
/// Pinned reads from before capabilities listed their candidates' tools.
const OLDER: &str = include_str!("../../../../../fixtures/agent-configuration-v1.5/samples.json");

const READ: &str = "code.read/v1";
const WEB: &str = "web.search/v1";

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples[name].clone()
}

fn sample(name: &str) -> Configuration {
    configuration(&serde_json::to_vec(&case(name)["reply"]).unwrap()).unwrap()
}

fn capability<'a>(config: &'a Configuration, tag: &str) -> &'a Capability {
    config
        .capabilities()
        .find(|found| found.tag == tag)
        .unwrap()
}

/// The capability's tools as the draft holds them: each name and whether
/// it is on.
fn tools(draft: &Draft, tag: &str) -> Vec<(String, bool)> {
    capability(draft.edited(), tag)
        .tools
        .iter()
        .map(|tool| (tool.name.clone(), !tool.unticked))
        .collect()
}

fn on(names: &[(&str, bool)]) -> Vec<(String, bool)> {
    names
        .iter()
        .map(|(name, on)| ((*name).to_owned(), *on))
        .collect()
}

/// The row of `tag` on the Tools tab, with that capability opened.
fn opened_row(draft: &Draft, tag: &str) -> Row {
    let names = ModuleNames::default();
    let opened = BTreeSet::from([Item::capability(tag)]);
    let save = Save::default();
    sections(
        Tab::Tools,
        draft,
        &Context {
            name: "Mae",
            names: &names,
            runs: &|_| None,
            templates: &[],
            opened: &opened,
            save: &save,
        },
    )
    .into_iter()
    .flat_map(|section| section.rows)
    .find(|row| row.item.id == tag)
    .unwrap()
}

/// The single tools an opened row lists: each name and whether it is on.
fn listed(row: &Row) -> Vec<(String, bool)> {
    row.tool_rows
        .iter()
        .map(|tool| (tool.name.clone(), tool.on))
        .collect()
}

/// The reader takes each candidate's tools by module id; a candidate whose
/// tools can't be read has no entry, and an older read none at all.
#[test]
fn the_reader_takes_each_candidates_tools() {
    let fresh = sample("fresh");
    let read = capability(&fresh, READ);
    assert_eq!(read.candidate_tools["fixture-read"], read.tools);
    assert_eq!(
        read.candidate_tools["fixture-conflict"],
        [Tool {
            name: "web".into(),
            unticked: false
        }]
    );
    let web = capability(&fresh, WEB);
    assert_eq!(web.candidates, ["fixture-web", "fixture-web-unreadable"]);
    assert!(!web.candidate_tools.contains_key("fixture-web-unreadable"));
    let older: Value = serde_json::from_str(OLDER).unwrap();
    let older = configuration(&serde_json::to_vec(&older["fresh"]["reply"]).unwrap()).unwrap();
    assert!(capability(&older, READ).candidate_tools.is_empty());
}

/// Picking another module shows that module's own tools, all on, in the
/// opened list and in the line under the summary; the module it replaced
/// leaves none behind.
#[test]
fn a_picked_module_shows_its_own_tools_all_on() {
    let mut draft = Draft::new(sample("fresh"));
    assert_eq!(
        listed(&opened_row(&draft, READ)),
        on(&[("read", true), ("outline", true)])
    );
    assert!(draft.pick_served_by(READ, "fixture-conflict"));
    let row = opened_row(&draft, READ);
    assert_eq!(listed(&row), on(&[("web", true)]));
    assert_eq!(row.tools.as_deref(), Some("web"));
    assert!(!row.tools_unread);
}

/// Unchecking a tool of the picked module, switching back and then
/// forward again shows each module's checks as the person last left
/// them: the saved module's saved checks with the draft's changes on top.
#[test]
fn switching_back_shows_each_modules_checks_as_last_left() {
    // `outline` is saved off.
    let mut draft = Draft::new(sample("after_changes"));
    assert!(draft.toggle_tool(READ, "read"));
    assert!(draft.pick_served_by(READ, "fixture-conflict"));
    assert_eq!(tools(&draft, READ), on(&[("web", true)]));
    assert!(draft.toggle_tool(READ, "web"));
    assert!(draft.pick_served_by(READ, "fixture-read"));
    assert_eq!(
        tools(&draft, READ),
        on(&[("read", false), ("outline", false)])
    );
    assert_eq!(opened_row(&draft, READ).tools, None, "nothing of it on");
    assert!(draft.pick_served_by(READ, "fixture-conflict"));
    assert_eq!(tools(&draft, READ), on(&[("web", false)]));
    assert_eq!(opened_row(&draft, READ).tools, None);
    // Forgetting every change forgets the checks left under each module.
    assert!(draft.reset());
    assert!(draft.pick_served_by(READ, "fixture-conflict"));
    assert_eq!(tools(&draft, READ), on(&[("web", true)]));
}

/// A module whose tools can't be read shows one line in place of them and
/// no line of names under the summary; nothing of it can be unchecked.
#[test]
fn a_module_whose_tools_cant_be_read_shows_one_line() {
    let mut draft = Draft::new(sample("fresh"));
    assert!(!opened_row(&draft, WEB).tools_unread);
    assert!(draft.pick_served_by(WEB, "fixture-web-unreadable"));
    let row = opened_row(&draft, WEB);
    assert!(row.tools_unread);
    assert!(row.tool_rows.is_empty());
    assert_eq!(row.tools, None);
    assert!(!draft.toggle_tool(WEB, "web"), "the old module's tool");
    let mut change = Change::new(Kind::Capability, WEB);
    change.served_by = Some("fixture-web-unreadable".into());
    assert_eq!(draft.changes(), [change]);
    assert!(draft.pick_served_by(WEB, "fixture-web"));
    let row = opened_row(&draft, WEB);
    assert!(!row.tools_unread);
    assert_eq!(listed(&row), on(&[("web", true)]));
    assert_eq!(row.tools.as_deref(), Some("web"));
    assert!(draft.changes().is_empty());
}

/// A read from before capabilities listed their candidates' tools has
/// none for a module the person picks, but still shows the saved module's
/// own.
#[test]
fn an_older_read_shows_no_tools_for_another_module() {
    let mut read = sample("fresh");
    let others = read
        .other
        .iter_mut()
        .flat_map(|other| &mut other.capabilities);
    for capability in read.listed.capabilities.iter_mut().chain(others) {
        capability.candidate_tools.clear();
    }
    let mut draft = Draft::new(read);
    let row = opened_row(&draft, READ);
    assert!(!row.tools_unread);
    assert_eq!(listed(&row), on(&[("read", true), ("outline", true)]));
    assert!(draft.pick_served_by(READ, "fixture-conflict"));
    let row = opened_row(&draft, READ);
    assert!(row.tools_unread);
    assert!(row.tool_rows.is_empty());
    assert_eq!(row.tools, None);
    assert!(draft.pick_served_by(READ, "fixture-read"));
    let row = opened_row(&draft, READ);
    assert!(!row.tools_unread);
    assert_eq!(listed(&row), on(&[("read", true), ("outline", true)]));
}

/// A tool only the module picked over has is never sent with the new
/// module: Prefrontal refuses an unchecked tool the new module doesn't
/// serve. A saved one that was off is sent back on, with the new module's
/// own checks.
#[test]
fn an_old_modules_tool_is_never_sent_with_a_new_module() {
    let mut draft = Draft::new(sample("fresh"));
    draft.pick_served_by(READ, "fixture-conflict");
    draft.toggle_tool(READ, "outline");
    let mut change = Change::new(Kind::Capability, READ);
    change.served_by = Some("fixture-conflict".into());
    assert_eq!(draft.changes(), [change.clone()]);
    // `outline` is saved off; the new module has no `outline`.
    let mut draft = Draft::new(sample("after_changes"));
    draft.pick_served_by(READ, "fixture-conflict");
    change.unticked_tools = Some(Vec::new());
    assert_eq!(draft.changes(), [change]);
}

/// Save's write for a new module and one of its tools unchecked is the one
/// Agent Coordination recorded and accepted. The recorded write was made
/// at revision 3, at which no read is recorded, so the `fresh` read is
/// taken at that revision.
#[test]
fn a_module_change_replays_the_recorded_write() {
    let recorded = case("configure_served_by_change");
    let mut read = sample("fresh");
    read.revision = Some(3);
    let mut draft = Draft::new(read);
    assert!(draft.pick_served_by(READ, "fixture-conflict"));
    assert!(draft.toggle_tool(READ, "web"));
    let (_, request) = Save::default()
        .request_batch("agent_00000002", &draft.batch().unwrap(), || {
            "served-by-change".into()
        })
        .unwrap();
    assert_eq!(request.op().name(), recorded["request"]["method"]);
    assert_eq!(request.params(), &recorded["request"]["params"]);
    let reply = serde_json::to_vec(&recorded["reply"]).unwrap();
    assert_eq!(configure_reply(Ok(reply)), Ok(Configured { revision: 4 }));
}

/// A newer read keeps the person's module and the checks under it; picking
/// the saved module again shows what the newer read saved for it.
#[test]
fn a_newer_read_keeps_the_picked_modules_checks() {
    let mut draft = Draft::new(sample("fresh"));
    draft.pick_served_by(READ, "fixture-conflict");
    draft.toggle_tool(READ, "web");
    let before = draft.changes();
    // `outline` is saved off in the newer read.
    assert!(draft.reread(sample("after_changes")));
    assert_eq!(tools(&draft, READ), on(&[("web", false)]));
    assert_eq!(draft.changes(), before);
    assert!(draft.pick_served_by(READ, "fixture-read"));
    assert_eq!(
        tools(&draft, READ),
        on(&[("read", true), ("outline", false)])
    );
    assert!(draft.changes().is_empty());
}

/// A read that differs only in its skills, as one does when a shortcut
/// reaches the running prompt, says nothing of any module's tools: the
/// checks the person left under a module they picked another one over come
/// back with it. A read that differs in anything else forgets them. The
/// skill inventory is synthetic; the recorded read has none.
#[test]
fn a_change_of_skills_alone_keeps_the_checks_left_under_a_module() {
    let read = |revision: u64, pin_state: &str| {
        let mut reply = case("fresh")["reply"].clone();
        reply["result"]["revision"] = json!(revision);
        reply["result"]["skillInventory"] = json!({
            "revision": "synthetic-1", "unavailableSources": [],
            "items": [{
                "id": "synthetic:one", "title": "Synthetic skill",
                "source": {"kind": "shared", "label": "Synthetic source"},
                "effective": "pinned", "default": "search", "override": "pinned",
                "allowed": ["off", "search", "pinned"], "pinState": pin_state,
            }],
        });
        agent_configuration_reply(Ok(serde_json::to_vec(&reply).unwrap())).unwrap()
    };
    for (newer, web_on) in [(read(1, "present"), false), (read(2, "pending_add"), true)] {
        let mut draft = Draft::new(read(1, "pending_add"));
        assert!(draft.pick_served_by(READ, "fixture-conflict"));
        assert!(draft.toggle_tool(READ, "web"));
        assert!(draft.pick_served_by(READ, "fixture-read"));
        assert!(draft.reread(newer.clone()));
        assert_eq!(draft.read(), &newer);
        assert!(draft.changes().is_empty());
        assert!(draft.pick_served_by(READ, "fixture-conflict"));
        assert_eq!(tools(&draft, READ), on(&[("web", web_on)]));
    }
}
