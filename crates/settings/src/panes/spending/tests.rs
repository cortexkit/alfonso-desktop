use serde_json::json;

use super::foot::Saving;
use super::*;
use crate::model::SpendLimit;
use crate::wire::settings::{DraftKey, Level};

fn status(name: &str) -> Status {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/budget-owner-v1.2");
    wire::status_reply(&std::fs::read(dir.join(name)).unwrap())
        .unwrap()
        .0
}

fn named(id: &str, name: &str) -> Named {
    Named {
        id: id.into(),
        name: name.into(),
        about: None,
        provider: None,
    }
}

fn shown(read: &Result<wire::Read, Unread>, held: &[Edit], agents: &[Named]) -> Shown {
    let projects = [named("example-project", "alfonso-desktop")];
    let sign_ins = [named("example-sign-in", "OpenRouter")];
    let open = |id: &str| id == "example-card";
    let inputs = Inputs {
        read: Some(read),
        events: match read {
            Ok(read) => &read.events,
            Err(_) => &[],
        },
        agents,
        every_agent: agents,
        projects: &projects,
        sign_ins: &sign_ins,
        every_sign_in: &sign_ins,
        held,
        open_cards: &open,
        now: 1_767_268_900_000,
        zone: Zone::Utc,
    };
    match page(&inputs) {
        Page::Shown(shown) => *shown,
        other => panic!("not shown: {other:?}"),
    }
}

fn read_of(status: Status, events: Vec<Event>) -> Result<wire::Read, Unread> {
    Ok(wire::Read {
        status,
        events,
        cursor: None,
        unreadable: Vec::new(),
    })
}

#[test]
fn a_typed_amount_below_a_cent_is_rounded_down() {
    assert_eq!(money::parse("4.109"), Ok(Some(410)));
    assert_eq!(money::parse("0.999"), Ok(Some(99)));
    assert_eq!(money::parse("0.005"), Ok(Some(0)));
    assert_eq!(money::parse("$1,000.5"), Ok(Some(100_050)));
    assert_eq!(money::parse(" 12 "), Ok(Some(1200)));
    assert_eq!(money::parse(".5"), Ok(Some(50)));
    // An empty field is no limit, not a limit of zero.
    assert_eq!(money::parse(""), Ok(None));
    assert_eq!(money::parse("0"), Ok(Some(0)));
    assert_eq!(money::parse("five"), Err(money::NotAmount::Unreadable));
    assert_eq!(money::parse("1.2.3"), Err(money::NotAmount::Unreadable));
    assert_eq!(money::parse("-3"), Err(money::NotAmount::Unreadable));
    assert_eq!(money::parse("1000000.01"), Err(money::NotAmount::TooLarge));
    assert_eq!(money::parse("1000000"), Ok(Some(100_000_000)));
}

/// Only an empty field, or one of spaces, means no limit. A dollar sign
/// leads, thousands are grouped in threes by commas or by spaces, and
/// anything else is refused rather than guessed at.
#[test]
fn a_typed_amount_is_refused_unless_it_is_plainly_dollars() {
    for empty in ["", "   ", "\t"] {
        assert_eq!(money::parse(empty), Ok(None), "{empty:?}");
    }
    for (text, cents) in [
        ("$1,000.50", 100_050),
        ("1,000", 100_000),
        ("1 000", 100_000),
        ("1 000 000", 100_000_000),
        ("12,345.678", 1_234_567),
        ("$12", 1200),
        ("12.", 1200),
        ("$.5", 50),
        (" $20.00 ", 2000),
    ] {
        assert_eq!(money::parse(text), Ok(Some(cents)), "{text:?}");
    }
    for typo in [
        ",",
        "$",
        "$ ",
        ".",
        "$.",
        "1,000,00",
        ",100",
        "1,000 000",
        "12 50",
        "$ 12",
        "$$12",
        "12$",
        "1.000,50",
        "1_000",
        "1e3",
    ] {
        assert_eq!(
            money::parse(typo),
            Err(money::NotAmount::Unreadable),
            "{typo:?}"
        );
    }
    // A comma that can't group threes is refused as well. Where the amount
    // reads with a point in its place, the refusal holds it written so.
    for (typed, pointed) in [
        ("12,50", "12.50"),
        ("0,35", "0.35"),
        ("0,350", "0.350"),
        ("$1 000,50", "$1 000.50"),
        ("1,0000", "1.0000"),
        ("1000,000", "1000.000"),
        ("1 000,000", "1 000.000"),
    ] {
        let why = money::parse(typed).unwrap_err();
        assert_eq!(why, money::NotAmount::DecimalComma(pointed.into()));
        assert_eq!(
            not_amount(why),
            format!("Write it with a point: {pointed}"),
            "{typed:?}"
        );
    }
}

