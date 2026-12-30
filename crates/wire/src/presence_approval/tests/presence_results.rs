use super::*;

const WALL: u64 = 1_796_687_700_000;

fn vectors() -> Value {
    serde_json::from_str(fixture!("presence-result-vectors-v1.0/cases.json")).unwrap()
}

enum ReplyTo {
    Short(Receipt),
    Review(ReviewAnswerReceipt),
}

struct Replay {
    rules: Rules,
    registration: Registration,
    watch: Watch,
    now: Instant,
}

impl Replay {
    fn new(sample: &Value) -> Self {
        let mut rules = Rules::default();
        let watch = rules.open_watch_with_mode(A, PresenceWatchMode::ReviewResults);
        let mut registration = Registration::new(keys(3, 5));
        let notice = &sample["notices"][0];
        let mut pair = pairing(A, notice);
        pair.device_key = if sample["key"] == "rsa-2048" {
            [4; 32]
        } else {
            [2; 32]
        };
        registration.pair(pair);
        let ticket = read_status(&mut registration, A);
        registration.status_finished(&ticket, Ok(status(notice, fingerprint(3))));
        Self {
            rules,
            registration,
            watch,
            now: Instant::now(),
        }
    }

    fn event_on(&mut self, watch: &Watch, notice: &Value) -> Result<WatchUpdate, MalformedNotice> {
        self.rules.watch_event_at(
            watch,
            &self.registration,
            &encoded(notice),
            (ReceiptClock::new(WALL as i64, self.now), None),
            WALL,
            self.now,
        )
    }

    fn event(&mut self, notice: &Value) -> WatchUpdate {
        self.event_on(&self.watch.clone(), notice)
            .unwrap_or_else(|_| panic!("couldn't read recorded notice {notice}"))
    }

    fn replace(&mut self) -> Watch {
        self.rules
            .watch_finished(&self.watch, Ok(()))
            .unwrap()
            .unwrap();
        std::mem::replace(
            &mut self.watch,
            self.rules
                .open_watch_with_mode(A, PresenceWatchMode::ReviewResults),
        )
    }

    // At the handoff the fixture supplies the bytes the signer gave transport.
    // In particular, do not re-sign or normalise the recorded signature.
    fn dispatch(&mut self, sample: &Value) -> ReplyTo {
        let notice = &sample["notices"][0];
        self.event(notice);
        let params = &sample["answer"]["request"]["params"];
        assert_eq!(
            hex::encode(results::answer_digest(params).unwrap()),
            sample["answer_sha256"].as_str().unwrap()
        );
        if notice.get("review").is_some() {
            let authority = self
                .rules
                .review_rows(&self.registration, self.now)
                .find(|row| {
                    Some(row.facts.identity().request_id()) == params["request_id"].as_str()
                })
                .unwrap()
                .authority
                .unwrap()
                .clone();
            ReplyTo::Review(self.rules.recorded_review_dispatch(
                &authority,
                &self.registration,
                params,
                self.now,
            ))
        } else {
            let id = params["request_id"].as_str().unwrap();
            let receipt = Receipt::new(self.watch.clone(), id.into());
            self.rules.entry_mut(A, id).unwrap().phase = Phase::Sending(receipt.clone());
            self.rules
                .short_answer_dispatched(&receipt, params, self.now);
            ReplyTo::Short(receipt)
        }
    }

    fn reply(&mut self, receipt: &ReplyTo, reply: Result<Vec<u8>, CallError>) {
        match receipt {
            ReplyTo::Short(receipt) => {
                self.rules.answer_finished(receipt, reply, WALL);
            }
            ReplyTo::Review(receipt) => {
                self.rules.review_answer_finished(receipt, reply, self.now);
            }
        }
    }

