use std::{fs, path::PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::wire::{context_head, memories::fit::Counts};

fn sample(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(fit::SAMPLES)
        .join(format!("{name}.json"));
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// The sample's answer, read as the app reads it, as a held ranking.
fn ranking(name: &str) -> Ranking {
    let fixture = sample(name);
    let params = &fixture["request"]["params"];
    let query = Query {
        project: params["project"].as_str().unwrap().into(),
        session: params
            .get("session")
            .map(|session| serde_json::from_value(session.clone()).unwrap()),
        budget: params["budget_tokens"].as_u64().map(|n| n as u32),
    };
    let reply = fit::answer(
        &query.read(None),
        Ok(serde_json::to_vec(&fixture["response"]).unwrap()),
    )
    .unwrap();
    Ranking::first(reply)
}

fn refusal(name: &str) -> FitFailure {
    let fixture = sample(name);
    let read = Query {
        project: "pj-sample".into(),
        session: None,
        budget: None,
    }
    .read(None);
    fit::answer(&read, Ok(serde_json::to_vec(&fixture["response"]).unwrap())).unwrap_err()
}

fn head(name: &str) -> Head {
    let fixture = sample(name);
    let body = serde_json::to_vec(&fixture["response"]).unwrap();
    context_head::head(&crate::wire::context::result_of(&body).unwrap()).unwrap()
}

fn seen<'a>(name: Option<&'a str>, shown: &'a Ranking, setting: Option<&'a Ranking>) -> Seen<'a> {
    Seen {
        name,
        shown,
        setting,
        has_now: HasNow::default(),
    }
}

fn folded(_: Section) -> bool {
    false
}

fn places(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match *line {
            Line::Heading(section) => section.words().to_owned(),
            Line::Above(_, n) => above_words(n),
            Line::More(_, n, lowest) => more_words(n, lowest),
            Line::Memory { place, .. } => place.to_string(),
            Line::Pending { place, .. } => format!("{place}?"),
        })
        .collect()
}

fn memory_ids(shown: &Ranking, lines: &[Line]) -> Vec<u64> {
    lines
        .iter()
        .filter_map(|line| match *line {
            Line::Memory { section, at, .. } => shown.rows(section).nth(at).map(|row| row.id),
            _ => None,
        })
        .collect()
}

#[test]
fn an_alfonso_at_its_limit_counts_what_it_has_now_and_what_it_gets() {
    let shown = ranking("memories-fit-project-limit");
    let seen = Seen {
        has_now: HasNow::of(&head("head")),
        ..seen(Some("Clio"), &shown, None)
    };
    let band = band(seen, Zone::Utc);
    assert_eq!(
        band.head,
        "At its next rebuild, Clio gets 4 of this project\u{2019}s 6 memories."
    );
    assert_eq!(
        band.pool,
        "Memories share one pool of 4,500 tokens: this limit, 500, plus 4,000 for what it knows about you. This project\u{2019}s memories take 53 of it."
    );
    assert_eq!(
        band.bar.map(|share| share.tokens),
        [20, 49, 53, 4_500 - 122]
    );
    assert_eq!(
        band.lines,
        [
            "Chosen at 22:13, when its context was last rebuilt. It has 1 of these now; the other 3 reach it at its next rebuild. One corrected since then keeps its older words until the next rebuild.",
            "Since then it has also had 2 memories added or changed, as their own short list with room of its own (up to 1,125 tokens, a quarter of the pool).",
            "1 of the memories left out shows as a cue on its memory picture.",
        ]
    );
    assert!(!band.to_settings);
    let lines = lines(seen, folded);
    // The large row left out stays out while the smaller ones after it fit.
    assert_eq!(
        places(&lines),
        [
            "Fits into its context",
            "1",
            "2",
            "3",
            "4",
            "Left out",
            "5",
            "6"
        ]
    );
    assert_eq!(memory_ids(&shown, &lines), [4, 3, 7, 8, 1, 2]);
}