#[test]
fn money_is_whole_cents_with_a_part_of_a_cent_dropped() {
    assert_eq!(money::of_nanos(199_000_003), "$0.19");
    assert_eq!(money::of_nanos(200_000_000), "$0.20");
    assert_eq!(money::of_nanos(9_999_999), "$0.00");
    assert_eq!(money::dollars(123_456_789), "$1,234,567.89");
    assert_eq!(money::typed(1000), "10.00");
    assert_eq!(money::usd(500), json!(5));
    assert_eq!(money::usd(410), json!(4.1));
    assert_eq!(money::cents_of_usd(&json!(4.1)), Some(410));
    assert_eq!(money::cents_of_usd(&json!(4.109)), Some(410));
    assert_eq!(money::cents_of_usd(&json!(25)), Some(2500));
    assert_eq!(money::cents_of_usd(&json!("25")), None);
}

#[test]
fn each_limit_has_one_settings_pointer() {
    for (scope, path) in [
        (Scope::Overall, "/spend_limits/overall"),
        (Scope::EveryAlfonso, "/spend_limits/alfonso_default"),
        (Scope::Alfonso("alfa".into()), "/spend_limits/alfonso/alfa"),
        (Scope::Project("p/1".into()), "/spend_limits/project/p~11"),
        (
            Scope::SignIn("apikey:x~y".into()),
            "/spend_limits/sign_in/apikey:x~0y",
        ),
    ] {
        assert_eq!(settings::object(&scope), path);
        assert_eq!(settings::scope_of(path), Some(scope.clone()));
        assert_eq!(settings::scope_of(&format!("{path}/day_usd")), Some(scope));
    }
    assert_eq!(settings::AT_LIMIT, "/spend_limits/at_limit");
    assert_eq!(settings::scope_of(settings::AT_LIMIT), None);
    // The Spending page's draft is its own, apart from the module page's,
    // while its edits name the module and layer as any edit does.
    let key = settings::key();
    assert_ne!(key, DraftKey::new("astrocyte", Level::User));
    assert_eq!(
        key,
        DraftKey::new("astrocyte", Level::User)
            .with_part(crate::wire::settings::DraftPart::SpendLimits)
    );
    let edit = key.edit(settings::AT_LIMIT.into(), EditAction::Remove);
    assert_eq!(
        (edit.module_id.as_str(), edit.layer.as_str()),
        ("astrocyte", "user")
    );
    assert_eq!(
        settings::action(Some(500), None),
        EditAction::Set(json!({"day_usd": 5}))
    );
    assert_eq!(
        settings::action(Some(1000), Some(25_050)),
        EditAction::Set(json!({"day_usd": 10, "month_usd": 250.5}))
    );
    // No limit at all takes the object out; an empty one is never left.
    assert_eq!(settings::action(None, None), EditAction::Remove);
    assert_eq!(settings::at_limit_value(true), json!("card"));
    assert_eq!(settings::at_limit_value(false), json!("refuse"));
}

#[test]
fn an_earlier_refusal_is_not_a_full_budget() {
    let read = read_of(status("status-crossed.reply.json"), Vec::new());
    let shown = shown(&read, &[], &[]);
    let overall = &shown.overall[0];
    // $9.00 of $11.00 is counted, yet the Spending Tracker turned a job away.
    assert_eq!(overall.day.spent, Spent::Cents(900));
    assert_eq!(overall.day.limit, Some(1100));
    assert!(!overall.day.reached);
    assert_eq!(overall.day.bar.unwrap().tone, Tone::Near);
    assert_eq!(overall.mark, None);
    assert!(!overall.month.reached);
    assert_eq!(overall.month.bar.unwrap().tone, Tone::Room);
}

#[test]
fn current_charges_estimates_and_holds_count_before_rounding() {
    let mut p = wire::Period {
        limit_nanos: Some(5_000_000_000),
        priced_nanos: 160_000_000,
        estimated_nanos: 40_000_000,
        held_nanos: 4_800_000_000,
        ..Default::default()
    };
    let full = cell(Some(&p), Some(500));
    assert_eq!(full.bar.unwrap().tone, Tone::Reached);
    assert_eq!(mark(&full, &full, true), Some(Mark::AsksFirst));
    assert!(!cell(Some(&p), Some(600)).reached);
    p.reached = true;
    p.held_nanos -= 1;
    assert!(!cell(Some(&p), Some(500)).reached);
    p.held_nanos = 0;
    let free = cell(Some(&p), Some(500));
    assert_eq!(free.words(), "$0.20 of $5.00");
    assert_eq!(mark(&free, &free, false), None);
}

