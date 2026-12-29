//! The combined preview of the choices, the press on Remove and the
//! answer to its one write. Every write a press lets through is kept by a
//! recorder, so each case states exactly how many writes it added.

use std::time::Instant;

use super::*;
use crate::gate::{Gate, Operation, Press};

pub(super) const RECEIPT: &str = "e406b4d621bd4ce9b8cb6196ecb90c5d";
const SUMMARY: &str = "Remove project \"field-notes\" and delete the selected groups on ‹Studio›";
const PREVIEW: &str = "project.remove_preview";

/// The digest the registry gives the combined preview. The registration
/// alone has another ("a" × 64, in `plan`).
fn combined_digest() -> String {
    "b".repeat(64)
}

/// Hands out the reads due now, which must be the combined preview alone.
fn preview_read(editor: &mut Editor) -> Read {
    let mut reads = editor.reads();
    assert_eq!(reads.len(), 1, "one read is due: the preview");
    let read = reads.pop().unwrap();
    assert_eq!(read.request.op().name(), PREVIEW);
    assert_eq!(read.computer, A, "the serving computer previews");
    read
}

#[test]
fn provider_unavailable_retries_the_combined_preview_before_allowing_removal() {
    let mut editor = pair();
    let reads = editor.reads();
    answer_all(&mut editor, reads, RETRY_START);
    let first = preview_read(&mut editor);
    let unavailable =
        refused(json!({"code": "provider_unavailable", "message": "ask again shortly"}));
    assert_eq!(
        editor.answer(first.ticket, Err(unavailable), RETRY_START),
        Answered::Accepted
    );
    assert!(matches!(
        editor.draw(RETRY_START).shown,
        Shown::Review {
            confirmation: Confirmation::Checking(_),
            ..
        }
    ));
    assert!(editor.reads().is_empty());
    editor.tick(RETRY_START + 2_000);
    let again = preview_read(&mut editor);
    assert_eq!(again.request.params(), first.request.params());
    let reply = previewed(&again.request);
    assert_eq!(
        editor.answer(again.ticket, bytes(&reply), RETRY_START + 2_000),
        Answered::Accepted
    );
    assert!(matches!(
        editor.draw(RETRY_START + 2_000).shown,
        Shown::Review {
            confirmation: Confirmation::Ready { .. },
            ..
        }
    ));
}

/// The registry's reply to a combined preview. This is a synthetic reply
/// in the shape of the recorded reviewed preview
/// (`fixtures/project-removal-v1/served.json`, case
/// `preview-reviewed-groups`), for this test's project: the registration,
/// computers and effects of `plan(true, &[A])`, a digest of its own, and one
/// affected row written from each entry of the request.
pub(super) fn previewed(request: &Request) -> Value {
    let name = |id: &Value| if id == A { "Studio" } else { "Workshop" };
    let rows: Vec<Value> = request.params()["owners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let ids = match entry.get("shared_with") {
                Some(list) => list.as_array().unwrap().clone(),
                None => vec![entry["computer"].clone()],
            };
            let computers: Vec<_> = ids
                .iter()
                .map(|id| json!({"id": id, "name": name(id)}))
                .collect();
            json!({
                "computers": computers,
                "module": entry["module"],
                "scope": entry["scope"],
                "selected_groups": entry["selected"].as_array().unwrap().len(),
            })
        })
        .collect();
    json!({"result": {
        "project": {"project_id": "notes", "name": "field-notes"},
        "shared": true,
        "computers": [{"machine_id": A, "name": "Studio", "folders": 1}],
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": combined_digest(),
        "affected": rows,
        "operator_summary": SUMMARY,
    }})
}

pub(super) fn bytes(body: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(body).unwrap())
}

/// The registry's receipt for the removal. A synthetic reply in the shape
/// of the recorded `remove-reviewed-groups` reply in the same file.
pub(super) fn removed() -> Result<Vec<u8>, CallError> {
    bytes(&json!({"result": {
        "generation": 11,
        "project_id": "notes",
        "removal_id": RECEIPT,
    }}))
}

/// Answers the reviews and then the preview of nothing checked.
fn ready_from(mut editor: Editor) -> Editor {
    let reads = editor.reads();
    answer_all(&mut editor, reads, NOW);
    answer_preview(&mut editor);
    editor
}

fn ready() -> Editor {
    ready_from(pair())
}

