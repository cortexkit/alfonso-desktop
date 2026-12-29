//! Budgets in Analytics: the rows' sources, the By computer section, the
//! ended periods, the sync notice and the reset note.

use serde_json::{Value, json};

use super::computers::{Amount, Machine, Reported, RowGap};
use super::sync::Sync;
use super::*;
use crate::wire::settings::Show;

/// 2 Jan 2026, 10:33 UTC: inside the samples' day and month.
const NOW: i64 = 1_767_350_000_000;
/// The samples' day and month resets.
const DAY_RESET: i64 = 1_767_398_400_000;
const MONTH_RESET: i64 = 1_769_904_000_000;
/// When the samples' other computer last reported: 2 Jan 2026, 08:00 UTC.
const WRITTEN: i64 = 1_767_340_800_000;
const LOCAL: &str = "00000000000000000000000000000001";
const REMOTE: &str = "00000000000000000000000000000002";
const DOLLAR: u64 = 1_000_000_000;

fn reply(name: &str) -> Value {
    let text = match name {
        "local" => fixture!("budget-fleet-v1/status-local.reply.json"),
        "in-period" => fixture!("budget-fleet-v1/status-in-period.reply.json"),
        "limits-differ" => fixture!("budget-fleet-v1/status-limits-differ.reply.json"),
        "stale-rollover" => fixture!("budget-fleet-v1/status-stale-rollover.reply.json"),
        other => panic!("no sample {other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn status_of(reply: &Value) -> Status {
    wire::status_reply(&serde_json::to_vec(reply).unwrap())
        .unwrap()
        .0
}

/// A sample with a change made to its reply's result. Every change is a
/// synthetic extension of an unchanged recording.
fn edited(name: &str, change: impl FnOnce(&mut Value)) -> Status {
    let mut reply = reply(name);
    change(&mut reply["result"]);
    status_of(&reply)
}

fn sample(name: &str) -> Status {
    edited(name, |_| {})
}

/// What the page says is set differently on `machine`, whose settings aren't
/// known to hold a time zone of their own.
fn quiet_words(machine: &Machine) -> Vec<String> {
    let said = machine.set_differently(false);
    said.into_iter().map(|(words, _)| words).collect()
}

fn computer(id: &str, this: bool, written_at_ms: Value) -> Value {
    json!({
        "computer": id, "this": this, "written_at_ms": written_at_ms,
        "stale": false, "limits_match": true
    })
}

fn named(id: &str, name: &str) -> Named {
    Named {
        id: id.into(),
        name: name.into(),
        about: None,
        provider: None,
    }
}

fn show(effective: Value) -> Show {
    serde_json::from_value(json!({
        "module_id": "astrocyte", "base_generation": 1, "effective": effective,
        "sources": {}, "layers": [], "stamped": true
    }))
    .unwrap()
}

struct Case<'a> {
    status: Status,
    base: Base<'a>,
    held: Vec<Edit>,
    agents: Vec<Named>,
    now: i64,
    viewer_zone: &'a str,
}

impl<'a> Case<'a> {
    fn new(status: Status) -> Self {
        Self {
            status,
            base: Base::Unread,
            held: Vec::new(),
            agents: Vec::new(),
            now: NOW,
            viewer_zone: "Europe/Istanbul",
        }
    }

    fn shown(&self) -> Shown {
        let read = Ok(wire::Read {
            status: self.status.clone(),
            events: Vec::new(),
            cursor: None,
            unreadable: Vec::new(),
        });
        let none: [Named; 0] = [];
        let open = |_: &str| false;
        let inputs = Inputs {
            read: Some(&read),
            events: &[],
            agents: &self.agents,
            every_agent: &self.agents,
            projects: &none,
            sign_ins: &none,
            every_sign_in: &none,
            held: &self.held,
            open_cards: &open,
            now: self.now,
            zone: Zone::Utc,
        };
        let budget = BudgetInputs {
            base: self.base,
            viewer_zone: self.viewer_zone,
            computers: &crate::computer_labels::Machines::default(),
        };
        match budgets(&inputs, &budget) {
            Page::Shown(shown) => *shown,
            other => panic!("not shown: {other:?}"),
        }
    }

    fn budget(&self) -> Budget {
        self.shown().budget.expect("Budgets adds its own part")
    }
}

fn counted(amount: &Amount) -> Option<u64> {
    amount.report().map(wire::Report::counted_nanos)
}

fn names(budget: &Budget) -> Vec<&str> {
    budget
        .computers
        .rows
        .iter()
        .map(|row| row.name.as_str())
        .collect()
}

#[test]
fn the_trackers_reported_zero_is_not_a_missing_report_at_rollover() {
    let read = |body: &str| {
        let (status, issues) = wire::status_reply(body.as_bytes()).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        Case::new(status).budget()
    };
    let local = read(fixture!("budget-fleet-v1.1/status-local.reply.json"));
    assert!(!local.computers.section && local.gaps.is_empty());
    for (body, differs, rollover) in [
        (
            fixture!("budget-fleet-v1.1/status-in-period.reply.json"),
            false,
            false,
        ),
        (
            fixture!("budget-fleet-v1.1/status-limits-differ.reply.json"),
            true,
            false,
        ),
        (
            fixture!("budget-fleet-v1.1/status-stale-rollover.reply.json"),
            true,
            true,
        ),
    ] {
        let budget = read(body);
        assert!(budget.gaps.is_empty(), "{:?}", budget.gaps);
        assert_eq!(
            names(&budget),
            ["This computer", "Workshop Desk", "Another computer"]
        );
        let [here, named, unnamed] = budget.computers.rows.as_slice() else {
            unreachable!()
        };
        assert_eq!(named.limits_match, Some(!differs));
        assert_eq!(named.stale, Some(rollover));
        assert_eq!(counted(&named.month), Some(4 * DOLLAR));
        assert_eq!(counted(&unnamed.month), Some(0));
        assert!(unnamed.details());
        if rollover {
            assert_eq!(counted(&here.day), Some(0));
            assert_eq!(named.day, Amount::Missing);
            assert_eq!(unnamed.day, Amount::Missing);
            assert!(named.month_only && unnamed.month_only);
        } else {
            assert_eq!(counted(&named.day), Some(4 * DOLLAR));
            assert_eq!(counted(&unnamed.day), Some(0));
            assert!(!named.month_only && !unnamed.month_only);
        }
    }
}

#[test]
fn the_trackers_declaration_supplies_the_unset_budget_rules() {
    let declaration: Value =
        serde_json::from_str(fixture!("settings-declaration-v1/schema.json")).unwrap();
    let schema = crate::wire::settings::decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": settings::MODULE, "schema_digest": "sample", "schema": declaration
        }))
        .unwrap(),
    )
    .unwrap();
    let empty = show(json!({}));
    let base = Base::Read {
        show: &empty,
        schema: Some(&schema),
    };
    for (path, default, alternative) in [
        (settings::AT_LIMIT, "refuse", "card"),
        (settings::WHEN_UNREACHABLE, "keep_going", "stop"),
    ] {
        let field = crate::panes::settings::editing::known_field(&schema, path).unwrap();
        assert_eq!(field.layers, ["user"]);
        assert_eq!(field.choices, [json!(default), json!(alternative)]);
        assert_eq!(base.word(path), Some(Some(default)));
    }
}

