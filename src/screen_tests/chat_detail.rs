use super::*;
use crate::chat::levels::{Detail, Kind, Stretches, Width};
use alfonso_core::panes::chat_detail::{Control, Panel};
use alfonso_core::views::{self, Component, Node, row};

const PANE: u64 = 2;

fn chat_node(pane: u64, level: Level) -> Node {
    let mut root = Node::pane(pane, Component::Chat);
    root.set_chat_detail(
        pane,
        Detail {
            level: Some(level),
            ..Detail::default()
        },
    );
    root
}

fn one_or_two(rt: &mut Runtime<App>, first: Level, second: Option<Level>) -> String {
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, tx| {
        s.show_alone(agent.clone());
        let chats = second.map_or_else(
            || chat_node(PANE, first),
            |level| {
                row(vec![
                    (chat_node(PANE, first), views::Extent::Fr(1.)),
                    (chat_node(3, level), views::Extent::Fr(1.)),
                ])
            },
        );
        s.edit_shown(|page| page.edit_root(|root| *root.group_mut(1).unwrap().1 = chats));
        tx.focus(pane_key(PANE), true);
    });
    settle(rt, 8);
    agent
}

fn detail(rt: &Runtime<App>, pane: u64) -> Detail {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .chat_detail(pane)
        .unwrap()
}

fn key(rt: &mut Runtime<App>, key: Key) {
    press_key(rt, key);
    settle(rt, 3);
}

fn open(rt: &mut Runtime<App>) {
    key(rt, Key::Text("d".into()));
    assert!(rect_of(rt, "chat-detail-panel").is_some());
}

#[test]
fn chat_detail_follows_the_profile_until_picked_and_can_follow_again() {
    use alfonso_core::panes::chat_detail::FOLLOW;
    use alfonso_core::wire::profile;

    fn answer(s: &mut App, token: &str, savviness: u8) {
        let body = serde_json::json!({"result": {
            "token": token, "unchanged": false, "user": { "computer_savviness": savviness }
        }});
        s.data.profile.apply(Some(
            profile::reply(&serde_json::to_vec(&body).unwrap()).unwrap(),
        ));
    }

    fn wait_for_level(rt: &mut Runtime<App>, agent: &str, expected: Level) {
        for _ in 0..20 {
            rt.frame(1. / 60.);
            if rt
                .state
                .chat_reader(crate::state::FIRST, PANE, agent)
                .is_some_and(|chat| chat.level == expected)
                && rt.elements().iter().any(|e| {
                    e.path.contains("/chat-detail-open/")
                        && e.text.as_deref()
                            == Some(expected.name(sentences::Language::English).as_str())
                })
            {
                return;
            }
        }
        panic!(
            "the new pane didn't show {expected:?}; it showed {:?}",
            rt.state.detail_of(crate::state::FIRST, PANE, agent).level
        );
    }

    fn choice(rt: &Runtime<App>, label: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| {
                e.path.contains("/chat-detail-Levels/")
                    && e.role == "radio"
                    && e.label.as_deref() == Some(label)
            })
            .expect("the detail choice is drawn")
            .rect
    }

    let mut rt = window_of((1100., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, tx| {
        answer(s, "first", 3);
        s.show_alone(agent.clone());
        tx.focus(pane_key(PANE), true);
    });
    wait_for_level(&mut rt, &agent, Level::Everything);
    assert_eq!(
        rt.state.saved_chat_detail(crate::state::FIRST, PANE).level,
        None
    );

    open(&mut rt);
    let activity = choice(&rt, "Activity");
    click(&mut rt, activity);
    wait_for_level(&mut rt, &agent, Level::Activity);
    assert_eq!(detail(&rt, PANE).level, Some(Level::Activity));
    rt.update(|s, _| answer(s, "next", 1));
    wait_for_level(&mut rt, &agent, Level::Activity);

    let follow = choice(&rt, FOLLOW);
    click(&mut rt, follow);
    wait_for_level(&mut rt, &agent, Level::Conversation);
    assert_eq!(detail(&rt, PANE).level, None);
    key(&mut rt, Key::Right);
    assert_eq!(detail(&rt, PANE).level, Some(Level::Conversation));
    key(&mut rt, Key::Left);
    assert_eq!(detail(&rt, PANE).level, None);
    rt.update(|s, _| answer(s, "last", 3));
    wait_for_level(&mut rt, &agent, Level::Everything);
}

fn panel_focus(rt: &mut Runtime<App>, control: &str) -> bool {
    for _ in 0..12 {
        if let Some(e) = rt.elements().into_iter().find(|e| {
            e.path.contains("/chat-detail-panel/") && e.key.as_deref() == Some(control) && e.focused
        }) {
            return e.focus_visible;
        }
        rt.frame(1. / 60.);
    }
    panic!("{control} did not take focus");
}

