use super::*;
use alfonso_core::{
    model::Source, panes::ask_dialog::approval::recovery_transfer as words,
    recovery_transfer_card as transfer,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};

const GET: &str = "consent.get";
const ANSWER: &str = "consent.answer";
const CHECK: &str = "approver.transfer_allow";
const FILING: i64 = 1_700_000_000_000;
const REQUEST: i64 = FILING + 240_000;
const LOCAL_VAULT: &str =
    include_str!("../../../../../fixtures/recovery-transfer-allow-v1-pretag/cases.json");

fn recorded(name: &str) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/vault-recovery-transfer-served-v1/phone-wins.json"
    ))
    .unwrap();
    vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == name)
        .unwrap()["reply"]
        .clone()
}

fn sampled(at: i64) -> Value {
    let mut reply = recorded("local-get");
    reply["result"]["servedAtMs"] = json!(at);
    reply
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn vault_answer() -> Value {
    // A hand-built 0.11 reply carrying the valid envelope and signature of the recorded statement.
    let reply = recorded("vault-winner-get");
    json!({"envelope_b64url": reply["result"]["envelope_b64url"], "signature_b64url": reply["result"]["signature_b64url"]})
}

type VaultReply = tokio::sync::oneshot::Sender<Option<Value>>;

fn with_check(
    runtime: &tokio::runtime::Runtime,
    gets: Vec<Value>,
    capable: bool,
) -> (Window, StatusService, String, VaultReply) {
    with_card(runtime, &recorded("local-get"), gets, capable)
}

fn with_card(
    runtime: &tokio::runtime::Runtime,
    card: &Value,
    gets: Vec<Value>,
    capable: bool,
) -> (Window, StatusService, String, VaultReply) {
    let mut w = Window {
        rt: window_of((1440., 900.)),
        approval: String::new(),
        arrivals: Arc::default(),
    };
    let clock = Rc::new(Cell::new(REQUEST));
    let card = decode(card);
    let giver = card
        .recovery_transfer
        .as_ref()
        .unwrap()
        .transfer()
        .sender
        .computer
        .strip_prefix("fed-computer:")
        .unwrap()
        .to_owned();
    let (release, check) = tokio::sync::oneshot::channel();
    let daemon = StatusService::with_transfer(
        runtime,
        gets.iter().map(|value| Some(bytes(value))).collect(),
        check,
    );
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            while daemon.consumer.current_epoch() == 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    });
    let id = card.id.clone();
    let epoch = daemon.consumer.current_epoch();
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, epoch);
        s.data.computers.inventory.as_mut().unwrap().fingerprint = Some(giver.clone());
        s.model.source = Source::Live;
        s.test_clock = Some(clock.clone());
        s.model.now = REQUEST;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        catalog(&mut s.data, epoch, capable);
        display(s, None, vec![card.clone()]);
    });
    w.open(&id);
    (w, daemon, id, release)
}

fn catalog(data: &mut crate::source::Data, epoch: u64, capable: bool) {
    // Hand-built catalog for a vault with or without the local transfer method.
    let provides: Vec<_> = capable
        .then_some(transfer::CAPABILITY)
        .into_iter()
        .collect();
    let modules = serde_json::from_value(json!({"op":"catalog.list","generation":2,"modules":[{
        "module_id":"claustrum","nonce_verified":true,"ready":true,"roles":[],"control_ops":[],
        "capabilities":{"provides":provides,"requires":[],"must_never_reach":[]}
    }]}))
    .unwrap();
    data.set_local_vault_catalog_for_test(epoch, &modules);
    let features = data.approval_declarations();
    assert!(data.approval_keys.settings.accepts_list(features, true));
}

fn press_one(w: &mut Window) {
    for pressed in [true, false] {
        w.rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Digit1,
                mods: Mods::default(),
                consumed_mods: Mods::default(),
                text: None,
                pressed,
                repeat: false,
            },
            KeyEvent::from(Key::Text("1".into())),
            Some('1'),
        );
        w.rt.frame(0.);
    }
}

