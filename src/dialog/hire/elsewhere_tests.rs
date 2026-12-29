//! The Computer row driven through a window with paired computers that
//! answer over links of their own: which computer a form starts on, where
//! each read and the one hire go, and what a lost connection leaves.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::panes::hire::computers::{At, NEEDED};
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::conn::{PairedError, PairedFailure, PairedLink};
use alfonso_core::wire::{Link, Op};
use rune::{KeyEvent, Runtime};
use serde_json::{Value, json};

use super::elsewhere::COMPUTER;
use super::scenes::sample;
use super::tests::shown_avatar;
use super::*;
use crate::screen_tests::{click, rect_of, settle, window_starting};
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;
use crate::state::FIRST;

const PURPOSE: &str = "Triage new GitHub issues for this project.";
const REEF: &str = "project-reef";
const HERE_BOX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// The server: its pairing's fingerprint and its machine id.
const UBUNTU: (&str, &str) = ("ubuntu-fingerprint", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
const OTHER: (&str, &str) = ("other-fingerprint", "cccccccccccccccccccccccccccccccc");

type Paired<'a> = ((&'a str, &'a str), &'a str, Option<&'a Arc<Recorder>>);

/// A list of projects holding reef with `folders`, each approved. Reef is in
/// a workspace: a hire into a project in none asks for one first, and stays
/// on this computer.
fn listing(folders: &[&str]) -> Value {
    let records: Vec<Value> = folders
        .iter()
        .map(|root| json!({"root": root, "approval": {"state": "approved"}}))
        .collect();
    json!({"result": {"workspaces": [], "projects": [{
        "projectId": REEF, "name": "reef", "workspaceId": "wk-coast", "roots": folders,
        "rootRecords": records,
    }]}})
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn models() -> Value {
    json!({"result": {"catalog_version": "1", "runner_module": "thalamus-harness", "models": [
        {"provider": "anthropic", "model": "claude-opus-4-7",
         "variants": ["high"], "service_tiers": ["standard", "fast"]},
    ]}})
}

/// A paired computer with reef in `folders`, which answers as recorded.
fn server(folders: &[&str]) -> Arc<Recorder> {
    let server = Recorder::new();
    server.reply("enumerate", bytes(&listing(folders)));
    server.reply(
        "agent.persona_choices",
        bytes(&sample("persona-choices-paired-desktop")["reply"]),
    );
    server.reply(
        "agent.configuration",
        bytes(&sample("configuration-preview-paired-desktop")["reply"]),
    );
    server.reply("route.head_choices", bytes(&models()));
    server.reply("agent.hire", bytes(&sample("hire-project-head")["reply"]));
    server.offer(&NEEDED);
    server
}

fn asked(server: &Recorder, method: &str) -> Vec<Value> {
    server
        .asked()
        .into_iter()
        .filter(|call| call.method == method)
        .map(|mut call| {
            // The order of members is the encoder's, not the request's.
            call.params.sort_all_objects();
            call.params
        })
        .collect()
}

/// Gives the window `paired` for its account's paired computers.
fn pair(s: &mut App, paired: &[Paired<'_>]) {
    let entries: Vec<_> = paired.iter().map(|(pairing, ..)| *pairing).collect();
    let links: Vec<(String, Option<Arc<dyn PairedLink>>)> = paired
        .iter()
        .map(|((id, _), _, link)| ((*id).to_owned(), link.map(|link| link.link())))
        .collect();
    s.data.links.stand_in(&entries, links);
    s.data.computers.inventory = Some(Inventory {
        fingerprint: None,
        name: Some("laptop".into()),
        unpaired_hub: None,
        local_network_refused: false,
        devices: paired
            .iter()
            .map(|((id, _), name, link)| Device {
                fingerprint: (*id).into(),
                name: Some((*name).into()),
                platform: None,
                class: "computer".into(),
                trust: None,
                tunnel: if link.is_some() {
                    "established"
                } else {
                    "closed:lost"
                }
                .into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            })
            .collect(),
        ..Inventory::default()
    });
    s.wake_for_poll();
}

struct Window {
    rt: Runtime<App>,
    /// What the form asked this computer.
    here: Rc<RefCell<Vec<(Op, Value)>>>,
    _link: LinkControl,
}

/// A window whose computer has reef in `here`, paired with `paired`, where
/// the directory says each of them holds reef.
fn window(here: &[&str], paired: &[Paired<'_>]) -> Window {
    let (live, link) = LinkControl::start();
    live.stand_in_here(Recorder::new().conn("this-computer"));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let seen = calls.clone();
    let holders: Vec<Value> = paired
        .iter()
        .map(|((_, machine), name, _)| {
            json!({"machine": machine, "name": name, "rootKeys": ["k"], "unkeyed": false})
        })
        .collect();
    let directory = bytes(&json!({"result": {
        "generation": 1,
        "thisComputer": HERE_BOX,
        "projects": [{"projectId": REEF, "computers": holders}],
        "workspaces": [],
    }}));
    let list = listing(here);
    let rt = window_starting((1400., 1000.), |s| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            seen.borrow_mut().push((op, params));
            Ok(bytes(&match op {
                Op::CoreAgentPersonaChoices => {
                    sample("persona-choices-before-hire")["reply"].clone()
                }
                Op::RoutingHeadChoices => models(),
                Op::CoreAgentConfiguration => {
                    sample("configuration-preview-paired-desktop")["reply"].clone()
                }
                other => panic!("this computer was asked {}", other.name()),
            }))
        }));
        Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::ProjectComputers);
            Ok(directory.clone())
        }));
        s.data.projects.registry =
            Some(alfonso_core::wire::projects::listing(&bytes(&list)).unwrap());
        pair(s, paired);
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    let mut window = Window {
        rt,
        here: calls,
        _link: link,
    };
    settle(&mut window.rt, 2);
    crate::gate::take_authorized();
    window
}

