//! A quick session's Chat beside a Fonso's, part by part: the same messages
//! drawn in one window, in panes of one place and size, at one level and
//! width. Everything either draws is measured from its pane's corner and
//! compared in the order it is drawn, with its words, type, colours, corners
//! and what a screen reader is told of it, and so is every stop of the
//! keyboard.
//!
//! What a session's Chat has that a Fonso's doesn't, or the other way
//! round, is named in [`without_the_session`] and [`without_the_fonso`], and
//! nowhere else: whatever else differs fails. The session's name and actions
//! stand in its header. A Fonso's name, colour and picture don't stand in
//! the session's chat, nor the sentence that says whose next message the
//! model answers. And the session's Stop is a stop of the keyboard, where a
//! Fonso's turn is stopped by keyboard from its Working line.

use alfonso_chat::list::sample::Sample;
use alfonso_core::chat_levels::{Detail, Level, Width};
use alfonso_core::menus::PaneAction;
use alfonso_core::views::{Component, Extent, Node, column, row};
use rune::{Color, ResolvedTextStyle};

use super::quick_chat::{Album, chat_page, dictation, sample_page};
use super::quick_personas::SIZES;
use super::*;
use crate::chat::chat_ref::ChatRef;
use crate::chat::composer::chat_words_key;
use crate::chat::quick::{ACTIONS, IDENTITY, MORE};
use crate::holder::pane_key;
use crate::screen_tests::paired_reads::live_sample_fleet;
use crate::screen_tests::sessions_rail::chat::readers::{arrange, tabbed};
use crate::screen_tests::sessions_rail::chat::{back, pane, visit};
use crate::screen_tests::window_of;
use crate::source::quick_sessions::area;
use crate::source::quick_sessions::chats::{details, set_level};
use crate::state::FIRST;
use crate::ui::accent;
use crate::views::NodeView as _;

/// The pane the page has its Chat in.
pub(super) const CHAT: u64 = 40;

/// The page both are drawn from: the Chat with the context map behind its
/// tab, and two more panes a session can have.
fn panes() -> Node {
    row(vec![
        (
            tabbed(CHAT, &[Component::Chat, Component::ContextMap]),
            Extent::Fr(2.),
        ),
        (
            column(vec![
                (Node::pane(41, Component::Context), Extent::Px(48.)),
                (Node::pane(42, Component::Breakdown), Extent::Fr(1.)),
            ]),
            Extent::Fr(1.),
        ),
    ])
}

/// One thing a pane draws.
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    path: String,
    key: String,
    role: &'static str,
    text: Option<String>,
    label: Option<String>,
    help: Option<String>,
    /// Where it stands, from the pane's corner, and its size.
    rect: [f32; 4],
    inset: [f32; 4],
    style: Option<ResolvedTextStyle>,
    fill: Option<Color>,
    border: Option<Color>,
    ink: Option<Color>,
    radius: f32,
    opacity: f32,
    cut: bool,
    /// Whether the keyboard can stop at it.
    stop: bool,
}

impl Drawn {
    fn under(&self, key: &str) -> bool {
        self.path.contains(&format!("/{key}"))
    }
}

/// How wide the light is that sweeps over the words of the chat's last line.
/// Where it stands is a matter of when the frame was drawn.
const SWEEP: f32 = 160.;

