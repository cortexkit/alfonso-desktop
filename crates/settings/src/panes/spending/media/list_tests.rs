//! The Generated media section: rules in the saved order with staged
//! changes in place and new ones last, balances only under the saved rule
//! they count for, and controls that follow the status and the accepted
//! settings each on its own.

use serde_json::{Value, json};

use super::list::{
    CHECK_NOT_OFFERED, REMOVING, Section, Settings, Slot, State, StatusMedia, UNDO, UNSAVED,
    section,
};
use super::record::{Record, RuleChange};
use super::test_data::{self, People, WITH_START, WITHOUT_START};
use super::{ASK_DEFAULT, Bar, Covers, MediaKind, RuleTarget, UNFAMILIAR};
use crate::panes::spending::base::{BASE_UNREAD, READING_BASE};
use crate::panes::spending::{CANNOT_SAVE, LIST_UNREAD};
use crate::wire::settings::{Schema, ShowPair};
use crate::wire::spend_limits::{Listed, MediaRule};

fn rules() -> Value {
    test_data::published_rules(WITH_START)
}

fn listed(items: Vec<MediaRule>) -> Listed<MediaRule> {
    Listed { items, dropped: 0 }
}

fn reported() -> Listed<MediaRule> {
    listed(test_data::status_rules(WITH_START, "status.reply.json"))
}

fn pair(media: Value) -> ShowPair {
    test_data::pair(1, &test_data::with_media(Some(media)))
}

fn shown(status: StatusMedia<'_>, settings: Settings<'_>) -> Section {
    let people = People::sample();
    section(status, settings, &people.roster())
}

fn read<'a>(pair: &'a ShowPair, schema: &'a Schema, record: Option<&'a Record>) -> Settings<'a> {
    Settings::Read {
        pair,
        schema: Some(schema),
        record,
    }
}

fn row<'a>(section: &'a Section, id: &str) -> &'a super::list::Row {
    section.rows.iter().find(|row| row.id == id).unwrap()
}

#[test]
fn a_reached_media_limit_is_not_evidence_of_a_running_job() {
    let section = shown(
        StatusMedia::Read(&reported()),
        read(&pair(rules()), &test_data::tagged_schema(), None),
    );
    let mut rule = row(&section, "agent-videos").clone();
    for held in [0, 100_000_000] {
        let balance = rule.balance.as_mut().unwrap();
        balance.reached = true;
        balance.part = 1.;
        balance.left = "$0 left".into();
        balance.counted.priced_nanos = balance.limit_nanos - held;
        balance.counted.held_nanos = held;
        balance.counted.estimated_nanos = 0;
        balance.counted.spent_nanos = balance.limit_nanos;
        balance.counted.remaining_nanos = 0;
        let facts = super::view::facts(&rule, Some("UTC"), "UTC").unwrap();
        assert_eq!(
            facts.notes.contains(&super::view::IN_PROGRESS),
            held > 0,
            "{facts:?}"
        );
    }
}

#[test]
fn saved_rules_list_in_settings_order_with_the_balances_counted_for_them() {
    let pair = pair(rules());
    let schema = test_data::tagged_schema();
    let status = reported();
    let section = shown(StatusMedia::Read(&status), read(&pair, &schema, None));
    let ids: Vec<&str> = section.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "agent-videos",
            "project-media",
            "workspace-images",
            "speech",
            "transcription",
            "music"
        ]
    );
    let videos = row(&section, "agent-videos");
    assert_eq!(videos.title, "CMO \u{b7} Video");
    assert_eq!(videos.terms, "One-off $2");
    assert_eq!(videos.balance.as_ref().unwrap().left, "$0.32 left");
    let project = row(&section, "project-media");
    assert_eq!(
        project.title,
        "Launch \u{b7} Project \u{b7} All generated media"
    );
    assert_eq!(project.terms, "$3 a month");
    assert_eq!(project.balance.as_ref().unwrap().left, "$1.32 left");
    assert_eq!(row(&section, "workspace-images").terms, "$6 a day");
    let speech = row(&section, "speech");
    assert_eq!(speech.terms, "Ask every time");
    assert!(speech.balance.is_none() && !speech.unavailable);
    assert!(section.rows.iter().all(|row| row.state == State::Saved));
    assert!(
        section
            .rows
            .iter()
            .all(|row| row.slot == Slot::Edit(Ok(())))
    );
    let default_row = section.default_row.as_ref().unwrap();
    assert_eq!(default_row.title, "Everyone \u{b7} All generated media");
    assert_eq!(default_row.terms, ASK_DEFAULT);
    assert_eq!((section.add, section.check), (Ok(()), Ok(())));
    assert!(!section.incomplete);
}