impl Window {
    /// Draws frames until `ready` holds, for at most ten seconds: a paired
    /// computer answers on the connection's own threads.
    fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "never saw {what}; drawn: {:?}",
                texts(&self.rt)
            );
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Draws frames for a while, so what would come has come.
    fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Opens the form on reef as its page does, with the sample's name and
    /// key, and what the Fonso is in charge of written.
    fn open(&mut self) {
        self.rt.update(|s, tx| {
            open_project(s, REEF, tx);
            let opened = opened_mut(s, FIRST).expect("the form");
            opened.key = || "head".into();
            opened.name = TextEdit::new("head");
            opened.purpose = TextEdit::new(PURPOSE);
        });
    }

    fn can_hire(&mut self) {
        self.until("Hire ready", |rt| enabled(rt, HIRE));
    }

    fn press(&mut self, key: &str) {
        // Presses on one spot with no time between them count as one
        // double click, which the input gate refuses.
        self.rt.frame(1.);
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} isn't drawn"));
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    fn key(&mut self, key: rune::Key) {
        self.rt.key(KeyEvent::from(key));
        settle(&mut self.rt, 3);
    }

    /// Picks the row `words` of the Computer row's menu.
    fn pick(&mut self, words: &str) {
        self.press(COMPUTER);
        self.until("the menu", |rt| menu_row(rt, words).is_some());
        let rect = menu_row(&self.rt, words).unwrap();
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    fn form(&self) -> &Opened {
        opened(&self.rt.state, FIRST).expect("the form")
    }

    fn at(&self) -> At {
        elsewhere::at(self.form())
    }

    fn pair(&mut self, paired: &[Paired<'_>]) {
        self.rt.update(|s, _| pair(s, paired));
    }

    /// The request a press on Hire sends for the sample's hire, in
    /// `folder`, with the avatar the form shows.
    fn expected(&self, folder: &str) -> Value {
        let mut params = super::tests::sent_for(&sample("hire-project-head"));
        params["avatar"] = shown_avatar(&self.rt.state).wire();
        params["start_folder"] = json!(folder);
        params.sort_all_objects();
        params
    }
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.text)
        .collect()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    texts(rt).iter().any(|text| text == words)
}

fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.focusable && !e.disabled)
}

fn menu_row(rt: &Runtime<App>, words: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.role.starts_with("menuitem")
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with(words))
        })
        .map(|e| e.rect)
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn ubuntu() -> At {
    At::There(UBUNTU.0.into())
}

