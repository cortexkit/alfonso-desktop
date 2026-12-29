//! A Fonso moves to Birch, a computer that Willow, this one, is paired with
//! and that Alfonso here can't read chats from: it isn't connected to Birch,
//! or Birch is off. What the chat had stays, a notice stands in place of its
//! message box, nothing goes out, and all of it is back with the link.

use alfonso_core::wire::computers::{Candidate, Candidates, Device, DeviceEvent, Inventory};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::paired_reads::{Paired, computer, drawn, window};
use super::{click, keyboard_at, labelled, physical_return, rect_of, settle, top_of, window_of};
use crate::chat::composer::words_key;
use crate::chat::moved_away::{button_key, notice_key};
use crate::source::moved_away::BIRCH;
use crate::state::{App, FIRST};
use crate::views::Component;

const DRAFT: &str = "When does the wheat go in?";

fn chat_pane(rt: &Runtime<App>) -> u64 {
    let root = &rt.state.view_of(FIRST).root;
    let mut panes = root.panes().into_iter();
    let chat = panes.find(|(_, component)| *component == Component::Chat);
    chat.expect("a chat").0
}

/// Birch as Connected Devices' watch and the account's list have it.
fn list_birch(s: &mut App, tunnel: &str) {
    s.data
        .apply_computer_devices(DeviceEvent::Snapshot(Inventory {
            name: Some("Willow".into()),
            devices: vec![Device {
                fingerprint: BIRCH[1].into(),
                name: Some(BIRCH[2].into()),
                class: "computer".into(),
                trust: Some("verified".into()),
                tunnel: tunnel.into(),
                ..Device::default()
            }],
            ..Inventory::default()
        }));
    let birch = Candidate {
        fingerprint: BIRCH[1].into(),
        name: BIRCH[2].into(),
        platform: "linux".into(),
        state: "paired".into(),
        online: None,
        last_seen_ms: None,
    };
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![birch],
        },
        Vec::new(),
    )));
}

/// A window whose Fonso has a chat here, with words typed and the keyboard in
/// the box.
fn typing() -> (Paired, u64) {
    let mut w = window();
    let agent = w.agent.clone();
    let id = agent.clone();
    w.rt.update(move |s, _| s.chat_draft(FIRST, &id).insert(DRAFT));
    settle(&mut w.rt, 2);
    let pane = chat_pane(&w.rt);
    let words = words_key(pane, &agent);
    assert!(rect_of(&w.rt, "send").is_some(), "the box is there");
    let field = words.clone();
    w.rt.update(move |_, tx| tx.focus(field, false));
    settle(&mut w.rt, 2);
    assert_eq!(*w.rt.state.windows.first().chat_typing, Some(pane));
    (w, pane)
}

/// The Fonso lives on Birch now, and Agents and Projects has no name for it.
fn moves(w: &mut Paired) {
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        s.data.scene_birch(Some(BIRCH[2]));
        s.data.scene_on_birch(&agent);
    });
}

fn title(w: &Paired) -> String {
    let name = &w.rt.state.agent(&w.agent).unwrap().name;
    format!("{name} lives on Birch now.")
}

fn draft(w: &Paired) -> String {
    w.rt.state.composer(&w.agent).unwrap().draft.message()
}

#[test]
fn an_incoming_chat_keeps_the_draft_but_never_queues_it() {
    let (mut w, pane) = typing();
    let agent = w.agent.clone();
    let name = agent.clone();
    w.rt.update(move |s, _| {
        s.data.scene_birch(Some(BIRCH[2]));
        let mut place = s.data.scene_on_birch(&name);
        place.moving = Some(alfonso_core::model::Moving {
            side: "receiver".into(),
            peer: Some(BIRCH[0].into()),
            peer_name: None,
        });
        s.data.places.by_agent.insert(name, place);
    });
    let note = "Moving from Birch. You can send when the move finishes.";
    w.until("the receiving computer's notice", |rt| drawn(rt, note));
    assert!(w.rt.state.chat_look(&agent).unwrap().draft_only);
    assert!(rect_of(&w.rt, &notice_key(pane)).is_none());
    assert!(rect_of(&w.rt, &words_key(pane, &agent)).is_some());
    let name = agent.clone();
    w.rt.update(move |s, tx| {
        s.chat_draft(FIRST, &name).insert(" Tomorrow?");
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        assert!(!s.chat_send(&name, false, "send", &format!("chat-{pane}"), false, tx));
    });
    settle(&mut w.rt, 2);
    assert_eq!(draft(&w), format!("{DRAFT} Tomorrow?"));
    assert!(w.rt.state.data.outbox.for_agent(&agent).next().is_none());
    let name = agent.clone();
    w.rt.update(move |s, _| {
        let place = s.data.places.by_agent.get_mut(&name).unwrap();
        place.moving = None;
        place.status = "held_here".into();
        place.holder_box = None;
    });
    w.until("the move has finished", |rt| {
        !drawn(rt, note)
            && rt
                .state
                .chat_look(&agent)
                .is_some_and(|look| !look.draft_only)
    });
    assert_eq!(draft(&w), format!("{DRAFT} Tomorrow?"));
    assert!(w.rt.state.data.outbox.for_agent(&agent).next().is_none());
}

