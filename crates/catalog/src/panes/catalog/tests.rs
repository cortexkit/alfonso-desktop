use super::*;
use crate::wire::cloud_catalog::browse;
use crate::wire::cloud_catalog::directory::Entry;

const BROWSE: &str = include_str!("../../../../../fixtures/catalog-browse-v1/browse.json");
const INSTALLED: &str = include_str!("../../../../../fixtures/catalog-installed-v1/mixed.json");
const DIRECTORY: &str =
    include_str!("../../../../../fixtures/connectors-directory-v1/replies.json");

fn packages() -> Vec<Package> {
    let all: serde_json::Value = serde_json::from_str(BROWSE).unwrap();
    browse::decode(all["complete"]["body"].as_str().unwrap().as_bytes())
        .unwrap()
        .packages
}

fn installed() -> Vec<Installed> {
    let all: serde_json::Value = serde_json::from_str(INSTALLED).unwrap();
    crate::wire::projects::kinds::installed_reply(&serde_json::to_vec(&all[0]["reply"]).unwrap())
        .unwrap()
}

fn entry() -> Entry {
    let all: serde_json::Value = serde_json::from_str(DIRECTORY).unwrap();
    let body: serde_json::Value =
        serde_json::from_str(all["snapshot"]["body"].as_str().unwrap()).unwrap();
    serde_json::from_value(body["entries"][0].clone()).unwrap()
}

fn names<'a>(shown: &[&'a Package]) -> Vec<&'a str> {
    shown.iter().map(|package| package.short_name()).collect()
}

/// Service Connections runs a tool at once when its server marks it as
/// read-only, whoever reviewed the server. So the note above the list and the
/// page of an entry say that, and no place promises a question for every
/// action.
#[test]
fn every_warning_of_the_open_directory_says_that_reads_run_without_asking() {
    let rule = "Tools that the server marks as read-only run without asking. Your settings decide whether the others ask you first.";
    assert_eq!(
        MORE_NOTE,
        "CortexKit hasn’t reviewed these. Some of their tools run without asking."
    );
    assert_eq!(
        MORE_DETAILS,
        [
            "The server itself marks tools as read-only, and those run without asking.",
            "For the others, your settings decide whether you’re asked first.",
        ]
    );
    assert_eq!(
        DIRECTORY_WARNING,
        format!("Not reviewed by CortexKit. Its listing comes from the open MCP directory. {rule}")
    );
    // A row leaves the rule to the note above the list, and promises nothing.
    assert_eq!(NOT_REVIEWED, "Not reviewed.");
}

/// The release already selected is never offered as an update, even when
/// the public list's latest is that release and the service's report names
/// it beside each row of the package: the selected row can't move to its
/// own version, and the row being retired is no one's choice to update.
#[test]
fn do_not_offer_an_update_to_the_version_already_selected() {
    use update::service::{DiscoveryStamp, Freshness, Projection};
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("catalog-installed-v1/readiness.json")).unwrap();
    let mut flow = packages().remove(0);
    flow.name = "@cortexkit/flow".into();
    flow.kind = browse::Kind::Flow;
    flow.version = "2.0.0".into();
    for index in [2, 3] {
        let mut reply = cases[index]["reply"].clone();
        for row in reply["result"]["packages"].as_array_mut().unwrap() {
            row["update"] = serde_json::json!({"version": "2.0.0"});
        }
        reply["result"]["updates"] = serde_json::json!({"checked_at_ms": 700, "complete": true});
        let bytes = serde_json::to_vec(&reply).unwrap();
        let rows = crate::wire::projects::kinds::installed_reply(&bytes).unwrap();
        let answer = Answer::Read(rows);
        let selected = installed_row(&flow, Some(&answer)).unwrap();
        assert_eq!(selected.version, "2.0.0");
        let snapshot = crate::wire::projects::update_check::installed_reply(&bytes).unwrap();
        let stamp = DiscoveryStamp {
            generation: 1,
            target: "local:1".into(),
            accepted_read: 1,
        };
        let offers = Projection::from_read(snapshot, stamp, Freshness::Current);
        assert!(
            offers.rows().iter().all(|row| row.choice().is_none()),
            "case {index}: an update of the selected {}",
            selected.version
        );
    }
}

