//! The save of a reviewed email rule, driven through exactly the calls the
//! form makes (the contract in `save`'s documentation): it draws a review,
//! asks for Allow sending's token, presses with it, and polls. This
//! computer's rules module stands in behind the two calls the save makes on
//! this computer, opening the pinned route and its one request
//! (`route::StandIn`); a paired computer is a recorder behind its own link.
//! Request calls and the requests that reached the module are counted
//! apart.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::wire::connection_rules::email::{EmailRefusal, EmailRule};
use alfonso_core::wire::permissions::{self, EmailAccount, ListReply};
use subc_client_rs::RouteTargetPin;

use super::super::save::route::{Answer, StandIn};
use super::super::{AllowToken, SaveState};
use super::*;
use crate::source::module_catalog::PinRefusal;
use crate::source::module_catalog::tests::{
    publish_rules_pin_for_test, suspend_rules_pin_for_test,
};
use crate::source::permission_reads::PermissionsAt;

/// The daemon connection the rules module's pin is published on.
const EPOCH: u64 = 1;
/// The rules module's spawn the catalog verified.
const SPAWN: u64 = 11;

/// Settles the first window's gate for presses, for the whole test.
fn settle(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
}

/// This computer, ready to save: its senders read under an open watch, the
/// rules module pinned, and its stand-in behind the save's calls. Also the
/// watch's frames and the stand-in.
fn here_ready() -> (Rig, UnboundedSender<Vec<u8>>, StandIn) {
    let (here, frames) = computer();
    let mut rig = rig(here, &[]);
    settle(&mut rig);
    let module = StandIn::default();
    let stand_in = module.clone();
    rig.rt.update(move |s, _| {
        s.data.permission_reads.offers.saves.stand_in = Some(stand_in);
        publish_rules_pin_for_test(&mut s.data, EPOCH, SPAWN);
    });
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    (rig, frames, module)
}

/// The workshop, ready to save over its own link, with its frames.
fn workshop_ready() -> (Rig, UnboundedSender<Vec<u8>>, Arc<Recorder>) {
    let (here, _) = computer();
    let (workshop, frames) = workshop();
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    settle(&mut rig);
    rig.choose(WORKSHOP_BOX);
    let watching = workshop.clone();
    rig.until("the workshop's watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(WORKSHOP_BOX);
    (rig, frames, workshop)
}

/// What a press on Allow sending in `form` authorizes.
fn operation_of(form: &Form) -> Operation {
    rule_of(form).operation()
}

fn rule_of(form: &Form) -> EmailRule {
    form.review("").expect("a review").rule().expect("a rule")
}

/// The reply in which the rules module saved exactly `form`'s rule on
/// `computer`: one row per account, as Plexus lists them.
fn confirming(form: &Form, computer: &str) -> Value {
    let review = form.review("").unwrap();
    let recipients = rule_of(form).params()["email"]["recipients"].clone();
    let rows: Vec<Value> = review
        .accounts
        .iter()
        .enumerate()
        .map(|(at, account)| {
            let EmailAccount::Gmail {
                connection_id,
                address,
                credential_id,
                account_id,
            } = account
            else {
                panic!("a Gmail account");
            };
            json!({
                "id": format!("plxe_saved_{at}"),
                "module": "plexus",
                "scope": "email_send",
                "agent_id": review.agent_id,
                "holder": {"kind": "agent", "agent_id": review.agent_id},
                "email_scope": {
                    "account": {
                        "account_id": account_id,
                        "address": address,
                        "credential_id": credential_id,
                    },
                    "computer": computer,
                    "connection_id": connection_id,
                    "from": [address],
                    "method": "gmail",
                    "recipients": recipients,
                },
            })
        })
        .collect();
    json!({ "rules": rows })
}

/// A whole list of this computer's permissions in which Plexus answered with
/// its grants, as pays a save's debt.
fn covered_list() -> Result<ListReply, String> {
    let reply: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-email-scope-v1/served-list-new-reader.json"
    ))
    .unwrap();
    let body = bytes(&json!({ "result": reply["reply"] }));
    permissions::list_outcome_with_coverage(Ok(body))
}

