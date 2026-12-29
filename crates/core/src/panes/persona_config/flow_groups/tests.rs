use serde_json::{Value, json};

use super::*;
use crate::panes::persona_config::{Check, Save};
use crate::wire::agent_configuration::configuration;
use crate::wire::flows::templates;
use crate::wire::health::ModuleNames;

const SAMPLES: &str =
    include_str!("../../../../../../fixtures/agent-configuration-v1.8/samples.json");

/// The Catalog flow `installed_unlisted_catalog_flow` records in
/// `other.flows`.
const KEEPER: &str = "@cortexkit/flow-memory-keeper-list";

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

/// The groups of `draft` on a page opened in `mode`, with the persona
/// having turned off the packages `off` names.
fn groups_with(
    mode: Mode,
    draft: &Draft,
    runs: &dyn Fn(&str) -> Option<bool>,
    templates: &[Template],
    off: &[&str],
) -> FlowGroups {
    let names = ModuleNames::default();
    let opened = BTreeSet::new();
    let save = Save::default();
    let off = off.iter().map(|package| (*package).to_owned()).collect();
    flow_groups(
        mode,
        draft,
        &Context {
            name: "Clio",
            names: &names,
            runs,
            templates,
            opened: &opened,
            save: &save,
        },
        &off,
    )
}

/// The groups of `draft` on an existing Alfonso's page, before the roster
/// or the templates are read and with nothing turned off.
fn groups(draft: &Draft) -> FlowGroups {
    groups_with(Mode::Alfonso, draft, &unknown_roster, &[], &[])
}

fn ids(rows: &[FlowRow]) -> Vec<&str> {
    rows.iter().map(|row| row.row.item.id.as_str()).collect()
}

/// Every row of every group.
fn all(groups: &FlowGroups) -> Vec<&FlowRow> {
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
    .into_iter()
    .flatten()
    .collect()
}

fn find<'a>(groups: &'a FlowGroups, package: &str) -> &'a FlowRow {
    all(groups)
        .into_iter()
        .find(|row| row.row.item.id == package)
        .unwrap_or_else(|| panic!("no row {package}"))
}

/// A synthetic template list, read the way Basal's is.
fn template_list(rows: Value) -> Vec<Template> {
    templates(&json!({ "templates": rows })).unwrap()
}

fn template_row(name: &str, title: Option<&str>, purpose: Option<&str>) -> Value {
    json!({"name": name, "title": title, "purpose": purpose, "version": 1, "params": []})
}

/// Unchanged, the default head configuration has its two persona flows
/// served and automatic, eight it declares that no module here provides,
/// none on demand, and one choice of this computer's.
#[test]
fn the_default_head_configuration_has_two_automatic_kinds_and_eight_unavailable() {
    let shown = groups(&sample("default_head_configuration"));
    let available = &shown.available;
    assert_eq!(available.count, Some(2));
    assert_eq!(ids(&available.automatic), ["board-tidy", "docs-proposals"]);
    assert!(available.on_demand.is_empty(), "none on demand");
    assert!(available.other.is_empty());
    assert!(available.set_up_by_persona());
    for kind in &available.automatic {
        assert_eq!(
            (kind.row.check, kind.row.checkable, kind.row.tag),
            (Check::Locked, false, Some(Tag::Mandatory))
        );
        assert_eq!(
            (kind.origin, &kind.state),
            (Origin::Persona, &State::Served)
        );
    }
    assert_eq!(
        ids(&shown.unavailable),
        [
            "github-ci-watch",
            "github-commit-ci",
            "github-repo-events",
            "remind-at",
            "review-findings",
            "watch-file",
            "watch-git",
            "watch-github",
        ]
    );
    assert_eq!(ids(&shown.other_choices), ["phone-template"]);
    assert!(shown.ready.is_empty() && shown.off.is_empty());
    assert_eq!(
        all(&shown)
            .iter()
            .filter(|row| row.row.item.id == "phone-template")
            .count(),
        1,
        "shown once"
    );
}