#[test]
fn do_not_offer_removal_when_the_last_pin_is_already_removed() {
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("catalog-installed-v1/readiness.json")).unwrap();
    let bytes = serde_json::to_vec(&cases[6]["reply"]).unwrap();
    let rows = crate::wire::projects::kinds::installed_reply(&bytes).unwrap();
    assert_eq!(rows.len(), 1);
    let answer = Answer::Read(rows);
    let mut persona = packages().remove(0);
    persona.name = "@cortexkit/persona".into();
    persona.kind = browse::Kind::Persona;
    assert!(
        installed_row(&persona, Some(&answer)).is_none(),
        "offered an unpinned version for removal"
    );
}

#[test]
fn local_status_follows_the_selected_version_in_either_order_and_usage_is_independent() {
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("catalog-installed-v1/readiness.json")).unwrap();
    let mut flow = packages().remove(0);
    flow.name = "@cortexkit/flow".into();
    flow.kind = browse::Kind::Flow;
    flow.version = "2.0.0".into();
    for (index, expected) in [
        (0, "Status unknown"),
        (1, "Not ready yet"),
        (2, "Not ready yet"),
        (3, "Not ready yet"),
        (4, "Ready to use"),
        (5, "Not available on this computer"),
    ] {
        let bytes = serde_json::to_vec(&cases[index]["reply"]).unwrap();
        let mut rows = crate::wire::projects::kinds::installed_reply(&bytes).unwrap();
        for _ in 0..2 {
            rows.reverse();
            let answer = Answer::Read(rows.clone());
            let state = here(&flow, Some(&answer), None);
            assert_eq!(here_fact(state).as_deref(), Some(expected));
            assert!(row_line(&flow, state).ends_with(expected));
            let selected = installed_row(&flow, Some(&answer)).unwrap();
            assert!(flow_hint(flow.kind, selected).is_some());
            if matches!(index, 2 | 3) {
                assert_eq!(
                    version_line(&flow, Some(&answer), 2026),
                    "2.0.0 selected · 1.0.0 still active"
                );
            }
            if matches!(index, 3 | 4) {
                assert_eq!(used(selected), "Used by 1 project");
            }
        }
    }
}

#[test]
fn an_ambiguous_pin_does_not_authorize_changes_to_either_version() {
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("catalog-installed-v1/readiness.json")).unwrap();
    for pin in [
        serde_json::json!(true),
        serde_json::Value::Null,
        serde_json::json!(42),
    ] {
        let mut data = cases[3]["reply"].clone();
        data["result"]["packages"][0]["pinned"] = pin;
        let rows =
            crate::wire::projects::kinds::installed_reply(&serde_json::to_vec(&data).unwrap())
                .unwrap();
        assert_eq!(rows.len(), 2);
        let answer = Answer::Read(rows);
        assert_eq!(
            selection("@cortexkit/flow", Some(&answer)),
            Selection::Unclear
        );
    }
}

#[test]
fn each_chip_shows_its_kind_and_all_shows_every_known_kind() {
    let mut packages = packages();
    let mut newer = packages[2].clone();
    newer.kind = browse::Kind::Other;
    newer.name = "@cortexkit/widget".into();
    packages.push(newer);
    assert_eq!(shown(&packages, Chip::All, "").len(), 7);
    assert_eq!(
        names(&shown(&packages, Chip::Plugins, "")),
        ["plugin-sample", "plugin-bundle"]
    );
    assert_eq!(
        names(&shown(&packages, Chip::Skills, "")),
        ["skill-sample", "skill-tool"]
    );
    assert_eq!(
        names(&shown(&packages, Chip::MemoryPacks, "")),
        ["memory-swe", "memory-agent", "memory-base"]
    );
    assert!(shown(&packages, Chip::Flows, "").is_empty());
}

#[test]
fn the_words_typed_match_a_name_or_a_summary_in_any_case() {
    let packages = packages();
    assert_eq!(
        names(&shown(&packages, Chip::All, " SOFTWARE ")),
        ["memory-swe"]
    );
    assert_eq!(
        names(&shown(&packages, Chip::All, "vendor/plugin")),
        ["plugin-bundle"]
    );
    assert_eq!(
        names(&shown(&packages, Chip::All, "**skill**")),
        ["skill-sample"]
    );
    assert!(shown(&packages, Chip::Skills, "memory").is_empty());
}

