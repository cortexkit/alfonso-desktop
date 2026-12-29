//! What the dialog shows of the recorded reviews, block by block.

use serde_json::json;

use super::super::Opening;
use super::super::tests::{answer, decoded, here, opened};
use super::*;
use crate::wire::Op;
use crate::wire::projects::review::review_reply;

/// The recorded review `case` of `file`, checked for its own opening.
fn reviewed(file: &str, case: &str) -> Reviewed {
    Reviewed::new(opened(file, case), &here(), decoded(&answer(file, case)))
}

/// A shorter account of a block, for comparing a whole review at once.
fn shape(block: &Block<'_>) -> String {
    match block {
        Block::Lead(words) => format!("lead: {words}"),
        Block::Callout(callout) => format!(
            "callout: {} / {}",
            callout.label,
            callout.body.as_deref().unwrap_or("")
        ),
        Block::Package(row) => {
            let mut words = vec![row.role.clone()];
            words.extend(
                row.package
                    .as_ref()
                    .map(|one| format!("{} {}", one.package, one.version)),
            );
            words.extend(row.status.clone());
            format!(
                "package: {}{}",
                words.join(" "),
                if row.comparable { " (compare)" } else { "" }
            )
        }
        Block::Caption(words) => format!("caption: {words}"),
        Block::SharedPluginWarning(words) => format!("warning: {words}"),
        Block::Flow(view) => format!(
            "flow: {} {} [{}]{}",
            view.card.title,
            view.card.runs,
            view.facts
                .iter()
                .map(|fact| format!("{}: {}", fact.label, fact.words))
                .collect::<Vec<_>>()
                .join("; "),
            if view.comparable { " (compare)" } else { "" }
        ),
        Block::Plugin(view) => format!(
            "plugin: {}{} [{}]{}",
            if view.show_title {
                view.title
            } else {
                "(untitled)"
            },
            if view.show_publisher {
                " (publisher)"
            } else {
                ""
            },
            view.facts
                .iter()
                .map(|fact| format!("{}: {}", fact.label, fact.words))
                .collect::<Vec<_>>()
                .join("; "),
            if view.comparable { " (compare)" } else { "" }
        ),
        Block::Report(text) => format!("report: {text}"),
        Block::Compare(package) => format!("compare: {package}"),
        Block::Connections(needs) => format!("connect: {}", needs.len()),
        Block::Picks => "picks".into(),
        Block::NewAccess(access) => format!("allow: {}", access.title),
        Block::UsedBy { names, more } => format!("used by: {} and {more} more", names.len()),
    }
}

fn shapes(reviewed: &Reviewed, operation: Operation, noun: Noun) -> Vec<String> {
    blocks(reviewed, operation, noun)
        .iter()
        .map(shape)
        .collect()
}

#[test]
fn a_persona_shows_its_flows_from_itself_and_its_own_report() {
    let cto = reviewed("cto-pair.json", "prepare-cto");
    assert_eq!(
        shapes(&cto, Operation::Add, Noun::Persona),
        [
            "lead: A chief technology officer",
            "callout: Not published by CortexKit / The publisher is @example. This computer \
             asks you to verify it\u{2019}s you.",
            "caption: 2 automations from this persona",
            "flow: Flow board-tidy Every weekday at 9 a.m. [Can read: Project board; Can \
             change: Nothing]",
            "flow: Flow remind-at Every weekday at 9 a.m. [Can read: Project board; Can \
             change: Nothing]",
            "caption: Personas (Agent Coordination)",
            "report: Adds @example/persona-cto to this computer's Fonsos.",
        ]
    );
}