#[test]
fn staged_rules_stay_in_place_new_ones_last_and_none_shows_a_balance() {
    let rules = rules();
    let pair = pair(rules.clone());
    let schema = test_data::tagged_schema();
    let mut project = rules[1].clone();
    project["mode"]["limit"] = json!(4);
    let record = Record::new(vec![
        RuleChange {
            id: "desktop-new".into(),
            target: RuleTarget::Alfonso("other-agent".into()),
            covers: Covers::Only(MediaKind::Image),
            after: Some(json!({"id": "desktop-new", "kind": "image", "mode": "ask",
                "scope": {"alfonso": "other-agent"}})),
        },
        RuleChange {
            id: "project-media".into(),
            target: RuleTarget::Project("example-project".into()),
            covers: Covers::AllMedia,
            after: Some(project),
        },
        RuleChange {
            id: "agent-videos".into(),
            target: RuleTarget::Alfonso("example-agent".into()),
            covers: Covers::Only(MediaKind::Video),
            after: None,
        },
    ]);
    let status = reported();
    let section = shown(
        StatusMedia::Read(&status),
        read(&pair, &schema, Some(&record)),
    );
    let states: Vec<(&str, State)> = section
        .rows
        .iter()
        .map(|row| (row.id.as_str(), row.state))
        .collect();
    assert_eq!(
        states,
        [
            ("agent-videos", State::Removing),
            ("project-media", State::Changed),
            ("workspace-images", State::Saved),
            ("speech", State::Saved),
            ("transcription", State::Saved),
            ("music", State::Saved),
            ("desktop-new", State::Added),
        ]
    );
    let removing = row(&section, "agent-videos");
    assert_eq!(removing.slot, Slot::Undo(Ok(())));
    assert_eq!(removing.mark(), Some(REMOVING));
    assert_eq!(removing.slot.label(), UNDO);
    assert_eq!(
        removing.terms, "One-off $2",
        "the saved rule, as it is in force"
    );
    let changed = row(&section, "project-media");
    assert_eq!(changed.terms, "$4 a month");
    assert!(
        changed.balance.is_none(),
        "no balance under a changed limit"
    );
    assert!(!changed.unavailable);
    let added = row(&section, "desktop-new");
    assert_eq!(added.title, "Writer \u{b7} Images");
    assert_eq!(added.mark(), Some(UNSAVED));
    assert_eq!(changed.mark(), Some(UNSAVED));
    assert_eq!(row(&section, "music").mark(), None);
    assert!(added.balance.is_none());
}

#[test]
fn each_status_shape_and_settings_state_decides_its_own_part() {
    let pair = pair(rules());
    let schema = test_data::tagged_schema();
    let status = reported();
    let mut without_node = test_data::declared();
    without_node["properties"]["spend_limits"]["properties"]
        .as_object_mut()
        .unwrap()
        .shift_remove("media");
    let older_schema = test_data::schema_of(without_node, "sha256:no-media");
    // Read in turn, as the status and the settings change.
    for (what, status, settings) in [
        (
            "both read",
            StatusMedia::Read(&status),
            read(&pair, &schema, None),
        ),
        (
            "status leaves media out",
            StatusMedia::Absent,
            read(&pair, &schema, None),
        ),
        (
            "media unreadable",
            StatusMedia::Failed,
            read(&pair, &schema, None),
        ),
        (
            "settings unread",
            StatusMedia::Read(&status),
            Settings::Unread,
        ),
        (
            "settings reading",
            StatusMedia::Read(&status),
            Settings::Reading,
        ),
        (
            "schema without the list",
            StatusMedia::Read(&status),
            read(&pair, &older_schema, None),
        ),
        ("neither", StatusMedia::Absent, Settings::Unread),
    ] {
        let section = shown(status, settings);
        let from_settings =
            matches!(settings, Settings::Read { schema: Some(s), .. } if super::supported(s));
        match status {
            StatusMedia::Read(_) => {
                assert!(section.default_row.is_some(), "{what}");
                assert_eq!(section.check, Ok(()), "{what}");
                assert_eq!(section.rows.len(), 6, "{what}");
            }
            StatusMedia::Absent => {
                assert!(section.default_row.is_none(), "{what}: no default row");
                assert_eq!(section.check, Err(CHECK_NOT_OFFERED), "{what}");
                assert!(
                    section.rows.iter().all(|row| row.balance.is_none()),
                    "{what}"
                );
            }
            StatusMedia::Failed => {
                assert_eq!(section.notice, Some(LIST_UNREAD), "{what}");
                assert_eq!(section.check, Err(LIST_UNREAD), "{what}");
                assert!(
                    section.rows.iter().all(|row| row.balance.is_none()),
                    "{what}"
                );
            }
            StatusMedia::Reading => unreachable!(),
        }
        if from_settings {
            assert_eq!(section.add, Ok(()), "{what}");
            assert_eq!(section.rows.len(), 6, "{what}: listed from the settings");
            assert!(
                section
                    .rows
                    .iter()
                    .filter(|row| row.terms != "Ask every time")
                    .all(|row| row.unavailable == row.balance.is_none()),
                "{what}"
            );
        } else {
            let why = match settings {
                Settings::Unread => BASE_UNREAD,
                Settings::Reading => READING_BASE,
                _ => CANNOT_SAVE,
            };
            assert_eq!(section.add, Err(why), "{what}");
            assert!(
                section
                    .rows
                    .iter()
                    .all(|row| row.slot == Slot::Edit(Err(why))),
                "{what}: read-only"
            );
        }
    }
    // Reported rows without accepted settings: a one-off amount's balance
    // can't be tied to its saved start; daily and monthly ones stand.
    let section = shown(StatusMedia::Read(&status), Settings::Unread);
    assert!(row(&section, "agent-videos").balance.is_none());
    assert!(row(&section, "agent-videos").unavailable);
    assert_eq!(row(&section, "agent-videos").terms, "One-off $2");
    assert!(row(&section, "project-media").balance.is_some());
    let section = shown(StatusMedia::Absent, Settings::Unread);
    assert!(section.rows.is_empty(), "nothing to list");
}