fn level_ring_count(rt: &Runtime<App>) -> usize {
    let level = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.contains("/chat-detail-Levels/")
                && e.role == "radio"
                && e.label.as_deref() == Some("Activity")
        })
        .expect("the Activity knob is drawn");
    let ink = rt.state.palette.item_ring;
    let border = if rt.srgb_blend() {
        ink.premul_srgb(1.)
    } else {
        ink.premul(1.)
    };
    rt.instances
        .iter()
        .filter(|i| {
            (i.rect[0] - level.rect[0]).abs() < 8.
                && (i.rect[1] - level.rect[1]).abs() < 8.
                && i.fill == [0.; 4]
                && i.border
                    .iter()
                    .zip(border)
                    .all(|(a, b)| (a - b).abs() < 0.0005)
        })
        .count()
}

#[test]
fn opening_chat_detail_by_pointer_takes_focus_without_a_ring() {
    let mut rt = window_of((1100., 900.));
    one_or_two(&mut rt, Level::Activity, None);
    let opener = rect_of(&rt, "chat-detail-open").unwrap();
    click(&mut rt, opener);
    assert!(
        !panel_focus(&mut rt, "chat-detail-Levels"),
        "pointer open made focus visible"
    );
    assert_eq!(level_ring_count(&rt), 0, "pointer open painted a knob ring");
}

#[test]
fn opening_chat_detail_by_key_rings_the_picked_knob() {
    let mut rt = window_of((1100., 900.));
    one_or_two(&mut rt, Level::Activity, None);
    open(&mut rt);
    assert!(panel_focus(&mut rt, "chat-detail-Levels"));
    assert_eq!(
        level_ring_count(&rt),
        1,
        "key open did not ring the picked knob"
    );
}

#[test]
fn picking_width_by_pointer_hides_the_ring_and_tab_restores_it() {
    let mut rt = window_of((1100., 900.));
    one_or_two(&mut rt, Level::Activity, None);
    open(&mut rt);
    let wide = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains("/chat-detail-Width/") && e.label.as_deref() == Some("Wide"))
        .expect("the Wide segment is drawn");
    click(&mut rt, wide.rect);
    assert_eq!(detail(&rt, PANE).width, Width::Wide);
    assert!(
        !panel_focus(&mut rt, "chat-detail-Width"),
        "a pointer pick made Width focus visible"
    );
    press_key(&mut rt, Key::Tab);
    assert!(panel_focus(&mut rt, "chat-detail-Advanced"));
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    assert!(panel_focus(&mut rt, "chat-detail-Width"));
}

/// The key and place of the first control drawn in the panel whose key
/// starts with `prefix`.
fn panel_control(rt: &Runtime<App>, prefix: &str) -> (String, [f32; 4]) {
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains("/chat-detail-panel/") && e.focusable && !e.exiting)
        .find_map(|e| Some((e.key?, e.rect)).filter(|(key, _)| key.starts_with(prefix)))
        .unwrap_or_else(|| panic!("no {prefix}… control is drawn"))
}

#[test]
fn a_click_on_a_button_icon_button_or_switch_draws_no_ring_and_tab_then_does() {
    let mut rt = window_of((1100., 1000.));
    one_or_two(&mut rt, Level::Work, None);
    open(&mut rt);
    // Advanced is the kit's button, Show an icon button, and the advanced
    // settings are the kit's switches. A click on each takes the keyboard
    // without a ring.
    let advanced = rect_of(&rt, "chat-detail-Advanced").expect("the Advanced button");
    click(&mut rt, advanced);
    settle(&mut rt, 3);
    assert!(
        !panel_focus(&mut rt, "chat-detail-Advanced"),
        "a click on Advanced drew its ring"
    );
    let (show, at) = panel_control(&rt, "chat-detail-Show(");
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert!(
        !panel_focus(&mut rt, &show),
        "a click on {show} drew its ring"
    );
    let (switch, at) = panel_control(&rt, "chat-detail-Switch(");
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert!(
        !panel_focus(&mut rt, &switch),
        "a click on {switch} drew its ring"
    );
    // Shift+Tab walks back from the switch to Advanced, and Tab forward
    // again to the switch: each control the keys reach shows its ring.
    let walk = |rt: &mut Runtime<App>, mods: Mods, to: &str| {
        let mut reached = Vec::new();
        for _ in 0..40 {
            press_with(rt, Key::Tab, mods);
            settle(rt, 2);
            let at = rt
                .elements()
                .into_iter()
                .find(|e| e.focused && !e.exiting)
                .expect("Tab kept the keyboard in the window");
            assert!(at.focus_visible, "Tab to {:?} drew no ring", at.key);
            reached.extend(at.key);
            if reached.last().map(String::as_str) == Some(to) {
                return reached;
            }
        }
        panic!("Tab never reached {to}: {reached:?}");
    };
    let back = walk(&mut rt, REVERSE_TAB, "chat-detail-Advanced");
    assert!(back.contains(&show), "Shift+Tab passed by {show}: {back:?}");
    walk(&mut rt, Mods::default(), &switch);
}