#[test]
fn a_skill_alone_says_so_and_a_dependency_from_elsewhere_names_its_publisher() {
    let skill = reviewed("plain-skill.json", "phone-prepare-skill");
    assert_eq!(
        shapes(&skill, Operation::Add, Noun::Skill),
        [
            "lead: Test-vector skill that says hello",
            "callout: Not published by CortexKit / The publisher is @example. This computer \
             asks you to verify it\u{2019}s you.",
            "package: This skill only Will install",
            "caption: Skills (Agent Coordination)",
            "report: Adds @example/hello-skill to this computer's Fonsos.",
        ]
    );
    // CortexKit's skill brings one from another publisher: that one is
    // named with its publisher, its exact version and on its own row.
    let alpha = reviewed("outside-publisher.json", "prepare");
    let shown = shapes(&alpha, Operation::Add, Noun::Skill);
    assert_eq!(
        shown[1],
        "callout: Not published by CortexKit / @example/hello-skill 1.0.0 is published by \
         @example. This computer asks you to verify it\u{2019}s you."
    );
    assert_eq!(
        shown[2],
        "package: Skill @example/hello-skill 1.0.0 Will install"
    );
}

#[test]
fn a_skill_install_says_shared_plugin_warnings_and_publishers_once() {
    const FILE: &str = "plugin-picks-packages.json";
    const CASE: &str = "phone-three-new-prepare";
    const WARNING: &str = "Some tools are treated as read-only, so they run without asking you: Get issue, Search issues.";
    let shown = reviewed(FILE, CASE);
    let ordinary = blocks(&shown, Operation::Add, Noun::Skill);
    let warning = format!("In every plugin below: {WARNING}");
    let shared: Vec<_> = ordinary
        .iter()
        .enumerate()
        .filter_map(|(i, block)| match block {
            Block::SharedPluginWarning(words) => Some((i, words.as_str())),
            _ => None,
        })
        .collect();
    let first = ordinary
        .iter()
        .position(|block| matches!(block, Block::Plugin(_)))
        .unwrap();
    assert_eq!(shared, [(first - 1, warning.as_str())]);
    let plugin = |block| match block {
        Block::Plugin(view) => Some(view),
        _ => None,
    };
    let cards: Vec<_> = ordinary.into_iter().filter_map(plugin).collect();
    assert_eq!(cards.len(), 3);
    assert!(
        cards
            .iter()
            .all(|card| !card.show_publisher && card.warnings.is_empty())
    );

    let mut reply = answer(FILE, CASE);
    let result = &mut reply["result"];
    let beta = result["packages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|package| package["name"] == "@example/plugin-beta")
        .unwrap();
    beta["publisher"]["scope"] = json!("@elsewhere");
    let beta = result["sections"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find_map(|section| {
            section["facts"]
                .as_array_mut()?
                .iter_mut()
                .find(|fact| fact["package"] == "@example/plugin-beta")
        })
        .unwrap();
    const OTHER_WARNING: &str =
        "Some tools are treated as read-only, so they run without asking you: Find an issue.";
    beta["warnings"] = json!([OTHER_WARNING]);
    let shown = Reviewed::new(opened(FILE, CASE), &here(), decoded(&reply));
    let mixed = blocks(&shown, Operation::Add, Noun::Skill);
    assert!(
        !mixed
            .iter()
            .any(|block| matches!(block, Block::SharedPluginWarning(_)))
    );
    let cards: Vec<_> = mixed.into_iter().filter_map(plugin).collect();
    for (card, expected) in cards.iter().zip([WARNING, OTHER_WARNING, WARNING]) {
        assert_eq!(card.warnings, [expected]);
        assert_eq!(card.show_publisher, card.title == "Beta");
    }
    assert_eq!(cards.len(), 3);
    assert_eq!(
        cards[1].publisher(),
        "Publisher: @elsewhere (not CortexKit)"
    );
}

#[test]
fn skills_on_github_are_named_with_their_repository_under_one_warning() {
    let mut reply = answer("hire-github-skills.json", "person-hire-review-get");
    // A hire doesn't name the version; the app's own review always does.
    reply["result"]["change"]["add"]["version"] = json!("1.0.0");
    let opening = Opening {
        route: here().route,
        operation: Operation::Add,
        package: "@example/persona-software-head".into(),
        version: "1.0.0".into(),
        id: here().opening,
    };
    let review = Reviewed::new(opening.clone(), &here(), decoded(&reply));
    assert_eq!(review.assessment().blockers, []);
    let shown = shapes(&review, Operation::Add, Noun::Persona);
    assert!(
        shown.contains(
            &"callout: Not published by CortexKit / The skills \u{201c}board-usage\u{201d} and \
              \u{201c}release-notes\u{201d} come from cortexkit/skills on GitHub. This computer \
              asks you to verify it\u{2019}s you."
                .to_owned()
        ),
        "{shown:#?}"
    );
    assert_eq!(
        named(
            "github:cortexkit/skills#board-usage",
            "0123456789abcdef0123456789abcdef01234567"
        ),
        (
            "board-usage".into(),
            "from cortexkit/skills on GitHub, 0123456".into()
        )
    );
    // An update that only takes them away warns of nothing.
    for at in [1, 2] {
        reply["result"]["packages"][at]["status"] = json!("removed");
        reply["result"]["packages"][at]["parents"] = json!([]);
    }
    let review = Reviewed::new(opening, &here(), decoded(&reply));
    let shown = shapes(&review, Operation::Add, Noun::Persona);
    assert!(
        !shown.iter().any(|one| one.contains("on GitHub. This")),
        "{shown:#?}"
    );
}

#[test]
fn a_plugin_update_shows_both_addresses_its_counts_and_what_uses_it() {
    let update = reviewed("sections.json", "app-plugin-update-url");
    // The heading names both versions; the review's only card is the
    // plugin the heading names, under no caption of its module's.
    assert_eq!(updated_from(&update), Some("1.0.0"));
    assert_eq!(
        shapes(&update, Operation::Update, Noun::Plugin),
        [
            "lead: Linear service connection",
            "callout: The server address changes / Existing access does not carry over to the \
             new address.",
            "plugin: Linear [Before: https://mcp.linear.app/mcp; After: \
             https://New.example.com/Team/mcp; Read tools: 2; Write tools: 3] (compare)",
            "caption: Used by",
            "used by: 0 and 0 more",
        ]
    );
}

#[test]
fn a_plugin_without_a_server_lists_no_address_tool_count_or_sign_in() {
    let case = "app-plugin-reviewed-zero";
    let mut reply = answer("sections.json", case);
    reply["result"]["sections"][0]["facts"][0]["connector"] = serde_json::Value::Null;
    let reviewed = Reviewed::new(opened("sections.json", case), &here(), decoded(&reply));
    let card = reviewed.assessment().plugins().next().unwrap();
    let shown = plugin(card, false, false);
    assert_eq!(shown.title, "Adds no service connection.");
    assert!(shown.facts.is_empty());
    assert!(shown.warnings.is_empty());
    assert!(reviewed.assessment().connections.is_empty());
}

#[test]
fn a_server_listed_plugin_names_its_sign_in_and_unknown_counts_are_never_zero() {
    let listed = reviewed("sections.json", "app-plugin-from-server");
    assert_eq!(
        shapes(&listed, Operation::Add, Noun::Plugin),
        [
            "lead: Linear service connection",
            "plugin: Linear [Address: https://Mcp.example.com/Team-A/mcp; Tools: The server \
             supplies the list after you connect.]",
            "connect: 1",
        ]
    );
    // Listed tools with a count left out read as a dash, and hold approval.
    let mut json = answer("sections.json", "app-plugin-reviewed-zero");
    json["result"]["sections"][0]["facts"][0]["connector"]
        .as_object_mut()
        .unwrap()
        .remove("writes");
    let review = match review_reply(
        Op::CatalogReviewPrepare,
        Ok(serde_json::to_vec(&json).unwrap()),
    ) {
        crate::wire::projects::review::Reply::Read(review) => review,
        other => panic!("{other:?}"),
    };
    let short = Reviewed::new(
        opened("sections.json", "app-plugin-reviewed-zero"),
        &here(),
        review,
    );
    let shown = shapes(&short, Operation::Add, Noun::Plugin);
    assert!(
        shown
            .iter()
            .any(|one| one.contains("Write tools: \u{2014}")),
        "{shown:?}"
    );
    assert!(
        shown
            .iter()
            .any(|one| one == "callout: Some packages couldn\u{2019}t be checked. / ")
    );
}

#[test]
fn lists_to_pick_from_and_an_update_used_by_more_than_it_lists_show_in_full() {
    let picks = reviewed("sections.json", "app-install-with-picks");
    let shown = shapes(&picks, Operation::Add, Noun::Flow);
    assert_eq!(
        &shown[shown.len() - 2..],
        ["caption: Choose what it may use", "picks"]
    );
    // A flow's one list stands under the caption too: only a plugin's one
    // list of Fonsos asks its own question as its heading.
    let mut one = answer("sections.json", "app-install-with-picks");
    one["result"]["picks"]["sections"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let one = Reviewed::new(
        opened("sections.json", "app-install-with-picks"),
        &here(),
        decoded(&one),
    );
    assert_eq!(one.assessment().picks.len(), 1);
    let shown = shapes(&one, Operation::Add, Noun::Flow);
    assert_eq!(
        &shown[shown.len() - 2..],
        ["caption: Choose what it may use", "picks"]
    );
    // 257 uses, of which the review lists the first 256: the full count
    // stands.
    let many = reviewed("in-use.json", "app-prepare-clipped-users");
    let shown = shapes(&many, Operation::Update, Noun::Flow);
    assert_eq!(shown.last().unwrap(), "used by: 256 and 1 more");
    // An update of a skill alone compares its files from its own row.
    let skill = reviewed("compare.json", "prepare-update");
    assert!(
        shapes(&skill, Operation::Update, Noun::Skill)
            .contains(&"package: This skill only Will update from 1.0.0 (compare)".to_owned())
    );
}

#[test]
fn an_update_whose_access_couldnt_be_checked_never_reads_as_unchanged() {
    let mut json = answer("in-use.json", "app-prepare-two-users");
    json["result"]["sections"][0]["facts"][0]["flow"]["update"]["changes"] =
        json!({"added": ["Posts to the Releases room"]});
    let review = decoded(&json);
    let changed = Reviewed::new(
        opened("in-use.json", "app-prepare-two-users"),
        &here(),
        review,
    );
    let blocks = blocks(&changed, Operation::Update, Noun::Flow);
    let Some(Block::Flow(view)) = blocks.iter().find(|block| matches!(block, Block::Flow(_)))
    else {
        panic!("no flow card");
    };
    assert!(view.facts.iter().any(|row| row.label == "Permissions"
        && row.words == "The change in access could not be verified."));
    assert!(
        !view
            .facts
            .iter()
            .any(|row| row.words == "No additional access.")
    );
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::Callout(Callout { label, .. }) if label == ACCESS_UNCHECKED
    )));
}