#[test]
fn a_shared_bar_uses_the_shared_limit_but_never_invents_a_refusal() {
    let amounts = shared::Amounts {
        shared: Some(1200),
        local_override: None,
    };
    let reported = counted(1100, Some(1200), true);
    assert_eq!(amounts.comparison(&reported).unwrap(), reported);
    for local_override in [None, Some(1000), Some(1200)] {
        let compared = shared::Amounts {
            local_override,
            ..amounts
        }
        .comparison(&counted(1100, Some(local_override.unwrap_or(1000)), true))
        .unwrap();
        assert_eq!(compared.words(), "$11.00 of $12.00");
        assert!(!compared.reached);
        assert_eq!(compared.bar.unwrap().tone, Tone::Near);
        assert!((compared.bar.unwrap().part - 11. / 12.).abs() < 1e-6);
    }
    assert!(amounts.comparison(&Cell::waiting(Some(1200))).is_none());
    assert!(
        shared::Amounts {
            shared: None,
            ..amounts
        }
        .comparison(&reported)
        .is_none()
    );
    let zero = shared::Amounts {
        shared: Some(0),
        ..amounts
    }
    .comparison(&reported)
    .unwrap();
    assert_eq!(zero.bar.unwrap().part, 1.);
    assert!(!zero.reached);
}

#[test]
fn bars_turn_amber_from_four_fifths() {
    let period = |counted: u64| wire::Period {
        priced_nanos: counted,
        resets_at_ms: None,
        ..Default::default()
    };
    assert_eq!(
        cell(Some(&period(790_000_000)), Some(100))
            .bar
            .unwrap()
            .tone,
        Tone::Room
    );
    assert_eq!(
        cell(Some(&period(800_000_000)), Some(100))
            .bar
            .unwrap()
            .tone,
        Tone::Near
    );
    assert_eq!(cell(Some(&period(800_000_000)), None).bar, None);
}

#[test]
fn unpriced_calls_refer_to_this_computer_and_month_not_the_whole_budget() {
    let mut read = status("status-day-one.reply.json");
    read.unpriced_calls = 1;
    let text = unpriced_line(&read).unwrap();
    assert!(text.contains("On this computer this month, 1 call has"));
    assert!(text.contains("no reserved amount and no full cost in USD"));
    read.unpriced_calls = 2;
    assert!(unpriced_line(&read).unwrap().contains("2 calls have"));
}

#[test]
fn rows_not_listed_show_at_nothing_spent_and_rows_not_named_still_show() {
    let read = read_of(status("status-day-one.reply.json"), Vec::new());
    let agents = [named("example-alfonso", "Clio"), named("quiet", "Celia")];
    let shown = shown(&read, &[], &agents);
    assert!(!shown.none_set);
    let every = &shown.alfonsos[0];
    assert_eq!(every.scope, Scope::EveryAlfonso);
    assert!(every.limits_only());
    assert_eq!(every.day.words(), "Limit $20.00");
    assert_eq!(every.month.words(), "No limit");
    let clio = &shown.alfonsos[1];
    // Its month is its own, its day the default's.
    assert!(clio.own);
    assert_eq!(clio.about.as_deref(), Some("Its own limits"));
    assert_eq!(clio.day.words(), "$7.00 of $20.00");
    assert_eq!(clio.month.words(), "$7.00 of $25.00");
    // An Alfonso the Spending Tracker doesn't list spent nothing and uses
    // the default.
    let celia = &shown.alfonsos[2];
    assert_eq!(celia.day.words(), "$0.00 of $20.00");
    assert_eq!(celia.month.words(), "$0.00 no limit");
    assert_eq!(
        celia.about.as_deref(),
        Some("Uses the limit for every Fonso")
    );
    assert_eq!(shown.projects[0].name, "alfonso-desktop");
    assert_eq!(shown.projects[0].day.words(), "$7.00 no limit");
    assert_eq!(
        shown.held.as_deref(),
        Some(
            "$7.00 of today\u{2019}s amount is held back for work that is running or just ended. It is counted until the real cost is known."
        )
    );
    assert_eq!(shown.unpriced, None);

    // A project the status lists that the page can't name still shows.
    let read = read_of(status("status-day-one.reply.json"), Vec::new());
    let projects: [Named; 0] = [];
    let open = |_: &str| false;
    let inputs = Inputs {
        read: Some(&read),
        events: &[],
        agents: &agents,
        every_agent: &agents,
        projects: &projects,
        sign_ins: &projects,
        every_sign_in: &projects,
        held: &[],
        open_cards: &open,
        now: 0,
        zone: Zone::Utc,
    };
    let Page::Shown(page) = page(&inputs) else {
        panic!()
    };
    assert_eq!(page.projects[0].name, "Another project");
    assert_eq!(page.sign_ins[0].name, "Another sign-in");
}

#[test]
fn unreadable_spending_rows_are_not_filled_in_as_zero() {
    let mut reply: serde_json::Value =
        serde_json::from_str(fixture!("budget-owner-v1.2/status-day-one.reply.json")).unwrap();
    let result = &mut reply["result"];
    for (group, id) in [
        ("alfonso", "example-alfonso"),
        ("project", "example-project"),
        ("sign_in", "example-sign-in"),
    ] {
        result[group][id]["day"] = json!(false);
    }
    result["alfonso_default"] = json!({});
    for period in ["day", "month"] {
        result["overall"][period]
            .as_object_mut()
            .unwrap()
            .remove("limit_nanos");
    }
    let (status, errors) = wire::status_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(errors.len(), 3);
    let agents = [named("example-alfonso", "One"), named("absent", "Two")];
    let page = shown(&read_of(status, Vec::new()), &[], &agents);
    assert_eq!(page.alfonsos.len(), 2, "only the default and Two");
    assert_eq!(page.alfonsos[1].name, "Two");
    assert_eq!(page.alfonsos[1].day.spent, Spent::Cents(0));
    assert!(page.projects.is_empty());
    assert!(page.sign_ins.is_empty());
    assert!(!page.none_set, "the unreadable rows may have limits");
}