    fn expect_result(&mut self, sample: &Value, case: &str, notice: &Value) {
        let update = self.event(notice);
        assert!(update.short_exit.is_none() && update.review.is_none());
        let outcome = update
            .outcome
            .unwrap_or_else(|| panic!("no matched result for {case}"));
        assert_eq!(outcome.computer, A);
        let (review, id) = match &outcome.answer_for {
            AnswerFor::Short(request) => (false, request.request_id.as_str()),
            AnswerFor::Review(facts) => (true, facts.identity().request_id()),
        };
        assert_eq!(id, sample["notices"][0]["request_id"].as_str().unwrap());
        assert_eq!(
            review,
            matches!(case, "invalid_proof_review" | "answered_elsewhere_review")
        );
        let cause = match case {
            "counted_yes" | "counted_no" => None,
            "waiting_key_rsa" => Some("approval_key_waits"),
            "invalid_proof_review" => Some("approval_proof_invalid"),
            "answered_elsewhere_review" => Some("answered_elsewhere"),
            "unknown_cause" => Some("example_future_cause"),
            other => panic!("unexpected case {other}"),
        };
        assert_eq!(outcome.counted, cause.is_none(), "{case}");
        assert_eq!(
            outcome
                .causes
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            cause.into_iter().collect::<Vec<_>>(),
            "{case}"
        );
        assert!(
            self.event(notice).outcome.is_none(),
            "duplicate result for {case}"
        );
    }
}

#[test]
fn presence_results_settle_all_six_answers_in_every_reply_order() {
    for sample in vectors()["answers"].as_array().unwrap() {
        let case = sample["case"].as_str().unwrap();
        for reply_slot in 0..4 {
            let mut r = Replay::new(sample);
            let held = r.dispatch(sample);
            let reply = || Ok(encoded(&sample["answer"]["reply"]));
            if reply_slot == 0 {
                r.reply(&held, reply());
            }
            if reply_slot == 3 {
                r.reply(&held, Err(CallError::OutcomeUnknown("no reply".into())));
            }
            let notices = &sample["notices"];
            assert!(r.event(&notices[1]).outcome.is_none());
            if reply_slot == 1 {
                r.reply(&held, reply());
            }
            r.expect_result(sample, case, &notices[2]);
            if reply_slot == 2 {
                r.reply(&held, reply());
            }
            assert_eq!(
                r.rules.review_rows(&r.registration, r.now).count(),
                0,
                "{case}"
            );
            assert_eq!(r.rules.rows(&r.registration, |_| WALL).count(), 0, "{case}");
        }
    }
}

#[test]
fn presence_results_replay_before_the_marker_and_expire_at_120_seconds() {
    let vectors = vectors();
    let answers = vectors["answers"].as_array().unwrap();
    for elapsed in [119, 120] {
        let mut replay = Replay::new(&answers[0]);
        for sample in answers.iter().filter(|sample| sample["key"] != "rsa-2048") {
            let held = replay.dispatch(sample);
            replay.reply(&held, Err(CallError::OutcomeUnknown("no reply".into())));
        }
        let previous = replay.replace();
        replay.now += Duration::from_secs(elapsed);
        let opening = if elapsed == 119 {
            "reconnect"
        } else {
            "reconnect_after_120_seconds"
        };
        let notices = vectors[opening]["notices"].as_array().unwrap();
        let (marker, results) = notices.split_last().unwrap();
        assert_eq!(*marker, json!({"replayed": true}));
        // Even a still-pending answer cannot be settled by a stale delivery.
        assert!(
            replay
                .event_on(&previous, &answers[0]["notices"][2])
                .unwrap()
                .outcome
                .is_none()
        );
        let mut ids = Vec::new();
        for result in results {
            let sample = answers
                .iter()
                .find(|sample| sample["notices"][0]["request_id"] == result["request_id"])
                .unwrap();
            replay.expect_result(sample, sample["case"].as_str().unwrap(), result);
            ids.push(result["request_id"].as_str().unwrap());
        }
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        if elapsed == 120 {
            assert!(replay.event(&answers[0]["notices"][2]).outcome.is_none());
            assert!(replay.rules.expire_answer_results(replay.now).is_none());
        }
        assert!(replay.event(marker).outcome.is_none());
    }

    let sample = &answers[0];
    let mut replay = Replay::new(sample);
    replay.dispatch(sample);
    replay.replace();
    replay.event(&json!({"replayed": true}));
    assert!(replay.event(&sample["notices"][2]).outcome.is_none());
}