/// The four published samples: $7/$7, $11/$11, $11/$11 and $0/$9 overall.
#[test]
fn the_published_samples_show_their_totals_and_each_computer() {
    let local = Case::new(sample("local"));
    let shown = local.shown();
    assert_eq!(shown.overall[0].day.words(), "$7.00 of $12.00");
    assert_eq!(shown.overall[0].month.words(), "$7.00 of $30.00");
    let budget = shown.budget.unwrap();
    let computers = &budget.computers;
    assert!(computers.known && !computers.second);
    assert!(!computers.section && !computers.across && computers.rows.is_empty());
    assert!(budget.gaps.is_empty(), "{:?}", budget.gaps);
    assert_eq!(budget.sync, None, "keep going says nothing of syncing");

    for name in ["in-period", "limits-differ"] {
        let case = Case::new(sample(name));
        let shown = case.shown();
        assert_eq!(shown.overall[0].day.words(), "$11.00 of $12.00", "{name}");
        assert_eq!(shown.overall[0].month.words(), "$11.00 of $30.00", "{name}");
        let budget = shown.budget.unwrap();
        let computers = &budget.computers;
        assert!(computers.known && computers.second, "{name}");
        assert!(computers.section && computers.across, "{name}");
        assert_eq!(names(&budget), ["This computer", "Another computer"]);
        let [this, other] = computers.rows.as_slice() else {
            panic!("{name}: {:?}", computers.rows)
        };
        assert!(this.this && !other.this);
        assert_eq!(this.id.as_deref(), Some(LOCAL));
        for row in [this, other] {
            assert!(row.details() && row.gap.is_none(), "{name}");
            assert!(!row.month_only && !row.excluded, "{name}");
        }
        assert_eq!(counted(&this.day), Some(7 * DOLLAR));
        assert_eq!(counted(&this.month), Some(7 * DOLLAR));
        assert_eq!(counted(&other.day), Some(4 * DOLLAR));
        assert_eq!(counted(&other.month), Some(4 * DOLLAR));
        assert_eq!(this.reported, Reported::Unknown, "its own time is null");
        assert!(
            matches!(other.reported, Reported::At(ms) if (WRITTEN..=WRITTEN + 2).contains(&ms)),
            "{name}: {:?}",
            other.reported
        );
        assert_eq!(other.stale, Some(false));
        assert!(budget.gaps.is_empty(), "{name}: {:?}", budget.gaps);
        let differ = name == "limits-differ";
        assert_eq!(other.limits_match, Some(!differ));
        assert_eq!(
            other.limits_differ_words(),
            differ.then(|| "Limits differ on Another computer.".to_owned())
        );
        assert_eq!(this.limits_differ_words(), None);
    }

    // The other computer is absent today and counts $4 this month: no gap
    // notice, and it counts this month, but not today.
    let mut rollover = Case::new(sample("stale-rollover"));
    rollover.now = 1_767_400_000_000;
    let shown = rollover.shown();
    assert_eq!(shown.overall[0].day.words(), "$0.00 of $12.00");
    assert_eq!(shown.overall[0].month.words(), "$9.00 of $30.00");
    let budget = shown.budget.unwrap();
    assert!(budget.gaps.is_empty(), "{:?}", budget.gaps);
    let other = &budget.computers.rows[1];
    assert_eq!(other.day, Amount::Missing);
    assert_eq!(counted(&other.month), Some(4 * DOLLAR));
    assert_eq!(counted(&budget.computers.rows[0].day), Some(0));
    assert_eq!(other.stale, Some(true), "stale, and still counted");
    assert!(other.month_only && !other.excluded);
    assert_eq!(
        other.month_only_words(rollover.now, Zone::Utc).as_deref(),
        Some(
            "Yesterday\u{2019}s report from Another computer still counts this month, but not today."
        )
    );
    // Two days on, the report is no longer yesterday's.
    assert_eq!(
        other
            .month_only_words(rollover.now + 2 * 86_400_000, Zone::Utc)
            .as_deref(),
        Some("The report from Another computer still counts this month, but not today.")
    );
}

/// A status from before fleets, through the pre-fleet samples, and a fleet
/// status of this computer alone, which still has real sync values.
#[test]
fn no_computers_show_before_fleets_or_with_this_computer_alone() {
    // Read as the Spending page's own tests read the pre-fleet samples.
    let status = |name: &str| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/budget-owner-v1.2");
        wire::status_reply(&std::fs::read(dir.join(name)).unwrap())
            .unwrap()
            .0
    };
    for name in ["status-day-one.reply.json", "status-crossed.reply.json"] {
        let budget = Case::new(status(name)).budget();
        let computers = &budget.computers;
        assert!(!computers.known && !computers.second, "{name}");
        assert!(
            !computers.section && !computers.across && computers.rows.is_empty(),
            "{name}"
        );
        assert!(budget.gaps.is_empty(), "{name}: {:?}", budget.gaps);
        assert_eq!(budget.sync, None, "{name}");
    }
    let stop = Case::new(edited("local", |result| {
        result["when_unreachable"] = json!("stop");
    }));
    let budget = stop.budget();
    assert!(!budget.computers.section && !budget.computers.across);
    assert_eq!(budget.sync, Some(Sync::NotYet));
}

#[test]
fn this_computer_is_known_only_from_one_marker_on_an_id_listed_once() {
    let unknown = |budget: &Budget, rows: usize| {
        let computers = &budget.computers;
        assert!(!computers.known && !computers.second && !computers.across);
        assert!(computers.section, "readable cells still show");
        assert_eq!(computers.rows.len(), rows);
        assert!(computers.rows.iter().all(|row| !row.this));
        assert!(
            computers
                .rows
                .iter()
                .all(|row| row.name == computers::ANOTHER_COMPUTER)
        );
        assert_eq!(budget.gaps, [Gap::Unclassified], "one note at its head");
    };
    for marks in [[false, false], [true, true]] {
        let budget = Case::new(edited("in-period", |result| {
            result["computers"][0]["this"] = json!(marks[0]);
            result["computers"][1]["this"] = json!(marks[1]);
        }))
        .budget();
        unknown(&budget, 2);
        // The reply's order, and the readable amounts and Details.
        let ids: Vec<_> = budget
            .computers
            .rows
            .iter()
            .map(|row| row.id.as_deref())
            .collect();
        assert_eq!(ids, [Some(LOCAL), Some(REMOTE)]);
        assert_eq!(counted(&budget.computers.rows[0].day), Some(7 * DOLLAR));
        assert!(budget.computers.rows[1].details());
    }
    // One id listed as this computer and as another.
    let budget = Case::new(edited("in-period", |result| {
        let mut again = result["computers"][0].clone();
        again["this"] = json!(false);
        result["computers"].as_array_mut().unwrap().push(again);
    }))
    .budget();
    unknown(&budget, 2);
    let twice = &budget.computers.rows[0];
    assert_eq!(twice.gap, Some(RowGap::Duplicate));
    assert_eq!(counted(&twice.month), Some(7 * DOLLAR));
    // A marker that isn't true or false says nothing.
    let budget = Case::new(edited("in-period", |result| {
        result["computers"][0]["this"] = json!("yes");
    }))
    .budget();
    unknown(&budget, 2);
    // This computer alone, without its marker.
    let budget = Case::new(edited("local", |result| {
        result["computers"][0]["this"] = json!(false);
    }))
    .budget();
    unknown(&budget, 1);
}