/// All that pane `pane` draws, in order, but for what has no size and takes
/// no key: such a part only makes room.
fn drawn(rt: &Runtime<App>, pane: u64) -> Vec<Drawn> {
    let all = rt.elements();
    let sheet = all
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&pane_key(pane)))
        .expect("the pane drawn");
    let (path, [x, y, ..]) = (sheet.path.clone(), sheet.rect);
    all.iter()
        .filter(|e| !e.exiting && !e.virtual_extent && e.path.starts_with(&path))
        .filter(|e| e.focusable || (e.rect[2] > 0. && e.rect[3] > 0.))
        .map(|e| {
            let sweeps = e.path.contains("/now/") && e.key.is_none() && e.rect[2] == SWEEP;
            Drawn {
                path: e.path[path.len()..].to_owned(),
                key: e.key.clone().unwrap_or_default(),
                role: e.role,
                text: e.text.clone(),
                label: e.label.clone(),
                help: e.help.clone(),
                rect: [
                    if sweeps { 0. } else { e.rect[0] - x },
                    e.rect[1] - y,
                    e.rect[2],
                    e.rect[3],
                ],
                inset: e.inset,
                style: e.text_style.clone(),
                fill: e.effective_fill,
                border: e.border_color,
                ink: e.text_color,
                radius: e.radius,
                opacity: e.opacity,
                cut: e.text_cut,
                stop: e.focusable && !e.disabled && !e.inert,
            }
        })
        .collect()
}

/// How `session` differs from `fonso`, a line for each part. Places and
/// sizes may differ by the point a length is rounded to, and nothing else.
fn differences(fonso: &[Drawn], session: &[Drawn]) -> Vec<String> {
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1.);
    let mut found = Vec::new();
    if fonso.len() != session.len() {
        found.push(format!("{} parts, {} parts", fonso.len(), session.len()));
    }
    for (one, other) in fonso.iter().zip(session) {
        let mut rounded = other.clone();
        if near(one.rect, other.rect) {
            rounded.rect = one.rect;
        }
        if near(one.inset, other.inset) {
            rounded.inset = one.inset;
        }
        // Their paths and keys name the pane, the chat and the message box.
        rounded.path.clone_from(&one.path);
        rounded.key.clone_from(&one.key);
        if rounded != *one {
            found.push(format!("{one:?}\n    {other:?}"));
        }
    }
    found
}

/// The room the session's actions take at the end of its header: the button
/// and the gap before it.
const ACTIONS_ROOM: f32 = 32.;

/// What the session draws, less what only a session's Chat has: its name
/// after the tabs, and its actions, for which the detail control before them
/// makes room.
fn without_the_session(session: Vec<Drawn>) -> Vec<Drawn> {
    let trigger = "chat-detail-anchor-";
    let right = |part: &Drawn| part.rect[0] + part.rect[2];
    let more = session.iter().find(|part| part.key == MORE);
    let detail = session.iter().find(|part| part.key.starts_with(trigger));
    let (more, detail) = (more.expect("actions"), detail.expect("the detail control"));
    assert_eq!(right(more) - right(detail), ACTIONS_ROOM);
    assert!(session.iter().any(|part| part.key == IDENTITY), "no name");
    session
        .into_iter()
        .filter(|part| !part.under(IDENTITY) && !part.under(MORE))
        .map(|mut part| {
            if part.under(trigger) {
                part.rect[0] += ACTIONS_ROOM;
            }
            part
        })
        .collect()
}

