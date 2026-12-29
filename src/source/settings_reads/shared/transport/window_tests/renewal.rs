//! From Set up again on Computers to the shared settings confirmed with the
//! new key, over the real client and CortexKit's recorded records.

use std::path::PathBuf;

use alfonso_core::{
    panes::approval_key::{shared_settings as words, turned_off::Choice},
    panes::computers::LOCAL_ROW,
    setting_renewal::{self, sample},
    wire::health::ModuleNames,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use cortexkit_fleet_records::{Record, Signer as Device, signing_input};
use serde_json::Value;

use super::{
    samples::Register,
    service::{FLEET_COMPUTERS, REGISTER, Reply},
    *,
};
use crate::dialog::{Dialog, shared_settings as dialog};
use crate::panes::computers::{Storyboard, review_key, storyboard};

const RENEW: &str = "config.fleet_renew";
const PUBLISH: &str = "fleet.setting_publish";
const BUDGET: &str = "/spend_limits/overall/month_usd";

fn recorded(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/fleet-renew-v1-pretag/fleet-renew.json"
    )))
    .unwrap();
    all[name].clone()
}

/// The recorded pages, the second with a budget beside its own setting.
fn pages() -> Vec<(Value, Value)> {
    let budget = sample::renewal("astrocyte", BUDGET, json!(200), 7, 1_700_000_000_000);
    let mut second = recorded("next_reply");
    let rows = second["renewals"].as_array_mut().unwrap();
    rows.push(serde_json::to_value(budget.unwrap()).unwrap());
    vec![
        (recorded("request"), recorded("reply")),
        (recorded("next_request"), second),
        (recorded("empty_request"), recorded("empty_reply")),
    ]
}

/// The rows in the order the dialog has them: by service and place.
fn rows() -> [Value; 3] {
    let pages = pages();
    let row = |page: usize, at: usize| pages[page].1["renewals"][at].clone();
    [row(0, 0), row(1, 0), row(1, 1)]
}

struct Page {
    w: Window,
    pane: u64,
}

/// Computers with this computer's row open, whose registered key is the one
/// that signed the recorded settings and is gone from here.
fn page(pages: Vec<(Value, Value)>, folder: Option<&PathBuf>) -> Page {
    page_with_readers(pages, folder, None)
}

fn page_with_readers(
    pages: Vec<(Value, Value)>,
    folder: Option<&PathBuf>,
    readers: Option<Value>,
) -> Page {
    let mut samples = Samples::new();
    samples.register = Some(Register::Takes);
    samples.registered = Some(recorded("request")["signer"].as_str().unwrap().into());
    samples.renewals = pages;
    // What the recorded settings are called: the app offers none without a
    // name.
    let titles = &mut samples.schema["schema"]["properties"];
    titles["limit"] = json!({"type": "integer", "title": "A recorded limit"});
    titles["note"] = json!({"type": "string", "title": "A recorded note"});
    for i in 1..=10 {
        let title = format!("Limit {i}");
        titles[format!("limit-{i:02}")] = json!({"type": "integer", "title": title});
    }
    let supports_lists = readers.is_some();
    samples.fleet_computers = readers;
    let guard = if supports_lists {
        GuardKind::WindowsHello
    } else {
        GuardKind::PasswordOnly
    };
    let mut w = Window::start_at(CheckOutcome::Approved, samples, false, (1440., 900.), guard);
    let consumer = w.service.consumer.clone();
    let mut pane = 0;
    w.rt.update(|s, _| {
        let live = Shown::peek(&s.live).as_ref().unwrap();
        assert!(live.consumer.set(consumer).is_ok());
        storyboard(s, Storyboard::ThisComputer);
        if supports_lists {
            let module = |id, cap| json!({
                "module_id": id, "ready": true, "roles": [], "control_ops": [],
                "nonce_verified": true,
                "capabilities": {"provides": [cap], "requires": [], "must_never_reach": []},
            });
            *s.data.module_names = ModuleNames::from_catalog(&serde_json::from_value(json!({
                "generation": 1,
                "modules": [module("cingulate", "fleet-setting-list/v1"), module("callosum", "fleet-computers-read/v1")],
            })).unwrap());
        }
        let window = s.windows.first_id();
        pane = s.shown_panes(window)[0].0;
        let keys = &mut s.data.approval_keys;
        if let Some(folder) = folder {
            keys.load_choice(folder);
        }
        let (found, _) = store::look(&keys.store, &keys.opener);
        keys.registration = Rules::new(found);
        keys.system = System::Mac;
        keys.manual_replies = false;
        keys.test_look();
    });
    settled(&mut w.rt);
    until(&mut w.rt, "Set up again on this computer's row", |rt| {
        let rules = &rt.state.data.approval_keys.registration;
        rules.prepare_local_replace().is_some()
    });
    Page { w, pane }
}