#[test]
fn a_notice_as_high_as_its_words_takes_the_boxs_place_and_nothing_is_sent() {
    let (mut w, pane) = typing();
    let agent = w.agent.clone();
    let chat = w.rt.state.data.chat_of(&agent);
    assert!(chat.is_some());
    let boxed = rect_of(&w.rt, &crate::chat::pane::prompt_key(pane)).expect("the box");
    moves(&mut w);
    w.until("the notice", |rt| rect_of(rt, &notice_key(pane)).is_some());
    settle(&mut w.rt, 2);
    assert!(drawn(&w.rt, &title(&w)));
    assert!(drawn(
        &w.rt,
        "Connect Alfonso to Birch to go on with this chat."
    ));
    // It stands where the box ended, and is as high as its two lines with
    // the same room over and under them.
    let notice = rect_of(&w.rt, &notice_key(pane)).unwrap();
    assert_eq!([notice[0], notice[2]], [boxed[0], boxed[2]]);
    assert!((notice[1] + notice[3] - (boxed[1] + boxed[3])).abs() < 0.6);
    let line = |words: &str| {
        let elements = w.rt.elements();
        let found = elements
            .iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words));
        found.unwrap_or_else(|| panic!("{words:?} is drawn")).rect
    };
    let first = line(&title(&w));
    let last = line("Connect Alfonso to Birch to go on with this chat.");
    // The border takes a point of its own at each edge.
    let room = crate::chat::moved_away::INSET + 1.;
    assert!(
        (first[1] - notice[1] - room).abs() < 0.6,
        "{first:?} {notice:?}"
    );
    let under = notice[1] + notice[3] - (last[1] + last[3]);
    assert!((under - room).abs() < 0.6, "{last:?} {notice:?}");
    // Its button says where it leads.
    let button = labelled(&w.rt, "Connect to Birch…");
    assert_eq!(button, rect_of(&w.rt, &button_key(pane)));
    assert!(rect_of(&w.rt, "send").is_none(), "no box is left");
    assert!(rect_of(&w.rt, "attach").is_none());

    // The keyboard went to the button, and no key writes or sends.
    assert_eq!(keyboard_at(&w.rt), Some(button_key(pane)));
    let key = |w: &mut Paired, key: Key, mods: Mods| {
        w.rt.key(KeyEvent { key, mods });
        w.rt.frame(0.);
    };
    let shortcut = Mods {
        cmd: true,
        ..Mods::default()
    };
    let shifted = Mods {
        shift: true,
        ..shortcut
    };
    let to_pane = crate::holder::pane_key(pane);
    for at in [button_key(pane), to_pane.clone()] {
        let focus = at.clone();
        w.rt.update(move |_, tx| tx.focus(focus, false));
        settle(&mut w.rt, 1);
        key(&mut w, Key::Text("/".into()), Mods::default());
        key(&mut w, Key::Text("q".into()), Mods::default());
        key(&mut w, Key::Command('m'), shifted);
        key(&mut w, Key::Command('a'), shifted);
        key(&mut w, Key::Enter, shortcut);
        key(&mut w, Key::Enter, shifted);
    }
    // Return in the chat, which goes to the box where there is one.
    w.rt.update(move |_, tx| tx.focus(to_pane, false));
    settle(&mut w.rt, 1);
    key(&mut w, Key::Enter, Mods::default());
    settle(&mut w.rt, 1);
    assert_eq!(keyboard_at(&w.rt), Some(button_key(pane)));

    // Nor does a send that was pressed before the box went.
    let (id, sent) = (agent.clone(), std::rc::Rc::new(std::cell::Cell::new(true)));
    let went = sent.clone();
    w.rt.update(move |s, tx| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        went.set(s.chat_send(&id, false, "send", &format!("chat-{pane}"), false, tx));
    });
    assert!(!sent.get());
    assert_eq!(w.rt.state.chat_withholds(&agent, &[]), Some(title(&w)));
    assert!(w.rt.state.data.outbox.for_agent(&agent).next().is_none());
    assert!(!w.here.asked().iter().any(|asked| asked.write));
    assert_eq!(draft(&w), DRAFT);

    // Its session is named by no list any more, and the chat stays its own.
    w.rt.update(|s, _| {
        let id = s.windows.first().focus.clone();
        s.data.residences.rows.get_mut(&*id).unwrap().residence = None;
    });
    settle(&mut w.rt, 1);
    assert_eq!(w.rt.state.data.chat_of(&agent), chat);
}

