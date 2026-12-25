use std::cell::RefCell;
use std::future::{Future, ready};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::browse::{self, Kind, List};
use super::directory::{self, Directory};
use super::*;

const BROWSE: &str = include_str!("../../../../../fixtures/catalog-browse-v1/browse.json");
const BROWSE_ABILITY: &str =
    include_str!("../../../../../fixtures/catalog-browse-v1/browse-ability.json");
const DIRECTORY: &str =
    include_str!("../../../../../fixtures/connectors-directory-v1/replies.json");

fn sample(file: &str, path: &str) -> Value {
    let all: Value = serde_json::from_str(file).unwrap();
    path.split('.')
        .fold(all, |value, key| match key.parse::<usize>() {
            Ok(index) => value[index].clone(),
            Err(_) => value[key].clone(),
        })
}

/// A recorded reply as the app's client hands it on.
fn reply(record: &Value) -> Reply {
    let body = match record.get("body_hex") {
        Some(hex) => hex::decode(hex.as_str().unwrap()).unwrap(),
        None => record["body"].as_str().unwrap().as_bytes().to_vec(),
    };
    Reply {
        status: record["status"].as_u64().unwrap() as u16,
        etag: record["headers"]["etag"].as_str().map(str::to_owned),
        body,
    }
}

/// Runs a read whose requests all answer at once, as the recorded replies
/// do.
fn now<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the recorded replies are ready at once"),
    }
}

fn names(packages: &[browse::Package]) -> Vec<&str> {
    packages
        .iter()
        .map(|package| package.name.as_str())
        .collect()
}