#[test]
fn a_key_handler_sees_the_visibility_from_before_the_key() {
    let mut rt = Runtime::new(
        Vec::<(bool, bool, bool, bool)>::new(),
        |_, _| {
            rune::el()
                .key("target")
                .size(50., 50.)
                .focusable(true)
                .on_key_preview(|seen: &mut Vec<(bool, bool, bool, bool)>, _, tx| {
                    seen.push((
                        tx.by_keys(),
                        tx.focus_visible(),
                        crate::ui::focus_ring(tx, "elsewhere"),
                        crate::ui::focus_ring(tx, "target"),
                    ));
                    true
                })
        },
        (100., 100.),
        rune::Env::new(false, 1.),
    );
    rt.frame(0.);
    rt.pointer_down(25., 25.);
    rt.pointer_up(25., 25.);
    rt.frame(0.);
    assert!(rt.elements().iter().any(|e| e.focused && !e.focus_visible));
    for key in [Key::Enter, Key::Tab] {
        let event = KeyEvent {
            key,
            mods: Mods::default(),
        };
        // As the window's key capture notes each key before any handler.
        crate::ui::note_key(&event);
        rt.key(event);
        rt.frame(0.);
    }
    // Both handlers read the ring the click put out. Return lights it only
    // for focus it sends elsewhere; Tab, which navigates, lights it even
    // where focus stays.
    assert_eq!(
        rt.state,
        [(true, false, true, false), (true, false, true, true)]
    );
}

#[test]
fn width_indicator_lands_on_the_picked_cell_in_the_same_frame() {
    let mut rt = window_of((1100., 900.));
    one_or_two(&mut rt, Level::Activity, None);
    open(&mut rt);
    let wide = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains("/chat-detail-Width/") && e.label.as_deref() == Some("Wide"))
        .expect("the Wide segment is drawn");
    click(&mut rt, wide.rect);
    assert_eq!(detail(&rt, PANE).width, Width::Wide);
    let elements = rt.elements();
    let cell = elements
        .iter()
        .find(|e| e.path == wide.path && e.item_selected)
        .expect("the picked Width segment is drawn");
    let indicator = elements
        .iter()
        .find(|e| e.path.contains("/chat-detail-Width/") && e.path.ends_with("/indicator"))
        .expect("the raised Width indicator is drawn");
    assert_eq!(
        indicator.rect, cell.rect,
        "the Width indicator lagged behind the selected cell"
    );
    assert!(!indicator.moving, "the Width indicator started a slide");
}

