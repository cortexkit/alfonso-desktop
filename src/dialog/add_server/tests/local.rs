//! Installing a program set up in this computer's MCP server settings
//! that CortexKit hasn't taken in: the Catalog's MCP servers tab, the
//! program's row and side, Install MCP server at its review in local mode,
//! the one install a press sends, and what each recorded refusal of
//! `fixtures/connections-local-mcp-v1.6` leaves.

use alfonso_core::gate::Operation;
use alfonso_core::panes::catalog::add_server::local as adopt;
use alfonso_core::panes::catalog::{Chip, Pick, mcp};

use super::*;

pub(super) const NOTES: &str = "acme-notes";
const PROGRAM: &str = "npx -y @acme/mcp-notes";
/// The digest the recorded overview lists the program under.
const DIGEST: &str = "90f4d7a90083e5d92f805b22b3450173e39c7a0816afd34445f3b00330559798";
/// Another digest, as after the program's settings changed.
const NEW_DIGEST: &str = "7b62416d792bd53e468c7c678b51c238d54a092dc9c1c047ca3944d725396b6b";
pub(super) const LOCAL: &str =
    include_str!("../../../../fixtures/connections-local-mcp-v1.6/overview.json");
const ADOPTS: &str = include_str!("../../../../fixtures/connections-local-mcp-v1.6/adopt.json");
pub(super) const REFUSALS: &str =
    include_str!("../../../../fixtures/connections-local-mcp-v1.6/adopt-refusals.json");

/// The Catalog's picture of its MCP servers tab, the recorded program not
/// installed picked, in a window with the stand-in.
fn catalog() -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        let (_, scene) = crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == "catalog-mcp-servers")
            .expect("the row's picture");
        scene(s);
    });
    settle(&mut rt);
    rt
}

/// The overview the Catalog's picture holds, listing the recorded program
/// not added yet under `digest`.
pub(super) fn listed_at(digest: &str) -> Result<Vec<u8>, CallError> {
    let mut body: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/connections-app-v1.4/overview.json"
    ))
    .unwrap();
    let local: Value = serde_json::from_str(LOCAL).unwrap();
    let mut row = local["connections"][1].clone();
    row["server_digest"] = json!(digest);
    body["connections"].as_array_mut().unwrap().push(row);
    self::body(body)
}

/// The overview read once more, answered listing the program under
/// `digest`.
fn overview_lists(rt: &mut Runtime<App>, digest: &str) {
    rt.update(|s, _| crate::source::connections::read_overview_again(s));
    answer(rt, "connections.overview", listed_at(digest));
}

/// The element whose spoken label is `label`.
fn labelled(rt: &Runtime<App>, label: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some(label))
}

fn press_labelled(rt: &mut Runtime<App>, label: &str) {
    wait(rt, label, |rt| labelled(rt, label).is_some());
    let rect = labelled(rt, label).unwrap().rect;
    click(rt, rect);
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1. / 60.);
}

/// The Catalog with the program, and Install MCP server opened from its side.
fn open_local() -> Runtime<App> {
    let mut rt = catalog();
    press_labelled(&mut rt, adopt::INSTALL);
    wait(&mut rt, "the dialog opens at its review", |rt| {
        opened(rt).is_some_and(|opened| opened.core.local_mode().is_some())
            && rect_of(rt, keys::ADD).is_some()
    });
    rt
}

/// The add's parameters as each add sent them, oldest first.
fn adds() -> Vec<Value> {
    sent("connections.add_mcp")
        .into_iter()
        .map(|body| body["params"].clone())
        .collect()
}

/// The recorded answer `case` of `file`.
pub(super) fn recorded_in(file: &str, case: &str) -> Result<Vec<u8>, CallError> {
    let cases: Value = serde_json::from_str(file).unwrap();
    let frame = &cases[case]["reply"];
    match frame["type"].as_str() {
        Some("Response") => body(frame["body"].clone()),
        _ => Err(CallError::Module(
            serde_json::from_value(frame["body"].clone()).unwrap(),
        )),
    }
}

/// The ids of the first two Alfonsos offered.
fn two() -> Vec<String> {
    let rt = window();
    offered(&rt).into_iter().take(2).collect()
}

/// The gate's operations let through since the last look.
fn passed() -> Vec<Operation> {
    crate::gate::take_authorized()
}

