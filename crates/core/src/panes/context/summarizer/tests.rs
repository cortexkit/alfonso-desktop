use super::*;
use crate::wire::commands;
use crate::wire::context::result_of;
use crate::wire::summarizer::summarizer as decode;

/// The samples' replies were taken at this time: 08:00 UTC.
const NOW: i64 = 1_800_000_000_000;

fn read(sample: &str) -> Summarizer {
    let sample: serde_json::Value = serde_json::from_str(sample).unwrap();
    let body = serde_json::to_vec(&sample["response"]).unwrap();
    decode(&result_of(&body).unwrap()).unwrap()
}

fn idle() -> Summarizer {
    read(fixture!("mc-app-read-samples-v33/summarizer-idle.json"))
}
fn background() -> Summarizer {
    read(fixture!("mc-app-read-samples-v33/summarizer-running.json"))
}
fn going() -> Summarizer {
    read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-running.json"
    ))
}
fn finished() -> Summarizer {
    read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-finished.json"
    ))
}
fn stopped() -> Summarizer {
    read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-stopped.json"
    ))
}
fn paused() -> Summarizer {
    read(fixture!("mc-app-read-samples-v33/summarizer-paused.json"))
}
fn paused_untimed() -> Summarizer {
    read(fixture!(
        "mc-app-read-samples-v33/summarizer-paused-no-timer.json"
    ))
}
fn waiting(on: &str) -> Summarizer {
    match on {
        "account" => read(fixture!(
            "mc-app-read-samples-v33/summarizer-waiting-account.json"
        )),
        "person" => read(fixture!(
            "mc-app-read-samples-v33/summarizer-waiting-person.json"
        )),
        _ => read(fixture!(
            "mc-app-read-samples-v33/summarizer-waiting-capacity.json"
        )),
    }
}

/// `summarizer` with the sample's "Summarize history" run in progress.
fn with_run(mut summarizer: Summarizer) -> Summarizer {
    summarizer.wrapup = going().wrapup;
    summarizer
}

fn pane(summarizer: &Summarizer) -> Option<(Tone, String, Option<String>, Option<String>)> {
    pane_line(summarizer, NOW, Zone::Utc).map(|line| (line.tone, line.words, line.count, line.sub))
}

fn chat(summarizer: &Summarizer) -> Option<(Tone, String)> {
    chat_line(summarizer, NOW, Zone::Utc).map(|line| (line.tone, line.words))
}

fn some<A: Into<String>>(words: A) -> Option<String> {
    Some(words.into())
}

#[test]
fn the_context_pane_words_every_state() {
    assert_eq!(pane(&idle()), None);
    assert_eq!(
        pane(&going()),
        Some((
            Tone::Run,
            "Summarizing history".into(),
            some("40 of 70"),
            some("Started 07:59 · run 3")
        ))
    );
    let line = pane_line(&going(), NOW, Zone::Utc).unwrap();
    assert!((line.share.unwrap() - 40. / 70.).abs() < 1e-6);
    // Summarizing on its own has no total: the line counts what waits.
    assert_eq!(
        pane(&background()),
        Some((
            Tone::Run,
            "Summarizing history".into(),
            some("30 waiting"),
            None
        ))
    );
    let mut uncounted = background();
    uncounted.unsummarized_messages = None;
    assert_eq!(
        pane(&uncounted),
        Some((Tone::Run, "Summarizing history".into(), None, None)),
        "a count Magic Context leaves out is not shown as zero"
    );
    assert_eq!(
        pane(&with_run(waiting("account"))),
        Some((
            Tone::Wait,
            "Summarizing history waits until 08:01".into(),
            some("40 of 70"),
            None
        ))
    );
    for (on, words) in [
        (
            "person",
            "Summarizing history · waits for an account sign-in",
        ),
        (
            "capacity",
            "Summarizing history · waits for a model to be free",
        ),
    ] {
        assert_eq!(pane(&waiting(on)).unwrap().1, words);
    }
    let mut no_time = waiting("account");
    no_time.state = State::Waiting {
        on: WaitOn::Account,
        until_ms: None,
    };
    assert_eq!(
        pane(&no_time).unwrap().1,
        "Summarizing history · waits for an account's limit"
    );
    let mut unknown = waiting("account");
    unknown.state = State::Waiting {
        on: WaitOn::Other,
        until_ms: Some(NOW),
    };
    assert_eq!(pane(&unknown).unwrap().1, "Summarizing history · waiting");
    assert_eq!(
        pane(&with_run(paused())),
        Some((
            Tone::Fail,
            "Summarizing history paused after a failed run".into(),
            some("40 of 70"),
            some("Tries again at 08:00")
        ))
    );
    assert_eq!(
        pane(&finished()),
        Some((
            Tone::Done,
            "History summarized at 07:59".into(),
            some("70 messages"),
            some("The summaries replace them at the next request.")
        ))
    );
    assert_eq!(
        pane(&stopped()),
        Some((
            Tone::Wait,
            "Summarizing history stopped at 07:59".into(),
            some("40 of 70"),
            some("The chat's history changed while it ran.")
        ))
    );
}

