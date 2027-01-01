use super::*;

fn question(ways: &str) -> Question {
    let line = format!(
        r#"{{"schema":"ck.machine.event/v1","seq":1,"type":"question","id":42,"kind":"open_vault","ways":{ways},"again":null}}"#
    );
    let Some(Event::Question(question)) = Reader::default().read(line.as_bytes()) else {
        panic!("a vault question must be recognized");
    };
    question
}

#[test]
fn machine_command_and_answers_match_the_installed_command() {
    assert_eq!(STATUS_ARGS, ["--json", "machine"]);
    assert_eq!(
        REPLACE_ARGS,
        [
            "machine",
            "replaces-old",
            "--json",
            "--stream",
            "--from",
            "copied"
        ]
    );
    let question = question(r#"["recovery_key","password","future"]"#);
    let words = RecoveryWords::from_fields(["test-one", "  test-two  "]);
    for (answer, bytes) in [
        (
            Answer::RecoveryKey(&words),
            "{\"type\":\"answer\",\"id\":42,\"way\":\"recovery_key\",\"secret\":\"test-one test-two\"}\n",
        ),
        (
            Answer::Password("test-\"password\"\n"),
            "{\"type\":\"answer\",\"id\":42,\"way\":\"password\",\"secret\":\"test-\\\"password\\\"\\n\"}\n",
        ),
        (
            Answer::NoKey,
            "{\"type\":\"answer\",\"id\":42,\"way\":null}\n",
        ),
    ] {
        let line = answer_line(&question, &answer).unwrap();
        assert_eq!(line.as_bytes(), bytes.as_bytes());
        assert!(!format!("{answer:?} {line:?} {words:?}").contains("test-"));
    }
}

#[test]
fn machine_password_only_rejects_recovery_words_and_bounds_escaped_bytes() {
    let question = question(r#"["password"]"#);
    let words = RecoveryWords::from_fields(["test-one"]);
    assert!(answer_line(&question, &Answer::RecoveryKey(&words)).is_err());
    let oversized = "\n".repeat(32 * 1024);
    assert!(matches!(
        answer_line(&question, &Answer::Password(&oversized)),
        Err(InputError::TooLong { .. })
    ));
}

#[test]
fn machine_reader_skips_unknown_records_and_never_resurrects_an_ended_run() {
    let mut reader = Reader::default();
    for (raw, known) in [
        (r#"{"seq":1,"type":"start","choice":"replaces_old"}"#, true),
        (r#"{"seq":2,"type":"future","secret_shaped":null}"#, false),
        (
            r#"{"seq":2,"type":"phase","phase":"verifying","text":"Old"}"#,
            false,
        ),
        (
            r#"{"seq":3,"type":"phase","phase":"future","text":"A new step"}"#,
            true,
        ),
        (r#"{"seq":4,"type":"ended","outcome":"counts"}"#, true),
        (
            r#"{"seq":5,"type":"phase","phase":"finishing","text":"Too late"}"#,
            false,
        ),
    ] {
        let line = raw.replacen('{', "{\"schema\":\"ck.machine.event/v1\",", 1);
        assert_eq!(reader.read(line.as_bytes()).is_some(), known);
    }
    assert!(reader.ended());
}