#[test]
fn this_computer_comes_first_and_others_keep_their_names_as_sent() {
    let budget = Case::new(edited("in-period", |result| {
        let computers = result["computers"].as_array_mut().unwrap();
        computers[0]["name"] = json!("Desk");
        computers[1]["name"] = json!("Studio");
        computers.reverse();
    }))
    .budget();
    assert_eq!(names(&budget), ["This computer", "Studio"]);
    assert_eq!(budget.computers.rows[0].id.as_deref(), Some(LOCAL));

    // Two computers may share a name: each is its own row, by its id, which
    // its label shows.
    let third = "aaaaaaaa000000000000000000000003";
    let budget = Case::new(edited("in-period", |result| {
        result["computers"][1]["name"] = json!("Studio");
        let mut other = computer(third, false, json!(WRITTEN));
        other["name"] = json!("Studio");
        result["computers"].as_array_mut().unwrap().push(other);
        for period in ["day", "month"] {
            result["overall"][period]["by_computer"][third] =
                json!({"priced_nanos": 0, "held_nanos": 0, "estimated_nanos": 0});
        }
    }))
    .budget();
    assert_eq!(
        names(&budget),
        [
            "This computer",
            "Studio \u{b7} 00000000000000000000000000000002",
            "Studio \u{b7} aaaaaaaa"
        ]
    );
    let ids: Vec<_> = budget
        .computers
        .rows
        .iter()
        .map(|row| row.id.as_deref())
        .collect();
    assert_eq!(ids, [Some(LOCAL), Some(REMOTE), Some(third)]);
    assert!(budget.gaps.is_empty(), "{:?}", budget.gaps);

    // A blank name is no name.
    let budget = Case::new(edited("in-period", |result| {
        result["computers"][1]["name"] = json!("  ");
    }))
    .budget();
    assert_eq!(names(&budget), ["This computer", "Another computer"]);
}

#[test]
fn a_computer_says_what_is_set_differently_there_and_warns_only_about_limits() {
    let words = |at: usize, limits_match: bool, differs: Option<Value>| {
        let status = edited("in-period", |result| {
            let entry = &mut result["computers"][at];
            entry["name"] = json!("Test VM");
            entry["limits_match"] = json!(limits_match);
            if let Some(differs) = differs {
                entry["differs"] = differs;
            }
        });
        let budget = Case::new(status).budget();
        let machine = &budget.computers.rows[at];
        (machine.limits_differ_words(), quiet_words(machine))
    };
    let warning = Some("Limits differ on Test VM.".to_owned());
    let at_limit = json!({"what": "at_limit", "here": "card", "there": "refuse"});

    // Only how it acts differs: the same amounts are no reason to warn.
    assert_eq!(
        words(1, false, Some(json!([at_limit]))),
        (
            None,
            vec!["At a limit, Test VM stops paid work. This computer asks you first.".to_owned()]
        )
    );
    assert_eq!(
        words(
            1,
            false,
            Some(json!([
                {"what": "limits"},
                {"what": "at_limit", "here": "refuse", "there": "card"},
                {"what": "when_unreachable", "here": "keep_going", "there": "stop"},
                {"what": "time_zone", "here": "Europe/Madrid", "there": "Europe/London"},
            ]))
        ),
        (
            warning.clone(),
            vec![
                "At a limit, Test VM asks you first. This computer stops paid work.".to_owned(),
                "If spending can\u{2019}t be checked, Test VM stops paid work. \
                 This computer goes on."
                    .to_owned(),
                "A day on Test VM starts at another hour. \
                 It uses the time zone Europe/London."
                    .to_owned(),
            ]
        )
    );
    assert_eq!(
        words(
            1,
            true,
            Some(json!([{"what": "when_unreachable", "here": "stop", "there": "keep_going"}]))
        ),
        (
            None,
            vec![
                "If spending can\u{2019}t be checked, Test VM goes on. \
                 This computer stops paid work."
                    .to_owned()
            ]
        )
    );
    // An older service names nothing, and a newer one something unknown.
    assert_eq!(words(1, false, None), (warning.clone(), vec![]));
    assert_eq!(
        words(1, false, Some(json!([{"what": "currency"}]))),
        (warning, vec![])
    );
    assert_eq!(words(1, true, Some(json!([]))), (None, vec![]));
    // This computer isn't compared with itself.
    assert_eq!(words(0, false, Some(json!([at_limit]))), (None, vec![]));
}

