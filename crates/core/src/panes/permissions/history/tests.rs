use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::wire::answer_history::{self, Page};

/// The recorded calls' clock, 15 January 2027, 16:00 UTC.
const NOW: i64 = 1_800_028_800_000;
const HOUR: i64 = 3_600_000;

const HERE: At = None;

fn studio() -> At {
    Some("studio".into())
}

/// The page recorded as `story`.
fn recorded(file: &str, story: &str) -> Page {
    let file: Value = serde_json::from_str(file).unwrap();
    let steps = file["steps"].as_array().unwrap();
    let step = steps
        .iter()
        .find(|step| step["story"] == story && step["request"]["method"] == "consent.history")
        .unwrap_or_else(|| panic!("no page {story:?}"));
    page(&step["reply"])
}

fn page(reply: &Value) -> Page {
    let (page, left_out) = answer_history::page(&serde_json::to_vec(reply).unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    page
}

fn pages(story: &str) -> Page {
    recorded(fixture!("answer-history-v1.1/pages.json"), story)
}

/// A page with these entries, each filled up with what a row needs.
fn made_up(entries: Vec<Value>, names: Value) -> Page {
    let entries: Vec<Value> = entries
        .into_iter()
        .enumerate()
        .map(|(at, entry)| {
            let mut whole = json!({
                "id": format!("e{at}"), "answeredAtMs": NOW - at as i64 * 1000,
                "summary": "Do something", "choice": {"answer": "Allowed once"},
                "answeredBy": {"kind": "person", "surface": "operator_app"},
            });
            for (member, value) in entry.as_object().unwrap() {
                whole[member] = value.clone();
            }
            whole
        })
        .collect();
    page(&json!({"result": {"entries": entries, "names": names}}))
}

struct Bench {
    held: Histories,
    query: Query,
    computers: BTreeMap<At, String>,
    open: Option<Key>,
    narrowed: bool,
}

impl Bench {
    /// Each computer with its name and the pages it has given, or none while
    /// it hasn't answered.
    fn new(computers: Vec<(At, &str, Vec<Page>)>) -> Self {
        let mut held = Histories::default();
        let query = Query::default();
        let standing = computers
            .iter()
            .map(|(at, _, _)| (at.clone(), Standing::Offered(1)))
            .collect();
        held.demand([query.clone()].into(), &standing);
        let names = computers
            .iter()
            .map(|(at, name, _)| (at.clone(), (*name).to_owned()))
            .collect();
        let mut left: BTreeMap<At, Vec<Page>> = computers
            .into_iter()
            .map(|(at, _, pages)| (at, pages))
            .collect();
        loop {
            let mut landed = false;
            for start in held.starts(&[query.clone()].into(), Instant::now()) {
                let pages = left.get_mut(&start.at).unwrap();
                if !pages.is_empty() {
                    held.landed(&start, Ok(pages.remove(0)), Instant::now());
                    landed = true;
                }
            }
            if !landed {
                break;
            }
        }
        Self {
            held,
            query,
            computers: names,
            open: None,
            narrowed: false,
        }
    }

    fn one(page: Page) -> Self {
        Self::new(vec![(HERE, "Desk", vec![page])])
    }

    fn view(&self) -> View {
        view(
            self.held.list(&self.query),
            &Shown {
                query: &self.query,
                narrowed: self.narrowed,
                open: self.open.as_ref(),
                computers: &self.computers,
                this_device: Some("11111111111111111111111111111112"),
                fonso: &|_| None,
                now: NOW,
                zone: Zone::Utc,
            },
        )
    }

    fn rows(&self) -> Vec<Row> {
        match self.view().content {
            Content::Rows(rows) => rows,
            other => panic!("expected rows, not {other:?}"),
        }
    }

    fn opened(&mut self, entry: &str) -> Opened {
        let row = self.rows().into_iter().find(|row| row.key.entry == entry);
        self.open = Some(row.unwrap_or_else(|| panic!("no {entry}")).key);
        let opened = self.rows().into_iter().find_map(|row| row.opened);
        opened.expect("one row is open")
    }
}

fn whole() -> Bench {
    let story = ["first page", "next page", "last page"];
    Bench::new(vec![(HERE, "Desk", story.map(pages).into())])
}

#[test]
fn the_opened_folder_history_shows_the_recorded_coverage_beside_the_answer() {
    let answers: Value = serde_json::from_str(fixture!("folder-choice-v1/answers.json")).unwrap();
    for (story, folder) in [("suggested", "~/Work/orchard"), ("wider", "~/Work")] {
        let recording = &answers[story];
        let id = recording["answer"]["request"]["params"]["elicitationId"]
            .as_str()
            .unwrap();
        let mut bench = Bench::one(page(&recording["history"]["reply"]));
        let opened = bench.opened(id);
        assert_eq!(opened.answer, "Always allowed");
        assert_eq!(opened.caption, "Your answer");
        let covers: Vec<_> = opened
            .facts
            .iter()
            .filter(|fact| fact.label == "Covers")
            .collect();
        assert_eq!(covers.len(), 1);
        assert_eq!(covers[0].value, format!("{folder} and everything in it"));
        assert!(opened.details.is_empty());
        let row = bench
            .rows()
            .into_iter()
            .find(|row| row.key.entry == id)
            .unwrap();
        assert_eq!(row.answer, "Always allowed");
    }
}

#[test]
fn the_recorded_answers_read_as_rows() {
    let rows = whole().rows();
    let line = |row: &Row| {
        let job = row.job.as_ref().map(|job| format!(" · {job}"));
        // The file's name is enough of a path.
        let summary = match row.summary.rsplit_once('/') {
            Some((start, file)) if start.starts_with("Change ") => format!("Change {file}"),
            _ => row.summary.clone(),
        };
        format!(
            "{} | {}{} · {} · {}",
            summary,
            row.subject,
            job.unwrap_or_default(),
            row.answer,
            row.who
        )
    };
    assert_eq!(
        rows.iter().map(line).collect::<Vec<_>>(),
        [
            "Secret weather-key, sent only to api.weather.example/v1. For Cedar, on 2 computers. \
             | Credential Vault · Not allowed · Zoe's phone",
            "Run: rm -r old-plans | Quick session · Not allowed · Zoe's phone",
            "Change plan.md | Marble · Allowed for this task · This computer",
            "Change the planting board | Laptop · Marble · Allowed once · This computer",
            "Use 2 saved secrets | Cedar · Allowed in part · Zoe's phone",
            "Send email with Gmail | Cedar · Allowed once · Zoe's phone",
            "Open the garden forum? | Birch · Not allowed · This computer",
            "Run a command outside the sandbox | Cedar’s worker · Water the beds · Allowed once \
             · Zoe's phone",
            "Open your seed orders? | Cedar · Allowed once · Zoe's phone",
        ]
    );
    assert_eq!(rows[0].day.as_deref(), Some("Today"));
    assert_eq!(
        (rows[1].day.as_deref(), rows[1].time.as_str()),
        (None, "10:00")
    );
    assert_eq!(rows[3].day.as_deref(), Some("Yesterday"));
    assert_eq!(rows[6].day.as_deref(), Some("Wednesday, 13 January"));
    assert_eq!(rows[1].face, Face::QuickSession);
    assert_eq!(
        rows[6].face,
        Face::Fonsos {
            ids: vec!["agent-birch".into()],
            more: 0
        }
    );
    assert!(
        rows.iter().all(|row| row.computer.is_none()),
        "one computer needs no name"
    );
}

#[test]
fn what_fonsos_answered_names_the_one_that_did() {
    let rows = Bench::one(pages("answered by a Fonso")).rows();
    let first = &rows[0];
    assert_eq!(
        (
            first.subject.as_str(),
            first.answer.as_str(),
            first.who.as_str()
        ),
        ("Cedar’s worker", "Not allowed", "by Cedar")
    );
}

#[test]
fn rarer_members_removed_permissions_and_a_deleted_history_show() {
    let members = recorded(
        fixture!("answer-history-v1.1/members.json"),
        "rarer members",
    );
    let mut bench = Bench::one(members);
    let rows = bench.rows();
    assert_eq!(
        rows[0].face,
        Face::Fonsos {
            ids: vec!["agent-cedar".into(), "agent-marble".into()],
            more: 0
        }
    );
    assert_eq!(rows[0].about, ["Cedar", "Marble"]);
    assert_eq!(rows[4].who, "Zoe's old phone");
    let opened = bench.opened("el_3");
    assert_eq!(opened.picked.as_deref(), Some("Garden beds, Garden Club"));
    let opened = bench.opened("el_1");
    assert!(
        opened
            .when
            .ends_with("on Zoe's old phone, no longer paired")
    );

    let removed = recorded(fixture!("answer-history-v1.1/removed.json"), "the removals");
    let rows = Bench::one(removed).rows();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[1].summary,
        "Removed: use weather-key on api.weather.example/v1"
    );
    assert_eq!(
        (rows[1].subject.as_str(), rows[1].answer.as_str()),
        ("Cedar", "Removed")
    );

    let left = recorded(
        fixture!("answer-history-v1.1/deleted.json"),
        "the list after deleting",
    );
    let rows = Bench::one(left).rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].summary.as_str(), &rows[0].face),
        ("History deleted", &Face::Deleted)
    );
    assert_eq!(
        (rows[0].subject.as_str(), rows[0].who.as_str()),
        ("", "Zoe's phone")
    );
}

