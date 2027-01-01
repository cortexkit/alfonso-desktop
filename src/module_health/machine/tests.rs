use super::*;
use crate::screen_tests::{rect_of, settle, window_of};

fn prompt(ways: &str) -> words::Run {
    let recording = [
        r#"{"schema":"ck.machine.event/v1","seq":1,"type":"start","choice":"replaces_old"}"#
            .to_owned(),
        format!(
            r#"{{"schema":"ck.machine.event/v1","seq":2,"type":"question","id":1,"kind":"open_vault","ways":{ways},"again":null}}"#
        ),
    ];
    scenes::replay(&recording.join("\n"), 2)
}

#[test]
fn machine_picture_pages_do_not_own_an_editor_or_a_command() {
    for (name, control) in [
        ("machine-copied", START),
        ("machine-checking", PAGE),
        ("machine-recovery-words", CONTINUE),
        ("machine-wrong-word", CONTINUE),
        ("machine-finish-switching", CLOSE),
    ] {
        let scene = scenes::SCENES
            .iter()
            .find(|(key, _)| *key == name)
            .unwrap()
            .1;
        let mut rt = window_of((900., 600.));
        rt.update(|s, _| scene(s));
        settle(&mut rt, 8);
        assert!(rect_of(&rt, control).is_some(), "{name}");
        let s = &rt.state;
        assert!(s.data.machine.held.is_none());
        assert!(s.data.machine.offer().is_none());
        assert!(fields(s, s.windows.first_id()).is_none());
    }
}

#[test]
fn machine_password_can_be_the_only_way_or_the_second_way() {
    for ways in [r#"["password"]"#, r#"["recovery_key","password"]"#] {
        let mut rt = window_of((900., 600.));
        let mut receipt = None;
        rt.update(|s, tx| {
            let run = prompt(ways);
            let mut fields =
                Fields::new(1, run.question_revision, 0, run.question.as_ref().unwrap());
            assert_eq!(fields.use_password, ways == r#"["password"]"#);
            fields.use_password = true;
            fields.password.text = "test-password-opaque".into();
            let prompt = fields.prompt;
            let window = s.windows.id_of(tx.window_key());
            s.data.machine.run_serial = 1;
            s.data.machine.run = Some(run);
            *s.windows.get_mut(window).machine.fields = Some(Box::new(fields));
            receipt = Some(source::stand_in_answers(&mut s.data.machine));
            let log = alfonso_core::log::capture(|| send(s, tx, prompt, Pick::Password));
            assert!(
                log.iter()
                    .all(|line| !line.contains("test-password-opaque"))
            );
            let debug = format!("{:?}", self::fields(s, window));
            assert!(!debug.contains("test-password-opaque"));
        });
        let answer = receipt.as_mut().unwrap().try_recv().unwrap();
        assert_eq!(answer.as_bytes(), b"{\"type\":\"answer\",\"id\":1,\"way\":\"password\",\"secret\":\"test-password-opaque\"}\n");
    }
}

#[test]
fn machine_invalid_word_can_be_corrected_and_no_key_wipes_the_original_fields() {
    let mut rt = window_of((900., 600.));
    let mut receipt = None;
    rt.update(|s, tx| {
        let run = prompt(r#"["recovery_key"]"#);
        let mut fields = Fields::new(1, run.question_revision, 0, run.question.as_ref().unwrap());
        fields.words.field(0).text = "wrongwordhere".into();
        assert_eq!(
            fields
                .words
                .first_marked(|word| key_import::marked(word, false)),
            Some(0)
        );
        fields.words.field(0).text = "abandon".into();
        assert_eq!(
            fields
                .words
                .first_marked(|word| key_import::marked(word, false)),
            None
        );
        assert!(!format!("{fields:?}").contains("abandon"));
        let prompt = fields.prompt;
        let window = s.windows.id_of(tx.window_key());
        s.data.machine.run_serial = 1;
        s.data.machine.run = Some(run);
        *s.windows.get_mut(window).machine.fields = Some(Box::new(fields));
        receipt = Some(source::stand_in_answers(&mut s.data.machine));
        let log = alfonso_core::log::capture(|| send(s, tx, prompt, Pick::NoKey));
        assert!(log.iter().all(|line| !line.contains("abandon")));
        assert!(self::fields(s, window).is_none());
        send(s, tx, prompt, Pick::NoKey);
    });
    let mut receipt = receipt.unwrap();
    assert_eq!(
        receipt.try_recv().unwrap().as_bytes(),
        b"{\"type\":\"answer\",\"id\":1,\"way\":null}\n"
    );
    assert!(receipt.try_recv().is_err());
}

#[test]
fn machine_late_editor_from_an_old_question_cannot_edit_the_new_one() {
    let mut s = App::new();
    let which = s.windows.first_id();
    let run = prompt(r#"["recovery_key"]"#);
    let fields = Fields::new(2, run.question_revision, 0, run.question.as_ref().unwrap());
    let old = Prompt {
        run: 2,
        question: fields.prompt.question,
        revision: 0,
    };
    *s.windows.get_mut(which).machine.fields = Some(Box::new(fields));
    editor(&mut s, which, old, Some(0)).text = "last-typed".into();
    assert_eq!(self::fields(&s, which).unwrap().words.typed(), 0);
    s.windows.get_mut(which).machine.closed();
    assert!(self::fields(&s, which).is_none());
    assert!(s.windows.get(which).machine.discard.text.is_empty());
}

#[test]
fn machine_finish_sentence_stays_above_the_buttons() {
    let mut rt = window_of((850., 560.));
    let scene = scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "machine-finish-switching")
        .unwrap()
        .1;
    rt.update(|s, _| scene(s));
    settle(&mut rt, 8);
    let sentence = rect_of(&rt, "machine-trouble").unwrap();
    let button = rect_of(&rt, CLOSE).unwrap();
    assert!(sentence[1] + sentence[3] < button[1]);
}

#[test]
fn machine_two_windows_see_the_same_question_and_only_one_answer_leaves() {
    let mut rt = window_of((900., 600.));
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 3);
    let other = rt.shared_window_keys()[0].to_owned();
    let mut receipt = None;
    rt.update(|s, _| {
        s.data.machine.run = Some(prompt(r#"["password"]"#));
        receipt = Some(source::stand_in_answers(&mut s.data.machine));
    });
    settle(&mut rt, 3);
    rt.with_window(&other, |window| {
        settle(window, 3);
        assert!(rect_of(window, PASSWORD).is_some());
    });
    assert!(rect_of(&rt, PASSWORD).is_some());
    rt.update(|s, _| {
        let question = s
            .data
            .machine
            .run
            .as_ref()
            .unwrap()
            .question
            .as_ref()
            .unwrap();
        let answer = || stream::answer_line(question, &Answer::NoKey).unwrap();
        let (one, other) = (answer(), answer());
        assert!(source::answer(&mut s.data.machine, 1, one, true));
        assert!(!source::answer(&mut s.data.machine, 1, other, true));
    });
    let mut pipe = receipt.unwrap();
    assert!(pipe.try_recv().is_ok());
    assert!(pipe.try_recv().is_err());
}
