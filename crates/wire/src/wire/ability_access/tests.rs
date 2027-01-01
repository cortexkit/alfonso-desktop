use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

mod address;
mod changes;
mod grant_items;
mod unconfirmed;

/// What a grant names of Calendar, over a list that says nothing of changes.
fn calendar_item<'a>(picks: &'a Selections, reach_digest: &'a str) -> GrantItem<'a> {
    GrantItem {
        ability: CALENDAR,
        picks,
        reach_digest,
        changes: None,
    }
}

/// A management file recorded in `fixtures/ability-access-v8`, as Browser
/// and Computer Use sends it, without the final newline the file adds.
fn sample(name: &str) -> &'static str {
    let text = match name {
        "list.request" => fixture!("ability-access-v8/management/list.request.json"),
        "list.granted" => fixture!("ability-access-v8/management/list.granted.reply.json"),
        "list.none" => fixture!("ability-access-v8/management/list.none.reply.json"),
        "list.unavailable" => fixture!("ability-access-v8/management/list.unavailable.reply.json"),
        "list.unavailable-host" => {
            fixture!("ability-access-v8/management/list.unavailable-host.reply.json")
        }
        "choices.request" => fixture!("ability-access-v8/management/choices.request.json"),
        "choices.ungranted" => {
            fixture!("ability-access-v8/management/choices.ungranted.reply.json")
        }
        "choices.granted" => fixture!("ability-access-v8/management/choices.granted.reply.json"),
        "choices.calendar-disappeared" => {
            fixture!("ability-access-v8/management/choices.calendar-disappeared.reply.json")
        }
        "grant.request" => fixture!("ability-access-v8/management/grant.request.json"),
        "grant" => fixture!("ability-access-v8/management/grant.reply.json"),
        "revoke.request" => fixture!("ability-access-v8/management/revoke.request.json"),
        "revoke" => fixture!("ability-access-v8/management/revoke.reply.json"),
        "get.granted" => fixture!("ability-access-v8/management/get.granted.reply.json"),
        "get.none" => fixture!("ability-access-v8/management/get.none.reply.json"),
        "ability_changed.request" => {
            fixture!("ability-access-v8/management/ability_changed.request.json")
        }
        other => refusal_sample(other),
    };
    text.strip_suffix('\n').unwrap_or(text)
}