#[test]
fn a_new_hire_uses_the_paired_computers_first_ready_program() {
    let remote = server(&["/srv/reef"]);
    let mut ops = NEEDED.to_vec();
    ops.push(Op::CoreChatHosts);
    remote.offer(&ops);
    let hosts: Value = serde_json::from_str(include_str!(
        "../../../fixtures/chat-hosts-v1-pretag/runner-not-answering.json"
    ))
    .unwrap();
    remote.reply(Op::CoreChatHosts.name(), bytes(&json!({"result":hosts})));
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&remote))]);
    w.open();
    w.can_hire();
    assert_eq!(w.at(), ubuntu());
    assert_eq!(w.form().form.harness(), "claude-code");
    let choices = asked(&remote, "route.head_choices");
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0]["harness"], "claude-code");
    assert!(asked(&remote, "agent.hire").is_empty());
}

#[test]
fn a_project_only_on_the_server_is_read_and_hired_into_there() {
    let server = server(&["/srv/reef", "/srv/site"]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.can_hire();
    assert_eq!(w.at(), ubuntu());
    for words in [
        "ubuntu",
        "The Fonso works on ubuntu, in the project's folder there.",
        "SWE head",
        "/srv/reef",
    ] {
        assert!(says(&w.rt, words), "{words}: {:?}", texts(&w.rt));
    }
    assert!(
        rect_of(&w.rt, COMPUTER).is_none(),
        "one computer is said, not offered as a choice"
    );
    w.press(MODEL);
    w.press("model-effort-0");
    w.press("model-speed-1");
    w.press(choose_model::USE);
    assert!(says(&w.rt, "Claude Opus 4.7 · High · Fast"));
    let mut expected = w.expected("/srv/reef");
    expected["model"]["variant"] = json!("high");
    expected["model"]["service_tier"] = json!("fast");
    expected.sort_all_objects();
    assert!(asked(&server, "agent.hire").is_empty());
    w.press(HIRE);
    w.until("the hire started", |rt| says(rt, "head is hired."));
    assert_eq!(
        serde_json::to_vec(&asked(&server, "agent.hire")).unwrap(),
        serde_json::to_vec(std::slice::from_ref(&expected)).unwrap(),
        "one hire, with the options from the paired computer's list"
    );
    let gate = crate::gate::take_authorized();
    assert_eq!(gate.len(), 1);
    assert!(gate[0].target.contains(UBUNTU.0), "{}", gate[0].target);
    let body: Value = serde_json::from_str(&gate[0].choice).unwrap();
    assert_eq!(body["params"], expected);
    let writes = server.asked().into_iter().filter(|call| call.write);
    assert_eq!(writes.count(), 1);
    assert_eq!(*w.here.borrow(), [], "nothing goes to this computer");
}

#[test]
fn a_late_answer_from_a_computer_left_since_changes_nothing() {
    let server = server(&["/srv/reef"]);
    let mut choices = sample("persona-choices-paired-desktop")["reply"].clone();
    choices["result"]["choices"][0]["title"] = json!("Server persona");
    server.replace_reply_when("agent.persona_choices", json!({}), &bytes(&choices));
    let mut w = window(&["/here/reef"], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.until("the row", |rt| rect_of(rt, COMPUTER).is_some());
    w.can_hire();
    assert_eq!(w.at(), At::Here);
    let here = w.form().opening().to_owned();

    server.hold_replies("agent.persona_choices");
    w.pick("ubuntu");
    assert_eq!(w.at(), ubuntu());
    w.until("the server asked", |_| {
        !asked(&server, "agent.persona_choices").is_empty()
    });
    assert!(says(&w.rt, rules::READING_PERSONAS));
    assert!(!enabled(&w.rt, HIRE));

    w.pick(alfonso_core::panes::hire::computers::THIS);
    assert_ne!(
        w.form().opening(),
        here,
        "each choice is an opening of its own"
    );
    w.can_hire();
    server.release_replies("agent.persona_choices");
    w.until("the server answered", |_| {
        server.answered("agent.persona_choices") == 1
    });
    w.idle();
    assert_eq!(w.at(), At::Here);
    assert!(says(&w.rt, "/here/reef"));
    assert!(!says(&w.rt, "Server persona"));
    assert_eq!(w.form().purpose.text, PURPOSE);
    assert_eq!(w.form().name.text, "head");

    // Chosen again, the server is read again.
    w.pick("ubuntu");
    w.until("the server's persona", |rt| says(rt, "Server persona"));
    assert_eq!(asked(&server, "agent.persona_choices").len(), 2);
}

#[test]
fn a_lost_link_keeps_what_is_written_and_is_read_again_once_back() {
    let old = server(&["/srv/reef", "/srv/site"]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&old))]);
    w.open();
    w.can_hire();
    w.press(START_CHANGE);
    w.until("the folders", |rt| rect_of(rt, "hire-start-1").is_some());
    w.press("hire-start-1");
    assert!(says(&w.rt, "/srv/site"));

    w.pair(&[(UBUNTU, "ubuntu", None)]);
    w.until("the loss", |rt| {
        says(rt, "ubuntu isn't connected right now.")
    });
    assert!(!enabled(&w.rt, HIRE));
    assert!(!enabled(&w.rt, START_CHANGE), "its folders can't be read");
    assert_eq!(w.form().purpose.text, PURPOSE);
    // What is written can still be changed meanwhile.
    w.press(PURPOSE_FIELD);
    w.key(rune::Key::Text("!".into()));
    let written = w.form().purpose.text.clone();
    assert_eq!(written.len(), PURPOSE.len() + 1);

    let new = server(&["/srv/reef", "/srv/site"]);
    w.pair(&[(UBUNTU, "ubuntu", Some(&new))]);
    w.can_hire();
    assert_eq!(w.form().purpose.text, written);
    assert!(says(&w.rt, "/srv/site"), "the folder picked stays picked");
    assert_eq!(asked(&new, "agent.persona_choices").len(), 1);
    w.press(HIRE);
    w.until("the hire started", |rt| says(rt, "head is hired."));
    assert_eq!(asked(&new, "agent.hire")[0]["start_folder"], "/srv/site");
    assert!(asked(&old, "agent.hire").is_empty());
    assert_eq!(*w.here.borrow(), []);
}