/// The Spending Tracker's own replies, with every difference it names.
#[test]
fn published_differences_read_as_the_sentences_under_the_computers() {
    use super::media::test_data::published;
    let pack = (
        "budget-fleet-v1.4",
        "b241cb640f71ac657dd66c3ee25a9cf7e4d0bf97408d6d924e32ac5d076b83b5",
    );
    const DIFFER: &str = "Limits differ on Workshop Desk.";
    const ASKS_HERE: &str =
        "At a limit, Workshop Desk stops paid work. This computer asks you first.";
    const ASKS_THERE: &str =
        "At a limit, Workshop Desk asks you first. This computer stops paid work.";
    const STOPS: &str = "If spending can\u{2019}t be checked, Workshop Desk stops paid work. \
                         This computer goes on.";
    const DAY: &str = "A day on Workshop Desk starts at another hour. \
                       It uses the time zone Europe/London.";
    let cases: [(&str, Option<&str>, &[&str]); 8] = [
        ("same", None, &[]),
        ("amounts-differ", Some(DIFFER), &[]),
        ("at-limit-differs", None, &[ASKS_HERE]),
        ("when-unreachable-differs", None, &[STOPS]),
        ("time-zone-differs", None, &[DAY]),
        ("several-differ", Some(DIFFER), &[ASKS_THERE, STOPS, DAY]),
        // All that is known of these two is that something differs.
        ("unknown-choice", Some(DIFFER), &[]),
        ("older-tracker", Some(DIFFER), &[]),
    ];
    for (name, warning, quiet) in cases {
        let bytes = published(pack, &format!("status-{name}.reply.json"));
        let (status, unreadable) = wire::status_reply(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{name}: {unreadable:?}");
        let budget = Case::new(status).budget();
        let [this, other] = budget.computers.rows.as_slice() else {
            panic!("{name}: {:?}", budget.computers.rows)
        };
        assert_eq!(other.limits_differ_words().as_deref(), warning, "{name}");
        assert_eq!(quiet_words(other), quiet, "{name}");
        assert_eq!(this.limits_differ_words(), None, "{name}");
        assert!(quiet_words(this).is_empty(), "{name}");
    }
}

/// The Spending Tracker's recordings of a computer whose record can't be
/// read, of one whose earlier record could, and of one that only sleeps.
#[test]
fn a_computer_whose_spending_cant_be_read_is_told_from_one_with_an_old_report() {
    use super::media::test_data::published;
    let read = |name: &str, change: &dyn Fn(&mut Value)| {
        let pack = (
            "budget-fleet-v1.6-pretag",
            "3783918671aff3f7907c253ed6b265bff63aee50156b7d3ac06147b6b46605d2",
        );
        let bytes = published(pack, &format!("status-{name}.reply.json"));
        let mut reply: Value = serde_json::from_slice(&bytes).unwrap();
        change(&mut reply["result"]);
        let (status, issues) = wire::status_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert!(issues.is_empty(), "{name}: {issues:?}");
        Case::new(status)
    };
    const UNREAD: &str = "Its spending can\u{2019}t be read. Update CortexKit on both computers.";
    let said = |machine: &Machine| machine.report_words(NOW, Zone::Utc);

    let shown = read("unreadable-computer", &|_| {}).shown();
    let without = "Without 1 computer whose spending can\u{2019}t be read.";
    assert_eq!(shown.overall[0].without.as_deref(), Some(without));
    assert!(shown.alfonsos.iter().all(|row| row.without.is_none()));
    let budget = shown.budget.unwrap();
    assert_eq!(names(&budget), ["This computer", "Another computer"]);
    let [this, other] = budget.computers.rows.as_slice() else {
        panic!("{:?}", budget.computers.rows)
    };
    assert_eq!((said(this), said(other).as_deref()), (None, Some(UNREAD)));
    assert_eq!(
        (&other.day, &other.month),
        (&Amount::Missing, &Amount::Missing)
    );
    assert_eq!((other.notes(), other.excluded_words()), (vec![], None));
    assert!(budget.gaps.is_empty(), "{:?}", budget.gaps);

    // It goes by the name that Connected Devices has for it.
    let status = read("unreadable-computer", &|_| {}).status;
    let known = [(LOCAL, "Studio Desk"), (REMOTE, "Workshop Desk")];
    let called = crate::computer_labels::Names::new(
        Some(LOCAL),
        known.map(|(id, name)| crate::computer_labels::Known {
            id,
            name: Some(name),
            live: true,
        }),
    );
    let ids = known.map(|(id, _)| (id.to_owned(), id.to_owned()));
    let called = crate::computer_labels::Machines::new(
        &called,
        ids.iter().map(|(a, b)| (a.as_str(), b.as_str())),
    );
    let found = computers::computers(&status, &called, (false, false), &mut Vec::new());
    assert_eq!(found.rows[1].name, "Workshop Desk");
    assert!(found.rows[1].unread);

    // Two of them, and one line for both.
    let two = read("unreadable-computer", &|result| {
        let mut third = result["computers"][1].clone();
        third["computer"] = json!("00000000000000000000000000000003");
        result["computers"].as_array_mut().unwrap().push(third);
    });
    assert_eq!(
        two.shown().overall[0].without.as_deref(),
        Some("Without 2 computers whose spending can\u{2019}t be read.")
    );

    // An old report keeps its words, and what it last said still counts.
    let old = |name: &str, change: &dyn Fn(&mut Value)| {
        let shown = read(name, change).shown();
        assert_eq!(shown.overall[0].without, None, "{name}");
        let budget = shown.budget.unwrap();
        assert!(budget.gaps.is_empty(), "{name}: {:?}", budget.gaps);
        let others = budget.computers.rows[1..].to_vec();
        for other in &others {
            assert_eq!(other.stale, Some(true), "{name}");
            let words = said(other).unwrap();
            assert!(
                words.starts_with("Out of date \u{b7} Last report "),
                "{words}"
            );
        }
        others
    };
    let kept = old("unreadable-after-a-readable-record", &|_| {});
    assert_eq!(counted(&kept[0].month), Some(3 * DOLLAR));
    let slept = old("sleeping-computer", &|_| {});
    assert_eq!(slept.len(), 2);
    assert_eq!(counted(&slept[0].month), Some(3 * DOLLAR));
    assert!(slept.iter().all(|other| other.month_only));

    // Neither the mark nor the missing amounts alone make one: a zone says
    // that its record was read, and a tracker from before zones names none.
    old("unreadable-computer", &|result| {
        result["computers"][1]["time_zone"] = json!("Europe/Madrid");
    });
    old("unreadable-computer", &|result| {
        let here = result["computers"][0].as_object_mut().unwrap();
        here.remove("time_zone");
    });
}

#[test]
fn a_recent_report_can_be_missing_from_either_or_both_totals() {
    for (periods, expected) in [
        (vec!["day"], "Not all computers are included today"),
        (vec!["month"], "Not all computers are included this month"),
        (vec!["day", "month"], "Not all computers are included"),
        (vec![], "Across computers"),
    ] {
        let shown = Case::new(edited("in-period", |result| {
            let other = &mut result["computers"][1];
            other["stale"] = json!(false);
            other["differs"] =
                json!([{"what":"time_zone", "here":"Europe/Madrid", "there":"Etc/UTC"}]);
            for period in periods {
                let column = &mut result["overall"][period];
                column["by_computer"]
                    .as_object_mut()
                    .unwrap()
                    .remove(REMOTE)
                    .unwrap();
                column["priced_nanos"] = json!(5 * DOLLAR);
            }
        }))
        .shown();
        assert_eq!(shown.overall[0].about.as_deref(), Some(expected));
    }
}

#[test]
fn a_computer_listed_twice_keeps_one_row_and_claims_none_of_its_facts() {
    let budget = Case::new(edited("in-period", |result| {
        let again = result["computers"][1].clone();
        result["computers"].as_array_mut().unwrap().push(again);
    }))
    .budget();
    let computers = &budget.computers;
    assert!(computers.known, "this computer is still told apart");
    assert!(!computers.second && !computers.across, "no subtitle");
    assert!(computers.section);
    let [_, twice] = computers.rows.as_slice() else {
        panic!("{:?}", computers.rows)
    };
    assert_eq!(twice.gap, Some(RowGap::Duplicate));
    assert_eq!(counted(&twice.day), Some(4 * DOLLAR));
    assert_eq!(counted(&twice.month), Some(4 * DOLLAR));
    assert_eq!(twice.reported, Reported::Unknown);
    assert_eq!((twice.stale, twice.limits_match), (None, None));
    assert_eq!(twice.limits_differ_words(), None);
    assert!(
        budget.gaps.is_empty(),
        "the sums still match: {:?}",
        budget.gaps
    );
}

#[test]
fn a_report_from_an_unlisted_computer_is_never_a_row_and_is_flagged_by_the_total() {
    let orphan = |result: &mut Value| {
        result["overall"]["day"]["by_computer"]["99"] =
            json!({"priced_nanos": DOLLAR, "held_nanos": 0, "estimated_nanos": 0});
        result["overall"]["day"]["by_computer"]["98"] = json!({"priced_nanos": 0});
    };
    let case = Case::new(edited("in-period", orphan));
    let shown = case.shown();
    assert_eq!(shown.overall[0].day.words(), "$11.00 of $12.00");
    let budget = shown.budget.unwrap();
    assert_eq!(budget.computers.rows.len(), 2);
    assert_eq!(budget.gaps, [Gap::UnlistedComputer(Span::Day)], "once");

    // With the section hidden, the notice still shows by the total, once.
    let budget = Case::new(edited("local", orphan)).budget();
    assert!(!budget.computers.section && budget.computers.rows.is_empty());
    assert_eq!(budget.gaps, [Gap::UnlistedComputer(Span::Day)]);
}

/// In-period with the other computer's day report removed: the published
/// $11 still shows beside the gap notice. The $7 in the breakdown would
/// give the bar a different colour, and a past refusal would turn it red.
#[test]
fn a_breakdown_that_does_not_add_up_never_replaces_the_total() {
    let budget_case = Case::new(edited("in-period", |result| {
        let day = &mut result["overall"]["day"];
        day["by_computer"].as_object_mut().unwrap().remove(REMOTE);
        day["reached"] = json!(true);
    }));
    let shown = budget_case.shown();
    let overall = &shown.overall[0];
    assert_eq!(overall.day.words(), "$11.00 of $12.00");
    assert!(!overall.day.reached);
    assert_eq!(overall.day.bar.unwrap().tone, Tone::Near);
    assert_eq!(overall.mark, None);
    let budget = shown.budget.unwrap();
    assert_eq!(budget.gaps, [Gap::Breakdown(Span::Day)]);
    let other = &budget.computers.rows[1];
    assert_eq!(other.day, Amount::Missing);
    assert_eq!(counted(&other.month), Some(4 * DOLLAR));
    assert!(!other.month_only, "the day's reports don't account for it");
    assert!(!other.excluded);
}

/// A reported zero is $0.00; no report is a dash. Neither claims that the
/// computer never reported.
#[test]
fn a_reported_zero_is_an_amount_and_no_report_is_a_dash() {
    let zero = json!({"priced_nanos": 0, "held_nanos": 0, "estimated_nanos": 0});
    let budget = Case::new(edited("local", |result| {
        result["computers"]
            .as_array_mut()
            .unwrap()
            .push(computer(REMOTE, false, json!(WRITTEN)));
        for period in ["day", "month"] {
            result["overall"][period]["by_computer"][REMOTE] = zero.clone();
        }
    }))
    .budget();
    let other = &budget.computers.rows[1];
    assert_eq!(counted(&other.day), Some(0));
    assert!(other.details());
    assert!(budget.gaps.is_empty());

    let budget = Case::new(edited("local", |result| {
        result["computers"]
            .as_array_mut()
            .unwrap()
            .push(computer(REMOTE, false, json!(WRITTEN)));
    }))
    .budget();
    let other = &budget.computers.rows[1];
    assert_eq!(
        (&other.day, &other.month),
        (&Amount::Missing, &Amount::Missing)
    );
    assert!(!other.details(), "nothing to break down");
    assert_eq!(other.reported, Reported::At(WRITTEN));
    assert!(!other.excluded && other.excluded_words().is_none());
    assert!(budget.gaps.is_empty(), "the sums match: {:?}", budget.gaps);
}

/// The README's waiting state: another computer that hasn't reported, with
/// nothing from it in either breakdown, and both accounting for their
/// totals.
#[test]
fn no_report_yet_needs_every_waiting_condition() {
    let waiting = |result: &mut Value| {
        let mut portable = computer(REMOTE, false, Value::Null);
        portable["name"] = json!("Portable");
        result["computers"].as_array_mut().unwrap().push(portable);
    };
    let budget = Case::new(edited("local", waiting)).budget();
    assert!(budget.computers.second && budget.computers.across);
    let [this, portable] = budget.computers.rows.as_slice() else {
        panic!("{:?}", budget.computers.rows)
    };
    assert_eq!(this.reported, Reported::Unknown, "never this computer");
    assert!(!this.excluded);
    assert_eq!(portable.reported, Reported::NotYet);
    assert_eq!(
        portable.excluded_words().as_deref(),
        Some("The total does not include Portable.")
    );
    assert_eq!(
        (&portable.day, &portable.month),
        (&Amount::Missing, &Amount::Missing)
    );
    assert!(budget.gaps.is_empty());

    // The same computer while the reports don't add up to the totals.
    let budget = Case::new(edited("in-period", |result| {
        result["computers"][1]["written_at_ms"] = Value::Null;
        for period in ["day", "month"] {
            result["overall"][period]["by_computer"]
                .as_object_mut()
                .unwrap()
                .remove(REMOTE);
        }
    }))
    .budget();
    let other = &budget.computers.rows[1];
    assert!(!other.excluded && other.excluded_words().is_none());
    assert_eq!(other.reported, Reported::Unknown);
    assert_eq!(
        budget.gaps,
        [Gap::Breakdown(Span::Day), Gap::Breakdown(Span::Month)]
    );

    // And with a breakdown that can't be read.
    let budget = Case::new(edited("local", |result| {
        waiting(result);
        result["overall"]["day"]["by_computer"] = json!([]);
    }))
    .budget();
    let portable = &budget.computers.rows[1];
    assert!(!portable.excluded);
    assert_eq!(portable.reported, Reported::Unknown);
    assert_eq!(portable.day, Amount::Unknown);
    assert_eq!(budget.gaps, [Gap::UnreadableBreakdown(Span::Day)]);

    // And while this computer can't be told apart.
    let budget = Case::new(edited("local", |result| {
        waiting(result);
        result["computers"][0]["this"] = json!(false);
    }))
    .budget();
    assert!(budget.computers.rows.iter().all(|row| !row.excluded));
}

/// An ended day waits across its whole column; the month stays current.
#[test]
fn an_ended_period_waits_for_its_new_total_across_its_column() {
    let status = edited("in-period", |result| {
        let day = &mut result["overall"]["day"];
        day["by_computer"].as_object_mut().unwrap().remove(REMOTE);
        day["reached"] = json!(true);
    });
    let mut case = Case::new(status);
    case.agents = vec![named("absent", "Clio")];
    case.now = DAY_RESET - 1;
    let before = case.shown();
    assert!(before.held.is_some());
    let budget = before.budget.unwrap();
    assert_eq!(budget.waiting, (false, false));
    assert_eq!(budget.changes_at, Some(DAY_RESET));
    assert_eq!(budget.gaps, [Gap::Breakdown(Span::Day)]);

    case.now = DAY_RESET;
    let shown = case.shown();
    let overall = &shown.overall[0];
    assert!(overall.day.waiting);
    assert_eq!(overall.day.words(), WAITING);
    assert_eq!(overall.day.spent, Spent::Unavailable);
    assert_eq!(overall.day.limit, Some(1200), "the saved limit still shows");
    assert!(overall.day.bar.is_none() && !overall.day.reached);
    assert_eq!(overall.mark, None, "an ended day's reached is old");
    assert_eq!(overall.month.words(), "$11.00 of $30.00");
    assert!(!overall.month.waiting);
    // A row the reply doesn't list waits too, rather than reading $0.00.
    let absent = &shown.alfonsos[1];
    assert_eq!(absent.day.words(), WAITING);
    assert_eq!(absent.month.words(), "$0.00 no limit");
    let every = &shown.alfonsos[0];
    assert_eq!(every.day.spent, Spent::LimitOnly);
    assert!(!every.day.waiting);
    assert_eq!(shown.held, None, "an ended day's held money isn't today's");
    let budget = shown.budget.unwrap();
    assert_eq!(budget.waiting, (true, false));
    assert!(budget.gaps.is_empty(), "no notice for a waiting period");
    for row in &budget.computers.rows {
        assert_eq!(row.day, Amount::Waiting);
        assert!(row.month.report().is_some() && row.details());
        assert!(!row.month_only);
    }
    assert_eq!(budget.changes_at, Some(MONTH_RESET));
}

#[test]
fn the_reset_note_is_said_in_the_trackers_zone_or_not_at_all() {
    let budget = Case::new(sample("in-period")).budget();
    assert_eq!(
        budget.reset.as_deref(),
        Some("Daily reset at 00:00 \u{b7} UTC")
    );
    let viewer = crate::analytics::spend::zone();
    let mut case = Case::new(edited("in-period", |result| {
        result["time_zone"] = json!(viewer);
    }));
    case.viewer_zone = &viewer;
    let zone = if viewer == "UTC" {
        Zone::Utc
    } else {
        Zone::Local
    };
    assert_eq!(
        case.budget().reset,
        Some(format!(
            "Daily reset at {} \u{b7} {viewer}",
            crate::model::clock(DAY_RESET, zone)
        ))
    );
    let mut other = Case::new(edited("in-period", |result| {
        result["time_zone"] = json!("Pacific/Chatham");
    }));
    other.viewer_zone = "Europe/Istanbul";
    assert_eq!(other.budget().reset, None);
    let budget = Case::new(edited("in-period", |result| {
        result.as_object_mut().unwrap().remove("time_zone");
    }))
    .budget();
    assert_eq!(budget.reset, None);

    // A reset left out or not after the epoch drops only the note and its
    // wake: the totals stand, and nothing waits for a new total.
    for bad in [None, Some(json!(0)), Some(json!(-5))] {
        let mut case = Case::new(edited("in-period", |result| {
            let day = result["overall"]["day"].as_object_mut().unwrap();
            match &bad {
                None => {
                    day.remove("resets_at_ms");
                }
                Some(value) => {
                    day.insert("resets_at_ms".into(), value.clone());
                }
            }
        }));
        case.now = DAY_RESET + 1;
        let shown = case.shown();
        assert_eq!(shown.overall[0].day.words(), "$11.00 of $12.00", "{bad:?}");
        let budget = shown.budget.unwrap();
        assert_eq!(budget.reset, None, "{bad:?}");
        assert_eq!(budget.waiting, (false, false), "{bad:?}");
        assert_eq!(budget.changes_at, Some(MONTH_RESET), "{bad:?}");
        assert!(budget.gaps.is_empty(), "{bad:?}: {:?}", budget.gaps);
    }
}

fn stopped(change: impl FnOnce(&mut Value)) -> Status {
    edited("in-period", |result| {
        result["when_unreachable"] = json!("stop");
        change(result);
    })
}

#[test]
fn an_invalid_sync_time_is_not_evidence_that_work_has_stopped() {
    for bad in [i64::MIN, -1, 0, i64::MAX] {
        let budget = Case::new(stopped(|result| result["synced_at_ms"] = json!(bad))).budget();
        assert_eq!(budget.sync, Some(Sync::Unknown), "{bad}");
        assert_eq!(budget.changes_at, Some(DAY_RESET));
    }
}

#[test]
fn a_saturated_sum_cannot_validate_an_inconsistent_breakdown() {
    let budget = Case::new(edited("in-period", |result| {
        let day = &mut result["overall"]["day"];
        day["priced_nanos"] = json!(u64::MAX);
        day["by_computer"][LOCAL]["priced_nanos"] = json!(u64::MAX);
    }))
    .budget();
    assert_eq!(budget.gaps, [Gap::Breakdown(Span::Day)]);
}

#[test]
fn the_sync_notice_speaks_only_under_a_saved_stop() {
    let budget = Case::new(stopped(|_| {})).budget();
    assert_eq!(budget.sync, Some(Sync::NotYet));
    assert_eq!(
        Sync::NotYet.words(),
        "Not synced yet. Work covered by a regular spending limit stops until this computer syncs. \
         Media allowances alone use the last known totals."
    );
    assert_eq!(
        Sync::Lapsed.words(),
        "This computer hasn\u{2019}t synced for at least 60 seconds. Work covered by a regular \
         spending limit stops until this computer syncs. Media allowances alone use the last known totals."
    );
    assert_eq!(Sync::Unknown.words(), "Last sync unknown");
    assert_eq!(Sync::Unknown.rest(), None);

    // Left out, unreadable or in the future: unknown, never Not synced yet,
    // and never No report yet.
    for sent in [None, Some(json!("soon")), Some(json!(NOW + 1))] {
        let budget = Case::new(stopped(|result| match &sent {
            None => {
                result.as_object_mut().unwrap().remove("synced_at_ms");
            }
            Some(value) => result["synced_at_ms"] = value.clone(),
        }))
        .budget();
        assert_eq!(budget.sync, Some(Sync::Unknown), "{sent:?}");
        assert!(
            budget
                .computers
                .rows
                .iter()
                .all(|row| row.reported != Reported::NotYet),
            "{sent:?}"
        );
    }

    // The minute runs out at exactly 60,000 ms, with no new status, and
    // the other computer's own stale mark is untouched by it.
    let synced = NOW - 4 * 60_000;
    let mut case = Case::new(stopped(|result| {
        result["synced_at_ms"] = json!(synced);
    }));
    case.now = synced + 59_999;
    let budget = case.budget();
    assert_eq!(budget.sync, None);
    assert_eq!(budget.changes_at, Some(synced + 60_000));
    case.now = synced + 60_000;
    let budget = case.budget();
    assert_eq!(budget.sync, Some(Sync::Lapsed));
    assert_eq!(budget.computers.rows[1].stale, Some(false));
    assert_eq!(budget.changes_at, Some(DAY_RESET));

    // Keep going, or a word this app doesn't know, says nothing.
    for word in ["keep_going", "pause"] {
        let budget = Case::new(stopped(|result| {
            result["when_unreachable"] = json!(word);
        }))
        .budget();
        assert_eq!(budget.sync, None, "{word}");
    }
}

#[test]
fn settings_that_disagree_with_the_status_make_no_stop_claim() {
    let saying = |word: Option<&str>| {
        let mut limits = json!({});
        if let Some(word) = word {
            limits["when_unreachable"] = json!(word);
        }
        show(json!({"spend_limits": limits}))
    };
    let keep_going = saying(Some("keep_going"));
    let stop = saying(Some("stop"));
    let unset = saying(None);
    let schema = crate::wire::settings::decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "astrocyte", "schema_digest": "s",
            "schema": {"type": "object", "properties": {"spend_limits": {
                "type": "object", "properties": {"when_unreachable": {
                    "type": "string", "enum": ["keep_going", "stop"], "default": "keep_going"
                }}
            }}}
        }))
        .unwrap(),
    )
    .unwrap();
    let read = |show| Base::Read { show, schema: None };
    for (status, base, expected) in [
        (stopped(|_| {}), read(&keep_going), None),
        (sample("in-period"), read(&stop), None),
        (stopped(|_| {}), read(&stop), Some(Sync::NotYet)),
        // An unset value counts as the schema's default.
        (
            stopped(|_| {}),
            Base::Read {
                show: &unset,
                schema: Some(&schema),
            },
            None,
        ),
        (stopped(|_| {}), read(&unset), Some(Sync::NotYet)),
        // Settings not read don't silence the status.
        (stopped(|_| {}), Base::Unread, Some(Sync::NotYet)),
        (stopped(|_| {}), Base::Reading, Some(Sync::NotYet)),
    ] {
        let mut case = Case::new(status);
        case.base = base;
        assert_eq!(case.budget().sync, expected, "{base:?}");
    }

    // A choice the person holds but hasn't saved changes nothing.
    let key = settings::key();
    let mut case = Case::new(sample("in-period"));
    case.held = vec![key.edit(
        settings::WHEN_UNREACHABLE.into(),
        EditAction::Set(json!("stop")),
    )];
    assert_eq!(case.budget().sync, None);
    let mut case = Case::new(stopped(|_| {}));
    case.held = vec![key.edit(
        settings::WHEN_UNREACHABLE.into(),
        EditAction::Set(json!("keep_going")),
    )];
    assert_eq!(case.budget().sync, Some(Sync::NotYet));
}

