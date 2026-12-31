use super::*;
use std::time::Instant;

macro_rules! mc_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/mc-user-commands-samples-v10/",
            $name
        ))
    };
}

fn recorded() -> (Commands, Key, Subject) {
    let mut all = Commands::default();
    let chat = ("opencode2".to_owned(), "recorded".to_owned());
    let now = Instant::now();
    let session = commands::decode_subject(include_bytes!(
        "../../../../../fixtures/phone-commands-v4/02-details-opencode2.json"
    ))
    .unwrap()
    .unwrap();
    let read = all.subject_request(&chat, Readable::Ready, now).unwrap();
    all.begin_subject(&read);
    all.apply_subject(&read, Ok(Some(session.clone())), now);
    let subject = Subject::session(session);
    let list = all.list_request(&subject, now).unwrap();
    all.begin_list(&list);
    all.apply_list(
        &list,
        commands::decode_list(include_bytes!(
            "../../../../../fixtures/phone-commands-v4/05-list-opencode2.json"
        )),
        now,
    );
    (all, chat, subject)
}

#[test]
fn only_a_slash_word_at_the_start_offers_commands() {
    assert_eq!(filter("/"), Some(""));
    assert_eq!(filter("/fl"), Some("fl"));
    assert_eq!(filter("/flush now"), None);
    assert_eq!(filter("hello /flush"), None);
    assert_eq!(filter("/a\nb"), None);
    assert_eq!(filter(""), None);
}

#[test]
fn filtering_keeps_module_order_and_the_reached_command_wraps() {
    let (all, chat, _) = recorded();
    let (_, listed) = chat_commands(&all, &chat, Readable::Ready).unwrap();
    assert!(offered(listed, "").into_iter().eq(listed.iter()));
    assert_eq!(offered(listed, "FL")[0].command.title, "Flush context");
    assert_eq!(step(0, 4, -1), 3);
    assert_eq!(step(3, 4, 1), 0);
}

#[test]
fn only_the_coordination_stop_command_is_replaced_by_the_hold_dialog() {
    let (all, chat, _) = recorded();
    let (_, commands) = chat_commands(&all, &chat, Readable::Ready).unwrap();
    let mut list = vec![commands[0].clone(); 3];
    for (entry, (module, id)) in list.iter_mut().zip([
        ("prefrontal", "stop_everything"),
        ("prefrontal", "do_not_disturb"),
        ("other", "stop_everything"),
    ]) {
        entry.module = module.into();
        entry.command.id = id.into();
    }
    let rows = slash("/").unwrap().rows(&list, false);
    assert!(
        matches!(rows.as_slice(), [SlashItem::Command(a),SlashItem::Command(b)] if a.command.id=="do_not_disturb" && b.module=="other")
    );
    assert_eq!(palette_entries(&chat, &list).entries.len(), 2);
    assert!(
        slash("/stop_everything now")
            .unwrap()
            .rows(&list[..1], false)
            .is_empty()
    );
}

#[test]
fn slash_aliases_find_commands_and_only_an_exact_id_accepts_an_argument() {
    let listed = commands::decode_list(include_bytes!(
        "../../../../../fixtures/phone-commands-v4/14-list-opencode2.json"
    ))
    .unwrap()
    .commands;
    for query in ["/wr", "/ctx-wr", "/CTX_WR"] {
        assert!(
            matches!(slash(query).unwrap().rows(&listed, false).as_slice(),
            [SlashItem::Command(command)] if command.command.id == "wrapup")
        );
    }
    let input = slash("/ctx-wrapup 2").unwrap();
    let rows = input.rows(&listed, false);
    let [SlashItem::Command(command)] = rows.as_slice() else {
        panic!("expected one command")
    };
    let args = &command.command.args;
    assert_eq!(
        initial_settings(args, input.rest()),
        [Given::Typed("2".into())]
    );
    for invalid in ["two", "2 3", "NaN", ""] {
        assert_eq!(
            initial_settings(args, Some(invalid)),
            [Given::Typed("20".into())]
        );
    }
    assert!(slash("/wr 2").unwrap().rows(&listed, false).is_empty());
    assert!(slash("/unknown 2").unwrap().rows(&listed, false).is_empty());
    assert!(slash("hello /ctx-wrapup 2").is_none());
    assert!(slash("/ctx-wrapup 2\nextra").is_none());
}