/// Every refusal reply recorded, by its file's stem.
fn refusal_sample(name: &str) -> &'static str {
    match name {
        "ability_changed" => fixture!("ability-access-v8/management/ability_changed.reply.json"),
        "ability_grants_unavailable" => {
            fixture!("ability-access-v8/management/ability_grants_unavailable.reply.json")
        }
        "ability_not_installed" => {
            fixture!("ability-access-v8/management/ability_not_installed.reply.json")
        }
        "ability_nothing_to_pick" => {
            fixture!("ability-access-v8/management/ability_nothing_to_pick.reply.json")
        }
        "ability_setup_declined" => {
            fixture!("ability-access-v8/management/ability_setup_declined.reply.json")
        }
        "ability_store_unavailable.setup_needed" => fixture!(
            "ability-access-v8/management/ability_store_unavailable.setup_needed.reply.json"
        ),
        "ability_store_unavailable.source_missing" => fixture!(
            "ability-access-v8/management/ability_store_unavailable.source_missing.reply.json"
        ),
        "ability_unknown" => fixture!("ability-access-v8/management/ability_unknown.reply.json"),
        "cancelled" => fixture!("ability-access-v8/management/cancelled.reply.json"),
        "deadline_too_short" => {
            fixture!("ability-access-v8/management/deadline_too_short.reply.json")
        }
        "invalid_value" => fixture!("ability-access-v8/management/invalid_value.reply.json"),
        "missing_field" => fixture!("ability-access-v8/management/missing_field.reply.json"),
        "no_channel" => fixture!("ability-access-v8/management/no_channel.reply.json"),
        "no_picks" => fixture!("ability-access-v8/management/no_picks.reply.json"),
        "not_confirmed" => fixture!("ability-access-v8/management/not_confirmed.reply.json"),
        "not_offered" => fixture!("ability-access-v8/management/not_offered.reply.json"),
        "not_permitted" => fixture!("ability-access-v8/management/not_permitted.reply.json"),
        "operator_authority_required" => {
            fixture!("ability-access-v8/management/operator_authority_required.reply.json")
        }
        "operator_confirmation_declined" => {
            fixture!("ability-access-v8/management/operator_confirmation_declined.reply.json")
        }
        "presence_unavailable" => {
            fixture!("ability-access-v8/management/presence_unavailable.reply.json")
        }
        "request_cancelled" => {
            fixture!("ability-access-v8/management/request_cancelled.reply.json")
        }
        "route_closed" => fixture!("ability-access-v8/management/route_closed.reply.json"),
        "summary_invalid" => fixture!("ability-access-v8/management/summary_invalid.reply.json"),
        "timeout" => fixture!("ability-access-v8/management/timeout.reply.json"),
        "too_many_picks" => fixture!("ability-access-v8/management/too_many_picks.reply.json"),
        "unknown_field" => fixture!("ability-access-v8/management/unknown_field.reply.json"),
        "unknown_method" => fixture!("ability-access-v8/management/unknown_method.reply.json"),
        "unsupported" => fixture!("ability-access-v8/management/unsupported.reply.json"),
        "wrong_type" => fixture!("ability-access-v8/management/wrong_type.reply.json"),
        other => panic!("no sample {other}"),
    }
}

fn bytes(name: &str) -> Vec<u8> {
    sample(name).as_bytes().to_vec()
}

/// The agent the samples' requests name.
const AGENT: &str = "settings-agent";
const CALENDAR: &str = "@cortexkit/ability-calendar";

#[test]
fn the_calls_are_byte_for_byte_the_recorded_requests() {
    assert_eq!(list(AGENT).body(), bytes("list.request"));
    assert_eq!(choices(AGENT, CALENDAR).body(), bytes("choices.request"));
    assert_eq!(revoke(AGENT, CALENDAR).body(), bytes("revoke.request"));
    for op in [
        Op::AbilityAccessList,
        Op::AbilityAccessChoices,
        Op::AbilityAccessGrant,
        Op::AbilityAccessRevoke,
    ] {
        assert_eq!(op.module(), "cerebellum");
    }
}

#[test]
fn quiet_choices_retry_only_the_specific_unknown_member() {
    // These are the specified reply shapes until tagged recordings are available.
    let reply = |field, reason| {
        Ok(serde_json::to_vec(&json!({"result": {
            "outcome": "invalid_request", "detail": {"field": field, "reason": reason}
        }}))
        .unwrap())
    };
    assert!(rejects_quiet_choices(&reply("/ask", "unknown_field")));
    assert!(!rejects_quiet_choices(&reply("/ask", "wrong_type")));
    assert!(!rejects_quiet_choices(&reply("/ability", "unknown_field")));
    assert_eq!(
        quiet_choices(AGENT, CALENDAR).params(),
        &json!({
            "agent_id": AGENT, "ability": CALENDAR, "ask": false
        })
    );
}

/// A grant sends the `reach_digest` and the option ids `choices` gave back
/// exactly as they came.
#[test]
fn a_grant_echoes_the_reach_digest_and_the_picks_from_choices() {
    let read = chosen(&bytes("choices.granted")).unwrap();
    let picks = Selections::from([(
        "calendar".to_owned(),
        vec![read.sections[0].options[0].id.clone()],
    )]);
    let request = grant(AGENT, calendar_item(&picks, &read.reach_digest));
    assert_eq!(request.op(), Op::AbilityAccessGrant);
    assert_eq!(request.body(), bytes("grant.request"));
    // A stale digest goes back as it was given too.
    let stale = grant(AGENT, calendar_item(&picks, "sha256:stale"));
    assert_eq!(stale.body(), bytes("ability_changed.request"));
}