/// After a Catalog install, the installed flow is available and automatic
/// while it waits for its setup, beside the on-demand flow the person
/// checked; the two flows no module here provides aren't counted.
#[test]
fn after_a_catalog_install_one_automatic_kind_awaits_setup_beside_one_on_demand() {
    let shown = groups(&sample("after_catalog_install"));
    let available = &shown.available;
    assert_eq!(available.count, Some(2));
    assert_eq!(ids(&available.automatic), ["@example/hello-flow"]);
    let hello = &available.automatic[0];
    assert_eq!(hello.state, State::NeedsSetup, "available, not yet active");
    assert_eq!(hello.origin, Origin::Unknown);
    assert_eq!(hello.template_id.as_deref(), Some("example--hello-flow"));
    assert_eq!((hello.row.check, hello.row.checkable), (Check::On, true));
    assert_eq!(ids(&available.on_demand), ["phone-template"]);
    assert!(available.other.is_empty());
    assert!(
        !available.set_up_by_persona(),
        "the person added the automatic one"
    );
    assert_eq!(ids(&shown.unavailable), ["board-tidy", "remind-at"]);
    assert!(shown.other_choices.is_empty() && shown.ready.is_empty());
}

/// An unchecked Catalog flow of this computer's others that Prefrontal
/// says Automations can set up is ready to add on an existing Alfonso's
/// page. Before a hire there is no Alfonso to add it to, so it is one of the
/// other choices, and the preview takes no press and offers no install.
#[test]
fn ready_to_add_holds_an_unlisted_catalog_flow_awaiting_setup() {
    let draft = sample("installed_unlisted_catalog_flow");
    let shown = groups(&draft);
    assert_eq!(ids(&shown.ready), [KEEPER]);
    let keeper = &shown.ready[0];
    assert_eq!((keeper.row.check, keeper.row.checkable), (Check::Off, true));
    assert_eq!(
        keeper.template_id.as_deref(),
        Some("cortexkit--flow-memory-keeper-list")
    );
    assert_eq!(ids(&shown.other_choices), ["phone-template"]);
    assert_eq!(ids(&shown.unavailable), ["board-tidy", "remind-at"]);
    assert_eq!(
        shown.available.count,
        Some(0),
        "neither choice is available until saved"
    );
    let runs_but_plexus = |module: &str| Some(module != "plexus");
    for mode in [Mode::Hire, Mode::Preview] {
        let shown = groups_with(mode, &draft, &runs_but_plexus, &[], &[]);
        assert!(shown.ready.is_empty(), "{mode:?}");
        assert_eq!(ids(&shown.other_choices), ["phone-template", KEEPER]);
    }
    let alfonso = groups_with(Mode::Alfonso, &draft, &runs_but_plexus, &[], &[]);
    assert_eq!(
        find(&alfonso, "phone-template").row.install.as_deref(),
        Some("plexus")
    );
    let preview = groups_with(Mode::Preview, &draft, &runs_but_plexus, &[], &[]);
    for row in all(&preview) {
        assert!(!row.row.checkable, "{}", row.row.item.id);
        assert_eq!(row.row.install, None, "{}", row.row.item.id);
    }
}