/// A pause names when Magic Context tries again by itself. The read never
/// names a time already past, but the app's clock passes it before the next
/// read comes; until then every place still says paused, with the same
/// time: none counts down into summarizing.
#[test]
fn a_pause_past_its_time_never_reads_as_summarizing() {
    let paused = paused();
    // Before the retry time (08:00:30), and an hour after it.
    for now in [NOW, NOW + 3_600_000] {
        let line = pane_line(&paused, now, Zone::Utc).unwrap();
        assert_eq!(line.tone, Tone::Fail);
        assert_eq!(line.words, "Summarizing history paused after a failed run");
        assert_eq!(line.sub.as_deref(), Some("Tries again at 08:00"));
        let line = chat_line(&paused, now, Zone::Utc).unwrap();
        assert_eq!(
            (line.tone, line.words.as_str()),
            (
                Tone::Fail,
                "Summarizing older messages paused after a failed run · tries again at 08:00"
            )
        );
    }
}

/// Only a pause with a retry time follows a failed run. One with no time
/// fails nothing, as a run picked up again after Magic Context restarted:
/// summarizing carries on with the chat's next message, each place says so
/// keeping a run's count, and none draws the failure mark (the waiting
/// look's clock instead).
#[test]
fn a_pause_carries_the_failure_words_only_with_a_retry_time() {
    let retry = paused();
    // The retry time is the next attempt's: "at", with its day when that
    // isn't today.
    let mut tomorrow = paused();
    tomorrow.state = State::Paused {
        until_ms: Some(NOW + 86_400_000 + 30_000),
    };
    assert_eq!(
        pane(&tomorrow).unwrap().3,
        some("Tries again at 16 Jan 08:00")
    );
    assert_eq!(
        sheet(&tomorrow, None).unwrap().line,
        some("Magic Context tries again at 16 Jan 08:00.")
    );
    assert_eq!(
        pane(&retry),
        Some((
            Tone::Fail,
            "Summarizing history paused after a failed run".into(),
            some("40 of 70"),
            some("Tries again at 08:00")
        ))
    );
    assert_eq!(
        chat(&retry),
        Some((
            Tone::Fail,
            "Summarizing older messages paused after a failed run · tries again at 08:00".into()
        ))
    );
    let progress = sheet(&retry, None).unwrap();
    assert_eq!(
        (
            progress.tone,
            progress.head.as_str(),
            progress.line.as_deref()
        ),
        (
            Tone::Fail,
            "A summary run failed",
            Some("Magic Context tries again at 08:00.")
        )
    );

    let untimed = paused_untimed();
    assert_eq!(
        pane(&untimed),
        Some((
            Tone::Wait,
            "Summarizing history is paused. It carries on with the next message.".into(),
            some("30 waiting"),
            None
        ))
    );
    assert_eq!(
        chat(&untimed),
        Some((
            Tone::Wait,
            "Summarizing history is paused. It carries on with the next message.".into()
        ))
    );
    let progress = sheet(&untimed, None).unwrap();
    assert_eq!(
        (
            progress.tone,
            progress.head.as_str(),
            progress.count,
            progress.line,
            progress.goes_on
        ),
        (
            Tone::Wait,
            "Summarizing is paused. It carries on with the next message.",
            None,
            None,
            true
        )
    );

    let recovered = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-recovered.json"
    ));
    assert_eq!(
        pane(&recovered),
        Some((
            Tone::Wait,
            "Summarizing history is paused. It carries on with the next message.".into(),
            some("0 of 30"),
            None
        ))
    );
    assert_eq!(
        chat(&recovered).unwrap().1,
        "Summarizing history is paused at 0 of 30. It carries on with the next message."
    );
    let progress = sheet(&recovered, None).unwrap();
    assert_eq!(
        (progress.head.as_str(), progress.count.as_deref()),
        (
            "Summarizing is paused. It carries on with the next message.",
            Some("0 of 30")
        )
    );
}