#[test]
fn the_list_reads_each_ability_with_its_title_version_and_state() {
    let row = |ability: &str, title: &str, state| Ability {
        ability: ability.into(),
        title: title.into(),
        state,
        unavailable: None,
        version: "1.0.0".into(),
        acts: false,
        changes: None,
        withdrawing: false,
        message: None,
    };
    let none = vec![
        row(CALENDAR, "Calendar", State::None),
        row("@cortexkit/ability-contacts", "Contacts", State::None),
        row("@cortexkit/ability-reminders", "Reminders", State::None),
    ];
    assert_eq!(listed(&bytes("list.none")), Ok(none.clone()));
    let mut granted = none;
    granted[0].state = State::Granted;
    assert_eq!(listed(&bytes("list.granted")), Ok(granted.clone()));
    assert_eq!(list_reply(Ok(bytes("list.granted"))), Ok(granted));
    // A list it can't read, or none at all, is no empty list.
    assert!(listed(br#"{"result":{}}"#).is_err());
}

#[test]
fn a_grant_is_not_proof_the_installed_version_can_run() {
    use Unavailable::*;
    let rows = list_reply(Ok(bytes("list.unavailable"))).unwrap();
    let blocked: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            row.unavailable
                .map(|why| (row.ability.as_str(), row.state, why))
        })
        .collect();
    assert_eq!(
        blocked,
        [
            ("@acme/ability-sample-changed", State::None, AbilityChanged),
            (
                "@acme/ability-sample-revoked",
                State::Granted,
                AbilityVersionRevoked
            ),
            (
                "@acme/ability-sample-unenforceable",
                State::None,
                ReachUnenforceable
            ),
            (
                "@acme/ability-sample-unlisted",
                State::None,
                PlatformUnlisted
            ),
        ]
    );
    let host = listed(&bytes("list.unavailable-host")).unwrap();
    assert_eq!(host[0].unavailable, Some(AbilityHostUnavailable));
    let built_ins = listed(&bytes("list.none")).unwrap();
    assert_eq!(&rows[4..], built_ins);
    assert_eq!(&host[1..], built_ins);

    // A future reason is still an explicit unavailability mark.
    let mut next: Value = serde_json::from_slice(&bytes("list.unavailable-host")).unwrap();
    next["result"]["abilities"][0]["unavailable"] = json!("future_reason");
    let read = listed(&serde_json::to_vec(&next).unwrap()).unwrap();
    assert_eq!(read[0].unavailable, Some(Other));
    assert_eq!(&read[1..], built_ins);
}

#[test]
fn a_refused_list_says_why_in_words_for_the_person() {
    assert_eq!(
        listed(&bytes("ability_grants_unavailable")),
        Err("Browser and Computer Use couldn\u{2019}t give the installed abilities.".into())
    );
    assert_eq!(
        listed(&bytes("operator_authority_required")),
        Err("This computer didn\u{2019}t let this app read the installed abilities.".into())
    );
    let old = ErrorBody::new("unknown_method", "unknown method 'ability_access.list'");
    assert_eq!(
        list_reply(Err(CallError::Module(old))),
        Err(
            "Browser and Computer Use on this computer doesn\u{2019}t give the installed abilities yet."
                .into()
        )
    );
}