#[test]
fn presence_results_never_end_an_unmatched_request_or_cross_computers() {
    let vectors = vectors();
    let sample = &vectors["answers"][0];
    let notice = &sample["notices"][0];
    let result = &sample["notices"][2];
    let mut r = Replay::new(sample);
    r.event(notice);
    assert!(r.event(result).outcome.is_none());
    assert_eq!(r.rules.rows(&r.registration, |_| WALL).count(), 1);
    r.dispatch(sample);

    let mut pair = pairing(B, notice);
    pair.device_key = [2; 32];
    r.registration.pair(pair);
    let ticket = read_status(&mut r.registration, B);
    r.registration
        .status_finished(&ticket, Ok(status(notice, fingerprint(3))));
    let other = r
        .rules
        .open_watch_with_mode(B, PresenceWatchMode::TargetedResults);
    r.event_on(&other, notice).unwrap();
    assert!(r.event_on(&other, result).unwrap().outcome.is_none());
    assert_eq!(r.rules.rows(&r.registration, |_| WALL).count(), 2);

    let mut wrong = result.clone();
    wrong["result"]["answer_sha256"] = json!("0".repeat(64));
    assert!(r.event(&wrong).outcome.is_none());
    wrong = result.clone();
    wrong["request_id"] = json!("not-the-request");
    assert!(r.event(&wrong).outcome.is_none());
    wrong = result.clone();
    wrong["replayed"] = json!(true);
    assert!(r.event_on(&r.watch.clone(), &wrong).is_err());
    assert_eq!(r.rules.rows(&r.registration, |_| WALL).count(), 2);
    r.expect_result(sample, "counted_yes", result);
    assert!(
        r.rules
            .rows(&r.registration, |_| WALL)
            .all(|row| row.computer == B)
    );
}

#[test]
fn presence_results_match_the_signed_plan_but_not_unsigned_or_known_unsent_answers() {
    let sample = notice();
    for (decision, not_sent) in [
        (Decision::Approve, false),
        (Decision::Approve, true),
        (Decision::Decline, false),
    ] {
        let mut d = Drive::for_notice(&sample);
        d.watch = d
            .rules
            .open_watch_with_mode(A, PresenceWatchMode::SharedResults);
        let event = |d: &mut Drive, notice: &Value| {
            d.rules
                .watch_event_at(
                    &d.watch,
                    &d.registration,
                    &encoded(notice),
                    (ReceiptClock::new(d.now_ms as i64, d.now), None),
                    d.now_ms,
                    d.now,
                )
                .unwrap()
        };
        event(&mut d, &sample);
        let send = match decision {
            Decision::Approve => d.approve(SyntheticSigner::default()).unwrap(),
            Decision::Decline => {
                let prepared = d.prepare(decision).unwrap();
                let mut gate = press(prepared.operation(), d.now);
                d.rules
                    .decline(&d.registration, prepared, &mut gate, d.now, d.now_ms)
                    .unwrap()
            }
        };
        let (plan, receipt) = send.into_parts();
        let (_, params) = plan.for_test_connection(Some(A)).unwrap();
        d.rules.short_answer_dispatched(&receipt, params, d.now);
        if not_sent {
            d.rules
                .answer_finished(&receipt, Err(crate::wire::no_paired_link()), d.now_ms);
        }
        let digest = results::answer_digest(params).unwrap_or([0; 32]);
        let result = json!({"ended": "answered", "request_id": d.id, "result": {
            "answer_sha256": hex::encode(digest), "counted": false,
        }});
        let wrapped = json!({"result": result});
        let outcome = event(&mut d, &wrapped).outcome;
        assert_eq!(
            outcome.is_some(),
            decision == Decision::Approve && !not_sent
        );
        assert_eq!(
            d.rules.rows(&d.registration, |_| d.now_ms).count(),
            usize::from(outcome.is_none())
        );
    }
}