#[test]
fn the_chat_line_stands_only_while_it_runs_waits_or_is_paused() {
    for quiet in [idle(), finished(), stopped()] {
        assert!(!stands_in_chat(&quiet));
    }
    for going in [going(), background(), paused(), waiting("person")] {
        assert!(stands_in_chat(&going));
    }
    assert_eq!(chat(&idle()), None);
    assert_eq!(chat(&finished()), None);
    assert_eq!(chat(&stopped()), None);
    assert_eq!(
        chat(&going()),
        Some((
            Tone::Run,
            "Magic Context is summarizing older messages · 40 of 70".into()
        ))
    );
    assert_eq!(
        chat(&background()),
        Some((
            Tone::Run,
            "Magic Context is summarizing older messages".into()
        ))
    );
    assert_eq!(
        chat(&with_run(waiting("account"))),
        Some((
            Tone::Wait,
            "Summarizing older messages waits until 08:01 · 40 of 70".into()
        ))
    );
    assert_eq!(
        chat(&waiting("person")).unwrap().1,
        "Summarizing history waits for an account sign-in."
    );
    assert_eq!(
        chat(&waiting("capacity")).unwrap().1,
        "Summarizing history waits for a model to be free."
    );
    let mut no_time = waiting("account");
    no_time.state = State::Waiting {
        on: WaitOn::Account,
        until_ms: None,
    };
    assert_eq!(
        chat(&no_time).unwrap().1,
        "Summarizing history waits for an account's limit."
    );
}

/// A state word newer than this app shows nothing, unless a "Summarize
/// history" run that hasn't ended says the summarizing goes on.
#[test]
fn an_unknown_state_shows_nothing_but_a_run_that_goes_on() {
    let mut newer = idle();
    newer.state = State::Other;
    assert_eq!(pane(&newer), None);
    assert_eq!(chat(&newer), None);
    let newer = with_run(newer);
    assert_eq!(pane(&newer).unwrap().1, "Summarizing history");
    assert_eq!(pane(&newer).unwrap().2, some("40 of 70"));
}

/// After a run has ended, the summarizer working on by itself is the news.
#[test]
fn the_summarizer_working_again_wins_over_a_run_that_ended() {
    let mut again = finished();
    again.state = State::Running;
    assert_eq!(
        pane(&again),
        Some((
            Tone::Run,
            "Summarizing history".into(),
            some("30 waiting"),
            None
        ))
    );
    assert!(already_summarizing(&again));
    assert!(already_summarizing(&background()));
    assert!(already_summarizing(&paused_untimed()));
    assert!(already_summarizing(&waiting("person")));
    assert!(
        !already_summarizing(&going()),
        "the run in progress is its own"
    );
    assert!(!already_summarizing(&finished()));
}