/// The status says $12 is in force for the day; the settings say $10, or
/// $14. The row shows the status's limit and bar, before and during an
/// edit, while the edit starts from the settings.
#[test]
fn limits_in_force_come_from_the_status_and_an_edit_starts_from_the_settings() {
    for base_day in [10, 14] {
        let saved = show(json!({"spend_limits": {
            "overall": {"day_usd": base_day, "month_usd": 25},
            "alfonso_default": {"day_usd": 10},
        }}));
        let status = edited("local", |result| {
            result["alfonso_default"] = json!({"day_nanos": 20 * DOLLAR});
        });
        let mut case = Case::new(status);
        case.base = Base::Read {
            show: &saved,
            schema: None,
        };
        case.agents = vec![named("unlisted", "Clio")];
        let shown = case.shown();
        let overall = &shown.overall[0];
        assert_eq!(overall.limits(), (Some(1200), Some(3000)));
        assert_eq!(overall.day.words(), "$7.00 of $12.00");
        assert!((overall.day.bar.unwrap().part - 700. / 1200.).abs() < 1e-6);
        assert_eq!(overall.saved, (Some(base_day * 100), Some(2500)));
        assert_eq!(overall.fields, overall.saved);
        // The untouched month is written from the settings, never the
        // status's $30.
        assert_eq!(
            row_change(overall, (Some(1500), Some(2500))),
            Some(EditAction::Set(json!({"day_usd": 15, "month_usd": 25})))
        );
        let every = &shown.alfonsos[0];
        assert_eq!(every.limits(), (Some(2000), None), "the default in force");
        assert_eq!(every.saved, (Some(1000), None));
        let agent = &shown.alfonsos[1];
        assert_eq!(agent.limits(), (Some(2000), None));
        assert_eq!(agent.inherits, Some((Some(1000), None)), "the placeholder");
        assert_eq!((agent.saved, agent.fields), ((None, None), (None, None)));
        assert_eq!(shown.budget.unwrap().editing, Ok(()));

        // While a change is held, the row still shows what is in force.
        case.held = vec![settings::key().edit(
            settings::object(&Scope::Overall),
            settings::action(Some(1500), Some(2500)),
        )];
        let shown = case.shown();
        let overall = &shown.overall[0];
        assert!(overall.changed);
        assert_eq!(overall.limits(), (Some(1200), Some(3000)));
        assert_eq!(overall.day.bar.unwrap().tone, Tone::Room);
        assert_eq!(overall.fields, (Some(1500), Some(2500)));
        assert_eq!(overall.saved, (Some(base_day * 100), Some(2500)));
    }

    // Without the settings nothing is seeded, from the status or anywhere.
    for (base, why) in [
        (Base::Unread, base::BASE_UNREAD),
        (Base::Reading, base::READING_BASE),
    ] {
        let mut case = Case::new(sample("local"));
        case.base = base;
        let shown = case.shown();
        let overall = &shown.overall[0];
        assert_eq!(overall.limits(), (Some(1200), Some(3000)));
        assert_eq!(
            (overall.saved, overall.fields),
            ((None, None), (None, None))
        );
        let budget = shown.budget.unwrap();
        assert_eq!(budget.editing, Err(why));
        assert_eq!(budget.rules, None);
        assert_eq!(shown.ask_first, None);
    }
}