/// Answers the preview due now with its matching reply.
fn answer_preview(editor: &mut Editor) {
    let read = preview_read(editor);
    let reply = previewed(&read.request);
    assert_eq!(
        editor.answer(read.ticket, bytes(&reply), NOW),
        Answered::Accepted
    );
    assert!(matches!(confirmation(editor), Confirmation::Ready { .. }));
}

fn confirmation(editor: &Editor) -> Confirmation {
    match editor.draw(NOW).shown {
        Shown::Review { confirmation, .. } => confirmation,
        other => panic!("expected the review, got {other:?}"),
    }
}

fn footer(editor: &Editor) -> Footer {
    match editor.draw(NOW).shown {
        Shown::Review { footer, .. } => footer,
        other => panic!("expected the review, got {other:?}"),
    }
}

/// A press on the button the current draw shows.
fn confirm(editor: &Editor) -> Confirm {
    Confirm {
        opening: OPENING,
        revision: editor.revision(),
    }
}

fn check(editor: &mut Editor, computer: &str, group: GroupId, checked: bool) {
    let press = press(editor, computer, group, checked);
    assert_eq!(editor.toggle(press, NOW), Pressed::Changed);
}

/// The `params` of one write's body.
fn params(write: &[u8]) -> Value {
    let body: Value = serde_json::from_slice(write).unwrap();
    assert_eq!(body["method"], "project.remove");
    body["params"].clone()
}

/// Every write a press let through, as the bytes that left. It stands in
/// for the connection: nothing in these tests sends anything.
#[derive(Default)]
struct Recorder {
    writes: Vec<Vec<u8>>,
}

impl Recorder {
    /// A press the input gate lets through.
    fn press(
        &mut self,
        editor: &mut Editor,
        press: Confirm,
        now_ms: u64,
    ) -> Result<SendTicket, Refusal> {
        self.press_through(editor, press, |_| true, now_ms)
    }

    /// A press the review must refuse before it asks the input gate.
    fn refused(&mut self, editor: &mut Editor, press: Confirm, now_ms: u64) -> Refusal {
        let asked = std::cell::Cell::new(false);
        let refusal = self
            .press_through(
                editor,
                press,
                |_| {
                    asked.set(true);
                    true
                },
                now_ms,
            )
            .err()
            .expect("the press is refused");
        assert!(
            !asked.get(),
            "a press the review refuses never reaches the gate"
        );
        refusal
    }

    fn press_through(
        &mut self,
        editor: &mut Editor,
        press: Confirm,
        allow: impl FnOnce(&Operation) -> bool,
        now_ms: u64,
    ) -> Result<SendTicket, Refusal> {
        let mut authorized = None;
        let write = editor.confirm(
            press,
            |operation| {
                authorized = Some(operation.clone());
                allow(operation)
            },
            now_ms,
        )?;
        assert_eq!(write.computer, A, "the write goes to the serving computer");
        // The gate authorised exactly the bytes that leave.
        let operation = authorized.expect("the gate was asked");
        assert_eq!(operation.kind, "project.remove");
        assert_eq!(operation.target, "notes");
        assert_eq!(operation.choice.as_bytes(), write.request.body());
        self.writes.push(write.request.body());
        Ok(write.ticket)
    }
}