#[test]
fn a_partial_report_keeps_the_other_period_and_does_not_invent_zeroes() {
    for missing in ["day", "month"] {
        let mut reply: serde_json::Value =
            serde_json::from_str(fixture!("budget-owner-v1.2/status-day-one.reply.json")).unwrap();
        let other = if missing == "day" { "month" } else { "day" };
        let result = &mut reply["result"];
        result["overall"][missing]["held_nanos"] = json!(false);
        result["overall"][other]["reached"] = json!(true);
        result["overall"][other]["limit_nanos"] = json!(7_000_000_000u64);
        result["alfonso"] = json!([]);
        result["sign_in"] = json!(false);
        let (status, errors) = wire::status_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert!(!errors.is_empty());
        let page = shown(&read_of(status, Vec::new()), &[], &[named("absent", "Two")]);
        let row = &page.overall[0];
        let (unknown, good) = if missing == "day" {
            (&row.day, &row.month)
        } else {
            (&row.month, &row.day)
        };
        assert!(!row.complete());
        assert_eq!(unknown.spent, Spent::Unavailable);
        assert_eq!(unknown.words(), "Amount unavailable");
        assert!(!unknown.reached && unknown.bar.is_none());
        assert_eq!(good.spent, Spent::Cents(700));
        assert_eq!(good.bar.unwrap().tone, Tone::Reached);
        assert_eq!(row.mark, Some(Mark::AtItsLimit));
        assert_eq!(page.held.is_some(), other == "day");
        assert!(page.sign_ins.is_empty());
        assert_eq!(page.alfonsos.len(), 1);
        assert_eq!(page.alfonsos[0].day.spent, Spent::LimitOnly);
        assert_eq!(page.projects[0].day.spent, Spent::Cents(700));
    }
}

#[test]
fn before_any_limit_every_cell_reads_no_limit() {
    let mut empty = status("status-day-one.reply.json");
    let rows = [&mut empty.alfonso, &mut empty.project, &mut empty.sign_in]
        .into_iter()
        .flatten()
        .flat_map(|map| map.values_mut());
    for period in [&mut empty.overall.day, &mut empty.overall.month]
        .into_iter()
        .flatten()
        .chain(rows.flat_map(|row| [&mut row.day, &mut row.month]))
    {
        period.limit_nanos = None;
        period.source = None;
    }
    empty.alfonso_default = wire::Defaults::default();
    let event: Event = serde_json::from_value(json!({
        "cursor": "c1", "at_ms": 1, "decision": "refuse", "request_id": "r",
        "spender_module": "unknown",
        "limit": {"scope": "overall", "period": "day", "limit_nanos": 1, "spent_nanos": 1, "resets_at_ms": 2}
    }))
    .unwrap();
    let read = read_of(empty, vec![event]);
    let shown = shown(&read, &[], &[named("example-alfonso", "Clio")]);
    assert!(shown.none_set);
    assert!(
        shown
            .rows()
            .all(|row| row.day.limit.is_none() && row.month.limit.is_none())
    );
    assert_eq!(shown.alfonsos[1].about, None);
    // The Limits reached section is absent.
    assert!(shown.reached.is_empty());
}

/// The Spending Tracker lists every Fonso that spent this month, on any
/// computer. One that can have no budget here (it is archived, or lives on
/// another computer) keeps its name in the list and under Limits reached.
#[test]
fn a_fonso_that_can_have_no_budget_here_is_still_named() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/budget-owner-v1.2");
    let (mut events, _, _) =
        wire::events_reply(&std::fs::read(dir.join("events.reply.json")).unwrap()).unwrap();
    let mut own = events[0].clone();
    own.limit.scope = "alfonso".into();
    own.limit.id = Some("reached-it".into());
    events.push(own);
    let status = status("status-crossed.reply.json");
    let mut ids: Vec<String> = status.alfonso.as_ref().unwrap().keys().cloned().collect();
    assert!(!ids.is_empty(), "the sample lists a Fonso's spending");
    ids.push("reached-it".into());
    let every: Vec<Named> = ids.iter().map(|id| named(id, "Nova")).collect();
    let read = read_of(status, events);
    let open = |_: &str| false;
    let page = page(&Inputs {
        read: Some(&read),
        events: &read.as_ref().unwrap().events,
        agents: &[],
        every_agent: &every,
        projects: &[],
        sign_ins: &[],
        every_sign_in: &[],
        held: &[],
        open_cards: &open,
        now: 1_767_268_900_000,
        zone: Zone::Utc,
    });
    let Page::Shown(shown) = page else {
        panic!("not shown")
    };
    // The first row is the limit for every Fonso.
    assert!(shown.alfonsos.len() > 1);
    assert!(shown.alfonsos[1..].iter().all(|row| row.name == "Nova"));
    assert!(
        shown
            .reached
            .iter()
            .any(|crossing| crossing.what.starts_with("Nova would have exceeded its "))
    );
}