#[test]
fn the_rules_current_choices_come_from_the_settings_kept_as_written() {
    let card = show(json!({"spend_limits": {"at_limit": "card"}}));
    let mut case = Case::new(sample("local"));
    case.base = Base::Read {
        show: &card,
        schema: None,
    };
    let shown = case.shown();
    assert_eq!(shown.ask_first, Some(true), "the status says refuse");
    let rules = shown.budget.unwrap().rules.unwrap();
    assert_eq!(rules.at_limit.as_deref(), Some("card"));
    assert_eq!(rules.when_unreachable, None);

    let unknown = show(json!({"spend_limits": {
        "at_limit": "maybe", "when_unreachable": "wait"
    }}));
    case.base = Base::Read {
        show: &unknown,
        schema: None,
    };
    let shown = case.shown();
    assert_eq!(shown.ask_first, None);
    let rules = shown.budget.unwrap().rules.unwrap();
    assert_eq!(rules.at_limit.as_deref(), Some("maybe"));
    assert_eq!(rules.when_unreachable.as_deref(), Some("wait"));
}

#[test]
fn each_unreadable_part_is_one_gap_where_it_sits() {
    // A malformed day total keeps the month and its full bar, with one
    // notice by the day's total and no breakdown notice for it.
    let mut case = Case::new(edited("in-period", |result| {
        result["overall"]["day"]["held_nanos"] = json!(false);
        result["overall"]["month"]["reached"] = json!(true);
        result["overall"]["month"]["limit_nanos"] = json!(11 * DOLLAR);
    }));
    let shown = case.shown();
    assert_eq!(shown.overall[0].day.words(), "Amount unavailable");
    assert_eq!(shown.overall[0].month.words(), "$11.00 of $11.00");
    assert!(shown.overall[0].month.reached);
    assert_eq!(shown.budget.unwrap().gaps, [Gap::Total(Span::Day)]);

    // A named map that isn't an object is a gap, not an empty map; a row
    // that can't be read is left out with one notice; a row a readable map
    // doesn't list spent nothing.
    case.status = edited("in-period", |result| {
        result["alfonso"] = json!([]);
        result["project"] = json!({"broken": {"day": false}, "also": {"month": 1}});
    });
    case.agents = vec![named("absent", "Clio")];
    let shown = case.shown();
    assert_eq!(shown.alfonsos.len(), 1, "only the default");
    assert!(shown.projects.is_empty());
    assert_eq!(
        shown.budget.unwrap().gaps,
        [
            Gap::Unreadable(Section::Alfonsos),
            Gap::Skipped(Section::Projects, 2)
        ]
    );
    case.status = sample("in-period");
    let shown = case.shown();
    assert_eq!(shown.alfonsos[1].day.words(), "$0.00 no limit");
    assert!(shown.budget.unwrap().gaps.is_empty());
}

