//! An "Allow" signed once for all of the person's computers, in a window: from
//! the form's question to the calls that follow one press on Add. The key is
//! one in memory, and Service Connections and Approvals are what each test
//! answers, so what a real check or a real service would do isn't shown here.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_approval_key::CheckOutcome;
use alfonso_core::panes::connection_rules::all_computers::{
    self as words, CHANGED, EVERYWHERE, HERE_ONLY, NOT_YET, TRY_AGAIN, UNANSWERED,
};
use alfonso_core::permission_sign::samples::published;
use alfonso_core::permission_sign::samples::rules::{
    self as samples, NOW, answer_for, as_received,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::connections::decode_overview;
use alfonso_core::wire::health::ModuleNames;
use rune::{PhysicalInput, PhysicalKeyCode};

use super::*;
use crate::panes::device_approvals::calls::{Calls as Computer, land_op, requests};

const PLUGIN: &str = "@example/plugin-test";
const EPOCH: u64 = 7;
const BLOCK: &str = "connection-add-computers";
/// What `rules.prepare` answers.
#[derive(Clone)]
enum Says {
    /// The recorded permission, for the Fonso and the tool that were asked
    /// about.
    Permission,
    Reply(Value),
    /// No answer comes.
    Nothing,
}

struct Service {
    says: Says,
    /// What `rules.add` answers in turn; then it takes the rule. None is an
    /// answer that got lost.
    adds: Vec<Option<Value>>,
}

thread_local! {
    static SERVICE: RefCell<Service> = const {
        RefCell::new(Service { says: Says::Permission, adds: Vec::new() })
    };
}

fn served(request: &alfonso_core::wire::Request) -> Option<Result<Vec<u8>, CallError>> {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    let (method, params) = (body["method"].as_str().unwrap(), &body["params"]);
    if !matches!(method, "rules.prepare" | "rules.add") {
        return answer(request);
    }
    PLEXUS.with_borrow_mut(|plexus| plexus.asked.push((method.to_owned(), params.clone())));
    SERVICE.with_borrow_mut(|service| {
        if method == "rules.prepare" {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            return match &service.says {
                Says::Permission => {
                    let (agent, tool) =
                        (text(&params["holder"]["agent_id"]), text(&params["action"]));
                    let id = "0c".repeat(16);
                    let reply = answer_for(&agent, &tool, PLUGIN, "Test Mail", &id);
                    Some(as_received(&reply))
                }
                Says::Reply(reply) => Some(as_received(reply)),
                Says::Nothing => None,
            };
        }
        if service.adds.is_empty() {
            return Some(samples::reply("add-tool"));
        }
        Some(match service.adds.remove(0) {
            Some(reply) => as_received(&reply),
            None => Err(CallError::OutcomeUnknown("lost".into())),
        })
    })
}

/// The modules of this computer, with Service Connections among them, which
/// lists the question only when `prepares`.
fn modules(prepares: bool, version: Option<&str>) -> ModuleNames {
    let mut operations = vec![json!({"name": "rules.add", "kind": "mutate"})];
    if prepares {
        operations.push(json!({"name": "rules.prepare", "kind": "query"}));
    }
    let catalog = json!({"generation": 1, "modules": [{
        "module_id": "plexus", "module_version": version, "control_ops": [],
        "roles": [{
            "role": "management_surface", "operations": operations,
            "config_schema": {}, "observability": [], "identity_scope": [],
        }],
    }]});
    ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap())
}

struct Page {
    rt: Runtime<App>,
    checks: Arc<AtomicUsize>,
}

struct Setup {
    joined: bool,
    prepares: bool,
    version: Option<&'static str>,
    /// Whether this desktop's approval key is registered on this computer.
    key: bool,
    outcome: CheckOutcome,
    says: Says,
    adds: Vec<Option<Value>>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            joined: true,
            prepares: true,
            version: None,
            key: true,
            outcome: CheckOutcome::Approved,
            says: Says::Permission,
            adds: Vec::new(),
        }
    }
}