#[test]
fn slash_prefills_text_but_never_skips_the_first_setting() {
    let text: Arg =
        serde_json::from_value(json!({"key":"note", "kind":"text", "label":"Note"})).unwrap();
    let toggle: Arg =
        serde_json::from_value(json!({"key":"quiet", "kind":"toggle", "label":"Quiet"})).unwrap();
    assert_eq!(
        initial_settings(std::slice::from_ref(&text), Some("one two ")),
        [Given::Typed("one two ".into())]
    );
    assert_eq!(
        initial_settings(&[toggle, text], Some("one two")),
        [Given::Toggle(false), Given::Typed(String::new())]
    );
}

#[test]
fn slash_context_links_and_unknown_words_are_app_rows() {
    for (query, expected) in [
        ("/ctx-status", LocalSlash::Context),
        ("/ctx-dream", LocalSlash::Dreamer),
    ] {
        assert!(
            matches!(slash(query).unwrap().rows(&[], true).as_slice(), [SlashItem::Local(link)] if *link == expected)
        );
    }
    let partial = slash("/ctx-s").unwrap();
    assert!(matches!(
        partial.rows(&[], false).as_slice(),
        [SlashItem::Local(LocalSlash::Context)]
    ));
    assert!(matches!(
        partial.rows(&[], true).as_slice(),
        [SlashItem::Local(LocalSlash::Unknown)]
    ));
    for (query, finished) in [("/ctx-recomp ", false), ("/ctx-recomp", true)] {
        assert!(matches!(
            slash(query).unwrap().rows(&[], finished).as_slice(),
            [SlashItem::Local(LocalSlash::Unknown)]
        ));
    }
}

#[test]
fn the_palette_keeps_the_summary_for_search_and_names_the_sheet() {
    let (all, chat, _) = recorded();
    let (_, listed) = chat_commands(&all, &chat, Readable::Ready).unwrap();
    let section = palette_entries(&chat, listed);
    assert_eq!(section.title, Some("Commands"));
    assert_eq!(section.entries.len(), listed.len());
    let row = section
        .entries
        .iter()
        .find(|row| row.label == "Flush context")
        .unwrap();
    assert!(
        row.detail
            .as_ref()
            .unwrap()
            .starts_with("Context and Memory Manager · ")
    );
    assert_eq!(
        row.action,
        Action::Command {
            chat,
            module: "magic-context".into(),
            id: "flush".into()
        }
    );
}

#[test]
fn a_row_shows_its_summary_then_the_first_fact_and_figure() {
    let (mut all, chat, subject) = recorded();
    let (_, listed) = chat_commands(&all, &chat, Readable::Ready).unwrap();
    let listed = offered(listed, "fl")[0].clone();
    let params = params(&subject, &listed.module, &listed.command).unwrap();
    assert!(params.args.is_empty());
    assert_eq!(
        slash_row(&all, &listed, Some(&params)).line,
        listed.command.summary
    );
    let now = Instant::now();
    let read = all.preview_request(&params, now).unwrap();
    all.begin_preview(&read, now);
    all.apply_preview(
        &read,
        commands::decode(include_bytes!(
            "../../../../../fixtures/phone-commands-v4/06-preview-flush.json"
        )),
    );
    let row = slash_row(&all, &listed, Some(&params));
    assert_eq!(
        (row.title.as_str(), row.module.as_str(), row.available),
        ("Flush context", "Context and Memory Manager", true)
    );
    assert_eq!(row.line.split(" · ").count(), 3);
    let view = header(&listed.module, &listed.command);
    assert!(
        view.tags
            .iter()
            .any(|tag| tag.strong && tag.words == "Changes what the Fonso works from")
    );
    let preview = all.preview(&params).unwrap().reply.as_ref().unwrap();
    assert!(matches!(
        footer(&listed.command, "Mae", None, Some(preview), true).control,
        RunControl::Hold { enabled: true, .. }
    ));
    let request = all.run_request(&params).unwrap();
    assert_eq!(
        operation(&all, &params),
        Some(bound_operation(&request, false))
    );
    assert!(
        !bound_operation(&request, false)
            .choice
            .contains("request_id")
    );
    assert!(
        bound_operation(&request, true)
            .choice
            .contains(&request.request_id)
    );
}