/// The request `form`'s rule goes out as.
fn request_of(form: &Form) -> Value {
    json!({ "method": "rules.add", "params": rule_of(form).params() })
}

/// The pin the rules module's route is opened to.
fn pin(spawn: u64) -> RouteTargetPin {
    RouteTargetPin {
        incarnation: "daemon".into(),
        spawn,
    }
}

/// How many `rules.add` reached `recorder`.
fn writes(recorder: &Recorder) -> usize {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.write && asked.method == "rules.add")
        .count()
}

impl Rig {
    /// The form in `opening` changes what it draws: now `form`, with
    /// nothing typed under To.
    fn draw_review(&mut self, opening: Opening, form: &Form) {
        let form = form.clone();
        self.rt
            .update(move |s, _| s.data.draw_email_review(opening, Some((&form, ""))));
    }

    fn allowed(&self, opening: Opening) -> Option<AllowToken> {
        self.rt.state.data.email_allow(opening)
    }

    /// Waits until Allow sending may be pressed in `opening`, and gives its
    /// token.
    fn enabled(&mut self, opening: Opening) -> AllowToken {
        self.until("Allow sending enabled", move |s| {
            s.data.email_allow(opening).is_some()
        });
        self.allowed(opening).unwrap()
    }

    /// A key's press on Allow sending drawn with `token`, handled in the
    /// first window, where the form is.
    fn press_allow(&mut self, token: AllowToken) -> bool {
        let pressed = Rc::new(Cell::new(false));
        let out = pressed.clone();
        self.rt.update(move |s, tx| {
            out.set(s.press_email_allow(token, tx));
        });
        pressed.get()
    }

    /// A press on Allow sending drawn with `token`, in whichever window its
    /// form is, by a pointer when `pointer`.
    fn press_allow_as(&mut self, token: AllowToken, pointer: bool) -> bool {
        let pressed = Rc::new(Cell::new(false));
        let out = pressed.clone();
        self.rt.update(move |s, _| {
            out.set(s.press_email_allow_as(token, Press::Direct, pointer));
        });
        pressed.get()
    }