fn catalog_title_package(name: &str, kind: &str, title: &str, summary: &str) -> Package {
    serde_json::from_value(serde_json::json!({
        "name": name, "kind": kind, "latest_version": "1.0.0", "title": title,
        "summary": summary, "first_party": false, "published_at": "2026-10-25T00:00:00Z"
    }))
    .unwrap()
}

#[test]
fn catalog_title_labels_take_scope_from_the_name_not_certification() {
    let unverified = catalog_title_package("@cortexkit/leaf-plot", "skill", "Leaf Plot", "");
    assert!(!unverified.first_party);
    assert_eq!(
        package_label(&unverified.name, unverified.title.as_deref()),
        "Leaf Plot"
    );
    assert_eq!(
        package_label("@cortexkit-labs/leaf-plot", Some("Leaf Plot")),
        "Leaf Plot · @cortexkit-labs"
    );
    assert_eq!(
        package_label("@spruce/leaf-plot", Some("Leaf Plot")),
        "Leaf Plot · @spruce"
    );
    assert_eq!(
        package_label("@spruce/leaf-plot", None),
        "@spruce/leaf-plot"
    );
    assert_eq!(
        package_label("@spruce/leaf-plot", Some("@spruce/leaf-plot")),
        "@spruce/leaf-plot"
    );
    assert_eq!(package_label("leaf-plot", Some("Leaf Plot")), "leaf-plot");
}

#[test]
fn catalog_title_search_keeps_same_title_packages_distinct() {
    let packages = [
        catalog_title_package("@maple/tree-maps", "skill", "Leaf Plot", "Maps contours."),
        catalog_title_package("@spruce/leaf-plot", "flow", "Leaf Plot", "Draws a plot."),
        catalog_title_package(
            "@birch/grove-steps",
            "skill",
            " Hidden Tag",
            "Counts trees.",
        ),
    ];
    let matching = |chip, query| {
        shown(&packages, chip, query)
            .into_iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        matching(Chip::All, " LEAF PLOT "),
        ["@maple/tree-maps", "@spruce/leaf-plot"]
    );
    assert_eq!(matching(Chip::Skills, "leaf plot"), ["@maple/tree-maps"]);
    assert_eq!(
        matching(Chip::All, "@spruce/leaf-plot"),
        ["@spruce/leaf-plot"]
    );
    assert_eq!(matching(Chip::All, "contours"), ["@maple/tree-maps"]);
    assert_eq!(matching(Chip::All, "counts trees"), ["@birch/grove-steps"]);
    assert!(matching(Chip::All, "hidden tag").is_empty());
}

#[test]
fn an_empty_list_says_why() {
    assert_eq!(
        nothing(Chip::All, "kubernetes"),
        "Nothing in the catalog matches \u{201c}kubernetes\u{201d}."
    );
    assert_eq!(
        nothing(Chip::Skills, " "),
        "Nothing in the catalog is a skill yet."
    );
    assert_eq!(
        nothing(Chip::MemoryPacks, ""),
        "Nothing in the catalog is a memory pack yet."
    );
    // Only the whole catalog holding nothing takes the empty pane's look.
    assert_eq!(
        empty(Chip::All, " "),
        Some(Empty::new(
            "The catalog is empty",
            "Packages published to the CortexKit catalog show here.",
            "The catalog is empty.",
        ))
    );
    assert_eq!(empty(Chip::All, "kubernetes"), None);
    assert_eq!(empty(Chip::Skills, ""), None);
}

/// The open directory's switch shows only for a person who said they are
/// comfortable or technical; before the profile answers, or for a level it
/// doesn't give, it stays hidden.
#[test]
fn the_directory_is_offered_only_from_the_comfortable_level() {
    assert!(!directory_offered(None));
    assert!(!directory_offered(Some(Savviness::Starting)));
    assert!(directory_offered(Some(Savviness::Comfortable)));
    assert!(directory_offered(Some(Savviness::Technical)));
}

#[test]
fn a_directory_entry_with_its_plugin_in_the_list_shows_once() {
    let mut entry = entry();
    let mut packages = packages();
    assert_eq!(directory_shown(vec![&entry], &packages).len(), 1);
    packages[1].name = entry.plugin.clone().unwrap();
    assert!(directory_shown(vec![&entry], &packages).is_empty());
    entry.plugin = None;
    assert_eq!(directory_shown(vec![&entry], &packages).len(), 1);
}

