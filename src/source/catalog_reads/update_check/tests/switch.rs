//! The automatic updates switch rides on the ticketed discovery reads of the
//! installed inventory. These play the local service's replies through the
//! same entry points as the rest of discovery, with the switch added to each
//! recorded reply.

use alfonso_core::panes::catalog::update::auto_updates::{AutoUpdates, Refusal, Token};
use alfonso_core::wire::projects::automatic::{Answer, Setting};

use super::*;

/// A computer's machine id, as the service writes it beside each change.
const BY: &str = "4f1c2a9e8b7d6c5f4e3a2b1c0d9e8f7a";

fn wire(position: u64, on: bool) -> Value {
    json!({"on": on, "log_position": position, "changed_at_ms": 100, "changed_on": BY})
}

fn switch(position: u64, on: bool) -> Setting {
    serde_json::from_value(wire(position, on)).expect("a valid switch")
}

/// The recorded inventory reply `case`, with `auto_updates` set to `value`
/// or left out.
fn inventory(case: &str, value: Option<Value>) -> Value {
    let mut reply = recording(CHECK, case)["reply"].clone();
    if let Some(value) = value {
        reply["result"]["auto_updates"] = value;
    }
    reply
}

impl Desktop {
    fn installed(&self, case: &str, value: Option<Value>) {
        self.expect(Op::CatalogInstalled, bytes(&inventory(case, value)));
    }

    fn setting(&self) -> &AutoUpdates {
        &self.held().auto_updates
    }

    fn token(&self) -> Option<Token> {
        let route = self.held().local.route_facts()?;
        self.setting().token(&route)
    }

    fn version(&self) -> u64 {
        Shown::version(&self.app.data.cloud_catalog)
    }

    /// Whether a change of the switch shown now could be prepared.
    fn change_allowed(&self) -> Result<(), Refusal> {
        let route = self.held().local.route_facts().unwrap();
        let token = self.token().ok_or(Refusal::Unavailable)?;
        self.setting()
            .prepare(&token, &route, &mut || "second-change".into())
            .map(drop)
    }

    /// The baseline read, the check and the read that verifies it, each
    /// inventory read carrying `value`.
    fn verify_carrying(&mut self, value: Option<Value>) {
        self.step();
        self.installed("never-checked", value.clone());
        self.cursor(0);
        self.step();
        self.press();
        self.record("recent");
        self.step();
        self.installed("complete-no-offer", value);
        self.step();
        self.step();
        self.section(Section::Known(Vec::new()), Some(600700));
        self.counts(1, 2, 0);
    }

    /// A watch notice in the same service incarnation and the one read that
    /// follows it, carrying `value`.
    fn notice_then_read(&mut self, value: Option<Value>) {
        self.installed("complete-no-offer", value);
        self.cursor(1);
        self.step();
        self.step();
    }
}

#[test]
fn every_accepted_ticketed_read_feeds_the_switch_and_a_notice_brings_a_switch_only_change() {
    let mut d = Desktop::new();
    d.two_windows();
    d.step();
    d.installed("never-checked", Some(wire(7, true)));
    d.cursor(0);
    d.step();
    d.press();
    d.record("recent");
    d.step();
    let first = d
        .token()
        .expect("the first ticketed read makes it available");
    assert_eq!(first.setting(), &switch(7, true));

    d.installed("complete-no-offer", Some(wire(7, true)));
    d.step();
    d.step();
    d.section(Section::Known(Vec::new()), Some(600700));
    assert_eq!(
        d.token(),
        Some(first.clone()),
        "identical verification read"
    );

    d.notice_then_read(Some(wire(7, true)));
    assert_eq!(
        d.token(),
        Some(first.clone()),
        "notice, then identical read"
    );
    d.counts(1, 3, 0);

    // A change of the switch alone wakes the watch; its one follow-up read
    // differs from the last only in `auto_updates`.
    let installed = d.held().installed.clone();
    let readiness = d.held().readiness_here.clone();
    let version = d.version();
    d.notice_then_read(Some(wire(8, false)));
    d.counts(1, 4, 0);
    assert_eq!(d.held().installed, installed);
    assert_eq!(d.held().readiness_here, readiness);
    assert_ne!(d.version(), version);
    let changed = d.token().expect("the newer value is shown");
    assert_eq!(changed.setting(), &switch(8, false));
    assert_ne!(changed, first);
    d.section(Section::Known(Vec::new()), Some(600700));

    // Hiding Catalog and showing it again changes nothing about the switch.
    let visible = Wanted {
        visible: true,
        catalog: true,
        ..Wanted::default()
    };
    d.installed("complete-no-offer", Some(wire(8, false)));
    d.poll(visible);
    d.poll(visible);
    d.step();
    assert_eq!(d.token(), Some(changed));
    d.counts(1, 5, 1);

    // A read whose check time went backwards is accepted without making the
    // offers current; the switch it carries applies all the same.
    let mut reply = inventory("complete-no-offer", Some(wire(9, true)));
    reply["result"]["updates"]["checked_at_ms"] = json!(600699);
    d.expect(Op::CatalogInstalled, bytes(&reply));
    d.cursor(1);
    d.step();
    d.step();
    assert!(!d.held().discovery.schedule.choices_current());
    assert_eq!(d.token().unwrap().setting(), &switch(9, true));
    d.counts(1, 6, 1);
}