fn wait(w: &mut Window, words: &str) {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        w.rt.frame(0.);
        if crate::screen_tests::top_of(&w.rt, words).is_some() {
            return;
        }
        assert!(Instant::now() < end, "never showed {words}");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn recovery_transfer_checked_by_keyboard_discards_the_answer_when_the_giver_expires_it() {
    let runtime = daemon_runtime();
    let ending = sampled(FILING + 3_600_000);
    let (mut w, daemon, _, release) = with_check(
        &runtime,
        vec![sampled(REQUEST), sampled(REQUEST), ending],
        true,
    );
    release.send(Some(vault_answer())).unwrap();
    wait(&mut w, "Give recovery key");
    press_one(&mut w);
    wait(&mut w, words::EXPIRED);
    assert_eq!(daemon.asked(CHECK), 1);
    assert_eq!(daemon.asked(GET), 3);
    assert_eq!(daemon.asked(ANSWER), 0);
}

#[test]
fn recovery_transfer_a_lost_answer_is_only_read_back_after_a_keyboard_yes() {
    let runtime = daemon_runtime();
    let (mut w, daemon, _, release) = with_check(
        &runtime,
        vec![
            sampled(REQUEST),
            sampled(REQUEST),
            sampled(REQUEST),
            recorded("local-winner-read"),
        ],
        true,
    );
    let returned = vault_answer();
    release.send(Some(returned.clone())).unwrap();
    wait(&mut w, "Give recovery key");
    assert!(keys(w.state()).registration.signing_key().is_none());
    press_one(&mut w);
    w.until("one vault-backed answer", |_| daemon.asked(ANSWER) == 1);
    daemon.lose_answer();
    wait(&mut w, "Answered on another device: Give recovery key");
    press_one(&mut w);
    assert_eq!(daemon.asked(CHECK), 1);
    assert_eq!(daemon.asked(GET), 4);
    assert_eq!(
        daemon.params(CHECK),
        [
            json!({"statement_b64url": sampled(REQUEST)["result"]["vaultRecoveryTransfer"]["statement_b64url"]})
        ]
    );
    let requests = daemon.params(ANSWER);
    let [one] = requests.as_slice() else {
        panic!("expected one answer after the check")
    };
    assert_eq!(
        one["clientFeatures"],
        json!([transfer::FEATURE, transfer::LOCAL_FEATURE, "served-time"])
    );
    assert_eq!(one["choiceId"], "allow");
    assert_eq!(one["signature_b64url"], returned["signature_b64url"]);
    assert_eq!(one["envelope_b64url"], returned["envelope_b64url"]);
    assert_eq!(daemon.asked("approver.sign"), 0);
}

#[test]
fn recovery_transfer_a_keyboard_yes_does_not_follow_a_replaced_statement() {
    let runtime = daemon_runtime();
    let replacement = changed_statement();
    let previous = decode(&sampled(REQUEST));
    let next = decode(&replacement);
    assert_ne!(previous.recovery_transfer, next.recovery_transfer);
    assert!(next.recovery_transfer.is_some());
    let (mut w, daemon, _, _release) =
        with_check(&runtime, vec![sampled(REQUEST), replacement], true);
    wait(&mut w, "Give recovery key");
    press_one(&mut w);
    wait(&mut w, words::UNREADABLE);
    assert_eq!(daemon.asked(CHECK), 0);
    assert_eq!(daemon.asked(GET), 2);
    assert_eq!(daemon.asked(ANSWER), 0);
}

fn changed_statement() -> Value {
    let mut replacement = sampled(REQUEST);
    let carrier = &mut replacement["result"]["vaultRecoveryTransfer"]["statement_b64url"];
    let original = URL_SAFE_NO_PAD.decode(carrier.as_str().unwrap()).unwrap();
    let json = String::from_utf8(original).unwrap();
    let changed = json.replace(&"532d".repeat(16), &"532e".repeat(16));
    assert_ne!(json, changed);
    *carrier = json!(URL_SAFE_NO_PAD.encode(changed));
    replacement
}

#[test]
fn recovery_transfer_list_reread_during_check_keeps_the_unchanged_yes() {
    reread_during_check(false);
}

#[test]
fn recovery_transfer_list_reread_during_check_drops_yes_for_a_replaced_statement() {
    reread_during_check(true);
}

fn reread_during_check(replace: bool) {
    let runtime = daemon_runtime();
    let (mut w, daemon, id, release) = with_check(
        &runtime,
        vec![
            sampled(REQUEST),
            sampled(REQUEST),
            sampled(REQUEST),
            recorded("local-winner-read"),
        ],
        true,
    );
    wait(&mut w, "Give recovery key");
    press_one(&mut w);
    w.until("Verify it’s you to start", |_| daemon.asked(CHECK) == 1);
    let before = w.state().data.approvals.cards[&id]
        .recovery_transfer
        .clone()
        .unwrap();
    let same_or_replaced = if replace {
        changed_statement()
    } else {
        sampled(REQUEST)
    };
    w.rt.update(|s, _| {
        display(
            s,
            None,
            vec![decode(&same_or_replaced), decode(&card(SECOND))],
        )
    });
    let after = w.state().data.approvals.cards[&id]
        .recovery_transfer
        .as_ref()
        .unwrap();
    assert!(
        !Arc::ptr_eq(&before, after),
        "the list replaced the card allocation"
    );
    assert_eq!(before == *after, !replace);
    release.send(Some(vault_answer())).unwrap();

    if replace {
        w.until("the check to end without an answer", |s| {
            !keys(s).recovery_transfers.checking(&id)
        });
        assert_eq!(daemon.asked(ANSWER), 0);
    } else {
        w.until("the unchanged filing’s signed answer", |_| {
            daemon.asked(ANSWER) == 1
        });
        daemon.lose_answer();
        wait(&mut w, "Answered on another device: Give recovery key");
        press_one(&mut w);
        assert_eq!(daemon.asked(ANSWER), 1);
    }
    assert_eq!(daemon.asked(CHECK), 1);
}

#[test]
fn recovery_transfer_the_offer_follows_the_local_catalog() {
    let runtime = daemon_runtime();
    let (mut w, daemon, _, _release) = with_check(&runtime, vec![sampled(REQUEST)], false);
    let epoch = daemon.consumer.current_epoch();
    let (declare, watch) = tokio::sync::watch::channel(consent::Features::default());
    let recorded: Value = serde_json::from_str(LOCAL_VAULT).unwrap();
    let [phone, desktop] = recorded["feature_questions"].as_array().unwrap().as_slice() else {
        panic!("expected separate phone and desktop feature questions")
    };
    assert_eq!(phone["params"]["local_desktop"], false);
    assert!(phone["params"]["devices"].is_array());
    assert_eq!(desktop["params"]["local_desktop"], true);
    assert!(desktop["params"].get("devices").is_none());
    w.rt.update(move |s, _| s.data.settings_cards_follow(declare));
    let features = |declarations: consent::Features| {
        declarations.features(&alfonso_core::wire::conn::Conn::Here(
            daemon.consumer.clone(),
        ))
    };
    assert!(!features(*watch.borrow()).contains(&transfer::FEATURE));
    assert!(!features(*watch.borrow()).contains(&transfer::LOCAL_FEATURE));
    wait(&mut w, words::UNREADABLE);
    press_one(&mut w);
    assert_eq!(daemon.asked(GET), 0);

    w.rt.update(|s, _| catalog(&mut s.data, epoch, true));
    wait(&mut w, "Give recovery key");
    let offered = features(*watch.borrow());
    for feature in desktop["params"]["features"].as_array().unwrap() {
        assert!(offered.contains(&feature.as_str().unwrap()), "{feature}");
    }
    let paired = alfonso_core::wire::conn::Conn::Paired {
        fingerprint: A.into(),
        name: None,
        link: recorder(),
    };
    assert!(watch.borrow().recovery(&paired).is_empty());
    let requests = daemon.params(GET);
    let [get] = requests.as_slice() else {
        panic!("expected one read from the newly capable vault")
    };
    let get_features = get["clientFeatures"].as_array().unwrap();
    assert!(get_features.contains(&json!(transfer::FEATURE)));
    assert!(get_features.contains(&json!(transfer::LOCAL_FEATURE)));

    w.rt.update(|s, _| catalog(&mut s.data, epoch, false));
    wait(&mut w, words::UNREADABLE);
    assert!(!features(*watch.borrow()).contains(&transfer::FEATURE));
    assert!(!features(*watch.borrow()).contains(&transfer::LOCAL_FEATURE));
    press_one(&mut w);
    assert_eq!(daemon.asked(CHECK), 0);
    assert_eq!(daemon.asked(ANSWER), 0);
}

#[test]
fn recovery_transfer_replays_the_vaults_local_check() {
    let vectors: Value = serde_json::from_str(LOCAL_VAULT).unwrap();
    let cases = vectors["cases"].as_array().unwrap();
    let allowed = cases.iter().find(|case| case["case"] == "allowed").unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        // The wire tests replay the refusal; the app cannot draw this invalid filing.
        if name == "noncanonical-base64url" {
            let mut invalid = offered_by_approvals(allowed);
            invalid["result"]["vaultRecoveryTransfer"]["statement_b64url"] =
                case["request"]["params"]["statement_b64url"].clone();
            assert!(decode(&invalid).recovery_transfer.is_none());
            continue;
        }
        let runtime = daemon_runtime();
        let pending = offered_by_approvals(case);
        let mut reads = vec![pending.clone(), pending.clone()];
        match name {
            "allowed" => reads.push(pending.clone()),
            "another-statement" => reads.push(offered_by_approvals(allowed)),
            "ended-card" => {
                let mut ended = pending.clone();
                ended["result"]["state"] = json!("expired");
                reads.push(ended);
            }
            _ => {}
        }
        let reads_expected = reads.len();
        let (mut w, daemon, id, release) = with_card(&runtime, &pending, reads, true);
        wait(&mut w, "Give recovery key");
        press_one(&mut w);
        w.until("one vault check", |_| daemon.asked(CHECK) == 1);
        assert_eq!(
            daemon.params(CHECK),
            [case["request"]["params"].clone()],
            "{name}"
        );
        release.send(Some(case["body"].clone())).unwrap();
        match name {
            "allowed" => {
                w.until("one consent answer", |_| daemon.asked(ANSWER) == 1);
                let sent = daemon.params(ANSWER);
                assert_eq!(sent[0]["choiceId"], "allow");
                for field in ["envelope_b64url", "signature_b64url"] {
                    assert_eq!(sent[0][field], case["body"]["result"][field]);
                }
            }
            "declined" => {
                wait(&mut w, "Give recovery key");
                assert!(keys(w.state()).recovery_transfers.failure(&id).is_none());
            }
            "presence-unavailable" => {
                wait(&mut w, alfonso_core::panes::approval_key::CHECK_UNAVAILABLE)
            }
            "approvals-unavailable" => wait(&mut w, "Try again later."),
            "another-statement" => wait(&mut w, words::UNREADABLE),
            "ended-card" => wait(&mut w, words::EXPIRED),
            _ => panic!("unhandled recording {name}"),
        }
        assert_eq!(daemon.asked(CHECK), 1);
        assert_eq!(daemon.asked(GET), reads_expected, "{name}");
        assert_eq!(
            daemon.asked(ANSWER),
            usize::from(name == "allowed"),
            "{name}"
        );
    }
}