#[test]
fn a_row_says_what_uses_a_package_or_that_it_is_not_installed() {
    let installed = installed();
    let mut flow = packages()[2].clone();
    flow.name = "@cortexkit/flow".into();
    flow.kind = browse::Kind::Flow;
    let mut memory = packages()[0].clone();
    memory.name = "@example/memory".into();
    let skill = packages()[2].clone();
    let read = Answer::Read(installed);
    // The fleet's one install: Alfonsos use the flow, and only projects use
    // the project pack, with no per-Alfonso pins.
    assert_eq!(
        row_line(&flow, here(&flow, Some(&read), None)),
        "Automation \u{00b7} Used by 2 Fonsos"
    );
    assert_eq!(
        here_fact(here(&memory, Some(&read), None)).as_deref(),
        Some("Used by 2 projects")
    );
    assert_eq!(
        row_line(&skill, here(&skill, Some(&read), None)),
        "Skill \u{00b7} 1.0.0 \u{00b7} Not installed"
    );
    // Before Entorhinal reports what's installed, a row says neither.
    assert_eq!(
        row_line(&skill, here(&skill, None, None)),
        "Skill \u{00b7} 1.0.0"
    );
    assert_eq!(here_fact(here(&skill, None, None)), None);
    let not_yet = Answer::NotYet;
    assert_eq!(
        row_line(&skill, here(&skill, Some(&not_yet), None)),
        "Skill \u{00b7} 1.0.0"
    );
    assert_eq!(
        here_fact(here(&skill, Some(&not_yet), None)).as_deref(),
        Some(NOT_YET)
    );
}

#[test]
fn an_installed_package_nothing_uses_says_installed() {
    let mut one = installed().remove(0);
    assert_eq!(used(&one), "Used by 2 Fonsos");
    one.used_by.agents.clear();
    assert_eq!(used(&one), "Installed");
    one.used_by.projects = vec!["p".into()];
    assert_eq!(used(&one), "Used by 1 project");
}

/// A package a computer uses as a whole, such as a base memory pack, says
/// so, after the Alfonsos and projects that use it.
#[test]
fn a_package_a_computer_uses_says_so() {
    let mut base = installed().remove(1);
    assert_eq!(base.name, "@example/base");
    assert_eq!(used(&base), "Used by 1 computer");
    assert_eq!(
        here_fact(Here::Installed(&base)).as_deref(),
        Some("Used by 1 computer")
    );
    base.used_by.agents = vec!["a".into(), "b".into()];
    base.used_by.projects = vec!["p".into()];
    assert_eq!(used(&base), "Used by 2 Fonsos, 1 project and 1 computer");
    base.used_by.projects.clear();
    base.used_by.computer.push("c".into());
    assert_eq!(used(&base), "Used by 2 Fonsos and 2 computers");
}

#[test]
fn the_side_names_the_publisher_version_and_kind_of_project() {
    let packages = packages();
    let swe = &packages[0];
    assert_eq!(publisher(swe), "CortexKit");
    assert_eq!(not_ours(swe), None);
    assert_eq!(version(swe, 2030), "1.0.0, published 8 Oct");
    assert_eq!(version(swe, 2026), "1.0.0, published 8 Oct 2030");
    assert_eq!(
        serves(swe, None).as_deref(),
        Some("Software engineering projects")
    );
    // A kind's title from the signed defaults list names it here too.
    let titled: ProjectKind = serde_json::from_value(serde_json::json!({
        "domain": "@cortexkit/domain-software", "sources": ["defaults"], "title": "Software"
    }))
    .unwrap();
    assert_eq!(
        serves(swe, Some(&[titled])).as_deref(),
        Some("Software projects")
    );
    let tool = &packages[6];
    assert_eq!(publisher(tool), "@vendor");
    assert_eq!(
        not_ours(tool).as_deref(),
        Some(
            "Not from CortexKit. @vendor published this package and wrote what it says about itself. CortexKit hasn\u{2019}t reviewed it."
        )
    );
    // An agent pack is for no kind of project.
    assert_eq!(serves(&packages[3], None), None);
    assert_eq!(
        plugin_line(packages[1].plugin.unwrap()),
        "Reads 2 \u{00b7} Changes 0"
    );
}