#[test]
fn browse_keeps_rows_with_missing_or_bad_icon_digests() {
    let rows = include_str!("../../../../../fixtures/catalog-browse-v1.1/browse-icon.json");
    let body = reply(&sample(rows, "complete")).body;
    let page = browse::decode(&body).unwrap();
    let digest = "f68d581ed440b1aae9ecccd7e7696c3d3157c81fae0e39e9eccd073af648c73e";
    assert_eq!(page.packages[0].icon.as_deref(), Some(digest));
    assert_eq!(page.packages[1].icon, None);

    let mut body: Value = serde_json::from_slice(&body).unwrap();
    for bad in [
        Value::Null,
        serde_json::json!([digest]),
        serde_json::json!({"url": "https://example.test/logo"}),
        serde_json::json!({"sha256": 123}),
        serde_json::json!({"sha256": digest.to_uppercase()}),
        serde_json::json!({"sha256": "too-short"}),
    ] {
        body["packages"][0]["icon"] = bad;
        let changed = browse::decode(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(names(&changed.packages), names(&page.packages));
        assert_eq!(changed.packages[0].icon, None);
    }
}

#[test]
fn a_page_of_the_list_reads_every_member_the_catalog_sends() {
    let page = browse::decode(&reply(&sample(BROWSE, "complete")).body).unwrap();
    assert_eq!(page.cursor, None);
    assert_eq!(
        names(&page.packages),
        [
            "@cortexkit/memory-swe",
            "@cortexkit/plugin-sample",
            "@cortexkit/skill-sample",
            "@vendor/memory-agent",
            "@vendor/memory-base",
            "@vendor/plugin-bundle",
            "@vendor/skill-tool",
        ]
    );
    let swe = &page.packages[0];
    assert_eq!(swe.kind, Kind::MemoryProfile);
    assert_eq!(swe.short_name(), "memory-swe");
    assert_eq!(swe.scope(), "cortexkit");
    assert!(swe.first_party);
    assert!(swe.serves("@cortexkit/domain-software"));
    assert!(swe.default_for("@cortexkit/domain-software"));
    let plugin = &page.packages[1];
    assert_eq!(plugin.kind, Kind::Plugin);
    assert_eq!(
        plugin.plugin,
        Some(browse::Plugin::Counts {
            reads: 2,
            writes: 0
        })
    );
    // A plugin without a connector has no counts, rather than zero of each.
    assert_eq!(page.packages[5].plugin, None);
    // An agent pack serves no kind of project.
    assert!(!page.packages[3].serves("@cortexkit/domain-software"));
    assert!(!page.packages[6].first_party);
    // No row of the earlier sample is an ability or carries an ability's
    // facts.
    assert!(
        page.packages
            .iter()
            .all(|package| package.kind != Kind::Ability && package.ability.is_none())
    );
}

/// A plugin can get its tools at connection time instead of publishing
/// counts. An unknown or contradictory declaration must not look like a
/// plugin with no connector, or hide the packages beside it.
#[test]
fn tools_from_server_is_neither_a_missing_connector_nor_zero_actions() {
    use serde_json::json;
    let mut body: Value = serde_json::from_slice(&reply(&sample(BROWSE, "complete")).body).unwrap();
    let plugin = body["packages"][1].clone();
    let mut packages = vec![plugin.clone(), body["packages"][5].clone()];
    for (name, facts) in [
        ("server", json!({"tools": "from_server"})),
        ("unknown", json!({"tools": "unknown"})),
        ("not-text", json!({"tools": true})),
        ("neither", json!({})),
        (
            "both",
            json!({"tools": "from_server", "reads": 0, "writes": 0}),
        ),
    ] {
        let mut row = plugin.clone();
        row["name"] = format!("@cortexkit/plugin-{name}").into();
        row["plugin"] = facts;
        packages.push(row);
    }
    body["packages"] = Value::Array(packages);
    let page = browse::decode(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(
        names(&page.packages),
        [
            "@cortexkit/plugin-sample",
            "@vendor/plugin-bundle",
            "@cortexkit/plugin-server"
        ]
    );
    assert_eq!(page.packages[1].plugin, None);
    assert_eq!(
        page.packages[2].plugin,
        Some(browse::Plugin::Discovery {
            tools: browse::ToolSource::FromServer
        })
    );
}

/// The catalog's recorded ability rows, on the page of abilities and on a
/// page that mixes them with a skill: each ability keeps what it can do and
/// the systems it names, and the skill reads as a skill always has.
#[test]
fn an_ability_row_keeps_its_facts_and_the_rows_beside_it_read_as_before() {
    let calendar = browse::AbilityFacts {
        reads: 2,
        acts: 1,
        platforms: vec!["macos".into(), "linux".into(), "windows".into()],
    };
    let read_only = browse::AbilityFacts {
        reads: 0,
        acts: 0,
        platforms: vec!["macos".into()],
    };
    let filtered = browse::decode(&reply(&sample(BROWSE_ABILITY, "filtered")).body).unwrap();
    assert_eq!(filtered.cursor, None);
    assert_eq!(
        names(&filtered.packages),
        [
            "@cortexkit/ability-calendar-demo",
            "@example-lab/ability-calendar-read"
        ]
    );
    assert!(
        filtered
            .packages
            .iter()
            .all(|package| package.kind == Kind::Ability)
    );
    assert_eq!(filtered.packages[0].ability.as_ref(), Some(&calendar));
    assert!(filtered.packages[0].first_party);
    assert_eq!(filtered.packages[1].ability.as_ref(), Some(&read_only));
    assert!(!filtered.packages[1].first_party);

    let mixed = browse::decode(&reply(&sample(BROWSE_ABILITY, "mixed")).body).unwrap();
    assert_eq!(
        names(&mixed.packages),
        [
            "@cortexkit/ability-calendar-demo",
            "@cortexkit/skill-ability-guide",
            "@example-lab/ability-calendar-read"
        ]
    );
    assert_eq!(mixed.packages[0], filtered.packages[0]);
    assert_eq!(mixed.packages[2], filtered.packages[1]);
    let skill = &mixed.packages[1];
    assert_eq!(skill.kind, Kind::Skill);
    assert_eq!(skill.version, "1.0.0");
    assert_eq!(skill.summary, "A guide to installable abilities.");
    assert!(skill.first_party);
    assert_eq!(skill.ability, None);
    assert_eq!(skill.plugin, None);
    assert_eq!(skill.memory, None);
}

/// The catalog sends every member of an ability's facts; a row missing one
/// is left out rather than read as an ability with no tools or one that
/// runs nowhere, and the rows beside it stay.
#[test]
fn an_ability_row_missing_one_of_its_facts_is_left_out() {
    let body = br#"{"schema":"ck-catalog-browse/v1","packages":[{"name":"@a/ability-x","kind":"ability","latest_version":"1.0.0","summary":"S.","first_party":true,"published_at":"2030-10-08T09:00:00Z","ability":{"reads":1,"acts":0}},{"name":"@cortexkit/skill-sample","kind":"skill","latest_version":"1.0.0","summary":"S.","first_party":true,"published_at":"2030-10-08T09:00:00Z"}]}"#;
    let page = browse::decode(body).unwrap();
    assert_eq!(names(&page.packages), ["@cortexkit/skill-sample"]);
}

/// Summaries are the publisher's plain text: what looks like Markdown stays
/// as written, so nothing a publisher writes turns into formatting.
#[test]
fn a_summary_keeps_its_words_exactly_as_the_publisher_wrote_them() {
    let page = browse::decode(&reply(&sample(BROWSE, "filtered")).body).unwrap();
    assert_eq!(
        page.packages[0].summary,
        "A plain **skill** for developers."
    );
    assert_eq!(
        page.packages[1].summary,
        "A third-party tool. Literal %_! and Å."
    );
}

#[test]
fn a_page_with_another_schema_is_not_read() {
    let body = br#"{"schema":"ck-catalog-browse/v2","packages":[]}"#;
    assert!(browse::decode(body).is_err());
}

#[test]
fn one_unreadable_row_is_left_out_and_the_others_stay() {
    let body = br#"{"schema":"ck-catalog-browse/v1","packages":[{"name":"@a/b"},{"name":"@cortexkit/skill-sample","kind":"skill","latest_version":"1.0.0","summary":"S.","first_party":true,"published_at":"2030-10-08T09:00:00Z"}]}"#;
    let page = browse::decode(body).unwrap();
    assert_eq!(names(&page.packages), ["@cortexkit/skill-sample"]);
}

/// The walk copies each page's cursor into the next request, as the
/// catalog's recorded walk does, and ends at the page with no cursor.
#[test]
fn the_list_follows_each_cursor_to_the_last_page() {
    let walk = sample(BROWSE, "cursor_walk");
    let asked = RefCell::new(Vec::new());
    let mut list = List::default();
    let packages = now(list.read(|get| {
        asked.borrow_mut().push(get.path().to_owned());
        let at = match get.path().split_once("cursor=") {
            None => 0,
            Some((_, cursor)) => (1..3)
                .find(|&i| {
                    walk[i]["path"]
                        .as_str()
                        .unwrap()
                        .contains(&format!("cursor={cursor}"))
                })
                .expect("a recorded page for the cursor"),
        };
        ready(Ok(reply(&walk[at])))
    }))
    .unwrap();
    assert_eq!(asked.borrow().len(), 3);
    let whole = browse::decode(&reply(&sample(BROWSE, "complete")).body).unwrap();
    assert_eq!(packages, whole.packages);
}

/// A second read sends each page's ETag back, and a 304 keeps the page the
/// app holds.
#[test]
fn a_read_sends_the_etag_back_and_takes_304_as_unchanged() {
    let complete = reply(&sample(BROWSE, "complete"));
    let mut list = List::default();
    assert_eq!(list.request(None).if_none_match(), None);
    assert!(!list.is_complete(), "no walk has answered yet");
    let first = now(list.read(|_| ready(Ok(complete.clone())))).unwrap();
    assert!(list.is_complete());
    assert_eq!(list.request(None).if_none_match(), complete.etag.as_deref());
    let sent = RefCell::new(None);
    let again = now(list.read(|get| {
        *sent.borrow_mut() = get.if_none_match().map(str::to_owned);
        ready(Ok(Reply {
            status: 304,
            etag: complete.etag.clone(),
            body: Vec::new(),
        }))
    }))
    .unwrap();
    assert_eq!(sent.into_inner(), complete.etag);
    assert_eq!(again, first);
    assert!(list.is_complete());
}

#[test]
fn a_failed_read_keeps_the_pages_held_before() {
    let complete = reply(&sample(BROWSE, "complete"));
    let mut list = List::default();
    now(list.read(|_| ready(Ok(complete.clone())))).unwrap();
    let held = list.clone();
    let refused = reply(&sample(BROWSE, "refusals.0"));
    assert!(now(list.read(|_| ready(Ok(refused.clone())))).is_err());
    assert!(now(list.read(|_| ready(Err("offline".into())))).is_err());
    assert_eq!(list, held);
    // A 304 for a page the app never read can't stand for it.
    let mut fresh = List::default();
    let unchanged = Reply {
        status: 304,
        etag: None,
        body: Vec::new(),
    };
    assert!(now(fresh.read(|_| ready(Ok(unchanged.clone())))).is_err());
}

fn browse_page(etag: &str, cursor: Option<&str>, packages: &[Value]) -> Reply {
    Reply {
        status: 200,
        etag: Some(etag.into()),
        body: serde_json::to_vec(&serde_json::json!({
            "schema": "ck-catalog-browse/v1",
            "packages": packages,
            "cursor": cursor,
        }))
        .unwrap(),
    }
}

fn not_modified() -> Reply {
    Reply {
        status: 304,
        etag: None,
        body: Vec::new(),
    }
}

fn browse_walk<const N: usize>(
    list: &mut List,
    pages: [(Option<&str>, Reply); N],
) -> Result<Vec<browse::Package>, Failure> {
    let mut pages = pages.into_iter();
    let result = now(list.read(|get| {
        let (etag, reply) = pages.next().expect("only the expected pages are read");
        assert_eq!(get.if_none_match(), etag, "ETag sent to {}", get.path());
        ready(Ok(reply))
    }));
    assert_eq!(pages.len(), 0, "every expected page is read");
    result
}

#[test]
fn a_finished_walk_with_a_skipped_row_commits_and_stays_incomplete_on_304() {
    let good = reply(&sample(BROWSE, "complete"));
    let mut list = List::default();
    let held = browse_walk(&mut list, [(None, good.clone())]).unwrap();
    assert!(list.is_complete());

    let body: Value = serde_json::from_slice(&good.body).unwrap();
    let mut new_row = body["packages"][2].clone();
    new_row["name"] = "@cortexkit/skill-new".into();
    let incomplete = browse_page(
        "some-skipped",
        None,
        &[new_row, serde_json::json!({"name": "@vendor/unreadable"})],
    );
    let rows = browse_walk(&mut list, [(good.etag.as_deref(), incomplete)]).unwrap();
    assert_eq!(names(&rows), ["@cortexkit/skill-new"]);
    assert_ne!(rows, held);
    assert!(
        !list.is_complete(),
        "a skipped row makes the walk incomplete"
    );

    let replayed = browse_walk(&mut list, [(Some("some-skipped"), not_modified())]).unwrap();
    assert_eq!(replayed, rows);
    assert!(
        !list.is_complete(),
        "a 304 must preserve the evidence that a row was skipped"
    );
}

#[test]
fn duplicates_on_one_page_conflict_only_if_the_decoded_rows_differ() {
    let body: Value =
        serde_json::from_slice(&reply(&sample(BROWSE_ABILITY, "filtered")).body).unwrap();
    let first = body["packages"][0].clone();
    let mut duplicate = first.clone();
    duplicate["extra"] = "Ignored metadata".into();
    duplicate["ability"]["namespace"] = "different-namespace".into();

    let mut list = List::default();
    let page = browse_page("identical", None, &[first.clone(), duplicate.clone()]);
    let identical = browse_walk(&mut list, [(None, page)]).unwrap();
    assert_eq!(names(&identical), ["@cortexkit/ability-calendar-demo"]);
    assert!(list.is_complete(), "ignored fields do not make a conflict");

    let mut renamed = duplicate.clone();
    renamed["title"] = "A different title".into();
    let page = browse_page("renamed", None, &[first.clone(), renamed]);
    let renamed = browse_walk(&mut list, [(Some("identical"), page)]).unwrap();
    assert_eq!(renamed, identical, "browsing keeps the first title");
    assert!(!list.is_complete(), "the titles disagree");

    duplicate["ability"]["acts"] = 42.into();
    let page = browse_page("conflict", None, &[first, duplicate]);
    let conflict = browse_walk(&mut list, [(Some("renamed"), page)]).unwrap();
    assert_eq!(conflict, identical, "browsing keeps the first row");
    assert!(!list.is_complete(), "a decoded field changed");

    let replayed = browse_walk(&mut list, [(Some("conflict"), not_modified())]).unwrap();
    assert_eq!(replayed, identical);
    assert!(!list.is_complete());
}

#[test]
fn cross_page_conflicts_are_recomputed_for_each_mix_of_fresh_and_cached_pages() {
    let body: Value = serde_json::from_slice(&reply(&sample(BROWSE, "complete")).body).unwrap();
    let first = body["packages"][2].clone();
    let second = body["packages"][6].clone();
    let mut variant = first.clone();
    variant["summary"] = "Different words for the same version.".into();

    let a = browse_page("a", Some("more"), std::slice::from_ref(&first));
    let b = browse_page("b", None, &[variant.clone(), second.clone()]);
    let mut list = List::default();
    let rows = browse_walk(&mut list, [(None, a), (None, b)]).unwrap();
    assert_eq!(
        names(&rows),
        ["@cortexkit/skill-sample", "@vendor/skill-tool"]
    );
    assert_eq!(rows[0].summary, first["summary"].as_str().unwrap());
    assert!(!list.is_complete());

    let replayed = browse_walk(
        &mut list,
        [(Some("a"), not_modified()), (Some("b"), not_modified())],
    )
    .unwrap();
    assert_eq!(replayed, rows);
    assert!(!list.is_complete(), "both cached pages still conflict");

    let b = browse_page("b-fixed", None, &[first, second]);
    let repaired = browse_walk(&mut list, [(Some("a"), not_modified()), (Some("b"), b)]).unwrap();
    assert_eq!(repaired, rows);
    assert!(
        list.is_complete(),
        "repairing only page B resolves the conflict"
    );

    let a = browse_page("a-changed", Some("more"), std::slice::from_ref(&variant));
    let changed = browse_walk(
        &mut list,
        [(Some("a"), a), (Some("b-fixed"), not_modified())],
    )
    .unwrap();
    assert_eq!(changed[0].summary, "Different words for the same version.");
    assert!(
        !list.is_complete(),
        "a newly changed A conflicts with cached B"
    );

    let a = browse_page("a-only", None, &[variant]);
    let shortened = browse_walk(&mut list, [(Some("a-changed"), a)]).unwrap();
    assert_eq!(shortened, changed[..1]);
    assert!(
        list.is_complete(),
        "a page no longer visited cannot conflict"
    );
    assert_eq!(list.request(Some("more")).if_none_match(), None);
}

#[test]
fn a_failed_later_page_does_not_commit_a_new_first_page() {
    let walk = sample(BROWSE, "cursor_walk");
    let a = reply(&walk[0]);
    let b = reply(&walk[1]);
    let c = reply(&walk[2]);
    let mut list = List::default();
    let held = browse_walk(
        &mut list,
        [(None, a.clone()), (None, b.clone()), (None, c.clone())],
    )
    .unwrap();
    let before = list.clone();
    assert!(before.is_complete());

    let new_a = browse_page("new-first-page", Some("now-missing"), &[Value::Null]);
    let refused = reply(&sample(BROWSE, "refusals.0"));
    assert!(browse_walk(&mut list, [(a.etag.as_deref(), new_a), (None, refused)]).is_err());
    assert_eq!(list, before, "no part of the failed walk is committed");

    let replayed = browse_walk(
        &mut list,
        [
            (a.etag.as_deref(), not_modified()),
            (b.etag.as_deref(), not_modified()),
            (c.etag.as_deref(), not_modified()),
        ],
    )
    .unwrap();
    assert_eq!(replayed, held);
    assert!(list.is_complete());
}

#[test]
fn update_checks_are_due_ten_minutes_after_each_lists_completion() {
    let t0 = Instant::now();
    let at = |seconds| t0 + Duration::from_secs(seconds);
    assert!(browse::check_due(None, at(0)));
    let public = Some(browse::next_check(at(0)));
    let installed = Some(browse::next_check(at(100)));
    assert_eq!(public, Some(at(600)));
    assert_eq!(installed, Some(at(700)));
    assert!(!browse::check_due(public, at(599)));
    assert!(browse::check_due(public, at(600)));
    assert!(!browse::check_due(installed, at(699)));
    assert!(browse::check_due(installed, at(700)));

    assert!(browse::check_due(public, at(1800)));
    let after_gap = Some(browse::next_check(at(1801)));
    assert!(!browse::check_due(after_gap, at(2400)));
    assert!(browse::check_due(after_gap, at(2401)));
}

#[test]
fn a_cursor_that_comes_back_ends_the_read() {
    let body = br#"{"schema":"ck-catalog-browse/v1","packages":[],"cursor":"again"}"#;
    let page = Reply {
        status: 200,
        etag: None,
        body: body.to_vec(),
    };
    let mut list = List::default();
    assert!(now(list.read(|_| ready(Ok(page.clone())))).is_err());
}

/// Every request is built on the catalog's host. A cursor or digest from a
/// reply stays inside the path or the query, whatever it holds.
#[test]
fn no_request_can_reach_another_host() {
    let hostile = [
        "https://evil.example/",
        "//evil.example",
        "@evil.example",
        "../../x?y=z#w",
        "a b&c=d",
    ];
    let mut gets = vec![browse::page(None), directory::snapshot()];
    for value in hostile {
        gets.push(browse::page(Some(value)));
        gets.push(directory::changes(value));
        assert_eq!(icon(value), None);
    }
    gets.extend(icon(&"0".repeat(64)));
    assert_eq!(icon(&"A".repeat(64)), None);
    for get in gets {
        let url = url::Url::parse(&get.url()).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(
            url.host_str(),
            Some("catalog.cortexkit.io"),
            "{}",
            get.url()
        );
        assert_eq!(url.port(), None);
        assert!(url.path().starts_with("/v1/"), "{}", get.url());
        assert!(url.fragment().is_none(), "{}", get.url());
    }
}

#[test]
fn an_icon_is_drawn_only_when_its_bytes_match_its_name() {
    let record = sample(DIRECTORY, "icon");
    let name = record["path"].as_str().unwrap().rsplit('/').next().unwrap();
    let get = icon(name).unwrap();
    assert_eq!(get.path(), record["path"].as_str().unwrap());
    assert_eq!(get.limit(), ICON_LIMIT);
    let mut body = reply(&record).body;
    assert!(icon_matches(name, &body));
    body[20] ^= 1;
    assert!(!icon_matches(name, &body));
}

fn directory_fetch(get: Get) -> std::future::Ready<Result<Reply, Failure>> {
    let at = match get.path() {
        "/v1/connectors/snapshot" => "snapshot",
        "/v1/connectors/changes?cursor=v1.MA" => "change_page_1",
        "/v1/connectors/changes?cursor=v1.Mw" => "change_page_2",
        // The feed past its last change: no entries, and the same cursor.
        "/v1/connectors/changes?cursor=v1.NA" => {
            return ready(Ok(Reply {
                status: 200,
                etag: None,
                body: br#"{"entries":[],"next_cursor":"v1.NA"}"#.to_vec(),
            }));
        }
        other => panic!("no recorded reply for {other}"),
    };
    ready(Ok(reply(&sample(DIRECTORY, at))))
}

fn ids(directory: &Directory) -> Vec<&str> {
    directory
        .listed()
        .iter()
        .map(|entry| entry.id.as_str())
        .collect()
}

#[test]
fn the_directory_reads_its_snapshot_and_then_follows_the_feed() {
    let mut directory = Directory::default();
    now(directory.read(directory_fetch)).unwrap();
    assert_eq!(ids(&directory), ["paper"]);
    let paper = directory.listed()[0].clone();
    assert_eq!(paper.name, "Synthetic Paper");
    assert_eq!(paper.host().as_deref(), Some("mcp.example.com"));
    assert!(paper.signs_in());
    assert_eq!(paper.source.unwrap().reference, "io.synthetic/paper");
    // The next read follows the feed from the snapshot's cursor.
    let asked = RefCell::new(Vec::new());
    now(directory.read(|get| {
        asked.borrow_mut().push(get.path().to_owned());
        directory_fetch(get)
    }))
    .unwrap();
    assert_eq!(*asked.borrow(), ["/v1/connectors/changes?cursor=v1.NA"]);
    assert_eq!(ids(&directory), ["paper"]);
}

/// Walking the recorded feed from an empty directory's cursor ends where
/// the snapshot stands: the deleted entry is gone, the active one listed.
#[test]
fn the_feed_from_the_start_comes_to_the_snapshot() {
    let mut walked = Directory::from_cursor("v1.MA");
    now(walked.read(directory_fetch)).unwrap();
    let mut whole = Directory::default();
    now(whole.read(directory_fetch)).unwrap();
    assert_eq!(walked.listed(), whole.listed());
}

#[test]
fn an_expired_feed_sends_the_app_back_to_the_snapshot() {
    let expired = reply(&sample(DIRECTORY, "cursor_expired"));
    let mut directory = Directory::from_cursor("v1.MA");
    now(directory.read(|get| {
        if get.path().contains("/changes") {
            ready(Ok(expired.clone()))
        } else {
            directory_fetch(get)
        }
    }))
    .unwrap();
    assert_eq!(ids(&directory), ["paper"]);
}

#[test]
fn a_failed_directory_read_keeps_what_it_listed() {
    let mut directory = Directory::default();
    now(directory.read(directory_fetch)).unwrap();
    let held = directory.clone();
    let bad = reply(&sample(DIRECTORY, "bad_cursor"));
    assert!(now(directory.read(|_| ready(Ok(bad.clone())))).is_err());
    assert_eq!(directory, held);
}

#[test]
fn a_visit_reads_again_only_once_the_edge_copy_has_expired() {
    let start = Instant::now();
    let mut freshness = Freshness::default();
    assert!(freshness.due(start));
    freshness.answered(start);
    assert!(!freshness.due(start + Duration::from_secs(59)));
    assert!(freshness.due(start + FRESH_FOR));
}

/// A body stops at the request's limit, whether the reply says its length
/// first or not; a redirect is a failed read.
#[test]
fn a_reply_past_its_limit_or_a_redirect_fails_the_read() {
    let page = browse::page(None);
    assert_eq!(page.limit(), PAGE_LIMIT);
    assert!(Body::new(&page, Some(PAGE_LIMIT as u64 + 1)).is_err());
    let mut body = Body::new(&page, None).unwrap();
    body.push(&vec![0; PAGE_LIMIT]).unwrap();
    assert!(body.push(&[0]).is_err());
    let icon = icon(&"0".repeat(64)).unwrap();
    let mut body = Body::new(&icon, Some(10)).unwrap();
    body.push(b"0123456789").unwrap();
    assert_eq!(body.bytes(), b"0123456789");
    assert!(Body::new(&icon, Some(ICON_LIMIT as u64 + 1)).is_err());
    for status in [301, 302, 307, 308] {
        assert!(redirected(status));
    }
    assert!(!redirected(304));
    assert!(!redirected(200));
}