/// What the page's Fonso draws, less what only a Fonso's Chat has, as a
/// session's has it instead.
fn without_the_fonso(rt: &Runtime<App>, agent: &str, fonso: Vec<Drawn>) -> Vec<Drawn> {
    let s = &rt.state;
    let agent = s.model.agent(agent).expect("the Fonso");
    let p = &s.palette;
    let own = p.reply_bubble(accent(Some(agent), p));
    // Its picture beside what it does now is a plain disc, with nothing on it.
    let picture = fonso
        .iter()
        .find(|part| part.under("now/") && part.radius == 12.)
        .map(|part| part.path.clone());
    let on_it = |part: &Drawn| {
        let picture = picture.as_ref().map(|path| format!("{path}/"));
        picture.is_some_and(|path| part.path.starts_with(&path))
    };
    // Its message box stands in a column with the line that says when the Fonso
    // moves to another program, whose place is always there. A session never
    // moves.
    let up = |path: &str| path.rsplit_once('/').map(|(over, _)| over.to_owned());
    let moves = fonso
        .iter()
        .find(|part| part.key.starts_with("prompt-") && part.key != "prompt-words")
        .and_then(|part| up(&up(&part.path)?));
    fonso
        .into_iter()
        .filter(|part| !on_it(part) && Some(&part.path) != moves.as_ref())
        .map(|mut part| {
            if Some(&part.path) == picture.as_ref() {
                part.fill = Some(crate::chat::draw::Tones::of(p).hover);
                part.border = None;
                part.inset = [0.; 4];
            }
            // A reply's bubble is a pale wash of its colour.
            if part.under("said-") && part.key == "message-bubble" {
                assert_eq!(part.fill, Some(own));
                part.fill = Some(p.reply_bubble(accent(None, p)));
            }
            for (with, without) in [("Message", "Message"), ("Chat with", "Chat")] {
                if part.label == Some(format!("{with} {}", agent.name)) {
                    part.label = Some(without.to_owned());
                }
            }
            if part.key == "model" {
                part.help = None;
            }
            if part.key == "stop" {
                assert!(!part.stop);
                part.stop = true;
            }
            part
        })
        .collect()
}

/// The stops of the keyboard among `drawn`, in order, each by its role and
/// label.
fn stops(drawn: &[Drawn]) -> Vec<(&'static str, &str)> {
    let stops = drawn.iter().filter(|part| part.stop);
    stops
        .map(|part| (part.role, part.label.as_deref().unwrap_or_default()))
        .collect()
}

/// Has the clock the chat's last line counts by stand still at `at`, for
/// `agent`'s chat, or the session's.
fn arrived(rig: &mut Rig, at: i64, agent: Option<&str>) {
    let of_a_fonso = agent.is_some();
    rig.rt.update(move |s, _| {
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(at)));
        if of_a_fonso {
            s.draw_chat_lists();
        }
    });
    rig.frames(3);
}

/// Writes `words` in the message box keyed `field`, and leaves it.
fn write(rig: &mut Rig, field: String, words: &str) {
    rig.rt.update(move |_, tx| tx.focus(field, true));
    rig.frames(2);
    rig.rt.key(KeyEvent {
        key: Key::Text(words.into()),
        mods: Mods::default(),
    });
    rig.frames(2);
    rig.rt.update(|_, tx| tx.blur());
    rig.frames(3);
}

/// The page's Fonso, which holds `sample` as its own chat, answered by the
/// session's model, and whose Chat the window shows alone.
fn a_fonsos(rig: &mut Rig, mut sample: Value) -> String {
    let model = &visit(&rig.rt).known.as_ref().unwrap().model;
    sample["result"]["model"] = json!({"provider": model.provider, "model": model.model});
    back(&mut rig.rt);
    let s = &rig.rt.state;
    let (_, agent) = s.view_of(FIRST).root.pane_subject(CHAT).unwrap();
    let agent = agent.to_owned();
    let key = s.data.chat_of(&agent).expect("its chat");
    let list = Sample::of_page(&sample);
    rig.rt.update(move |s, tx| {
        s.data.hold_chat_list(&key, &list);
        crate::layout_mode::pane_action(s, CHAT, PaneAction::Zoom, tx);
    });
    rig.settle();
    agent
}

/// The levels compared, with the width of the chat's column.
const DETAILS: [(Level, Width); 5] = [
    (Level::Conversation, Width::Comfortable),
    (Level::Activity, Width::Comfortable),
    (Level::Work, Width::Comfortable),
    (Level::Everything, Width::Comfortable),
    (Level::Work, Width::Wide),
];

/// What one showing of a Chat gave: where its pane stood, and what it drew
/// at each of [`DETAILS`], and at the last of them with words in its box.
struct Seen {
    pane: [f32; 4],
    drawn: Vec<Vec<Drawn>>,
}

/// Puts the chat a test looks at at a level and a width.
pub(super) type Show<'a> = &'a mut dyn FnMut(&mut Rig, Level, Width);

