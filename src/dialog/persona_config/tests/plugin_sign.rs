//! Save with a plugin switched on that has a permission to sign, in a window:
//! from the press on Save over the dialog to the grant that carries what the
//! person signed, over Service Connections' recorded exchanges. The key is one
//! in memory and Approvals is what each test answers, so what a real check or
//! a real service would do isn't shown here.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_approval_key::CheckOutcome;
use alfonso_core::panes::approval_key::DECLINED_APPROVAL;
use alfonso_core::panes::computer_check;
use alfonso_core::panes::lasting::CHECK_NOW;
use alfonso_core::panes::permissions::everywhere::asked as words;
use alfonso_core::panes::persona_config::plugins::{SAVE_KIND, refusal_words};
use alfonso_core::permission_sign::samples::plugins::{
    NOW, answer_for, edited, record_in, recorded,
};
use alfonso_core::permission_sign::samples::{decoded, published};
use alfonso_core::wire::Op;
use rune::{Key, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::dialog::permission_confirm::{CANCEL, CLOSE, CONFIRM, TRY_AGAIN};
use crate::panes::device_approvals::calls::{Calls as Computer, land_op, requests};
use crate::source::approval_key::second_key::played::Services;

const DRIVE: &str = "@cortexkit/plugin-drive";
const MAPS: &str = "@example/plugin-maps";
const NOTION: &str = "@cortexkit/plugin-notion";
const EPOCH: u64 = 7;

/// How Service Connections answers, by the plugin.
#[derive(Default)]
struct Service {
    prepares: BTreeMap<String, Value>,
    /// The answers to the grants of each plugin in turn; then it's granted.
    grants: BTreeMap<String, Vec<Result<Value, ()>>>,
    /// The plugins that are on.
    on: BTreeSet<String>,
    /// Those that are on by a permission that came another way.
    shared: Vec<String>,
}

struct Page {
    rt: Runtime<App>,
    agent: String,
    calls: Calls,
    service: Rc<RefCell<Service>>,
    checks: Arc<AtomicUsize>,
}

fn permission(agent: &str, package: &str, id: u8) -> Value {
    let title = package.rsplit('/').next().unwrap();
    answer_for(agent, package, title, &format!("{id:02x}").repeat(16))
}

/// The recorded refusal of a grant, as the body of its reply.
fn refusal(name: &str) -> Result<Value, ()> {
    Ok(recorded(name)["reply"].clone())
}

impl Page {
    /// The details of the sample Fonso with the plugins' page open. Drive and
    /// Maps are off and have a permission to sign; Notion is on.
    fn open(outcome: CheckOutcome) -> Self {
        let (mut rt, agent, calls) = crate::dialog::details::tests::window();
        let service = Rc::new(RefCell::new(Service::default()));
        let checks = Arc::new(AtomicUsize::new(0));
        service.borrow_mut().on.insert(NOTION.into());
        for (id, package) in [(10, DRIVE), (11, MAPS)] {
            let answer = permission(&agent, package, id);
            let prepares = &mut service.borrow_mut().prepares;
            prepares.insert(package.to_owned(), answer);
        }
        let (seen, answers, asked) = (calls.clone(), service.clone(), checks.clone());
        rt.update(move |s, _| {
            s.model.now = NOW;
            s.test_clock = Some(Rc::new(Cell::new(NOW)));
            s.model.source = alfonso_core::model::Source::Live;
            s.data.sign_ins_transport_epoch = Some(EPOCH);
            s.test_page_key(EPOCH, outcome, true, asked);
            s.computer_calls = Some(Computer::default());
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                let package = params["package"].as_str().unwrap_or_default().to_owned();
                let mut service = answers.borrow_mut();
                let reply = match op {
                    Op::PluginAccessList => {
                        let row = |package: &str| {
                            let shared = service.shared.iter().any(|one| one == package);
                            let on = shared || service.on.contains(package);
                            let state = if on { "granted" } else { "none" };
                            json!({"package": package, "state": state, "shared": shared})
                        };
                        let rows = [DRIVE, MAPS, NOTION].map(row);
                        Ok(json!({"result": {"plugins": rows}}))
                    }
                    Op::PluginAccessPrepare => Ok(service.prepares[&package].clone()),
                    Op::PluginAccessGrant => {
                        let next = service.grants.get_mut(&package);
                        match next.filter(|next| !next.is_empty()) {
                            Some(next) => next.remove(0),
                            None => {
                                service.on.insert(package);
                                Ok(json!({"result": {"state": "granted"}}))
                            }
                        }
                    }
                    Op::PluginAccessRevoke => {
                        service.on.remove(&package);
                        Ok(json!({"result": {"state": "none"}}))
                    }
                    _ => return default_reply(&seen, op, params),
                };
                seen.borrow_mut().push((op, params));
                match reply {
                    Ok(reply) => Ok(reply.to_string().into_bytes()),
                    Err(()) => Err(CallError::OutcomeUnknown("lost".into())),
                }
            }));
        });
        show(&mut rt, &agent);
        let mut page = Self {
            rt,
            agent,
            calls,
            service,
            checks,
        };
        show_tab(&mut page.rt, Tab::Abilities);
        wait_for(&mut page.rt, "the plugins' rows", |rt| {
            element(rt, |e| {
                e.key.as_deref() == Some(plugin_key(DRIVE, "check").as_str())
            })
            .is_some()
        });
        crate::gate::take_authorized();
        page
    }

    fn switch(&mut self, package: &str) {
        press_row(&mut self.rt, &plugin_key(package, "check"));
        settle(&mut self.rt, 3);
    }

    /// Switches `packages` on and presses Save.
    fn saves(&mut self, packages: &[&str]) {
        for package in packages {
            self.switch(package);
        }
        self.press(SAVE);
    }

    fn press(&mut self, key: &str) {
        // A person presses again after a while, not as a double click, and
        // not while the button still shows that it took the last press.
        self.rt.update(|s, _| {
            s.windows.first_mut().presses = Default::default();
            crate::test_support::gate_later(s, 0.5);
        });
        // Half a second of frames, since the button is woken by theirs.
        settle(&mut self.rt, 30);
        press(&mut self.rt, key);
        settle(&mut self.rt, 4);
    }

    fn has(&self, key: &str) -> bool {
        element(&self.rt, |e| e.key.as_deref() == Some(key)).is_some()
    }

    fn says(&self, words: &str) -> bool {
        text(&self.rt, words)
    }

    /// Whether the dialog asks the person.
    fn asks(&self) -> bool {
        self.has(CONFIRM)
    }

    /// Whether the switch of `package` is on, and whether it takes a press.
    fn on(&self, package: &str) -> (bool, bool) {
        let page = opened(&self.rt.state, crate::state::FIRST).expect("the page is on top");
        let (section, _) = plugin_draw::listed(&self.rt.state, page).unwrap();
        let plugin_rules::Body::Rows(rows) = section.body else {
            panic!("the plugins' rows")
        };
        let row = rows.iter().find(|row| row.package == package).unwrap();
        (row.check == rules::Check::On, row.changed)
    }

    fn check(&mut self) {
        self.rt.update(|s, _| {
            s.test_page_signs();
        });
        settle(&mut self.rt, 4);
    }

    /// What went to Approvals to be published.
    fn publishes(&self) -> Vec<Value> {
        let sent = requests(&self.rt).into_iter();
        sent.filter(|(op, _)| *op == Op::FleetRecordPublish)
            .map(|(_, body)| body["params"].clone())
            .collect()
    }

    fn publish(&mut self, reply: Result<Value, CallError>) {
        let reply = reply.map(|reply| serde_json::to_vec(&reply).unwrap());
        land_op(&mut self.rt, Op::FleetRecordPublish, reply);
        settle(&mut self.rt, 4);
    }

    /// Confirms in the dialog, passes the check and has Approvals take it.
    fn confirm(&mut self) {
        self.press(CONFIRM);
        self.check();
        let containers = self.publishes().last().unwrap()["containers_b64url"].clone();
        self.publish(Ok(published(&containers)));
    }

    fn grants(&self) -> Vec<Value> {
        sent(&self.calls, Op::PluginAccessGrant)
    }

    fn prepares(&self) -> usize {
        sent(&self.calls, Op::PluginAccessPrepare).len()
    }

    /// Checks, publishing calls and grants so far.
    fn counts(&self) -> [usize; 3] {
        [
            self.checks.load(Ordering::Relaxed),
            self.publishes().len(),
            self.grants().len(),
        ]
    }

    fn row_says(&self, package: &str, refusal: &Refusal) -> bool {
        let title = package.rsplit('/').next().unwrap();
        self.says(&refusal_words(refusal, title, true))
    }
}