fn assert_choice_labels_fit(rt: &Runtime<App>, name: &str, count: usize) {
    let elements = rt.elements();
    let group = elements
        .iter()
        .find(|node| node.role == "radiogroup" && node.label.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing choice group {name:?}"));
    let labels: Vec<_> = elements
        .iter()
        .filter(|node| {
            node.key.as_deref() == Some("label")
                && node.path.starts_with(&group.path)
                && !node.exiting
        })
        .map(|node| (node.text.clone().unwrap(), node.rect[2]))
        .collect();
    assert_eq!(labels.len(), count, "wrong number of labels in {name:?}");

    // Rune measures the same words unconstrained, with the window's font
    // stack. A truncated label still reports its whole string in the tree.
    let words: Vec<_> = labels.iter().map(|(words, _)| words.clone()).collect();
    let style = rt.state.kit.ty.ui;
    let mut reference = Runtime::new(
        (words, style),
        |(words, style), _| {
            rune::col()
                .items_start()
                .children(words.iter().enumerate().map(|(ix, words)| {
                    rune::text(words.clone())
                        .key(format!("word-{ix}"))
                        .font(*style)
                        .nowrap()
                }))
        },
        (512., 200.),
        rune::Env::new(false, 1.),
    );
    let (sans, mono) = rt.font_families();
    reference.set_font_families(sans, mono);
    reference.frame(0.);
    let natural = reference.elements();
    for (ix, (words, laid_out)) in labels.iter().enumerate() {
        let key = format!("word-{ix}");
        let natural_width = natural
            .iter()
            .find(|node| node.key.as_deref() == Some(&key))
            .unwrap()
            .rect[2];
        assert!(
            (laid_out - natural_width).abs() < 0.5,
            "{name}: {words:?} has width {laid_out:.2}, natural width {natural_width:.2}",
        );
    }
}

#[test]
fn pane_choices_keep_their_full_labels_in_the_narrow_scenes() {
    // Asks shares the right-hand column with neighbouring panes on Focus.
    let focus = window_of((1728., 1080.));
    assert_choice_labels_fit(&focus, "Which asks to show", 2);

    let mut needs = window_of((720., 480.));
    needs.update(|s, _| s.show_view_keyed("Needs you"));
    needs.frame(0.);
    assert_choice_labels_fit(&needs, "Card layout", 2);
    assert_choice_labels_fit(&needs, "Card order", 2);
}

#[test]
fn width_keeps_room_for_its_label_and_advanced_starts_at_the_same_left_edge() {
    let mut rt = window_of((720., 480.));
    one_or_two(&mut rt, Level::Activity, None);
    open(&mut rt);
    assert_choice_labels_fit(&rt, "Width", 3);
    let text_at = |words: &str| {
        rt.elements()
            .into_iter()
            .find(|node| {
                node.path.contains("/chat-detail-panel/") && node.text.as_deref() == Some(words)
            })
            .unwrap()
            .rect
    };
    let [left, _, width, _] = text_at("Width");
    let [advanced, ..] = text_at("Advanced");
    let [choice, _, options, _] = rect_of(&rt, "chat-detail-Width").unwrap();
    let [panel, _, panel_width, _] = rect_of(&rt, "chat-detail-panel").unwrap();
    assert!((advanced - left).abs() < 0.5);
    let gap = choice - (left + width);
    assert!(
        gap >= 16.,
        "only {gap:.1} points between Width and its choices"
    );
    assert!((panel + panel_width - choice - options - (left - panel)).abs() < 0.5);
}

#[test]
fn a_level_stop_changes_this_pane_and_not_another_reading_the_same_alfonso() {
    let mut rt = window_of((1728., 1080.));
    let agent = one_or_two(&mut rt, Level::Conversation, Some(Level::Everything));
    let other_rows = rt
        .state
        .chat_reader(crate::state::FIRST, 3, &agent)
        .unwrap()
        .row_keys();
    let stop = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("level-activity") && e.path.contains("/pane-2/"))
        .expect("the left pane has a detail stop")
        .rect;
    let built = pane_cells::panes_built(&mut rt, |rt| click(rt, stop)).0;
    assert_eq!(detail(&rt, 2).level, Some(Level::Activity));
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .unwrap()
            .level,
        Level::Activity
    );
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 3, &agent)
            .unwrap()
            .level,
        Level::Everything
    );
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 3, &agent)
            .unwrap()
            .row_keys(),
        other_rows
    );
    assert!(
        built.contains(&2) && !built.contains(&3),
        "panes built: {built:?}"
    );
}