    /// Draws frames and polls the saves until `ready` holds, for at most
    /// ten seconds.
    fn saved_until(&mut self, what: &str, ready: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            self.rt.update(|s, _| {
                s.poll_email_saves();
            });
            if ready(&self.rt.state) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Draws frames and polls the saves for a while.
    fn settle_saves(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            self.rt.update(|s, _| {
                s.poll_email_saves();
            });
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn save_state(&self, opening: Opening) -> SaveState {
        self.rt.state.data.email_save_state(opening)
    }

    fn reserved(&self, at: PermissionsAt) -> bool {
        self.rt.state.data.email_pair_reserved(&at, ADA)
    }

    fn handed(&self) -> usize {
        self.rt.state.data.permission_reads.offers.saves.handed()
    }

    /// Whether the window of `opening` still holds an authorization for
    /// `operation`.
    fn holds(&self, opening: Opening, operation: &Operation) -> bool {
        let state = &self.rt.state;
        state
            .windows
            .get(opening.window)
            .gate
            .authorized(operation, crate::gate::now(state))
    }

    /// Lands the read this computer owes, as a whole list with Plexus's
    /// grants.
    fn pay_debt(&mut self) {
        self.rt.update(|s, _| {
            let (ticket, call) = s
                .data
                .begin_permission_read(false)
                .expect("the owed read starts with nothing in sight");
            assert_eq!(call.since, None, "it reads the whole list");
            s.data.permission_reply_landed(ticket, covered_list());
        });
    }
}

/// The contract the form follows, end to end on this computer: Allow
/// sending stays disabled until the route to the rules module has opened
/// over its pin, after the review was drawn. One press uses its
/// authorization once, after the senders read again matched, and sends
/// exactly the drawn rule once through that route. The save confirms, the
/// form may close, and the computer and Fonso stay held until a whole read
/// of this computer's permissions. Nothing presses the form again.
#[test]
fn a_press_saves_the_drawn_rule_once_over_the_route_opened_before_allow() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    assert_eq!(rig.allowed(opening), None, "nothing drawn yet");
    let open = module.hold_open();
    rig.draw_review(opening, &form);
    let opened = module.clone();
    rig.until("the route opening", move |_| opened.opens().len() == 1);
    assert_eq!(module.opens(), [pin(SPAWN)], "pinned to the catalog's row");
    rig.idle();
    assert_eq!(rig.allowed(opening), None, "Allow waits for the route");
    open.send(()).unwrap();
    let token = rig.enabled(opening);

    crate::gate::take_authorized();
    module.answer(Answer::Reply(bytes(
        &json!({ "result": confirming(&form, HERE) }),
    )));
    assert!(rig.press_allow(token));
    assert_eq!(rig.save_state(opening), SaveState::Resolving);
    assert!(!rig.press_allow(token), "a second press does nothing");
    rig.saved_until("the save's answer", move |s| {
        s.data.email_save_state(opening) != SaveState::Resolving
    });
    assert_eq!(
        rig.save_state(opening),
        SaveState::Confirmed { current: true }
    );
    assert_eq!(module.requests(), [request_of(&form)], "one request call");
    assert_eq!(module.forwards().len(), 1);
    assert_eq!(rig.handed(), 1);
    assert_eq!(crate::gate::take_authorized(), [operation_of(&form)]);
    assert_eq!(module.opens().len(), 1, "the route opened once");
    assert_eq!(rig.allowed(opening), None, "the review is spent");

    assert!(rig.reserved(PermissionsAt::Here));
    rig.pay_debt();
    assert!(!rig.reserved(PermissionsAt::Here));
    rig.settle_saves();
    assert_eq!(rig.allowed(opening), None, "never rearmed");
    assert_eq!(module.requests().len(), 1);
    assert!(
        rig.here.asked().iter().all(|asked| !asked.write),
        "nothing else was written"
    );
}

/// A paired computer's rule goes once over that computer's own link, to
/// its rules module through the email offers its catalog shares, never
/// through this computer. The read it owes is that computer's.
#[test]
fn a_paired_save_goes_once_over_the_computers_own_link() {
    let (mut rig, _frames, workshop) = workshop_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "Workshop", "fixture@example.test");
    workshop.reply("rules.add", bytes(&confirming(&form, WORKSHOP_BOX)));
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    crate::gate::take_authorized();
    assert!(rig.press_allow(token));
    rig.saved_until("the save's answer", move |s| {
        s.data.email_save_state(opening) != SaveState::Resolving
    });
    assert_eq!(
        rig.save_state(opening),
        SaveState::Confirmed { current: true }
    );
    assert_eq!(writes(&workshop), 1);
    let sent = workshop
        .asked()
        .into_iter()
        .find(|asked| asked.write)
        .unwrap();
    assert_eq!(sent.params, rule_of(&form).params());
    assert_eq!(writes(&rig.here), 0, "nothing went to this computer");
    assert_eq!(crate::gate::take_authorized(), [operation_of(&form)]);
    assert!(rig.reserved(PermissionsAt::Paired(WORKSHOP_BOX.into())));
    assert!(!rig.reserved(PermissionsAt::Here));
    let listing = workshop.clone();
    rig.until("the workshop's owed read", move |_| {
        asked(&listing, "permissions.list_all") > 0
    });
    assert!(
        rig.rt.state.data.begin_permission_read(false).is_none(),
        "this computer owes nothing"
    );
}