#[test]
fn a_directory_entry_names_its_sign_in_only_when_it_has_one() {
    let mut entry = entry();
    assert_eq!(
        sign_in(&entry).as_deref(),
        Some("Your Synthetic Paper account, kept in your vault")
    );
    entry.connect.auth.method = "none".into();
    assert_eq!(sign_in(&entry), None);
}

#[test]
fn the_chips_step_and_stop_at_either_end() {
    assert_eq!(Chip::All.step(1), Chip::Plugins);
    assert_eq!(Chip::All.step(-1), Chip::All);
    // Abilities is the last chip, after Memory packs.
    assert_eq!(Chip::MemoryPacks.step(1), Chip::Abilities);
    assert_eq!(Chip::Abilities.step(1), Chip::Abilities);
    assert_eq!(Chip::Abilities.step(-1), Chip::MemoryPacks);
    assert_eq!(Chip::Abilities.step(isize::MIN), Chip::All);
    assert_eq!(Chip::All.step(isize::MAX), Chip::Abilities);
}

#[test]
fn the_rows_run_from_the_packages_to_the_directory() {
    let packages = packages();
    let entry = entry();
    let rows = rows(
        &[],
        &[],
        &[],
        &shown(&packages, Chip::Plugins, ""),
        &[],
        &[],
        &[&entry],
    );
    assert_eq!(
        rows,
        [
            Pick::Package("@cortexkit/plugin-sample".into()),
            Pick::Package("@vendor/plugin-bundle".into()),
            Pick::Entry("paper".into()),
        ]
    );
}

const BROWSE_ABILITY: &str =
    include_str!("../../../../../fixtures/catalog-browse-v1/browse-ability.json");

/// The catalog's recorded page that mixes its two abilities with a skill.
fn mixed() -> Vec<Package> {
    let all: serde_json::Value = serde_json::from_str(BROWSE_ABILITY).unwrap();
    browse::decode(all["mixed"]["body"].as_str().unwrap().as_bytes())
        .unwrap()
        .packages
}

fn facts(reads: u64, acts: u64, platforms: &[&str]) -> AbilityFacts {
    AbilityFacts {
        reads,
        acts,
        platforms: platforms.iter().map(|one| (*one).to_owned()).collect(),
    }
}

/// An ability of the recorded page, given `facts` instead of its own.
fn ability(facts: AbilityFacts) -> Package {
    let mut package = mixed().remove(0);
    package.ability = Some(facts);
    package
}

#[test]
fn the_abilities_chip_shows_only_abilities_and_names_their_kind() {
    let page = mixed();
    assert_eq!(
        names(&shown(&page, Chip::Abilities, "")),
        ["ability-calendar-demo", "ability-calendar-read"]
    );
    // Every kind the app knows shows under All, abilities with the rest.
    assert_eq!(shown(&page, Chip::All, "").len(), 3);
    assert_eq!(
        names(&shown(&page, Chip::Skills, "")),
        ["skill-ability-guide"]
    );
    assert_eq!(kind_word(page[0].kind), "Ability");
    assert_eq!(Chip::Abilities.label(), "Abilities");
    assert_eq!(Chip::ALL.last(), Some(&Chip::Abilities));
    assert_eq!(
        nothing(Chip::Abilities, ""),
        "Nothing in the catalog is an ability yet."
    );
    assert!(shown(&packages(), Chip::Abilities, "").is_empty());
}

/// Only an ability's own row gives facts: a skill never does, and neither
/// does an ability whose row left them out.
#[test]
fn only_an_ability_row_gives_an_abilitys_facts() {
    let packages = mixed();
    assert_eq!(
        ability_facts(&packages[0]),
        Some(&facts(2, 1, &["macos", "linux", "windows"]))
    );
    assert_eq!(ability_facts(&packages[1]), None);
    let mut skill = packages[1].clone();
    skill.ability = Some(facts(1, 0, &["linux"]));
    assert_eq!(ability_facts(&skill), None);
    let mut bare = packages[0].clone();
    bare.ability = None;
    assert_eq!(ability_facts(&bare), None);
}