#[test]
fn renewal_asks_the_readers_only_after_confirm_and_uses_one_or_ten_checks() {
    let fixture: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/fleet-computers-v1-pretag/cases.json"
    )))
    .unwrap();
    let readers = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "both_read_lists")
        .unwrap();
    let mut reply = recorded("reply");
    reply.as_object_mut().unwrap().remove("next");
    let rows: Vec<_> = (1..=10)
        .map(|i| {
            let row = sample::renewal(
                "astrocyte",
                &format!("/limit-{i:02}"),
                json!(i),
                i + 20,
                200,
            );
            serde_json::to_value(row.unwrap()).unwrap()
        })
        .collect();
    reply["renewals"] = json!(rows);
    for (answer_read, checks) in [(true, 1), (false, 10)] {
        let mut page = page_with_readers(
            vec![(recorded("request"), reply.clone())],
            None,
            Some(readers["reply"].clone()),
        );
        page.set_up_again();
        page.asks();
        assert!(page.sent(FLEET_COMPUTERS).is_empty());
        page.press(dialog::CONFIRM);
        assert_eq!(crate::gate::take_authorized().len(), 1);
        let service = &page.w.service;
        until(&mut page.w.rt, "the fleet computers read", |_| {
            service
                .calls()
                .iter()
                .any(|call| call.operation() == FLEET_COMPUTERS)
        });
        assert_eq!(page.sent(FLEET_COMPUTERS), [readers["request"].clone()]);
        assert!(page.w.prompts.lock().unwrap().is_empty());
        assert!(page.sent(PUBLISH).is_empty());
        if answer_read {
            page.w
                .service
                .reply(page.last(FLEET_COMPUTERS), Reply::Sample);
        }
        // Where the read stays unanswered, each setting is signed after its deadline.
        for (i, row) in rows.iter().enumerate() {
            page.answer(i + 1, taken(row));
        }
        until(&mut page.w.rt, "the finished renewal", |rt| {
            rt.state.windows.first().dialog.is_none()
        });
        assert_eq!(page.w.prompts.lock().unwrap().len(), checks);
        assert_eq!(page.sent(FLEET_COMPUTERS).len(), 1);
        let calls = page.sent(PUBLISH);
        assert_eq!(calls.len(), 10);
        let first = &calls[0]["params"];
        for call in &calls {
            let params = &call["params"];
            if answer_read {
                assert_eq!(params["digests"].as_array().unwrap().len(), 10);
                assert_eq!(params["digests"], first["digests"]);
                assert_eq!(params["signature_b64url"], first["signature_b64url"]);
            } else {
                assert!(params.get("digests").is_none());
            }
        }
    }
}

/// Has the window past its wait after it moved or a dialog opened.
fn settled(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        let now = crate::gate::now(s);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(now);
    });
    rt.frame(0.);
}

impl Page {
    #[track_caller]
    fn press(&mut self, key: &str) {
        settled(&mut self.w.rt);
        until(&mut self.w.rt, key, |rt| rect_of(rt, key).is_some());
        self.w.rt.frame(1.);
        let _ = crate::gate::take_authorized();
        Input::Pointer.press(&mut self.w.rt, key);
    }

    fn set_up_again(&mut self) {
        let row = format!("computers-{}-approvals-{LOCAL_ROW}", self.pane);
        self.press(&row);
        assert_eq!(
            crate::gate::take_authorized()[0].kind,
            "approval_key.local_replace"
        );
    }

    fn open(&self) -> bool {
        let dialog = &self.w.rt.state.windows.first().dialog;
        matches!(dialog.as_ref(), Some(Dialog::SharedSettings(_)))
    }

    #[track_caller]
    fn asks(&mut self) {
        until(&mut self.w.rt, words::TITLE, |rt| {
            rect_of(rt, dialog::CONFIRM).is_some()
        });
        assert!(self.open());
    }

    fn sent(&self, op: &str) -> Vec<Value> {
        let calls = self.w.service.calls().into_iter();
        let calls = calls.filter(|call| call.operation() == op);
        calls.map(|call| call.body).collect()
    }

    /// Waits for the publication numbered `count`, and answers it.
    #[track_caller]
    fn answer(&mut self, count: usize, reply: Reply) {
        let service = &self.w.service;
        until(&mut self.w.rt, "the next publication", |_| {
            publications(service).count() == count
        });
        self.w.service.reply(self.last(PUBLISH), reply);
    }

    fn last(&self, op: &str) -> usize {
        let calls = self.w.service.calls();
        calls
            .iter()
            .rposition(|call| call.operation() == op)
            .unwrap()
    }