#[test]
fn malformed_picks_cannot_turn_into_a_fresh_grant() {
    use serde_json::json;
    let mut frame: serde_json::Value = serde_json::from_slice(&bytes("choices.ungranted")).unwrap();
    let section = &mut frame["result"]["sections"][0];
    let first = section["options"][0]["id"].clone();
    let second = section["options"][1]["id"].clone();
    section["exclusive"] = json!([first]);
    section["default"] = json!([first]);
    let read = |f: &serde_json::Value| chosen(&serde_json::to_vec(f).unwrap());
    assert!(read(&frame).is_ok());
    for bad in [
        json!(null),
        json!({"unknown": []}),
        json!({"calendar": [first, second]}),
        json!({"calendar": [second, second]}),
        json!({"calendar": ["not offered"]}),
    ] {
        let mut f = frame.clone();
        f["result"]["picks"] = bad;
        assert!(read(&f).is_err());
    }
    for (field, bad) in [
        ("default", json!([first, second])),
        ("default", json!(["not offered"])),
        ("exclusive", json!([first, first])),
        ("exclusive", json!(["not offered"])),
        ("searchable", json!(1)),
    ] {
        let mut f = frame.clone();
        f["result"]["sections"][0][field] = bad;
        assert!(read(&f).is_err());
    }
}

#[test]
fn choices_read_their_lists_digest_and_current_picks() {
    let ungranted = chosen(&bytes("choices.ungranted")).unwrap();
    assert_eq!(ungranted.title, "Calendar");
    assert_eq!(ungranted.version.as_deref(), Some("1.0.0"));
    assert_eq!(ungranted.acts, Some(false));
    assert_eq!(
        ungranted.reach_digest,
        "sha256:c908b2c2651bcb32947090fee432bee84a4eb56845818b7fe41d2c3e5a65b52c"
    );
    assert_eq!(ungranted.picks, None, "nothing is picked without a grant");
    let section = &ungranted.sections[0];
    assert_eq!(
        (
            section.key.as_str(),
            section.label.as_str(),
            section.min,
            section.max
        ),
        ("calendar", "Calendars it may read", 0, 2)
    );
    assert_eq!(section.item_noun.as_deref(), Some("calendar"));
    let labels: Vec<&str> = section.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Work \u{b7} 1", "Work \u{b7} 2"]);

    let granted = chosen(&bytes("choices.granted")).unwrap();
    assert_eq!(
        granted.picks,
        Some(Selections::from([(
            "calendar".to_owned(),
            vec!["s77c223629b2459a5a2808aca".to_owned()]
        )]))
    );
    let gone = choices_reply(Ok(bytes("choices.calendar-disappeared"))).unwrap();
    assert_eq!(
        gone.picks,
        Some(Selections::new()),
        "what it reached is gone"
    );
    assert_eq!(gone.sections[0].options.len(), 1);
}