impl Page {
    /// The dialog with Add a rule open: the first Fonso may use Inspect, a
    /// tool that names no target.
    fn open(setup: Setup) -> Self {
        let checks = Arc::new(AtomicUsize::new(0));
        SERVICE.with_borrow_mut(|service| {
            *service = Service {
                says: setup.says,
                adds: setup.adds,
            };
        });
        let mut rt = window("policies_set", "rules_add", Vec::new());
        let asked = checks.clone();
        rt.update(move |s, _| {
            s.model.now = NOW;
            s.test_clock = Some(Rc::new(Cell::new(NOW)));
            s.model.source = alfonso_core::model::Source::Live;
            s.data.sign_ins_transport_epoch = Some(EPOCH);
            s.test_page_key(EPOCH, setup.outcome, setup.key, asked);
            s.data.approval_keys.settings.test_account(setup.joined);
            s.computer_calls = Some(Computer::default());
            s.data
                .apply_module_names(modules(setup.prepares, setup.version));
            let mut overview: Value = serde_json::from_str(include_str!(
                "../../../../fixtures/connections-app-v1.4/overview.json"
            ))
            .unwrap();
            overview["connections"][0]["connection_id"] = json!(CONNECTION);
            overview["connections"][0]["plugin"] = json!(PLUGIN);
            let overview = decode_overview(&serde_json::to_vec(&overview).unwrap()).unwrap();
            s.data.connections.overview = Some(overview);
            s.data.connection_rules.calls = Some(Arc::new(served));
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        press(&mut rt, ADD_RULE);
        press(&mut rt, WHO);
        press(&mut rt, "picker-row-1");
        press(&mut rt, WHAT);
        press(&mut rt, "menu-item-0");
        wait(&mut rt, "Inspect is picked", |rt| {
            state(rt)
                .and_then(|state| state.form())
                .is_some_and(|form| form.what == "inspect" && form.who.is_some())
        });
        let _ = crate::gate::take_authorized();
        Self { rt, checks }
    }

    fn says(&self, words: &str) -> bool {
        shows(&self.rt, words)
    }

    /// What Add rule says to a screen reader for the chosen Fonso and action.
    fn sentence(&self) -> String {
        let window = self.rt.state.windows.first_id();
        let form = opened(&self.rt.state, window)
            .unwrap()
            .state
            .form()
            .unwrap();
        let Some(rules::Who::Alfonso(agent)) = &form.who else {
            panic!("one Fonso")
        };
        let name = &self.rt.state.agent(agent).unwrap().name;
        format!("{name} may use Inspect.")
    }

    fn waits_for(&mut self, words: &str) {
        wait(&mut self.rt, words, |rt| shows(rt, words));
    }

    /// Runs the window until the answer to the form has come. A press that is held
    /// over an answer counts for nothing, since it may add something else then.
    fn stands_still(&mut self) {
        let stands = |rt: &Runtime<App>| {
            let mut elements = rt.elements().into_iter();
            let add = elements.find(|element| element.key.as_deref() == Some(ADD));
            add.map(|element| element.path)
        };
        let (mut held, mut same) = (stands(&self.rt), 0);
        while same < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.rt.frame(1. / 60.);
            let now = stands(&self.rt);
            same = if now == held { same + 1 } else { 0 };
            held = now;
        }
    }

    fn press(&mut self) {
        // A person presses again after a while, not as a double click.
        (self.rt).update(|s, _| s.windows.first_mut().presses = Default::default());
        press(&mut self.rt, ADD);
        settle(&mut self.rt);
    }

    /// Runs the checks that were asked for. How many there were.
    fn check(&mut self) -> usize {
        let mut count = 0;
        self.rt.update(|s, _| count = s.test_page_signs());
        settle(&mut self.rt);
        count
    }

    fn publishes(&self) -> Vec<Value> {
        let sent = requests(&self.rt).into_iter();
        sent.filter(|(op, _)| *op == Op::FleetRecordPublish)
            .map(|(_, body)| body["params"].clone())
            .collect()
    }

    /// Checks of the person, rules sent and publishing calls so far.
    fn counts(&self) -> [usize; 3] {
        [
            self.checks.load(Ordering::Relaxed),
            asked("rules.add").len(),
            self.publishes().len(),
        ]
    }

    fn form_open(&self) -> bool {
        state(&self.rt).is_some_and(|state| state.form().is_some())
    }

    /// The parameters of the form as it stands, with nothing signed in them.
    fn plain(&self) -> Value {
        let window = self.rt.state.windows.first_id();
        let opened = opened(&self.rt.state, window).unwrap();
        let form = opened.state.form().unwrap();
        let rule = form.rule(opened.state.listed.as_ref(), &opened.to.text);
        rule.unwrap().params(CONNECTION)
    }
}

fn kinds() -> Vec<&'static str> {
    let passed = crate::gate::take_authorized();
    passed.iter().map(|operation| operation.kind).collect()
}