#[test]
fn the_box_and_its_words_come_back_with_the_link() {
    let (mut w, pane) = typing();
    let agent = w.agent.clone();
    moves(&mut w);
    w.until("the notice", |rt| rect_of(rt, &notice_key(pane)).is_some());
    assert!(rect_of(&w.rt, "send").is_none());
    // The app is connected to Birch, first with no answer from it yet.
    let there = computer(&[&agent]);
    for link in [None, Some(there.link())] {
        let ready = link.is_some();
        w.rt.update(move |s, _| {
            let link = (BIRCH[1].to_owned(), link);
            s.data.links.stand_in(&[(BIRCH[1], BIRCH[0])], [link]);
        });
        settle(&mut w.rt, 2);
        if !ready {
            // A moment without one says nothing, and then where it hangs.
            for _ in 0..3 {
                w.rt.frame(1.);
            }
            w.until("that Birch is off", |rt| {
                drawn(rt, "Birch isn\u{2019}t connected right now.")
            });
            assert!(drawn(&w.rt, &title(&w)));
            assert!(rect_of(&w.rt, &button_key(pane)).is_none());
            assert_eq!(keyboard_at(&w.rt), Some(crate::holder::pane_key(pane)));
        }
    }
    w.until("the box", |rt| rect_of(rt, "send").is_some());
    assert!(rect_of(&w.rt, &notice_key(pane)).is_none());
    assert_eq!(draft(&w), DRAFT);
    assert!(drawn(&w.rt, DRAFT));
}

#[test]
fn open_computers_opens_the_page_at_that_computers_row() {
    for by_key in [false, true] {
        let (mut w, pane) = typing();
        moves(&mut w);
        w.rt.update(|s, _| list_birch(s, "established"));
        let button = button_key(pane);
        w.until("the button", |rt| rect_of(rt, &button).is_some());
        settle(&mut w.rt, 2);
        if by_key {
            assert_eq!(keyboard_at(&w.rt), Some(button));
            physical_return(&mut w.rt);
        } else {
            let at = rect_of(&w.rt, &button).unwrap();
            click(&mut w.rt, at);
        }
        settle(&mut w.rt, 4);
        assert_eq!(w.rt.state.view_of(FIRST).title(), "Computers");
        let open = w.rt.elements().into_iter().find(|e| {
            e.expanded == Some(true)
                && !e.exiting
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Birch"))
        });
        assert!(open.is_some(), "Birch's row is open");
        assert!(!w.here.asked().iter().any(|asked| asked.write));
    }
}

/// A computer that neither module names, and one whose name comes later.
#[test]
fn a_computer_without_a_name_reads_as_a_sentence_until_its_name_comes() {
    let (mut w, pane) = typing();
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        s.data.scene_on_birch(&agent);
    });
    w.until("the notice", |rt| rect_of(rt, &notice_key(pane)).is_some());
    assert!(drawn(&w.rt, " lives on another computer now."));
    assert!(drawn(
        &w.rt,
        "Connect Alfonso to that computer to go on with this chat."
    ));
    w.rt.update(|s, _| s.data.scene_birch(Some(BIRCH[2])));
    settle(&mut w.rt, 2);
    assert!(drawn(&w.rt, &title(&w)));
    assert!(!drawn(&w.rt, "another computer"));
}