#[test]
fn a_one_off_balance_shows_only_under_the_saved_start() {
    let schema = test_data::tagged_schema();
    let start = 1_767_340_800_000_i64;
    let balance = |saved: Value, status: Vec<MediaRule>| {
        let pair = pair(saved);
        let status = listed(status);
        let section = shown(StatusMedia::Read(&status), read(&pair, &schema, None));
        row(&section, "agent-videos").balance.clone()
    };
    let with_start = test_data::status_rules(WITH_START, "status.reply.json");
    assert!(
        balance(rules(), with_start.clone()).is_some(),
        "the saved start"
    );
    let mut moved = rules();
    moved[0]["mode"]["since_ms"] = json!(start + 60_000);
    assert!(
        balance(moved, with_start.clone()).is_none(),
        "another start, same amount"
    );
    let without = test_data::status_rules(WITHOUT_START, "status.reply.json");
    assert!(balance(rules(), without).is_none(), "no start reported");
    let mut more = rules();
    more[0]["mode"]["limit"] = json!(30);
    assert!(
        balance(more, with_start.clone()).is_none(),
        "a saved amount the status doesn't count"
    );
    let mut elsewhere = with_start;
    elsewhere[0].target = RuleTarget::Alfonso("other-agent".into());
    assert!(
        balance(rules(), elsewhere).is_none(),
        "the same id for another target"
    );
}

#[test]
fn an_unreadable_saved_rule_keeps_the_others_listed_and_nothing_editable() {
    let mut saved = rules();
    saved
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "odd", "kind": "3d", "mode": "ask", "scope": {"overall": true}}));
    let pair = pair(saved);
    let schema = test_data::tagged_schema();
    let status = reported();
    let section = shown(StatusMedia::Read(&status), read(&pair, &schema, None));
    assert_eq!(section.rows.len(), 6);
    assert!(section.incomplete);
    assert_eq!(section.add, Err(Bar::Unfamiliar.words()));
    assert!(
        section
            .rows
            .iter()
            .all(|row| row.slot == Slot::Edit(Err(UNFAMILIAR)))
    );
}

#[test]
fn a_media_allowance_reset_joins_the_single_reset_wake() {
    use crate::panes::spending::{changes_at, ended_reset};
    use crate::wire::spend_limits::Sent;
    let mut status = test_data::status(WITH_START, "status.reply.json");
    // Leave only the media allowances' resets.
    status.overall.day = None;
    status.overall.month = None;
    status.alfonso = None;
    status.project = None;
    status.sign_in = None;
    let Sent::Read(listed) = &status.media else {
        panic!("the status lists its media rules")
    };
    let day = 1_767_398_400_000_i64;
    let month = 1_769_904_000_000_i64;
    assert_eq!(listed.items.len(), 6);
    assert_eq!(ended_reset(&status, day - 1), None);
    assert_eq!(ended_reset(&status, day), Some(day));
    assert_eq!(ended_reset(&status, month + 1), Some(month));
    let base = crate::panes::spending::base::Base::Unread;
    assert!(changes_at(&status, base, day - 1).is_some_and(|at| at <= day));
    // Without media rules nothing is waited for.
    status.media = Sent::Absent;
    assert_eq!(ended_reset(&status, month + 1), None);
}