#[test]
fn numbers_are_worded_by_occipitals_formatter() {
    let words = |fact: Value| fact_words(&fact).text;
    assert_eq!(
        words(
            json!({"label": "Drops remove", "value": 114730.0, "unit": "tokens", "approx": true})
        ),
        "about 115k tokens"
    );
    assert_eq!(
        words(json!({"label": "Queued", "value": 0.0, "unit": "tokens", "approx": true})),
        "none"
    );
    assert_eq!(words(json!({"label": "Bad", "value": "text"})), "—");
}

#[test]
fn contract_facts_keep_the_words_and_tone() {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../fixtures/user-commands-v1-facts/facts.json"
    ))
    .unwrap();
    for case in cases {
        let shown = fact_words(&case["body"]);
        if case["valid"] == false {
            assert_eq!(
                (&*shown.text, shown.tone),
                ("—", Tone::Quiet),
                "{}",
                case["name"]
            );
            continue;
        }
        assert_ne!(shown.text, "—", "{}", case["name"]);
        if let Some(words) = case["expected_wording"].as_str() {
            assert_eq!(shown.text, words);
        }
        if let Some(tone) = case["expected_tone"].as_str() {
            assert_eq!(
                shown.tone,
                match tone {
                    "neutral" => Tone::Neutral,
                    "danger" => Tone::Danger,
                    _ => panic!("unknown sample tone {tone}"),
                }
            );
        }
    }
}

#[test]
fn a_hold_names_the_exact_operation_without_an_attempt_id() {
    let (mut all, chat, subject) = recorded();
    let (_, listed) = chat_commands(&all, &chat, Readable::Ready).unwrap();
    let listed = offered(listed, "fl")[0];
    let params = params(&subject, &listed.module, &listed.command).unwrap();
    let now = Instant::now();
    let read = all.preview_request(&params, now).unwrap();
    all.begin_preview(&read, now);
    all.apply_preview(
        &read,
        commands::decode(include_bytes!(
            "../../../../../fixtures/phone-commands-v4/06-preview-flush.json"
        )),
    );
    let captured = operation(&all, &params).unwrap();
    let request = all.run_request(&params).unwrap();
    assert_eq!(bound_operation(&request, false), captured);
    assert_ne!(bound_operation(&request, true), captured);

    let mut different = params.clone();
    different.args.insert("setting".into(), json!(42));
    let other = AppRunRequest::new(different, &request.preview_version, "authorization");
    assert_ne!(bound_operation(&other, false), captured);
}

