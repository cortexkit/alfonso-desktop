//! The panes of an Alfonso held on a paired computer read what that
//! computer says: its chat, board, timeline and delegated work, its open
//! asks, its notes, its model steps and its artifacts, each from there and
//! none from this computer, with the same words a pane of an Alfonso held
//! here has.

use alfonso_core::panes::notes::{self, Home};
use alfonso_core::views::{Axis, Child, Component, Extent, Node};

use super::*;

const CHAT: u64 = 2;
const BOARD: u64 = 3;
const ASKS: u64 = 4;
const CACHE: u64 = 5;
const TIMELINE: u64 = 6;
const WORK: u64 = 7;
const ARTIFACTS: u64 = 8;
const READER: u64 = 9;
const NOTES: u64 = 10;

/// A line of the paired computer's timeline for the Alfonso, from the
/// pinned details sample.
const TIMELINE_WORDS: &str = "Starting the next release";
/// The title of a delegated work item in the same sample.
const WORK_WORDS: &str = "Fix retry handling";
/// The id the paired computer's recorded artifact is listed under.
const ARTIFACT: &str = "art_workshop_release";

/// A group for `agent` holding the chat beside three columns of panes, each
/// tall enough to show its whole form.
pub(super) fn group(agent: &str) -> Node {
    let part = |node| Child {
        node,
        size: Extent::Fr(1.),
    };
    let column = |panes: &[(u64, Component)]| {
        part(Node::Split {
            axis: Axis::Column,
            children: panes
                .iter()
                .map(|&(id, component)| part(Node::pane(id, component)))
                .collect(),
        })
    };
    Node::Group {
        id: 1,
        agent: agent.to_owned(),
        root: Box::new(Node::Split {
            axis: Axis::Row,
            children: vec![
                part(Node::pane(CHAT, Component::Chat)),
                column(&[
                    (BOARD, Component::Board),
                    (ASKS, Component::Asks),
                    (CACHE, Component::Cache),
                ]),
                column(&[
                    (TIMELINE, Component::Timeline),
                    (WORK, Component::Work),
                    (NOTES, Component::Notes),
                ]),
                column(&[
                    (ARTIFACTS, Component::Artifacts),
                    (READER, Component::Reader),
                ]),
            ],
        }),
    }
}

/// The words drawn in pane `pane`, joined.
pub(super) fn words_in(rt: &Runtime<App>, pane: u64) -> String {
    let pane = format!("pane-{pane}");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == pane))
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn says(rt: &Runtime<App>, pane: u64, words: &str) -> bool {
    words_in(rt, pane).contains(words)
}

/// A pinned sample's member `member`, as the bytes a module sends.
fn sample(text: &str, member: &str) -> Vec<u8> {
    bytes(&json_of(text)[member])
}

/// The reply Prefrontal recorded to the paired desktop's `file`
/// (`fixtures/fed-app-reads-v1`), as the paired computer sends it, with
/// the Alfonso's id as `agent` and the artifact's as `artifact`, where the
/// recording marks them.
pub(super) fn fed(file: &str, agent: &str, artifact: &str) -> Value {
    fn fill(value: &mut Value, agent: &str, artifact: &str) {
        match value {
            Value::String(text) => match text.as_str() {
                "<agent-id>" => *value = json!(agent),
                "<artifact-id>" => *value = json!(artifact),
                _ => {}
            },
            Value::Array(items) => items
                .iter_mut()
                .for_each(|item| fill(item, agent, artifact)),
            Value::Object(members) => members
                .values_mut()
                .for_each(|member| fill(member, agent, artifact)),
            _ => {}
        }
    }
    let mut reply = json_of(file)["reply"].clone();
    fill(&mut reply, agent, artifact);
    reply
}