/// Everything [`Seen`] of the Chat in pane `pane`, whose message box's words
/// are keyed `field`.
fn look(rig: &mut Rig, pane: u64, field: String, show: Show) -> Seen {
    let mut seen = Vec::new();
    for (level, width) in DETAILS {
        show(rig, level, width);
        seen.push(drawn(&rig.rt, pane));
    }
    write(rig, field, "Thanks.");
    let (level, width) = DETAILS[DETAILS.len() - 1];
    show(rig, level, width);
    seen.push(drawn(&rig.rt, pane));
    Seen {
        pane: rect_of(&rig.rt, &pane_key(pane)).unwrap(),
        drawn: seen,
    }
}

/// What `look` gives of both Chats, the session's first and then the page's
/// Fonso's, each alone in the room beside the rail of one window of `size`,
/// with a reply running when `busy`. The Fonso's runner takes messages the
/// ways `modes` say. Both offer files and the microphone. `then` is given
/// both, with the Fonso's id.
pub(super) fn both<T>(
    size: (u32, u32),
    busy: bool,
    modes: &[&str],
    mut look: impl FnMut(&mut Rig, u64, String, Show) -> T,
    then: impl FnOnce(&Rig, &str, T, T),
) {
    chat_page(size, false, busy, |rig, chat, _| {
        let made_at = *rig.rt.state.arrival_clock;
        let mut sample = sample_page(rig.rt.state.model.now, busy);
        sample["result"]["sender"]["modes"] = json!(modes);
        let recorded = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/phone-reader-quick-session-v2/model-runner-02-details.json");
        let files_too = details::decode(&std::fs::read(recorded).unwrap()).unwrap();
        // The stand-in daemon says it has no Fonsos, so the sample's come
        // back here.
        let agents = window_of((400., 400.)).state.model.agents.clone();
        let held = chat.clone();
        rig.rt.update(move |s, _| {
            s.model.agents = agents;
            live_sample_fleet(s);
            s.live.as_ref().unwrap().queue_for_test(|_| {});
            s.data.quick_sessions.chats.set_details(&held, files_too);
        });
        arrange(rig, panes());
        rig.settle();
        dictation(rig);
        let session = pane(&rig.rt);
        rig.rt.update(move |s, tx| {
            let at = area::visit(s, FIRST).unwrap().at();
            assert!(area::toggle_zoom(s, FIRST, at, session));
            tx.blur();
        });
        rig.frames(4);
        let field = chat_words_key(session, ChatRef::Quick(chat));
        let of_the_session = look(rig, session, field, &mut |rig, level, width| {
            let chat = chat.clone();
            rig.rt.update(move |s, _| {
                set_level(s, FIRST, &chat, level);
                area::change(s, FIRST, |visit| {
                    visit.width = width;
                    true
                });
            });
            arrived(rig, made_at, None);
        });

        let agent = a_fonsos(rig, sample);
        let field = chat_words_key(CHAT, ChatRef::Agent(&agent));
        let of_the_fonso = look(rig, CHAT, field, &mut |rig, level, width| {
            let level = Some(level);
            rig.rt.update(move |s, tx| {
                s.set_chat_detail(FIRST, CHAT, Detail { level, width });
                tx.blur();
            });
            arrived(rig, made_at, Some(&agent));
        });
        then(rig, &agent, of_the_session, of_the_fonso);
    });
}