#[test]
fn older_service_connections_turns_on_the_plugin_without_a_for_all_dialog() {
    let mut page = Page::open(CheckOutcome::Approved);
    page.service.borrow_mut().prepares.insert(
        DRIVE.into(),
        json!({"error": {"code": "unknown_method", "message": "no such method"}}),
    );
    page.saves(&[DRIVE]);
    assert_eq!(page.prepares(), 1);
    assert!(!page.asks());
    assert_eq!(page.counts(), [0, 0, 1]);
    let sent = page.grants();
    assert_eq!(sent[0]["package"], DRIVE);
    assert!(sent[0].get("container_b64url").is_none());
}

#[test]
fn a_plugin_turns_on_here_without_preparing_when_alfonso_has_not_joined() {
    let mut page = Page::open(CheckOutcome::Approved);
    page.rt
        .update(|s, _| s.data.approval_keys.settings.test_account(false));
    page.saves(&[DRIVE]);
    assert_eq!(page.prepares(), 0);
    assert!(!page.asks());
    assert_eq!(page.counts(), [0, 0, 1]);
    let sent = page.grants();
    assert_eq!(sent[0]["package"], DRIVE);
    assert!(sent[0].get("container_b64url").is_none());
}

#[test]
fn one_plugin_is_confirmed_published_and_granted_with_what_was_signed() {
    let mut page = Page::open(CheckOutcome::Approved);
    page.saves(&[DRIVE]);
    let saved = crate::gate::take_authorized();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].kind, SAVE_KIND);
    assert_eq!(
        serde_json::from_str::<Value>(&saved[0].choice).unwrap(),
        json!([{"method": "plugin_access.grant",
            "params": {"agent_id": page.agent, "package": DRIVE}}]),
        "the press on Save names what it always did"
    );
    assert!(page.asks() && page.says("Confirm this permission?"));
    let name = page.rt.state.agent(&page.agent).unwrap().name.clone();
    assert!(page.says(&format!(
        "{name} may read, and change things after asking you, with plugin-drive."
    )));
    assert!(page.says("Studio and Laptop"));
    assert_eq!(page.counts(), [0, 0, 0]);

    page.press(CONFIRM);
    let pressed = crate::gate::take_authorized();
    assert_eq!(pressed.len(), 1);
    assert_eq!(pressed[0].kind, "permissions.switch_on");
    page.check();
    assert_eq!(
        page.counts(),
        [1, 1, 0],
        "nothing is granted before it's published"
    );
    let sent = page.publishes().remove(0);
    assert_eq!(sent["subject_names"], json!({DRIVE: "plugin-drive"}));
    let containers = sent["containers_b64url"].clone();
    let record = published(&containers)["records"][0]["record_digest"].clone();
    assert!(pressed[0].choice.contains(record.as_str().unwrap()));
    page.publish(Ok(published(&containers)));
    assert!(!page.asks());
    assert_eq!(
        page.grants(),
        [json!({"agent_id": page.agent, "package": DRIVE, "container_b64url": containers[0]})]
    );
    assert_eq!(page.on(DRIVE), (true, false));
    assert!(page_done(&page.rt), "the details say that it's saved");
    assert_eq!(page.counts(), [1, 1, 1]);
}