/// Two panes on one chat, neither with a level the person chose, so both
/// follow the default. What is done in one stays in that one.
#[test]
fn two_panes_without_a_chosen_level_keep_their_own_folds_ring_and_place() {
    use crate::chat::{pane::Chat, pane::PaneChat, sample};
    use alfonso_core::panes::chat_ring::Kind as Stop;
    const OTHER: u64 = 3;

    fn shown<'a>(rt: &'a Runtime<App>, pane: u64, agent: &str) -> &'a PaneChat {
        rt.state
            .chat_reader(crate::state::FIRST, pane, agent)
            .expect("the pane has a reader of its own")
    }

    let mut rt = window_of((1728., 700.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, tx| {
        s.show_alone(agent.clone());
        let chats = row(vec![
            (Node::pane(PANE, Component::Chat), views::Extent::Fr(1.)),
            (Node::pane(OTHER, Component::Chat), views::Extent::Fr(1.)),
        ]);
        s.edit_shown(|page| page.edit_root(|root| *root.group_mut(1).unwrap().1 = chats));
        let items = sample::named("whole").unwrap().items;
        let chat = Chat::new(items, false, String::new(), Level::Activity);
        s.put_chat(&agent, chat);
        tx.focus(pane_key(PANE), true);
    });
    settle(&mut rt, 8);
    for pane in [PANE, OTHER] {
        let root = &rt.state.view_of(crate::state::FIRST).root;
        assert_eq!(root.chat_detail(pane).unwrap_or_default().level, None);
        assert_eq!(shown(&rt, pane, &agent).level, Level::Activity);
    }

    let stretch = shown(&rt, PANE, &agent)
        .last_stop(|kind| matches!(kind, Stop::Stretch { .. }))
        .expect("the chat has a stretch of work")
        .to_owned();
    let open = shown(&rt, PANE, &agent).stretch_open(&stretch).unwrap();
    let rows = shown(&rt, OTHER, &agent).row_keys();
    let place = shown(&rt, OTHER, &agent).in_sight();
    assert_eq!(shown(&rt, PANE, &agent).in_sight(), place);

    // The person opens a stretch in one pane, and the other keeps its rows.
    rt.update(|s, _| s.chat_toggle_stretch(crate::state::FIRST, PANE, &agent, &stretch));
    settle(&mut rt, 4);
    let own = shown(&rt, PANE, &agent);
    assert_eq!(own.stretch_open(&stretch), Some(!open));
    assert_ne!(own.row_keys(), rows);
    let other = shown(&rt, OTHER, &agent);
    assert_eq!(other.stretch_open(&stretch), Some(open));
    assert_eq!(other.row_keys(), rows);

    // The keyboard's ring is on a stop in one pane alone.
    rt.update(|s, _| s.pick_chat_ring(crate::state::FIRST, PANE, &agent, Some(stretch.clone())));
    settle(&mut rt, 4);
    assert_eq!(shown(&rt, PANE, &agent).ringed(), Some(stretch.as_str()));
    assert_eq!(shown(&rt, OTHER, &agent).ringed(), None);

    // One pane goes to the chat's start, and the other stays at its end.
    rt.update(|s, tx| tx.scroll_to_y(chat_area(s, PANE), 0.));
    settle(&mut rt, 4);
    assert_eq!(shown(&rt, PANE, &agent).in_sight().start, 0);
    assert_eq!(shown(&rt, OTHER, &agent).in_sight(), place);
    assert!(place.start > 0, "the chat is longer than a pane: {place:?}");
}

#[test]
fn a_groups_next_alfonso_inherits_the_panes_level_not_its_own() {
    let mut rt = window();
    let agent = one_or_two(&mut rt, Level::Work, None);
    let next = crate::rail::order(&rt.state.model, None)
        .into_iter()
        .find(|one| one.id != agent)
        .unwrap()
        .id
        .clone();
    rt.update(|s, tx| s.show_alfonso(&next, tx));
    settle(&mut rt, 5);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).root.group_nodes()[0].groups()[0].1,
        next
    );
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, PANE, &next)
            .unwrap()
            .level,
        Level::Work
    );
}

/// A pane that shows no work reads the conversation alone, which is short however long
/// the Fonso worked. What it shows decides that, and not the name of its level.
#[test]
fn a_level_tuned_to_show_commands_reads_the_whole_chat() {
    use alfonso_chat::list::shared::View;

    let mut rt = window();
    let agent = one_or_two(&mut rt, Level::Conversation, None);
    let page = serde_json::json!({"messages": [{"messageId": "m1", "ordinal": 1, "role": "user",
        "parts": [{"type": "text", "text": "Is it ready?"}]}]});
    rt.update(|s, _| {
        let chat = ("broca".into(), "s".into());
        crate::chat::served::lives_in(s, &agent, &chat);
        s.data.hold_chat_page(&chat, &page);
    });
    let view = |rt: &Runtime<App>| {
        let reader = rt.state.chat_reader(crate::state::FIRST, PANE, &agent);
        reader.unwrap().listed().unwrap().draws.view
    };
    settle(&mut rt, 3);
    assert_eq!(view(&rt), View::Simple);
    rt.update(|s, _| {
        let mut tuned = Level::Conversation.view();
        tuned.kind_mut(Kind::Shell).show = true;
        s.chat_levels.set(Level::Conversation, tuned);
    });
    settle(&mut rt, 3);
    assert_eq!(view(&rt), View::Full);
}

