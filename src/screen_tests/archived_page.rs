use rune::{Key, Runtime};

use super::{click, keyboard_at, physical_return, press_key, rect_of, top_of, window_of};
use crate::chat::archived::{bring_key, copy_key, fleet_key};
use crate::chat::composer::words_key;
use crate::chat::scenes::archived::{self as scenes, FILE, FilePlace};
use crate::state::{App, FIRST};
use crate::views::Component;

const PANE: u64 = 2;
const DRAFT: &str = "Can we plant the pear tree next?";

fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        rt.frame(0.);
        if ready(rt) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "never saw {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn page(file: FilePlace) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| scenes::scene(s, file));
    wait(&mut rt, "the archived page", |rt| {
        rect_of(rt, &fleet_key(PANE)).is_some()
    });
    rt
}

#[test]
fn archived_page_with_local_file_has_spoken_heading_and_opens_restore_from_keyboard() {
    let mut rt = page(FilePlace::Here);
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == rune::accesskit::Role::Heading
                && node.label() == Some("Quinn is archived"))
    );
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Since 14:08 today, on Kitchen table"))
    );
    assert!(rect_of(&rt, "send").is_none());
    assert!(rect_of(&rt, &format!("chat-detail-anchor-{PANE}")).is_none());
    let pane = crate::holder::pane_key(PANE);
    rt.update(|_, tx| tx.focus(pane.clone(), true));
    wait(&mut rt, "the chat pane focused", |rt| {
        keyboard_at(rt).as_deref() == Some(pane.as_str())
            && *rt.state.windows.first().focused_pane == Some(PANE)
    });
    press_key(&mut rt, Key::Tab);
    wait(&mut rt, "the Fleet button focused", |rt| {
        keyboard_at(rt) == Some(fleet_key(PANE))
    });
    press_key(&mut rt, Key::Tab);
    wait(&mut rt, "the restore button focused", |rt| {
        keyboard_at(rt) == Some(bring_key(PANE))
    });
    physical_return(&mut rt);
    wait(&mut rt, "the existing restore dialog", |rt| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Restore(_))
        )
    });
}

#[test]
fn archived_page_with_file_elsewhere_or_no_file_has_only_the_fleet_link() {
    let remote = page(FilePlace::Elsewhere);
    assert!(top_of(&remote, "Archived on Workshop").is_some());
    assert!(rect_of(&remote, &bring_key(PANE)).is_none());
    assert!(rect_of(&remote, &copy_key(PANE)).is_none());
    let missing = page(FilePlace::NoFile);
    assert!(rect_of(&missing, &bring_key(PANE)).is_none());
    assert!(rect_of(&missing, "send").is_none());
    assert!(missing.elements().iter().all(|e| {
        !e.label
            .as_deref()
            .is_some_and(|label| label.starts_with("Since ") || label.starts_with("Archived on "))
    }));
}

#[test]
fn archived_page_replaces_the_editor_only_for_a_confirmed_place_and_keeps_its_draft() {
    let mut w = super::paired_reads::window_with(|s, agent| s.show_alone(agent.to_owned()));
    let agent = w.agent.clone();
    let field = words_key(PANE, &agent);
    w.until("the message field before archiving", |rt| {
        rect_of(rt, &field).is_some()
    });
    w.rt.update(|s, tx| {
        s.chat_draft(FIRST, &agent).insert(DRAFT);
        tx.focus(field.clone(), false);
    });
    let mut place = scenes::place(&agent, FILE, Some(scenes::COMPUTER));
    place.stale = true;
    w.rt.update(|s, _| {
        s.data.places.by_agent.insert(agent.clone(), place.clone());
    });
    w.until("the message field with a stale place", |rt| {
        rect_of(rt, &field).is_some()
    });
    assert!(rect_of(&w.rt, &fleet_key(PANE)).is_none());

    place.stale = false;
    w.rt.update(|s, _| {
        s.data.places.by_agent.insert(agent.clone(), place.clone());
    });
    w.until("the locked draft and Copy", |rt| {
        rect_of(rt, &copy_key(PANE)).is_some() && top_of(rt, DRAFT).is_some()
    });
    assert!(rect_of(&w.rt, &field).is_none());
    place.status = "held_here".into();
    place.archive_id = None;
    w.rt.update(|s, _| {
        s.data.places.by_agent.insert(agent.clone(), place);
    });
    w.until("the restored message field", |rt| {
        rect_of(rt, &field).is_some()
    });
    assert!(rect_of(&w.rt, &copy_key(PANE)).is_none());
    assert_eq!(w.rt.state.composer(&agent).unwrap().draft.message(), DRAFT);
}

#[test]
fn archived_page_reveals_the_exact_fleet_card_even_with_the_same_name_and_a_filter() {
    use alfonso_core::panes::rail::Choice;

    let mut rt = page(FilePlace::Here);
    const TARGET: &str = "z-last";
    rt.update(|s, _| {
        let id = s.windows.first().focus.to_string();
        let original = s.agent(&id).unwrap().clone();
        let mut target = scenes::place(&id, TARGET, Some(scenes::COMPUTER));
        s.data.places.by_agent.insert(id.clone(), target.clone());
        target = target.named(&s.data.machines());
        s.model
            .agents
            .iter_mut()
            .find(|a| a.id == id)
            .unwrap()
            .place = Some(target);
        let mut files = vec![scenes::file(TARGET)];
        for n in 0..31 {
            let mut other = original.clone();
            other.id = format!("earlier-fonso-{n:02}");
            let file = format!("a-earlier-{n:02}");
            other.place = Some(scenes::place(&other.id, &file, Some(scenes::COMPUTER)));
            files.push(scenes::file(&file));
            s.model.agents.push(other);
        }
        s.data.archive_fleet.listing = Some(scenes::listing(files));
        s.windows.get_mut(FIRST).rail_list.choices = vec![Choice::Workspace("excluded".into())];
    });
    let show = rect_of(&rt, &fleet_key(PANE)).unwrap();
    click(&mut rt, show);
    wait(
        &mut rt,
        "the offscreen Fleet target picked and focused",
        |rt| {
            let Some((pane, _)) = rt
                .state
                .shown_panes(FIRST)
                .into_iter()
                .find(|(_, kind)| *kind == Component::Fleet)
            else {
                return false;
            };
            let target = format!("fleet-{pane}-archive-{TARGET}");
            keyboard_at(rt) == Some(target)
                && rect_of(rt, &format!("fleet-{pane}-bring-{TARGET}")).is_some()
        },
    );
    assert!(rt.state.windows.get(FIRST).rail_list.is_all());
}

#[test]
fn archived_page_is_named_in_an_empty_session_pane() {
    let mut w = super::paired_reads::window_with(|s, agent| {
        s.show_pane_alone(agent.to_owned(), Component::Timeline);
        s.data
            .places
            .by_agent
            .insert(agent.into(), scenes::place(agent, FILE, None));
    });
    let name = w.rt.state.agent(&w.agent).unwrap().name.clone();
    let notice = format!("{name} is archived.");
    w.until("the name in the empty Timeline", |rt| {
        top_of(rt, &notice).is_some()
    });
}