/// A press held while the form draws anything new saves nothing, even when
/// the form comes back to exactly what was pressed: the press's revision is
/// gone. Its authorization is dropped unused, and the press made on the
/// form's new token saves.
#[test]
fn a_press_held_across_a_new_revision_saves_nothing_even_when_the_form_returns() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    let held = rig.here.pause_reply(SENDERS);
    crate::gate::take_authorized();
    assert!(rig.press_allow(token));
    // A menu opens and closes: twice the same drawing, two revisions.
    rig.draw_review(opening, &form);
    rig.draw_review(opening, &form);
    held.send(()).unwrap();
    rig.saved_until("the press let go", move |s| {
        s.data.email_save_state(opening) == SaveState::Idle
    });
    rig.settle_saves();
    assert!(module.requests().is_empty(), "no request call");
    assert!(crate::gate::take_authorized().is_empty(), "nothing used it");
    assert!(!rig.holds(opening, &operation_of(&form)), "it was dropped");
    assert!(!rig.reserved(PermissionsAt::Here));

    let again = rig.enabled(opening);
    assert_ne!(again, token);
    assert!(!rig.press_allow(token), "the old token presses nothing");
    module.answer(Answer::Reply(bytes(
        &json!({ "result": confirming(&form, HERE) }),
    )));
    assert!(rig.press_allow(again));
    rig.saved_until("the save", move |s| {
        s.data.email_save_state(opening) != SaveState::Resolving
    });
    assert_eq!(module.requests().len(), 1);
}

/// A pointer's press counts only on the revision it went down on: one
/// armed on an earlier revision, or never armed, presses nothing. A key's
/// press needs no arming.
#[test]
fn a_pointer_press_counts_only_on_the_revision_it_went_down_on() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(opening, &form);
    let first = rig.enabled(opening);
    assert!(!rig.press_allow_as(first, true), "never armed");
    rig.rt
        .update(move |s, _| assert!(s.data.arm_email_allow(first)));
    rig.draw_review(opening, &form);
    let second = rig.enabled(opening);
    rig.rt
        .update(move |s, _| assert!(!s.data.arm_email_allow(first), "a stale token"));
    assert!(!rig.press_allow_as(second, true), "armed on another");
    rig.rt
        .update(move |s, _| assert!(s.data.arm_email_allow(second)));
    module.answer(Answer::Reply(bytes(
        &json!({ "result": confirming(&form, HERE) }),
    )));
    assert!(rig.press_allow_as(second, true));
    rig.saved_until("the save", move |s| {
        s.data.email_save_state(opening) != SaveState::Resolving
    });
    assert_eq!(module.requests().len(), 1);
}

/// The rules module replaced while a press reads: the press stops, the
/// route opens anew to the new spawn, and a new press saves through it. A
/// catalog refresh that leaves the module as it was stops nothing.
#[test]
fn a_replaced_rules_module_stops_a_held_press_and_an_unchanged_refresh_does_not() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    let held = rig.here.pause_reply(SENDERS);
    assert!(rig.press_allow(token));
    rig.rt
        .update(|s, _| publish_rules_pin_for_test(&mut s.data, EPOCH, SPAWN + 1));
    held.send(()).unwrap();
    rig.saved_until("the press let go", move |s| {
        s.data.email_save_state(opening) == SaveState::Idle
    });
    rig.settle_saves();
    assert!(module.requests().is_empty());
    assert!(!rig.reserved(PermissionsAt::Here));
    let token = rig.enabled(opening);
    assert_eq!(module.opens(), [pin(SPAWN), pin(SPAWN + 1)]);

    // An unchanged refresh while the next press reads.
    let held = rig.here.pause_reply(SENDERS);
    module.answer(Answer::Reply(bytes(
        &json!({ "result": confirming(&form, HERE) }),
    )));
    assert!(rig.press_allow(token));
    rig.rt.update(|s, _| {
        suspend_rules_pin_for_test(&mut s.data);
        publish_rules_pin_for_test(&mut s.data, EPOCH, SPAWN + 1);
    });
    held.send(()).unwrap();
    rig.saved_until("the save", move |s| {
        s.data.email_save_state(opening) != SaveState::Resolving
    });
    assert_eq!(
        rig.save_state(opening),
        SaveState::Confirmed { current: true }
    );
    assert_eq!(module.requests(), [request_of(&form)]);
    assert_eq!(module.opens().len(), 2, "the same route served");
}