#[test]
fn conversation_eye_shows_a_peer_message_and_tab_skips_group_until_stretches_return() {
    use crate::chat::{items::Item, pane::Chat, sample};
    let mut rt = window_of((1280., 1050.));
    let agent = one_or_two(&mut rt, Level::Conversation, None);
    let items = sample::named("whole")
        .unwrap()
        .items
        .into_iter()
        .filter(|item| matches!(item, Item::Message(m) if m.id == "m1"))
        .collect::<Vec<_>>();
    assert_eq!(items.len(), 1);
    rt.update(|s, _| {
        s.put_chat(
            &agent,
            Chat::new(items, false, String::new(), Level::Conversation),
        )
    });
    settle(&mut rt, 4);
    let rows = |rt: &Runtime<App>| {
        rt.state
            .chat_reader(crate::state::FIRST, PANE, &agent)
            .unwrap()
            .row_keys()
    };
    let tap = |rt: &mut Runtime<App>, control| {
        let at = rect_of(rt, &format!("chat-detail-{control:?}")).unwrap();
        click(rt, at);
        settle(rt, 3);
    };
    open(&mut rt);
    tap(&mut rt, Control::Advanced);
    assert!(!rows(&rt).iter().any(|id| id == "m1"));
    tap(&mut rt, Control::Show(Kind::Sent));
    assert!(rows(&rt).iter().any(|id| id == "m1"));
    let height = |rt: &Runtime<App>| rect_of(rt, "arrivals-m1").expect("sent card")[3];
    let short = height(&rt);
    key(&mut rt, Key::Tab);
    assert!(panel_focus(&mut rt, "chat-detail-Collapse(Sent)"));
    key(&mut rt, Key::Enter);
    assert!(height(&rt) > short);
    tap(&mut rt, Control::Stretches);
    key(&mut rt, Key::Down);
    assert!(rows(&rt).iter().any(|id| id == "run:m1"));
    key(&mut rt, Key::Up);
    assert!(rows(&rt).iter().any(|id| id == "m1"));
    assert!(height(&rt) > short);
}

#[test]
fn keyboard_reaches_and_changes_every_chat_detail_control_and_escape_returns_to_the_pane() {
    let mut rt = window_of((1100., 1000.));
    let agent = one_or_two(&mut rt, Level::Work, None);
    let before = rt
        .state
        .chat_reader(crate::state::FIRST, PANE, &agent)
        .unwrap()
        .row_keys();
    open(&mut rt);
    key(&mut rt, Key::Right);
    assert_eq!(detail(&rt, PANE).level, Some(Level::Everything));
    key(&mut rt, Key::Left);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Right);
    assert_eq!(detail(&rt, PANE).width, Width::Wide);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Enter);
    let target = |rt: &Runtime<App>, wanted: Control| {
        let key = format!("chat-detail-{wanted:?}");
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(key.as_str()) && e.focused)
    };
    let mut controls = Vec::new();
    for kind in Kind::ALL {
        controls.push(Control::Show(kind));
        if kind.can_stand_apart() {
            controls.push(Control::Group(kind));
        }
        if kind.short_form(sentences::Language::English).is_some() {
            controls.push(Control::Collapse(kind));
        }
    }
    controls.push(Control::Stretches);
    controls.extend(alfonso_core::panes::chat_detail::Switch::ALL.map(Control::Switch));
    for wanted in controls {
        for _ in 0..36 {
            if target(&rt, wanted) {
                break;
            }
            key(&mut rt, Key::Tab);
        }
        assert!(target(&rt, wanted), "keyboard never reached {wanted:?}");
        if wanted == Control::Stretches {
            key(&mut rt, Key::Enter);
            key(&mut rt, Key::Down);
            assert_eq!(
                rt.state.chat_levels.view(Level::Work).stretches,
                Stretches::Open
            );
            key(&mut rt, Key::Enter);
        } else {
            let view = rt.state.chat_levels.view(Level::Work);
            let was = wanted.toggle_value(&view).unwrap();
            key(&mut rt, Key::Text(" ".into()));
            let changed = rt.state.chat_levels.view(Level::Work);
            assert_ne!(wanted.toggle_value(&changed).unwrap().on, was.on);
            // A subsequent Group or Collapse is reachable only when shown.
            if matches!(wanted, Control::Show(_)) && was.on {
                key(&mut rt, Key::Enter);
            }
        }
    }
    assert!(
        Panel::new(
            "Sample",
            detail(&rt, PANE),
            Level::Work,
            &rt.state.chat_levels,
            true
        )
        .show_reset
    );
    for _ in 0..36 {
        if target(&rt, Control::Reset) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert!(target(&rt, Control::Reset));
    key(&mut rt, Key::Enter);
    assert!(!rt.state.chat_levels.changed(Level::Work));
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, PANE, &agent)
            .unwrap()
            .row_keys(),
        before
    );
    key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, "chat-detail-panel").is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("pane-2") && e.focused)
    );
}

#[test]
fn hiding_chat_under_another_tab_hides_its_detail_control() {
    let mut rt = window();
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        s.show_view_keyed("Focus");
        s.edit_shown(|page| page.edit_root(|root| root.fill_agents(&[agent])));
    });
    settle(&mut rt, 5);
    assert!(rect_of(&rt, "chat-detail-anchor-4").is_some());
    rt.update(|s, _| {
        assert!(s.edit_shown(|page| page.edit_root(|root| root.show_tab(4, Component::Artifacts))));
    });
    settle(&mut rt, 5);
    assert!(rect_of(&rt, "chat-detail-anchor-4").is_none());
}