#[test]
fn two_plugins_are_one_check_one_signature_one_call_and_a_grant_each() {
    let mut page = Page::open(CheckOutcome::Approved);
    page.saves(&[DRIVE, MAPS]);
    assert!(page.says("Confirm 2 permissions?"));
    page.confirm();
    assert_eq!(page.counts(), [1, 1, 2]);
    let sent = page.publishes().remove(0);
    let containers = sent["containers_b64url"].as_array().unwrap().clone();
    assert_eq!(
        sent["subject_names"],
        json!({DRIVE: "plugin-drive", MAPS: "plugin-maps"})
    );
    for (at, (package, grant)) in [DRIVE, MAPS].into_iter().zip(page.grants()).enumerate() {
        assert_eq!(grant["package"], package);
        assert_eq!(grant["container_b64url"], containers[at]);
        let record = &page.service.borrow().prepares[package]["result"]["records"][0];
        let served = alfonso_core::permission_sign::samples::decoded(&record["record_b64url"]);
        assert_eq!(record_in(&grant["container_b64url"]), served);
        assert_eq!(page.on(package), (true, false));
    }
}

#[test]
fn a_plugin_for_this_computer_only_goes_with_the_one_that_is_confirmed_or_not_at_all() {
    let only = recorded("only-this-computer")["reply"].clone();
    let set = |page: &Page| {
        let prepares = &mut page.service.borrow_mut().prepares;
        prepares.insert(MAPS.into(), only.clone());
    };
    // Alone, no dialog comes between Save and the grant.
    let mut page = Page::open(CheckOutcome::Approved);
    set(&page);
    page.saves(&[MAPS]);
    assert!(!page.asks());
    assert_eq!(
        page.grants(),
        [json!({"agent_id": page.agent, "package": MAPS})]
    );
    assert!(page_done(&page.rt));

    let mut page = Page::open(CheckOutcome::Approved);
    set(&page);
    page.saves(&[DRIVE, MAPS, NOTION]);
    assert!(page.asks() && page.says("Confirm this permission?"));
    assert_eq!(page.counts(), [0, 0, 0]);
    page.press(CANCEL);
    assert!(!page.asks());
    assert_eq!(page.counts(), [0, 0, 0], "nothing of the Save went");
    assert!(sent(&page.calls, Op::PluginAccessRevoke).is_empty());
    for (package, on) in [(DRIVE, true), (MAPS, true), (NOTION, false)] {
        assert_eq!(page.on(package), (on, true), "{package} waits as it was");
    }

    page.press(SAVE);
    page.confirm();
    assert_eq!(page.counts(), [1, 1, 2]);
    let packages: Vec<_> = page
        .grants()
        .iter()
        .map(|one| one["package"].clone())
        .collect();
    assert_eq!(packages, [DRIVE, MAPS]);
    assert!(page.grants()[1].get("container_b64url").is_none());
    assert_eq!(sent(&page.calls, Op::PluginAccessRevoke).len(), 1);
    assert!(page_done(&page.rt));
}