#[test]
fn switches_and_get_read_the_state_they_name() {
    assert_eq!(
        switched(Op::AbilityAccessGrant, &bytes("grant")),
        Ok(State::Granted)
    );
    assert_eq!(
        switched(Op::AbilityAccessRevoke, &bytes("revoke")),
        Ok(State::None)
    );
    // `get` isn't sent by this app; its answers have the same shape.
    assert_eq!(
        switched(Op::AbilityAccessGrant, &bytes("get.granted")),
        Ok(State::Granted)
    );
    assert_eq!(
        switched(Op::AbilityAccessRevoke, &bytes("get.none")),
        Ok(State::None)
    );
    assert!(matches!(
        switched(Op::AbilityAccessGrant, br#"{"result":{}}"#),
        Err(Refusal::Unknown(_))
    ));
}

#[test]
fn every_recorded_refusal_maps_to_its_own_reason() {
    use Refusal::*;
    for (name, expected) in [
        ("operator_confirmation_declined", Declined),
        ("cancelled", CheckUnavailable),
        ("deadline_too_short", CheckUnavailable),
        ("no_channel", CheckUnavailable),
        ("not_confirmed", CheckUnavailable),
        ("not_permitted", CheckUnavailable),
        ("presence_unavailable", CheckUnavailable),
        ("route_closed", CheckUnavailable),
        ("summary_invalid", CheckUnavailable),
        ("timeout", CheckUnavailable),
        ("unsupported", CheckUnavailable),
        ("ability_changed", Changed),
        ("ability_store_unavailable.setup_needed", SetupNeeded),
        (
            "ability_store_unavailable.source_missing",
            source_missing(Some(Reader::Calendar)),
        ),
        ("ability_setup_declined", SetupDeclined),
        ("ability_nothing_to_pick", NothingToPick),
        ("ability_unknown", NotInstalled),
        ("ability_not_installed", NotInstalled),
        ("ability_grants_unavailable", NotSaved),
        ("operator_authority_required", NotAdmitted),
        ("not_offered", NotOffered),
        ("too_many_picks", NotOffered),
        ("no_picks", NotOffered),
        ("invalid_value", Invalid),
        ("missing_field", Invalid),
        ("unknown_field", Invalid),
        ("wrong_type", Invalid),
        ("request_cancelled", Cancelled),
    ] {
        assert_eq!(
            switched(Op::AbilityAccessGrant, &bytes(name)),
            Err(expected.clone()),
            "{name}"
        );
        assert_eq!(chosen(&bytes(name)), Err(expected), "{name} for choices");
    }
    // A method this module doesn't offer comes as an error frame.
    let frame: Value = serde_json::from_str(sample("unknown_method")).unwrap();
    let error = ErrorBody::new(
        frame["code"].as_str().unwrap(),
        frame["message"].as_str().unwrap(),
    );
    assert_eq!(
        switch_reply(Op::AbilityAccessGrant, Err(CallError::Module(error))),
        Err(Unsupported)
    );
    let mut busy = ErrorBody::new("zz_new", "busy");
    busy.detail = Some(json!({"class": "transient"}));
    assert_eq!(choices_reply(Err(CallError::Module(busy))), Err(Busy));
}

/// A refusal that names a reader on the ability's computer, as Browser and
/// Computer Use words `reason` for `token`: a bare body with no remedy.
/// Made up here in the shape Browser and Computer Use gives it, since its
/// recorded samples in `fixtures/ability-access-v8` have none.
fn reader_refusal(reason: &str, token: Option<&str>) -> Value {
    let mut detail = json!({ "reason": reason });
    if let Some(token) = token {
        detail["token"] = json!(token);
    }
    json!({ "outcome": "ability_store_unavailable", "detail": detail })
}

/// The same refusal as an error frame, which a call may answer with
/// instead of a body.
fn reader_frame(refusal: &Value) -> CallError {
    let mut error = ErrorBody::new(
        refusal["outcome"].as_str().unwrap(),
        "the reader could not be used",
    );
    error.detail = Some(refusal["detail"].clone());
    CallError::Module(error)
}

fn source_missing(reader: Option<Reader>) -> Refusal {
    Refusal::SourceMissing {
        reader,
        remedy: None,
    }
}

/// What to install comes from Browser and Computer Use, because it depends on
/// the computer's system. Text that doesn't fit a row is left out, and the
/// refusal stays what it is.
#[test]
fn a_missing_source_brings_the_sentence_on_what_to_install() {
    let remedy = |text: &str| {
        let mut body = reader_refusal("source_missing", Some("cap/calendar.read@1"));
        body["detail"]["remedy"] = text.into();
        match chosen(&serde_json::to_vec(&body).unwrap()).unwrap_err() {
            Refusal::SourceMissing { reader, remedy } => {
                assert_eq!(reader, Some(Reader::Calendar), "{text:?}");
                remedy
            }
            other => panic!("{text:?} reads as {other:?}"),
        }
    };
    let install = "Install GNOME Calendar or Evolution, add your account there, then try again.";
    assert_eq!(remedy(install).as_deref(), Some(install));
    assert_eq!(remedy(&format!("  {install} ")).as_deref(), Some(install));
    for unfit in ["", "  ", "One line.\nAnother.", &"x".repeat(241)] {
        assert_eq!(remedy(unfit), None, "{unfit:?}");
    }
}

/// A reader that found nothing to read, couldn't be verified, or is at another
/// version than Browser and Computer Use, is told apart from the others and
/// from access to set up, in a choices read and a grant alike, as a body or an
/// error frame. Each known token names its reader and the one first-party
/// ability that is its own; any other token, or none, names no reader.
#[test]
fn a_reader_refusal_names_its_reader_in_choices_and_grants_alike() {
    use Reader::*;
    for (reason, refusal) in [
        (
            "source_missing",
            source_missing as fn(Option<Reader>) -> Refusal,
        ),
        ("helper_unverified", Refusal::ReaderUnverified),
        ("helper_revision_mismatch", Refusal::ReaderMismatch),
    ] {
        for (token, reader) in [
            (Some("cap/mail.read@1"), Some(Mail)),
            (Some("cap/messages.read@1"), Some(Messages)),
            (Some("cap/calendar.read@1"), Some(Calendar)),
            (Some("cap/contacts.read@1"), Some(Contacts)),
            (Some("cap/reminders.read@1"), Some(Reminders)),
            (Some("cap/calendar.read@2"), None),
            (Some("cap/notes.read@1"), None),
            (Some("@cortexkit/ability-calendar"), None),
            (None, None),
        ] {
            let body = reader_refusal(reason, token);
            let bytes = serde_json::to_vec(&body).unwrap();
            let expected = refusal(reader);
            let case = format!("{reason} {token:?}");
            assert_eq!(
                chosen(&bytes).unwrap_err(),
                expected,
                "{case}: choices body"
            );
            assert_eq!(
                switched(Op::AbilityAccessGrant, &bytes).unwrap_err(),
                expected,
                "{case}: grant body"
            );
            assert_eq!(
                choices_reply(Err(reader_frame(&body))).unwrap_err(),
                expected,
                "{case}: choices frame"
            );
            assert_eq!(
                switch_reply(Op::AbilityAccessGrant, Err(reader_frame(&body))).unwrap_err(),
                expected,
                "{case}: grant frame"
            );
        }
    }
    let pairs: Vec<_> = [Mail, Messages, Calendar, Contacts, Reminders]
        .into_iter()
        .map(|reader| (reader.name(), reader.ability()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("Mail", "@cortexkit/ability-mail"),
            ("Messages", "@cortexkit/ability-messages"),
            ("Calendar", "@cortexkit/ability-calendar"),
            ("Contacts", "@cortexkit/ability-contacts"),
            ("Reminders", "@cortexkit/ability-reminders"),
        ]
    );
}

/// A store refusal for a reason this app doesn't know, or for none, claims
/// neither a missing source nor access to set up; the two it knows stay
/// apart.
#[test]
fn a_store_refusal_for_another_reason_claims_no_missing_source_or_setup() {
    let bodies = [
        reader_refusal("future_reason", Some("cap/calendar.read@1")),
        json!({"outcome": "ability_store_unavailable", "detail": {"token": "cap/calendar.read@1"}}),
        json!({"outcome": "ability_store_unavailable", "detail": {"reason": 7}}),
        json!({"outcome": "ability_store_unavailable"}),
    ];
    for body in &bodies {
        let bytes = serde_json::to_vec(body).unwrap();
        assert_eq!(chosen(&bytes), Err(Refusal::Other), "{body}");
        assert_eq!(
            switched(Op::AbilityAccessGrant, &bytes),
            Err(Refusal::Other),
            "{body}"
        );
        assert_eq!(
            switch_reply(Op::AbilityAccessGrant, Err(reader_frame(body))),
            Err(Refusal::Other),
            "{body} as a frame"
        );
    }
    for (reason, expected) in [
        ("setup_needed", Refusal::SetupNeeded),
        ("source_missing", source_missing(Some(Reader::Calendar))),
    ] {
        let body = reader_refusal(reason, Some("cap/calendar.read@1"));
        assert_eq!(
            choices_reply(Err(reader_frame(&body))),
            Err(expected),
            "{reason} as a frame"
        );
    }
}