const LINEAR: &str = fixture!("plugin-review-v2/linear-with-picks.json");
const LINEAR_SUMMARY: &str = "Track issues and projects in Linear.";
const LINEAR_ADDRESS: &str = "https://mcp.linear.app/mcp";

/// The update of CortexKit's Linear plugin from 1.0.0 to 1.0.1 at the same
/// address, as the app's picture of it shows: Service Connections'
/// published Linear example set into the recorded update review, titled
/// "Linear", bringing the skill `linear-guide`, needing its server address
/// signed in, and asking which Fonsos may use it. `edit` then changes the
/// answer.
fn linear_update(edit: impl FnOnce(&mut serde_json::Value)) -> Reviewed {
    use serde_json::{Value, json};
    let case = "app-plugin-update-url";
    let mut json = answer("sections.json", case);
    let mut opening = opened("sections.json", case);
    opening.version = "1.0.1".into();
    let raw: Value = serde_json::from_str(LINEAR).unwrap();
    let mut fact = raw["result"]["facts"][0].clone();
    fact["version"] = json!("1.0.1");
    fact["update"] = json!({"from_version": "1.0.0", "keeps_access": true, "rows": []});
    fact["needs"] = json!([{"provider": "mcp", "resource": LINEAR_ADDRESS}]);
    let package = fact["package"].clone();
    let result = &mut json["result"];
    result["change"] = json!({"update": {"name": package, "version": "1.0.1"}});
    result["subject"]["version"] = json!("1.0.1");
    result["subject"]["title"] = json!("Linear");
    result["subject"]["summary"] = json!(LINEAR_SUMMARY);
    let line = &mut result["packages"][0];
    line["version"] = json!("1.0.1");
    line["summary"] = json!(LINEAR_SUMMARY);
    line["bundled_skills"] = json!([
        {"name": "linear-guide", "path": "skills/linear-guide/SKILL.md"}
    ]);
    result["update"]["rows"][0]["to"]["version"] = json!("1.0.1");
    result["needs"] = json!([{
        "connect_ref": "<connect-ref-1>", "consumer": "plexus", "package": package,
        "provider": "mcp", "resource": LINEAR_ADDRESS, "version": "1.0.1",
    }]);
    result["picks"] = json!({"sections": [{
        "key": "alfonsos", "kind": "alfonso",
        "label": "Which other Fonsos may use Linear? Fonsos with access keep it.",
        "min": 0, "max": 2,
        "options": [
            {"id": "agent_0000000000000001", "label": "Ada"},
            {"id": "agent_0000000000000002", "label": "Grace"},
        ],
        "package": package, "version": "1.0.1",
    }]});
    result["sections"][0]["facts"] = json!([fact]);
    edit(&mut json);
    Reviewed::new(opening, &here(), decoded(&json))
}