#[test]
fn history_shows_revoked_permissions_and_removed_denials_together() {
    let rows = Bench::one(recorded(
        fixture!("answer-history-v1.4-pretag/removed.json"),
        "the removals",
    ))
    .rows();
    assert_eq!(
        rows.iter()
            .map(|row| row.answer.as_str())
            .collect::<Vec<_>>(),
        ["Removed", "Revoked", "Revoked"]
    );
}

#[test]
fn one_removal_can_cover_several_fonsos_without_a_single_requester() {
    let file: Value = serde_json::from_str(fixture!(
        "approvals-history-removals-v1/server-removed.json"
    ))
    .unwrap();
    let mut bench = Bench::one(page(&file["history"]["reply"]));
    let rows = bench.rows();
    let [row] = rows.as_slice() else {
        panic!("expected one removal")
    };
    assert!(row.subject.is_empty());
    assert_eq!(row.answer, "Revoked");
    assert_eq!(
        row.summary,
        "Revoked · Cedar may use Map tool 1 · and 69 more"
    );
    assert_eq!(
        row.face,
        Face::Fonsos {
            ids: vec!["agent-cedar".into(), "agent-birch".into()],
            more: 1,
        }
    );
    assert_eq!(row.about.len(), 3);
    let opened = bench.opened(&row.key.entry);
    assert!(opened.permissions.is_none());
    let sent = file["history"]["reply"]["result"]["entries"][0]["details"]
        .as_array()
        .unwrap();
    assert_eq!(opened.details.len(), 68);
    assert_eq!(opened.details.len(), sent.len());
    for (fact, recorded) in opened.details.iter().zip(sent) {
        assert_eq!(recorded["label"], fact.label);
        assert_eq!(recorded["value"], fact.value);
    }
}