const PURPOSE_FIELD: &str = super::PURPOSE;

/// A session lost while its link stays, as when the computer is switched
/// off, stops the form too, and a press held for its folder check ends.
#[test]
fn a_press_never_outlives_the_link_it_was_checked_on() {
    let old = server(&["/srv/reef"]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&old))]);
    w.open();
    w.can_hire();
    old.hold_replies("enumerate");
    w.press(HIRE);
    w.until("the check", |_| {
        old.asked()
            .iter()
            .filter(|c| c.method == "enumerate")
            .count()
            >= 3
    });
    let new = server(&["/srv/reef"]);
    w.pair(&[(UBUNTU, "ubuntu", Some(&new))]);
    old.release_replies("enumerate");
    w.can_hire();
    w.idle();
    assert!(asked(&old, "agent.hire").is_empty());
    assert!(
        asked(&new, "agent.hire").is_empty(),
        "a press is for one link"
    );
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn the_row_works_by_keyboard_alone() {
    let server = server(&["/srv/reef"]);
    let mut w = window(&["/here/reef"], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.until("the row", |rt| rect_of(rt, COMPUTER).is_some());
    w.can_hire();
    for _ in 0..12 {
        if focused_key(&w.rt).as_deref() == Some(COMPUTER) {
            break;
        }
        w.key(rune::Key::Tab);
    }
    assert_eq!(focused_key(&w.rt).as_deref(), Some(COMPUTER));
    w.key(rune::Key::Enter);
    w.until("the menu", |rt| menu_row(rt, "ubuntu").is_some());
    w.key(rune::Key::Down);
    w.key(rune::Key::Enter);
    assert_eq!(w.at(), ubuntu());
    w.can_hire();
    assert_eq!(
        focused_key(&w.rt).as_deref(),
        Some(COMPUTER),
        "the keyboard goes back to the row"
    );
}

/// The first send of a hire on the server gets no answer.
fn lost_answer(w: &mut Window, server: &Recorder) -> Value {
    server.replace_answer(
        "agent.hire",
        json!({}),
        Err(PairedError::Failed(PairedFailure::CannotBeReached)),
    );
    w.open();
    w.can_hire();
    let expected = w.expected("/srv/reef");
    w.press(HIRE);
    w.until("no answer", |rt| says(rt, NO_ANSWER) && enabled(rt, RETRY));
    assert_eq!(asked(server, "agent.hire"), std::slice::from_ref(&expected));
    crate::gate::take_authorized();
    expected
}

const NO_ANSWER: &str = "No answer came, so it isn't known how far the hire got. Try again carries on with the same hire.";

#[test]
fn try_again_sends_the_same_request_over_a_new_link_to_the_same_computer() {
    let old = server(&["/srv/reef"]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&old))]);
    let expected = lost_answer(&mut w, &old);

    w.pair(&[(UBUNTU, "ubuntu", None)]);
    w.until("the loss", |rt| {
        says(rt, "ubuntu isn't connected right now.") && !enabled(rt, RETRY)
    });
    assert!(says(&w.rt, NO_ANSWER));

    // Another computer of the same name is another computer.
    let other = server(&["/srv/reef"]);
    w.pair(&[(UBUNTU, "ubuntu", None), (OTHER, "ubuntu", Some(&other))]);
    w.idle();
    assert!(!enabled(&w.rt, RETRY));

    let new = server(&["/srv/reef"]);
    w.pair(&[
        (UBUNTU, "ubuntu", Some(&new)),
        (OTHER, "ubuntu", Some(&other)),
    ]);
    w.until("Try again", |rt| enabled(rt, RETRY));
    w.idle();
    assert!(
        asked(&new, "agent.hire").is_empty(),
        "nothing goes by itself"
    );
    let read = asked(&new, "enumerate").len();
    w.press(RETRY);
    // The computer had made it from the first request: started, like any.
    w.until("the hire started", |rt| says(rt, "head is hired."));
    assert_eq!(asked(&new, "enumerate").len(), read + 1);
    assert_eq!(
        serde_json::to_vec(&asked(&new, "agent.hire")).unwrap(),
        serde_json::to_vec(&[expected]).unwrap()
    );
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "a press of its own"
    );
    assert!(asked(&other, "agent.hire").is_empty());
    assert_eq!(asked(&old, "agent.hire").len(), 1);
}