#[test]
fn another_limit_marks_what_fits_only_there_and_offers_settings() {
    let setting = ranking("memories-fit-project-limit");
    let shown = ranking("memories-fit-override");
    let seen = seen(Some("Clio"), &shown, Some(&setting));
    let band = band(seen, Zone::Utc);
    assert_eq!(
        band.head,
        "At 20,000 tokens, Clio would get 5 of this project\u{2019}s 6 memories."
    );
    assert_eq!(
        band.pool,
        "Memories would share one pool of 24,000 tokens: 20,000 plus 4,000 for what it knows about you. At the project\u{2019}s setting, 500, it gets 4."
    );
    assert_eq!(
        band.lines,
        ["A new limit reaches every Fonso of this project at its next rebuild."]
    );
    assert!(band.to_settings);
    assert!(seen.is_new(1));
    assert!(!seen.is_new(4));
    let lines = lines(seen, folded);
    // Folded from three rows before the first new one through the new ones.
    assert_eq!(
        places(&lines),
        ["Fits into its context", "1", "2", "3 more", "Left out", "6"]
    );
    assert_eq!(memory_ids(&shown, &lines), [4, 1, 2]);
    // Unfolded, the section lists every row.
    let open = lines_unfolded(seen, Section::In);
    assert_eq!(
        places(&open),
        [
            "Fits into its context",
            "1",
            "2",
            "3",
            "4",
            "5",
            "Left out",
            "6"
        ]
    );
}

fn lines_unfolded(seen: Seen, open: Section) -> Vec<Line> {
    lines(seen, |section| section == open)
}

#[test]
fn without_an_alfonso_sizes_are_estimates_and_nothing_is_new() {
    let shown = ranking("memories-fit-estimate");
    let seen = seen(None, &shown, None);
    let band = band(seen, Zone::Utc);
    assert_eq!(
        band.head,
        "A Fonso of this project would get about 4 of its 6 memories."
    );
    assert!(band.pool.ends_with(
        "for what a Fonso knows about you. This project\u{2019}s memories take 39 of it."
    ));
    assert_eq!(
        band.lines,
        [
            "Sizes are estimates. Each model counts tokens a little differently, so the last few can differ for a real Fonso.",
            "1 of the memories left out would show as a cue on the memory picture, for a model that takes pictures.",
        ]
    );
    assert_eq!(
        places(&lines(seen, folded)),
        [
            "Fits into its context",
            "1",
            "2",
            "3",
            "4",
            "Left out",
            "5",
            "6"
        ]
    );
}

#[test]
fn a_model_without_images_has_no_picture_line() {
    let shown = ranking("memories-fit-model-without-images");
    let band = band(seen(Some("Clio"), &shown, None), Zone::Utc);
    assert!(
        band.lines.iter().all(|line| !line.contains("picture")),
        "{:?}",
        band.lines
    );
}

#[test]
fn an_empty_project_says_the_wider_setting_and_memory_off_lists_nothing() {
    let empty = ranking("memories-fit-empty");
    let band = band(seen(None, &empty, None), Zone::Utc);
    assert_eq!(
        band.lines[0],
        "This uses the wider limit. A limit set for this project alone counts once one of its chats is open again."
    );
    assert_eq!(
        places(&lines(seen(None, &empty, None), folded)),
        ["Fits into its context", "Left out"]
    );
    let off = ranking("memories-fit-memory-off");
    let seen = seen(Some("Clio"), &off, None);
    assert_eq!(
        band_head(seen),
        "Memory is off for this project, so its Fonsos get none of its memories."
    );
    assert!(lines(seen, folded).is_empty());
}

fn band_head(seen: Seen) -> String {
    band(seen, Zone::Utc).head
}

#[test]
fn a_set_chosen_before_magic_context_recorded_when_says_so() {
    let mut shown = ranking("memories-fit-project-limit");
    shown.fit.current = Some(Some(fit::Current {
        chosen_at_ms: Some(None),
    }));
    let band = band(seen(Some("Clio"), &shown, None), Zone::Utc);
    assert_eq!(
        band.lines[0],
        "When its context was last rebuilt isn\u{2019}t known yet."
    );
}