fn cedar() -> Whose {
    Whose {
        id: "agent-cedar".into(),
        name: "Cedar".into(),
    }
}

/// The list of what is allowed is this computer's, so an answer given on
/// another one leads nowhere there.
#[test]
fn a_lasting_answer_leads_to_the_permissions_of_its_own_computer_alone() {
    let given = |id: &str| {
        let lasting = json!({
            "id": id, "choice": {"answer": "Always allowed", "standing": true},
            "about": ["agent-cedar"],
        });
        vec![made_up(vec![lasting], json!({"agent-cedar": "Cedar"}))]
    };
    let mut bench = Bench::new(vec![
        (HERE, "Desk", given("here")),
        (studio(), "Studio", given("there")),
    ]);
    assert_eq!(bench.opened("here").permissions, Some(cedar()));
    assert_eq!(bench.opened("there").permissions, None);
}

#[test]
fn a_list_of_one_fonsos_permissions_says_so() {
    assert_eq!(cedar().button(), "Cedar’s permissions");
    assert_eq!(cedar().only(), "Only Cedar’s permissions");
    assert_eq!(
        cedar().nothing(),
        "Cedar has no standing permissions on this computer."
    );
    let nameless = Whose {
        id: "agent-gone".into(),
        name: A_FONSO.into(),
    };
    assert_eq!(nameless.only(), "Only a Fonso’s permissions");
}