#[test]
fn try_again_sends_nothing_while_the_folder_cannot_be_used_there() {
    let old = server(&["/srv/reef"]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&old))]);
    let expected = lost_answer(&mut w, &old);
    let new = server(&["/srv/reef"]);
    w.pair(&[(UBUNTU, "ubuntu", None)]);
    w.until("the loss", |rt| !enabled(rt, RETRY));
    w.pair(&[(UBUNTU, "ubuntu", Some(&new))]);
    w.until("Try again", |rt| enabled(rt, RETRY));
    // The list the poll keeps of that computer isn't the check's own read.
    w.idle();

    let mut unapproved = listing(&["/srv/reef"]);
    unapproved["result"]["projects"][0]["rootRecords"][0]["approval"]["state"] =
        json!("unapproved");
    for (reply, why) in [
        (
            Ok(bytes(&unapproved)),
            "This folder isn't available on ubuntu.",
        ),
        (
            Err(PairedError::Failed(PairedFailure::CannotBeReached)),
            "Couldn't read the folders on ubuntu.",
        ),
    ] {
        new.replace_answer("enumerate", json!({}), reply);
        w.press(RETRY);
        w.until(why, |rt| says(rt, why) && enabled(rt, RETRY));
        assert!(says(&w.rt, NO_ANSWER), "the first may have arrived");
        assert!(asked(&new, "agent.hire").is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }

    new.replace_answer("enumerate", json!({}), Ok(bytes(&listing(&["/srv/reef"]))));
    w.press(RETRY);
    w.until("the hire started", |rt| says(rt, "head is hired."));
    assert_eq!(asked(&new, "agent.hire"), [expected]);
}

