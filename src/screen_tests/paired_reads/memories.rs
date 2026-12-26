//! The Memories and Dreamer panes of an Alfonso held on a paired computer,
//! and the Simulator's list for it: read from that computer's Magic Context,
//! never from this one's, and never said to be none. Nothing there can be
//! changed from here.

use alfonso_core::magic_context::panes::{change_there, not_connected};
use alfonso_core::views::{Axis, Child, Component, Extent, Node};

use super::remote_panes::{home_known, wait, words_in};
use super::*;

const MEMORIES: u64 = 2;
const DREAMER: u64 = 3;
/// The project the identity sample names for the Alfonso.
const PROJECT: &str = "served-project";
/// The words of the memory in the paired computer's pinned page.
const WORDS: &str = "The head is rebuilt only when the provider cache is already lost.";

/// The pinned reply `sample` of a paired computer's Magic Context, for the
/// Alfonso's project.
fn reply(sample: &str) -> Vec<u8> {
    let mut reply = json_of(sample)["response"].clone();
    let result = &mut reply["result"];
    for key in ["owner", "project"] {
        if result.get(key).is_some() {
            result[key] = json!(PROJECT);
        }
    }
    if let Some(rows) = result["memories"].as_array_mut() {
        for row in rows {
            row["owner"] = json!(PROJECT);
        }
        // One memory in the sample's one page; the rest isn't recorded.
        result.as_object_mut().unwrap().remove("next");
    }
    bytes(&reply)
}

/// The page of the kind the Alfonso's memory has, saying `words`.
fn page(words: &str) -> Vec<u8> {
    let read = reply(include_str!(
        "../../../fixtures/mc-app-read-samples-v41/fed-app-memories-page.json"
    ));
    let mut read: Value = serde_json::from_slice(&read).unwrap();
    read["result"]["memories"][0]["content"] = json!(words);
    bytes(&read)
}

fn stats() -> Vec<u8> {
    reply(include_str!(
        "../../../fixtures/mc-app-read-samples-v41/fed-app-memories-stats.json"
    ))
}

/// A computer that holds the Alfonso and answers for its memories.
fn workshop(agent: &str) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    recorder
        .reply("memories.stats", stats())
        .reply_when(
            "memories.page",
            json!({"category": "swe:architecture"}),
            page(WORDS),
        )
        .reply(
            "dreamer.status",
            reply(include_str!(
                "../../../fixtures/mc-app-read-samples-v41/fed-app-dreamer-status.json"
            )),
        )
        .reply(
            "dreamer.runs",
            reply(include_str!(
                "../../../fixtures/mc-app-read-samples-v41/fed-app-dreamer-runs.json"
            )),
        );
    recorder
}

/// A window on a group of the Alfonso's two panes, with the Alfonso held on
/// the workshop, whose link is `link`.
fn panes_over(link: Option<&Arc<Recorder>>) -> Paired {
    window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, link)],
            (WORKSHOP_BOX, "Workshop"),
        );
        s.show_page("Focus");
        s.show_alone(agent.to_owned());
        let part = |id, component| Child {
            node: Node::pane(id, component),
            size: Extent::Fr(1.),
        };
        s.set_shown_root(Node::Group {
            id: 1,
            agent: agent.to_owned(),
            root: Box::new(Node::Split {
                axis: Axis::Row,
                children: vec![
                    part(MEMORIES, Component::Memories),
                    part(DREAMER, Component::Dreamer),
                ],
            }),
        });
        home_known(s, agent);
    })
}

fn name(w: &Paired) -> String {
    w.rt.state.model.agent(&w.agent).unwrap().name.clone()
}

fn says(rt: &Runtime<App>, pane: u64, words: &str) -> bool {
    words_in(rt, pane).contains(words)
}

fn wait_for(w: &mut Paired, what: &str, pane: u64, words: &str) {
    let dump = |rt: &Runtime<App>| words_in(rt, pane);
    wait(w, what, |rt| says(rt, pane, words), dump);
}

/// The methods of Magic Context `recorder` was asked with.
fn asked(recorder: &Recorder) -> Vec<String> {
    let asked = recorder.asked().into_iter().map(|asked| asked.method);
    asked
        .filter(|method| method.starts_with("memories.") || method.starts_with("dreamer."))
        .collect()
}