/// The paired computer's pending asks, each asked by `agent`: Prefrontal's
/// recorded list, its ids prefixed with `prefix`, so two computers can list
/// different asks.
pub(in crate::screen_tests) fn asks_of(agent: &str, prefix: &str) -> Value {
    let mut reply = fed(
        include_str!("../../../fixtures/fed-app-reads-v1/ask.list_pending_for_user.json"),
        agent,
        "",
    );
    for ask in reply["result"].as_array_mut().expect("a list of asks") {
        let id = ask["requestID"].as_str().expect("an ask id");
        ask["requestID"] = json!(format!("{prefix}{id}"));
    }
    reply
}

/// Makes `recorder` list `asks` as the asks waiting on the person there.
pub(in crate::screen_tests) fn lists_asks(recorder: &Recorder, asks: &Value) {
    let resync = fed(
        include_str!("../../../fixtures/fed-app-reads-v1/ask.watch_pending_for_user.json"),
        "",
        "",
    );
    recorder
        .events("ask.watch_pending_for_user", vec![bytes(&resync)])
        .reply("ask.list_pending_for_user", bytes(asks));
}

/// Makes `recorder` list Prefrontal's recorded artifact, as `artifact` made
/// by `agent`, and its recorded review, and answer the reads of that
/// artifact's bytes and page.
pub(in crate::screen_tests) fn lists_artifacts(recorder: &Recorder, agent: &str, artifact: &str) {
    let reply = |file| bytes(&fed(file, agent, artifact));
    let range = fed(
        include_str!("../../../fixtures/fed-app-reads-v1/artifact.read_range.json"),
        agent,
        artifact,
    );
    let range = from_base64(range["bodyBase64"].as_str().expect("the range's bytes"));
    let when = json!({ "artifactId": artifact });
    recorder
        .reply(
            "artifact.list_for_user",
            reply(include_str!(
                "../../../fixtures/fed-app-reads-v1/artifact.list_for_user.json"
            )),
        )
        .reply(
            "review.list_for_user",
            reply(include_str!(
                "../../../fixtures/fed-app-reads-v1/review.list_for_user.json"
            )),
        )
        .reply_when(
            "artifact.stat",
            when.clone(),
            reply(include_str!(
                "../../../fixtures/fed-app-reads-v1/artifact.stat.json"
            )),
        )
        .reply_when("artifact.read_range", when, range)
        .reply_when(
            "artifact.get",
            json!({ "artifact_id": artifact }),
            reply(include_str!(
                "../../../fixtures/fed-app-reads-v1/artifact.get.json"
            )),
        )
        .reply_when(
            "page.bundle",
            json!({ "artifact": artifact }),
            reply(include_str!(
                "../../../fixtures/fed-app-reads-v1/page.bundle.json"
            )),
        );
}

/// Whether `recorder` was asked for the bytes, description or page of
/// artifact `artifact`.
pub(super) fn read_artifact(recorder: &Recorder, artifact: &str) -> bool {
    recorder.asked().iter().any(|asked| {
        matches!(
            asked.method.as_str(),
            "artifact.stat" | "artifact.read_range" | "artifact.get" | "page.bundle"
        ) && ["artifactId", "artifact_id", "artifact"]
            .iter()
            .any(|key| asked.params[*key] == artifact)
    })
}

/// The paired computer's pinned notes page, as Magic Context there serves
/// this app.
pub(in crate::screen_tests) fn notes_page() -> Vec<u8> {
    sample(
        include_str!("../../../fixtures/mc-app-read-samples-v41/fed-app-notes-page.json"),
        "response",
    )
}