    /// Draws for a while, in which whatever would still go goes.
    fn rest(&mut self) {
        for _ in 0..60 {
            self.w.rt.frame(1. / 60.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn says(&self, words: &str) -> bool {
        has_text(&self.w.rt, words)
    }

    fn kept(&self) -> Vec<String> {
        self.w.rt.state.data.approval_keys.test_replaced_keys()
    }
}

fn taken(row: &Value) -> Reply {
    Reply::Body(json!({"result": {"outcome": "published", "record_id": row["record"]["id"]}}))
}

fn signer(name: &str) -> String {
    recorded(name)["signer"].as_str().unwrap().to_owned()
}

/// Set up again, the settings with their values, one taken out, Confirm: one
/// press, one check, one signature for each record over its exact bytes, and
/// each goes out once.
#[test]
fn a_new_key_signs_the_settings_the_person_confirms_and_no_other() {
    let mut page = page(pages(), None);
    page.set_up_again();
    page.asks();
    assert_eq!(page.sent(REGISTER).len(), 1);
    assert_eq!(
        page.sent(RENEW),
        [recorded("request"), recorded("next_request")]
    );
    for line in [
        "All paid usage \u{b7} Monthly limit",
        "$200.00",
        words::ABOUT,
    ] {
        assert!(page.says(line), "{line}");
    }
    assert!(page.sent(PUBLISH).is_empty() && page.w.prompts.lock().unwrap().is_empty());

    page.press(&dialog::line_key(1));
    until(&mut page.w.rt, words::LEFT_ALONE, |rt| {
        has_text(rt, words::LEFT_ALONE)
    });
    page.press(dialog::CONFIRM);
    let used = crate::gate::take_authorized();
    assert_eq!(used.len(), 1, "one press: {used:?}");
    let [limit, _, budget] = rows();
    let mut named = Vec::new();
    for row in [&limit, &budget] {
        let bytes = BASE64.decode(row["record_b64url"].as_str().unwrap());
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(bytes.unwrap()));
        named.push(format!(
            "{}:{digest}",
            row["record"]["id"].as_str().unwrap()
        ));
    }
    assert_eq!(used[0].kind, setting_renewal::KIND);
    assert_eq!(used[0].target, named.join(","));
    assert_eq!(used[0].choice, page.w.fingerprint);

    page.answer(1, taken(&limit));
    page.answer(2, taken(&budget));
    until(&mut page.w.rt, "the dialog to close", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    assert_eq!(
        *page.w.prompts.lock().unwrap(),
        [AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::EveryComputer,
            summary: "Confirm 2 shared settings".into(),
        }]
    );
    let sent = page.sent(PUBLISH);
    assert_eq!(sent.len(), 2);
    for (sent, row) in sent.iter().zip([&limit, &budget]) {
        let params = &sent["params"];
        assert_eq!(params.as_object().unwrap().len(), 4);
        assert_eq!(params["record_b64url"], row["record_b64url"]);
        assert_eq!(params["payload_b64url"], row["payload_b64url"]);
        assert_eq!(params["signer"], page.w.fingerprint);
        let record = BASE64.decode(row["record_b64url"].as_str().unwrap());
        let text = signing_input(
            &Record::decode(&record.unwrap()).unwrap(),
            &Device::Device {
                fingerprint: page.w.fingerprint.clone(),
            },
        );
        let signature = BASE64.decode(params["signature_b64url"].as_str().unwrap());
        assert!(page.w.public.verify(&text, &signature.unwrap()));
    }
    page.rest();
    assert_eq!(page.sent(PUBLISH).len(), 2, "each went once");
    assert!(page.kept().is_empty(), "nothing waits any more");
    assert!(rect_of(&page.w.rt, &review_key(page.pane)).is_none());
}

/// Later sends nothing and keeps the replaced keys in the app's file, the one
/// from an earlier replacement too. The line on Computers opens the step
/// again, on records prepared anew.
#[test]
fn later_leaves_the_line_and_every_replaced_key() {
    let folder = PathBuf::from("target/scratch").join(format!("replaced-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut earlier = Choice::default();
    earlier.replace_key(&signer("empty_request"));
    earlier.write(&folder).unwrap();

    let mut page = page(pages(), Some(&folder));
    page.set_up_again();
    page.asks();
    let both = [signer("empty_request"), signer("request")];
    let round = [
        recorded("empty_request"),
        recorded("request"),
        recorded("next_request"),
    ];
    assert_eq!(page.sent(RENEW), round, "both keys are asked about");
    page.press(dialog::LEAVE);
    let line = words::row(3);
    until(&mut page.w.rt, &line, |rt| has_text(rt, &line));
    assert!(!page.open());
    page.rest();
    assert!(page.sent(PUBLISH).is_empty() && page.w.prompts.lock().unwrap().is_empty());
    assert_eq!(page.kept(), both);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Choice::load(&folder).unwrap().replaced_keys != both {
        assert!(Instant::now() < deadline, "never saved");
        thread::sleep(Duration::from_millis(2));
    }

    let review = review_key(page.pane);
    page.press(&review);
    page.asks();
    assert_eq!(page.sent(RENEW).len(), 6, "read anew");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// An answer that was lost is looked for once in what this computer holds.
/// Nothing goes again by itself, the line stays for what is left, and only
/// another press on newly read records sends anything.
#[test]
fn a_lost_answer_is_never_sent_again_by_itself() {
    let mut page = page(pages(), None);
    page.set_up_again();
    page.asks();
    page.press(dialog::CONFIRM);
    let [_, note, budget] = rows();
    page.answer(1, Reply::Lost);
    page.answer(2, taken(&note));
    page.answer(3, taken(&budget));
    let service = &page.w.service;
    until(&mut page.w.rt, "one look at what is held", |_| {
        let calls = service.calls();
        let published = calls.iter().rposition(|call| call.operation() == PUBLISH);
        let looked = calls
            .iter()
            .rposition(|call| call.operation() == "config.fleet_status");
        looked > published
    });
    let looked = page.last("config.fleet_status");
    let held = Reply::Body(json!({"op": "config.fleet_status", "subjects": []}));
    page.w.service.reply(looked, held);
    let left = words::row(1);
    until(&mut page.w.rt, &left, |rt| dialog_words(rt, &left));
    page.rest();
    assert_eq!(page.sent(PUBLISH).len(), 3, "nothing went again");
    assert_eq!(page.kept(), [signer("request")]);
    assert_eq!(page.w.prompts.lock().unwrap().len(), 1);

    page.press(dialog::TRY_AGAIN);
    page.asks();
    assert!(
        !page.says("$200.00"),
        "what was confirmed isn't asked about"
    );
    assert_eq!(page.sent(PUBLISH).len(), 3);
}

/// The window went on to something else as soon as the new key was there: no
/// dialog comes over it, and none on the way back to Computers, where the
/// line waits. And a service that doesn't know the call, or a key that signed
/// nothing, leaves the step out.
#[test]
fn the_step_comes_only_over_computers_and_only_with_settings() {
    let mut away = page(pages(), None);
    away.set_up_again();
    until(&mut away.w.rt, "the new key", |rt| {
        let rules = &rt.state.data.approval_keys.registration;
        setting_renewal::signing_key(rules).is_some()
    });
    assert!(!away.open(), "the settings can't have been read yet");
    // Back before the settings may have been read, then for good.
    for place in [
        crate::views::Component::Board,
        crate::views::Component::Computers,
    ] {
        away.w.rt.update(|s, _| {
            crate::pane_outside(s, place);
            assert_eq!(s.shown_panes(s.windows.first_id())[0].1, place);
        });
        away.w.rt.frame(0.);
    }
    away.rest();
    assert!(!away.open());
    until(&mut away.w.rt, "the settings that wait", |rt| {
        rt.state.data.approval_keys.settings_waiting() == 3
    });
    away.rest();
    assert!(!away.open());

    for pages in [
        Vec::new(),
        vec![(recorded("request"), recorded("empty_reply"))],
    ] {
        let mut page = page(pages, None);
        page.set_up_again();
        let service = &page.w.service;
        until(&mut page.w.rt, "the question", |_| {
            let calls = service.calls();
            calls.iter().any(|call| call.operation() == RENEW)
        });
        page.rest();
        assert!(!page.open());
        assert!(rect_of(&page.w.rt, &review_key(page.pane)).is_none());
        assert_eq!(page.sent(RENEW).len(), 1, "it is asked once");
        assert_eq!(page.kept(), [signer("request")]);
    }
}

/// Closed while the person is asked: the signatures are wanted no more.
#[test]
fn closing_the_dialog_during_the_check_sends_nothing() {
    let mut page = page(pages(), None);
    page.set_up_again();
    page.asks();
    let held = races::pause_check(&mut page.w);
    page.press(dialog::CONFIRM);
    until(&mut page.w.rt, "the check", |rt| {
        dialog_words(rt, "Waiting for confirmation\u{2026}")
    });
    page.press(dialog::LEAVE);
    page.rest();
    // The person confirms all the same.
    held.send(()).unwrap();
    page.rest();
    assert!(page.sent(PUBLISH).is_empty());
    assert_eq!(page.kept(), [signer("request")]);
}