fn offered_by_approvals(case: &Value) -> Value {
    // The vault recording has no Approvals reply. Wrap its statement in the
    // served card used by the other tests, and show that statement’s own names.
    let statement = &case["request"]["params"]["statement_b64url"];
    let decoded: Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(statement.as_str().unwrap()).unwrap())
            .unwrap();
    let mut reply = sampled(REQUEST);
    let card = &mut reply["result"];
    let giver = decoded["sender"]["name"].as_str().unwrap();
    let taker = decoded["receiver"]["name"].as_str().unwrap();
    card["prompt"] = json!(format!("Give the recovery key of {giver} to {taker}?"));
    card["facts"][3]["value"] = json!(format!("Removing {taker} doesn't take the key back"));
    card["dedupKey"] = decoded["request_id"].clone();
    card["expiresAtMs"] = decoded["expires_at_ms"].clone();
    card["vaultRecoveryTransfer"]["statement_b64url"] = statement.clone();
    reply
}

#[test]
fn recovery_transfer_a_lost_vault_reply_never_goes_to_approvals() {
    let runtime = daemon_runtime();
    let (mut w, daemon, _, release) =
        with_check(&runtime, vec![sampled(REQUEST), sampled(REQUEST)], true);
    wait(&mut w, "Give recovery key");
    press_one(&mut w);
    w.until("one vault check", |_| daemon.asked(CHECK) == 1);
    release.send(None).unwrap();
    wait(&mut w, words::VAULT_NO_REPLY);
    assert_eq!(daemon.asked(CHECK), 1);
    assert_eq!(daemon.asked(GET), 2);
    assert_eq!(daemon.asked(ANSWER), 0);
}

#[test]
fn recovery_transfer_an_envelope_for_another_statement_never_goes_to_approvals() {
    let runtime = daemon_runtime();
    let (mut w, daemon, _, release) =
        with_check(&runtime, vec![sampled(REQUEST), sampled(REQUEST)], true);
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/vault-recovery-transfer-served-v1/local-wins.json"
    ))
    .unwrap();
    let params = &vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == "local-allow-wins")
        .unwrap()["request"]["params"];
    // This hand-built reply uses a real envelope, but for a different filing.
    release.send(Some(json!({"envelope_b64url": params["envelope_b64url"], "signature_b64url": params["signature_b64url"]}))).unwrap();
    wait(&mut w, "Give recovery key");
    press_one(&mut w);
    wait(&mut w, words::NOTHING_GIVEN);
    assert_eq!(daemon.asked(CHECK), 1);
    assert_eq!(daemon.asked(ANSWER), 0);
}
