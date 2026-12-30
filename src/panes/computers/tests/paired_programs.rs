use alfonso_core::gate::Gate;
use alfonso_core::wire::harness_programs::{self, PairedUnread, Program};

use super::*;
use crate::source::harness_programs::paired::playback;

fn until(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "the row did not settle on its expected words");
}

fn recorded_programs() -> Vec<Program> {
    harness_programs::status(include_bytes!(
        "../../../../fixtures/thalamus-harness-status-computer-v1.1-pretag/status.reply.json"
    ))
    .unwrap()
}

#[test]
fn computers_programs_read_only_on_disclosure_and_ignore_closed_and_replaced_links() {
    let mut rt = crate::screen_tests::buttons::scene("computers-paired-row", (1200., 900.));
    let pane = pane_id(&rt);
    let laptop = rt
        .state
        .windows
        .first()
        .panes
        .computers
        .open(pane)
        .unwrap()
        .to_owned();
    rt.update(|s, tx| {
        s.data.links.scene(&[(&laptop, "laptop", true)]);
        playback::record(s);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 2);
    press(&mut rt, Key::Left);
    assert!(playback::tickets(&rt.state).is_empty());
    press(&mut rt, Key::Right);
    until(&mut rt, |rt| top_of(rt, "Reading…").is_some());
    let tickets = playback::tickets(&rt.state);
    assert_eq!(tickets.len(), 1);
    let first = tickets[0];
    let caption = top_of(&rt, "WHAT LAPTOP MAY DO HERE").unwrap();
    settle(&mut rt, 3);
    assert_eq!(playback::tickets(&rt.state), [first]);

    press(&mut rt, Key::Left);
    rt.update(|s, _| playback::answer(s, first, Ok(recorded_programs())));
    assert!(top_of(&rt, "Chat programs").is_none());
    press(&mut rt, Key::Right);
    let tickets = playback::tickets(&rt.state);
    assert_eq!(tickets.len(), 2);
    assert_ne!(tickets[1], first);
    rt.update(|s, _| playback::answer(s, first, Err(PairedUnread::UpdateComputer)));
    until(&mut rt, |rt| top_of(rt, "Reading…").is_some());
    rt.update(|s, _| playback::answer(s, tickets[1], Ok(recorded_programs())));
    until(&mut rt, |rt| {
        top_of(rt, "Antigravity doesn’t start").is_some()
    });
    assert!(top_of(&rt, "Claude Code,").is_some());
    assert!(top_of(&rt, "2.1.401").is_none());
    assert_eq!(top_of(&rt, "WHAT LAPTOP MAY DO HERE"), Some(caption));

    press(&mut rt, Key::Left);
    press(&mut rt, Key::Right);
    let third = playback::tickets(&rt.state)[2];
    rt.update(|s, _| {
        s.data.links.scene(&[(&laptop, "laptop", true)]);
        playback::answer(s, third, Ok(recorded_programs()));
    });
    until(&mut rt, |rt| top_of(rt, "Chat programs").is_none());
    assert_eq!(playback::tickets(&rt.state).len(), 3);
}

#[test]
fn computers_programs_empty_update_and_unavailable_follow_the_reply() {
    use crate::source::harness_programs::paired::{self, Line};
    let mut rt = crate::screen_tests::buttons::scene("computers-paired-row", (1200., 900.));
    let pane = pane_id(&rt);
    let id = rt
        .state
        .windows
        .first()
        .panes
        .computers
        .open(pane)
        .unwrap()
        .to_owned();
    rt.update(|s, _| {
        paired::scene(
            s,
            s.windows.first_id(),
            pane,
            &id,
            Line::Programs(Vec::new()),
        )
    });
    until(&mut rt, |rt| {
        top_of(rt, "None yet. Add one on Laptop.").is_some()
    });
    rt.update(|s, _| paired::scene(s, s.windows.first_id(), pane, &id, Line::Update));
    until(&mut rt, |rt| {
        top_of(rt, "Update CortexKit on Laptop to see them.").is_some()
    });
    rt.update(|s, _| paired::close(s, s.windows.first_id(), pane));
    until(&mut rt, |rt| top_of(rt, "Chat programs").is_none());
}