#[test]
fn the_systems_are_named_in_one_order_whatever_order_the_catalog_sends() {
    let names = |platforms: &[&str]| systems(&facts(1, 0, platforms).platforms);
    assert_eq!(names(&["macos"]), "macOS only");
    assert_eq!(names(&["windows"]), "Windows only");
    assert_eq!(names(&["linux"]), "Linux only");
    assert_eq!(names(&["linux", "macos"]), "macOS and Linux");
    assert_eq!(names(&["linux", "windows"]), "Windows and Linux");
    assert_eq!(
        names(&["macos", "linux", "windows"]),
        "macOS, Windows and Linux"
    );
    // A system the app doesn't know is passed over.
    assert_eq!(names(&["freebsd", "macos"]), "macOS only");
    assert_eq!(names(&["linux", "haiku", "windows"]), "Windows and Linux");
    assert_eq!(names(&["freebsd"]), "");
    assert_eq!(names(&[]), "");
}

/// Whether an ability works here is decided by the system the app runs
/// on, for each system the app is built for.
#[test]
fn an_ability_works_only_on_the_systems_it_names() {
    let mac = facts(1, 0, &["macos"]);
    assert!(works_on(&mac, "macos"));
    assert!(!works_on(&mac, "windows"));
    assert!(!works_on(&mac, "linux"));
    let all = facts(1, 0, &["macos", "windows", "linux"]);
    for system in ["macos", "windows", "linux"] {
        assert!(works_on(&all, system), "{system}");
    }
    // A system the app doesn't know runs no ability, even one that names
    // an empty system.
    assert!(!works_on(&facts(1, 0, &[""]), ""));
    assert!(!works_on(&facts(1, 0, &["freebsd"]), "linux"));
}

#[cfg(target_os = "macos")]
#[test]
fn this_computer_is_a_mac() {
    assert_eq!(THIS_SYSTEM, "macos");
    assert!(for_this_computer(&facts(1, 0, &["macos"])));
    assert!(!for_this_computer(&facts(1, 0, &["windows", "linux"])));
}

#[cfg(target_os = "windows")]
#[test]
fn this_computer_runs_windows() {
    assert_eq!(THIS_SYSTEM, "windows");
    assert!(for_this_computer(&facts(1, 0, &["windows"])));
    assert!(!for_this_computer(&facts(1, 0, &["macos", "linux"])));
}

#[cfg(target_os = "linux")]
#[test]
fn this_computer_runs_linux() {
    assert_eq!(THIS_SYSTEM, "linux");
    assert!(for_this_computer(&facts(1, 0, &["linux"])));
    assert!(!for_this_computer(&facts(1, 0, &["macos", "windows"])));
}

#[test]
fn an_ability_row_says_what_it_can_do_and_where_it_works() {
    let everywhere = facts(2, 1, &["macos", "linux", "windows"]);
    for system in ["macos", "windows", "linux"] {
        assert_eq!(
            ability_line_on(&everywhere, system),
            "Reads and acts \u{00b7} macOS, Windows and Linux"
        );
    }
    let mac = facts(2, 0, &["macos"]);
    assert_eq!(
        ability_line_on(&mac, "macos"),
        "Reads only \u{00b7} macOS only"
    );
    for system in ["windows", "linux"] {
        assert_eq!(
            ability_line_on(&mac, system),
            "Reads only \u{00b7} Not for this computer (macOS only)"
        );
    }
    let two = facts(1, 3, &["windows", "macos"]);
    assert_eq!(
        ability_line_on(&two, "linux"),
        "Reads and acts \u{00b7} Not for this computer (macOS and Windows)"
    );
    // With no system the app knows, there is none to name.
    assert_eq!(
        ability_line_on(&facts(1, 0, &["freebsd"]), "linux"),
        "Reads only \u{00b7} Not for this computer"
    );
    // The row's line takes the system the app runs on.
    assert_eq!(ability_line(&mac), ability_line_on(&mac, THIS_SYSTEM));
}

#[test]
fn what_an_ability_can_do_counts_its_tools() {
    assert_eq!(
        ability_can(&facts(2, 1, &["macos"])),
        "Read (2 tools); press, fill and type (1 tool)"
    );
    assert_eq!(
        ability_can(&facts(1, 4, &["macos"])),
        "Read (1 tool); press, fill and type (4 tools)"
    );
    assert_eq!(ability_can(&facts(1, 0, &["macos"])), "Read only (1 tool)");
    assert_eq!(ability_can(&facts(2, 0, &["macos"])), "Read only (2 tools)");
}