/// The heading of the Linear update names its title, publisher and both
/// versions once; nothing under it says them again, and
/// the one list of Fonsos asks its own question with no caption over it.
#[test]
fn a_lone_plugin_update_leaves_its_name_publisher_and_versions_to_the_heading() {
    let linear = linear_update(|_| {});
    assert!(linear.assessment().blockers.is_empty());
    assert_eq!(release_title(&linear), Some("Linear"));
    assert_eq!(updated_from(&linear), Some("1.0.0"));
    assert_eq!(
        meta_versions("1.0.1", updated_from(&linear)),
        "1.0.0 \u{2192} 1.0.1"
    );
    assert_eq!(
        shapes(&linear, Operation::Update, Noun::Plugin),
        [
            "lead: Track issues and projects in Linear.",
            "plugin: (untitled) [Address: https://mcp.linear.app/mcp; Read tools: 2; Write \
             tools: 3; Included skills: linear-guide] (compare)",
            "connect: 1",
            "picks",
            "caption: Used by",
            "used by: 0 and 0 more",
        ]
    );
    // The card's title is left out whatever its case.
    let lower = linear_update(|json| json["result"]["subject"]["title"] = "linear".into());
    assert!(
        shapes(&lower, Operation::Update, Noun::Plugin)
            .iter()
            .any(|one| one.starts_with("plugin: (untitled) ["))
    );
}