#[test]
fn a_declined_check_or_a_refused_call_grants_nothing_and_can_be_pressed_again() {
    let mut page = Page::open(CheckOutcome::CancelledOrDeclined);
    page.saves(&[DRIVE]);
    page.press(CONFIRM);
    page.check();
    assert!(page.says(DECLINED_APPROVAL) && page.asks());
    assert_eq!(page.counts(), [1, 0, 0]);
    page.press(CANCEL);
    assert_eq!(page.on(DRIVE), (true, true));

    let mut page = Page::open(CheckOutcome::Approved);
    page.saves(&[DRIVE]);
    page.press(CONFIRM);
    page.check();
    let unsent = alfonso_core::wire::no_link;
    page.publish(Err(unsent()));
    assert!(page.says(words::NOT_SENT) && page.asks());
    assert_eq!((page.counts(), page.prepares()), ([1, 1, 0], 2));
    page.confirm();
    assert_eq!(page.counts(), [2, 2, 1]);

    // Nobody knows whether it arrived, so nothing else goes.
    let mut page = Page::open(CheckOutcome::Approved);
    page.saves(&[DRIVE]);
    page.press(CONFIRM);
    page.check();
    page.publish(Err(CallError::OutcomeUnknown("lost".into())));
    assert!(page.says(words::UNKNOWN) && !page.asks());
    page.press(CLOSE);
    assert_eq!(page.counts(), [1, 1, 0]);
    assert_eq!(page.on(DRIVE), (true, true));
}

#[test]
fn a_permission_that_isnt_for_this_fonso_and_plugin_alone_is_said_on_the_row() {
    let agent_of = |page: &Page| page.agent.clone();
    let wrong: [fn(&str) -> Value; 3] = [
        |_| permission("agent-another", DRIVE, 12),
        |agent| permission(agent, MAPS, 12),
        |agent| {
            let (agent, one) = (agent.to_owned(), "0c".repeat(16));
            edited(move |payload, card, record| {
                payload["grant_id"] = one.clone().into();
                record["id"] = one.clone().into();
                for rows in [&mut payload["rows"], &mut card["rows"]] {
                    let mut own = rows[0].clone();
                    own["subject"]["id"] = DRIVE.into();
                    rows[0] = own.clone();
                    own["subject"]["id"] = MAPS.into();
                    rows.as_array_mut().unwrap().push(own);
                }
                for row in payload["rows"].as_array_mut().unwrap() {
                    row["holder"]["agent_id"] = agent.clone().into();
                }
            })
        },
    ];
    for answer in wrong {
        let mut page = Page::open(CheckOutcome::Approved);
        let answer = answer(&agent_of(&page));
        let prepares = &page.service;
        prepares.borrow_mut().prepares.insert(DRIVE.into(), answer);
        page.saves(&[DRIVE]);
        assert!(!page.asks());
        assert_eq!(page.counts(), [0, 0, 0]);
        assert!(page.row_says(DRIVE, &Refusal::NotPrepared));
        assert_eq!(page.on(DRIVE), (false, false));
        assert!(!page.has(&plugin_key(DRIVE, super::super::plugin_sign::AGAIN)));
    }
}