#[test]
fn an_opened_answer_keeps_the_question_what_was_refused_and_the_check() {
    let mut bench = whole();
    let part = bench.opened("el_7");
    assert_eq!(part.prompt, "Review the vault's requested access.");
    assert_eq!(part.refused[0].label, "seed-shop-key");
    assert_eq!(part.answer, "Allowed in part");
    assert_eq!(part.permissions, Some(cedar()));
    assert!(!part.verified);
    let checked = bench.opened("el_1");
    assert!(checked.verified);
    assert_eq!(checked.when, "13 January 2027, 09:00:00 · on Zoe's phone");
    assert_eq!(
        checked.permissions, None,
        "an answer for once leaves nothing to show"
    );
    assert_eq!(
        bench.opened("acc_9").when,
        "15 January 2027, 09:00:00 · on this computer"
    );
}

/// What a question warned of stays readable after its answer, as its first
/// detail.
#[test]
fn an_opened_answer_keeps_what_its_question_warned_of() {
    let mut bench = Bench::one(recorded(
        fixture!("answer-history-words-v1/warned.json"),
        "a card with a warning",
    ));
    let part = bench.opened("el_1");
    let facts: Vec<_> = part
        .facts
        .iter()
        .map(|fact| (fact.label.as_str(), fact.value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Warning", "You removed this plan before."),
            ("Site", "example.com")
        ]
    );
}

#[test]
fn every_recorded_page_of_approvals_0_99_reads_whole() {
    for file in [
        fixture!("answer-history-words-v1/saved-answers.json"),
        fixture!("answer-history-words-v1/permission-requests.json"),
        fixture!("answer-history-words-v1/warned.json"),
        fixture!("answer-history-words-v1/removed.json"),
        fixture!("answer-history-words-v1/lifted.json"),
        fixture!("answer-history-words-v1/deleted.json"),
        fixture!("answer-history-words-v1/reported.json"),
    ] {
        let file: Value = serde_json::from_str(file).unwrap();
        let mut pages = 0;
        for step in file["steps"].as_array().unwrap() {
            if step["request"]["method"] == "consent.history" {
                let read = page(&step["reply"]);
                let sent = step["reply"]["result"]["entries"].as_array().unwrap().len();
                assert_eq!(read.entries.len(), sent);
                pages += 1;
            }
        }
        assert!(pages > 0);
    }
}

/// Something the person allowed on a page has no `subject`, because nobody
/// asked for it, and can be of a kind this version doesn't know.
#[test]
fn an_answer_nobody_asked_for_shows_without_a_gap() {
    let given = json!({
        "id": "given", "kind": "permission_given", "summary": "Send email from Garden mail",
        "choice": {"answer": "Always allowed", "standing": true}, "about": ["agent-cedar"],
    });
    let lifted = json!({
        "id": "lifted", "kind": "denial_lifted", "summary": "Send email to example.test",
        "choice": {"answer": "Allowed again"},
    });
    let names = json!({"agent-cedar": "Cedar"});
    let mut bench = Bench::one(made_up(vec![given, lifted], names));
    let rows = bench.rows();
    let line = |row: &Row| {
        assert_eq!((row.subject.as_str(), &row.job), ("", &None));
        format!("{} | {} · {}", row.summary, row.answer, row.who)
    };
    assert_eq!(
        rows.iter().map(line).collect::<Vec<_>>(),
        [
            "Send email from Garden mail | Always allowed · This computer",
            "Send email to example.test | Allowed again · This computer",
        ]
    );
    assert_eq!(
        rows[0].face,
        Face::Fonsos {
            ids: vec!["agent-cedar".into()],
            more: 0
        }
    );
    assert_eq!(rows[1].face, Face::Nobody);
    let opened = bench.opened("given");
    assert_eq!(opened.answer, "Always allowed");
    assert_eq!(
        opened.permissions,
        Some(cedar()),
        "nobody asked, and it is about one Fonso"
    );
}