fn refusal(code: &str, retryable: bool) -> Value {
    json!({"code": code, "message": "no", "detail": {"retryable": retryable}})
}

#[test]
fn one_press_is_one_check_one_signed_rule_and_one_publishing_call() {
    let mut page = Page::open(Setup::default());
    let sentence = page.sentence();
    let before = rect_of(&page.rt, ADD).unwrap();
    assert!(!page.says(EVERYWHERE), "nothing is said before an answer");
    page.waits_for(EVERYWHERE);
    assert_eq!(
        super::description(&page.rt, rules::ADD_RULE).as_deref(),
        Some(sentence.as_str())
    );
    assert!(!page.says(&sentence));
    assert_eq!(rect_of(&page.rt, ADD), Some(before), "nothing moved");
    assert_eq!(asked("rules.prepare"), [page.plain()]);

    let plain = page.plain();
    page.press();
    let pressed = crate::gate::take_authorized();
    assert_eq!(pressed.len(), 1);
    assert_eq!(pressed[0].kind, "rules.add_for_all");
    assert!(pressed[0].target.contains(&plain.to_string()));
    assert_eq!(page.counts(), [0, 0, 0], "nothing goes before the check");

    assert_eq!(page.check(), 1);
    assert_eq!(page.counts(), [1, 1, 1]);
    let sent = asked("rules.add").remove(0);
    let container = sent["container_b64url"].clone();
    let mut expected = plain;
    expected["container_b64url"] = container.clone();
    assert_eq!(sent, expected);
    assert_eq!(
        page.publishes(),
        [json!({
            "containers_b64url": [container],
            "subject_names": {PLUGIN: "Test Mail"},
        })]
    );
    let record = published(&json!([container]))["records"][0]["record_digest"].clone();
    assert!(pressed[0].choice.contains(record.as_str().unwrap()));
    assert!(!page.form_open(), "back to the rules");
    assert_eq!(asked("policies.list").len(), 2, "which are read again");

    // Whatever becomes of the publishing, the rule stands and nothing goes
    // again.
    land_op(
        &mut page.rt,
        Op::FleetRecordPublish,
        Err(CallError::OutcomeUnknown("lost".into())),
    );
    settle(&mut page.rt);
    assert!(!page.form_open());
    assert_eq!(page.counts(), [1, 1, 1]);
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_double_click_or_a_held_return_gives_no_second() {
    let mut page = Page::open(Setup::default());
    page.waits_for(EVERYWHERE);
    let held = |rt: &mut Runtime<App>, repeat: bool| {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Enter,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed: true,
                repeat,
            },
            KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            },
            None,
        );
        rt.frame(0.);
    };
    page.rt.update(|_, tx| tx.focus(ADD, false));
    page.rt.frame(0.);
    held(&mut page.rt, true);
    assert_eq!(kinds(), Vec::<&str>::new(), "a repeat alone is no press");
    let button = rect_of(&page.rt, ADD).unwrap();
    click(&mut page.rt, button);
    click(&mut page.rt, button);
    held(&mut page.rt, true);
    held(&mut page.rt, false);
    settle(&mut page.rt);
    assert_eq!(kinds(), ["rules.add_for_all"]);
    assert_eq!(page.check(), 1);
    assert_eq!(page.counts(), [1, 1, 1]);
}