#[test]
fn nothing_checked_is_still_previewed_and_only_its_match_offers_remove() {
    let mut writes = Recorder::default();
    let mut editor = reviewed();
    assert_eq!(
        confirmation(&editor),
        Confirmation::Checking(CHECKING_CHANGES)
    );
    assert_eq!(CHECKING_CHANGES, "Checking what will change…");
    assert!(!footer(&editor).enabled);
    let early = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, early, NOW), Refusal::NotReady);

    let read = preview_read(&mut editor);
    let owners = read.request.params()["owners"].as_array().unwrap().clone();
    // Every review has its entry, with nothing selected.
    assert_eq!(owners.len(), 5);
    assert!(owners.iter().all(|o| o["selected"] == json!([])));
    let reply = previewed(&read.request);
    let before = editor.revision();
    assert_eq!(
        editor.answer(read.ticket, bytes(&reply), NOW),
        Answered::Accepted
    );
    assert!(
        editor.revision() > before,
        "a preview's reply moves the revision"
    );
    assert_eq!(
        confirmation(&editor),
        Confirmation::Ready {
            summary: SUMMARY.into()
        }
    );
    assert_eq!(
        footer(&editor),
        Footer {
            selected: 0,
            text: "No data selected for deletion".into(),
            button: "Remove project",
            enabled: true,
        }
    );
    assert!(editor.reads().is_empty(), "nothing more is read");

    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    assert_eq!(writes.writes.len(), 1);
    let sent = params(&writes.writes[0]);
    // The combined preview's digest is the one carried into the removal,
    // never the registration's.
    assert_eq!(sent["plan_digest"], json!(combined_digest()));
    assert_ne!(sent["plan_digest"], json!("a".repeat(64)));
    assert_eq!(sent["request_key"], "key-1");
    assert_eq!(sent["project_id"], "notes");
    assert_eq!(sent["owners"], json!(owners));
    assert_eq!(editor.draw(NOW).shown, Shown::Sending);

    assert_eq!(editor.complete(ticket, removed()), Completed::Removed);
    assert!(matches!(editor.draw(NOW).shown, Shown::Removed(_)));
    let progress = editor.progress().expect("a confirmed removal is followed");
    assert_eq!(progress.generation(), 11);
    assert!(progress.rows().is_empty(), "nothing was checked");
    let after = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, after, NOW), Refusal::NotReady);
    assert_eq!(writes.writes.len(), 1);
}

#[test]
fn a_preview_overtaken_by_a_check_and_uncheck_never_arms_remove() {
    for hand_out_the_middle_one in [false, true] {
        let mut writes = Recorder::default();
        let mut editor = reviewed();
        let first = preview_read(&mut editor);
        check(&mut editor, A, GroupId::Notes, true);
        if hand_out_the_middle_one {
            let middle = preview_read(&mut editor);
            assert_ne!(middle.request, first.request);
        }
        check(&mut editor, A, GroupId::Notes, false);
        let second = preview_read(&mut editor);
        // The replacement asks exactly what the first one asked.
        assert_eq!(second.request, first.request);

        // The first one's reply, identical to the reply the replacement
        // expects, arrives first: it is dropped unread.
        let reply = previewed(&first.request);
        let before = editor.revision();
        assert_eq!(
            editor.answer(first.ticket, bytes(&reply), NOW),
            Answered::Stale
        );
        assert_eq!(editor.revision(), before);
        assert_eq!(
            confirmation(&editor),
            Confirmation::Checking(CHECKING_CHANGES)
        );
        assert!(!footer(&editor).enabled);
        let press = confirm(&editor);
        assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::NotReady);

        let reply = previewed(&second.request);
        assert_eq!(
            editor.answer(second.ticket, bytes(&reply), NOW),
            Answered::Accepted
        );
        assert!(footer(&editor).enabled);
        let press = confirm(&editor);
        writes.press(&mut editor, press, NOW).unwrap();
        assert_eq!(writes.writes.len(), 1);
    }
}

#[test]
fn a_change_gives_up_the_built_removal_and_its_press() {
    let mut writes = Recorder::default();
    let mut editor = ready();
    let drawn = confirm(&editor);
    check(&mut editor, A, GroupId::Notes, true);
    assert_eq!(
        confirmation(&editor),
        Confirmation::Checking(CHECKING_CHANGES)
    );
    assert_eq!(writes.refused(&mut editor, drawn, NOW), Refusal::Stale);
    let read = preview_read(&mut editor);
    let notes = read.request.params()["owners"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["computer"] == A && o["selected"] == json!(["notes"]));
    assert!(notes, "the new preview asks for the checked notes");
    let reply = previewed(&read.request);
    editor.answer(read.ticket, bytes(&reply), NOW);
    assert_eq!(footer(&editor).text, "1 group selected for deletion");
    assert_eq!(footer(&editor).button, "Remove and delete selected");
    let press = confirm(&editor);
    writes.press(&mut editor, press, NOW).unwrap();
    assert_eq!(
        params(&writes.writes[0])["owners"],
        read.request.params()["owners"]
    );
}