#[test]
fn an_empty_wake_builds_no_pane_with_the_detail_panel_closed_or_open() {
    let mut rt = window_of((1728., 1080.));
    one_or_two(&mut rt, Level::Conversation, Some(Level::Everything));
    pane_cells::assert_kept(&mut rt);
    open(&mut rt);
    pane_cells::assert_kept(&mut rt);
}

#[test]
fn advanced_rebuilds_panes_at_that_level_but_not_panes_at_other_levels() {
    let mut rt = window_of((1728., 1080.));
    let agent = one_or_two(&mut rt, Level::Work, Some(Level::Work));
    rt.update(|s, _| {
        assert!(s.edit_shown(|page| page.edit_root(|root| {
            let (_, group) = root.group_mut(1).unwrap();
            group.insert_beside(3, chat_node(4, Level::Everything), views::Axis::Row)
        })));
    });
    settle(&mut rt, 6);
    let third = rt
        .state
        .chat_reader(crate::state::FIRST, 4, &agent)
        .unwrap()
        .row_keys();
    let second = rt
        .state
        .chat_reader(crate::state::FIRST, 3, &agent)
        .unwrap()
        .row_keys();
    open(&mut rt);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Enter);
    for _ in 0..36 {
        if rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("chat-detail-Stretches") && e.focused)
        {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    let built = pane_cells::panes_built(&mut rt, |rt| press_key(rt, Key::Down)).0;
    assert_eq!(
        rt.state.chat_levels.view(Level::Work).stretches,
        Stretches::Open
    );
    assert_ne!(
        rt.state
            .chat_reader(crate::state::FIRST, 3, &agent)
            .unwrap()
            .row_keys(),
        second
    );
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 4, &agent)
            .unwrap()
            .row_keys(),
        third
    );
    if !cfg!(debug_assertions) {
        assert!(
            built.contains(&3) && !built.contains(&4),
            "panes built: {built:?}"
        );
    }
}

struct Config(std::path::PathBuf);

impl Config {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "alfonso-chat-detail-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
    fn configure(&self, rt: &mut Runtime<App>, scripted: bool) {
        rt.update(|s, _| {
            let (file, saved) = crate::views::ViewsFile::open(Some(&self.0), scripted);
            *s.views_file = file;
            if let Some(saved) = saved {
                s.replace_pages(alfonso_core::views::Pages::initial(Some(saved)));
            }
            let (file, saved) = crate::chat::settings::File::open(Some(&self.0));
            *s.chat_levels_file = file;
            *s.chat_levels = saved;
            if scripted {
                s.windows.first_mut().gate.look_only();
            }
        });
        settle(rt, 3);
    }
    fn files(&self) -> [std::path::PathBuf; 2] {
        ["views.json", "chat-levels.json"].map(|file| self.0.join(file))
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn change_level_width_and_advanced(rt: &mut Runtime<App>) {
    open(rt);
    key(rt, Key::Right);
    key(rt, Key::Tab);
    key(rt, Key::Left);
    key(rt, Key::Tab);
    key(rt, Key::Enter);
    key(rt, Key::Tab);
    key(rt, Key::Enter);
}

#[test]
fn chat_level_width_and_tuning_survive_reopening_the_saved_files() {
    let config = Config::new();
    let mut rt = window();
    config.configure(&mut rt, false);
    // Mark this single-chat arrangement as a layout the person reshaped.
    one_or_two(&mut rt, Level::Activity, None);
    rt.update(|s, _| s.edit_shown(|page| page.install_root(page.root.clone(), true)));
    change_level_width_and_advanced(&mut rt);
    let expected = Detail {
        level: Some(Level::Work),
        width: Width::Focused,
    };
    assert_eq!(detail(&rt, PANE), expected);
    assert!(rt.state.chat_levels.changed(Level::Work));
    let [views, levels] = config.files();
    let text = std::fs::read_to_string(views).unwrap();
    let saved = alfonso_core::views::SavedViews::from_text(&text).unwrap();
    assert!(
        saved
            .views
            .iter()
            .any(|page| page.root.chat_detail(PANE) == Some(expected))
    );
    assert!(
        crate::chat::levels::Levels::from_text(&std::fs::read_to_string(levels).unwrap())
            .changed(Level::Work)
    );
    let mut reopened = window();
    config.configure(&mut reopened, false);
    assert!(
        reopened
            .state
            .views()
            .iter()
            .any(|page| page.root.chat_detail(PANE) == Some(expected))
    );
    assert!(reopened.state.chat_levels.changed(Level::Work));
}

#[test]
fn a_scripted_window_can_change_chat_detail_but_saves_neither_file() {
    let config = Config::new();
    let mut rt = window();
    config.configure(&mut rt, true);
    one_or_two(&mut rt, Level::Activity, None);
    change_level_width_and_advanced(&mut rt);
    assert_eq!(detail(&rt, PANE).width, Width::Focused);
    assert!(rt.state.chat_levels.changed(Level::Work));
    assert!(config.files().into_iter().all(|file| !file.exists()));
}

#[test]
fn a_level_change_does_not_create_a_layout_undo_step() {
    let mut rt = window();
    let agent = one_or_two(&mut rt, Level::Conversation, None);
    let before = views::LayoutSnapshot::new(rt.state.page_of(None));
    key(&mut rt, Key::Text("2".into()));
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, PANE, &agent)
            .unwrap()
            .level,
        Level::Activity
    );
    let mut undo = views::LayoutHistory::default();
    undo.record(before, rt.state.page_of(None));
    assert!(
        !undo.can_take(false),
        "the level pick was recorded as layout undo"
    );
    assert!(
        rt.state
            .windows
            .first()
            .pages
            .layouts
            .values()
            .all(|undo| !undo.can_take(false)),
        "the window kept the level pick as a layout undo step"
    );
}

