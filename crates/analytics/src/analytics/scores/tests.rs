use chrono::{Days, Utc};

use super::*;
use crate::analytics::{Analytics, Choices, Shortcut, Tab};

fn awake() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap()
}

fn visible() -> Analytics {
    Analytics {
        tab: Tab::Scores,
        ..Default::default()
    }
}

fn saved_report() -> Report {
    use crate::wire::score_report::report;
    let value: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/work-score-report-v1/unknown-models.json"
    ))
    .unwrap();
    report(&serde_json::to_vec(&value["reply"]).unwrap()).unwrap()
}

#[test]
fn scores_read_on_entry_and_choice_changes_then_no_more_than_every_five_minutes() {
    let mut held = visible();
    let now = awake();
    let t0 = Instant::now();
    let ask = held.begin_reads(now, "utc", t0).scores.unwrap();
    assert_eq!(
        (ask.request.from_ms, ask.request.to_ms),
        held.span.bounds(now)
    );
    assert_eq!(ask.request.project_id, None);
    assert!(held.begin_reads(now, "utc", t0).scores.is_none());
    held.scores.apply(ask, Ok(saved_report()));
    assert_eq!(held.read_wait(t0), Some(REREAD));
    let early = chrono::Duration::seconds(299);
    assert!(
        held.begin_reads(now + early, "utc", t0 + Duration::from_secs(299))
            .scores
            .is_none()
    );
    let refresh = held
        .begin_reads(now + chrono::Duration::minutes(5), "utc", t0 + REREAD)
        .scores
        .unwrap();
    held.scores.apply(refresh, Err(Failure::Unreadable));
    assert!(
        held.score_view(now).table.is_ok(),
        "refresh must retain the last good report"
    );
    assert_eq!(held.read_wait(t0 + REREAD), Some(REREAD));

    held.apply_shortcut(Shortcut::Effort);
    let split = held.begin_reads(now, "utc", t0 + REREAD).scores.unwrap();
    assert!(split.request.split_effort);
    assert!(matches!(held.score_view(now).table, Err(Notice::Unread(_))));
    held.set_span(Span::Month);
    let month = held.begin_reads(now, "utc", t0 + REREAD).scores.unwrap();
    held.scores.apply(split, Ok(saved_report()));
    assert!(matches!(held.score_view(now).table, Err(Notice::Unread(_))));
    held.scores.apply(month, Ok(saved_report()));
    assert!(held.score_view(now).table.is_ok());

    held.tab = Tab::Plans;
    assert!(held.begin_reads(now, "utc", t0 + REREAD).scores.is_none());
    held.tab = Tab::Scores;
    assert!(held.begin_reads(now, "utc", t0 + REREAD).scores.is_some());
}

#[test]
fn scores_reply_only_changes_the_cell_for_a_changed_table_or_notice() {
    let mut held = visible();
    let now = awake();
    let t0 = Instant::now();
    let first = held.begin_reads(now, "utc", t0).scores.unwrap();
    assert!(held.scores.apply(first, Ok(saved_report())));

    let t1 = t0 + REREAD;
    let second = held.begin_reads(now, "utc", t1).scores.unwrap();
    assert!(!held.scores.apply(first, Err(Failure::TooLong)));
    assert!(!held.scores.apply(second, Ok(saved_report())));
    assert_eq!(held.read_wait(t1), Some(REREAD));

    let t2 = t1 + REREAD;
    let third = held.begin_reads(now, "utc", t2).scores.unwrap();
    assert!(held.scores.apply(third, Err(Failure::Unreadable)));
    assert!(held.score_view(now).table.is_ok());
    assert_eq!(
        held.score_view(now).stale,
        Some(Failure::Unreadable.words())
    );

    let t3 = t2 + REREAD;
    let fourth = held.begin_reads(now, "utc", t3).scores.unwrap();
    assert!(held.scores.apply(fourth, Err(Failure::TooLong)));
    assert!(held.score_view(now).table.is_ok());
    assert_eq!(held.score_view(now).stale, Some(TOO_LONG));
}

#[test]
fn scores_allow_exactly_366_days_and_show_the_same_line_for_a_module_range_refusal() {
    let mut held = visible();
    let now = awake();
    let last = now.date_naive() - Days::new(1);
    held.span = Span::Custom {
        first: last - Days::new(365),
        last,
    };
    let t0 = Instant::now();
    let request = held.begin_reads(now, "utc", t0).scores.unwrap();
    assert_eq!(request.request.to_ms - request.request.from_ms, MAX_MS);
    held.scores.apply(request, Err(Failure::TooLong));
    assert_eq!(held.score_view(now).table.unwrap_err().words(), TOO_LONG);
    assert_eq!(held.read_wait(t0), None);
}