#[test]
fn a_paired_fonsos_memories_and_upkeep_come_from_its_computer_and_only_read() {
    let agent = focus_agent();
    let workshop = workshop(&agent);
    let mut w = panes_over(Some(&workshop));
    wait_for(&mut w, "the memory there", MEMORIES, WORDS);
    let change = change_there("Workshop");
    // The upkeep there has no tasks: where the button to this computer's
    // Settings would stand, it says to change it there.
    wait_for(&mut w, "the upkeep there", DREAMER, &change);
    let settings = format!("mc-pane-{DREAMER}-dreamer-settings");
    assert!(crate::screen_tests::rect_of(&w.rt, &settings).is_none());
    for method in [
        "memories.stats",
        "memories.page",
        "dreamer.status",
        "dreamer.runs",
    ] {
        assert!(
            asked(&workshop).iter().any(|held| held == method),
            "{method}"
        );
    }
    assert_eq!(asked(&w.here), Vec::<String>::new());

    // A press shows the memory whole where it stands: the Memories page
    // shows this computer's memories, where its number is another's.
    assert!(!says(&w.rt, MEMORIES, &change));
    let card = format!("mc-pane-{MEMORIES}-memory-2");
    let at = crate::screen_tests::rect_of(&w.rt, &card).expect("the memory's card");
    crate::screen_tests::click(&mut w.rt, at);
    wait_for(&mut w, "the memory whole", MEMORIES, &change);
    assert_eq!(w.rt.state.view_of(crate::state::FIRST).id, "Focus");
    let sent = |recorder: &Recorder| {
        let asked = recorder.asked();
        asked
            .iter()
            .any(|asked| asked.method.starts_with("commands."))
    };
    assert!(!sent(&workshop) && !sent(&w.here));
}

/// The Alfonso's chat on its computer changed, so what is shown of it is read
/// again.
fn chat_changed(w: &mut Paired, agent: &str) {
    let (harness, session) = remote_home(agent);
    w.rt.update(|s, _| {
        s.data
            .read_context_again_there(vec![alfonso_core::wire::context::SessionRef {
                harness,
                runner: "broca".into(),
                session,
            }]);
        s.wake_for_poll();
    });
}

/// The chat there took a step: what is shown of its project is read again.
#[test]
fn a_paired_fonsos_memories_are_read_again_as_its_chat_changes() {
    let agent = focus_agent();
    let workshop = workshop(&agent);
    let mut w = panes_over(Some(&workshop));
    wait_for(&mut w, "the memory there", MEMORIES, WORDS);
    let before = asked(&workshop).len();
    chat_changed(&mut w, &agent);
    let dump = |_: &Runtime<App>| format!("{:?}", asked(&workshop));
    let more = |_: &Runtime<App>| asked(&workshop).len() >= before + 4;
    wait(&mut w, "the second reads", more, dump);
}

/// The link to its computer goes, and another takes its place, as after a
/// short drop. What was read stays on both panes all the while, the memory
/// shown whole too, and is read again over the new link. An answer over the
/// old one doesn't land, and all of it goes once the Fonso lives here.
#[test]
fn a_paired_fonsos_memories_and_upkeep_stay_while_its_link_is_replaced() {
    const PAGE: &str = "memories.page";
    const LATE: &str = "Said over the link that was replaced.";
    const NEWER: &str = "Said over the new link.";
    let kind = || json!({"category": "swe:architecture"});
    let pages = |recorder: &Recorder| {
        let asked = asked(recorder);
        asked.iter().filter(|method| *method == PAGE).count()
    };
    let on = (WORKSHOP_BOX, "Workshop");
    let agent = focus_agent();
    let first = workshop(&agent);
    let mut w = panes_over(Some(&first));
    wait_for(&mut w, "the memory there", MEMORIES, WORDS);
    let change = change_there("Workshop");
    wait_for(&mut w, "the upkeep there", DREAMER, &change);
    let card = format!("mc-pane-{MEMORIES}-memory-2");
    let at = crate::screen_tests::rect_of(&w.rt, &card).expect("the memory's card");
    crate::screen_tests::click(&mut w.rt, at);
    wait_for(&mut w, "the memory whole", MEMORIES, &change);
    let stays = |rt: &Runtime<App>, when: &str| {
        let memories = words_in(rt, MEMORIES);
        assert!(memories.contains(WORDS), "{when}: {memories}");
        assert!(memories.contains(&change), "{when}, not whole: {memories}");
        let upkeep = words_in(rt, DREAMER);
        assert!(upkeep.contains(&change), "{when}: {upkeep}");
    };

    // A read is under way over the link that goes.
    let before = pages(&first);
    first.hold_replies(PAGE);
    first.replace_reply_when(PAGE, kind(), &page(LATE));
    chat_changed(&mut w, &agent);
    w.until("the read under way", |_| pages(&first) > before);
    w.hold_elsewhere(&agent, &[(WORKSHOP, WORKSHOP_BOX, None)], on);
    w.until("the lost link", |rt| {
        stays(rt, "the link went");
        says(rt, MEMORIES, &not_connected("Workshop"))
    });

    let second = workshop(&agent);
    second.replace_reply_when(PAGE, kind(), &page(NEWER));
    for method in [PAGE, "memories.stats", "dreamer.status"] {
        second.hold_replies(method);
    }
    w.hold_elsewhere(&agent, &[(WORKSHOP, WORKSHOP_BOX, Some(&second))], on);
    w.until("the reads over the new link", |rt| {
        stays(rt, "another link stands");
        let asked = asked(&second);
        [PAGE, "memories.stats", "dreamer.status", "dreamer.runs"]
            .iter()
            .all(|method| asked.iter().any(|asked| asked == method))
    });
    first.release_replies(PAGE);
    w.idle();
    stays(&w.rt, "the old link answered");

    for method in [PAGE, "memories.stats", "dreamer.status"] {
        second.release_replies(method);
    }
    wait_for(&mut w, "what the new link says", MEMORIES, NEWER);
    let memories = words_in(&w.rt, MEMORIES);
    assert!(!memories.contains(WORDS) && !memories.contains(LATE));

    let held = |rt: &Runtime<App>| rt.state.data.magic_context.there.len();
    assert_eq!(held(&w.rt), 1, "one computer, read over one link");
    w.hold_here(&agent);
    w.until("nothing of a computer without a Fonso", |rt| held(rt) == 0);
}