/// What Approvals records of a permission the person gave without being asked,
/// from an app's page or a review in Catalog, and of a "Don't allow" taken
/// back.
#[test]
fn permissions_given_and_denials_lifted_show_as_recorded() {
    let given = recorded(
        fixture!("answer-history-v1.1/given.json"),
        "the permissions given and denials lifted",
    );
    let mut bench = Bench::one(given);
    let rows = bench.rows();
    let line = |row: &Row| format!("{} | {} \u{b7} {}", row.summary, row.answer, row.who);
    let lines: Vec<_> = rows.iter().map(line).collect();
    assert_eq!(lines.len(), 7);
    assert_eq!(
        lines[0],
        "Took back: \"Cedar may not read messages with Garden Mail.\" | Allowed again \u{b7} Zoe's phone"
    );
    assert_eq!(
        lines[1],
        "Gmail: read. For Marble, on Studio. | Always allowed \u{b7} Zoe's phone"
    );
    assert!(rows[5].summary.starts_with("2 permissions for 2 Fonsos"));
    assert_eq!(
        rows[5].face,
        Face::Fonsos {
            ids: vec!["agent-cedar".into(), "agent-marble".into()],
            more: 0
        }
    );
    let whose = |bench: &mut Bench, id: &str| bench.opened(id).permissions.map(|whose| whose.id);
    let given = whose(&mut bench, "given_1799827205000_6");
    assert_eq!(given.as_deref(), Some("agent-marble"));
    // Two Fonsos got something, or nobody did.
    assert_eq!(whose(&mut bench, "given_1799827201000_2"), None);
    assert_eq!(whose(&mut bench, "lift_1799827203000_4"), None);
}

#[test]
fn a_fonso_without_a_name_is_never_shown_by_its_id() {
    let subject =
        json!({"agentId": "agent-gone", "headAgentId": "agent-gone", "label": "agent-gone"});
    let bench = Bench::one(made_up(
        vec![
            json!({"subject": subject}),
            json!({"subject": {"agentId": "agent-worker", "label": "agent-gone", "viaWorker": true}}),
            json!({"about": ["agent-gone"], "subject": {"label": "Credential Vault"}}),
            json!({"answeredBy": {"kind": "fonso", "agentId": "agent-gone"}}),
        ],
        json!({}),
    ));
    let rows = bench.rows();
    assert_eq!(rows[0].subject, "A Fonso");
    assert_eq!(rows[1].subject, "A Fonso’s worker");
    assert_eq!(rows[2].about, ["A Fonso"]);
    assert_eq!(rows[3].who, "by a Fonso");
    let known = view(
        bench.held.list(&bench.query),
        &Shown {
            query: &bench.query,
            narrowed: false,
            open: None,
            computers: &bench.computers,
            this_device: None,
            fonso: &|id| (id == "agent-gone").then(|| "Birch".into()),
            now: NOW,
            zone: Zone::Utc,
        },
    );
    let Content::Rows(rows) = known.content else {
        panic!("rows");
    };
    assert_eq!(rows[0].subject, "Birch", "the app may still know it");
}

#[test]
fn a_modules_own_request_goes_by_its_plain_name() {
    let rows = Bench::one(made_up(
        vec![
            json!({"subject": {"label": "reserved:astrocyte"}}),
            json!({"subject": {"label": "reserved:a-later-module"}}),
        ],
        json!({}),
    ))
    .rows();
    assert_eq!(rows[0].subject, "Spending Tracker");
    assert_eq!(rows[1].subject, "", "an id is never shown");
}