/// Gives the Alfonso a project in the fleet's identities, as Entorhinal
/// names an Alfonso's project wherever it is held, and its home chat on the
/// paired computer the runner that computer names, as reading its context
/// does: its Notes pane names the notes it shows by both.
pub(in crate::screen_tests) fn home_known(s: &mut App, agent: &str) {
    let fixture = json_of(include_str!(
        "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ));
    let mut reply = fixture[0]["reply"]["result"].clone();
    // The first identity in the sample names a project.
    let mut entry = reply["agents"][0].clone();
    entry["agentId"] = json!(agent);
    entry["displayName"] = json!(s.data.fleet.agents[agent].display_name);
    reply["agents"] = json!([entry]);
    let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
    let Presence::Present(mut named) = reply.agents else {
        panic!("the sample lists a Fonso")
    };
    let mut agents: Vec<_> = s
        .data
        .fleet
        .agents
        .values()
        .filter(|held| held.agent_id != agent)
        .cloned()
        .collect();
    agents.extend(named.pop());
    s.data.fleet.replace(agents);
    s.data.apply_context_runner(
        remote_home(agent),
        Ok(Some("broca".into())),
        None,
        std::time::Instant::now(),
    );
}

/// What a window must show before a test goes on.
type Ready<'a> = &'a dyn Fn(&Runtime<App>) -> bool;

/// Draws frames until `ready` holds, for at most ten seconds, and otherwise
/// fails saying what `dump` finds then.
pub(super) fn wait(
    w: &mut Paired,
    what: &str,
    ready: impl Fn(&Runtime<App>) -> bool,
    dump: impl Fn(&Runtime<App>) -> String,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        w.rt.frame(0.);
        if ready(&w.rt) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "never saw {what}\n{}",
            dump(&w.rt)
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// What every operation the paired computer was asked names as `key`.
fn asked_for(recorder: &Recorder, method: &str, key: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.method == method)
        .map(|asked| asked.params[key].clone())
        .collect()
}

#[test]
fn every_pane_of_an_alfonso_on_a_paired_computer_reads_from_that_computer() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    lists_asks(&workshop, &asks_of(&agent, ""));
    lists_artifacts(&workshop, &agent, ARTIFACT);
    workshop
        .reply("notes.page", notes_page())
        .events("usage.steps.subscribe", Vec::new())
        .reply("usage.steps.read", step_page());
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
        s.show_page("Focus");
        s.show_alone(agent.to_owned());
        s.set_shown_root(group(agent));
        home_known(s, agent);
    });
    let home = Home {
        project: String::new(),
        session: alfonso_core::wire::context::SessionRef {
            harness: String::new(),
            runner: String::new(),
            session: String::new(),
        },
        place: None,
        computer: None,
    };
    let page = home
        .read(None)
        .decode(&notes_page())
        .expect("the notes sample")
        .data;
    let note = notes::title(&page.notes[0]);
    let listed = asks_of(&agent, "")["result"].as_array().unwrap().len();
    let methods = |recorder: &Recorder| {
        recorder
            .asked()
            .into_iter()
            .map(|asked| asked.method)
            .collect::<Vec<_>>()
    };
    let held_notes = |rt: &Runtime<App>| {
        rt.state
            .panes
            .notes
            .lists
            .iter()
            .any(|(home, list)| home.place.is_some() && list.rows().len() == page.notes.len())
    };
    let waits: [(&str, u64, Ready<'_>); 6] = [
        ("the paired computer's chat", CHAT, &|rt| {
            says(rt, CHAT, REMOTE_WORDS)
        }),
        ("its timeline", TIMELINE, &|rt| {
            says(rt, TIMELINE, TIMELINE_WORDS)
        }),
        ("its delegated work", WORK, &|rt| says(rt, WORK, WORK_WORDS)),
        ("its notes", NOTES, &held_notes),
        ("its asks", ASKS, &|rt| {
            rt.state.model.open_asks(Some(&agent)).len() == listed
        }),
        ("its artifact listed", ARTIFACTS, &|rt| {
            says(rt, ARTIFACTS, "release.html")
        }),
    ];
    for (what, pane, ready) in waits {
        wait(&mut w, what, ready, |rt| {
            format!(
                "pane says: {}\npaired computer asked: {:?}",
                words_in(rt, pane),
                methods(&workshop)
            )
        });
    }
    wait(
        &mut w,
        "its board and step feed",
        |rt| {
            rt.state.data.boards.by_agent.contains_key(&agent)
                && rt.state.data.remote_feed(&agent).is_some()
        },
        |_| format!("{:?}", methods(&workshop)),
    );
    // The artifact picked in its list is read from the paired computer.
    let key = agent.clone();
    w.rt.update(move |s, _| {
        let row = crate::panes::artifacts::held(s, &key)
            .and_then(|list| list.rows.iter().find(|row| row.names(ARTIFACT)).cloned())
            .expect("the listed artifact");
        s.windows.first_mut().panes.artifacts.pick(&key, &row.id);
    });
    wait(
        &mut w,
        "the picked artifact read from the paired computer",
        |_| read_artifact(&workshop, ARTIFACT),
        |rt| {
            format!(
                "reader says: {}\n{:?}",
                words_in(rt, READER),
                methods(&workshop)
            )
        },
    );
    assert_eq!(w.rt.state.data.away(&agent), Some(Away::Paired));
    assert!(says(&w.rt, NOTES, &note), "{}", words_in(&w.rt, NOTES));
    assert!(
        !says(&w.rt, ASKS, "Nothing waits on you"),
        "{}",
        words_in(&w.rt, ASKS)
    );
    // The paired computer's board has no lanes: the pane says so, as the
    // board of an Alfonso held here would.
    assert!(says(&w.rt, BOARD, "No lanes"), "{}", words_in(&w.rt, BOARD));
    let asked: Vec<String> = workshop
        .asked()
        .into_iter()
        .map(|asked| asked.method)
        .collect();
    for method in [
        "ask.watch_pending_for_user",
        "ask.list_pending_for_user",
        "notes.page",
        "usage.steps.subscribe",
        "usage.steps.read",
        "artifact.list_for_user",
        "review.list_for_user",
    ] {
        assert!(
            asked.iter().any(|held| held == method),
            "{method}: {asked:?}"
        );
    }
    // Its notes are asked for by its home there, and its artifacts by it.
    let (_, home) = remote_home(&agent);
    let notes_asked: Vec<String> = workshop
        .asked()
        .into_iter()
        .filter(|asked| asked.method == "notes.page")
        .map(|asked| asked.params.to_string())
        .collect();
    assert!(
        notes_asked.iter().any(|params| params.contains(&home)),
        "{notes_asked:?}"
    );
    assert!(
        asked_for(&workshop, "artifact.list_for_user", "agentId")
            .iter()
            .any(|asked| asked == agent.as_str())
    );
    assert_eq!(w.asked_here_about(&agent), Vec::<String>::new());
}