/// A release with no title of its own heads with its exact name: the meta
/// line doesn't repeat it, and the card keeps its own title. Another title
/// keeps the card's title too. Either way the review's only card stands
/// under no caption of its module's.
#[test]
fn a_lone_plugin_update_without_its_title_keeps_the_cards_title() {
    for title in [None, Some("Linear for teams")] {
        let linear = linear_update(|json| match title {
            Some(title) => json["result"]["subject"]["title"] = title.into(),
            None => {
                json["result"]["subject"]
                    .as_object_mut()
                    .unwrap()
                    .remove("title");
            }
        });
        assert_eq!(release_title(&linear), title);
        let shown = shapes(&linear, Operation::Update, Noun::Plugin);
        assert!(
            shown.iter().any(|one| one.starts_with("plugin: Linear [")),
            "{shown:?}"
        );
        assert!(!shown.iter().any(|one| one.starts_with("caption: Plugins")));
    }
    // A package with no update names its one version.
    assert_eq!(meta_versions("1.0.1", None), "Version 1.0.1");
}

/// Beside another plugin's card the module's caption stands over both
/// cards, each keeps its title, and only the other package's card names
/// its publisher.
#[test]
fn a_plugin_update_beside_another_card_keeps_its_caption_and_title() {
    let linear = linear_update(|json| {
        let result = &mut json["result"];
        let mut line = result["packages"][0].clone();
        line["name"] = json!("@cortexkit/plugin-notes");
        line["version"] = json!("1.0.0");
        line["status"] = json!("added");
        line["parents"] = json!(["@cortexkit/plugin-linear"]);
        let members = line.as_object_mut().unwrap();
        members.remove("from_version");
        members.remove("bundled_skills");
        result["packages"].as_array_mut().unwrap().push(line);
        let mut notes = result["sections"][0]["facts"][0].clone();
        notes["package"] = json!("@cortexkit/plugin-notes");
        notes["version"] = json!("1.0.0");
        notes["update"] = serde_json::Value::Null;
        notes["needs"] = json!([]);
        notes["connector"]["name"] = json!("Notes");
        notes["connector"]["url"] = json!("https://notes.example.com/mcp");
        result["sections"][0]["facts"]
            .as_array_mut()
            .unwrap()
            .push(notes);
    });
    assert!(linear.assessment().blockers.is_empty());
    let shown = shapes(&linear, Operation::Update, Noun::Plugin);
    let cards: Vec<&String> = shown
        .iter()
        .filter(|one| one.starts_with("caption: Plugins") || one.starts_with("plugin: "))
        .collect();
    assert_eq!(cards.len(), 3, "{shown:?}");
    assert_eq!(cards[0], "caption: Plugins (Service Connections)");
    assert!(cards[1].starts_with("plugin: Linear ["), "{shown:?}");
    assert!(
        cards[2].starts_with("plugin: Notes (publisher) ["),
        "{shown:?}"
    );
}