#[test]
fn a_preview_reply_that_does_not_match_stops_with_no_second_preview_and_no_write() {
    type Edit = fn(&mut Value);
    let reply_cases: [(Edit, &str); 9] = [
        // A computer the registration named is missing.
        (|r| r["result"]["computers"] = json!([]), STUDIO_REFUSED),
        (
            |r| r["result"]["effects"] = json!([{"code": "registration_removed"}]),
            STUDIO_REFUSED,
        ),
        // Only some of the request's entries are answered.
        (
            |r| {
                r["result"]["affected"].as_array_mut().unwrap().pop();
            },
            STUDIO_REFUSED,
        ),
        // The shared entry lists the computer that issues the shared
        // deletion twice, or lists another computer first.
        (
            |r| r["result"]["affected"][0]["computers"][1]["id"] = json!(A),
            STUDIO_REFUSED,
        ),
        (
            |r| {
                r["result"]["affected"][0]["computers"]
                    .as_array_mut()
                    .unwrap()
                    .reverse()
            },
            STUDIO_REFUSED,
        ),
        // One computer under two names.
        (
            |r| r["result"]["affected"][1]["computers"][0]["name"] = json!("Attic"),
            STUDIO_REFUSED,
        ),
        // Missing members.
        (
            |r| {
                r["result"]
                    .as_object_mut()
                    .unwrap()
                    .remove("operator_summary");
            },
            STUDIO_REFUSED,
        ),
        (
            |r| {
                r["result"].as_object_mut().unwrap().remove("plan_digest");
            },
            STUDIO_REFUSED,
        ),
        // Another project's registration.
        (
            |r| r["result"]["project"]["name"] = json!("other"),
            STUDIO_REFUSED,
        ),
    ];
    type Answer = fn(&Request) -> Result<Vec<u8>, CallError>;
    let mut cases: Vec<(Answer, Option<Edit>, &str)> = reply_cases
        .iter()
        .map(|&(edit, text)| (bytes_of_preview as Answer, Some(edit), text))
        .collect();
    cases.extend([
        // The registry's own refusals before anything was sent.
        (
            (|_| {
                Err(refused(json!({
                    "code": "operator_presence_unavailable",
                    "message": "No one can confirm on this computer."
                })))
            }) as Answer,
            None,
            "This computer couldn’t ask you to verify it’s you. Nothing was removed.",
        ),
        (
            (|_| {
                Err(refused(json!({
                    "code": "bound_by_live_agent",
                    "message": "A Fonso works here.",
                    "detail": {"agent_ids": ["mira"]}
                })))
            }) as Answer,
            None,
            "A Fonso still works here. Move, archive or retire it before removing this registration.",
        ),
        (
            (|_| Err(CallError::OutcomeUnknown("lost".into()))) as Answer,
            None,
            STUDIO_UNANSWERED,
        ),
    ]);
    for (answer, edit, text) in cases {
        let mut writes = Recorder::default();
        let mut editor = reviewed();
        let read = preview_read(&mut editor);
        let result = match edit {
            Some(edit) => {
                let mut reply = previewed(&read.request);
                edit(&mut reply);
                bytes(&reply)
            }
            None => answer(&read.request),
        };
        assert_eq!(editor.answer(read.ticket, result, NOW), Answered::Accepted);
        assert_eq!(stopped(&editor).as_deref(), Some(text));
        assert!(editor.reads().is_empty(), "no preview is asked again");
        let press = confirm(&editor);
        assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::NoReview);
        assert!(writes.writes.is_empty());
    }
}

/// Only used to give the reply cases above the type of the others.
fn bytes_of_preview(request: &Request) -> Result<Vec<u8>, CallError> {
    bytes(&previewed(request))
}

#[test]
fn every_new_removal_gets_a_new_key_and_only_a_retry_repeats_one() {
    let counter = Arc::new(AtomicU64::new(0));
    let opening = || {
        open_with(
            plan(true, &[A]),
            roster(&[(A, "Studio"), (B, "Workshop")]),
            keys(&counter),
        )
    };
    let mut writes = Recorder::default();
    // The first removal is built, with key-1, and given up unsent when a
    // choice changes; the new one gets key-2.
    let mut editor = ready_from(opening());
    check(&mut editor, A, GroupId::Notes, true);
    answer_preview(&mut editor);
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    assert_eq!(params(&writes.writes[0])["request_key"], "key-2");

    // No answer: the outcome is unknown, and only a new press sends again.
    let drawn = confirm(&editor);
    assert_eq!(
        editor.complete(ticket, Err(CallError::OutcomeUnknown("lost".into()))),
        Completed::Unknown
    );
    assert_eq!(
        editor.draw(NOW).shown,
        Shown::Unknown {
            text: "The removal could not be confirmed.",
            retry: Some("Try removal again"),
        }
    );
    assert!(editor.reads().is_empty());
    assert_eq!(writes.writes.len(), 1, "nothing is sent again on its own");
    assert_eq!(writes.refused(&mut editor, drawn, NOW), Refusal::Stale);
    let again = confirm(&editor);
    let ticket = writes.press(&mut editor, again, NOW).unwrap();
    assert_eq!(writes.writes.len(), 2);
    assert_eq!(writes.writes[1], writes.writes[0], "the same bytes and key");
    assert_eq!(editor.complete(ticket, removed()), Completed::Removed);

    // Opening the same project again is a new removal with a new key.
    let mut reopened = ready_from(opening());
    let press = confirm(&reopened);
    writes.press(&mut reopened, press, NOW).unwrap();
    assert_eq!(params(&writes.writes[2])["request_key"], "key-3");
}