#[test]
fn pages_are_read_until_the_folded_rows_are_there() {
    let mut shown = ranking("memories-fit-page-1");
    let first = seen(Some("Clio"), &shown, None);
    assert_eq!(memory_ids(&shown, &lines(first, folded)), [4, 1, 2]);
    let asked = wanted(first, folded, &[]);
    assert!(needs_page(first, asked), "{asked:?}");
    let cursor = shown.fit.next.clone().unwrap();
    let second = sample("memories-fit-page-2");
    let read = Query {
        project: "pj-sample".into(),
        session: shown.fit.session.clone(),
        budget: None,
    }
    .read(Some(cursor.clone()));
    let reply = fit::answer(&read, Ok(serde_json::to_vec(&second["response"]).unwrap())).unwrap();
    // An answer for a cursor the ranking isn't waiting on changes nothing.
    assert!(!shown.clone().append("another", reply.clone()));
    assert!(shown.append(&cursor, reply));
    let after = seen(Some("Clio"), &shown, None);
    assert_eq!(
        memory_ids(&shown, &lines(after, folded)),
        [4, 3, 7, 8, 1, 2]
    );
    assert!(!needs_page(after, wanted(after, folded, &[])));
}

#[test]
fn refusals_have_plain_sentences_and_not_ready_has_none() {
    assert_eq!(refused_words(&refusal("memories-fit-not-ready")), None);
    assert_eq!(refused_words(&refusal("memories-fit-stale-cursor")), None);
    assert_eq!(
        refused_words(&refusal("memories-fit-unknown-project")),
        Some(
            "Magic Context has no chat in this project here yet, so it can\u{2019}t choose from its memories."
        )
    );
    assert_eq!(
        refused_words(&refusal("memories-fit-invalid-budget")),
        Some("Magic Context takes a limit from 500 to 4,294,967,295 tokens.")
    );
    for name in [
        "memories-fit-foreign-session",
        "memories-fit-worker-session",
    ] {
        assert_eq!(
            refused_words(&refusal(name)),
            Some("This Fonso belongs to another project."),
            "{name}"
        );
    }
}

#[test]
fn what_an_alfonso_has_now_comes_from_its_head() {
    assert_eq!(
        HasNow::of(&head("head")),
        HasNow {
            memories: Some(1),
            updates: Some(2),
        }
    );
    // The short list's lines are left out, so how many it holds is unknown.
    assert_eq!(
        HasNow::of(&head("head-no-items")),
        HasNow {
            memories: Some(1),
            updates: None,
        }
    );
    // No short list since the set was chosen.
    assert_eq!(HasNow::of(&head("head-empty-delta")).updates, Some(0));
    // A line saying more changes were left out: the lines listed are not
    // all of them, so how many there are is unknown.
    let mut fixture = sample("head");
    let delta = fixture["response"]["result"]["messages"][1]["sections"][0].clone();
    assert_eq!(delta["kind"], "memory_updates");
    fixture["response"]["result"]["messages"][1]["sections"][0]["items"][1]["form"] =
        "overflow".into();
    let body = serde_json::to_vec(&fixture["response"]).unwrap();
    let overflowing = context_head::head(&crate::wire::context::result_of(&body).unwrap()).unwrap();
    assert_eq!(HasNow::of(&overflowing).updates, None);
}

/// A ranking for a project: `shown` memories
/// in the context, then `out` left out, each with an importance.
fn drawn(shown: u64, out: u64, budget: Option<u32>, importance: impl Fn(u64) -> i64) -> Ranking {
    let rows: Vec<Value> = (1..=shown + out)
        .map(|id| {
            json!({"id": id, "level": "project", "category": "ARCHITECTURE",
                "importance": importance(id), "tokens": 60,
                "state": if id <= shown { "shown" } else { "left_out" }})
        })
        .collect();
    let limit = budget.map_or(4_000, u64::from);
    let fit: Fit = serde_json::from_value(json!({
        "project": "pj-atlas", "session": null,
        "limit": {"tokens": limit, "source": if budget.is_some() { "override" } else { "setting" }},
        "tokenizer": {"kind": "exact", "model": "m"},
        "pool": {"total_tokens": limit + 4_000, "profile_fixed_tokens": 4_000,
            "minimum_tokens": {"global": 1, "workspace": 1, "project": 1},
            "updates_allowance_tokens": (limit + 4_000) / 4},
        "used_tokens": {"global": 2_140, "workspace": 610, "project": 5_230, "total": 7_980},
        "counts": {"shown": shown, "left_out": out, "on_mural": 0, "hidden": 0},
        "mural": "drawn", "memory": "on", "current": {"chosen_at_ms": 0},
        "candidates": rows, "next": null,
    }))
    .unwrap();
    Ranking { fit, as_of_ms: 0 }
}