#[test]
fn a_permission_that_changed_is_shown_again_and_signed_only_after_a_new_press() {
    let mut page = Page::open(CheckOutcome::Approved);
    let changed = refusal("changed");
    let grants = &page.service;
    grants
        .borrow_mut()
        .grants
        .insert(DRIVE.into(), vec![changed.clone()]);
    page.saves(&[DRIVE, MAPS]);
    page.confirm();
    assert_eq!(page.counts(), [1, 1, 2]);
    assert!(page.asks() && page.says(words::CHANGED_SINCE));
    assert!(page.says("Confirm this permission?"), "Maps is granted");
    assert_eq!(page.prepares(), 3);
    settle(&mut page.rt, 20);
    assert_eq!(page.counts(), [1, 1, 2], "nothing goes on by itself");
    page.confirm();
    assert_eq!(page.counts(), [2, 2, 3]);
    assert_eq!(page.on(DRIVE), (true, false));

    // Left there, the plugin waits for Save as it was drafted.
    let mut page = Page::open(CheckOutcome::Approved);
    let grants = &page.service;
    grants
        .borrow_mut()
        .grants
        .insert(DRIVE.into(), vec![changed]);
    page.saves(&[DRIVE]);
    page.confirm();
    page.press(CANCEL);
    assert_eq!(page.counts(), [1, 1, 1]);
    assert_eq!(page.on(DRIVE), (true, true));
}

#[test]
fn waiting_controls_ability_plugin_retry() {
    use crate::test_support::waiting::observe;

    let mut page = Page::open(CheckOutcome::Approved);
    page.service.borrow_mut().grants.insert(
        DRIVE.into(),
        vec![refusal("signer-unknown"), refusal("signer-unknown")],
    );
    page.saves(&[DRIVE]);
    page.confirm();
    assert!(page.row_says(DRIVE, &Refusal::NotYet));
    let key = plugin_key(DRIVE, super::super::plugin_sign::AGAIN);
    reveal(&mut page.rt, &key);
    let release = hold_configuration(&mut page.rt, Op::PluginAccessGrant);
    page.rt.update(|s, tx| {
        s.gate_clock += 1.;
        crate::ui::focus(tx, &key);
    });
    settle(&mut page.rt, 3);
    let seen = observe(
        &mut page.rt,
        &key,
        |rt| {
            rt.state
                .data
                .agent_dialogs
                .held_configuration_replies
                .as_ref()
                .is_some_and(|(_, answers)| !answers.is_empty())
        },
        release,
        |rt| {
            element(rt, |e| {
                e.key.as_deref() == Some(key.as_str()) && !e.disabled
            })
            .is_some()
        },
    );
    let refused = plugin_key(DRIVE, "refused");
    let moved = seen.while_waiting_at(&[&key, &refused]);
    assert!(moved.is_empty(), "{moved:?}");
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    let grants = page.grants();
    assert_eq!(grants.len(), 2);
    assert_eq!(grants[0], grants[1]);
    assert_eq!((page.counts(), page.prepares()), ([1, 1, 2], 1));
}

#[test]
fn a_permission_that_cant_be_taken_yet_goes_again_as_it_is_without_a_check() {
    let mut page = Page::open(CheckOutcome::Approved);
    let later = refusal("signer-unknown");
    let grants = &page.service;
    grants
        .borrow_mut()
        .grants
        .insert(DRIVE.into(), vec![later.clone(), later]);
    page.saves(&[DRIVE]);
    page.confirm();
    assert!(page.row_says(DRIVE, &Refusal::NotYet));
    assert_eq!(page.on(DRIVE), (false, false));
    let again = plugin_key(DRIVE, super::super::plugin_sign::AGAIN);
    crate::gate::take_authorized();
    page.press(&again);
    assert!(page.row_says(DRIVE, &Refusal::NotYet), "still not");
    let pressed = crate::gate::take_authorized();
    assert_eq!(pressed.len(), 1);
    assert_eq!(pressed[0].kind, "plugin_access.grant");
    // From the keyboard, too.
    let key = again.clone();
    page.rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(&mut page.rt, 2);
    page.rt.key(rune::KeyEvent::from(Key::Enter));
    settle(&mut page.rt, 4);
    assert_eq!(page.on(DRIVE), (true, false));
    assert!(!page.has(&again));
    let grants = page.grants();
    assert_eq!(grants.len(), 3);
    assert!(grants.iter().all(|grant| *grant == grants[0]));
    assert_eq!((page.counts(), page.prepares()), ([1, 1, 3], 1));
}