#[test]
fn while_its_computer_isnt_connected_the_panes_say_where_the_memories_are() {
    let agent = focus_agent();
    let mut w = panes_over(None);
    let (name, why) = (name(&w), not_connected("Workshop"));
    assert_eq!(why, "Workshop isn’t connected right now.");
    let memories = format!("{name}’s memories are on Workshop and couldn’t be read. {why}");
    wait_for(&mut w, "where the memories are", MEMORIES, &memories);
    let upkeep = format!("Upkeep for {name} runs on Workshop and couldn’t be read. {why}");
    wait_for(&mut w, "where the upkeep runs", DREAMER, &upkeep);
    assert!(!says(&w.rt, MEMORIES, "No memories"));
    assert_eq!(asked(&w.here), Vec::<String>::new());
    assert_eq!(w.asked_here_about(&agent), Vec::<String>::new());
}

/// Its computer refuses the reads, or doesn't know the project: neither
/// says that there are no memories.
#[test]
fn a_computer_that_refuses_is_named_and_an_unknown_project_isnt_empty() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let refusal = |code: &str| bytes(&json!({"code": code, "message": "no"}));
    workshop
        .refuse_when("memories.stats", json!({}), &refusal("not_admitted"))
        .refuse_when("dreamer.status", json!({}), &refusal("not_admitted"))
        .refuse_when("dreamer.runs", json!({}), &refusal("not_admitted"));
    let mut w = panes_over(Some(&workshop));
    let name = name(&w);
    let memories = format!("{name}’s memories are on Workshop and couldn’t be read.");
    wait_for(&mut w, "the refusal", MEMORIES, &memories);
    assert!(!says(&w.rt, MEMORIES, "No memories"));

    let workshop = computer(&[&agent]);
    for method in ["memories.stats", "dreamer.status", "dreamer.runs"] {
        workshop.refuse_when(method, json!({}), &refusal("project_unknown"));
    }
    let mut w = panes_over(Some(&workshop));
    wait_for(&mut w, "the unknown project", MEMORIES, "on Workshop yet");
    assert!(!says(&w.rt, MEMORIES, "No memories"));
}

/// The Simulator lists every Fonso of the project, and asks each at home.
#[test]
fn the_simulator_ranks_a_paired_fonsos_memories_on_its_computer() {
    use alfonso_core::magic_context::place::{Destination, TITLE, Tab};
    use alfonso_core::magic_context::simulator::Who;

    let agent = focus_agent();
    let workshop = workshop(&agent);
    let ranked = json_of(include_str!(
        "../../../fixtures/mc-app-read-samples-v41/memories-fit-project-limit.json"
    ));
    let mut ranked = ranked["response"].clone();
    ranked["result"]["project"] = json!(PROJECT);
    workshop.reply("memories.fit", bytes(&ranked)).reply(
        "memories.get",
        reply(include_str!(
            "../../../fixtures/mc-app-read-samples-v41/fed-app-memories-get.json"
        )),
    );
    let mut w = panes_over(Some(&workshop));
    let picked = agent.clone();
    w.rt.update(move |s, tx| {
        s.show_view_in(s.windows.first_id(), crate::views::place_key(TITLE));
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(Destination::Project(PROJECT.into()), pages);
            view.select_tab(Tab::Simulator);
            view.simulator.pick(Who::Alfonso(picked));
        });
        s.wake_for_poll();
    });
    let head = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("mc-sim-band-head"))
            .and_then(|e| e.text)
    };
    let name = name(&w);
    let dump = |_: &Runtime<App>| format!("{:?}", asked(&workshop));
    let read = |rt: &Runtime<App>| head(rt).is_some_and(|head| head.starts_with(&name));
    wait(&mut w, "the ranking from there", read, dump);
    let here: Vec<_> = w.here.asked();
    assert!(!here.iter().any(|asked| asked.method == "memories.fit"));
}