/// The keys of the rows the list shows now, by kind: `package`, `server`,
/// `local-server` or `not-installed`.
pub(super) fn rows_of(rt: &Runtime<App>, kind: &str) -> Vec<String> {
    let marker = format!("-{kind}-");
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key.filter(|_| !e.exiting))
        .filter(|key| {
            // A row's key is `catalog-<pane>-<kind>-…`.
            key.split('-').nth(1).is_some_and(|pane| pane.parse::<u64>().is_ok())
                && key.contains(&marker)
                // A local program's key holds "-server-" too.
                && (kind != "server" || !key.contains("-local-server-"))
        })
        .collect()
}

fn chip(rt: &mut Runtime<App>, chip: Chip) {
    rt.update(move |s, _| s.windows.first_mut().panes.catalog.chip = chip);
    settle(rt);
}

#[test]
fn the_mcp_servers_tab_lists_every_server_here_and_plugins_only_packaged_plugins() {
    let mut rt = catalog();
    // MCP servers: the server installed by its address, the installed local
    // program and the program not installed, and no package.
    assert_eq!(
        rows_of(&rt, "server").len(),
        1,
        "{:?}",
        rows_of(&rt, "server")
    );
    assert_eq!(rows_of(&rt, "local-server").len(), 1);
    assert_eq!(rows_of(&rt, "not-installed").len(), 1);
    assert!(
        rows_of(&rt, "package").is_empty(),
        "{:?}",
        rows_of(&rt, "package")
    );
    let label = [NOTES, mcp::NOT_INSTALLED, PROGRAM, adopt::ROW_ORIGIN].join(". ");
    assert!(labelled(&rt, &label).is_some(), "the program not installed");
    assert!(
        shows(&rt, &mcp::installed_line(Some(1))),
        "the server's count"
    );
    assert!(
        shows(&rt, &mcp::installed_line(Some(0))),
        "the program's count"
    );
    // The side: its slug, what it is, why no Fonso can use it, the program
    // and Install….
    assert!(shows(&rt, adopt::META) && shows(&rt, adopt::BODY));
    assert!(labelled(&rt, &format!("{}: {PROGRAM}", adopt::PROGRAM)).is_some());
    assert!(labelled(&rt, adopt::INSTALL).is_some_and(|e| !e.disabled));
    // The side is headed by what it shows.
    assert!(shows(&rt, "MCP SERVER"));
    // Installing by address and the open directory belong with the servers.
    assert!(labelled(&rt, words::ENTRY).is_some());
    assert!(rect_of(&rt, "catalog-more").is_some());
    // Plugins: the packaged plugins, and no MCP server.
    chip(&mut rt, Chip::Plugins);
    assert!(labelled(&rt, words::ENTRY).is_none());
    assert!(rect_of(&rt, "catalog-more").is_none());
    assert!(!rows_of(&rt, "package").is_empty());
    for kind in ["server", "local-server", "not-installed"] {
        assert!(
            rows_of(&rt, kind).is_empty(),
            "{kind}: {:?}",
            rows_of(&rt, kind)
        );
    }
    // An installed plugin says so, and for how many Fonsos.
    assert!(
        rt.elements().iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with(&mcp::installed_line(Some(0))))),
        "the installed plugin's line"
    );
    // All shows both, and keeps the button.
    chip(&mut rt, Chip::All);
    assert!(labelled(&rt, words::ENTRY).is_some());
    assert!(!rows_of(&rt, "package").is_empty());
    assert_eq!(rows_of(&rt, "not-installed").len(), 1);
    // Skills list no servers.
    chip(&mut rt, Chip::Skills);
    assert!(rows_of(&rt, "not-installed").is_empty());
    assert!(SENT.with_borrow(|sent| {
        sent.iter()
            .all(|body| body["method"] != "connections.add_mcp")
    }));
}

#[test]
fn a_press_on_the_row_picks_it_while_it_is_listed() {
    let mut rt = catalog();
    rt.update(|s, _| s.windows.first_mut().panes.catalog.pick = None);
    settle(&mut rt);
    let label = [NOTES, mcp::NOT_INSTALLED, PROGRAM, adopt::ROW_ORIGIN].join(". ");
    press_labelled(&mut rt, &label);
    assert_eq!(
        rt.state.windows.first().panes.catalog.pick,
        Some(Pick::NotInstalled(NOTES.into()))
    );
}

#[test]
fn add_opens_the_review_with_the_slug_and_the_program_and_no_back() {
    let rt = open_local();
    assert!(shows(&rt, &adopt::title(NOTES)));
    assert_eq!(opened(&rt).unwrap().name.text, NOTES);
    assert_eq!(
        element(&rt, "add-server-program").and_then(|e| e.text),
        Some(PROGRAM.into())
    );
    assert!(shows(&rt, adopt::NO_PICKS));
    assert!(!shows(&rt, adopt::WITH_PICKS));
    assert!(
        element(&rt, keys::BACK).is_none(),
        "there is no earlier step"
    );
    assert!(element(&rt, keys::CANCEL).is_some());
    assert!(enabled(&rt, keys::ADD));
    assert!(shows(&rt, adopt::INSTALL_NOW));
    assert!(adds().is_empty(), "opening sends nothing");
}