#[test]
fn a_press_the_review_or_the_input_gate_refuses_writes_nothing() {
    let mut writes = Recorder::default();
    let mut editor = ready();
    let stale = Confirm {
        revision: editor.revision() - 1,
        ..confirm(&editor)
    };
    assert_eq!(writes.refused(&mut editor, stale, NOW), Refusal::Stale);
    // A press from another opening, as one in another window would be.
    let elsewhere = Confirm {
        opening: OPENING + 1,
        ..confirm(&editor)
    };
    assert_eq!(writes.refused(&mut editor, elsewhere, NOW), Refusal::Stale);

    // A covering dialog outdates the press drawn before it and refuses any
    // press while it stays.
    let before_cover = confirm(&editor);
    editor.cover();
    assert_eq!(
        writes.refused(&mut editor, before_cover, NOW),
        Refusal::Stale
    );
    let under = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, under, NOW), Refusal::Covered);
    editor.uncover();

    // The input gate's refusals: a window driven only to be looked at, a
    // held key repeating, and a window raised under the press.
    let now = Instant::now();
    let mut looking = Gate::settled(now);
    looking.look_only();
    let mut settled = Gate::settled(now);
    let mut raised = Gate::just_activated(now);
    let refusals: [(&mut Gate, Press); 3] = [
        (&mut looking, Press::Direct),
        (&mut settled, Press::of_key(true)),
        (&mut raised, Press::Direct),
    ];
    for (gate, input) in refusals {
        let press = confirm(&editor);
        let refusal = writes
            .press_through(
                &mut editor,
                press,
                |op| gate.press(op, input, now).is_ok(),
                NOW,
            )
            .err();
        assert_eq!(refusal, Some(Refusal::Gate));
    }
    assert!(writes.writes.is_empty());
    assert!(footer(&editor).enabled, "a refused press changes nothing");

    let press = confirm(&editor);
    writes
        .press_through(
            &mut editor,
            press,
            |op| settled.press(op, Press::Direct, now).is_ok(),
            NOW,
        )
        .unwrap();
    assert_eq!(writes.writes.len(), 1);
    // The press that sent can't send again.
    assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::Stale);
    let next = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, next, NOW), Refusal::NotReady);
    assert_eq!(writes.writes.len(), 1);
}

#[test]
fn a_change_between_drawing_and_release_refuses_the_press() {
    let mut writes = Recorder::default();
    let mut editor = ready();
    // The pointer goes down on this draw.
    let down = editor.draw(NOW);
    assert!(matches!(
        down.shown,
        Shown::Review {
            confirmation: Confirmation::Ready { .. },
            ..
        }
    ));
    let held = Confirm {
        opening: down.opening,
        revision: down.revision,
    };
    // A choice changes and changes back, and Remove is offered again under
    // the pointer, drawn from a new preview of the same choices.
    check(&mut editor, B, GroupId::Notes, true);
    check(&mut editor, B, GroupId::Notes, false);
    answer_preview(&mut editor);
    let redrawn = editor.draw(NOW);
    assert!(redrawn.revision > down.revision);
    assert_eq!(redrawn.shown, down.shown, "the button looks just the same");
    assert_eq!(writes.refused(&mut editor, held, NOW), Refusal::Stale);
    assert!(writes.writes.is_empty());

    // A dialog that opened and closed meanwhile outdates the press too.
    let down = confirm(&editor);
    editor.cover();
    editor.uncover();
    assert_eq!(writes.refused(&mut editor, down, NOW), Refusal::Stale);
    let fresh = confirm(&editor);
    writes.press(&mut editor, fresh, NOW).unwrap();
    assert_eq!(writes.writes.len(), 1);
}