fn scheduled() -> AttemptState {
    AttemptState::Answered(commands::decode(br#"{"result":{"outcome":"scheduled"}}"#).unwrap())
}

#[test]
fn a_changed_spending_approval_is_not_a_failed_run_or_a_scheduled_retry() {
    let mut read = read(fixture!(
        "mc-app-read-summarizer-cause-v2-pretag/spending-placement-changed.session-data.reply.json"
    ));
    assert_eq!(
        read.state,
        State::Paused {
            until_ms: Some(NOW + 600_000)
        }
    );
    assert_eq!(read.cause, Some(Cause::SpendingPlacementChanged));
    let pane = pane_line(&read, NOW, Zone::Utc).unwrap();
    assert_eq!(pane.words, COST_CHANGED);
    assert_eq!(pane.tone, Tone::Wait);
    assert_eq!(pane.count.as_deref(), Some("36 waiting"));
    assert_eq!(pane.sub.as_deref(), Some(NEXT_COST));
    let chat = chat_line(&read, NOW, Zone::Utc).unwrap();
    assert!(chat.words.contains("current cost"));
    assert!(!chat.words.contains("tries again"));
    assert_eq!(box_line(&read, NOW, Zone::Utc).unwrap().words, COST_CHANGED);
    let progress = sheet(&read, None).unwrap();
    assert!(!progress.goes_on);
    assert_eq!(progress.line, pane.sub);
    read.state = State::Running;
    assert_eq!(pane_line(&read, NOW, Zone::Utc).unwrap().tone, Tone::Run);
}

#[test]
fn no_model_is_worded_in_the_pane_box_tooltip_and_sheet() {
    let message = "Choose a model for summaries.";
    let mut read = paused();
    read.cause = Some(Cause::NoModel {
        message: Some(message.into()),
    });
    let pane = pane_line(&read, NOW, Zone::Utc).unwrap();
    assert_eq!(pane.words, "No model for summaries");
    assert_eq!(pane.count.as_deref(), Some("40 of 70"));
    assert_eq!(pane.no_model.as_ref().unwrap().message, message);
    assert_eq!(
        pane.no_model.as_ref().unwrap().retry.as_deref(),
        Some("Tries again at 08:00")
    );
    assert_eq!(
        box_line(&read, NOW, Zone::Utc).unwrap().words,
        "No model for summaries"
    );
    assert_eq!(
        chat_line(&read, NOW, Zone::Utc).unwrap().words,
        "No model for summaries · Choose a model for summaries. · Tries again at 08:00"
    );
    let progress = sheet(&read, None).unwrap();
    assert_eq!(progress.head, pane.words);
    assert_eq!(progress.no_model, pane.no_model);

    // With no run of the person's own, the line says how many messages wait.
    read.wrapup = None;
    for (messages, words) in [
        (Some(36), Some("36 messages wait")),
        (Some(1), Some("1 message waits")),
        (None, None),
    ] {
        read.unsummarized_messages = messages;
        let line = pane_line(&read, NOW, Zone::Utc).unwrap();
        assert_eq!(line.count.as_deref(), words);
    }

    read.state = State::Waiting {
        on: WaitOn::Other,
        until_ms: None,
    };
    read.cause = Some(Cause::NoModel { message: None });
    let waiting = no_model(&read, NOW, Zone::Utc).unwrap();
    assert_eq!(
        (waiting.tone, waiting.message.as_str(), waiting.retry),
        (Tone::Wait, CHOOSE_ONE, None)
    );
    read.state = State::Running;
    assert!(no_model(&read, NOW, Zone::Utc).is_none());
}

fn sheet(summarizer: &Summarizer, earlier: Option<i64>) -> Option<Progress> {
    after_run(
        ("magic-context", "wrapup"),
        Some(&scheduled()),
        Some(summarizer),
        earlier,
        NOW,
        Zone::Utc,
    )
}

#[test]
fn the_sheet_shows_progress_in_place_of_done_only_for_an_accepted_summarize_history() {
    let progress = sheet(&going(), None).unwrap();
    assert_eq!(
        (
            progress.tone,
            progress.head.as_str(),
            progress.count.as_deref(),
            progress.line.as_deref(),
            progress.goes_on
        ),
        (
            Tone::Run,
            "Summarizing 70 messages",
            Some("40 of 70"),
            Some(
                "Run 3. Magic Context writes the summaries over several model runs, a few minutes in all."
            ),
            true
        )
    );
    assert!((progress.share.unwrap() - 40. / 70.).abs() < 1e-6);
    // Another command, another outcome, or no read keep the ordinary words.
    let state = scheduled();
    let at = |module, id, state: Option<&AttemptState>, read: Option<&Summarizer>| {
        after_run((module, id), state, read, None, NOW, Zone::Utc)
    };
    assert!(at("magic-context", "flush", Some(&state), Some(&going())).is_none());
    assert!(
        at(
            "magic-context",
            "wrapup",
            Some(&AttemptState::Waiting),
            Some(&going())
        )
        .is_none()
    );
    let applied =
        AttemptState::Answered(commands::decode(br#"{"result":{"outcome":"applied"}}"#).unwrap());
    assert!(at("magic-context", "wrapup", Some(&applied), Some(&going())).is_none());
    assert!(at("magic-context", "wrapup", Some(&state), None).is_none());
    assert!(at("magic-context", "wrapup", Some(&state), Some(&idle())).is_none());
}

#[test]
fn the_sheet_words_waiting_failure_and_the_end() {
    let words = |progress: Progress| {
        (
            progress.tone,
            progress.head,
            progress.count,
            progress.line,
            progress.goes_on,
        )
    };
    assert_eq!(
        words(sheet(&with_run(waiting("account")), None).unwrap()),
        (
            Tone::Wait,
            "Waiting for the account until 08:01".into(),
            some("40 of 70"),
            some("Summarizing goes on then by itself."),
            true
        )
    );
    for (on, head) in [
        ("person", "Waiting for an account to be signed in again."),
        ("capacity", "Waiting for a model to be free."),
    ] {
        let progress = sheet(&with_run(waiting(on)), None).unwrap();
        assert_eq!((progress.head.as_str(), progress.line), (head, None));
        assert_eq!(progress.count.as_deref(), Some("40 of 70"));
    }
    let mut no_time = with_run(waiting("account"));
    no_time.state = State::Waiting {
        on: WaitOn::Account,
        until_ms: None,
    };
    assert_eq!(
        sheet(&no_time, None).unwrap().head,
        "Waiting for an account's limit to reset."
    );
    assert_eq!(
        words(sheet(&paused(), None).unwrap()),
        (
            Tone::Fail,
            "A summary run failed".into(),
            some("40 of 70"),
            some("Magic Context tries again at 08:00."),
            true
        )
    );
    assert_eq!(
        words(sheet(&finished(), None).unwrap()),
        (
            Tone::Done,
            "History summarized: 70 messages".into(),
            some("2 runs"),
            some(
                "07:58 to 07:59. The summaries replace those messages at the Fonso's next request."
            ),
            false
        )
    );
    assert_eq!(
        words(sheet(&stopped(), None).unwrap()),
        (
            Tone::Wait,
            "Summarizing stopped at 07:59".into(),
            some("40 of 70"),
            some("The chat's history changed while it ran."),
            false
        )
    );
    // A run started before Magic Context reported runs shows no progress
    // object, but the summarizer's state still says it goes on.
    assert_eq!(
        words(sheet(&background(), None).unwrap()),
        (
            Tone::Run,
            "Summarizing history".into(),
            None,
            some(
                "Magic Context writes the summaries over several model runs, a few minutes in all."
            ),
            true
        )
    );
}

/// The run that ended before the sheet's own was accepted is an earlier
/// one, and the sheet doesn't take its result for the new run's. A run in
/// progress is the one the new run joined, and shows.
#[test]
fn the_sheet_leaves_out_the_run_that_ended_before_its_own() {
    let earlier = ended_run(&finished());
    assert_eq!(earlier, Some(1_799_999_920_000));
    assert!(sheet(&finished(), earlier).is_none());
    assert_eq!(ended_run(&going()), None);
    let joined = sheet(&going(), Some(1_799_999_960_000)).unwrap();
    assert_eq!(joined.head, "Summarizing 70 messages");
    let mut next = finished();
    next.wrapup.as_mut().unwrap().started_ms += 1;
    assert_eq!(
        sheet(&next, earlier).unwrap().head,
        "History summarized: 70 messages"
    );
}

#[test]
fn counts_say_one_message_and_one_run_in_the_singular() {
    let mut one = finished();
    let wrapup = one.wrapup.as_mut().unwrap();
    (
        wrapup.done_messages,
        wrapup.total_messages,
        wrapup.runs_done,
    ) = (1, 1, 1);
    assert_eq!(pane(&one).unwrap().2, some("1 message"));
    let progress = sheet(&one, None).unwrap();
    assert_eq!(
        (progress.head.as_str(), progress.count.as_deref()),
        ("History summarized: 1 message", Some("1 run"))
    );
}

/// The states v33 adds: a sign-in or account wait kept while the run's own
/// retry timer is stopped, and a run stopped because the chat lost its
/// summarizer, which the app has no words for yet and so says plainly. (The
/// run picked up again after a restart is worded with the other pauses.)
#[test]
fn the_v33_states_word_their_waits_pauses_and_stops() {
    let person = read(fixture!(
        "mc-app-read-samples-v33/summarizer-waiting-person-stopped-wrapup.json"
    ));
    assert_eq!(
        pane(&person),
        Some((
            Tone::Wait,
            "Summarizing history · waits for an account sign-in".into(),
            some("40 of 70"),
            None
        ))
    );
    assert_eq!(
        chat(&person).unwrap().1,
        "Summarizing history waits for an account sign-in."
    );
    let progress = sheet(&person, None).unwrap();
    assert_eq!(
        (progress.head.as_str(), progress.count.as_deref()),
        (
            "Waiting for an account to be signed in again.",
            Some("40 of 70")
        )
    );
    let account = read(fixture!(
        "mc-app-read-samples-v33/summarizer-waiting-account-stopped-wrapup.json"
    ));
    assert_eq!(
        chat(&account).unwrap().1,
        "Summarizing older messages waits until 08:01 · 40 of 70"
    );
    let off = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-stopped-summarizer-off.json"
    ));
    assert_eq!(
        pane(&off),
        Some((
            Tone::Wait,
            "Summarizing history stopped at 07:59".into(),
            some("40 of 70"),
            None
        ))
    );
    assert_eq!(sheet(&off, None).unwrap().line, None);
    assert_eq!(chat(&off), None);
}

fn in_box(summarizer: &Summarizer) -> Option<(Tone, String)> {
    box_line(summarizer, NOW, Zone::Utc).map(|line| (line.tone, line.words))
}

/// The few words beside the model in the message box, for each state the
/// chat's sentence tells.
#[test]
fn the_message_box_words_every_state_in_few_words() {
    let run = |words: &str| Some((Tone::Run, words.to_owned()));
    let wait = |words: &str| Some((Tone::Wait, words.to_owned()));
    assert_eq!(in_box(&going()), run("Summarizing · 40 of 70"));
    assert_eq!(in_box(&background()), run("Summarizing older messages"));
    // A run's count stands only while it summarizes now.
    for account in [waiting("account"), with_run(waiting("account"))] {
        assert_eq!(in_box(&account), wait("Summarizing waits until 08:01"));
    }
    let mut no_time = with_run(waiting("account"));
    no_time.state = State::Waiting {
        on: WaitOn::Account,
        until_ms: None,
    };
    assert_eq!(
        in_box(&no_time),
        wait("Summarizing waits for an account's limit")
    );
    assert_eq!(
        in_box(&waiting("person")),
        wait("Summarizing waits for a sign-in")
    );
    assert_eq!(
        in_box(&waiting("capacity")),
        wait("Summarizing waits for a free model")
    );
    let mut unknown = waiting("account");
    unknown.state = State::Waiting {
        on: WaitOn::Other,
        until_ms: Some(NOW),
    };
    assert_eq!(in_box(&unknown), wait("Summarizing is waiting"));
    assert_eq!(
        in_box(&paused()),
        Some((
            Tone::Fail,
            "Summarizing failed · tries again at 08:00".into()
        ))
    );
    let recovered = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-recovered.json"
    ));
    for untimed in [paused_untimed(), recovered] {
        assert_eq!(
            in_box(&untimed),
            wait("Summarizing waits for your next message")
        );
    }
    let person = read(fixture!(
        "mc-app-read-samples-v33/summarizer-waiting-person-stopped-wrapup.json"
    ));
    assert_eq!(in_box(&person), wait("Summarizing waits for a sign-in"));
    let account = read(fixture!(
        "mc-app-read-samples-v33/summarizer-waiting-account-stopped-wrapup.json"
    ));
    assert_eq!(in_box(&account), wait("Summarizing waits until 08:01"));
    // A run that goes on through a state word newer than this app.
    let mut newer = idle();
    newer.state = State::Other;
    assert_eq!(in_box(&with_run(newer)), run("Summarizing · 40 of 70"));
}