#[test]
fn the_preview_keeps_the_last_figures_faded_until_the_changed_settings_settle() {
    let (mut all, chat, subject) = recorded();
    let (_, listed) = chat_commands(&all, &chat, Readable::Ready).unwrap();
    let command = offered(listed, "fl")[0];
    let base = params(&subject, &command.module, &command.command).unwrap();
    let now = Instant::now();
    let read = all.preview_request(&base, now).unwrap();
    all.begin_preview(&read, now);
    let preview: Preview = commands::decode(include_bytes!(
        "../../../../../fixtures/phone-commands-v4/06-preview-flush.json"
    ))
    .unwrap();
    all.apply_preview(&read, Ok(preview.clone()));
    let mut shown = None;
    let at_rest = select_preview(&all, Some(&base), &mut shown, &Ok(base.args.clone()), true);
    assert!(!at_rest.faded);
    assert_eq!(at_rest.caption, Some("· updates as you change it"));
    let mut changed = base.clone();
    changed.args.insert("count".into(), json!(42));
    let wanted = Ok(changed.args.clone());
    for current in [&base, &changed] {
        let selection = select_preview(&all, Some(current), &mut shown, &wanted, true);
        assert!(selection.faded);
        assert_eq!(selection.caption, Some("· updating…"));
        assert_eq!(selection.held.map(|held| &held.params), Some(&base));
    }
    let later = now + commands::PREVIEW_INTERVAL;
    let read = all.preview_request(&changed, later).unwrap();
    all.begin_preview(&read, later);
    all.apply_preview(&read, Ok(preview));
    let settled = select_preview(&all, Some(&changed), &mut shown, &wanted, true);
    assert!(!settled.faded);
    assert_eq!(settled.held.map(|held| &held.params), Some(&changed));
    let PreviewBody::Available {
        figure: Some(figure),
        ..
    } = preview_body(settled.held, &wanted, None)
    else {
        panic!("the recorded flush shows a figure");
    };
    assert_eq!(
        (&*figure.now, figure.was.as_deref()),
        ("35%", Some("was 46%"))
    );
    let bar = figure.bar.unwrap();
    assert!(bar.was.unwrap() > bar.now);
}

#[test]
fn needed_and_invalid_settings_keep_their_words_and_do_not_give_preview_args() {
    let arg: Arg =
        serde_json::from_value(json!({"label": "Count", "key": "count", "kind": "number"}))
            .unwrap();
    let given = commands::given_default(&arg);
    let wanted = commands::settings(std::slice::from_ref(&arg), std::slice::from_ref(&given));
    let field = setting(&arg, given, &wanted);
    assert_eq!(
        (field.label, field.kind, field.needed),
        ("Count", ArgKind::Number, true)
    );
    assert!(
        matches!(preview_body(None, &wanted, None), PreviewBody::Needed(words) if words == "Fill in “Count” to see what this would do.")
    );
    let given = Given::Typed("not a number".into());
    let wanted = commands::settings(std::slice::from_ref(&arg), std::slice::from_ref(&given));
    assert!(setting(&arg, given, &wanted).error.is_some());
}

#[test]
fn command_outcomes_and_tables_keep_their_controls_words_and_tones() {
    let (all, chat, _) = recorded();
    let (_, listed) = chat_commands(&all, &chat, Readable::Ready).unwrap();
    let status = &offered(listed, "context status")[0].command;
    assert!(matches!(
        footer(status, "Mae", None, None, false).control,
        RunControl::None
    ));
    let status: Preview = commands::decode(include_bytes!(
        "../../../../../fixtures/phone-commands-v4/07-preview-status.json"
    ))
    .unwrap();
    let table = table_words(status.table.as_ref().unwrap());
    assert!(table.columns.is_none());
    assert!(table.rows.iter().any(|row| row.label == "Summaries"
        && row.cells[0].text == "Ready"
        && row.cells[0].tone == Tone::Success));

    let mut command = offered(listed, "fl")[0].command.clone();
    command.effects = vec!["reversible".into()];
    let disabled = footer(&command, "Mae", None, None, false);
    assert!(matches!(
        disabled.control,
        RunControl::Press { enabled: false, .. }
    ));
    command.effects.push("widen".into());
    let waiting = footer(&command, "Mae", Some(&AttemptState::Waiting), None, false);
    assert!(matches!(
        waiting.control,
        RunControl::Busy("Waiting for approval on this computer")
    ));
    assert_eq!(waiting.hint, "Closing this doesn’t stop it.");
    let stale = callout(Some(&AttemptState::Stale)).unwrap();
    assert_eq!(stale.tone, Tone::Warning);
    assert_eq!(
        stale.words,
        "This changed since you saw it. Check the new numbers and run it again."
    );
    let reply = commands::decode(include_bytes!(
        "../../../../../fixtures/phone-commands-v4/11-run-flush-scheduled.json"
    ))
    .unwrap();
    let answered = AttemptState::Answered(reply);
    let done = callout(Some(&answered)).unwrap();
    assert_eq!(
        (done.tone, done.words),
        (Tone::Success, "Done. It takes effect on the next request.")
    );
    assert_eq!(done.facts.len(), 3);
    assert!(matches!(
        preview_body(None, &Ok(Map::new()), Some(&answered)),
        PreviewBody::Hidden
    ));
}