#[test]
fn the_side_says_what_an_ability_can_do_and_where_it_works() {
    assert_eq!(
        ability_rows(&facts(2, 1, &["linux", "macos", "windows"])),
        [
            (
                "Can",
                "Read (2 tools); press, fill and type (1 tool)".to_owned()
            ),
            ("Works on", "macOS, Windows and Linux".to_owned()),
        ]
    );
    assert_eq!(
        ability_rows(&facts(2, 0, &["macos"])),
        [
            ("Can", "Read only (2 tools)".to_owned()),
            ("Works on", "macOS only".to_owned()),
        ]
    );
    // No system the app knows leaves "Works on" out, rather than empty.
    assert_eq!(
        ability_rows(&facts(1, 0, &["freebsd"])),
        [("Can", "Read only (1 tool)".to_owned())]
    );
}

/// An ability this computer can't run says so in the side's "Here",
/// whatever the read of what's installed says; one it can run says what
/// any package says.
#[test]
fn not_for_this_computer_wins_over_what_is_installed() {
    let mut record = installed().remove(0);
    record.used_by.agents.clear();
    record.used_by.projects.clear();
    let mac = ability(facts(2, 0, &["macos"]));
    for system in ["windows", "linux"] {
        for state in [Here::Installed(&record), Here::NotInstalled, Here::Unknown] {
            assert_eq!(
                side_here_on(&mac, state, system).as_deref(),
                Some(NOT_HERE),
                "{system} {state:?}"
            );
        }
    }
    assert_eq!(
        side_here_on(&mac, Here::Installed(&record), "macos").as_deref(),
        Some("Installed")
    );
    assert_eq!(
        side_here_on(&mac, Here::NotInstalled, "macos").as_deref(),
        Some("Not installed")
    );
    assert_eq!(side_here_on(&mac, Here::Unknown, "macos"), None);
    // Any other kind says what it always said.
    let skill = mixed().remove(1);
    assert_eq!(
        side_here_on(&skill, Here::NotInstalled, "linux").as_deref(),
        Some("Not installed")
    );
    assert_eq!(
        side_here(&mac, Here::NotInstalled),
        side_here_on(&mac, Here::NotInstalled, THIS_SYSTEM)
    );
}

/// Where an Install button would be, an ability this computer can't run
/// names the systems it can be installed from.
#[test]
fn an_ability_for_another_system_says_where_to_install_it() {
    let mac = facts(2, 0, &["macos"]);
    for system in ["windows", "linux"] {
        assert_eq!(
            elsewhere_on(&mac, system).as_deref(),
            Some("It works only on macOS. Install it from a computer that runs macOS.")
        );
    }
    assert_eq!(elsewhere_on(&mac, "macos"), None);
    assert_eq!(
        elsewhere_on(&facts(1, 1, &["linux", "windows"]), "macos").as_deref(),
        Some(
            "It works only on Windows and Linux. Install it from a computer that runs Windows or Linux."
        )
    );
    assert_eq!(
        elsewhere_on(&facts(1, 0, &["macos", "windows", "linux"]), "linux"),
        None
    );
    // With no system the app knows, there is none to send the person to.
    assert_eq!(elsewhere_on(&facts(1, 0, &["freebsd"]), "linux"), None);
    assert_eq!(elsewhere(&mac), elsewhere_on(&mac, THIS_SYSTEM));
}

/// Only a positive platform match lets this computer offer the review of
/// installing an ability.
#[test]
fn a_compatible_ability_offers_install_until_installed() {
    let package = mixed().remove(0);
    let action = install::action(&package, false).expect("Install on this computer");
    assert_eq!(action.button, "Install");
    assert!(action.enabled);
    assert_eq!(action.press, install::Press::Review);
    assert_eq!(
        action.line,
        "Installs on your computers that support this ability. It stays off until you choose what a Fonso may access and verify it\u{2019}s you on that computer."
    );
    assert!(install::action(&package, true).is_none());
    for platform in ["macos", "windows", "linux", "freebsd"] {
        let package = ability(facts(1, 0, &[platform]));
        assert_eq!(
            install::action(&package, false).is_some(),
            platform == THIS_SYSTEM,
            "{platform}"
        );
    }
    let mut unknown = ability(facts(2, 1, &[]));
    assert_eq!(install::offered(&unknown), install::Offered::Nothing);
    unknown.ability = None;
    assert_eq!(install::offered(&unknown), install::Offered::Nothing);
}
