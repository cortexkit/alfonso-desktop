//! A plugin's permissions, action changes and access, as the review dialog
//! words them, from Service Connections' published plugin examples
//! (`fixtures/plugin-review-v2`), each set as the one plugin of a recorded
//! review (`fixtures/catalog-review-v2/sections.json`) and read through the
//! app's own decoder and rules.

use serde_json::{Value, json};

use super::super::super::tests::{answer, decoded, here, opened};
use super::super::{Block, blocks, meta_versions, updated_from};
use super::*;
use crate::panes::catalog::review::{Blocker, Difference, Noun, Operation, Reviewed, differences};

const FIRST_INSTALL: &str = fixture!("plugin-review-v2/scopes-first-install.json");
const WIDENED: &str = fixture!("plugin-review-v2/scopes-widened.json");
const NARROWED: &str = fixture!("plugin-review-v2/scopes-narrowed.json");
const DROPPED: &str = fixture!("plugin-review-v2/scopes-dropped.json");
const CONNECTOR_DROPPED: &str = fixture!("plugin-review-v2/scopes-connector-dropped.json");
const ACTION_REMOVED: &str = fixture!("plugin-review-v2/update-keeps-access.json");
const SLACK: &str = fixture!("plugin-review-v2/slack-first-install.json");
const REVIEWED_ZERO: &str = fixture!("plugin-review-v2/reviewed-zero.json");

/// The one plugin fact of the published example `sample`.
fn fact(sample: &str) -> Value {
    let raw: Value = serde_json::from_str(sample).unwrap();
    raw["result"]["facts"][0].clone()
}

/// The recorded plugin review set to review `fact`: the install of a plugin
/// whose server lists its tools when the fact has no update, the update to
/// a new address otherwise, moved to the fact's package and version, with
/// its sign-ins and, for an update, its version and archives. `edit` then
/// changes the answer, for a review that contradicts itself.
fn review_with(fact: Value, edit: impl FnOnce(&mut Value)) -> Reviewed {
    let package = fact["package"].as_str().unwrap().to_owned();
    let version = fact["version"].as_str().unwrap().to_owned();
    let from = fact["update"]["from_version"].as_str().map(str::to_owned);
    let case = if from.is_some() {
        "app-plugin-update-url"
    } else {
        "app-plugin-from-server"
    };
    let mut json = answer("sections.json", case);
    let mut opening = opened("sections.json", case);
    opening.package = package.clone();
    opening.version = version.clone();
    let result = &mut json["result"];
    let named = json!({"name": package, "version": version});
    result["change"] = match from {
        Some(_) => json!({ "update": named }),
        None => json!({ "add": named }),
    };
    result["subject"]["name"] = json!(package);
    result["subject"]["version"] = json!(version);
    let line = &mut result["packages"][0];
    line["name"] = json!(package);
    line["version"] = json!(version);
    if let Some(from) = &from {
        line["from_version"] = json!(from);
        let update = &mut result["update"];
        update["package"] = json!(package);
        let pair = &mut update["rows"][0];
        pair["package"] = json!(package);
        pair["from"]["version"] = json!(from);
        pair["to"]["version"] = json!(version);
    }
    let needs: Vec<Value> = fact["needs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|need| {
            let mut listed = json!({
                "connect_ref": "<connect-ref-1>",
                "consumer": "plexus",
                "package": package,
                "provider": need["provider"],
                "version": version,
            });
            if let Some(resource) = need.get("resource") {
                listed["resource"] = resource.clone();
            }
            listed
        })
        .collect();
    let members = result.as_object_mut().unwrap();
    if needs.is_empty() {
        members.remove("needs");
    } else {
        members.insert("needs".into(), json!(needs));
    }
    result["sections"][0]["facts"] = json!([fact]);
    edit(&mut json);
    Reviewed::new(opening, &here(), decoded(&json))
}

fn review_of(sample: &str) -> Reviewed {
    review_with(fact(sample), |_| {})
}

#[test]
fn mail_tool_first_install_and_access_change_replay() {
    for (sample, update) in [
        (
            fixture!("plugin-review-v3.1/email-tools-first-install.json"),
            false,
        ),
        (fixture!("plugin-review-v3.1/email-tools-update.json"), true),
    ] {
        let frame: Value = serde_json::from_str(sample).unwrap();
        assert_eq!(frame["result"]["ok"], true);
        let [one] = frame["result"]["facts"].as_array().unwrap().as_slice() else {
            panic!("expected one service fact")
        };
        assert_eq!(frame["result"]["needs"], one["needs"]);
        assert_eq!(one["package"], "@sample-labs/plugin-example-mail");
        assert_eq!(one["version"], "1.0.0");
        assert_eq!(one["choices"], json!([]));
        let checked = review_with(one.clone(), |wrapper| {
            let package = &mut wrapper["result"]["packages"][0];
            package["publisher"]["scope"] = json!("@sample-labs");
            package["publisher"]
                .as_object_mut()
                .unwrap()
                .remove("first_party");
        });
        let painted = view(&checked);
        assert_eq!(painted.title, "Example Mail");
        assert_eq!(
            painted.publisher(),
            "Publisher: @sample-labs (not CortexKit)"
        );
        assert_eq!(painted.card.needs.len(), 1);
        assert_eq!(
            painted.card.needs[0].resource.as_deref(),
            Some("https://mcp.example.com/mail")
        );
        assert!(
            painted
                .facts
                .iter()
                .any(|f| f.label == TOOLS && f.words == FROM_SERVER)
        );
        assert!(
            painted
                .facts
                .iter()
                .any(|f| f.label == ADDRESS && f.words == "https://mcp.example.com/mail")
        );
        let assessment = checked.assessment();
        if update {
            let change = painted.card.update.as_ref().unwrap();
            assert_eq!(change.from_version, "0.9.0");
            assert!(!change.keeps_access && change.rows.is_empty());
            assert_eq!(painted.card.access, Some(PluginAccess::Unchecked));
            assert_eq!(
                assessment.blockers,
                [Blocker::AccessUnchecked(painted.card.package.clone())]
            );
            assert!(!assessment.approvable());
            assert!(checked.approval().is_none());
            assert!(!unchecked_said(&checked).is_empty());
        } else {
            assert!(painted.card.update.is_none());
            assert!(assessment.approvable(), "{:?}", assessment.blockers);
            assert!(checked.approval().is_some());
        }
    }
}