#[test]
fn a_pairing_is_no_proof_that_the_fonso_still_belongs_to_that_computer() {
    let (mut w, pane) = typing();
    let agent = w.agent.clone();
    let there = computer(&[&agent]);
    let link = there.link();
    w.rt.update(move |s, _| {
        s.data.scene_birch(Some(BIRCH[2]));
        s.data
            .links
            .stand_in(&[(BIRCH[1], BIRCH[0])], [(BIRCH[1].into(), Some(link))]);
        s.data.scene_on_birch(&agent);
        s.data.places.by_agent.get_mut(&agent).unwrap().holder_box = None;
    });
    w.until("the unconfirmed location", |rt| {
        drawn(rt, "until CortexKit confirms which computer")
    });
    assert!(drawn(&w.rt, "lives on another computer now."));
    assert!(rect_of(&w.rt, &button_key(pane)).is_none());
    assert!(rect_of(&w.rt, "send").is_none());
    assert_eq!(draft(&w), DRAFT);
    assert!(!w.here.asked().iter().any(|asked| asked.write));
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        s.data.scene_on_birch(&agent);
    });
    w.until("the confirmed pairing", |rt| rect_of(rt, "send").is_some());
    assert!(rect_of(&w.rt, &notice_key(pane)).is_none());
    assert_eq!(draft(&w), DRAFT);
}

/// The rail's line of a Fonso, on Fleet too, whose cards name no computer:
/// Connected Devices' name where Agents and Projects gives none, once it
/// comes, and after a rename.
#[test]
fn the_rail_names_a_moved_fonsos_computer_and_follows_a_rename() {
    let mut w = window();
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        s.data.scene_on_birch(&agent);
    });
    w.idle();
    let lines = |rt: &Runtime<App>, words: &str| {
        let elements = rt.elements().into_iter();
        elements
            .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
            .count()
    };
    assert_eq!(lines(&w.rt, "Another computer"), 1, "the rail's line");
    for name in [BIRCH[2], "Alder"] {
        w.rt.update(move |s, _| s.data.scene_birch(Some(name)));
        settle(&mut w.rt, 2);
        assert_eq!(lines(&w.rt, name), 1, "the rail says {name}");
    }
    w.rt.update(|s, tx| s.open_view("Fleet", tx));
    settle(&mut w.rt, 3);
    assert_eq!(lines(&w.rt, "Alder"), 1, "the rail beside Fleet");
    assert_eq!(lines(&w.rt, "Another computer"), 0);
}

/// Nobody here knows what the Fonso does there, so nothing says that it works
/// or for how long, and no message of the person's claims to wait for its turn.
/// The one that waits for Birch says so and offers nothing that would send it.
#[test]
fn a_moved_fonsos_page_says_nothing_of_what_it_does_now() {
    let show = |name: &str| {
        let scenes = crate::scene_table::picture_scenes();
        let show = scenes.iter().find(|(held, _)| *held == name).unwrap().1;
        let mut rt = window_of((1280., 900.));
        rt.update(|s, _| show(s));
        settle(&mut rt, 4);
        rt
    };
    // The same page while the Fonso is here.
    let here = show("focus");
    assert!(top_of(&here, "Working").is_some(), "its chat works");
    for (name, waits) in [
        (
            "focus-moved-away",
            "Waits until Alfonso is connected to Birch",
        ),
        ("focus-moved-away-off", "Waits until Birch is connected"),
        (
            "focus-moved-away-unconfirmed",
            "Waiting for the chat’s location",
        ),
    ] {
        let rt = show(name);
        assert!(top_of(&rt, waits).is_some(), "{name}: {waits}");
        assert!(
            rect_of(&rt, "now").is_none(),
            "{name}: no line that it works"
        );
        for element in rt.elements().into_iter().filter(|e| !e.exiting) {
            for words in [element.text, element.label].into_iter().flatten() {
                let claims = [
                    "Working",
                    "Queued: sends",
                    "Send now",
                    "Try now",
                    "2 m 14 s",
                ];
                let claim = claims.iter().find(|claim| words.contains(**claim));
                assert!(claim.is_none(), "{name}: {words:?}");
            }
        }
    }
}