#[test]
fn nothing_shows_before_the_first_read_and_each_failure_has_its_words() {
    let open = |_: &str| false;
    let none: [Named; 0] = [];
    let inputs = |read| Inputs {
        read,
        events: &[],
        agents: &none,
        every_agent: &none,
        projects: &none,
        sign_ins: &none,
        every_sign_in: &none,
        held: &[],
        open_cards: &open,
        now: 0,
        zone: Zone::Utc,
    };
    assert_eq!(page(&inputs(None)), Page::Reading);
    let not_running = Err(Unread::NotRunning);
    assert_eq!(
        page(&inputs(Some(&not_running))).notice(),
        Some(NOT_RUNNING)
    );
    let old = Err(Unread::TooOld);
    assert_eq!(page(&inputs(Some(&old))).notice(), Some(TOO_OLD));
}

#[test]
fn a_held_change_shows_in_its_row_and_marks_it_changed() {
    let read = read_of(status("status-day-one.reply.json"), Vec::new());
    let key = settings::key();
    let held = [
        key.edit(
            "/spend_limits/alfonso/example-alfonso".into(),
            settings::action(Some(1000), Some(25_000)),
        ),
        key.edit(settings::AT_LIMIT.into(), EditAction::Set(json!("card"))),
    ];
    let shown = shown(&read, &held, &[named("example-alfonso", "Clio")]);
    let row = &shown.alfonsos[1];
    assert!(row.changed);
    assert_eq!(row.limits(), (Some(1000), Some(25_000)));
    // Saved, the Alfonso's own limit is its month alone: its day is the
    // default's.
    assert_eq!(row.saved, (None, Some(2500)));
    assert_eq!(shown.ask_first, Some(true));
    assert!(shown.at_limit_changed);
    assert!(!shown.overall[0].changed);
    // Closing a row with its saved limits drops its change.
    assert_eq!(row_change(row, (None, Some(2500))), None);
    assert_eq!(row_change(row, (None, None)), Some(EditAction::Remove));
}

/// In the pinned sample the Alfonso's day is the default's and its month
/// its own. Each period keeps its own limit apart from the default it
/// shows otherwise.
#[test]
fn an_alfonsos_periods_keep_their_own_limits_apart_from_the_default() {
    let agents = [named("example-alfonso", "Clio"), named("other", "Mae")];
    let read = read_of(status("status-day-one.reply.json"), Vec::new());
    let page = shown(&read, &[], &agents);
    let mixed = &page.alfonsos[1];
    assert_eq!(mixed.saved, (None, Some(2500)));
    assert_eq!(mixed.fields, (None, Some(2500)));
    assert_eq!(mixed.limits(), (Some(2000), Some(2500)));
    assert_eq!(mixed.inherits, Some((Some(2000), None)));
    assert!(mixed.own && mixed.saved_own);
    // Changing only the month writes the month alone: the day stays the
    // default's.
    assert_eq!(
        row_change(mixed, (None, Some(3000))),
        Some(EditAction::Set(json!({"month_usd": 30})))
    );
    // Emptying its one limit of its own leaves both periods to the default.
    assert_eq!(row_change(mixed, (None, None)), Some(EditAction::Remove));
    // One with no limit of its own shows the default and writes nothing.
    let plain = &page.alfonsos[2];
    assert_eq!((plain.saved, plain.fields), ((None, None), (None, None)));
    assert_eq!(plain.limits(), (Some(2000), None));
    assert!(!plain.own && !plain.saved_own);
    assert_eq!(row_change(plain, (None, None)), None);
    // A default not saved yet moves every period left to it, beside a
    // month of the Alfonso's own.
    let key = settings::key();
    let lower = [key.edit(
        "/spend_limits/alfonso_default".into(),
        settings::action(Some(400), None),
    )];
    let page = shown(&read, &lower, &agents);
    assert_eq!(page.alfonsos[1].limits(), (Some(400), Some(2500)));
    assert_eq!(page.alfonsos[1].inherits, Some((Some(400), None)));
    assert_eq!(page.alfonsos[2].limits(), (Some(400), None));
    // Taking out one limit of its own, not saved yet: that period follows
    // the default again.
    let held = [key.edit(
        "/spend_limits/alfonso/example-alfonso".into(),
        settings::action(Some(700), None),
    )];
    let page = shown(&read, &held, &agents);
    assert_eq!(page.alfonsos[1].fields, (Some(700), None));
    assert_eq!(page.alfonsos[1].limits(), (Some(700), None));
    // A saved limit of its own that equals the default is still its own,
    // and doesn't follow a change to the default.
    let mut equal = status("status-day-one.reply.json");
    equal
        .alfonso
        .as_mut()
        .unwrap()
        .get_mut("example-alfonso")
        .unwrap()
        .day
        .source = Some("override".into());
    let read = read_of(equal, Vec::new());
    let page = shown(&read, &lower, &agents);
    let own = &page.alfonsos[1];
    assert_eq!(own.saved, (Some(2000), Some(2500)));
    assert_eq!(own.limits(), (Some(2000), Some(2500)));
    assert_eq!(
        row_change(own, (Some(2000), Some(3000))),
        Some(EditAction::Set(json!({"day_usd": 20, "month_usd": 30})))
    );
    // Its fields' spoken names say what an empty field takes.
    assert_eq!(
        field_label(DAILY_LIMIT, Some(Some(2000))),
        "Daily limit. Empty uses the limit for every Fonso: $20.00."
    );
    assert_eq!(
        field_label(MONTHLY_LIMIT, Some(None)),
        "Monthly limit. Empty uses the limit for every Fonso: no limit."
    );
    assert_eq!(field_label(DAILY_LIMIT, None), "Daily limit");
}