#[test]
fn a_request_about_many_fonsos_shows_two_and_counts_the_rest() {
    let about: Vec<String> = (0..40).map(|at| format!("agent-{at}")).collect();
    let bench = Bench::one(made_up(
        vec![
            json!({"about": about, "subject": {"label": "Credential Vault"}}),
            json!({"about": ["agent-1"], "subject": {"agentId": "agent-0"}}),
            json!({"target": {"kind": "service", "label": "Gmail", "id": "@cortexkit/plugin-gmail"}}),
            json!({"subject": {"label": "Credential Vault"}}),
        ],
        json!({"agent-0": "Cedar", "agent-1": "Marble"}),
    ));
    let rows = bench.rows();
    assert_eq!(
        rows[0].face,
        Face::Fonsos {
            ids: vec!["agent-0".into(), "agent-1".into()],
            more: 38
        }
    );
    assert_eq!(rows[0].about.len(), 40);
    assert_eq!(
        rows[1].face,
        Face::Fonsos {
            ids: vec!["agent-0".into()],
            more: 0
        },
        "whoever asked comes first"
    );
    assert_eq!(
        rows[2].face,
        Face::Service("@cortexkit/plugin-gmail".into())
    );
    assert_eq!(rows[3].face, Face::Nobody);
}

#[test]
fn the_device_that_answered_is_named_by_what_it_is() {
    let by = |more: Value| {
        let mut by = json!({"kind": "person", "device": "ab"});
        for (member, value) in more.as_object().unwrap() {
            by[member] = value.clone();
        }
        json!({"answeredBy": by})
    };
    let mut bench = Bench::one(made_up(
        vec![
            by(json!({"deviceName": "studio", "deviceKind": "computer"})),
            by(json!({"deviceName": "Zoe's phone", "deviceKind": "phone"})),
            by(json!({"deviceName": "studio"})),
            by(json!({"deviceName": "Zoe's phone", "deviceRemoved": true})),
            by(json!({"deviceRemoved": true})),
            by(json!({})),
            by(json!({"device": "11111111111111111111111111111112", "deviceName": "Desk"})),
            json!({"answeredBy": {"kind": "rule"}}),
        ],
        json!({}),
    ));
    let who: Vec<String> = bench.rows().into_iter().map(|row| row.who).collect();
    assert_eq!(
        who,
        [
            "Alfonso on studio",
            "Zoe's phone",
            "studio",
            "Zoe's phone",
            "A device that’s no longer paired",
            "Another device",
            "This computer",
            "",
        ]
    );
    assert!(bench.opened("e0").when.ends_with(" · in Alfonso on studio"));
    assert!(
        bench
            .opened("e3")
            .when
            .ends_with(" · on Zoe's phone, no longer paired")
    );
}

#[test]
fn a_reported_press_names_its_place_without_guessing_an_app() {
    let press = |by: Value| {
        json!({
            "kind": "denial_given", "summary": "Set a Don't allow · Mail to example.test",
            "choice": {"answer": "Not allowed", "standing":true}, "answeredBy": by
        })
    };
    let page = made_up(
        vec![
            press(json!({"kind":"person", "place":"this_computer"})),
            press(json!({"kind":"person", "place":"paired_computer"})),
            press(json!({"kind":"person", "place":"phone"})),
            press(json!({"kind":"person", "place":"future"})),
            press(json!({"kind":"person", "place":"phone", "surface":"operator_app"})),
            press(json!({"kind":"person", "place":"phone", "device":"abc", "deviceName":"Desk"})),
            press(json!({"kind":"person", "place":"phone", "surface":"other"})),
            json!({"kind":"future", "summary":"A new event", "choice":{"answer":"Recorded"},"answeredBy":{}}),
        ],
        json!({}),
    );
    let mut here = Bench::one(page.clone());
    let rows = here.rows();
    assert_eq!(
        rows.iter().map(|r| r.who.as_str()).collect::<Vec<_>>(),
        [
            "This computer",
            "A paired computer",
            "A phone",
            "",
            "This computer",
            "Desk",
            "",
            ""
        ]
    );
    assert_eq!(rows[0].summary, "Set a Don't allow · Mail to example.test");
    assert_eq!(rows[0].answer, "Not allowed");
    assert_eq!(rows[7].summary, "A new event");
    assert_eq!(rows[7].answer, "Recorded");
    assert!(here.opened("e1").when.ends_with(" · on a paired computer"));
    assert!(here.opened("e2").when.ends_with(" · on a phone"));
    assert!(!here.opened("e3").when.contains('·'));
    let mut away = Bench::new(vec![
        (HERE, "Desk", vec![Page::default()]),
        (studio(), "Studio", vec![page]),
    ]);
    let rows = away.rows();
    assert_eq!(rows[0].who, "Studio");
    assert_eq!(rows[0].computer, None);
    assert_eq!(rows[1].computer.as_deref(), Some("on Studio"));
    assert_eq!(rows[4].who, "Alfonso on Studio");
    assert!(away.opened("e0").when.ends_with(" · on Studio"));
}