/// A "Summarize history" run that Magic Context couldn't start yet answers
/// `not_ready`: nothing ran, so the sheet cautions and asks the person to try
/// again rather than saying it's done.
#[test]
fn a_summarize_history_run_that_is_not_ready_asks_to_try_again() {
    let sample = mc_sample!("wrapup-run-not-ready.json");
    let body = format!(r#"{{"result":{sample}}}"#);
    let reply: commands::RunReply = commands::decode(body.as_bytes()).unwrap();
    assert_eq!(reply.outcome, "not_ready");
    let shown = callout(Some(&AttemptState::NotReady)).unwrap();
    assert_eq!(
        (shown.tone, shown.words),
        (Tone::Warning, "Not ready yet. Try again in a moment.")
    );
    assert!(
        !matches!(
            preview_body(None, &Ok(Map::new()), Some(&AttemptState::NotReady)),
            PreviewBody::Hidden
        ),
        "the preview shows again, so the next press runs it"
    );
}

/// Magic Context's "Summarize history" preview names its summarizer
/// `building` while a run is in flight, and `paused` during an account wait,
/// with how long it waits, or after a failed run
/// (`mc-user-commands-samples-v7`). The sheet words each, never a dash.
#[test]
fn the_summarize_history_preview_words_a_summarizer_building_or_paused() {
    let shown = |sample: &str| {
        let body = format!(r#"{{"result":{sample}}}"#);
        let preview: Preview = commands::decode(body.as_bytes()).unwrap();
        facts(preview.facts.as_deref().unwrap_or_default())
            .into_iter()
            .map(|fact| (fact.label, fact.text, fact.tone))
            .collect::<Vec<_>>()
    };
    let summarizer = |facts: &[(String, String, Tone)]| {
        facts
            .iter()
            .find(|(label, ..)| label == "Summarizer")
            .map(|(_, text, tone)| (text.clone(), *tone))
    };
    let building = shown(include_str!(
        "../../../../../fixtures/mc-user-commands-samples-v7/wrapup-preview-building.json"
    ));
    assert_eq!(
        summarizer(&building),
        Some(("Building".to_owned(), Tone::Info))
    );
    let failed = shown(include_str!(
        "../../../../../fixtures/mc-user-commands-samples-v7/wrapup-preview-paused-failed-run.json"
    ));
    assert_eq!(
        summarizer(&failed),
        Some(("Paused".to_owned(), Tone::Warning))
    );
    assert!(!failed.iter().any(|(label, ..)| label == "Waits for"));
    let account = shown(include_str!(
        "../../../../../fixtures/mc-user-commands-samples-v7/wrapup-preview-paused-account-wait.json"
    ));
    assert_eq!(
        summarizer(&account),
        Some(("Paused".to_owned(), Tone::Warning))
    );
    let waits = account
        .iter()
        .find(|(label, ..)| label == "Waits for")
        .expect("the account wait's duration");
    assert_ne!(waits.1, "—", "a duration the sheet could not word");
    for facts in [&building, &failed, &account] {
        assert!(facts.iter().all(|(_, text, _)| text != "—"));
    }
}

/// Magic Context answers `started` when it starts a scheduled maintenance task
/// on request, and the sheet marks the request as done. An unknown outcome
/// never reads as a success or a named fault.
#[test]
fn a_started_run_is_done_and_an_unknown_outcome_is_only_information() {
    let sample = mc_sample!("dreamer-run-now-run.json");
    let body = format!(r#"{{"result":{sample}}}"#);
    let reply: commands::RunReply = commands::decode(body.as_bytes()).unwrap();
    assert_eq!(reply.outcome, "started");
    let started = callout(Some(&AttemptState::Answered(reply))).unwrap();
    assert_eq!((started.tone, started.words), (Tone::Success, "Started."));

    let unknown = body.replace(r#""outcome": "started""#, r#""outcome": "a_later_outcome""#);
    assert_ne!(unknown, body, "the sample names its outcome as expected");
    let reply: commands::RunReply = commands::decode(unknown.as_bytes()).unwrap();
    let shown = callout(Some(&AttemptState::Answered(reply))).unwrap();
    assert_eq!(
        (shown.tone, shown.words),
        (Tone::Info, "It ended with an answer this app doesn't know.")
    );
}

#[test]
fn an_empty_summary_or_flush_reads_the_same_before_and_after_a_run() {
    for (code, words) in [
        ("no_safe_boundary", "Nothing to summarize yet."),
        ("within_keep", "Nothing to summarize yet."),
        ("nothing_to_summarize", "Nothing to summarize yet."),
        ("nothing_to_land", "Nothing is waiting to land."),
        (
            "queued_in_recent_tail",
            "What's queued is all recent work, which a flush keeps for now.",
        ),
    ] {
        let body = format!(r#"{{"result":{{"outcome":"{code}"}}}}"#);
        let result = commands::decode(body.as_bytes()).unwrap();
        let shown = callout(Some(&AttemptState::Answered(result))).unwrap();
        assert_eq!((shown.tone, shown.words), (Tone::Info, words), "{code}");
        assert!(shown.facts.is_empty());
        assert_eq!(commands::reason_words(code), words);
        assert!(!commands::outcome_done(code));
    }
    for code in [
        "not_ready",
        "summarizer_disabled",
        "waiting_for_numbers_summary",
    ] {
        let words = commands::outcome_words(code);
        assert_ne!(words, commands::UNKNOWN_OUTCOME);
        assert_eq!(commands::reason_words(code), words);
        assert!(commands::nothing_to_do(code).is_none());
    }
}

#[test]
fn magic_context_delete_approval_outcomes_are_warnings_and_have_no_facts() {
    for (outcome, words, memory, note) in [
        (
            "approval_busy",
            "Another approval is waiting, or one was just declined. Nothing ran. Try again in a minute.",
            mc_sample!("memory-delete-approval_busy.json"),
            mc_sample!("note-delete-approval_busy.json"),
        ),
        (
            "approval_declined",
            "The approval was declined. Nothing ran.",
            mc_sample!("memory-delete-approval_declined.json"),
            mc_sample!("note-delete-approval_declined.json"),
        ),
        (
            "approval_expired",
            "The approval wasn't answered in time. Nothing ran.",
            mc_sample!("memory-delete-approval_expired.json"),
            mc_sample!("note-delete-approval_expired.json"),
        ),
        (
            "approval_unavailable",
            "The computer couldn't ask, or nobody answered. Nothing ran.",
            mc_sample!("memory-delete-approval_unavailable.json"),
            mc_sample!("note-delete-approval_unavailable.json"),
        ),
    ] {
        for (command, sample) in [("memory-delete", memory), ("note-delete", note)] {
            let body = format!(r#"{{"result":{sample}}}"#);
            let reply: commands::RunReply = commands::decode(body.as_bytes()).unwrap();
            assert_eq!(reply.outcome, outcome, "{command}");
            assert_eq!(reply.facts, None, "{command} {outcome}");
            let shown = callout(Some(&AttemptState::Answered(reply))).unwrap();
            assert_eq!(
                (shown.tone, shown.words),
                (Tone::Warning, words),
                "{command} {outcome}"
            );
        }
    }
}