#[test]
fn folded_sections_list_the_rows_the_limit_keeps() {
    let rest = drawn(31, 1_029, None, |id| {
        if id <= 5 { 80 } else { 74 + (id % 3) as i64 }
    });
    let lines = lines(seen(Some("Clio"), &rest, None), folded);
    assert_eq!(
        places(&lines),
        [
            "Fits into its context",
            "1",
            "2",
            "3",
            "4",
            "5",
            "26 more, down to importance 74",
            "Left out",
            "32",
            "33",
            "1,027 more",
        ]
    );
    let limit = drawn(69, 991, Some(10_000), |_| 75);
    let lines = super::lines(seen(Some("Clio"), &limit, Some(&rest)), folded);
    assert_eq!(
        places(&lines),
        [
            "Fits into its context",
            "28 above",
            "29",
            "30",
            "31",
            "32",
            "33",
            "34",
            "35 more",
            "Left out",
            "70",
            "71",
            "989 more",
        ]
    );
    let only = drawn(128, 932, Some(20_000), |_| 75);
    let lines = super::lines(seen(None, &only, Some(&rest)), folded);
    assert_eq!(
        places(&lines),
        [
            "Fits into its context",
            "1",
            "2",
            "3",
            "4",
            "124 more",
            "Left out",
            "129",
            "130",
            "930 more",
        ]
    );
}

#[test]
fn an_unfolded_section_holds_a_place_for_rows_not_read_yet() {
    let mut rest = drawn(31, 10, None, |_| 75);
    rest.fit.candidates.truncate(20);
    rest.fit.next = Some("more".into());
    let seen = seen(Some("Clio"), &rest, None);
    let lines = lines_unfolded(seen, Section::In);
    assert_eq!(lines.len(), 1 + 31 + 1 + 1);
    assert_eq!(
        lines[21],
        Line::Pending {
            section: Section::In,
            at: 20,
            place: 21
        }
    );
    // Rows in sight past those read ask for the next page.
    let asked = wanted(seen, |section| section == Section::In, &lines[18..23]);
    assert_eq!(asked[0], 22 + READ_AHEAD);
    assert!(needs_page(seen, asked));
}

#[test]
fn absent_counts_are_unknown_not_zero() {
    let mut shown = ranking("memories-fit-project-limit");
    shown.fit.counts = Counts::default();
    shown.fit.next = Some("more".into());
    let band = band(seen(Some("Clio"), &shown, None), Zone::Utc);
    assert_eq!(band.head, "Clio would get the memories below.");
    // With the shown count but no total, only the total's clause goes.
    shown.fit.counts.shown = Some(4);
    let band = super::band(seen(Some("Clio"), &shown, None), Zone::Utc);
    assert_eq!(
        band.head,
        "Clio would get 4 of this project\u{2019}s memories."
    );
}