/// Held just before its last check, after its authorization was used, a
/// save stops when its form closes or is covered, the Fonso moves or this
/// computer's connection changes: no request call is made, the computer
/// and Fonso are free at once, and no read is owed for it.
#[test]
fn a_save_held_before_its_last_check_sends_nothing_once_anything_changes() {
    type Change = fn(&mut App, Opening);
    let changes: [(&str, Change); 4] = [
        ("closed", |s, opening| s.data.forget_email_opening(opening)),
        ("covered", |s, opening| s.data.retire_email_presses(opening)),
        ("moved", |s, _| {
            let asked = vec![(ADA.to_owned(), String::new())];
            s.data
                .apply_places(asked, Some(vec![place(ADA, WORKSHOP_BOX)]));
        }),
        ("reconnected", |s, _| {
            let dropped = subc_client_rs::ConnectionState::Dropped;
            crate::source::permission_reads::connection_changed(&mut s.data, &dropped);
        }),
    ];
    for (what, change) in changes {
        let (mut rig, _frames, module) = here_ready();
        let opening = opening(&rig.rt.state);
        let form = form(rig.offer(), "This computer", "fixture@example.test");
        rig.draw_review(opening, &form);
        let token = rig.enabled(opening);
        let held = module.hold_handoff();
        assert!(rig.press_allow(token));
        rig.saved_until("the authorization used", |s| {
            s.data.email_pair_reserved(&PermissionsAt::Here, ADA)
        });
        rig.rt.update(move |s, _| change(s, opening));
        held.send(()).unwrap();
        rig.saved_until("the save stopped", |s| {
            !s.data.email_pair_reserved(&PermissionsAt::Here, ADA)
        });
        rig.settle_saves();
        assert!(module.requests().is_empty(), "{what}: no request call");
        assert_eq!(rig.handed(), 0, "{what}");
        assert!(
            rig.rt.state.data.begin_permission_read(false).is_none(),
            "{what}: nothing is owed"
        );
    }
}

/// Held at the workshop's link after its last check, a save whose form
/// then closes is held back there: nothing reaches the workshop, and its
/// computer and Fonso are free with nothing owed.
#[test]
fn a_paired_save_held_at_its_link_sends_nothing_once_its_form_closes() {
    let (mut rig, _frames, workshop) = workshop_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "Workshop", "fixture@example.test");
    workshop.reply("rules.add", bytes(&confirming(&form, WORKSHOP_BOX)));
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    workshop.hold_changes();
    assert!(rig.press_allow(token));
    let waiting = workshop.clone();
    rig.saved_until("the save at the link", move |_| {
        waiting.changes_waiting() > 0
    });
    assert_eq!(rig.handed(), 1, "one request call");
    rig.rt
        .update(move |s, _| s.data.forget_email_opening(opening));
    workshop.release_changes();
    let at = PermissionsAt::Paired(WORKSHOP_BOX.into());
    let free = at.clone();
    rig.saved_until("the save held back", move |s| {
        !s.data.email_pair_reserved(&free, ADA)
    });
    rig.settle_saves();
    assert_eq!(writes(&workshop), 0, "nothing reached the workshop");
    assert!(!rig.reserved(at));
    assert_eq!(asked(&workshop, "permissions.list_all"), 0, "nothing owed");
}