fn operation(reviewed: &Reviewed) -> Operation {
    reviewed.opening().operation
}

#[test]
fn a_present_dependency_lists_skills_even_without_a_service_fact() {
    let seen = review_with(fact(FIRST_INSTALL), |reply| {
        let rows = reply["result"]["packages"].as_array_mut().unwrap();
        let mut present = rows[0].clone();
        present["name"] = json!("@cortexkit/plugin-notes");
        present["parents"] = json!([rows[0]["name"]]);
        present["status"] = json!("present");
        present["bundled_skills"] = json!([
            {"name":"a-b", "path":"skills/a-b/SKILL.md"},
            {"name":"a", "path":"skills/a/SKILL.md"}
        ]);
        rows.push(present);
    });
    let fleet = blocks(&seen, operation(&seen), Noun::Plugin);
    let [row] = fleet
        .iter()
        .filter_map(|block| match block {
            Block::Package(row) => Some(row),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one separate package row")
    };
    assert_eq!(
        row.package.as_ref().unwrap().package,
        "@cortexkit/plugin-notes"
    );
    assert_eq!(row.skills.as_ref().unwrap().words, "a-b\na");
    assert!(
        !view(&seen)
            .facts
            .iter()
            .any(|f| f.label == "Included skills")
    );
    use crate::panes::catalog::approval;
    let releases = approval::blocks(&seen, "Workshop");
    let skills: Vec<_> = releases
        .iter()
        .filter_map(|block| match block {
            approval::Block::Release(row) => Some((
                row.release.package.as_str(),
                row.skills.as_ref()?.words.as_str(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(skills, [("@cortexkit/plugin-notes", "a-b\na")]);
}

#[test]
fn a_change_of_bundled_skill_files_is_visible_even_at_the_same_release() {
    let before = review_of(FIRST_INSTALL);
    let now = review_with(fact(FIRST_INSTALL), |reply| {
        reply["result"]["packages"][0]["bundled_skills"] = json!([
            {"name":"a-b", "path":"skills/a-b/SKILL.md"},
            {"name":"a", "path":"skills/a/SKILL.md"}
        ]);
    });
    assert!(
        !view(&before)
            .facts
            .iter()
            .any(|f| f.label == "Included skills")
    );
    assert_eq!(
        view(&now)
            .facts
            .iter()
            .filter(|f| f.label == "Included skills")
            .map(|f| f.words.as_str())
            .collect::<Vec<_>>(),
        ["a-b\na"]
    );
    for (a, b) in [(&before, &now), (&now, &before)] {
        assert_eq!(
            differences(a.assessment(), b.assessment()),
            [Difference::Skills {
                package: now.opening().package.clone(),
                version: now.opening().version.clone()
            }]
        );
    }
}

#[test]
fn a_service_names_its_own_publisher_even_when_the_parent_is_cortexkit() {
    let official = review_of(FIRST_INSTALL);
    assert_eq!(
        view(&official).publisher(),
        "Publisher: @cortexkit (CortexKit)"
    );
    let outside = review_with(fact(FIRST_INSTALL), |reply| {
        let review = &mut reply["result"];
        let mut plugin = review["packages"][0].clone();
        plugin["publisher"]["scope"] = json!("@example");
        plugin["publisher"]
            .as_object_mut()
            .unwrap()
            .remove("first_party");
        plugin["parents"] = json!([review["subject"]["name"]]);
        let name = json!("@example/plugin-google-mail");
        plugin["name"] = name.clone();
        review["packages"].as_array_mut().unwrap().push(plugin);
        review["sections"][0]["facts"][0]["package"] = name.clone();
        review["needs"][0]["package"] = name;
    });
    let shown = view(&outside);
    assert_eq!(shown.title, view(&official).title);
    assert_eq!(shown.card.package, "@example/plugin-google-mail");
    assert_eq!(shown.publisher(), "Publisher: @example (not CortexKit)");
    assert_eq!(outside.assessment().outside.len(), 1);
    assert_eq!(outside.assessment().outside[0].scope, "@example");
    let unlisted = review_with(fact(FIRST_INSTALL), |reply| {
        reply["result"]["sections"][0]["facts"][0]["version"] = json!("9.9.9");
    });
    assert_eq!(view(&unlisted).publisher(), "Publisher unavailable");
    assert!(!unlisted.assessment().approvable());
}

/// The plugin's card of `reviewed`.
fn view(reviewed: &Reviewed) -> PluginView<'_> {
    blocks(reviewed, operation(reviewed), Noun::Plugin)
        .into_iter()
        .find_map(|block| match block {
            Block::Plugin(view) => Some(view),
            _ => None,
        })
        .expect("a plugin card")
}

/// What a plugin's card shows, line by line, in the order it is drawn: a
/// row's change, then its title (starred when strong) with the exact name
/// its tooltip gives in brackets, and the lines under it.
fn shown(view: &PluginView<'_>) -> Vec<String> {
    let mut lines = Vec::new();
    for group in &view.groups {
        lines.push(format!("caption: {}", group.caption));
        for row in &group.rows {
            lines.push(format!(
                "{}|{}{}{}|{}",
                row.change.map_or("", RowChange::words),
                if row.strong { "*" } else { "" },
                row.title,
                row.exact
                    .as_ref()
                    .map(|exact| format!(" [{exact}]"))
                    .unwrap_or_default(),
                row.lines.join(" / "),
            ));
        }
        lines.extend(group.note.iter().map(|note| format!("note: {note}")));
    }
    lines.extend(view.fonso_access.map(|access| format!("fonso: {access}")));
    lines.extend(view.caption.map(|caption| format!("caption: {caption}")));
    lines.push(format!("card: {}", view.title));
    for fact in &view.facts {
        lines.push(format!("{}: {}", fact.label, fact.words));
    }
    lines.extend(
        view.warnings
            .iter()
            .map(|warning| format!("warning: {warning}")),
    );
    lines
}

const READ_EMAIL: &str = "|*Read your email [https://www.googleapis.com/auth/gmail.readonly]|";
const METADATA: &str = "|mail.example/metadata|";
const ADDRESS_LINE: &str = "Address: https://gmailmcp.googleapis.com/mcp";
const TOOLS_LINE: &str = "Tools: The server supplies the list after you connect.";

fn with(change: &str, row: &str) -> String {
    format!("{change}{row}")
}

#[test]
fn a_first_install_lists_each_requested_permission_before_its_service() {
    let reviewed = review_of(FIRST_INSTALL);
    assert_eq!(
        shown(&view(&reviewed)),
        [
            "caption: Requested sign-in access",
            READ_EMAIL,
            METADATA,
            "note: Installing the plugin doesn\u{2019}t grant these permissions in your Google \
             account.",
            "caption: Service connection",
            "card: Google Mail",
            ADDRESS_LINE,
            TOOLS_LINE,
        ]
    );
    assert!(reviewed.assessment().blockers.is_empty());
    assert!(reviewed.approval().is_some());
}

#[test]
fn an_update_lists_new_then_removed_then_kept_permissions_once_each() {
    assert_eq!(
        shown(&view(&review_of(WIDENED))),
        [
            "caption: Changes to sign-in access".to_owned(),
            "New|*Manage your drafts and send email [https://www.googleapis.com/auth/gmail.compose]|"
                .to_owned(),
            with("Kept", READ_EMAIL),
            with("Kept", METADATA),
            "note: Updating the plugin doesn\u{2019}t grant the new permission in your Google \
             account."
                .to_owned(),
            format!("fonso: {FONSOS_NEED_ACCESS}"),
            "caption: Service connection".to_owned(),
            "card: Google Mail".to_owned(),
            ADDRESS_LINE.to_owned(),
            TOOLS_LINE.to_owned(),
        ]
    );
    let less = "note: The plugin requests less access. This update doesn\u{2019}t revoke \
                permissions in your Google account.";
    assert_eq!(
        shown(&view(&review_of(NARROWED)))[1..5],
        [
            with("Removed", METADATA),
            with("Kept", READ_EMAIL),
            less.to_owned(),
            format!("fonso: {FONSOS_KEEP_ACCESS}"),
        ],
        "narrowed"
    );
    assert_eq!(
        shown(&view(&review_of(DROPPED)))[1..5],
        [
            with("Removed", READ_EMAIL),
            with("Removed", METADATA),
            less.to_owned(),
            format!("fonso: {FONSOS_KEEP_ACCESS}"),
        ],
        "dropped"
    );
}

#[test]
fn a_removed_connection_shows_the_service_it_had_not_that_it_adds_none() {
    let reviewed = review_of(CONNECTOR_DROPPED);
    let view = view(&reviewed);
    assert_eq!(
        shown(&view),
        [
            "caption: Changes to sign-in access".to_owned(),
            with("Removed", READ_EMAIL),
            with("Removed", METADATA),
            "note: This version removes the connection. Your Google sign-in and its permissions \
             stay in place."
                .to_owned(),
            format!("fonso: {FONSOS_LOSE_ACCESS}"),
            "caption: Removed connection".to_owned(),
            "card: Google Mail".to_owned(),
            ADDRESS_LINE.to_owned(),
            "Sign-in: Google Workspace".to_owned(),
        ]
    );
    assert!(view.comparable, "an update compares its files");
}

#[test]
fn a_removed_action_shows_its_exact_name_and_what_it_could_do_before() {
    assert_eq!(
        shown(&view(&review_of(ACTION_REMOVED))),
        [
            "caption: Changes to plugin actions".to_owned(),
            "Removed|*update_issue_status|Changes things \u{b7} Doesn\u{2019}t ask first"
                .to_owned(),
            format!("fonso: {FONSOS_KEEP_ACCESS}"),
            "caption: Service connection".to_owned(),
            "card: Linear".to_owned(),
            "Address: https://mcp.linear.app/mcp".to_owned(),
            // Both counts, on the one Tools row.
            "Tools: Read: 2 \u{b7} Change: 2".to_owned(),
        ]
    );
    // A title and the kinds of target an action reached show when given.
    let mut titled = fact(ACTION_REMOVED);
    titled["update"]["rows"][0]["before"] = json!({
        "ask_first": true, "risk": "destructive", "targets": ["email", "web.host"],
        "title": "Close an issue",
    });
    assert_eq!(
        shown(&view(&review_with(titled, |_| {})))[1],
        "Removed|*Close an issue [update_issue_status]|Can delete or overwrite things \u{b7} \
         Asks first \u{b7} Reaches an email address \u{b7} Reaches a website"
    );
}

#[test]
fn slack_lists_all_its_permissions_in_order_under_its_own_account() {
    let reviewed = review_of(SLACK);
    let view = view(&reviewed);
    let [group] = view.groups.as_slice() else {
        panic!("one group: {:?}", view.groups);
    };
    let published: Vec<Value> = fact(SLACK)["connector"]["scopes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(published.len(), 34);
    assert_eq!(group.rows.len(), published.len());
    for (row, scope) in group.rows.iter().zip(&published) {
        assert_eq!(row.change, None);
        assert_eq!(Some(row.title.as_str()), scope["label"].as_str());
        assert!(row.lines.is_empty());
        assert_eq!(row.exact.as_deref(), scope["scope"].as_str());
    }
    assert_eq!(
        group.note.as_deref(),
        Some("Installing the plugin doesn\u{2019}t grant these permissions in your Slack account.")
    );
}

#[test]
fn a_permission_without_a_label_shows_its_exact_scope_alone() {
    let mut unlabelled = fact(FIRST_INSTALL);
    unlabelled["connector"]["scopes"][0]["label"] = json!("");
    unlabelled["connector"]["scopes"][1]["label"] = json!("   ");
    let shown = shown(&view(&review_with(unlabelled, |_| {})));
    assert_eq!(
        shown[1..3],
        [
            "|https://www.googleapis.com/auth/gmail.readonly|",
            "|mail.example/metadata|"
        ]
    );
}

#[test]
fn a_sign_in_the_review_cannot_name_speaks_of_your_account() {
    let mut other = fact(FIRST_INSTALL);
    other["needs"][0]["provider"] = json!("example-mail");
    assert_eq!(
        view(&review_with(other, |_| {})).groups[0].note.as_deref(),
        Some("Installing the plugin doesn\u{2019}t grant these permissions in your account.")
    );
    let mut gone = fact(CONNECTOR_DROPPED);
    gone["update"]["rows"][1]["before"]["provider"] = json!("example-mail");
    let shown = shown(&view(&review_with(gone, |_| {})));
    assert!(
        shown.contains(
            &"note: This version removes the connection. Your sign-in and its permissions stay \
              in place."
                .to_owned()
        ),
        "{shown:?}"
    );
    assert!(
        shown.contains(&"Sign-in: example-mail".to_owned()),
        "{shown:?}"
    );
}

#[test]
fn contradictory_records_stay_shown_and_hold_the_review() {
    // The plugin's fact moves from another version than its own row: the
    // change shows as given, and the review says it couldn't be checked.
    let reviewed = review_with(fact(WIDENED), |json| {
        json["result"]["packages"][0]["from_version"] = json!("0.9.0");
        json["result"]["update"]["rows"][0]["from"]["version"] = json!("0.9.0");
    });
    let shown_view = view(&reviewed);
    assert_eq!(shown_view.groups[0].rows.len(), 3);
    assert_eq!(unchecked_said(&reviewed), ["callout"]);
    assert!(
        reviewed
            .assessment()
            .blockers
            .contains(&Blocker::AccessUnchecked(
                "@cortexkit/plugin-google-mail".into()
            ))
    );
    // Keeping access while removing the connection: the removal decides
    // what Fonsos keep.
    let mut kept = fact(CONNECTOR_DROPPED);
    kept["update"]["keeps_access"] = json!(true);
    let reviewed = review_with(kept, |_| {});
    assert_eq!(view(&reviewed).fonso_access, Some(FONSOS_LOSE_ACCESS));
    // Adding an action is now a known change: a claim that the plugin
    // keeps access despite the addition must fail before presentation.
    let mut unknown = fact(NARROWED);
    unknown["update"]["rows"] = json!([{"change": "added", "label": "close_issue",
        "after": {"ask_first": true, "risk": "write", "targets": []}}]);
    let conflicting =
        serde_json::from_value::<crate::wire::projects::review::Fact>(unknown.clone());
    assert!(
        conflicting
            .unwrap_err()
            .to_string()
            .contains("a new or changed action cannot keep access")
    );
    // An unfamiliar risk still leaves the other groups visible and the
    // review blocked, rather than silently granting the new action.
    unknown["update"]["rows"][0]["after"]["risk"] = json!("future");
    let reviewed = review_with(unknown, |_| {});
    let unknown_view = view(&reviewed);
    assert_eq!(unknown_view.groups.len(), 1);
    assert_eq!(unchecked_said(&reviewed), ["callout"]);
}

/// Where a review says its access couldn't be checked: in its warnings
/// over everything, on a card, or both.
fn unchecked_said(reviewed: &Reviewed) -> Vec<&'static str> {
    blocks_of(reviewed)
        .iter()
        .filter_map(|block| match block {
            Block::Callout(callout) if callout.label == ACCESS_UNCHECKED => Some("callout"),
            Block::Plugin(view) if view.warnings.iter().any(|one| one == ACCESS_UNCHECKED) => {
                Some("card")
            }
            _ => None,
        })
        .collect()
}

/// A review of one plugin that shows its permissions or actions names both
/// versions in its heading as every update does, says no summary that only
/// names its service, and says at most once, over everything, that its
/// access couldn't be checked.
#[test]
fn a_lone_plugins_review_names_its_versions_once_and_warns_once() {
    for sample in [
        WIDENED,
        NARROWED,
        DROPPED,
        CONNECTOR_DROPPED,
        ACTION_REMOVED,
    ] {
        let fact = fact(sample);
        let from = fact["update"]["from_version"].as_str().unwrap().to_owned();
        let version = fact["version"].as_str().unwrap().to_owned();
        let service = fact["connector"]["name"]
            .as_str()
            .or_else(|| fact["update"]["rows"][0]["before"]["name"].as_str())
            .unwrap()
            .to_owned();
        let reviewed = review_with(fact, |json| {
            json["result"]["packages"][0]["summary"] =
                json!(format!("{service} service connection"));
        });
        assert_eq!(updated_from(&reviewed), Some(from.as_str()), "{service}");
        assert_eq!(
            meta_versions(&version, updated_from(&reviewed)),
            format!("{from} \u{2192} {version}"),
            "{service}"
        );
        let leads: Vec<String> = blocks_of(&reviewed)
            .iter()
            .filter_map(|block| match block {
                Block::Lead(words) => Some(words.clone()),
                _ => None,
            })
            .collect();
        assert!(leads.is_empty(), "{service}: {leads:?}");
        assert!(unchecked_said(&reviewed).is_empty(), "{service}");
        assert!(reviewed.approval().is_some(), "{service}");
    }
    // An install names its one version only.
    assert_eq!(updated_from(&review_of(FIRST_INSTALL)), None);
    // A summary that says more than the service's name stays.
    let reviewed = review_with(fact(NARROWED), |json| {
        json["result"]["packages"][0]["summary"] = json!("Reads and files your mail");
    });
    assert!(
        blocks_of(&reviewed)
            .iter()
            .any(|block| *block == Block::Lead("Reads and files your mail".into()))
    );
    // A plugin with nothing more to show is installed at its one version.
    assert_eq!(updated_from(&review_of(REVIEWED_ZERO)), None);
}

/// The same update brought in beside another plugin is a mixed review: its
/// heading still names both versions, no line under it says the version it
/// moves from again, and its card keeps every warning.
#[test]
fn a_mixed_review_keeps_its_heading_lines_and_every_card_warning() {
    let other = fact(REVIEWED_ZERO);
    // A widening cannot preserve existing access. Keep the warning on
    // this specific plugin as well as over the whole mixed review.
    let mut conflicting = fact(WIDENED);
    conflicting["update"]["keeps_access"] = json!(true);
    let reviewed = review_with(conflicting, move |json| {
        let result = &mut json["result"];
        let mut line = result["packages"][0].clone();
        line["name"] = other["package"].clone();
        line["version"] = other["version"].clone();
        line["status"] = json!("added");
        line["parents"] = json!(["@cortexkit/plugin-google-mail"]);
        line.as_object_mut().unwrap().remove("from_version");
        result["packages"].as_array_mut().unwrap().push(line);
        result["sections"][0]["facts"]
            .as_array_mut()
            .unwrap()
            .push(other);
    });
    assert_eq!(updated_from(&reviewed), Some("1.0.0"));
    assert!(
        !blocks_of(&reviewed).iter().any(
            |block| matches!(block, Block::Lead(words) if words.starts_with("Updates version"))
        )
    );
    assert_eq!(unchecked_said(&reviewed), ["callout", "card"]);
}

/// A plugin with nothing more to show stands under the module's caption
/// beside other cards. As the review's only card it is the plugin the
/// heading names, so the caption is left out; its title stays, as the
/// review gives no title of its own to repeat.
#[test]
fn a_plugin_with_nothing_more_to_show_keeps_the_modules_caption_beside_other_cards() {
    let reviewed = review_of(REVIEWED_ZERO);
    let alone = blocks_of(&reviewed);
    assert!(
        !alone.iter().any(|block| matches!(block, Block::Caption(_))),
        "{alone:?}"
    );
    let Some(Block::Plugin(view)) = alone.iter().find(|block| matches!(block, Block::Plugin(_)))
    else {
        panic!("no plugin card");
    };
    assert!(view.groups.is_empty() && view.fonso_access.is_none() && view.caption.is_none());
    assert!(view.show_title && !view.show_publisher);
    // Beside another plugin's card, the module's caption stands over both,
    // and only the other package's card names its publisher.
    let mut other = fact(REVIEWED_ZERO);
    other["package"] = json!("@cortexkit/plugin-other");
    let mixed = review_with(fact(REVIEWED_ZERO), move |json| {
        let result = &mut json["result"];
        let mut line = result["packages"][0].clone();
        line["name"] = other["package"].clone();
        line["status"] = json!("added");
        line["parents"] = json!([result["packages"][0]["name"]]);
        line.as_object_mut().unwrap().remove("from_version");
        result["packages"].as_array_mut().unwrap().push(line);
        result["sections"][0]["facts"]
            .as_array_mut()
            .unwrap()
            .push(other);
    });
    let blocks = blocks_of(&mixed);
    let at = blocks
        .iter()
        .position(|block| matches!(block, Block::Plugin(_)))
        .unwrap();
    assert_eq!(
        blocks[at - 1],
        Block::Caption("Plugins (Service Connections)".into())
    );
    let named: Vec<(&str, bool, bool)> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Plugin(view) => Some((
                view.card.package.as_str(),
                view.show_title,
                view.show_publisher,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        named,
        [
            (mixed.opening().package.as_str(), true, false),
            ("@cortexkit/plugin-other", true, true),
        ]
    );
    // A plugin with permissions stands under its own captions only.
    let scoped = review_of(FIRST_INSTALL);
    assert!(
        !blocks_of(&scoped)
            .iter()
            .any(|block| matches!(block, Block::Caption(_)))
    );
}

fn blocks_of(reviewed: &Reviewed) -> Vec<Block<'_>> {
    blocks(reviewed, operation(reviewed), Noun::Plugin)
}

#[test]
fn only_a_signed_in_need_of_a_widened_plugin_may_still_need_to_allow() {
    let widened = review_of(WIDENED);
    let needs = crate::connect::review_needs(&widened.assessment().connections);
    assert_eq!(
        still_to_allow(widened.assessment(), &needs[0]).as_deref(),
        Some("You may still need to allow the new permission.")
    );
    let other = crate::connect::Need {
        provider: "slack".into(),
        ..needs[0].clone()
    };
    assert_eq!(still_to_allow(widened.assessment(), &other), None);
    for sample in [FIRST_INSTALL, NARROWED, DROPPED] {
        let reviewed = review_of(sample);
        let needs = crate::connect::review_needs(&reviewed.assessment().connections);
        assert_eq!(still_to_allow(reviewed.assessment(), &needs[0]), None);
    }
}

/// A Google Workspace need of a plugin whose update adds permissions
/// offers the saved Google Workspace accounts and the new permissions,
/// each once; one whose update adds none, another service's, and one whose
/// list isn't read or holds no such account offer nothing.
#[test]
fn a_widened_workspace_need_offers_its_saved_accounts_and_new_permissions() {
    use crate::panes::catalog::review::rescope::{self, tests::saved, tests::vault};

    let listed = vault(vec![
        saved(
            "oauth:google-workspace",
            "google-workspace",
            Some("ada@example.com"),
            None,
        ),
        saved("oauth:notion", "notion", Some("ada@example.com"), None),
        saved(
            "oauth:google-workspace:work",
            "google-workspace",
            Some("ada@work.example"),
            None,
        ),
    ]);
    let widened = review_of(WIDENED);
    let needs = crate::connect::review_needs(&widened.assessment().connections);
    let offer = rescope::offer(widened.assessment(), &needs[0], &listed).expect("an offer");
    assert_eq!(
        offer.scope_names(),
        ["https://www.googleapis.com/auth/gmail.compose"]
    );
    assert_eq!(
        offer.scopes[0].label.as_deref(),
        Some("Manage your drafts and send email")
    );
    let ids: Vec<&str> = offer
        .accounts
        .iter()
        .map(|account| account.id.as_str())
        .collect();
    assert_eq!(
        ids,
        ["oauth:google-workspace", "oauth:google-workspace:work"]
    );

    for sample in [FIRST_INSTALL, NARROWED, DROPPED] {
        let reviewed = review_of(sample);
        let needs = crate::connect::review_needs(&reviewed.assessment().connections);
        assert_eq!(
            rescope::offer(reviewed.assessment(), &needs[0], &listed),
            None
        );
    }
    let unread = crate::sign_ins::state::State::default();
    assert_eq!(
        rescope::offer(widened.assessment(), &needs[0], &unread),
        None
    );
    let none = vault(vec![saved("oauth:notion", "notion", None, None)]);
    assert_eq!(rescope::offer(widened.assessment(), &needs[0], &none), None);

    // The same plugin signing in to Notion offers nothing.
    let mut notion = fact(WIDENED);
    notion["needs"] = json!([{"provider": "notion"}]);
    let reviewed = review_with(notion, |_| {});
    let needs = crate::connect::review_needs(&reviewed.assessment().connections);
    assert_eq!(needs[0].provider, "notion");
    assert_eq!(
        rescope::offer(reviewed.assessment(), &needs[0], &listed),
        None
    );

    // Slack's accounts are offered the same way.
    let mut slack = fact(WIDENED);
    slack["needs"] = json!([{"provider": "slack"}]);
    let reviewed = review_with(slack, |_| {});
    let needs = crate::connect::review_needs(&reviewed.assessment().connections);
    let slack_listed = vault(vec![saved("oauth:slack", "slack", Some("ada"), None)]);
    let offer = rescope::offer(reviewed.assessment(), &needs[0], &slack_listed).expect("an offer");
    assert_eq!(offer.accounts.len(), 1);
}

/// A replacement review of the same plugin version whose update removes a
/// different permission, or a different action, or moves from another
/// version, says its permissions changed, though what approval checks of
/// it reads the same.
#[test]
fn a_replacement_that_changes_what_an_update_removes_is_a_difference() {
    let package = "@cortexkit/plugin-google-mail".to_owned();
    let narrowed = review_of(NARROWED);
    let mut other = fact(NARROWED);
    other["update"]["removed_scopes"][0]["scope"] = json!("mail.example/labels");
    let replaced = review_with(other, |_| {});
    assert_eq!(
        narrowed.assessment().plugins().next().unwrap().access,
        replaced.assessment().plugins().next().unwrap().access
    );
    assert_eq!(
        differences(narrowed.assessment(), replaced.assessment()),
        [Difference::Access {
            package: package.clone(),
            version: "2.0.0".into(),
        }]
    );
    let removed = review_of(ACTION_REMOVED);
    let mut other = fact(ACTION_REMOVED);
    other["update"]["rows"][0]["label"] = json!("close_issue");
    let replaced = review_with(other, |_| {});
    assert_eq!(
        differences(removed.assessment(), replaced.assessment()),
        [Difference::Access {
            package: "@cortexkit/plugin-linear".into(),
            version: "1.1.0".into(),
        }]
    );
    assert!(differences(narrowed.assessment(), narrowed.assessment()).is_empty());
    // The same update, replaced by one from another installed version.
    let mut moved = fact(NARROWED);
    moved["update"]["from_version"] = json!("1.5.0");
    let replaced = review_with(moved, |_| {});
    let found = differences(narrowed.assessment(), replaced.assessment());
    assert!(
        found.contains(&Difference::Access {
            package,
            version: "2.0.0".into(),
        }),
        "{found:?}"
    );
}

const SIGN_IN_CHANGED: &str = fixture!("plugin-review-v2/update-sign-in-changed.json");
const SIGN_IN_ADDED: &str = fixture!("plugin-review-v2/update-sign-in-added.json");
const CONNECTOR_ADDED: &str = fixture!("plugin-review-v2/update-connector-added.json");
const TOOLS_CHANGED: &str = fixture!("plugin-review-v2/update-tools-changed.json");
const LINEAR: &str = "Address: https://mcp.linear.app/mcp";
const BOUND: &str = "mcp\nhttps://mcp.linear.app/mcp";

/// A sign-in an update replaces stands beside the address with both named,
/// as a moved address is; an added sign-in or connection is named as a
/// removed one is. Each is a change the review checked, so it can be
/// approved.
#[test]
fn a_new_or_replaced_sign_in_or_connection_shows_on_its_card_and_can_be_approved() {
    let cases: [(&str, Vec<String>); 3] = [
        (
            SIGN_IN_CHANGED,
            vec![
                "card: Linear".into(),
                LINEAR.into(),
                "Sign-in before: linear".into(),
                format!("Sign-in after: {BOUND}"),
                "Read tools: 2".into(),
                "Write tools: 3".into(),
            ],
        ),
        (
            SIGN_IN_ADDED,
            vec![
                "card: Linear".into(),
                LINEAR.into(),
                "Read tools: 2".into(),
                "Write tools: 3".into(),
                "New sign-in: linear".into(),
            ],
        ),
        (
            CONNECTOR_ADDED,
            vec![
                format!("fonso: {FONSOS_NEED_ACCESS}"),
                format!("caption: {NEW_CONNECTION}"),
                "card: Linear".into(),
                LINEAR.into(),
                TOOLS_LINE.into(),
                format!("Sign-in: {BOUND}"),
            ],
        ),
    ];
    for (sample, expected) in cases {
        let reviewed = review_of(sample);
        assert_eq!(shown(&view(&reviewed)), expected);
        let assessment = reviewed.assessment();
        assert!(
            assessment.approvable(),
            "{expected:?}: {:?}",
            assessment.blockers
        );
        assert!(unchecked_said(&reviewed).is_empty());
    }
}

/// The installer's update of Linear from its `/sse` address to `/mcp`
/// moves the address and the sign-in bound to it together: both pairs show,
/// the address's warning stands over the review, and it can be approved.
#[test]
fn an_address_moved_with_its_sign_in_names_both_pairs() {
    let mut moved = fact(SIGN_IN_CHANGED);
    let url = json!({"label": "url", "change": "changed",
        "before": "https://mcp.linear.app/sse", "after": "https://mcp.linear.app/mcp"});
    let mut sign_in = moved["update"]["rows"][0].clone();
    sign_in["before"] = json!({"provider": "mcp", "resource": "https://mcp.linear.app/sse"});
    moved["update"]["rows"] = json!([url, sign_in]);
    let reviewed = review_with(moved, |_| {});
    assert_eq!(
        shown(&view(&reviewed)),
        [
            "card: Linear".to_owned(),
            "Before: https://mcp.linear.app/sse".to_owned(),
            "After: https://mcp.linear.app/mcp".to_owned(),
            "Sign-in before: mcp\nhttps://mcp.linear.app/sse".to_owned(),
            format!("Sign-in after: {BOUND}"),
            "Read tools: 2".to_owned(),
            "Write tools: 3".to_owned(),
        ]
    );
    assert!(blocks_of(&reviewed).iter().any(
        |block| matches!(block, Block::Callout(callout) if callout.label == super::super::ADDRESS_CHANGES)
    ));
    assert!(
        reviewed.assessment().approvable(),
        "{:?}",
        reviewed.assessment().blockers
    );
    // A sign-in replaced alone moves no address, so nothing warns of one.
    assert!(!blocks_of(&review_of(SIGN_IN_CHANGED)).iter().any(
        |block| matches!(block, Block::Callout(callout) if callout.label == super::super::ADDRESS_CHANGES)
    ));
}

/// Where the tools come from has no words of its own yet: the update shows
/// the actions it removes and the card's source of tools, and stays held
/// with the warning that its access couldn't be checked.
#[test]
fn a_change_in_where_the_tools_come_from_holds_the_review() {
    let reviewed = review_of(TOOLS_CHANGED);
    let shown = shown(&view(&reviewed));
    assert_eq!(shown[0], "caption: Changes to plugin actions");
    assert_eq!(shown.len(), 11, "{shown:?}");
    assert!(shown.contains(&TOOLS_LINE.to_owned()), "{shown:?}");
    assert_eq!(unchecked_said(&reviewed), ["callout"]);
    assert!(!reviewed.assessment().approvable());
}

/// Service Connections' answer for Linear with no update, read as the first
/// install it describes: its card names the server, and the review lists
/// the MCP sign-in bound to that address to connect.
#[test]
fn linears_first_install_needs_its_mcp_sign_in() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-consumer-replaces-v1/null-update.json")).unwrap();
    let reply: Value =
        serde_json::from_str(rows[0]["consumer_reply_bytes"].as_str().unwrap()).unwrap();
    let reviewed = review_with(reply["result"]["facts"][0].clone(), |_| {});
    assert_eq!(
        shown(&view(&reviewed)),
        ["card: Linear", LINEAR, TOOLS_LINE]
    );
    let needs = crate::connect::review_needs(&reviewed.assessment().connections);
    let [need] = needs.as_slice() else {
        panic!("expected one sign-in, got {needs:?}");
    };
    assert_eq!(
        (need.provider.as_str(), need.resource.as_deref()),
        ("mcp", Some("https://mcp.linear.app/mcp"))
    );
    assert!(
        reviewed.assessment().approvable(),
        "{:?}",
        reviewed.assessment().blockers
    );
}

const ACTION_ROWS: &str = fixture!("plugin-review-v2/update-action-rows.json");
const ACTION_ROWS_KEPT: &str = fixture!("plugin-review-v2/update-action-rows-keeps-access.json");

#[test]
fn the_review_notes_effective_open_approvals_once_below_actions_that_ask() {
    let asking = review_of(ACTION_ROWS);
    let not_asking = review_of(ACTION_ROWS_KEPT);
    let note =
        Some("Your settings let most changes run without asking. Deleting and email still ask.");
    for (sample, setting, version, expected) in [
        (&asking, Some("allow"), Some("0.1.20"), note),
        (&asking, Some("allow"), Some("0.1.21"), note),
        (&asking, Some("ask_first"), Some("0.1.20"), None),
        (&asking, Some("unexpected"), Some("0.1.20"), None),
        (&asking, None, Some("0.1.20"), None),
        (&asking, Some("allow"), Some("0.1.19"), None),
        (&asking, Some("allow"), Some("0.1.20-rc.1"), None),
        (&asking, Some("allow"), None, None),
        (&not_asking, Some("allow"), Some("0.1.20"), None),
    ] {
        let mut plugins = [view(&not_asking), view(sample), view(sample)];
        let original = plugins.clone();
        note_open_approvals(plugins.iter_mut(), setting, version);
        assert_eq!(plugins[0], original[0]);
        assert_eq!(plugins[2], original[2]);
        let action_group = plugins[1]
            .groups
            .iter_mut()
            .find(|group| group.caption == "Changes to plugin actions")
            .unwrap();
        assert_eq!(
            action_group.note.take().as_deref(),
            expected,
            "{setting:?}, {version:?}"
        );
        assert_eq!(plugins[1], original[1]);
    }
}

mod disclosure;
mod google_slack;

/// Each action an update adds, changes or removes stands on its own row in
/// the service's order: what the update does to it, its title with the exact
/// name behind it, and what it could do before and can do after. Shown in full, the
/// update can be approved, also when removing actions keeps the Fonsos'
/// permission to use the plugin.
#[test]
fn every_action_an_update_adds_changes_or_removes_is_shown_and_can_be_approved() {
    let read = "Only reads \u{b7} Doesn\u{2019}t ask first";
    let cases: [(&str, Vec<String>); 2] = [
        (
            ACTION_ROWS,
            vec![
                "caption: Changes to plugin actions".into(),
                format!("Removed|*Read an issue [get_issue]|{read}"),
                format!(
                    "Changed|*Send issue searches [search_issues]|Before: {read} / After: Changes \
                     things \u{b7} Asks first \u{b7} Reaches a website"
                ),
                "New|*Send mail [send_email]|Can delete or overwrite things \u{b7} Asks first \u{b7} \
                 Reaches an email address"
                    .into(),
                format!("fonso: {FONSOS_NEED_ACCESS}"),
                "caption: Service connection".into(),
                "card: Linear".into(),
                LINEAR.into(),
                "Tools: Read: 0 \u{b7} Change: 5".into(),
            ],
        ),
        (
            ACTION_ROWS_KEPT,
            vec![
                "caption: Changes to plugin actions".into(),
                format!("Removed|*Read an issue [get_issue]|{read}"),
                format!("fonso: {FONSOS_KEEP_ACCESS}"),
                "caption: Service connection".into(),
                "card: Linear".into(),
                LINEAR.into(),
                "Tools: Read: 1 \u{b7} Change: 3".into(),
            ],
        ),
    ];
    for (sample, expected) in cases {
        let reviewed = review_of(sample);
        assert_eq!(shown(&view(&reviewed)), expected);
        assert!(
            reviewed.assessment().approvable(),
            "{expected:?}: {:?}",
            reviewed.assessment().blockers
        );
        assert!(unchecked_said(&reviewed).is_empty());
    }
}