#[test]
fn add_with_no_picks_sends_the_reviewed_add_once_and_closes_when_added() {
    let mut rt = open_local();
    passed();
    press(&mut rt, keys::ADD);
    assert_eq!(
        adds(),
        [json!({ "name": NOTES, "picks": [], "server": NOTES, "server_digest": DIGEST })]
    );
    let gate = passed();
    assert_eq!(gate.len(), 1, "{gate:?}");
    assert_eq!(gate[0].target, NOTES);
    assert_eq!(gate[0].kind, "connections.add_mcp");
    // While it is out, nothing more goes, even for a press of its own.
    rt.frame(1.);
    press(&mut rt, keys::ADD);
    settle(&mut rt);
    assert_eq!(adds().len(), 1);
    answer(
        &mut rt,
        "connections.add_mcp",
        recorded_in(ADOPTS, "no_picks"),
    );
    wait(&mut rt, "the dialog closes", |rt| opened(rt).is_none());
    settle(&mut rt);
    assert_eq!(adds().len(), 1, "nothing is sent again");
}

#[test]
fn add_with_picks_names_them_in_the_fleets_order() {
    let picks = two();
    let mut rt = open_local();
    // Picked last first: the add still names them as the list orders them.
    press(&mut rt, &keys::pick(&picks[1]));
    press(&mut rt, &keys::pick(&picks[0]));
    assert!(shows(&rt, adopt::WITH_PICKS));
    assert!(!shows(&rt, adopt::NO_PICKS));
    press(&mut rt, keys::ADD);
    assert_eq!(
        adds(),
        [json!({ "name": NOTES, "picks": picks, "server": NOTES, "server_digest": DIGEST })]
    );
    answer(
        &mut rt,
        "connections.add_mcp",
        recorded_in(ADOPTS, "with_picks"),
    );
    wait(&mut rt, "the dialog closes", |rt| opened(rt).is_none());
}

#[test]
fn a_name_outside_the_slug_rule_holds_add_with_the_rule_beneath() {
    let mut rt = open_local();
    type_into(&mut rt, keys::NAME, "X");
    settle(&mut rt);
    assert!(shows(&rt, adopt::NAME_RULE));
    assert!(!enabled(&rt, keys::ADD));
    press(&mut rt, keys::ADD);
    assert!(adds().is_empty());
}

#[test]
fn a_typed_name_is_the_name_the_add_sends() {
    let mut rt = open_local();
    type_into(&mut rt, keys::NAME, "-2");
    settle(&mut rt);
    press(&mut rt, keys::ADD);
    assert_eq!(adds()[0]["name"], format!("{NOTES}-2"));
}

/// Each refusal keeps the dialog open with its line above the foot, and
/// none sends the add again by itself.
#[test]
fn each_refusal_keeps_the_dialog_open_with_its_words() {
    let cases = [
        ("server_changed", adopt::CHANGED),
        ("adapter_unavailable", adopt::UNAVAILABLE),
        ("server_already_added", adopt::ALREADY_INSTALLED),
        ("server_name_in_use", adopt::NAME_IN_USE),
        ("server_not_configured", adopt::NOT_CONFIGURED),
        ("local_server_needs_this_computer", words::NOT_ADDED),
        ("adapter_protocol_error", words::NOT_ADDED),
        ("invalid_digest", words::NOT_ADDED),
    ];
    for (case, said) in cases {
        let mut rt = open_local();
        press(&mut rt, keys::ADD);
        answer(&mut rt, "connections.add_mcp", recorded_in(REFUSALS, case));
        wait(&mut rt, case, |rt| shows(rt, said));
        assert!(opened(&rt).is_some(), "{case}: the dialog stays");
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        assert_eq!(adds().len(), 1, "{case}: nothing is sent again");
    }
}