#[test]
fn a_review_that_expires_between_preview_and_press_writes_nothing() {
    let mut writes = Recorder::default();
    let mut editor = ready();
    let press = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, press, END), Refusal::NoReview);
    assert_eq!(stopped(&editor).as_deref(), Some(EXPIRED));
    assert!(writes.writes.is_empty());
    assert!(editor.reads().is_empty());
}

#[test]
fn an_answer_after_the_send_is_final_or_unknown_and_writes_nothing_more() {
    // A refusal is final.
    let mut writes = Recorder::default();
    let mut editor = ready();
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    let declined = refused(json!({"code": "operator_declined", "message": "Declined."}));
    assert_eq!(editor.complete(ticket, Err(declined)), Completed::Refused);
    assert_eq!(
        editor.draw(NOW).shown,
        Shown::Refused {
            text: "Removal cancelled. Nothing was removed.".into(),
            cannot_ask: false,
        }
    );
    let press = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::NotReady);
    assert_eq!(writes.writes.len(), 1);

    // An answer that can't be read leaves the outcome unknown, and never
    // says that nothing happened.
    let mut editor = ready();
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    assert_eq!(
        editor.complete(ticket, Ok(b"{}".to_vec())),
        Completed::Unknown
    );
    assert_eq!(
        editor.draw(NOW).shown,
        Shown::Unknown {
            text: UNKNOWN,
            retry: Some(RETRY),
        }
    );
    assert_eq!(writes.writes.len(), 2);

    // Another removal's ticket, even from an opening with the same number
    // and connection, answers nothing here.
    let mut one = ready();
    let mut other = ready();
    let press = confirm(&one);
    let mine = writes.press(&mut one, press, NOW).unwrap();
    let press = confirm(&other);
    let theirs = writes.press(&mut other, press, NOW).unwrap();
    assert_eq!(one.complete(theirs, removed()), Completed::Stale);
    assert_eq!(one.draw(NOW).shown, Shown::Sending);
    assert_eq!(one.complete(mine, removed()), Completed::Removed);
    assert_eq!(writes.writes.len(), 4);
}

#[test]
fn a_send_keeps_its_answer_when_the_registration_disappears_or_the_review_expires() {
    let gone: Listing = serde_json::from_value(json!({"workspaces": [], "projects": []})).unwrap();
    let mut writes = Recorder::default();
    let mut editor = ready();
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    let before = editor.revision();
    editor.registry(&gone);
    editor.tick(END);
    assert_eq!(editor.revision(), before);
    assert_eq!(editor.draw(END).shown, Shown::Sending);
    assert_eq!(editor.complete(ticket, removed()), Completed::Removed);
    assert!(matches!(editor.draw(END).shown, Shown::Removed(_)));

    // The registration disappearing after a lost answer says nothing
    // either: the outcome stays unknown.
    let mut editor = ready();
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    editor.complete(ticket, Err(CallError::NotSent("lost".into())));
    editor.registry(&gone);
    assert!(matches!(editor.draw(NOW).shown, Shown::Unknown { .. }));
}

#[test]
fn a_changed_connection_or_membership_leaves_the_outcome_unknown_and_never_resends() {
    let epoch = |e| Link {
        computer: A.into(),
        epoch: e,
    };
    let unknown = Shown::Unknown {
        text: UNKNOWN,
        retry: None,
    };
    // A new connection while the send is on its way: its answer, even a
    // receipt, can no longer be taken.
    let mut writes = Recorder::default();
    let mut editor = ready();
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    editor.link(epoch(8));
    assert_eq!(editor.draw(NOW).shown, unknown);
    assert_eq!(editor.complete(ticket, removed()), Completed::Stale);
    assert_eq!(editor.draw(NOW).shown, unknown);
    let press = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::NotReady);
    assert_eq!(writes.writes.len(), 1);

    // After an unknown outcome, a new connection, another membership or the
    // review's expiry closes Try removal again.
    let changes: [fn(&mut Editor); 2] = [
        |e| {
            e.link(Link {
                computer: A.into(),
                epoch: 9,
            })
        },
        |e| e.roster(roster(&[(A, "Studio"), (B, "Garage")])),
    ];
    for change in changes {
        let mut writes = Recorder::default();
        let mut editor = ready();
        let press = confirm(&editor);
        let ticket = writes.press(&mut editor, press, NOW).unwrap();
        editor.complete(ticket, Err(CallError::OutcomeUnknown("lost".into())));
        change(&mut editor);
        assert_eq!(editor.draw(NOW).shown, unknown);
        let press = confirm(&editor);
        assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::NotReady);
        assert_eq!(writes.writes.len(), 1);
    }
    let mut writes = Recorder::default();
    let mut editor = ready();
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    editor.complete(ticket, Err(CallError::OutcomeUnknown("lost".into())));
    assert_eq!(editor.draw(END).shown, unknown);
    let press = confirm(&editor);
    assert_eq!(
        writes.refused(&mut editor, press, END),
        Refusal::Held(confirmation::Held::Expired)
    );
    assert_eq!(writes.writes.len(), 1);
}