/// The box's times are said as the chat's sentence says them: the time of
/// day today, with its day before it on another day.
#[test]
fn the_message_box_says_its_times_as_the_chat_sentence_does() {
    let next_day = NOW + 86_400_000;
    let mut account = waiting("account");
    account.state = State::Waiting {
        on: WaitOn::Account,
        until_ms: Some(next_day + 60_000),
    };
    assert_eq!(
        in_box(&account).unwrap().1,
        "Summarizing waits until 16 Jan 08:01"
    );
    assert!(
        chat(&account)
            .unwrap()
            .1
            .contains("waits until 16 Jan 08:01")
    );
    let mut retry = paused();
    retry.state = State::Paused {
        until_ms: Some(next_day + 30_000),
    };
    assert_eq!(
        in_box(&retry).unwrap().1,
        "Summarizing failed · tries again at 16 Jan 08:00"
    );
    assert!(
        chat(&retry)
            .unwrap()
            .1
            .ends_with("tries again at 16 Jan 08:00")
    );
    // As the sentence, the box keeps saying when Magic Context tries again
    // after that time has passed, until a read says it runs.
    assert_eq!(
        box_line(&paused(), NOW + 3_600_000, Zone::Utc).map(|line| line.words),
        some("Summarizing failed · tries again at 08:00")
    );
}

/// The box shows words exactly when the chat has a sentence, in its tone, so
/// its mark and colour never tell another state than its spoken label.
#[test]
fn the_message_box_words_stand_with_the_chat_sentence_in_its_tone() {
    let mut newer = idle();
    newer.state = State::Other;
    let off = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-stopped-summarizer-off.json"
    ));
    let mut no_time = waiting("account");
    no_time.state = State::Waiting {
        on: WaitOn::Account,
        until_ms: None,
    };
    for summarizer in [
        idle(),
        finished(),
        stopped(),
        off,
        newer.clone(),
        with_run(newer),
        going(),
        background(),
        paused(),
        paused_untimed(),
        waiting("account"),
        waiting("person"),
        waiting("capacity"),
        no_time,
    ] {
        let sentence = chat_line(&summarizer, NOW, Zone::Utc);
        let words = box_line(&summarizer, NOW, Zone::Utc);
        assert_eq!(
            words.as_ref().map(|line| line.tone),
            sentence.as_ref().map(|line| line.tone),
            "{sentence:?} against {words:?}"
        );
        assert_eq!(stands_in_chat(&summarizer), words.is_some());
    }
}