#[test]
fn a_changed_program_holds_add_until_the_overview_lists_new_settings() {
    let mut rt = open_local();
    press(&mut rt, keys::ADD);
    answer(
        &mut rt,
        "connections.add_mcp",
        recorded_in(REFUSALS, "server_changed"),
    );
    wait(&mut rt, "the refusal shows", |rt| shows(rt, adopt::CHANGED));
    assert!(!enabled(&rt, keys::ADD));
    // The same settings again: Add still waits.
    overview_lists(&mut rt, DIGEST);
    assert!(!enabled(&rt, keys::ADD));
    overview_lists(&mut rt, NEW_DIGEST);
    wait(&mut rt, "Add comes back", |rt| enabled(rt, keys::ADD));
    assert!(!shows(&rt, adopt::CHANGED));
    // A press of its own, not the second click of a double click.
    rt.frame(1.);
    press(&mut rt, keys::ADD);
    let adds = adds();
    assert_eq!(adds.len(), 2);
    assert_eq!(adds[1]["server_digest"], NEW_DIGEST);
}

#[test]
fn try_again_after_an_unavailable_adapter_is_a_fresh_press_of_the_same_add() {
    let mut rt = open_local();
    press(&mut rt, keys::ADD);
    answer(
        &mut rt,
        "connections.add_mcp",
        recorded_in(REFUSALS, "adapter_unavailable"),
    );
    wait(&mut rt, "Try again shows", |rt| shows(rt, adopt::TRY_AGAIN));
    assert!(enabled(&rt, keys::ADD));
    assert_eq!(adds().len(), 1, "nothing is tried again by itself");
    passed();
    rt.frame(1.);
    press(&mut rt, keys::ADD);
    let adds = adds();
    assert_eq!(adds.len(), 2);
    assert_eq!(adds[0], adds[1]);
    assert_eq!(passed().len(), 1, "a fresh press passed the gate");
}

#[test]
fn an_add_already_made_reads_the_overview_once() {
    let mut rt = open_local();
    press(&mut rt, keys::ADD);
    let before = count("connections.overview");
    answer(
        &mut rt,
        "connections.add_mcp",
        recorded_in(REFUSALS, "server_already_added"),
    );
    settle(&mut rt);
    assert!(shows(&rt, adopt::ALREADY_INSTALLED));
    let after = count("connections.overview");
    assert!(after <= before + 1, "{before} then {after}");
    // The overview no longer lists the program: Add waits.
    rt.update(|s, _| crate::source::connections::read_overview_again(s));
    answer(&mut rt, "connections.overview", overview(Vec::new()));
    wait(&mut rt, "Add waits", |rt| !enabled(rt, keys::ADD));
    assert_eq!(adds().len(), 1);
}

/// A press drawn before the name, the picks or the program's settings
/// changed reaches the handler with what it was drawn for, and sends
/// nothing: Rune never hands a held release to a button keyed anew, so
/// only this seam can make that press.
#[test]
fn a_press_drawn_for_an_earlier_name_picks_or_digest_sends_nothing() {
    let picks = two();
    for change in ["name", "picks", "digest"] {
        let mut rt = open_local();
        let kept = super::super::add_local_as_drawn(&rt.state, crate::state::FIRST)
            .expect("Add can be pressed");
        match change {
            "name" => type_into(&mut rt, keys::NAME, "-2"),
            "picks" => press(&mut rt, &keys::pick(&picks[0])),
            _ => overview_lists(&mut rt, NEW_DIGEST),
        }
        settle(&mut rt);
        assert!(enabled(&rt, keys::ADD), "{change}: Add is still offered");
        passed();
        rt.update(|s, tx| kept(s, tx));
        settle(&mut rt);
        assert!(adds().is_empty(), "{change}: the stale press sent nothing");
        assert!(
            passed().is_empty(),
            "{change}: the gate let nothing through"
        );
        // The press as drawn now goes.
        let fresh = super::super::add_local_as_drawn(&rt.state, crate::state::FIRST).unwrap();
        rt.update(|s, tx| fresh(s, tx));
        settle(&mut rt);
        assert_eq!(adds().len(), 1, "{change}");
    }
}

/// A press drawn while a picked Fonso was offered as it was then sends
/// nothing once the fleet's list says otherwise: the Fonso was renamed
/// after the picks were drawn.
#[test]
fn a_press_drawn_for_an_earlier_fleet_list_sends_nothing() {
    let picks = two();
    let mut rt = open_local();
    press(&mut rt, &keys::pick(&picks[0]));
    let kept = super::super::add_local_as_drawn(&rt.state, crate::state::FIRST)
        .expect("Install can be pressed");
    let renamed = picks[0].clone();
    rt.update(move |s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == renamed) {
            agent.name.push_str(" renamed");
        }
    });
    settle(&mut rt);
    passed();
    rt.update(|s, tx| kept(s, tx));
    settle(&mut rt);
    assert!(adds().is_empty(), "the stale press sent nothing");
    assert!(passed().is_empty(), "the gate let nothing through");
    assert!(shows(&rt, words::PICKS_CHANGED), "the picks ask for a look");
}