/// The row a section shows for `need`, ending in `end`.
fn row_for(need: &crate::connect::Need, end: crate::connect::End) -> crate::connect::Row {
    crate::connect::Row {
        need: need.clone(),
        initial: "M".into(),
        name: "MCP server".into(),
        address: need.resource.clone(),
        line: None,
        end,
    }
}

/// Only when the vault has said every need is connected, and each is an
/// address a card's Address row shows, does that row say "Connected" in
/// place of the section; any need still to connect keeps the section whole.
#[test]
fn connected_needs_move_to_their_address_rows_only_when_every_one_is_connected() {
    use crate::connect::{End, review_needs};
    let linear = linear_update(|_| {});
    let blocks = blocks(&linear, Operation::Update, Noun::Plugin);
    let needs = review_needs(&linear.assessment().connections);
    assert_eq!(needs.len(), 1);
    let connected = [row_for(&needs[0], End::Connected)];
    assert_eq!(
        connected_on_cards(&blocks, linear.assessment(), &needs, &connected),
        Some(vec![LINEAR_ADDRESS])
    );
    // Still to sign in, or not yet answered: the section stands.
    let signing = [row_for(&needs[0], End::SignIn)];
    assert_eq!(
        connected_on_cards(&blocks, linear.assessment(), &needs, &signing),
        None
    );
    assert_eq!(
        connected_on_cards(&blocks, linear.assessment(), &needs, &[]),
        None
    );
    // A second need, not connected, keeps the section for both.
    let mut other = needs[0].clone();
    other.provider = "linear".into();
    other.resource = None;
    let both = [needs[0].clone(), other.clone()];
    let rows = [
        row_for(&needs[0], End::Connected),
        row_for(&other, End::SignIn),
    ];
    assert_eq!(
        connected_on_cards(&blocks, linear.assessment(), &both, &rows),
        None
    );
    // A connected need no Address row shows stays in the section too.
    let rows = [
        row_for(&needs[0], End::Connected),
        row_for(&other, End::Connected),
    ];
    assert_eq!(
        connected_on_cards(&blocks, linear.assessment(), &both, &rows),
        None
    );
}