/// Who ran a command was never checked, so the entry names no person and
/// doesn't call it the reader's choice. A checked one stays theirs.
#[test]
fn a_command_that_nobody_verified_names_nobody() {
    let file: Value =
        serde_json::from_str(fixture!("approvals-history-given-v1.2/commands.json")).unwrap();
    let page = page(&file["history"]["reply"]);

    let mut here = Bench::one(page.clone());
    let who: Vec<String> = here.rows().into_iter().map(|row| row.who).collect();
    assert_eq!(
        who,
        [
            "This computer",
            "A command on this computer",
            "A command on this computer"
        ]
    );
    let checked = here.opened("gv_report_plexus:command-3");
    assert_eq!(checked.caption, "Your choice");
    assert!(checked.verified);
    for id in ["gv_report_plexus:command-2", "rm_report_plexus:command-1"] {
        let opened = here.opened(id);
        assert_eq!(opened.caption, "Choice");
        assert!(!opened.verified);
        assert!(opened.when.ends_with(" · with a command on this computer"));
        assert!(
            opened
                .details
                .iter()
                .any(|fact| fact.value == "A command (who ran it isn't known)")
        );
    }

    let mut away = Bench::new(vec![
        (HERE, "Desk", vec![Page::default()]),
        (studio(), "Studio", vec![page]),
    ]);
    let row = &away.rows()[1];
    assert_eq!(row.who, "A command on Studio");
    assert_eq!(row.computer, None);
    let opened = away.opened("gv_report_plexus:command-2");
    assert!(opened.when.ends_with(" · with a command on Studio"));
}

#[test]
fn tagged_denial_removed_by_command_names_the_command_not_a_person() {
    let file: Value = serde_json::from_str(fixture!(
        "approvals-history-removals-v1.1/denial-removed.json"
    ))
    .unwrap();
    let mut bench = Bench::one(page(&file["history"]["reply"]));
    let rows = bench.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].summary,
        "Removed a \"Don't allow\" · Mail to example.test"
    );
    assert_eq!(rows[0].answer, "Removed");
    assert_eq!(rows[0].who, "A command");
    let opened = bench.opened("rm_report_plexus:denial-removed");
    assert_eq!(opened.caption, "Choice");
    assert!(!opened.verified);
    assert!(
        opened
            .details
            .iter()
            .any(|fact| fact.value == "A command (who ran it isn't known)")
    );
}

#[test]
fn a_command_is_what_is_marked_as_one_and_selected_labels_are_shown() {
    let mut bench = Bench::one(made_up(
        vec![json!({
            "facts": [{"label": "Command", "value": "in words"}],
            "details": [{"label": "Run", "value": "ls -la", "code": true}],
            "picked": ["Read mail", "Send mail"], "shortened": true,
        })],
        json!({}),
    ));
    let opened = bench.opened("e0");
    assert!(!opened.facts[0].code && opened.details[0].code);
    assert_eq!(opened.picked.as_deref(), Some("Read mail, Send mail"));
    assert!(opened.shortened);
}

#[test]
fn several_computers_stand_in_one_list_with_their_names() {
    let there = made_up(
        vec![
            json!({"answeredAtMs": NOW - 6 * HOUR, "summary": "On the other one"}),
            json!({"id": "old", "answeredAtMs": NOW - 7 * HOUR,
                   "answeredBy": {"kind": "person", "device": "11111111111111111111111111111112"}}),
        ],
        json!({}),
    );
    let bench = Bench::new(vec![
        (HERE, "Desk", vec![pages("last page"), pages("last page")]),
        (studio(), "Studio", vec![there]),
    ]);
    let rows = bench.rows();
    assert_eq!(rows[0].summary, "On the other one");
    assert_eq!(rows[0].who, "Alfonso on Studio");
    assert_eq!(rows[0].computer, None, "it is named already");
    assert_eq!(
        (rows[1].who.as_str(), rows[1].computer.as_deref()),
        ("This computer", Some("on Studio"))
    );
    assert_eq!(rows[2].computer.as_deref(), Some("on Desk"));
}