/// Every whole number Magic Context takes reads as that limit, and nothing
/// else does: a number outside the range is refused rather than held to it,
/// and a separator that doesn't group digits in threes is refused rather
/// than dropped.
#[test]
fn the_field_reads_every_limit_magic_context_takes_and_nothing_else() {
    for (typed, limit) in [
        ("500", 500),
        ("20000", 20_000),
        ("30000", 30_000),
        ("4294967295", u32::MAX),
        (" 7500 ", 7_500),
        ("20,000", 20_000),
        ("20.000", 20_000),
        ("20 000", 20_000),
        ("20\u{a0}000", 20_000),
        ("20\u{202f}000", 20_000),
        ("4,294,967,295", u32::MAX),
        ("1.500.000", 1_500_000),
    ] {
        assert_eq!(typed_limit(typed), Typed::Limit(limit), "{typed:?}");
    }
    for typed in [
        "499",
        "0",
        "90",
        "4294967296",
        "4,294,967,296",
        "99999999999999999999999",
        "1.5",
        "1,5",
        "4.00.0",
        "500.0",
        "1,000.5",
        "20,00",
        "2000,000",
        "1,,000",
        ",500",
        "500,",
        "20,000.000",
        "-500",
        "+500",
        "5e3",
        "ten",
    ] {
        assert_eq!(typed_limit(typed), Typed::Invalid, "{typed:?}");
    }
    assert_eq!(typed_limit(""), Typed::Empty);
    assert_eq!(typed_limit("   "), Typed::Empty);
}

#[test]
fn the_range_sentences_name_the_range_magic_context_takes() {
    let (lowest, highest) = (number(f64::from(LOWEST)), number(f64::from(HIGHEST)));
    assert_eq!(
        OUT_OF_RANGE,
        format!("Enter a whole number from {lowest} to {highest}.")
    );
    assert_eq!(
        refused_words(&refusal("memories-fit-invalid-budget")),
        Some(format!("Magic Context takes a limit from {lowest} to {highest} tokens.").as_str())
    );
    assert_eq!(number(f64::from(HIGHEST)), "4,294,967,295");
    assert_eq!(setting_words(30_000), "Setting: 30,000 tokens");
}

#[test]
fn kinds_read_as_words() {
    assert_eq!(kind_words("PROJECT_RULES"), "Project rules");
    assert_eq!(kind_words("CONSTRAINTS"), "Constraints");
    assert_eq!(kind_words("project:architecture"), "Architecture");
    assert_eq!(tokens_words(1), "1 token");
    assert_eq!(tokens_words(1_250), "1,250 tokens");
    assert_eq!(new_at_words(10_000), "New at 10,000");
}

/// What a Fonso's context holds now can be read before Magic Context has
/// ranked. It stays for as long as the Fonso is shown.
#[test]
fn what_a_context_holds_is_kept_while_its_ranking_is_still_read() {
    let session = SessionRef {
        runner: "thalamus-harness".into(),
        harness: "opencode2".into(),
        session: "s".into(),
    };
    let query = |session: Option<&SessionRef>| Query {
        project: "pj-atlas".into(),
        session: session.cloned(),
        budget: None,
    };
    let now = HasNow {
        memories: Some(1),
        updates: Some(2),
    };
    let mut held = Held::default();
    assert!(held.set_has_now(session.clone(), now));
    assert!(!held.keep(&[query(Some(&session))]));
    assert_eq!(held.has_now(&session), now);
    assert!(held.keep(&[query(None)]));
    assert_eq!(held.has_now(&session), HasNow::default());
}

#[test]
fn held_answers_keep_only_what_is_shown_and_words_stay_bounded() {
    let mut held = Held::default();
    let query = |budget| Query {
        project: "pj-atlas".into(),
        session: None,
        budget,
    };
    assert!(held.set(
        query(None),
        Answer::Ranked(Box::new(drawn(2, 1, None, |_| 1)))
    ));
    assert!(!held.set(
        query(None),
        Answer::Ranked(Box::new(drawn(2, 1, None, |_| 1)))
    ));
    assert!(held.set(query(Some(9_000)), Answer::Refused(FitFailure::StaleCursor)));
    assert!(held.keep(&[query(None)]));
    assert!(held.ranking(&query(None)).is_some());
    assert!(held.answer(&query(Some(9_000))).is_none());
    for id in 0..(WORDS_KEPT as u64 + 10) {
        held.words.insert(id, None);
    }
    let wanted = [1, 2, 3].into_iter().collect();
    assert!(held.keep_words(&wanted));
    assert_eq!(held.words.len(), WORDS_KEPT);
    assert!(held.words.contains_key(&1));
}