/// A refusal of the repeated request says nothing of the first: the page
/// stays, without claiming that nothing was made.
#[test]
fn a_refused_repeat_never_says_nothing_was_made() {
    let server = server(&["/srv/reef"]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    lost_answer(&mut w, &server);
    server.replace_answer(
        "agent.hire",
        json!({}),
        Ok(bytes(
            &json!({"result": {"state": "refused", "code": "never_seen"}}),
        )),
    );
    w.press(RETRY);
    w.until("the refusal", |rt| says(rt, "The hire couldn't be made."));
    assert!(says(&w.rt, NO_ANSWER) && enabled(&w.rt, RETRY));
    assert!(!texts(&w.rt).iter().any(|text| text.contains("Nothing was")));
    let sent = asked(&server, "agent.hire");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
}

#[test]
fn a_refused_folder_names_the_server_and_reads_its_folders_again() {
    let server = server(&["/srv/reef"]);
    server.replace_answer(
        "agent.hire",
        json!({}),
        Ok(bytes(
            &sample("hire-project-without-local-folders")["reply"],
        )),
    );
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.can_hire();
    let before = asked(&server, "enumerate").len();
    w.press(HIRE);
    w.until("the refusal", |rt| {
        says(rt, "The new Fonso needs a project folder on ubuntu. Choose a folder there or hire on another computer.")
    });
    w.until("the folders read again", |rt| enabled(rt, HIRE));
    // One read for the press, one for the refusal.
    assert_eq!(asked(&server, "enumerate").len(), before + 2);
    assert_eq!(w.form().purpose.text, PURPOSE);
}

/// The steps name the server while it makes the hire.
#[test]
fn the_steps_say_which_computer_it_starts_on() {
    let server = server(&["/srv/reef"]);
    server.hold_replies("agent.hire");
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.can_hire();
    w.press(HIRE);
    w.until("the steps", |rt| says(rt, "head starts on ubuntu."));
    server.release_replies("agent.hire");
    w.until("the hire started", |rt| says(rt, "head is hired."));
}

/// A computer that hasn't said what it lists is waited for: this one is
/// asked nothing for a form that may end up elsewhere.
#[test]
fn an_unread_list_is_waited_for_and_never_said_to_be_empty() {
    let server = server(&["/srv/reef"]);
    server.hold_replies("enumerate");
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.idle();
    assert!(says(&w.rt, rules::start::READING));
    assert!(!says(&w.rt, rules::start::NONE_HERE));
    assert_eq!(*w.here.borrow(), []);
    server.release_replies("enumerate");
    w.can_hire();
    assert_eq!(w.at(), ubuntu());
}

#[test]
fn a_server_that_cannot_take_the_hire_is_said_in_starts_in() {
    let server = server(&["/srv/reef"]);
    server.offer(&[Op::ProjectsEnumerate, Op::CoreAgentPersonaChoices]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.until("the update", |rt| {
        says(rt, "This project's folder is on ubuntu, which needs a CortexKit update before Fonsos can be hired there.")
    });
    assert!(!enabled(&w.rt, HIRE));
    w.pair(&[(UBUNTU, "ubuntu", None)]);
    w.until("the loss", |rt| {
        says(
            rt,
            "This project's folder is on ubuntu, which isn't connected right now.",
        )
    });
    assert_eq!(w.at(), At::Here);
    // Once it can take the hire, the form that had no computer goes there.
    let back = super::elsewhere_tests::server(&["/srv/reef"]);
    w.pair(&[(UBUNTU, "ubuntu", Some(&back))]);
    w.can_hire();
    assert_eq!(w.at(), ubuntu());
    assert_eq!(w.form().purpose.text, PURPOSE);
}

/// A person whose other computers hold nothing of the project sees today's
/// form.
#[test]
fn nobody_sees_the_row_with_the_folder_only_here() {
    let server = Recorder::new();
    server.reply(
        "enumerate",
        br#"{"result":{"projects":[],"workspaces":[]}}"#,
    );
    server.offer(&NEEDED);
    let mut w = window(&["/here/reef"], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.can_hire();
    w.until("the list read", |_| server.answered("enumerate") > 0);
    w.idle();
    assert!(rect_of(&w.rt, "hire-computer-row").is_none());
    assert_eq!(w.at(), At::Here);
    for op in &NEEDED[1..] {
        assert!(asked(&server, op.name()).is_empty(), "{op:?}");
    }
}

/// New Alfonso ends on the new Fonso's page: one hired on the server is
/// shown once this computer's fleet lists it, and not before.
#[test]
fn new_fonso_opens_the_chat_once_the_fleet_lists_it() {
    use alfonso_core::panes::new_alfonso::{Flow, Space, Spot};
    let server = server(&["/srv/reef"]);
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.rt.update(|s, tx| {
        let mut rules = Flow::new("");
        rules.enter_project(
            Space::Listed {
                id: "ws".into(),
                name: "Workspace".into(),
            },
            "",
        );
        rules.enter_hire(
            Spot::Project {
                id: REEF.into(),
                name: "reef".into(),
            },
            "reef",
        );
        let place = project_place(s, REEF).unwrap();
        let mut form = Opened::in_steps(s, place, None);
        form.key = || "head".into();
        form.name = TextEdit::new("head");
        form.purpose = TextEdit::new(PURPOSE);
        let which = s.windows.id_of(tx.window_key());
        show_in_steps(s, which, form, steps::Flow::standing(rules), tx);
    });
    w.can_hire();
    assert_eq!(w.at(), ubuntu());
    w.press(HIRE);
    w.until("the hire started", |rt| says(rt, "head is hired."));
    w.idle();
    assert!(
        opened(&w.rt.state, FIRST).is_some(),
        "the fleet hasn't it yet"
    );
    w.rt.update(|s, _| {
        use crate::panes::projects::{SampleHead, place_heads};
        let hired = SampleHead::workspace("agent_00000002", "head", None);
        place_heads(s, ("ws", "Workspace"), &[hired]);
        s.wake_for_poll();
    });
    w.until("the new Fonso", |rt| {
        opened(&rt.state, FIRST).is_none()
            && rt.state.windows.get(FIRST).focus.as_str() == "agent_00000002"
    });
    assert_eq!(*w.here.borrow(), []);
}

/// Prefrontal there carries a failed hire on by itself. Its fleet watch is
/// opened for the hire, since this computer's leaves its Fonsos out, and
/// closed again once the hire went through.
#[test]
fn a_hire_that_failed_there_is_followed_on_that_computers_own_watch() {
    const WATCH: &str = "fleet.status_watch";
    let agent = "agent_00000002";
    let server = server(&["/srv/reef"]);
    let events = server.live_events(WATCH);
    server.replace_answer(
        "agent.hire",
        json!({}),
        Ok(bytes(&json!({"result": {
            "state": "failed", "step": "e", "code": "note_failed", "agent_id": agent,
            "detail": "The word-guard module didn't answer in time.",
        }}))),
    );
    let mut w = window(&[], &[(UBUNTU, "ubuntu", Some(&server))]);
    w.open();
    w.can_hire();
    assert!(!server.watching_method(WATCH), "nothing to follow yet");
    w.press(HIRE);
    let stands = "head has its chat, but doesn't know yet who hired it.";
    w.until("the failed step", |rt| {
        says(rt, stands) && enabled(rt, RETRY)
    });
    assert!(says(&w.rt, "Its first note didn't arrive."));
    assert!(says(&w.rt, "The word-guard module didn't answer in time."));
    w.until("the watch there", |_| server.watching_method(WATCH));

    let send = |kind: &str, status: Value| {
        let notice = json!({"kind": kind, "cursor": "u:1", "final": true, "agents": [
            {"agentId": agent, "activity": "idle", "residence": null, "status": status},
        ]});
        events.send(bytes(&notice)).unwrap();
    };
    // This computer's own fleet says nothing of a Fonso there.
    w.rt.update(|s, _| {
        use alfonso_core::wire::residence::{Update, notice_for_tests};
        for status in [json!({"state": "waiting"}), Value::Null] {
            let here = json!({"kind": "resync", "cursor": "h:1", "final": true, "agents": [
                {"agentId": agent, "activity": "idle", "status": status},
            ]});
            s.data.apply_residences(Update::Notice(notice_for_tests(
                here.to_string().as_bytes(),
            )));
        }
        s.wake_for_poll();
    });
    w.idle();
    assert!(says(&w.rt, stands));
    send(
        "resync",
        json!({"state": "failed", "code": "note_failed", "text": "It didn't arrive.",
            "retrying": true}),
    );
    w.until("that it is tried again", |rt| {
        says(rt, &format!("{stands} It's tried again by itself."))
    });
    send("changes", Value::Null);
    w.until("the hire went through", |rt| says(rt, "head is hired."));
    w.until("the watch's end", |rt| {
        rt.state.data.paired_plan_watches() == 0
    });
    assert_eq!(asked(&server, "agent.hire").len(), 1);
    assert_eq!(*w.here.borrow(), []);
}