#[test]
fn crossings_say_who_reached_which_limit_newest_first() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/budget-owner-v1.2");
    let (mut events, _, _) =
        wire::events_reply(&std::fs::read(dir.join("events.reply.json")).unwrap()).unwrap();
    events.push(Event {
        limit: SpendLimit {
            scope: "alfonso".into(),
            id: Some("example-alfonso".into()),
            period: "month".into(),
            limit_nanos: 5_000_000_000,
            spent_nanos: 5_000_000_000,
            held_nanos: None,
            resets_at_ms: 0,
            reason: None,
        },
        cursor: "c3".into(),
        ..events[0].clone()
    });
    let read = read_of(status("status-crossed.reply.json"), events);
    let shown = shown(&read, &[], &[named("example-alfonso", "Celia")]);
    let what: Vec<_> = shown.reached.iter().map(|c| c.what.as_str()).collect();
    assert_eq!(
        what,
        [
            "Celia reached its monthly limit of $5.00.",
            "A request would have exceeded the daily limit of $11.00 for all paid usage.",
            "A request would have exceeded the daily limit of $10.00 for all paid usage.",
        ]
    );
    assert_eq!(shown.reached[1].card.as_deref(), Some("example-card"));
    assert!(
        shown.reached[1]
            .when
            .ends_with("\u{b7} Waiting for your answer")
    );
    assert!(shown.reached[2].when.ends_with("\u{b7} Refused"));
    assert!(shown.reached[2].when.starts_with("Today "));
}

#[test]
fn a_plan_that_only_tightens_says_so() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/config-settings-v1");
    let plan = |name: &str| {
        let sample: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap();
        let reply = json!({"view": sample["reply"]["view"]});
        crate::wire::settings::decode_plan(&serde_json::to_vec(&reply).unwrap()).unwrap()
    };
    assert!(plan("plan-edit-tightening-only.json").tightening_only);
    assert!(!plan("plan-edit.json").tightening_only);
}

fn plan_says(tightening_only: bool) -> Saving {
    Saving::Ready {
        tightening_only,
        unstamped: false,
    }
}

fn limit(scope: &str, period: &str, limit: u64, spent: u64) -> SpendLimit {
    SpendLimit {
        scope: scope.into(),
        id: Some("x".into()),
        period: period.into(),
        limit_nanos: limit,
        spent_nanos: spent,
        held_nanos: None,
        resets_at_ms: RESET,
        reason: None,
    }
}

/// Paid work also stops while the other computers' spending can't be read, if
/// the person chose that. Nobody may call it a reached limit then.
#[test]
fn a_stop_without_the_other_computers_totals_never_says_that_the_limit_is_reached() {
    let reply: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/budget-fleet-v1.3/verdict-stop-unsynced.reply.json"
    ))
    .unwrap();
    let mut stopped: SpendLimit = serde_json::from_value(reply["result"]["limit"].clone()).unwrap();
    let now = RESET - 60_000;
    let says = |limit: &SpendLimit, card| pause::paused(limit, card, now, Zone::Utc);
    assert_eq!(
        says(&stopped, false),
        "Paused: CortexKit can’t see what your other computers have spent. You chose to stop paid \
         work until they’re connected again. It goes on by itself then."
    );
    assert!(says(&stopped, true).ends_with("then, or when you approve the card."));
    assert_eq!(pause::next_change(&stopped, now, Zone::Utc), None);
    // A reason this app doesn't know claims nothing about the limit either.
    stopped.reason = Some("a_later_one".into());
    assert_eq!(
        says(&stopped, false),
        "Paused: a spending limit holds this work for now. It goes on by itself."
    );
    stopped.reason = Some("limit_reached".into());
    let named = says(&stopped, false);
    stopped.reason = None;
    assert_eq!(named, says(&stopped, false));
}