#[test]
fn a_form_that_changed_since_the_answer_signs_nothing() {
    let mut page = Page::open(Setup::default());
    page.waits_for(EVERYWHERE);
    // In one step, before the block is drawn for the form as it is now.
    page.rt.update(|s, tx| {
        super::super::change_form(s, tx.window_key(), |form| form.what = "*".into());
        super::super::press_add(s, tx);
    });
    settle(&mut page.rt);
    assert_eq!(page.check(), 0);
    assert_eq!(page.counts(), [0, 0, 0]);
    assert!(kinds().is_empty());
    assert!(!page.says(EVERYWHERE), "the answer went with the change");

    // The form changes while the person is asked.
    let mut page = Page::open(Setup::default());
    page.waits_for(EVERYWHERE);
    page.press();
    (page.rt).update(|s, tx| {
        super::super::change_form(s, tx.window_key(), |form| form.what = "*".into());
    });
    settle(&mut page.rt);
    assert_eq!(page.check(), 1, "the job is there and stops by itself");
    assert_eq!(page.counts(), [0, 0, 0], "nobody is asked, nothing goes");
    assert!(state(&page.rt).unwrap().adding().is_none(), "Add is back");
}

#[test]
fn try_again_sends_the_very_same_without_another_check() {
    let later = Some(refusal("signer_unknown", true));
    for (first, says) in [(None, UNANSWERED), (later, NOT_YET)] {
        let mut page = Page::open(Setup {
            adds: vec![first],
            ..Setup::default()
        });
        page.waits_for(EVERYWHERE);
        page.press();
        page.check();
        assert!(page.says(says) && page.says(TRY_AGAIN), "{says}");
        assert_eq!(
            super::description(&page.rt, TRY_AGAIN),
            Some(page.sentence())
        );
        assert_eq!(page.counts(), [1, 1, 0], "nothing to publish yet");
        settle(&mut page.rt);
        assert_eq!(page.counts(), [1, 1, 0], "nothing goes by itself");
        assert_eq!(kinds(), ["rules.add_for_all"]);

        page.press();
        assert_eq!(page.check(), 0, "nothing is signed again");
        assert_eq!(page.counts(), [1, 2, 1]);
        let sent = asked("rules.add");
        assert_eq!(sent[0], sent[1]);
        let pressed = crate::gate::take_authorized();
        assert_eq!(pressed.len(), 1);
        assert_eq!(pressed[0].kind, "rules.add");
        assert_eq!(pressed[0].choice, sent[1].to_string());
        assert_eq!(
            page.publishes()[0]["containers_b64url"],
            json!([sent[0]["container_b64url"]])
        );
        assert!(!page.form_open());
        assert_eq!(asked("rules.prepare").len(), 1);
    }
}

#[test]
fn a_changed_form_drops_what_could_go_again() {
    let mut page = Page::open(Setup {
        adds: vec![None],
        ..Setup::default()
    });
    page.waits_for(EVERYWHERE);
    page.press();
    page.check();
    assert!(page.says(TRY_AGAIN));
    (page.rt).update(super::super::toggle_domain);
    settle(&mut page.rt);
    assert!(page.says(TRY_AGAIN), "the same rule");
    (page.rt).update(|s, tx| super::super::pick_effect(s, 1, tx));
    settle(&mut page.rt);
    assert!(!page.says(TRY_AGAIN));
    page.press();
    let sent = asked("rules.add");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["effect"], "deny");
    assert!(sent[1].get("container_b64url").is_none());
}