/// The same poll sequence, once with the switch left out of every reply,
/// once with the same switch in every reply, and once with the last reply
/// alone moving it on. The switch never adds a write of its own.
#[test]
fn identical_facts_add_no_invalidation_or_token_churn() {
    let run = |last: Option<Value>, rest: Option<Value>| {
        let mut d = Desktop::new();
        let mut versions = vec![d.version()];
        let mut tokens = Vec::new();
        d.verify_carrying(rest.clone());
        versions.push(d.version());
        tokens.push(d.token());
        for value in [rest, last] {
            d.notice_then_read(value);
            versions.push(d.version());
            tokens.push(d.token());
        }
        let deltas: Vec<u64> = versions.windows(2).map(|pair| pair[1] - pair[0]).collect();
        (deltas, tokens, d.held().installed.clone())
    };
    let (control, none, installed) = run(None, None);
    assert!(none.iter().all(Option::is_none));
    let (same, tokens, same_installed) = run(Some(wire(7, true)), Some(wire(7, true)));
    assert_eq!(same, control);
    assert_eq!(same_installed, installed);
    assert!(tokens[0].is_some());
    assert!(tokens.iter().all(|token| token == &tokens[0]));

    let (moved, tokens, moved_installed) = run(Some(wire(8, true)), Some(wire(7, true)));
    assert_eq!(moved, control);
    assert_eq!(moved_installed, installed);
    assert_eq!(tokens[0], tokens[1]);
    assert_eq!(tokens[2].as_ref().unwrap().setting(), &switch(8, true));
}

#[test]
fn failed_omitted_invalid_and_lower_reads_withdraw_without_lowering_the_mark() {
    let mut d = Desktop::new();
    d.verify_carrying(Some(wire(8, true)));
    let shown = d.token().unwrap();

    d.expect(
        Op::CatalogInstalled,
        Err(CallError::OutcomeUnknown("lost".into())),
    );
    d.cursor(1);
    d.step();
    d.step();
    assert_eq!(d.token(), None, "failed read");
    assert_eq!(d.setting().mark(None), Some(&switch(8, true)));

    d.notice_then_read(Some(wire(8, true)));
    let again = d.token().expect("an identical read after a failure");
    assert_ne!(
        again, shown,
        "a token from before the failure never matches"
    );

    for value in [
        None,
        Some(json!({"on": true, "log_position": 0})),
        Some(wire(7, false)),
    ] {
        d.notice_then_read(value.clone());
        assert_eq!(d.token(), None, "{value:?}");
        assert_eq!(d.setting().mark(None), Some(&switch(8, true)), "{value:?}");
    }
    d.counts(1, 7, 0);
}

#[test]
fn discarded_obsolete_and_retired_reads_leave_the_switch_untouched() {
    for how in ["notice", "obsolete", "reconnect"] {
        let mut d = Desktop::new();
        d.verify_carrying(Some(wire(7, true)));
        let shown = d.token().unwrap();
        // Sending a read numbers it, so compare what a reader can see: the
        // mark, and the token over the connection the value was read on.
        let route = d.held().local.route_facts().unwrap();
        let seen = |d: &Desktop| (d.setting().mark(None).cloned(), d.setting().token(&route));
        let before = seen(&d);
        d.installed("complete-no-offer", Some(wire(9, false)));
        d.cursor(1);
        d.step();
        let held = d.quiet().events.pop().unwrap();
        match how {
            // The watch reports a change the app hasn't handled yet.
            "notice" => d.quiet().local.report_notice_for_test(1),
            // An approval's answer makes the read out of date.
            "obsolete" => {
                d.installed("complete-no-offer", Some(wire(7, true)));
                catalog::approval_read_invalidated_inventory(&mut d.app);
            }
            _ => {
                d.app.data.sign_ins_transport_epoch = Some(21);
                d.quiet().local.test_live_epoch = Some(21);
                d.step();
            }
        }
        d.quiet().events.push(held);
        d.step();
        assert_eq!(seen(&d), before, "{how}");
        if how == "obsolete" {
            // The read that replaced it carries the value already shown.
            d.step();
            assert_eq!(d.token(), Some(shown), "{how}");
            d.counts(1, 4, 0);
        } else {
            d.counts(1, 3, 0);
        }
    }
}