/// A stale handle, or a request the client proves never left, is one
/// request call that reached nothing: the save ends as if never pressed,
/// the computer and Fonso are free with nothing owed, the route opens anew,
/// and a new press on the same review saves.
#[test]
fn an_unsent_request_frees_the_pair_and_a_new_press_saves() {
    for unsent in [Answer::Stale, Answer::NotSent] {
        let (mut rig, _frames, module) = here_ready();
        let opening = opening(&rig.rt.state);
        let form = form(rig.offer(), "This computer", "fixture@example.test");
        rig.draw_review(opening, &form);
        let token = rig.enabled(opening);
        module.answer(unsent);
        assert!(rig.press_allow(token));
        rig.saved_until("the unsent answer", move |s| {
            s.data.email_save_state(opening) == SaveState::Idle
        });
        assert_eq!(module.requests().len(), 1, "one request call");
        assert!(module.forwards().is_empty(), "it reached nothing");
        assert!(!rig.reserved(PermissionsAt::Here));
        assert!(rig.rt.state.data.begin_permission_read(false).is_none());

        let again = rig.enabled(opening);
        assert_eq!(again, token, "the same review may be pressed anew");
        assert_eq!(module.opens().len(), 2, "over a route opened anew");
        module.answer(Answer::Reply(bytes(
            &json!({ "result": confirming(&form, HERE) }),
        )));
        assert!(rig.press_allow(again));
        rig.saved_until("the save", move |s| {
            s.data.email_save_state(opening) != SaveState::Resolving
        });
        assert_eq!(
            rig.save_state(opening),
            SaveState::Confirmed { current: true }
        );
        assert_eq!(module.forwards().len(), 1);
    }
}

/// An answer lost after the request reached the module leaves the save
/// unconfirmed: it is never sent again, the form takes no further press,
/// and a whole read of this computer is owed. A list that then shows a row
/// like the rule doesn't make it a success.
#[test]
fn a_lost_answer_stays_unconfirmed_and_is_never_sent_again() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    module.answer(Answer::Lost);
    assert!(rig.press_allow(token));
    rig.saved_until("the loss", move |s| {
        s.data.email_save_state(opening) != SaveState::Resolving
    });
    assert_eq!(rig.save_state(opening), SaveState::Unconfirmed);
    assert_eq!(module.forwards().len(), 1);
    assert!(rig.reserved(PermissionsAt::Here));
    rig.pay_debt();
    assert!(!rig.reserved(PermissionsAt::Here));
    rig.draw_review(opening, &form);
    rig.settle_saves();
    assert_eq!(rig.save_state(opening), SaveState::Unconfirmed);
    assert_eq!(rig.allowed(opening), None, "never rearmed");
    assert_eq!(module.requests().len(), 1, "never sent again");
}

/// A refusal shows in the form and saved nothing. The computer and Fonso
/// stay held until a whole read, even with the form drawing something new;
/// then a new revision may be pressed, while the refused one may not. A
/// refusal because a reviewed sign-in changed has the senders read again,
/// and no press relies on them until that read lands.
#[test]
fn a_refusal_shows_and_only_a_new_revision_is_pressed_once_the_pair_is_read_back() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    let private = "private-recipient@example.test";
    module.answer(Answer::Refused(json!({
        "code": "email_scope_changed",
        "message": format!("The sign-in for {private} changed"),
        "detail": {"address": private},
    })));
    let reads = asked(&rig.here, SENDERS);
    let logged = alfonso_core::log::capture(|| {
        assert!(rig.press_allow(token));
        rig.saved_until("the refusal", move |s| {
            s.data.email_save_state(opening) != SaveState::Resolving
        });
    });
    assert!(
        logged.iter().all(|line| !line.contains(private)),
        "no detail of the refusal is logged: {logged:?}"
    );
    assert_eq!(
        rig.save_state(opening),
        SaveState::Refused(EmailRefusal::ScopeChanged)
    );
    let reading = rig.here.clone();
    rig.until("the senders read again", move |_| {
        asked(&reading, SENDERS) > reads + 1
    });
    rig.ready(HERE);
    assert_eq!(rig.allowed(opening), None, "the refused revision");
    rig.draw_review(opening, &form);
    rig.settle_saves();
    assert_eq!(rig.allowed(opening), None, "held until read back");
    rig.pay_debt();
    let again = rig.enabled(opening);
    assert_ne!(again, token);
    assert_eq!(
        rig.save_state(opening),
        SaveState::Refused(EmailRefusal::ScopeChanged),
        "the refusal shows until the next press"
    );
    assert_eq!(module.requests().len(), 1);
}