#[test]
fn what_doesnt_count_any_more_is_asked_and_pressed_again() {
    let changed = samples::recorded("add-grant-changed")["reply"].clone();
    let mut page = Page::open(Setup {
        adds: vec![Some(changed)],
        ..Setup::default()
    });
    let sentence = page.sentence();
    page.waits_for(EVERYWHERE);
    page.press();
    page.check();
    page.waits_for(CHANGED);
    wait(&mut page.rt, "the form was prepared again", |_| {
        asked("rules.prepare").len() == 2
    });
    assert_eq!(
        super::description(&page.rt, rules::ADD_RULE).as_deref(),
        Some(sentence.as_str())
    );
    assert_eq!(asked("rules.prepare").len(), 2);
    assert_eq!(page.counts(), [1, 1, 0]);
    assert_eq!(page.check(), 0, "it waits for a press");
    page.press();
    page.check();
    assert_eq!(page.counts(), [2, 2, 1]);
    assert_eq!(kinds(), ["rules.add_for_all"; 2]);
}

#[test]
fn a_refusal_or_a_declined_check_says_what_it_says_today() {
    let stopped = samples::recorded("add-stopped-by-deny")["reply"].clone();
    let refused = rules::add_line(&Err(super::super::Refusal::StoppedByDeny), None, "");
    let Some(rules::AddLine::Danger(refused)) = refused else {
        panic!("a red line")
    };
    let mut page = Page::open(Setup {
        adds: vec![Some(stopped.clone())],
        ..Setup::default()
    });
    page.waits_for(EVERYWHERE);
    page.press();
    page.check();
    assert!(page.says(&refused) && page.form_open());
    assert_eq!(page.counts(), [1, 1, 0]);

    // The same, before any press.
    let mut page = Page::open(Setup {
        says: Says::Reply(stopped),
        ..Setup::default()
    });
    page.waits_for(&refused);
    assert_eq!(page.counts(), [0, 0, 0]);

    let mut page = Page::open(Setup {
        outcome: CheckOutcome::CancelledOrDeclined,
        ..Setup::default()
    });
    page.waits_for(EVERYWHERE);
    page.press();
    page.check();
    let declined = alfonso_core::panes::computer_check::DID_NOT_COMPLETE;
    assert!(page.says(&format!("Not added. {declined}.")));
    assert!(page.says(EVERYWHERE), "it can be pressed again");
    assert_eq!(page.counts(), [1, 0, 0]);
}

/// Where nothing can be signed, or no answer is there yet, the press sends the
/// rule with nothing signed in it, and Service Connections asks for the check.
#[test]
fn without_something_to_sign_the_rule_goes_as_today() {
    let stays = samples::recorded("prepare-stays-here")["reply"].clone();
    let until = samples::recorded("prepare-stays-here-until")["reply"].clone();
    let from = until["result"]["from_ms"].as_i64();
    let only = samples::recorded("prepare-only-this-computer")["reply"].clone();
    let other = answer_for(
        "agent-another",
        "inspect",
        PLUGIN,
        "Test Mail",
        &"0c".repeat(16),
    );
    let of = |says: Says| Setup {
        says,
        ..Setup::default()
    };
    for (at, (setup, says)) in [
        (of(Says::Reply(stays)), Some(None)),
        (of(Says::Reply(until)), Some(from)),
        (of(Says::Reply(only)), None),
        (of(Says::Reply(refusal("unknown_method", false))), None),
        (of(Says::Reply(other)), None),
        (of(Says::Nothing), None),
    ]
    .into_iter()
    .enumerate()
    {
        let mut page = Page::open(setup);
        wait(&mut page.rt, "the form is asked about", |_| {
            asked("rules.prepare").len() == 1
        });
        page.stands_still();
        let zone = page.rt.state.zone();
        let block = says.map(|from| words::here_only(from, NOW, zone));
        assert_eq!(page.says(HERE_ONLY), block.as_deref() == Some(HERE_ONLY));
        assert!(block.is_none_or(|words| page.says(&words)));
        assert!(!page.says(EVERYWHERE));
        let plain = page.plain();
        page.press();
        assert_eq!(kinds(), ["rules.add"], "case {at}");
        assert_eq!(page.check(), 0);
        assert_eq!(asked("rules.add"), [plain]);
        assert_eq!(page.counts(), [0, 1, 0]);
    }

    // Pressed before the form was even asked about.
    let mut page = Page::open(Setup::default());
    let plain = page.plain();
    assert!(asked("rules.prepare").is_empty());
    press(&mut page.rt, ADD);
    settle(&mut page.rt);
    assert_eq!(asked("rules.add"), [plain]);
    assert_eq!(page.counts(), [0, 1, 0]);
}

