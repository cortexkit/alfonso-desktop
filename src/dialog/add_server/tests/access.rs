//! After an add, every list of what an Alfonso may use is out of date,
//! picked or not: Service Connections lists an added server for every
//! Alfonso. Only the lists a configuration page shows are read again.

use alfonso_core::panes::catalog::add_server::dialog::Dialog as Core;
use alfonso_core::wire::Op;

use super::*;
use crate::dialog::details::tests as details;

/// The plugin lists read for `agent` so far.
fn lists_of(calls: &details::Calls, agent: &str) -> usize {
    details::sent(calls, Op::PluginAccessList)
        .iter()
        .filter(|params| params["agent_id"] == agent || params["agent"] == agent)
        .count()
}

/// Adds the server at `url` with `picks` as one press would, past the
/// gate, and answers the add with its success.
fn add(rt: &mut Runtime<App>, url: &'static str, picks: Vec<String>) {
    rt.update(move |s, _| {
        let candidates = runtime::candidates(s);
        let mut core = Core::default();
        core.edit_url(url);
        core.continue_to_review();
        for pick in &picks {
            assert!(core.toggle_pick(pick, &candidates), "{pick} is offered");
        }
        let approval = core
            .approval(None, &candidates, runtime::link(s))
            .expect("the add may go");
        let (_, step) = runtime::begin(s, &approval, None).expect("the address is free");
        runtime::dispatch(s, step);
    });
    // A browser add, as the form starts.
    answer(rt, "connections.add_mcp", added("auth_required"));
}

#[test]
fn an_add_marks_every_access_list_stale_and_reads_again_only_the_one_in_sight() {
    let (mut rt, id, calls) = details::window();
    details::show(&mut rt, &id);
    rt.update(|s, tx| {
        crate::dialog::persona_config::scenes::on_tab(
            s,
            &id,
            alfonso_core::panes::persona_config::Tab::Tools,
            tx,
        )
    });
    settle(&mut rt);
    SENT.with_borrow_mut(Vec::clear);
    rt.update(|s, _| {
        stand_in(s);
        bind_here(s);
    });
    let first = lists_of(&calls, &id);
    assert!(first >= 1, "the page read its plugins");
    let total = details::sent(&calls, Op::PluginAccessList).len();
    // No Alfonso picked: the one in sight, unpicked, is read again.
    add(&mut rt, "https://one.example.test/mcp", Vec::new());
    assert_eq!(lists_of(&calls, &id), first + 1);
    assert_eq!(
        details::sent(&calls, Op::PluginAccessList).len(),
        total + 1,
        "never the whole fleet"
    );
    // Two Alfonsos picked, neither the one in sight: the same.
    let others: Vec<String> = offered(&rt)
        .into_iter()
        .filter(|other| *other != id)
        .take(2)
        .collect();
    assert_eq!(others.len(), 2, "two other Fonsos are offered");
    add(&mut rt, "https://two.example.test/mcp", others);
    assert_eq!(lists_of(&calls, &id), first + 2);
    assert_eq!(details::sent(&calls, Op::PluginAccessList).len(), total + 2);
    assert_eq!(count("connections.add_mcp"), 2);
}

#[test]
fn a_refused_add_leaves_the_access_lists_as_they_are() {
    let (mut rt, id, calls) = details::window();
    details::show(&mut rt, &id);
    rt.update(|s, tx| {
        crate::dialog::persona_config::scenes::on_tab(
            s,
            &id,
            alfonso_core::panes::persona_config::Tab::Tools,
            tx,
        )
    });
    settle(&mut rt);
    SENT.with_borrow_mut(Vec::clear);
    rt.update(|s, _| stand_in(s));
    let before = details::sent(&calls, Op::PluginAccessList).len();
    rt.update(|s, _| {
        let mut core = Core::default();
        core.edit_url(URL);
        core.continue_to_review();
        let approval = core
            .approval(None, &runtime::candidates(s), runtime::link(s))
            .expect("the add may go");
        let (_, step) = runtime::begin(s, &approval, None).expect("the address is free");
        runtime::dispatch(s, step);
    });
    answer(&mut rt, "connections.add_mcp", declined());
    assert_eq!(details::sent(&calls, Op::PluginAccessList).len(), before);
}