#[test]
fn a_lost_answer_is_settled_by_the_list_or_by_the_same_permission_again() {
    for shared in [true, false] {
        let mut page = Page::open(CheckOutcome::Approved);
        {
            let mut service = page.service.borrow_mut();
            service.grants.insert(DRIVE.into(), vec![Err(())]);
        }
        page.saves(&[DRIVE]);
        if shared {
            page.service.borrow_mut().shared.push(DRIVE.into());
        }
        let lists = sent(&page.calls, Op::PluginAccessList).len();
        page.confirm();
        settle(&mut page.rt, 10);
        assert_eq!(sent(&page.calls, Op::PluginAccessList).len(), lists + 1);
        assert_eq!(page.counts(), [1, 1, 1], "nothing goes again by itself");
        let again = plugin_key(DRIVE, super::super::plugin_sign::AGAIN);
        assert_eq!(page.on(DRIVE), (shared, false));
        assert_eq!(page.has(&again), !shared);
        if !shared {
            page.press(&again);
            let grants = page.grants();
            assert_eq!(grants.len(), 2);
            assert_eq!(grants[0], grants[1]);
            assert_eq!(page.on(DRIVE), (true, false));
        }
    }
}

/// Closed while the records are on their way, the dialog takes nothing back:
/// the Save goes on once Approvals has them.
#[test]
fn a_dialog_closed_while_it_sends_lets_the_save_go_on() {
    let mut page = Page::open(CheckOutcome::Approved);
    page.saves(&[DRIVE]);
    page.press(CONFIRM);
    page.check();
    assert!(page.says(words::SENDING));
    page.press(CLOSE);
    assert_eq!(page.counts(), [1, 1, 0]);
    let containers = page.publishes().remove(0)["containers_b64url"].clone();
    page.publish(Ok(published(&containers)));
    assert_eq!(page.counts(), [1, 1, 1]);
    assert_eq!(page.on(DRIVE), (true, false));

    // Closed while the person is asked, nothing is signed or sent.
    let mut page = Page::open(CheckOutcome::Approved);
    page.saves(&[DRIVE]);
    page.press(CONFIRM);
    page.press(CANCEL);
    page.check();
    assert_eq!(page.counts(), [0, 0, 0]);
    assert_eq!(page.on(DRIVE), (true, true));
    assert!(!page.has(TRY_AGAIN));
}

const SIGN: &str = "approver.tap_sign";

/// The answer for `package` that says how it may be signed.
fn signing(agent: &str, package: &str, id: u8, word: &str) -> Value {
    let mut reply = permission(agent, package, id);
    reply["result"]["records"][0]["signing"] = json!(word);
    reply
}

/// A computer whose second key counts, with an everyday permission for Drive
/// and one for Maps.
struct WithKey {
    page: Page,
    services: Arc<Services>,
}

impl WithKey {
    fn open() -> Self {
        let mut page = Page::open(CheckOutcome::Approved);
        let first = page.rt.state.lasting_key(None).expect("the approval key");
        let first = hex::encode(first.approval_key().fingerprint());
        let services = Services::new(first, EPOCH);
        services.set_up();
        let own = services.clone();
        page.rt.update(move |s, _| s.test_second_key(&own));
        settle(&mut page.rt, 3);
        services.asked();
        let mut with = Self { page, services };
        with.says(DRIVE, "tap");
        with.says(MAPS, "tap");
        with
    }

    /// From now on Service Connections says `word` of signing for `package`.
    fn says(&mut self, package: &str, word: &str) {
        let id = if package == DRIVE { 10 } else { 11 };
        let reply = signing(&self.page.agent, package, id, word);
        let mut service = self.page.service.borrow_mut();
        service.prepares.insert(package.to_owned(), reply);
    }

    /// The main button's own words, and whether it asks for the check.
    fn button(&self) -> (String, bool) {
        let drawn = element(&self.page.rt, |e| e.key.as_deref() == Some(CONFIRM));
        let spoken = drawn.expect("the main button").label.unwrap_or_default();
        let check = computer_check::badge_spoken(computer_check::badge());
        match spoken.strip_suffix(&format!(", {check}")) {
            Some(words) => (words.to_owned(), true),
            None => (spoken, false),
        }
    }

    fn turns_on(&self) -> bool {
        self.button() == (words::TURN_ON.to_owned(), false)
    }