#[test]
fn scores_effort_is_saved_and_defaults_to_together_in_old_files() {
    let mut held = visible();
    held.apply_shortcut(Shortcut::Effort);
    let saved = serde_json::to_vec(&held.choices()).unwrap();
    let restored = Analytics::with(serde_json::from_slice(&saved).unwrap());
    assert_eq!(restored.tab, Tab::Scores);
    assert!(restored.split_score_effort);
    let old: Choices = serde_json::from_str(r#"{"tab":"plans","span":"week"}"#).unwrap();
    assert!(!old.split_score_effort);
}

#[test]
fn scores_difficulty_params_are_sent_only_for_a_narrowed_range() {
    let params = |difficulty| {
        let ask = Ask::new(Span::Today, false, difficulty, awake(), Instant::now());
        serde_json::from_slice::<serde_json::Value>(&ask.request.body()).unwrap()["params"].clone()
    };
    let full = params(Difficulty::ANY);
    assert!(full.get("iq_min").is_none());
    assert!(full.get("iq_max").is_none());
    let narrow = params(Difficulty::new(40, 100).unwrap());
    assert_eq!(narrow["iq_min"], 40, "send the committed lower bound");
    assert_eq!(narrow["iq_max"], 100, "send the committed upper bound");
}

#[test]
fn scores_difficulty_change_invalidates_in_flight_replies_and_keys_the_table() {
    let mut held = visible();
    let (now, clock) = (awake(), Instant::now());
    let full = held.begin_reads(now, "utc", clock).scores.unwrap();
    held.set_score_difficulty(Difficulty::new(40, 80).unwrap());
    assert!(!held.scores.apply(full, Ok(saved_report())));
    let narrow = held.begin_reads(now, "utc", clock).scores.unwrap();
    assert!(!held.scores.apply(full, Ok(saved_report())));
    assert!(held.scores.apply(narrow, Ok(saved_report())));
    assert!(held.score_view(now).table.is_ok());
    held.set_score_difficulty(Difficulty::ANY);
    assert!(matches!(held.score_view(now).table, Err(Notice::Unread(_))));
}

#[test]
fn scores_difficulty_reports_exclusions_even_when_no_scores_match() {
    let mut held = visible();
    let (now, clock) = (awake(), Instant::now());
    let mut report = saved_report();
    report.rows.clear();
    report.scored_total = 0;
    report.unknown_iq_count = 1;

    let full = held.begin_reads(now, "utc", clock).scores.unwrap();
    held.scores.apply(full, Ok(report.clone()));
    assert_eq!(held.score_view(now).excluded_for_difficulty, 0);

    held.set_score_difficulty(Difficulty::new(40, 80).unwrap());
    let narrow = held.begin_reads(now, "utc", clock).scores.unwrap();
    assert!(held.scores.apply(narrow, Ok(report.clone())));
    assert!(matches!(held.score_view(now).table, Err(Notice::Empty(_))));
    assert_eq!(held.score_view(now).excluded_for_difficulty, 1);

    let refresh = held.begin_reads(now, "utc", clock + REREAD).scores.unwrap();
    report.unknown_iq_count = 14;
    assert!(held.scores.apply(refresh, Ok(report)));
    assert_eq!(held.score_view(now).excluded_for_difficulty, 14);
}

#[test]
fn scores_difficulty_note_words_count_excluded_tasks() {
    assert_eq!(difficulty_note(0), None);
    assert_eq!(
        difficulty_note(1).as_deref(),
        Some(
            "Showing tasks launched at difficulty in this range. 1 scored task has no recorded difficulty and is left out."
        )
    );
    assert_eq!(
        difficulty_note(14).as_deref(),
        Some(
            "Showing tasks launched at difficulty in this range. 14 scored tasks have no recorded difficulty and are left out."
        )
    );
}

#[test]
fn scores_difficulty_is_saved_and_defaults_to_any_in_old_files() {
    let mut held = visible();
    let narrow = Difficulty::new(40, 80).unwrap();
    held.set_score_difficulty(narrow);
    let saved = serde_json::to_vec(&held.choices()).unwrap();
    let restored = Analytics::with(serde_json::from_slice(&saved).unwrap());
    assert_eq!(restored.score_difficulty(), narrow);
    for saved in [
        r#"{"tab":"scores"}"#,
        r#"{"tab":"scores","score_difficulty":[80,40]}"#,
    ] {
        let choices: Choices = serde_json::from_str(saved).unwrap();
        assert_eq!(choices.tab, Tab::Scores);
        assert_eq!(choices.score_difficulty, Difficulty::ANY);
    }
}