#[test]
fn set_up_for_a_prepared_rule_does_not_add_it() {
    use alfonso_core::panes::approval_key::SET_UP_APPROVALS;

    let mut page = Page::open(Setup {
        key: false,
        ..Setup::default()
    });
    let before = rect_of(&page.rt, super::super::SURFACE);
    page.waits_for(SET_UP_APPROVALS);
    assert_eq!(rect_of(&page.rt, super::super::SURFACE), before);
    assert!(page.says(rules::APPROVALS_NOT_SET_UP));
    assert!(rect_of(&page.rt, ADD).is_none());
    press(&mut page.rt, super::super::SET_UP);
    settle(&mut page.rt);
    assert_eq!(kinds(), ["approval_key.local_setup"]);
    assert_eq!(page.counts(), [0, 0, 0]);
    assert!(page.form_open());
}

#[test]
fn older_service_connections_keeps_the_plain_allow_form() {
    let asks = |page: &mut Page| {
        for _ in 0..90 {
            page.rt.frame(1. / 60.);
        }
        asked("rules.prepare").len()
    };
    let mut older = Page::open(Setup {
        prepares: false,
        ..Setup::default()
    });
    assert_eq!(asks(&mut older), 0);
    assert!(rect_of(&older.rt, BLOCK).is_none());
    let plain = older.plain();
    older.press();
    assert_eq!(kinds(), ["rules.add"]);
    assert_eq!(asked("rules.add"), [plain]);
    assert_eq!(older.check(), 0);
    drop(older);

    let mut deny = Page::open(Setup::default());
    (deny.rt).update(|s, tx| super::super::pick_effect(s, 1, tx));
    assert_eq!(asks(&mut deny), 0);
    assert!(
        !deny.says(EVERYWHERE),
        "the reserved line is empty for a denial"
    );
}

#[test]
fn a_rule_is_added_here_without_preparing_when_alfonso_has_not_joined() {
    let mut page = Page::open(Setup {
        joined: false,
        ..Setup::default()
    });
    page.stands_still();
    let plain = page.plain();
    assert!(rect_of(&page.rt, BLOCK).is_none());
    page.press();
    assert_eq!(page.counts(), [0, 1, 0]);
    assert_eq!(kinds(), ["rules.add"]);
    assert_eq!(asked("rules.add"), [plain]);
}

#[test]
fn a_service_that_can_prepare_reserves_one_line_regardless_of_reported_version() {
    for version in [Some("0.1.20"), Some("0.1.21"), None] {
        let mut page = Page::open(Setup {
            version,
            says: Says::Reply(samples::recorded("prepare-only-this-computer")["reply"].clone()),
            ..Setup::default()
        });
        wait(&mut page.rt, "the form is asked about", |_| {
            asked("rules.prepare").len() == 1
        });
        page.stands_still();
        assert!(rect_of(&page.rt, BLOCK).is_some(), "{version:?}");
        assert!(!page.says(EVERYWHERE));
    }

    // A reply with a valid record still decides what the press can sign.
    let mut backport = Page::open(Setup {
        version: Some("0.1.20"),
        ..Setup::default()
    });
    wait(&mut backport.rt, "the shared rule is drawn", |rt| {
        shows(rt, EVERYWHERE)
    });
    let before = rect_of(&backport.rt, super::super::SURFACE);
    backport
        .rt
        .update(|s, tx| super::super::pick_effect(s, 1, tx));
    backport.rt.frame(0.);
    assert_eq!(rect_of(&backport.rt, super::super::SURFACE), before);
    backport
        .rt
        .update(|s, tx| super::super::pick_effect(s, 0, tx));
    backport.waits_for(EVERYWHERE);
    backport.press();
    assert_eq!(kinds(), ["rules.add_for_all"]);
}