    fn confirms(&self) -> bool {
        self.button() == ("Confirm".to_owned(), true)
    }

    /// Whose signature is on the permission in `container`.
    fn is_by_second_key(&self, container: &Value) -> bool {
        let container: Value = serde_json::from_slice(&decoded(container)).unwrap();
        container["signer"]["fingerprint"] == self.services.fingerprint()
    }

    fn operations(&self) -> Vec<&'static str> {
        let passed = crate::gate::take_authorized();
        passed.into_iter().map(|one| one.kind).collect()
    }

    fn publish(&mut self) {
        let containers = self.page.publishes().last().unwrap()["containers_b64url"].clone();
        self.page.publish(Ok(published(&containers)));
    }
}

#[test]
fn one_everyday_plugin_is_turned_on_by_the_press_and_nobody_is_asked() {
    let mut with = WithKey::open();
    with.page.saves(&[DRIVE]);
    with.operations();
    assert!(with.page.says("Confirm this permission?"));
    assert!(with.turns_on());
    let badge = computer_check::badge();
    assert!(!with.page.says(badge), "nothing in it speaks of a check");
    assert_eq!(with.services.asked(), [""; 0]);

    with.page.press(CONFIRM);
    assert_eq!(with.operations(), ["permissions.switch_on"]);
    assert!(with.page.says(words::SENDING) && !with.page.says(words::WAITING));
    with.page.check();
    assert_eq!(with.services.asked(), [SIGN]);
    assert_eq!(with.page.counts(), [0, 1, 0]);
    let containers = with.page.publishes().remove(0)["containers_b64url"].clone();
    assert_eq!(containers.as_array().unwrap().len(), 1);
    assert!(with.is_by_second_key(&containers[0]));
    with.publish();
    let agent = with.page.agent.clone();
    assert_eq!(
        with.page.grants(),
        [json!({"agent_id": agent, "package": DRIVE, "container_b64url": containers[0]})]
    );
    assert_eq!(with.page.on(DRIVE), (true, false));
    assert_eq!(with.page.counts(), [0, 1, 1], "nobody was asked");
}

/// The second key signs one permission, so two are confirmed with the check,
/// and so is one that Service Connections wants it for.
#[test]
fn two_plugins_or_one_that_needs_it_are_confirmed_with_the_check() {
    let mut with = WithKey::open();
    with.page.saves(&[DRIVE, MAPS]);
    assert!(with.page.says("Confirm 2 permissions?") && with.confirms());
    with.page.confirm();
    assert_eq!(with.page.counts(), [1, 1, 2]);
    for grant in with.page.grants() {
        assert!(!with.is_by_second_key(&grant["container_b64url"]));
    }
    assert_eq!(with.services.asked(), [""; 0]);

    let mut with = WithKey::open();
    with.says(DRIVE, "check");
    with.page.saves(&[DRIVE]);
    assert!(with.confirms());
    with.page.confirm();
    assert_eq!(with.page.counts(), [1, 1, 1]);
    assert_eq!(with.services.asked(), [""; 0]);
}

/// The setting on this computer became stricter after the question was
/// prepared. Whatever Service Connections says then, the dialog asks for the
/// check, and nothing goes on without another press.
#[test]
fn after_a_stricter_setting_the_dialog_prepares_again_and_asks_for_the_check() {
    for word in ["check", "tap"] {
        let mut with = WithKey::open();
        let changed = vec![refusal("needs-check")];
        let grants = &with.page.service;
        grants.borrow_mut().grants.insert(DRIVE.into(), changed);
        with.page.saves(&[DRIVE]);
        assert!(with.turns_on());
        with.says(DRIVE, word);
        with.page.press(CONFIRM);
        with.page.check();
        with.publish();
        assert_eq!(with.services.asked(), [SIGN]);
        assert_eq!(with.page.counts(), [0, 1, 1]);
        assert_eq!(with.page.prepares(), 2);
        assert!(with.page.asks() && with.page.says(words::CHANGED_SINCE));
        assert!(with.confirms(), "{word}");
        settle(&mut with.page.rt, 20);
        with.page.check();
        assert_eq!(with.page.counts(), [0, 1, 1], "nothing goes on by itself");
        with.page.confirm();
        assert_eq!(with.page.counts(), [1, 2, 2]);
        assert_eq!(with.services.asked(), [""; 0]);
        let last = with.page.grants().remove(1);
        assert!(!with.is_by_second_key(&last["container_b64url"]));
        assert_eq!(with.page.on(DRIVE), (true, false));
    }
}