/// Two windows press for the same computer and Fonso while their senders
/// are read again. The first to be handed on lets the other go: its
/// authorization is dropped, its read answering later, even once the save
/// has been read back, sends nothing, and only a new press could save.
#[test]
fn the_first_save_lets_go_of_another_windows_press_for_the_same_pair() {
    let (mut rig, _frames, module) = here_ready();
    let first = opening(&rig.rt.state);
    let opened = Rc::new(Cell::new(None));
    let out = opened.clone();
    rig.rt.update(move |s, _| {
        s.open_test_window("b");
        let window = s.windows.id_of(Some("b"));
        *s.windows.get_mut(window).gate = Gate::settled(crate::gate::now(s));
        let opening = Opening { window, opening: 1 };
        s.data.open_email_offer(opening);
        assert!(s.data.choose_email_computer(opening, Some(HERE)));
        out.set(Some(opening));
    });
    let second = opened.get().unwrap();
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(first, &form);
    rig.draw_review(second, &form);
    let (one, two) = (rig.enabled(first), rig.enabled(second));
    let before = asked(&rig.here, SENDERS);
    let held = rig.here.pause_reply(SENDERS);
    assert!(rig.press_allow_as(two, false));
    // The next read's reply is the one that waits, so the other window
    // presses only once this one's read has arrived.
    let reading = rig.here.clone();
    rig.until("the second window's read", move |_| {
        asked(&reading, SENDERS) > before
    });
    module.answer(Answer::Reply(bytes(
        &json!({ "result": confirming(&form, HERE) }),
    )));
    assert!(rig.press_allow(one));
    rig.saved_until("the first save", move |s| {
        matches!(s.data.email_save_state(first), SaveState::Confirmed { .. })
    });
    assert_eq!(rig.save_state(second), SaveState::Idle, "let go");
    assert!(!rig.holds(second, &operation_of(&form)));
    rig.pay_debt();
    held.send(()).unwrap();
    rig.settle_saves();
    assert_eq!(module.requests().len(), 1, "one save for the pair");
    assert_eq!(rig.save_state(second), SaveState::Idle);
    assert!(rig.allowed(second).is_some(), "a new press could save");
}