#[test]
fn a_send_completes_under_a_covering_dialog_and_leaves_it_covering() {
    let mut writes = Recorder::default();
    let mut editor = ready();
    let press = confirm(&editor);
    let ticket = writes.press(&mut editor, press, NOW).unwrap();
    editor.cover();
    assert_eq!(editor.complete(ticket, removed()), Completed::Removed);
    assert!(matches!(editor.draw(NOW).shown, Shown::Removed(_)));
    let press = confirm(&editor);
    assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::Covered);
    assert_eq!(writes.writes.len(), 1);
}

#[test]
fn chats_that_are_all_in_use_leave_only_warnings_and_remove_still_needs_its_preview() {
    let mut editor = pair();
    for read in editor.reads() {
        let mut body: Value = serde_json::from_slice(&reply(&read)).unwrap();
        if module(&read) == "prefrontal" {
            // A service leaves out a group with nothing in it.
            body["result"]["groups"] = json!([]);
        }
        let answer = Ok(serde_json::to_vec(&body).unwrap());
        assert_eq!(editor.answer(read.ticket, answer, NOW), Answered::Accepted);
    }
    let Shown::Review { sections, .. } = editor.draw(NOW).shown else {
        panic!("the review is complete");
    };
    let studio = &sections[1];
    assert_eq!(studio.heading, "Studio · This computer");
    assert_eq!(
        studio.rows[..2],
        [
            Row::Warning("1 quick session is still in use and will stay.".into()),
            Row::Warning("2 worker chats are still in use and will stay.".into()),
        ]
    );
    assert!(!studio.rows.iter().any(|row| matches!(row, Row::Records(_))));
    assert_eq!(
        confirmation(&editor),
        Confirmation::Checking(CHECKING_CHANGES)
    );
    answer_preview(&mut editor);
    let mut writes = Recorder::default();
    let press = confirm(&editor);
    writes.press(&mut editor, press, NOW).unwrap();
    let owners = params(&writes.writes[0])["owners"].clone();
    let chats: Vec<_> = owners
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["module"] == "prefrontal")
        .map(|o| (o["computer"].clone(), o["selected"].clone()))
        .collect();
    assert_eq!(chats, [(json!(A), json!([])), (json!(B), json!([]))]);
}

#[test]
fn a_review_from_the_wrong_computer_or_with_missing_members_stops_before_any_preview() {
    type Edit = fn(&mut Value);
    let cases: [Edit; 3] = [
        // Answered for another computer than the one asked.
        |r| r["computer"] = json!(C),
        |r| {
            r.as_object_mut().unwrap().remove("review_digest");
        },
        |r| {
            r.as_object_mut().unwrap().remove("expires_at_ms");
        },
    ];
    for edit in cases {
        let mut writes = Recorder::default();
        let mut editor = pair();
        let mut reads = editor.reads();
        let last = reads.pop().unwrap();
        answer_all(&mut editor, reads, NOW);
        let mut body: Value = serde_json::from_slice(&reply(&last)).unwrap();
        edit(&mut body["result"]);
        let answer = Ok(serde_json::to_vec(&body).unwrap());
        assert_eq!(editor.answer(last.ticket, answer, NOW), Answered::Accepted);
        assert_eq!(stopped(&editor).as_deref(), Some(WORKSHOP_REFUSED));
        assert!(editor.reads().is_empty(), "no preview is asked");
        let press = confirm(&editor);
        assert_eq!(writes.refused(&mut editor, press, NOW), Refusal::NoReview);
        assert!(writes.writes.is_empty());
    }
}