/// The Settings page keeps what it showed before Budgets: its rows start
/// from the status, show the held change, and have no Budgets part.
#[test]
fn the_settings_page_is_unchanged_by_budgets() {
    let status = sample("in-period");
    let read = Ok(wire::Read {
        status,
        events: Vec::new(),
        cursor: None,
        unreadable: Vec::new(),
    });
    let none: [Named; 0] = [];
    let open = |_: &str| false;
    let held = [settings::key().edit(
        settings::object(&Scope::Overall),
        settings::action(Some(1500), None),
    )];
    let inputs = Inputs {
        read: Some(&read),
        events: &[],
        agents: &none,
        every_agent: &none,
        projects: &none,
        sign_ins: &none,
        every_sign_in: &none,
        held: &held,
        open_cards: &open,
        now: DAY_RESET + 1,
        zone: Zone::Utc,
    };
    let Page::Shown(shown) = page(&inputs) else {
        panic!()
    };
    assert!(shown.budget.is_none());
    let overall = &shown.overall[0];
    assert_eq!(overall.saved, (Some(1200), Some(3000)));
    assert_eq!(overall.limits(), (Some(1500), None));
    assert_eq!(overall.day.words(), "$11.00 of $15.00");
    assert!(!overall.day.waiting);
}

/// Each data gap is said once, in its own words, where it sits: by the
/// totals led by its period, at the head of By computer, beside a row, or
/// at the start of a named section.
#[test]
fn each_gap_is_said_once_in_its_own_words_where_it_sits() {
    let totals = |budget: &Budget| budget.notices(GapPlace::Totals);
    let unread = |period: &str| {
        let period = period.to_owned();
        move |result: &mut Value| result["overall"][period.as_str()]["priced_nanos"] = json!("x")
    };
    let budget = Case::new(edited("in-period", unread("day"))).budget();
    assert_eq!(
        totals(&budget),
        ["Today \u{b7} This total couldn\u{2019}t be read."]
    );
    let budget = Case::new(edited("in-period", |result| {
        unread("day")(result);
        unread("month")(result);
    }))
    .budget();
    assert_eq!(
        totals(&budget),
        ["Today and this month \u{b7} This total couldn\u{2019}t be read."]
    );

    // A breakdown that doesn't add up, for the month alone.
    let budget = Case::new(edited("in-period", |result| {
        let month = &mut result["overall"]["month"]["by_computer"];
        month.as_object_mut().unwrap().remove(REMOTE);
    }))
    .budget();
    assert_eq!(
        totals(&budget),
        ["This month \u{b7} The amounts by computer don\u{2019}t add up to this total."]
    );

    // An unlisted computer's amount: its notice alone, not a second one
    // about the sum it leaves out of step.
    let budget = Case::new(edited("in-period", |result| {
        result["overall"]["day"]["by_computer"]["99"] =
            json!({"priced_nanos": DOLLAR, "held_nanos": 0, "estimated_nanos": 0});
    }))
    .budget();
    assert_eq!(
        totals(&budget),
        ["Today \u{b7} An amount couldn\u{2019}t be matched to a computer."]
    );

    // Both breakdowns unreadable: one notice for both periods, and dashes.
    let budget = Case::new(edited("in-period", |result| {
        for period in ["day", "month"] {
            result["overall"][period]["by_computer"] = json!([]);
        }
    }))
    .budget();
    assert_eq!(
        totals(&budget),
        ["Today and this month \u{b7} The breakdown by computer couldn\u{2019}t be read."]
    );
    assert!(
        budget
            .computers
            .rows
            .iter()
            .all(|row| row.notes().is_empty())
    );
    assert_eq!(budget.computers.rows[1].day, Amount::Unknown);

    // This computer can't be told apart: one note at the section's head.
    let budget = Case::new(edited("in-period", |result| {
        result["computers"][0]["this"] = json!(false);
    }))
    .budget();
    assert!(totals(&budget).is_empty());
    assert_eq!(
        budget.notices(GapPlace::Computers),
        ["The report doesn\u{2019}t identify this computer."]
    );

    // A computer listed twice, and one whose id can't be read: a note
    // beside each one's row, none by the totals.
    let budget = Case::new(edited("in-period", |result| {
        let computers = result["computers"].as_array_mut().unwrap();
        let again = computers[1].clone();
        computers.push(again);
        let mut nameless = computer(REMOTE, false, json!(WRITTEN));
        nameless["computer"] = json!(7);
        computers.push(nameless);
    }))
    .budget();
    let notes: Vec<_> = budget.computers.rows.iter().map(Machine::notes).collect();
    assert_eq!(
        notes,
        [
            vec![],
            vec!["This computer appears more than once in the report."],
            vec!["The report didn\u{2019}t identify this computer."],
        ]
    );

    // The named sections' notices, at the start of each.
    for (gap, words) in [
        (
            Gap::Skipped(Section::Projects, 1),
            "One entry couldn\u{2019}t be read.",
        ),
        (
            Gap::Skipped(Section::SignIns, 3),
            "3 entries couldn\u{2019}t be read.",
        ),
        (
            Gap::Unreadable(Section::Alfonsos),
            "This list couldn\u{2019}t be read.",
        ),
    ] {
        assert_eq!(gap.words(), words);
        let GapPlace::Section(section) = gap.place() else {
            panic!("{gap:?}")
        };
        let budget = Budget {
            gaps: vec![gap],
            ..Case::new(sample("local")).budget()
        };
        assert_eq!(budget.notices(GapPlace::Section(section)), [words]);
        assert!(totals(&budget).is_empty());
    }
}