/// The vault and Approvals have the last word on whether the press was enough.
#[test]
fn a_press_that_wasnt_enough_is_made_again_with_the_check() {
    let mut with = WithKey::open();
    with.services.refuses(SIGN, "not_everyday");
    with.page.saves(&[DRIVE]);
    with.page.press(CONFIRM);
    with.page.check();
    assert_eq!(with.page.counts(), [0, 0, 0], "nothing was sent");
    assert!(with.page.says(CHECK_NOW) && with.confirms());
    let own = with.services.clone();
    with.page.rt.update(move |s, _| s.test_second_key(&own));
    settle(&mut with.page.rt, 3);
    assert!(with.confirms(), "also once the key is known again");
    with.page.confirm();
    assert_eq!(with.page.counts(), [1, 1, 1]);

    let mut with = WithKey::open();
    with.page.saves(&[DRIVE]);
    with.page.press(CONFIRM);
    with.page.check();
    let refused = subc_protocol::ErrorBody::new("elicitation_invalid_request", "refused");
    with.page.publish(Err(CallError::Module(refused)));
    assert!(with.page.says(CHECK_NOW) && with.confirms());
    with.page.confirm();
    assert_eq!(with.page.counts(), [1, 2, 1]);
}

/// What changes after the button was drawn takes the press with it: the Save
/// that waited, the connection and the key.
#[test]
fn a_press_on_what_changed_meanwhile_signs_nothing() {
    type Change = fn(&mut App);
    let changes: [(&str, Change); 3] = [
        ("the form", |s| {
            let window = s.windows.first_id();
            let page = super::super::pages(s, window).next();
            let opening = page.expect("the page under the dialog").opening.clone();
            let page = super::super::opening_mut(s, window, &opening).unwrap();
            page.signing = None;
        }),
        ("the link", |s| {
            s.data.sign_ins_transport_epoch = Some(EPOCH + 1)
        }),
        ("the key", |s| {
            s.data.approval_keys.second.rules.check_again()
        }),
    ];
    for (what, change) in changes {
        // The finger goes down on what is drawn, and it changes before it
        // comes up.
        let mut with = WithKey::open();
        with.page.saves(&[DRIVE]);
        assert!(with.turns_on());
        let rt = &mut with.page.rt;
        let button = element(rt, |e| e.key.as_deref() == Some(CONFIRM)).unwrap();
        let [x, y, w, h] = button.rect;
        let at = (x + w / 2., y + h / 2.);
        rt.update(|s, _| s.windows.first_mut().presses = Default::default());
        rt.pointer_move(at.0, at.1);
        rt.pointer_down(at.0, at.1);
        rt.state.data.approval_keys.changed();
        change(&mut rt.state);
        rt.pointer_up(at.0, at.1);
        settle(rt, 4);
        with.page.check();
        assert_eq!(with.services.asked(), [""; 0], "{what}");
        assert_eq!(with.page.counts(), [0, 0, 0], "{what}");

        // It changes while the vault signs.
        let mut with = WithKey::open();
        with.page.saves(&[DRIVE]);
        with.page.press(CONFIRM);
        change(&mut with.page.rt.state);
        with.page.check();
        assert_eq!(with.page.counts(), [0, 0, 0], "{what}: nothing is sent");
    }
}

/// Return turns the plugin on when it is pressed anew. The repeats of a key
/// that is held down turn nothing on.
#[test]
fn a_repeating_key_turns_nothing_on() {
    let mut with = WithKey::open();
    with.page.saves(&[DRIVE]);
    let press = |page: &mut Page, repeat: bool| {
        page.rt.update(|s, tx| {
            s.windows.first_mut().presses = Default::default();
            crate::ui::focus(tx, CONFIRM.to_owned());
        });
        settle(&mut page.rt, 2);
        let mods = rune::Mods::default();
        page.rt.physical_key_input(
            rune::PhysicalInput::Key {
                key: rune::PhysicalKeyCode::Enter,
                mods,
                text: None,
                consumed_mods: mods,
                pressed: true,
                repeat,
            },
            rune::KeyEvent::from(Key::Enter),
            None,
        );
        settle(&mut page.rt, 4);
        page.check();
    };
    press(&mut with.page, true);
    assert_eq!(with.services.asked(), [""; 0]);
    assert_eq!(with.page.counts(), [0, 0, 0]);
    press(&mut with.page, false);
    assert_eq!(with.services.asked(), [SIGN]);
    assert_eq!(with.page.counts(), [0, 1, 0]);
}