#[test]
fn a_computer_that_is_missing_is_named_and_the_others_show() {
    let line = |standing: Standing, failure: Option<Failure>| {
        let mut bench = Bench::new(vec![
            (HERE, "Desk", vec![pages("last page")]),
            (studio(), "Studio", vec![]),
        ]);
        let computers = [(HERE, Standing::Offered(1)), (studio(), standing)].into();
        bench.held.demand([bench.query.clone()].into(), &computers);
        if let Some(failure) = failure {
            let starts = bench.held.starts(&Default::default(), Instant::now());
            let start = starts.iter().find(|start| start.at.is_some()).unwrap();
            bench.held.landed(start, Err(failure), Instant::now());
        }
        assert_eq!(bench.rows().len(), 1);
        bench.view().notices
    };
    let unreachable = ["Studio can’t be reached right now, so its answers are missing here."];
    assert_eq!(line(Standing::Unreachable, None), unreachable);
    assert_eq!(
        line(Standing::Offered(2), Some(Failure::Failed("Late.".into()))),
        unreachable
    );
    let old = ["Studio needs an update to keep a history."];
    assert_eq!(line(Standing::Absent, None), old);
    assert_eq!(line(Standing::Offered(2), Some(Failure::NeedsUpdate)), old);
    assert_eq!(
        line(Standing::Offered(1), None),
        ["Reading the answers on Studio…"]
    );
}

#[test]
fn reading_failed_empty_and_narrowed_are_told_apart() {
    let mut bench = Bench::new(vec![(HERE, "Desk", vec![])]);
    assert_eq!(bench.view().content, Content::Reading);
    assert!(bench.view().notices.is_empty(), "the rows to come say it");

    let computers = [(HERE, Standing::Offered(2))].into();
    bench.held.demand([bench.query.clone()].into(), &computers);
    let start = bench
        .held
        .starts(&Default::default(), Instant::now())
        .remove(0);
    let failed = Err(Failure::Failed("Approvals isn't running right now.".into()));
    bench.held.landed(&start, failed, Instant::now());
    let shown = bench.view();
    assert_eq!(
        shown.content,
        Content::Failed("Approvals isn't running right now.".into())
    );
    assert!(shown.notices.is_empty(), "said once");
    assert!(bench.held.retry(&bench.query));
    assert_eq!(bench.view().content, Content::Reading);

    let empty = recorded(
        fixture!("answer-history-v1.1/empty.json"),
        "nothing answered yet",
    );
    let mut bench = Bench::one(empty);
    assert_eq!(bench.view().content, Content::Empty);
    bench.narrowed = true;
    assert_eq!(bench.view().content, Content::NoMatches);
}

#[test]
fn a_list_is_narrowed_to_any_fonso_whose_name_came() {
    let bench = whole();
    let name =
        |list: Vec<(String, String)>| list.into_iter().map(|(_, name)| name).collect::<Vec<_>>();
    assert_eq!(name(fonsos(&bench.held, None)), ["Cedar", "Marble"]);
    assert_eq!(
        name(fonsos(&bench.held, Some("agent-birch"))),
        ["A Fonso", "Cedar", "Marble"]
    );
}

#[test]
fn a_deletion_names_one_computer_and_says_what_became_of_it() {
    assert_ne!(delete_operation(&HERE), delete_operation(&studio()));
    assert_eq!(delete_operation(&studio()).kind, "consent.history_delete");
    assert!(delete_words("Studio").starts_with("All answers kept on Studio are deleted."));
    assert_eq!(delete_failed(&Deletion::Deleted), None);
    let declined = delete_failed(&Deletion::Declined).unwrap();
    assert!(declined.ends_with("so nothing was deleted."));
    let unknown = delete_failed(&Deletion::Unknown).unwrap();
    assert!(!unknown.contains("othing was deleted"), "{unknown}");
}