#[test]
fn unticketed_reads_never_touch_the_switch() {
    // A read before the watch's first cursor carries no ticket: its higher
    // position must not stop the ticketed read after it from showing 7.
    let mut d = Desktop::new();
    let picker = Wanted {
        visible: true,
        ..Wanted::default()
    };
    d.installed("complete-no-offer", Some(wire(8, true)));
    d.poll(picker);
    d.poll(picker);
    d.counts(0, 1, 1);
    assert_eq!(d.setting(), &AutoUpdates::default());
    d.cursor(0);
    d.installed("never-checked", Some(wire(7, false)));
    d.poll(picker);
    d.press();
    d.record("started");
    d.poll(picker);
    d.counts(1, 2, 1);
    assert_eq!(d.setting().mark(None), Some(&switch(7, false)));
    assert_eq!(d.token().unwrap().setting(), &switch(7, false));

    // After the watch is refused, nothing confirms the switch any more, and
    // the reads that follow carry no ticket.
    let mut d = Desktop::new();
    d.verify_carrying(Some(wire(7, true)));
    d.watch(local::WatchEvent::Refused(installed_watch::Refusal::Denied));
    d.step();
    assert_eq!(d.token(), None);
    let visible = Wanted {
        visible: true,
        catalog: true,
        ..Wanted::default()
    };
    d.installed("complete-no-offer", Some(wire(9, true)));
    d.poll(visible);
    d.poll(visible);
    d.counts(1, 3, 1);
    assert_eq!(d.setting().mark(None), Some(&switch(7, true)));
    assert_eq!(d.token(), None);

    // With no Updates source, the list reads are the older kind, which
    // never decode the switch.
    let mut d = Desktop::new();
    *d.app.data.updates = None;
    d.installed("complete-no-offer", Some(wire(8, true)));
    d.step();
    d.step();
    assert!(d.held().installed.is_some());
    assert_eq!(d.setting(), &AutoUpdates::default());
    d.counts(0, 1, 1);
}

/// A change's answer asks for a read. A read sent before the answer, even
/// one that arrives after it carrying the new value, can't show what the
/// change did, so the next change waits for a read sent afterwards.
#[test]
fn only_a_read_sent_after_a_changes_answer_allows_the_next_change() {
    let mut d = Desktop::new();
    d.verify_carrying(Some(wire(7, true)));
    assert_eq!(d.change_allowed(), Ok(()));
    let route = d.held().local.route_facts().unwrap();
    let token = d.token().unwrap();
    let prepared = d
        .setting()
        .prepare(&token, &route, &mut || "first-change".into())
        .unwrap();
    let command = d.quiet().auto_updates.consume(prepared, &route).unwrap();
    assert_eq!(d.change_allowed(), Err(Refusal::Busy));

    // The change wakes the watch, and its follow-up read is sent before the
    // change's answer is reported.
    d.installed("complete-no-offer", Some(wire(8, false)));
    d.cursor(1);
    d.step();
    let early = d.quiet().events.pop().unwrap();
    let route = d.held().local.route_facts().unwrap();
    let answer = Answer::Recorded(switch(8, false));
    let demand = d
        .quiet()
        .auto_updates
        .outcome(&command.attempt, &answer, Some(&route));
    assert!(demand.is_some());
    d.quiet().events.push(early);
    d.step();
    assert_eq!(d.token().unwrap().setting(), &switch(8, false));
    assert_eq!(d.change_allowed(), Err(Refusal::Verifying));

    d.notice_then_read(Some(wire(8, false)));
    assert_eq!(d.change_allowed(), Ok(()));
    d.counts(1, 4, 0);
}

/// Every answer to a change, whatever it says, frees the slot and asks for
/// exactly one inventory read; that read, sent after the answer, is the one
/// that lets the next change start. Only a recorded change moves the mark,
/// and only the read shows the value it left.
#[test]
fn an_answer_asks_for_one_read_and_that_read_lets_the_next_change_start() {
    let answers = [
        (Answer::Recorded(switch(8, false)), wire(8, false)),
        (Answer::Changed(None), wire(7, true)),
        (Answer::Declined, wire(7, true)),
        (Answer::TimedOut, wire(7, true)),
        (Answer::Unavailable, wire(7, true)),
        (Answer::NotReady, wire(7, true)),
        (Answer::KeyConflict, wire(7, true)),
        (Answer::NotSent, wire(7, true)),
        (Answer::Unknown, wire(7, true)),
    ];
    for (answer, after) in answers {
        let case = format!("{answer:?}");
        let recorded = matches!(answer, Answer::Recorded(_));
        let mut d = Desktop::new();
        d.verify_carrying(Some(wire(7, true)));
        let route = d.held().local.route_facts().unwrap();
        let token = d.token().unwrap();
        let prepared = d
            .setting()
            .prepare(&token, &route, &mut || "change".into())
            .unwrap();
        let command = d.quiet().auto_updates.consume(prepared, &route).unwrap();
        assert!(d.setting().busy(), "{case}");

        d.installed("complete-no-offer", Some(after));
        d.quiet()
            .events
            .push(Event::Automatic(command.attempt, answer));
        d.step();
        assert!(!d.setting().busy(), "{case}");
        let mark = if recorded {
            switch(8, false)
        } else {
            switch(7, true)
        };
        assert_eq!(d.setting().mark(None), Some(&mark), "{case}");
        d.step();
        d.counts(1, 3, 0);
        assert_eq!(d.token().unwrap().setting(), &mark, "{case}");
        assert_eq!(d.change_allowed(), Ok(()), "{case}");
    }
}