/// An Alfonso whose home on the paired computer is an OpenCode session,
/// whose model steps Astrocyte stores there.
fn stored_home_computer(agent: &str) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    let resync = json!({"kind": "resync", "sessions": [{
        "harness": "opencode", "session": format!("ses_stored_{agent}"), "runner": "opencode",
        "registered_at_ms": 700, "ref": "remote-ref", "ref_kind": "opencode",
        "liveness": "unknown", "network": "unknown",
    }]});
    recorder.events("agent.sessions_watch", vec![bytes(&resync)]);
    recorder
        .events("usage.steps.subscribe", Vec::new())
        .reply("usage.steps.read", step_page());
    recorder
}

/// The pinned page of the step feed, as Astrocyte's reply carries it, as
/// the last page: with no `next`, the feed has nothing newer to read.
pub(in crate::screen_tests) fn step_page() -> Vec<u8> {
    let mut page = json_of(include_str!(
        "../../../fixtures/usage-steps-v1/reply-page.json"
    ));
    page["next"] = Value::Null;
    bytes(&json!({ "result": page }))
}

#[test]
fn paired_catalog_refusal_names_the_computer_in_model_picker_and_cache() {
    use alfonso_core::wire::steps::FeedState;
    use alfonso_fed::LinkError;

    const FEED: &str = "usage.steps.read";
    const CHOICES: &str = "route.head_choices";
    const WORDS: &str = "Test VM doesn’t share this with this app yet.";
    let agent = focus_agent();
    let recorder = computer(&[&agent]);
    let details = json_of(include_str!(
        "../../../fixtures/runner-head-set-model-v1/details-runner-head.json"
    ));
    recorder.replace_reply_when(
        "agent.details",
        json!({}),
        &bytes(&json!({"result": details["reply"]})),
    );
    recorder
        .events("usage.steps.subscribe", Vec::new())
        .fed_error(FEED, LinkError::ReadNotShared)
        .fed_error(CHOICES, LinkError::ReadNotShared);
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&recorder))],
            (WORKSHOP_BOX, "Test VM"),
        );
        s.show_page("Focus");
        s.show_alone(agent.to_owned());
        s.set_shown_root(group(agent));
    });
    wait(
        &mut w,
        "the paired catalog refusal in Cache",
        |rt| says(rt, CACHE, WORDS),
        |rt| format!("Cache says: {}", words_in(rt, CACHE)),
    );
    assert_eq!(
        w.rt.state.data.remote_feed(&agent).unwrap().state,
        FeedState::Refused(WORDS.into())
    );
    assert_eq!(recorder.answered(FEED), 1);

    w.rt.update(|s, _| {
        s.set_shown_root(Node::Group {
            id: 1,
            agent: agent.clone(),
            root: Box::new(Node::pane(CHAT, Component::Chat)),
        })
    });
    w.until(
        "Cache no longer followed and hosted model details available",
        |rt| {
            rt.state.data.remote_feed(&agent).is_none()
                && rt
                    .state
                    .data
                    .details_of(&agent)
                    .is_some_and(|details| details.head.is_some())
        },
    );
    w.rt.update(|s, tx| crate::dialog::model::open(s, &agent, tx));
    let notices = |rt: &Runtime<App>| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .collect()
    };
    wait(
        &mut w,
        "the paired catalog refusal in the model picker",
        |rt| notices(rt).iter().any(|text| text == WORDS),
        |rt| format!("Window says: {:?}", notices(rt)),
    );
    assert_eq!(recorder.answered(CHOICES), 1);

    recorder.replace_reply_when(FEED, json!({}), &step_page());
    w.rt.update(|s, tx| {
        crate::dialog::close(s, tx);
        s.set_shown_root(group(&agent));
    });
    w.until("a fresh read after Cache comes back into sight", |rt| {
        rt.state
            .data
            .remote_feed(&agent)
            .is_some_and(|steps| steps.state == FeedState::Live)
    });
    assert!(recorder.answered(FEED) >= 2);
}