/// A change the watch tells of while the press reads ends the press, even
/// if its read then answers unchanged, and even if its read answered first
/// and only the save hadn't taken it on yet. Its authorization is never
/// used; once the change's own read lands, a new press saves.
///
/// Every poll of the app takes a matched press on to its save, so each
/// ordering is made certain before the frame that takes it in: the change
/// is seen to have reached the app (its own read went out) before the
/// press's read may answer; or the answer and then the change are both
/// queued for the app, each waking it, before one frame takes them in.
#[test]
fn a_watch_change_during_the_press_read_saves_nothing_and_a_new_press_saves() {
    let (mut rig, frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    crate::gate::take_authorized();
    let before = asked(&rig.here, SENDERS);
    let held = rig.here.pause_reply(SENDERS);
    assert!(rig.press_allow(token));
    let reading = rig.here.clone();
    rig.until("the press's read", move |_| {
        asked(&reading, SENDERS) > before
    });
    let reads = asked(&rig.here, SENDERS);
    frames.send(frame("second")).unwrap();
    let reading = rig.here.clone();
    rig.until("the change's read", move |_| {
        asked(&reading, SENDERS) > reads
    });
    held.send(()).unwrap();
    rig.saved_until("the press let go", move |s| {
        s.data.email_save_state(opening) == SaveState::Idle
    });
    rig.settle_saves();
    assert!(module.requests().is_empty());

    // The press's read answers first; the change comes before the save
    // takes the match on: both wait for the same frame.
    let token = rig.enabled(opening);
    let before = asked(&rig.here, SENDERS);
    let held = rig.here.pause_reply(SENDERS);
    assert!(rig.press_allow(token));
    let reading = rig.here.clone();
    rig.until("the press's read", move |_| {
        asked(&reading, SENDERS) > before
    });
    rig._link.drain_wakes();
    let answered = rig.here.answered(SENDERS);
    held.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.here.answered(SENDERS) == answered {
        assert!(
            Instant::now() < deadline,
            "never saw the press's read answer"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    rig._link.wait_for_wake();
    frames.send(frame("third")).unwrap();
    rig._link.wait_for_wake();
    rig.rt.frame(0.);
    rig.saved_until("the press let go", move |s| {
        s.data.email_save_state(opening) == SaveState::Idle
    });
    rig.settle_saves();
    assert!(module.requests().is_empty());
    assert!(crate::gate::take_authorized().is_empty(), "never used");

    let again = rig.enabled(opening);
    module.answer(Answer::Reply(bytes(
        &json!({ "result": confirming(&form, HERE) }),
    )));
    assert!(rig.press_allow(again));
    rig.saved_until("the save", move |s| {
        s.data.email_save_state(opening) != SaveState::Resolving
    });
    assert_eq!(module.requests().len(), 1);
}

/// A window a script drives presses nothing: no read, no authorization, no
/// request.
#[test]
fn a_script_driven_window_presses_nothing() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(opening, &form);
    let token = rig.enabled(opening);
    rig.rt
        .update(move |s, _| s.windows.get_mut(opening.window).gate.look_only());
    let reads = asked(&rig.here, SENDERS);
    assert!(!rig.press_allow(token));
    rig.settle_saves();
    assert_eq!(asked(&rig.here, SENDERS), reads, "nothing read");
    assert!(module.requests().is_empty());
    assert_eq!(rig.save_state(opening), SaveState::Idle);
}

/// A route the daemon refuses for its pin leaves Allow sending disabled:
/// that pin is let go and no route opens over it again; only a pin the
/// catalog publishes anew opens another route, and Allow with it.
#[test]
fn a_route_refused_for_its_pin_never_enables_allow() {
    let (mut rig, _frames, module) = here_ready();
    let opening = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    module.refuse_open(PinRefusal::Changed);
    rig.draw_review(opening, &form);
    let opened = module.clone();
    rig.until("the refused open", move |_| opened.opens().len() == 1);
    rig.settle_saves();
    assert_eq!(rig.allowed(opening), None);
    assert_eq!(module.opens().len(), 1, "no second open over that pin");
    rig.rt
        .update(|s, _| publish_rules_pin_for_test(&mut s.data, EPOCH, SPAWN + 1));
    rig.enabled(opening);
    assert_eq!(module.opens(), [pin(SPAWN), pin(SPAWN + 1)]);
    assert!(module.requests().is_empty());
}

/// Once a save has left, closing its form doesn't stop it: its answer still
/// settles the computer and Fonso and owes this computer's whole read. A
/// form opened anew is never touched by that answer, and can't save for
/// the same computer and Fonso until the read lands; then it can.
#[test]
fn a_save_that_left_settles_after_its_form_closed_and_leaves_a_new_form_alone() {
    let (mut rig, _frames, module) = here_ready();
    let first = opening(&rig.rt.state);
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    rig.draw_review(first, &form);
    let token = rig.enabled(first);
    let held = module.hold_reply();
    module.answer(Answer::Reply(bytes(
        &json!({ "result": confirming(&form, HERE) }),
    )));
    assert!(rig.press_allow(token));
    let requested = module.clone();
    rig.saved_until("the request out", move |_| requested.requests().len() == 1);
    let again = Opening {
        window: first.window,
        opening: 2,
    };
    // The new form opens before the old one closes, so this computer's
    // senders stay followed under the same watch.
    rig.rt.update(move |s, _| {
        s.data.open_email_offer(again);
        assert!(s.data.choose_email_computer(again, Some(HERE)));
        s.data.forget_email_opening(first);
    });
    rig.draw_review(again, &form);
    rig.settle_saves();
    assert_eq!(rig.allowed(again), None, "the pair is held");
    held.send(()).unwrap();
    rig.saved_until("the answer settled", |s| {
        s.data.permission_reads.offers.saves.outstanding() == 0
    });
    assert_eq!(rig.save_state(again), SaveState::Idle, "left alone");
    assert!(rig.reserved(PermissionsAt::Here));
    rig.pay_debt();
    rig.enabled(again);
    assert_eq!(module.requests().len(), 1, "nothing sent again");
}