#[test]
fn opening_a_saved_transcript_converts_it_to_a_chat_once() {
    let config = Config::new();
    let [file, _] = config.files();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, r#"{"pages":true,"views":[{"name":"page-1","template":"Focus","customized":true,"root":{"type":"group","id":1,"agent":"focus","root":{"type":"pane","id":2,"component":"transcript"}}}]}"#).unwrap();
    let (_, first) = crate::views::ViewsFile::open(Some(&config.0), false);
    let root = alfonso_core::views::Pages::initial(first).views()[0]
        .root
        .clone();
    assert_eq!(
        root.panes(),
        [(PANE, Component::Chat)],
        "the old Transcript pane was not retired"
    );
    assert_eq!(
        root.chat_detail(PANE).unwrap().level,
        Some(Level::Everything)
    );
    let normalized = std::fs::read(&file).unwrap();
    let (_, second) = crate::views::ViewsFile::open(Some(&config.0), false);
    assert_eq!(second.unwrap().views()[0].root, root);
    assert_eq!(std::fs::read(file).unwrap(), normalized);
}

#[test]
fn pressing_outside_chat_detail_closes_it_and_returns_the_keyboard() {
    let mut rt = window();
    one_or_two(&mut rt, Level::Activity, None);
    open(&mut rt);
    click(&mut rt, [4., 10., 12., 12.]);
    assert!(rect_of(&rt, "chat-detail-panel").is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("pane-2") && e.focused)
    );
}

#[test]
fn a_short_window_scrolls_the_last_switch_into_sight_for_the_keyboard() {
    let mut rt = window_of((1100., 700.));
    let agent = one_or_two(&mut rt, Level::Work, None);
    rt.update(|s, _| {
        s.model
            .agents
            .iter_mut()
            .find(|one| one.id == agent)
            .unwrap()
            .name = "ObservatoryCalibrationAndMeasurementOfTheFarNorthernRidge".repeat(3);
    });
    open(&mut rt);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Enter);
    let switch = "chat-detail-Switch(Lines)";
    for _ in 0..36 {
        if rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(switch) && e.focused)
        {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(switch) && e.focused && e.visible[3] > 0.),
        "the last switch is focused and visible"
    );
    key(&mut rt, Key::Enter);
    assert!(rt.state.chat_levels.view(Level::Work).lines);
}

/// What an Alfonso writes between two calls is said to the person, as its
/// answer is. It was drawn in the small grey type of its thinking, and read
/// as thinking.
#[test]
fn words_between_calls_take_the_answers_type_and_ink_not_the_thinkings() {
    let mut rt = window_of((838., 3200.));
    let (_, scene) = crate::SCENES
        .iter()
        .find(|(key, _)| *key == "alone-everything")
        .unwrap();
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    let elements = rt.elements();
    let find = |words: &str| {
        elements
            .iter()
            .find(|el| !el.exiting && el.text.as_deref().is_some_and(|t| t.contains(words)))
            .unwrap_or_else(|| panic!("nothing drawn says {words:?}"))
    };
    let between = find("The slip itself is right");
    let answer = find("I can see the order now");
    let thinking = find("Ada means the opened order");
    assert_eq!(
        between.text_color, answer.text_color,
        "not the answer's ink"
    );
    assert_eq!(
        between.text_style, answer.text_style,
        "not the answer's type"
    );
    assert_ne!(
        between.text_color, thinking.text_color,
        "the thinking's ink"
    );
}