/// Astrocyte on the paired computer refuses the Alfonso's stored steps: its
/// Cache pane says so in the words any failed read of them has, and its
/// steps are never asked of this computer.
#[test]
fn a_refused_read_of_a_paired_alfonsos_model_steps_shows_its_words() {
    let agent = focus_agent();
    let workshop = stored_home_computer(&agent);
    workshop.refuse_when(
        "usage.cache.steps",
        json!({}),
        br#"{"code": "forbidden", "message": "the caller is not admitted"}"#,
    );
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
        s.show_page("Focus");
        s.show_alone(agent.to_owned());
        s.set_shown_root(group(agent));
    });
    let refused = "This computer didn’t let this app read the model steps.";
    wait(
        &mut w,
        "the refusal's words in the Cache pane",
        |rt| says(rt, CACHE, refused),
        |rt| {
            let methods: Vec<String> = workshop.asked().into_iter().map(|a| a.method).collect();
            format!(
                "cache says: {}\nfeed: {:?}\nchat: {:?}\nasked: {methods:?}",
                words_in(rt, CACHE),
                rt.state
                    .data
                    .remote_feed(&agent)
                    .map(|feed| feed.state.clone()),
                rt.state.data.chat_of(&agent),
            )
        },
    );
    let asked = asked_for(&workshop, "usage.cache.steps", "session");
    assert_eq!(asked, [json!(format!("ses_stored_{agent}"))]);
    assert!(
        w.here
            .asked()
            .iter()
            .all(|asked| !asked.method.starts_with("usage.")),
        "{:?}",
        w.here.asked()
    );
}