/// At the three window sizes and in the least window, where the chat keeps
/// less room at its sides: at rest and with a reply running, at every level,
/// in a wider column, and with words in the box. The stops of the keyboard
/// come in one order with the same roles and names, the session's actions
/// after the detail control and its Stop in Send's place besides.
#[test]
fn a_sessions_chat_is_drawn_as_a_fonsos_but_for_what_is_named_here() {
    for (size, busy) in [
        (SIZES[0], false),
        (SIZES[1], false),
        (SIZES[1], true),
        (SIZES[2], true),
        ((720, 640), true),
    ] {
        both(
            size,
            busy,
            &["idle_start"],
            look,
            |rig, agent, session, fonso| {
                let case = format!("{size:?}, busy {busy}");
                assert_eq!(session.pane, fonso.pane, "{case}: the panes' places");
                let stop = alfonso_core::wire::stop::StopControl::Ready.label();
                for (at, drawn) in session.drawn.iter().enumerate() {
                    let written = at == DETAILS.len();
                    let last = if busy && !written { stop } else { "Send" };
                    let mut expected = vec![
                        ("group", "Chat"),
                        ("tab", "Chat"),
                        ("tab", "Context map"),
                        ("radio", "Conversation"),
                        ("radio", "Activity"),
                        ("radio", "Work"),
                        ("radio", "Everything"),
                        ("button", "Chat detail"),
                        ("button", ACTIONS),
                        ("textbox", "Message"),
                        ("button", "Attach files"),
                        ("button", alfonso_core::voice::MICROPHONE),
                        ("button", last),
                    ];
                    // A narrow pane leaves out the level's name.
                    if session.pane[2] < 520. {
                        expected.retain(|(_, label)| *label != "Chat detail");
                    }
                    assert_eq!(stops(drawn), expected, "{case}, {at}");
                }
                let states = DETAILS.map(|detail| format!("{detail:?}"));
                let states = states.into_iter().chain(["with words".to_owned()]);
                for ((state, session), fonso) in states.zip(session.drawn).zip(fonso.drawn) {
                    assert!(session.len() > 30, "{case}, {state}: {session:?}");
                    let fonso = without_the_fonso(&rig.rt, agent, fonso);
                    let found = differences(&fonso, &without_the_session(session));
                    assert!(found.is_empty(), "{case}, {state}:\n{}", found.join("\n"));
                }
            },
        );
    }
}

/// A Fonso whose runner lets a message join the running turn keeps room
/// before Send for the control that sends after the turn. A session's
/// message never joins one, so its box has no such room, and only what
/// stands before Send moves by it.
#[test]
fn a_fonso_that_takes_words_into_its_turn_keeps_room_for_one_more_control() {
    const ROOM: f32 = 38.;
    both(
        SIZES[1],
        false,
        &["steer", "idle_start"],
        look,
        |_, _, session, fonso| {
            let at = |drawn: &[Drawn], label: &str| {
                let found = drawn
                    .iter()
                    .find(|part| part.label.as_deref() == Some(label));
                found.unwrap_or_else(|| panic!("no {label}")).rect
            };
            for (session, fonso) in session.drawn.iter().zip(&fonso.drawn) {
                for same in ["Attach files", "Send"] {
                    assert_eq!(at(session, same), at(fonso, same), "{same}");
                }
                let [x, y, w, h] = at(session, alfonso_core::voice::MICROPHONE);
                assert_eq!(
                    [x - ROOM, y, w, h],
                    at(fonso, alfonso_core::voice::MICROPHONE)
                );
            }
        },
    );
}

/// Writes the two Chats, alone in one window each, into the folder
/// `SESSIONS_CAPTURE` names: `both-session-<state>-<width>.png` and
/// `both-fonso-<state>-<width>.png`, at rest at Work, the level a session
/// starts at, and at Conversation while a command runs.
#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_both_chats() {
    for (state, busy, level) in [
        ("rest", false, Level::Work),
        ("running", true, Level::Conversation),
    ] {
        let mut album = Album::new(SIZES[1]);
        let mut whose = ["session", "fonso"].into_iter();
        both(
            SIZES[1],
            busy,
            &["idle_start"],
            |rig, _, _, show| {
                show(rig, level, Width::Comfortable);
                let whose = whose.next().unwrap();
                album.add(&mut rig.rt, &format!("both-{whose}-{state}-1280"));
            },
            |_, _, (), ()| {},
        );
    }
}