/// What an edit takes away, and the edit to the recorded row.
type Edit = (&'static str, fn(&mut Value));

/// Each fact Ready rests on, taken away alone, leaves the flow among the
/// other choices; a state this computer can't serve puts it under
/// Unavailable, and a saved check makes it an available kind.
#[test]
fn a_flow_lacking_any_fact_of_ready_is_not_ready() {
    let edits: [Edit; 9] = [
        ("recommended", |row| row["need"] = json!("recommended")),
        ("locked", |row| row["locked"] = json!(true)),
        ("no template id", |row| {
            row.as_object_mut().unwrap().remove("template_id");
        }),
        ("a blank template id", |row| row["template_id"] = json!(" ")),
        ("on demand", |row| row["runs"] = json!("on_demand")),
        ("no mark", |row| {
            row.as_object_mut().unwrap().remove("runs");
        }),
        ("an unknown mark", |row| {
            row["runs"] = json!("synthetic_unknown_mark")
        }),
        ("served", |row| row["state"] = json!("served")),
        ("a module not known to run", |row| {
            row["requires"] = json!({"modules": ["plexus"]})
        }),
    ];
    for (what, edit) in edits {
        let mut reply = recorded("installed_unlisted_catalog_flow");
        edit(&mut reply["result"]["other"]["flows"][0]);
        let shown = groups(&Draft::new(read(&reply)));
        assert!(shown.ready.is_empty(), "{what}");
        assert!(ids(&shown.other_choices).contains(&KEEPER), "{what}");
    }
    let mut reply = recorded("installed_unlisted_catalog_flow");
    reply["result"]["other"]["flows"][0]["requires"] = json!({"modules": ["plexus"]});
    let draft = Draft::new(read(&reply));
    let runs_plexus = |module: &str| Some(module == "plexus");
    let shown = groups_with(Mode::Alfonso, &draft, &runs_plexus, &[], &[]);
    assert_eq!(ids(&shown.ready), [KEEPER], "its module runs here");
    let runs_nothing = |_: &str| Some(false);
    let shown = groups_with(Mode::Alfonso, &draft, &runs_nothing, &[], &[]);
    let keeper = find(&shown, KEEPER);
    assert!(shown.ready.is_empty());
    assert_eq!(
        (keeper.row.check, keeper.row.checkable),
        (Check::Greyed, false)
    );
    for state in [
        "provider_missing",
        "provider_down",
        "unknown",
        "catalog_unavailable",
        "synthetic_unknown_state",
    ] {
        let mut reply = recorded("installed_unlisted_catalog_flow");
        reply["result"]["other"]["flows"][0]["state"] = json!(state);
        let shown = groups(&Draft::new(read(&reply)));
        assert!(shown.ready.is_empty(), "{state}");
        assert_eq!(ids(&shown.unavailable).last(), Some(&KEEPER), "{state}");
        assert!(!find(&shown, KEEPER).row.checkable, "{state}");
    }
    let mut reply = recorded("installed_unlisted_catalog_flow");
    reply["result"]["other"]["flows"][0]["checked"] = json!(true);
    let shown = groups(&Draft::new(read(&reply)));
    assert_eq!(ids(&shown.available.automatic), [KEEPER], "saved checked");
    assert_eq!(shown.available.count, Some(1));
    // In the persona's own list it is the persona's choice, not the
    // Catalog's.
    let mut reply = recorded("installed_unlisted_catalog_flow");
    let keeper = reply["result"]["other"]["flows"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    reply["result"]["flows"]
        .as_array_mut()
        .unwrap()
        .push(keeper);
    let shown = groups(&Draft::new(read(&reply)));
    assert!(shown.ready.is_empty());
    assert_eq!(ids(&shown.other_choices), ["phone-template", KEEPER]);
}

/// A Ready row is named by the template its template id names, and says
/// what that template is for. A template that only shares the package's
/// name is never the flow's, nor is either of two that share the id.
#[test]
fn a_ready_rows_title_and_purpose_come_from_the_template_its_id_names() {
    let draft = sample("installed_unlisted_catalog_flow");
    let by_id = template_row(
        "cortexkit--flow-memory-keeper-list",
        Some("Keeper template"),
        Some("What the keeper template does."),
    );
    let by_package = template_row(KEEPER, Some("Named by the package"), Some("Wrong."));
    let shown = |templates: Value| {
        let shown = groups_with(
            Mode::Alfonso,
            &draft,
            &unknown_roster,
            &template_list(templates),
            &[],
        );
        let keeper = &shown.ready[0];
        (
            keeper.row.title.clone(),
            keeper.row.summary.clone(),
            keeper.package.clone(),
        )
    };
    assert_eq!(
        shown(json!([by_package.clone(), by_id.clone()])),
        (
            "Keeper template".into(),
            Some("What the keeper template does.".into()),
            Some(KEEPER.into())
        )
    );
    assert_eq!(shown(json!([by_package])), (KEEPER.into(), None, None));
    let twin = template_row("cortexkit--flow-memory-keeper-list", Some("Another"), None);
    assert_eq!(shown(json!([by_id, twin])), (KEEPER.into(), None, None));
}

/// A kind is named by its own title where that says more than its package
/// or template id, then by its template's title, then by its package; the
/// exact package stays under any other title.
#[test]
fn a_kinds_title_is_its_own_then_its_templates_then_its_package() {
    let list = template_list(json!([
        template_row("board-tidy", Some("Tidy the board"), None),
        template_row("example--hello-flow", Some("Hello template"), None),
        template_row("@example/hello-flow", Some("Named by the package"), None),
        template_row(
            "phone-template",
            Some("Phone template"),
            Some("A test flow.")
        ),
    ]));
    let named = |reply: &Value, package: &str| {
        let shown = groups_with(
            Mode::Alfonso,
            &Draft::new(read(reply)),
            &unknown_roster,
            &list,
            &[],
        );
        let row = find(&shown, package);
        (row.row.title.clone(), row.package.clone())
    };
    let pinned = recorded("after_catalog_install");
    let titled =
        |title: &str, package: Option<&str>| (title.to_owned(), package.map(str::to_owned));
    assert_eq!(
        named(&pinned, "board-tidy"),
        titled("Tidy the board", Some("board-tidy")),
        "a title equal to the package gives way to the template's"
    );
    assert_eq!(
        named(&pinned, "phone-template"),
        titled("Fixture flow", Some("phone-template"))
    );
    assert_eq!(
        named(&pinned, "@example/hello-flow"),
        titled("Hello template", Some("@example/hello-flow")),
        "found through its template id"
    );
    assert_eq!(named(&pinned, "remind-at"), titled("remind-at", None));
    let mut edited = pinned.clone();
    edited["result"]["flows"][3]["title"] = json!("example--hello-flow");
    edited["result"]["flows"][1]["title"] = json!("  Fixture flow  ");
    assert_eq!(
        named(&edited, "@example/hello-flow"),
        titled("Hello template", Some("@example/hello-flow")),
        "a title equal to the template id says no more"
    );
    assert_eq!(
        named(&edited, "phone-template"),
        titled("Fixture flow", Some("phone-template"))
    );
    edited["result"]["flows"][1]["title"] = json!(" ");
    assert_eq!(
        named(&edited, "phone-template"),
        titled("Phone template", Some("phone-template"))
    );
    let blank = template_list(json!([template_row("board-tidy", Some(" "), None)]));
    let shown = groups_with(
        Mode::Alfonso,
        &Draft::new(read(&pinned)),
        &unknown_roster,
        &blank,
        &[],
    );
    let tidy = find(&shown, "board-tidy");
    assert_eq!(
        (tidy.row.title.as_str(), tidy.package.as_deref()),
        ("board-tidy", None)
    );
}

/// What this computer can't serve stands under Unavailable, whatever its
/// check, and isn't counted. One that wasn't saved checked takes no check;
/// a saved check may be taken off and put back, and the row stays.
#[test]
fn unavailable_holds_what_this_computer_cant_serve_and_takes_no_new_check() {
    let shown = groups(&sample("existing_alfonso_catalog_unavailable"));
    assert_eq!(ids(&shown.unavailable), ["board-tidy", "remind-at"]);
    for row in &shown.unavailable {
        assert_eq!(
            (row.row.check, row.row.checkable),
            (Check::Off, false),
            "{}",
            row.row.item.id
        );
    }
    assert_eq!(ids(&shown.other_choices), ["phone-template"]);
    assert!(shown.other_choices[0].row.checkable);
    assert_eq!(ids(&shown.ready), [KEEPER]);
    for state in [
        "provider_missing",
        "provider_down",
        "unknown",
        "catalog_unavailable",
        "synthetic_unknown_state",
    ] {
        for checked in [false, true] {
            let mut reply = recorded("default_head_configuration");
            let phone = &mut reply["result"]["other"]["flows"][0];
            phone["state"] = json!(state);
            phone["checked"] = json!(checked);
            let shown = groups(&Draft::new(read(&reply)));
            let what = format!("{state}, checked {checked}");
            assert_eq!(
                ids(&shown.unavailable).last(),
                Some(&"phone-template"),
                "{what}"
            );
            assert!(shown.other_choices.is_empty(), "{what}");
            assert_eq!(shown.available.count, Some(2), "{what}");
            assert_eq!(
                shown.unavailable.last().unwrap().row.checkable,
                checked,
                "{what}: only a saved check may be taken off"
            );
        }
    }
    let mut reply = recorded("existing_alfonso_catalog_unavailable");
    reply["result"]["other"]["flows"][0]["checked"] = json!(true);
    let mut draft = Draft::new(read(&reply));
    assert!(draft.toggle(&Item::flow("board-tidy"), false));
    let shown = groups(&draft);
    let tidy = &shown.unavailable[0];
    assert_eq!(
        (
            tidy.row.item.id.as_str(),
            tidy.row.check,
            tidy.row.checkable,
            tidy.row.changed
        ),
        ("board-tidy", Check::Off, true, true)
    );
}

/// A row stands where the read puts it: picking another choice, unchecking
/// a saved flow or staging a Ready one changes its check and change mark,
/// never its group or the Available count, and can be taken back.
#[test]
fn checking_or_unchecking_moves_no_row_and_changes_no_count() {
    let mut draft = sample("default_head_configuration");
    let before = groups(&draft);
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    let picked = groups(&draft);
    assert_eq!(ids(&picked.other_choices), ["phone-template"]);
    let phone = &picked.other_choices[0].row;
    assert_eq!((phone.check, phone.changed), (Check::On, true));
    assert_eq!(picked.available, before.available);
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    assert_eq!(groups(&draft), before);

    let mut draft = sample("after_changes");
    let before = groups(&draft);
    assert_eq!(ids(&before.available.on_demand), ["phone-template"]);
    assert!(draft.toggle(&Item::flow("phone-template"), false));
    let unchecked = groups(&draft);
    assert_eq!(ids(&unchecked.available.on_demand), ["phone-template"]);
    assert_eq!(unchecked.available.count, before.available.count);
    let phone = &unchecked.available.on_demand[0].row;
    assert_eq!(
        (phone.check, phone.checkable, phone.changed),
        (Check::Off, true, true)
    );
    assert!(unchecked.other_choices.is_empty());

    let mut draft = sample("installed_unlisted_catalog_flow");
    assert!(draft.toggle(&Item::flow(KEEPER), false));
    let staged = groups(&draft);
    assert_eq!(ids(&staged.ready), [KEEPER]);
    let keeper = &staged.ready[0].row;
    assert_eq!(
        (keeper.check, keeper.checkable, keeper.changed),
        (Check::On, true, true)
    );
    assert_eq!(staged.available.count, Some(0), "a staged pick isn't saved");
    assert!(draft.toggle(&Item::flow(KEEPER), false));
    assert!(!groups(&draft).ready[0].row.changed);
}

/// A package listed twice, across the persona's flows and this computer's
/// others or within one list, can't be told apart, nor can a blank one:
/// such a row takes no check, is never ready, and leaves the Available
/// count unknown, as does a read that leaves this computer's flows out.
#[test]
fn a_package_listed_twice_or_blank_leaves_the_count_unknown_and_takes_no_check() {
    let mut twice = recorded("default_head_configuration");
    let phone = twice["result"]["other"]["flows"][0].clone();
    twice["result"]["flows"].as_array_mut().unwrap().push(phone);
    let shown = groups(&Draft::new(read(&twice)));
    assert_eq!(shown.available.count, None);
    assert_eq!(
        ids(&shown.available.automatic),
        ["board-tidy", "docs-proposals"],
        "the others still show"
    );
    let twins: Vec<&FlowRow> = all(&shown)
        .into_iter()
        .filter(|row| row.row.item.id == "phone-template")
        .collect();
    assert_eq!(twins.len(), 2);
    for twin in twins {
        assert_eq!(
            (twin.identity, twin.row.checkable, twin.row.changed),
            (Identity::Ambiguous, false, false)
        );
    }

    let mut twice = recorded("installed_unlisted_catalog_flow");
    let keeper = twice["result"]["other"]["flows"][0].clone();
    twice["result"]["other"]["flows"]
        .as_array_mut()
        .unwrap()
        .push(keeper);
    let shown = groups(&Draft::new(read(&twice)));
    assert!(shown.ready.is_empty());
    assert_eq!(
        ids(&shown.other_choices),
        ["phone-template", KEEPER, KEEPER]
    );
    assert_eq!(shown.available.count, None);

    let mut blank = recorded("default_head_configuration");
    blank["result"]["flows"][0]["package"] = json!(" ");
    let shown = groups(&Draft::new(read(&blank)));
    assert_eq!(shown.available.count, None);
    let nameless = &shown.available.automatic[0];
    assert_eq!(
        (nameless.identity, nameless.row.checkable, nameless.origin),
        (Identity::Missing, false, Origin::Unknown)
    );
    assert_eq!(nameless.package, None);
    assert!(!shown.available.set_up_by_persona());

    let mut without_others = read(&recorded("default_head_configuration"));
    without_others.other = None;
    let shown = groups(&Draft::new(without_others));
    assert_eq!(shown.available.count, None);
    assert_eq!(
        ids(&shown.available.automatic),
        ["board-tidy", "docs-proposals"]
    );
}

/// The line naming the persona shows under Automatic only while every
/// automatic kind is one the persona declares, with its list of copies
/// even when empty.
#[test]
fn the_persona_line_shows_only_while_every_automatic_kind_is_declared() {
    let declared = |reply: &Value| {
        groups(&Draft::new(read(reply)))
            .available
            .set_up_by_persona()
    };
    let mut head = recorded("default_head_configuration");
    assert!(declared(&head));
    assert!(!declared(&recorded("after_catalog_install")));
    head["result"]["flows"][0]["flow_ids"] = json!([]);
    assert!(declared(&head), "no copy yet");
    head["result"]["flows"][1]
        .as_object_mut()
        .unwrap()
        .remove("flow_ids");
    assert!(!declared(&head), "one isn't said to be the persona's");
    assert!(!Available::default().set_up_by_persona());
    assert_eq!(
        set_up_by(Some("SWE head")),
        "Set up by the SWE head persona."
    );
    assert_eq!(
        set_up_by(Some("Docs persona")),
        "Set up by the Docs persona."
    );
    for none in [None, Some(" "), Some("Persona")] {
        assert_eq!(set_up_by(none), "Set up by the persona.");
    }
    assert_eq!(
        on_demand("Clio"),
        "These run only after Clio sets one up. Ask Clio for it. Clio can use the same automation more than once."
    );
    assert_eq!(available_title("Clio"), "Available to Clio");
}

#[test]
fn saved_on_demand_titles_name_only_newly_checked_on_demand_kinds() {
    let mut read = sample("installed_unlisted_catalog_flow").read().clone();
    read.listed.flows = [
        ("daily", "Daily check-in", Some(Runs::OnDemand), false),
        ("ci", "ci", Some(Runs::OnDemand), false),
        ("reminder", "Reminders", Some(Runs::OnDemand), true),
        ("already", "Already on", Some(Runs::OnDemand), true),
        ("auto", "Automatic", Some(Runs::Automatic), false),
        ("other", "Unmarked", None, false),
    ]
    .map(|(package, title, runs, checked)| Flow {
        package: package.into(),
        title: title.into(),
        summary: None,
        need: Need::Optional,
        checked,
        locked: false,
        can_turn_on: None,
        can_turn_off: None,
        state: State::Served,
        requires: None,
        runs,
        flow_ids: None,
        template_id: None,
        from_ability: None,
    })
    .into();
    let mut draft = Draft::new(read);
    for package in ["daily", "ci", "reminder", "auto", "other"] {
        assert!(draft.toggle(&Item::flow(package), false));
    }
    let batch = draft.batch().unwrap();
    let templates = template_list(json!([template_row(
        "ci",
        Some("GitHub CI failures"),
        None
    )]));
    assert_eq!(
        enabled_on_demand(&draft, &batch, &templates),
        ["Daily check-in", "GitHub CI failures"]
    );
}

/// A persona flow the persona list says is off stands apart from the
/// available kinds and isn't counted, keeping its check or lock. Only the
/// persona's own flows can be off.
#[test]
fn a_flow_the_persona_has_off_stands_apart_and_isnt_counted() {
    let draft = sample("default_head_configuration");
    let off =
        |packages: &[&str]| groups_with(Mode::Alfonso, &draft, &unknown_roster, &[], packages);
    let shown = off(&["board-tidy"]);
    assert_eq!(shown.available.count, Some(1));
    assert_eq!(ids(&shown.available.automatic), ["docs-proposals"]);
    assert_eq!(ids(&shown.off), ["board-tidy"]);
    assert_eq!(shown.off[0].row.check, Check::Locked);
    let shown = off(&["remind-at"]);
    assert_eq!(ids(&shown.off), ["remind-at"]);
    assert_eq!(shown.unavailable.len(), 7);
    assert_eq!(shown.available.count, Some(2));
    let shown = off(&["phone-template"]);
    assert!(shown.off.is_empty());
    assert_eq!(ids(&shown.other_choices), ["phone-template"]);
}

/// An automation that comes with an ability stays locked, says which
/// ability, by its title once the abilities are read, and is never offered
/// to switch. The refusal of a try to switch it carries the service's words.
#[test]
fn an_automation_that_comes_with_an_ability_says_which_one() {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/agent-configuration-v1.15/samples.json"
    ))
    .unwrap();
    let draft = Draft::new(read(&samples["ability_flow"]["reply"]));
    let mut groups = groups(&draft);
    let from = |groups: &FlowGroups| {
        all(groups)
            .iter()
            .filter_map(|row| Some((row.row.item.id.clone(), row.from_ability.clone()?)))
            .collect::<Vec<_>>()
    };
    let watch = "@example/flow-watch".to_owned();
    assert_eq!(
        from(&groups),
        [(watch.clone(), "@example/ability-watch".to_owned())]
    );
    let row = all(&groups)
        .into_iter()
        .find(|row| row.row.item.id == watch)
        .unwrap();
    assert_eq!((row.row.check, row.row.checkable), (Check::Locked, false));
    groups.name_abilities(|package| {
        (package == "@example/ability-watch").then(|| "Watch".to_owned())
    });
    assert_eq!(from(&groups), [(watch, "Watch".to_owned())]);
    assert_eq!(comes_with("Watch"), "Comes with Watch");
}