/// Beside the button where both fit, and over it where they don't: the words
/// never break into a narrow column.
#[test]
fn the_notices_button_goes_under_its_words_where_they_dont_fit_side_by_side() {
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "focus-moved-away")
        .unwrap()
        .1;
    for (size, beside) in [((1280., 900.), true), ((1000., 760.), false)] {
        let mut rt = window_of(size);
        rt.update(|s, _| show(s));
        settle(&mut rt, 4);
        let pane = chat_pane(&rt);
        let notice = rect_of(&rt, &notice_key(pane)).unwrap();
        let button = rect_of(&rt, &button_key(pane)).unwrap();
        let elements = rt.elements();
        let line = elements
            .iter()
            .find(|e| {
                let words = e.text.as_deref().unwrap_or_default();
                !e.exiting && words.starts_with("Connect Alfonso to Birch")
            })
            .unwrap()
            .rect;
        assert_eq!(line[0] + line[2] <= button[0], beside, "{size:?}");
        if beside {
            assert!(line[3] < 24., "one line: {line:?}");
            let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.;
            assert!((middle(button) - middle(notice)).abs() < 1.);
        } else {
            assert!(button[1] >= line[1] + line[3] + 7., "{line:?} {button:?}");
            assert_eq!(button[0], line[0]);
            assert!(line[3] < 40., "two lines at most: {line:?}");
        }
    }
}

/// A turn that ran, and two messages that stood in line behind it, one of them
/// sent from another device, when the Fonso moved: the chat stays as it was
/// last read, and says of all of it no more than that.
#[test]
fn a_turn_and_a_queued_message_of_a_moved_fonso_are_only_what_was_last_read() {
    use alfonso_core::wire::outbox::{SendState, new_sent};

    // Messages that stand alike share one line in sight, and each is spoken
    // with it.
    let spoken = |rt: &Runtime<App>, says: &str| {
        let tree = rt.accessibility_tree();
        let labels = tree.nodes.iter().filter_map(|(_, node)| node.label());
        labels.filter(|label| label.contains(says)).count()
    };
    let (mut w, pane) = typing();
    let agent = w.agent.clone();
    let id = agent.clone();
    w.rt.update(move |s, _| {
        s.chats.remove(&id);
        let key = crate::chat::scenes::running_turn(s, &id);
        let now = s.model.now;
        let words = "And the oats?".to_owned();
        let mut sent = new_sent(&id, &key, words, Vec::new(), now, false, None);
        sent.state = SendState::Taken;
        s.data.outbox.sent.push(sent);
        let from_the_phone = crate::chat::scenes::queued(include_bytes!(
            "../../fixtures/phone-reader-send-held-v1/06-page-taken.json"
        ));
        s.data
            .hold_chat_page(&key, &crate::chat::scenes::running_page());
        s.data.chat_waits(&key, &[from_the_phone]);
    });
    w.until("its turn", |rt| {
        rect_of(rt, "now").is_some() && spoken(rt, "Queued: sends when") == 2
    });
    moves(&mut w);
    w.until("the notice", |rt| rect_of(rt, &notice_key(pane)).is_some());
    w.until("the last known words of both", |rt| {
        spoken(rt, "Queued when Alfonso last read this chat") == 2
    });
    settle(&mut w.rt, 2);
    assert!(rect_of(&w.rt, "now").is_none());
    for claim in ["Queued: sends when", "Send now"] {
        let elements = w.rt.elements();
        let found = elements
            .iter()
            .find(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(claim)));
        assert!(found.is_none(), "{claim}: {:?}", found.map(|e| &e.path));
    }
}

/// Panes with nothing of the session say where the Fonso is, and none that it
/// has no session, or that it reads for good.
#[test]
fn the_panes_about_its_session_say_where_it_is() {
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "focus-moved-away")
        .unwrap()
        .1;
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| show(s));
    settle(&mut rt, 4);
    let root = &rt.state.view_of(FIRST).root;
    let about: Vec<_> = root
        .panes()
        .into_iter()
        .map(|(_, component)| component)
        .filter(|component| {
            use Component as C;
            matches!(
                component,
                C::Alfonso
                    | C::Board
                    | C::Asks
                    | C::Work
                    | C::Timeline
                    | C::Cache
                    | C::Context
                    | C::Breakdown
                    | C::Notes
            )
        })
        .collect();
    assert!(about.len() >= 7, "{about:?}");
    let said = rt.elements().into_iter();
    let said = said
        .filter(|e| !e.exiting && e.text.as_deref() == Some("On Birch"))
        .count();
    assert_eq!(said, about.len(), "{about:?}");
    for words in [
        "This Fonso has no session to read.",
        "Reading\u{2026}",
        "Reading the board\u{2026}",
        "No lanes yet",
    ] {
        assert!(top_of(&rt, words).is_none(), "{words}");
    }
}