#[test]
fn the_heading_counts_users_only_when_every_one_is_a_fonso() {
    let user = |kind| UseName {
        kind,
        id: "one".into(),
    };
    let fonso = || user(UserKind::Agent);
    assert_eq!(used_by_caption(&[], 0), "Used by");
    assert_eq!(used_by_caption(&[fonso()], 0), "Used by 1 Fonso");
    assert_eq!(used_by_caption(&[fonso(), fonso()], 0), "Used by 2 Fonsos");
    // Some the service left out may be projects or computers.
    assert_eq!(used_by_caption(&[fonso(), fonso()], 1), "Used by");
    assert_eq!(
        used_by_caption(&[fonso(), user(UserKind::Project)], 0),
        "Used by"
    );
}

/// A part goes by its title with its version behind it, and by its exact
/// name while the Catalog gives no title. A screen reader hears the exact
/// name in either case.
#[test]
fn a_part_goes_by_its_title_and_still_says_its_exact_name() {
    let titled = PartName::new("@cortexkit/skill-work-tool", "1.0.0", Some("Work tool"));
    assert_eq!(
        (titled.name.as_str(), titled.exact.as_deref()),
        ("Work tool", Some("@cortexkit/skill-work-tool"))
    );
    assert_eq!(
        titled.spoken(),
        "Work tool, @cortexkit/skill-work-tool, 1.0.0"
    );
    // Anyone can give a package any title, so another publisher is named
    // beside it.
    let theirs = PartName::new("@example/skill-work-tool", "1.0.0", Some("Work tool"));
    assert_eq!(theirs.name, "Work tool \u{b7} @example");
    for title in [None, Some("  ")] {
        let bare = PartName::new("@example/skill-work-tool", "1.0.0", title);
        assert_eq!(
            (bare.name.as_str(), bare.exact),
            ("@example/skill-work-tool", None)
        );
    }
}

/// "Used by" stands only while it says more than the list to tick does: it
/// goes when exactly the Fonsos it names were ticked at the opening, and
/// stays when one more uses the plugin, or a project does.
#[test]
fn who_uses_a_plugin_is_not_named_again_under_a_list_that_starts_with_them() {
    let update = |used: &[(&str, &str)], total: u64| {
        let (file, case) = ("plugin-picks-packages.json", "phone-two-updates-prepare");
        let mut json = answer(file, case);
        json["result"]["update"]["used_by"] = used
            .iter()
            .map(|(kind, id)| {
                json!({
                    "detach": "auto", "owner": "plexus", "package": "@example/skill-plugin-set",
                    "user": {"kind": kind, "id": id},
                })
            })
            .collect();
        json["result"]["update"]["used_by_total"] = json!(total);
        Reviewed::new(opened(file, case), &here(), decoded(&json))
    };
    let grace = ("agent", "agent_0000000000000002");
    let named = |reviewed: &Reviewed| {
        shapes(reviewed, Operation::Update, Noun::Skill)
            .iter()
            .any(|one| one.starts_with("used by:"))
    };
    let mut same = update(&[grace], 1);
    assert!(!named(&same));
    // Ticking another moves nothing on the page.
    assert!(same.toggle_pick("alfonsos", "agent_0000000000000001"));
    assert!(!named(&same));
    assert!(named(&update(&[grace], 2)), "one more is only counted");
    assert!(named(&update(
        &[grace, ("agent", "agent_0000000000000001")],
        2
    )));
    assert!(named(&update(&[grace, ("project", "p-1")], 2)));
    assert!(named(&update(&[], 0)), "nobody uses it");
}