/// A note of an Alfonso on a paired computer opens with its Dismiss and
/// Delete, whose command list and previews are read from that computer and
/// whose runs go there, never to this computer.
#[test]
fn a_paired_alfonsos_note_commands_go_to_its_computer() {
    use alfonso_core::wire::Op;
    use alfonso_core::wire::commands::{AppRunRequest, Commands};

    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let recorded =
        |op, params: Value| crate::source::magic_context::recorded_call(op, &params).unwrap();
    workshop.reply("notes.page", notes_page()).reply(
        "commands.list",
        recorded(Op::OccipitalCommandsList, json!({})),
    );
    for id in ["note_dismiss", "note_delete"] {
        workshop.reply_when(
            "commands.preview",
            json!({ "id": id }),
            recorded(Op::OccipitalCommandsPreview, json!({ "id": id })),
        );
    }
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
        s.show_page("Focus");
        s.show_alone(agent.to_owned());
        s.set_shown_root(group(agent));
        home_known(s, agent);
    });
    let remote_home = |rt: &Runtime<App>| {
        rt.state
            .panes
            .notes
            .lists
            .iter()
            .find(|(home, list)| home.place.is_some() && !list.rows().is_empty())
            .map(|(home, list)| (home.clone(), list.rows()[0].id))
    };
    wait(
        &mut w,
        "the paired computer's notes",
        |rt| remote_home(rt).is_some(),
        |rt| {
            let methods: Vec<String> = workshop.asked().into_iter().map(|a| a.method).collect();
            let homes: Vec<String> = rt
                .state
                .panes
                .notes
                .lists
                .keys()
                .map(|home| format!("{home:?}"))
                .collect();
            format!(
                "notes say: {}\nlists: {homes:?}\nasked: {methods:?}",
                words_in(rt, NOTES)
            )
        },
    );
    let (home, note) = remote_home(&w.rt).unwrap();
    let staged = home.clone();
    w.rt.update(move |s, _| {
        crate::magic_context::notes::dialog::stage(s, crate::state::FIRST, NOTES, &staged, note);
    });
    let previewed = |recorder: &Recorder, id: &str| {
        recorder
            .asked()
            .iter()
            .any(|asked| asked.method == "commands.preview" && asked.params["id"] == id)
    };
    w.until("both controls' previews from the paired computer", |_| {
        previewed(&workshop, "note_dismiss") && previewed(&workshop, "note_delete")
    });
    w.rt.update(move |s, _| {
        let window = s.windows.first_id();
        for params in [
            Commands::note_dismiss(&home.project, note).unwrap(),
            Commands::note_delete(&home.project, note).unwrap(),
        ] {
            let request = AppRunRequest::new(params, "version", "run");
            crate::source::magic_context::run_note(s, window, NOTES, request);
        }
    });
    let ran = |recorder: &Recorder| {
        let mut ran: Vec<String> = recorder
            .asked()
            .into_iter()
            .filter(|asked| asked.write && asked.method == "commands.run")
            .filter_map(|asked| Some(asked.params["id"].as_str()?.to_owned()))
            .collect();
        ran.sort();
        ran
    };
    w.until("both runs on the paired computer", |_| {
        ran(&workshop).len() == 2
    });
    assert_eq!(ran(&workshop), ["note_delete", "note_dismiss"]);
    assert!(
        w.here
            .asked()
            .iter()
            .all(|asked| !asked.method.starts_with("commands.")),
        "{:?}",
        w.here.asked()
    );
}

/// The bytes standard base64 `text` stands for, as a recorded byte range
/// gives them. The app has no base64 crate of its own.
fn from_base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::new();
    let (mut held, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        let value = ALPHABET
            .iter()
            .position(|letter| *letter == c)
            .expect("a base64 letter");
        held = (held << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    bytes
}
