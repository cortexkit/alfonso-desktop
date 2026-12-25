//! What a save of the three comes to: refused or never sent, which leaves
//! the draft to press again; or with nothing to say what the computer holds
//! now, which locks its personas in every window until they are read again.

use super::*;
use crate::rail::quick_form::READING_PERSONAS;
use crate::rail::quick_personas::{AGAIN, SAVING_WORDS};

/// A form on Studio, Code picked and "Hello" typed, under a sheet whose
/// draft is the recorded save's three.
fn pending() -> Desk {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    desk.with_recorded_three();
    desk.a.take_captured();
    desk
}

/// A save that never left, or that Studio refused, changes nothing there. The sheet
/// stays with the draft and says which persona it was or that it was all three, in
/// words that say which one failed; the next save needs a new press.
#[test]
fn a_save_not_sent_or_refused_keeps_the_draft_for_another_press() {
    let refused = "Studio didn\u{2019}t take these three personas.";
    // Its name, what Studio answers, and what the sheet then says.
    type Case = (&'static str, fn(&Script), String);
    let cases: [Case; 7] = [
        (
            "never left",
            |_| {},
            "The change didn\u{2019}t reach Studio. Nothing was saved.".into(),
        ),
        (
            "one not installed",
            |script| {
                script.queue_reply(Archive::Personas, "set-not-installed");
            },
            "Code isn\u{2019}t installed on Studio. Replace it and save again.".into(),
        ),
        (
            "one for Fonsos",
            |script| {
                script.queue_reply(Archive::Personas, "set-not-a-session");
            },
            "Code and web can\u{2019}t be used in a quick session on Studio. Replace it and save again."
                .into(),
        ),
        (
            "one whose tools don't fit",
            |script| {
                script.queue_reply(Archive::Personas, "set-delivery-unsupported");
            },
            "My code helper can\u{2019}t be used in a quick session on Studio. Replace it and save again."
                .into(),
        ),
        (
            "all three",
            |script| {
                script.queue_reply(Archive::Personas, "set-wrong-count");
            },
            format!("{refused} Give exactly three persona names, one for each slot."),
        ),
        (
            "all three, with no sentence",
            |script| {
                script.queue_refused(
                    "session.set_personas",
                    json!({"code": "invalid_params", "message": " "}),
                );
            },
            refused.into(),
        ),
        (
            "a fourth of three",
            |script| {
                script.queue_refused(
                    "session.set_personas",
                    json!({"code": "persona_not_installed", "message": "Not here.",
                        "detail": {"slot": 3}}),
                );
            },
            format!("{refused} Not here."),
        ),
    ];
    for (case, answer, says) in cases {
        let mut desk = pending();
        let reads = desk.a.script.persona_reads();
        answer(&desk.a.script);
        desk.saves();
        desk.until_says(&says);
        assert_eq!(names(&desk.rig), RECORDED_NAMES, "{case}");
        desk.rig.settle();
        assert_eq!(wrote(&desk.a), [stores(RECORDED)], "{case}: sent again");
        assert!(takes(&desk.rig.rt, SAVE), "{case}: Save can't be pressed");
        assert!(
            [CHAT, CODE, WEB].into_iter().all(|at| desk.offers(at)),
            "{case}: the three changed"
        );
        assert_eq!(desk.a.script.persona_reads(), reads, "{case}");

        // Another change of the draft is another draft, which nothing was
        // said of.
        desk.puts(0, FORK);
        assert!(element(&desk.rig.rt, LINE).is_none(), "{case}");
        desk.puts(0, CUSTOM);
        desk.a.script.queue_reply(Archive::Personas, "set-accepted");
        desk.saves();
        desk.until_closed();
        assert_eq!(wrote(&desk.a), [stores(RECORDED)], "{case}");
    }
}

/// Studio may hold other three than those shown, whatever became of the
/// save. Until they were read again nothing saves them or starts a session
/// with one, in any window; the sheet then shows them as read, and a new
/// save needs a new choice and a new press.
#[test]
fn a_save_nothing_confirms_locks_every_window_until_the_personas_are_read() {
    fn altered(script: &Script, change: fn(&mut Value)) {
        script.queue_altered(Archive::Personas, "set-accepted", |reply| {
            change(&mut reply["result"]);
        });
    }
    // Its name, and what Studio answers.
    type Case = (&'static str, fn(&Recorder));
    let cases: [Case; 5] = [
        ("another three", |a| {
            altered(&a.script, |result| {
                result["slots"].as_array_mut().unwrap().swap(0, 1);
            });
        }),
        ("one no longer ready", |a| {
            altered(&a.script, |result| {
                result["slots"][0]["state"] = json!("unsupported");
            });
        }),
        ("another version of one", |a| {
            altered(&a.script, |result| {
                result["slots"][0]["version"] = json!("2.0.0");
            });
        }),
        ("no answer", |a| {
            altered(&a.script, |_| {});
            a.lose_next("session.set_personas");
        }),
        ("an answer that is none", |a| {
            altered(&a.script, |result| *result = json!({}));
        }),
    ];
    for (case, answer) in cases {
        let mut desk = pending();
        let (other, second) = apart::beside(&mut desk);
        assert!(apart::may_send(&desk, second), "{case}");
        // Studio's three are others by now.
        desk.a
            .script
            .always("session.personas", read_of([CODE, FORK, CHAT]));
        let read = desk.a.hold_next("session.personas");
        answer(&desk.a);
        desk.a.take_captured();
        desk.saves();
        desk.until_says("Studio didn\u{2019}t confirm the change. Reading its personas\u{2026}");
        for key in [SAVE, RESTORE] {
            assert!(!takes(&desk.rig.rt, key), "{case}: {key}");
        }
        for id in [desk.id, second] {
            assert!(!apart::may_send(&desk, id), "{case}: a form sends");
        }
        // Another window has no save to press either.
        let review = desk.rig.rt.with_window(&other, |rt| {
            rt.update(move |s, tx| saves::open(s, second, tx));
            let window = rt.state.windows.id(Some(other.as_str())).unwrap();
            rt.update(move |s, _| {
                assert!(!saves::choose(s, window, 0, CUSTOM));
            });
            sheet_in(&rt.state, window).expect("its sheet").review()
        });
        assert_eq!(review, Some(None), "{case}");
        desk.rig.settle();
        assert_eq!(wrote(&desk.a), [stores(RECORDED)], "{case}");

        read.send(()).unwrap();
        desk.until_says(
            "Studio didn\u{2019}t confirm the change. These are its three personas now.",
        );
        assert_eq!(
            names(&desk.rig),
            ["Code", "Forked code helper", "Chat"],
            "{case}"
        );
        assert!(!takes(&desk.rig.rt, SAVE), "{case}: nothing was chosen yet");
        // Code is one of them, so both forms can send again.
        for id in [desk.id, second] {
            desk.rig.until("a form sends", |rig| {
                forms::form(&rig.rt.state, id).is_some_and(|form| form.review().is_some())
            });
        }
        desk.rig.settle();
        assert!(wrote(&desk.a).is_empty(), "{case}: sent on its own");
        desk.puts(1, WEB);
        assert!(element(&desk.rig.rt, LINE).is_none(), "{case}");
        accepts(&desk.a.script, [CODE, WEB, CHAT]);
        desk.saves();
        desk.until_closed();
        assert_eq!(wrote(&desk.a), [stores([CODE, WEB, CHAT])], "{case}");
    }
}

/// A read that came while the save was out says one of the three is another
/// version now, so the save that went through is not what was reviewed.
#[test]
fn personas_changed_while_the_save_was_out_are_read_again() {
    let mut desk = pending();
    let id = desk.id;
    let held = desk.a.hold_next("session.set_personas");
    desk.a.script.queue_reply(Archive::Personas, "set-accepted");
    desk.saves();
    assert!(drawn_text(&desk.rig.rt, SAVING_WORDS));
    let mut newer = personas_of("read-default");
    for candidate in newer["result"]["candidates"].as_array_mut().unwrap() {
        if candidate["persona"] == CUSTOM {
            candidate["version"] = json!("2.0.0");
        }
    }
    desk.a.script.always("session.personas", newer);
    let reads = desk.a.script.persona_reads();
    desk.rig.rt.update(move |s, _| forms::read_again(s, id));
    desk.rig.until("the newer read", |rig| {
        rig.host()
            .engine()
            .persona_choices(&key(A))
            .is_some_and(|choices| {
                choices
                    .candidates()
                    .iter()
                    .any(|one| one.candidate.version == "2.0.0")
            })
    });
    desk.rig.settle();
    assert_eq!(
        names(&desk.rig),
        RECORDED_NAMES,
        "the draft being saved stays as it was pressed"
    );
    desk.a
        .script
        .always("session.personas", personas_of("read-stored"));
    held.send(()).unwrap();
    desk.until_says("Studio didn\u{2019}t confirm the change. These are its three personas now.");
    assert_eq!(names(&desk.rig), RECORDED_NAMES);
    assert!(!takes(&desk.rig.rt, SAVE));
    assert!(desk.a.script.persona_reads() >= reads + 2);
    assert_eq!(wrote(&desk.a), [stores(RECORDED)]);
}

/// Where the read that would settle it fails too, Check again reads once
/// more and writes nothing.
#[test]
fn personas_that_cannot_be_read_after_a_save_are_read_by_check_again() {
    let mut desk = pending();
    desk.a.script.queue_reply(Archive::Personas, "set-accepted");
    desk.a.lose_next("session.set_personas");
    desk.a.lose_next("session.personas");
    desk.saves();
    let says = "Studio didn\u{2019}t confirm the change, and its personas couldn\u{2019}t be read.";
    desk.until_says(says);
    desk.rig.settle();
    assert!(!takes(&desk.rig.rt, SAVE));
    assert!(!desk.sends());
    assert_eq!(wrote(&desk.a), [stores(RECORDED)]);
    let reads = desk.a.script.persona_reads();

    // Another read that fails says the same again.
    desk.a.lose_next("session.personas");
    desk.clicks(AGAIN);
    desk.rig.until("another read", |rig| {
        rig.host().engine().persona_choices(&key(A)).is_some() && drawn_text(&rig.rt, says)
    });
    desk.rig.until("Check again", |rig| takes(&rig.rt, AGAIN));
    assert_eq!(desk.a.script.persona_reads(), reads + 1);

    desk.a
        .script
        .always("session.personas", personas_of("read-stored"));
    focus(&mut desk.rig.rt, AGAIN);
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(focused(&desk.rig.rt).as_deref(), Some(SURFACE));
    desk.until_says("Studio didn\u{2019}t confirm the change. These are its three personas now.");
    assert_eq!(names(&desk.rig), RECORDED_NAMES);
    assert!(!drawn_text(&desk.rig.rt, READING_PERSONAS));
    assert!(wrote(&desk.a).is_empty(), "Check again wrote");
}

/// A sheet closed while its save is out shows nothing of how it ended, but
/// the form under it does what the answer says all the same.
#[test]
fn a_sheet_closed_while_its_save_is_out_leaves_the_answer_to_the_form() {
    for lost in [false, true] {
        let mut desk = pending();
        let held = desk.a.hold_next("session.set_personas");
        if lost {
            desk.a
                .script
                .queue_altered(Archive::Personas, "set-accepted", |reply| {
                    reply["result"] = json!({});
                });
            desk.a.script.always("session.personas", read_of(RECORDED));
        } else {
            accepts(&desk.a.script, RECORDED);
        }
        desk.saves();
        press(&mut desk.rig.rt, Key::Escape);
        assert!(sheet(&desk.rig).is_none());
        let reads = desk.a.script.persona_reads();
        held.send(()).unwrap();
        desk.rig.until("the three saved", |rig| {
            forms::slots(&rig.rt.state, desk.id)
                .is_some_and(|(slots, now)| now && slots[0].slot.persona == CUSTOM)
        });
        assert_eq!(
            desk.a.script.persona_reads() - reads,
            usize::from(lost),
            "read again only where nothing confirmed it"
        );
        assert_eq!(wrote(&desk.a), [stores(RECORDED)]);
        assert_eq!(desk.form().picks().persona.as_deref(), Some(CODE));
        desk.until_sends();
    }
}