/// A listed computer's own amount that can't be read is said on its row,
/// and by the total only while no rows show.
#[test]
fn an_unreadable_amount_is_said_on_its_row_or_by_the_total_when_no_row_shows() {
    let budget = Case::new(edited("in-period", |result| {
        result["overall"]["day"]["by_computer"][REMOTE]["priced_nanos"] = json!("x");
    }))
    .budget();
    assert!(budget.gaps.is_empty(), "{:?}", budget.gaps);
    let [here, other] = budget.computers.rows.as_slice() else {
        panic!("{:?}", budget.computers.rows)
    };
    assert_eq!(other.day, Amount::Unreadable);
    assert_eq!(counted(&other.month), Some(4 * DOLLAR));
    assert_eq!(other.notes(), [computers::AMOUNT_UNREAD]);
    assert!(here.notes().is_empty());
    assert!(!other.excluded && !other.month_only);

    // Only this computer is listed, so no row shows: by the total, once.
    let budget = Case::new(edited("local", |result| {
        result["overall"]["day"]["by_computer"][LOCAL]["held_nanos"] = json!(-1);
    }))
    .budget();
    assert!(!budget.computers.section);
    assert_eq!(
        budget.notices(GapPlace::Totals),
        ["Today \u{b7} The breakdown by computer couldn\u{2019}t be read."]
    );

    // Nothing is said of a period waiting for its new total.
    let mut case = Case::new(edited("in-period", |result| {
        result["overall"]["day"]["by_computer"][REMOTE]["priced_nanos"] = json!("x");
    }));
    case.now = DAY_RESET;
    let budget = case.budget();
    assert_eq!(budget.computers.rows[1].day, Amount::Waiting);
    assert!(budget.computers.rows[1].notes().is_empty());
    assert!(budget.gaps.is_empty());
}

/// Budgets words its rows and each other computer's report as its drawing
/// does; the Settings page keeps its own words.
#[test]
fn budgets_words_its_rows_and_each_report_time() {
    let mut case = Case::new(edited("in-period", |result| {
        result["alfonso_default"]["day_nanos"] = json!(5 * DOLLAR);
    }));
    case.agents = vec![named("a1", "Clio")];
    let shown = case.shown();
    assert_eq!(shown.overall[0].about.as_deref(), Some("Across computers"));
    assert_eq!(
        shown.alfonsos[0].about.as_deref(),
        Some("Default for those without their own budget")
    );
    assert_eq!(shown.alfonsos[1].about.as_deref(), Some("Uses the default"));
    let local = Case::new(sample("local")).shown();
    assert_eq!(local.overall[0].about, None, "no other computer counts");

    let budget = shown.budget.unwrap();
    let [here, other] = budget.computers.rows.as_slice() else {
        panic!("{:?}", budget.computers.rows)
    };
    assert_eq!(here.report_words(NOW, Zone::Utc), None);
    assert_eq!(
        other.report_words(NOW, Zone::Utc).as_deref(),
        Some("Reported today at 08:00")
    );
    let old = Case::new(edited("in-period", |result| {
        result["computers"][1]["stale"] = json!(true);
    }))
    .budget();
    assert_eq!(
        old.computers.rows[1]
            .report_words(NOW + 86_400_000, Zone::Utc)
            .as_deref(),
        Some("Out of date \u{b7} Last report yesterday at 08:00")
    );
}

/// The clock alone changes the page at the next reset or sync minute, and
/// a reset that has passed asks for a fresh reply.
#[test]
fn the_page_knows_when_the_clock_alone_changes_it_and_which_reset_has_passed() {
    let status = sample("in-period");
    assert_eq!(ended_reset(&status, DAY_RESET - 1), None);
    assert_eq!(ended_reset(&status, DAY_RESET), Some(DAY_RESET));
    assert_eq!(ended_reset(&status, MONTH_RESET), Some(MONTH_RESET));
    assert_eq!(changes_at(&status, Base::Unread, NOW), Some(DAY_RESET));
    assert_eq!(
        changes_at(&status, Base::Unread, NOW),
        Case::new(status.clone()).budget().changes_at
    );
    assert_eq!(changes_at(&status, Base::Unread, MONTH_RESET), None);
    let stop = edited("in-period", |result| {
        result["when_unreachable"] = json!("stop");
        result["synced_at_ms"] = json!(NOW - 59_999);
    });
    assert_eq!(changes_at(&stop, Base::Unread, NOW), Some(NOW + 1));
}