/// Midnight, UTC, at the start of Sat 16 Jan 2027.
const RESET: i64 = 1_800_057_600_000;
const MINUTE: i64 = 60_000;

#[test]
fn a_hold_can_fill_the_whole_limit_on_a_worker_too() {
    let limit: SpendLimit = serde_json::from_value(json!({
        "scope":"project", "period":"day", "limit_nanos":5_000_000_000u64,
        "spent_nanos":5_000_000_000u64, "held_nanos":5_000_000_000u64,
        "resets_at_ms":RESET, "later_member":1
    }))
    .unwrap();
    let words = pause::paused(&limit, false, RESET - 2 * MINUTE, Zone::Utc);
    assert!(words.contains("$5.00 counted today, including $5.00 set aside."));
    assert!(
        words.ends_with("It resumes when there’s room under the limit. The limit resets in 2 min.")
    );
}

#[test]
fn a_paused_run_says_who_reached_which_limit_and_when_it_goes_on() {
    let now = RESET - (2 * 60 + 14) * MINUTE;
    for (limit, card, expected) in [
        (
            limit("alfonso", "day", 5_000_000_000, 5_000_000_000),
            false,
            "Paused: the Fonso reached its $5.00 daily spending limit. $5.00 is spent or held back today. It resumes when there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
        (
            limit("project", "day", 20_000_000_000, 19_900_000_000),
            true,
            "Paused: the next step could cost more than the project\u{2019}s $20.00 daily spending limit has left. $19.90 is spent or held back today. It resumes when you approve the card or there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
        (
            limit("sign_in", "day", 15_000_000_000, 14_200_000_000),
            false,
            "Paused: the next step could cost more than the $15.00 daily spending limit of the Fonso\u{2019}s sign-in has left. $14.20 is spent or held back today. It resumes when there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
        // The longest answer didn't fit, though half of the limit is left.
        (
            limit("overall", "day", 5_000_000_000, 2_800_000_000),
            false,
            "Paused: the next step could cost more than your $5.00 daily spending limit has left. $2.80 is spent or held back today. It resumes when there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
        (
            limit("alfonso", "month", 5_000_000_000, 6_100_000_000),
            false,
            "Paused: the Fonso reached its $5.00 monthly spending limit. $6.10 is spent or held back this month. It resumes when there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
        (
            limit("overall", "month", 400_000_000_000, 400_000_000_009),
            false,
            "Paused: your $400.00 monthly spending limit is reached. $400.00 is spent or held back this month. It resumes when there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
        (
            limit("team", "day", 1, 1),
            false,
            "Paused: a spending limit was reached. It resumes when there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
        (
            limit("overall", "week", 1, 1),
            false,
            "Paused: a spending limit was reached. It resumes when there’s room under the limit. The limit resets in 2 h 14 min, at 00:00.",
        ),
    ] {
        assert_eq!(pause::paused(&limit, card, now, Zone::Utc), expected);
    }
    let overall = limit("overall", "month", 400_000_000_000, 400_000_000_000);
    assert_eq!(
        pause::paused(
            &overall,
            false,
            RESET - 3 * 24 * 60 * MINUTE - MINUTE,
            Zone::Utc
        ),
        "Paused: your $400.00 monthly spending limit is reached. $400.00 is spent or held back this month. It resumes when there’s room under the limit. The limit resets in 3 days, on Sat at 00:00."
    );
    assert_eq!(
        pause::paused(&overall, false, RESET + MINUTE, Zone::Utc),
        "Paused: your $400.00 monthly spending limit is reached. $400.00 is spent or held back this month. The limit reset at 00:00."
    );
    assert_eq!(
        pause::next_change(&overall, RESET - 2 * MINUTE - 17_000, Zone::Utc),
        Some(RESET - 2 * MINUTE + 1)
    );
    assert_eq!(pause::next_change(&overall, RESET, Zone::Utc), None);
}

#[test]
fn the_spending_trackers_own_page_leaves_its_limits_to_the_spending_page() {
    let schema = crate::wire::settings::decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "astrocyte", "schema_digest": "s",
            "schema": {"type": "object", "properties": {
                "pricing": {"type": "object", "properties": {"refresh": {"type": "integer"}}},
                "spend_limits": {"type": "object", "properties": {
                    "at_limit": {"type": "string", "enum": ["refuse", "card"]}
                }}
            }}
        }))
        .unwrap(),
    )
    .unwrap();
    let keys: Vec<_> = crate::panes::settings::form_sections(&schema.fields)
        .into_iter()
        .map(|section| section.key)
        .collect();
    assert_eq!(keys, ["/pricing"]);
    assert!(
        crate::panes::settings::form_navigation(&Default::default(), &Default::default(), true)
            .iter()
            .any(|page| page.page == crate::panes::settings::Page::Spending
                && page.label == "Spending")
    );
}

/// A Spending Tracker from before fleets sends no computers and no reports
/// by computer: nothing is known of other computers, and nothing of syncing.
#[test]
fn a_status_from_before_fleets_says_nothing_of_other_computers() {
    for name in ["status-day-one.reply.json", "status-crossed.reply.json"] {
        let fleet = status(name).fleet;
        assert_eq!(fleet.computers, wire::Sent::Absent, "{name}");
        assert_eq!(fleet.day, wire::Sent::Absent, "{name}");
        assert_eq!(fleet.month, wire::Sent::Absent, "{name}");
        assert_eq!(fleet.synced_at_ms, wire::Stamp::Absent, "{name}");
        assert_eq!(fleet.when_unreachable, wire::Sent::Absent, "{name}");
    }
}

/// A fleet reply that lists only this computer still carries the saved
/// sync values, which are real.
#[test]
fn a_fleet_status_of_this_computer_alone_keeps_its_sync_values() {
    let (status, unreadable) =
        wire::status_reply(fixture_bytes!("budget-fleet-v1/status-local.reply.json")).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let wire::Sent::Read(computers) = &status.fleet.computers else {
        panic!("{:?}", status.fleet.computers)
    };
    assert_eq!(computers.len(), 1);
    assert_eq!(computers[0].this, Some(true));
    assert_eq!(computers[0].written_at_ms, wire::Stamp::Never);
    let id = computers[0].id.as_deref().unwrap();
    for by_computer in [&status.fleet.day, &status.fleet.month] {
        let wire::Sent::Read(by_computer) = by_computer else {
            panic!("{by_computer:?}")
        };
        assert_eq!(by_computer.reports.len(), 1);
        assert_eq!(by_computer.reports[id].counted_nanos(), 7_000_000_000);
    }
    assert_eq!(status.fleet.synced_at_ms, wire::Stamp::Never);
    assert_eq!(
        status.fleet.when_unreachable,
        wire::Sent::Read(wire::WhenUnreachable::KeepGoing)
    );
    for period in [&status.overall.day, &status.overall.month] {
        assert_eq!(
            period.as_ref().map(wire::Period::counted_nanos),
            Some(7_000_000_000)
        );
    }
}

/// A review with a media rule says only whether saving needs this
/// computer's check: nothing about a limit being new, raised or lower,
/// which is about spending limits alone. Without one, the words are as
/// before.
#[test]
fn a_review_with_media_rules_makes_no_claim_about_spending_limits() {
    use super::review::{Change, Field, NO_CONFIRMATION, NO_LIMIT, note};
    let new_limit = Change {
        scope: Some(Scope::Overall),
        field: Field::Period(Span::Day),
        current: NO_LIMIT.into(),
        new: "$25.00".into(),
    };
    let raised = Change {
        current: "$10.00".into(),
        ..new_limit.clone()
    };
    let ordinary_only = ["A new limit", "only gets lower", "Raising", "raising"];
    for (changes, media) in [
        (Vec::new(), 1),
        (vec![new_limit.clone()], 1),
        (vec![raised.clone()], 2),
    ] {
        let case = format!("{} limits, {media} media rules", changes.len());
        let lower = note(&plan_says(true), &changes, media).unwrap();
        assert_eq!(lower, NO_CONFIRMATION, "{case}");
        let asks = note(&plan_says(false), &changes, media).unwrap();
        assert_eq!(
            asks, "Saving it asks you to verify it\u{2019}s you.",
            "{case}"
        );
        for said in [&lower, &asks] {
            assert!(
                !ordinary_only.iter().any(|claim| said.contains(claim)),
                "{case}: {said}"
            );
        }
        // Every state but a ready plan keeps its words.
        assert_eq!(
            note(&Saving::Checking, &changes, media).as_deref(),
            Some(super::review::CHECKING),
            "{case}"
        );
        assert_eq!(
            note(&Saving::Failed("Lost.".into()), &changes, media).as_deref(),
            Some("Lost."),
            "{case}"
        );
        assert_eq!(
            note(
                &Saving::Ready {
                    tightening_only: false,
                    unstamped: true
                },
                &changes,
                media,
            )
            .as_deref(),
            Some(
                "This computer\u{2019}s settings aren\u{2019}t protected yet, so it is saved at once."
            ),
            "{case}"
        );
        assert_eq!(note(&Saving::Unsettled, &changes, media), None, "{case}");
    }
    // Spending limits alone keep their own words.
    assert_eq!(
        note(&plan_says(true), std::slice::from_ref(&new_limit), 0).as_deref(),
        Some("A new limit is saved without asking.")
    );
    assert_eq!(
        note(&plan_says(true), std::slice::from_ref(&raised), 0).as_deref(),
        Some("It only gets lower, so it is saved without asking.")
    );
    assert_eq!(
        note(&plan_says(false), &[raised], 0).as_deref(),
        Some("Raising the limit asks you to verify it\u{2019}s you on this computer.")
    );
}
