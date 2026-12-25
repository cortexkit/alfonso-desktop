use std::{cell::Cell, collections::HashMap};

use rune::{App, AppSpec, El, Env, Runtime, col, el, memo::region};

use super::{Change, Shown, ShownBy, write_stamp};

#[test]
fn visible_keyed_writes_move_the_window_stamp() {
    fn check(path: &str, changed: bool, apply: impl FnOnce()) {
        let before = write_stamp();
        apply();
        assert_eq!(write_stamp() != before, changed, "{path}");
    }

    let mut by = ShownBy::new(HashMap::from([('a', 0), ('b', 0)]));
    ShownBy::of(&by, &'a');
    ShownBy::of(&by, &'b');
    check("unchanged key", false, || {
        ShownBy::apply_key(&mut by, &'a', |_| false);
    });
    check("Change::None", false, || {
        ShownBy::apply(&mut by, |_| Change::None);
    });
    check("empty Change::Keys", false, || {
        ShownBy::apply(&mut by, |_| Change::Keys(vec![]));
    });
    check("apply_key with a reader", true, || {
        ShownBy::apply_key(&mut by, &'a', |map| map.insert('a', 1) != Some(1));
    });
    check("apply_key without a reader", true, || {
        ShownBy::apply_key(&mut by, &'c', |map| map.insert('c', 1).is_none());
    });
    check("Change::Keys", true, || {
        ShownBy::apply(&mut by, |map| {
            map.insert('b', 1);
            Change::Keys(vec!['b'])
        });
    });
    check("Change::All", true, || {
        ShownBy::apply(&mut by, |map| {
            map.values_mut().for_each(|n| *n += 1);
            Change::All
        });
    });
    check("mutable borrow", true, || {
        by.insert('c', 3);
    });
    check("quiet removal", false, || {
        ShownBy::quiet(&mut by).remove(&'a');
    });
    check("forget", true, || ShownBy::forget(&mut by, &'a'));
    check("forget a key without a reader", true, || {
        ShownBy::quiet(&mut by).remove(&'c');
        ShownBy::forget(&mut by, &'c');
    });
    check("forget_removed with no removal", false, || {
        ShownBy::forget_removed(&mut by, |_, _| false);
    });
    check("forget_removed with a removal", true, || {
        ShownBy::quiet(&mut by).remove(&'b');
        ShownBy::forget_removed(&mut by, |key, map| !map.contains_key(key));
    });
}

#[derive(Default)]
struct Sample {
    outer: Shown<u32>,
    inner: Shown<u32>,
    other: Shown<u32>,
    by: ShownBy<char, HashMap<char, u32>>,
    generation: Cell<u32>,
    pressed: u32,
}

fn keyed_runtime() -> Runtime<Sample> {
    runtime(|s, _| {
        col()
            .child(region("first", || {
                probe(s, *ShownBy::of(&s.by, &'a').get(&'a').unwrap_or(&0)).h(24.)
            }))
            .child(region("second", || {
                probe(s, *ShownBy::of(&s.by, &'b').get(&'b').unwrap_or(&0)).h(24.)
            }))
            .child(region("all", || probe(s, s.by.values().sum()).h(24.)))
    })
}

#[test]
fn writing_a_missing_entry_rebuilds_only_its_reader_and_the_whole_store_reader() {
    let mut rt = keyed_runtime();
    let before = ["first", "second", "all"].map(|key| installed(&mut rt, key));
    rt.update(|s, _| ShownBy::apply_key(&mut s.by, &'a', |store| store.insert('a', 1).is_none()));
    rt.frame(0.);
    let after = ["first", "second", "all"].map(|key| installed(&mut rt, key));
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_ne!(after[2], before[2]);
    rt.update(|s, _| {
        ShownBy::apply(&mut s.by, |store| {
            store.insert('b', 2);
            Change::Keys(vec!['b'])
        })
    });
    rt.frame(0.);
    let both = ["first", "second", "all"].map(|key| installed(&mut rt, key));
    assert_eq!(both[0], after[0]);
    assert_ne!(both[1], after[1]);
    assert_ne!(both[2], after[2]);
}

#[test]
fn deref_mut_rebuilds_all_readers_and_forgetting_rebuilds_only_the_removed_key() {
    let mut rt = keyed_runtime();
    let before = ["first", "second", "all"].map(|key| installed(&mut rt, key));
    rt.update(|s, _| {
        s.by.insert('a', 1);
    });
    rt.frame(0.);
    let after = ["first", "second", "all"].map(|key| installed(&mut rt, key));
    assert!(
        before
            .into_iter()
            .zip(after)
            .all(|(before, after)| before != after)
    );
    rt.update(|s, _| {
        ShownBy::quiet(&mut s.by).remove(&'a');
        ShownBy::forget(&mut s.by, &'a');
    });
    rt.frame(0.);
    let removed = ["first", "second", "all"].map(|key| installed(&mut rt, key));
    assert_ne!(removed[0], after[0]);
    assert_eq!(removed[1], after[1]);
    assert_ne!(removed[2], after[2]);
}

// Debug Rune runs an extra build to check reuse, but keeps the old handlers.
// The generation in the installed handler tells us which build was kept.
fn probe(s: &Sample, shown: u32) -> El {
    let generation = s.generation.get() + 1;
    s.generation.set(generation);
    el().w(40.)
        .h(40.)
        .label(shown.to_string())
        .on_press(move |s: &mut Sample| s.pressed = generation)
}

fn runtime(view: fn(&Sample, &mut rune::Cx<Sample>) -> El) -> Runtime<Sample> {
    let mut rt = App::new(AppSpec::new("Shown", (100., 100.), Sample::default, view))
        .headless_runtime((100., 100.), Env::new(false, 1.));
    rt.frame(0.);
    rt
}

fn installed(rt: &mut Runtime<Sample>, key: &str) -> u32 {
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap()
        .rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_ne!(rt.state.pressed, 0, "the probe receives the press");
    rt.state.pressed
}

#[test]
fn a_mutable_borrow_rebuilds_the_region_that_read_the_cell() {
    let mut rt = runtime(|s, _| region("shown", || probe(s, *s.outer)));
    let first = installed(&mut rt, "shown");
    rt.update(|s, _| {
        let _: &mut u32 = &mut s.outer;
    });
    rt.frame(0.);
    assert_ne!(
        installed(&mut rt, "shown"),
        first,
        "even an unchanged mutable borrow must rebuild the region"
    );
}

#[test]
fn quiet_peek_and_another_cells_write_keep_the_region() {
    let mut rt = runtime(|s, _| {
        region("kept", || {
            let _ = Shown::peek(&s.other);
            probe(s, *s.outer)
        })
    });
    let first = installed(&mut rt, "kept");
    rt.update(|s, _| {
        let version = Shown::version(&s.outer);
        let _: &mut u32 = Shown::quiet(&mut s.outer);
        assert_eq!(Shown::version(&s.outer), version);
    });
    rt.frame(0.);
    assert_eq!(
        installed(&mut rt, "kept"),
        first,
        "quiet must not invalidate a read cell"
    );
    rt.update(|s, _| *s.other = 1);
    rt.frame(0.);
    assert_eq!(
        installed(&mut rt, "kept"),
        first,
        "peeking must not depend on the other cell"
    );
}

#[test]
fn rebuilding_the_outer_region_keeps_the_unchanged_inner_region() {
    let mut rt = runtime(|s, _| {
        region("outer", || {
            col()
                .child(probe(s, *s.outer).key("outer-probe"))
                .child(region("inner", || probe(s, *s.inner)))
        })
    });
    let outer = installed(&mut rt, "outer-probe");
    let inner = installed(&mut rt, "inner");
    rt.update(|s, _| *s.outer = 3);
    rt.frame(0.);
    assert_ne!(installed(&mut rt, "outer-probe"), outer);
    assert_eq!(installed(&mut rt, "inner"), inner);
}

#[test]
fn poll_log_counts_token_writes_but_not_quiet_edits() {
    use crate::poll_log::write_count;

    fn writes(expected: u64, apply: impl FnOnce()) {
        let before = write_count();
        apply();
        assert_eq!(write_count() - before, expected);
    }

    let mut shown = Shown::new(0);
    writes(0, || *Shown::quiet(&mut shown) = 1);
    writes(0, || Shown::apply(&mut shown, |_| false));
    writes(1, || {
        Shown::apply(&mut shown, |n| {
            *n = 2;
            true
        })
    });
    writes(1, || *shown = 3);

    let mut by = ShownBy::new(HashMap::from([('a', 0), ('b', 0)]));
    ShownBy::of(&by, &'a');
    ShownBy::of(&by, &'b');
    writes(0, || ShownBy::quiet(&mut by).clear());
    writes(0, || ShownBy::apply_key(&mut by, &'a', |_| false));
    writes(0, || ShownBy::apply(&mut by, |_| Change::None));
    writes(0, || ShownBy::apply(&mut by, |_| Change::Keys(vec![])));
    writes(2, || {
        ShownBy::apply_key(&mut by, &'a', |map| map.insert('a', 1).is_none())
    });
    writes(1, || {
        ShownBy::apply_key(&mut by, &'c', |map| map.insert('c', 1).is_none())
    });
    writes(2, || {
        ShownBy::apply(&mut by, |_| Change::Keys(vec!['a', 'c']))
    });
    writes(3, || ShownBy::apply(&mut by, |_| Change::All));
    writes(3, || by.clear());
    writes(2, || ShownBy::forget(&mut by, &'a'));
    writes(1, || ShownBy::forget(&mut by, &'a'));
    ShownBy::of(&by, &'a');
    writes(0, || ShownBy::forget_removed(&mut by, |_, _| false));
    writes(3, || ShownBy::forget_removed(&mut by, |_, _| true));
}
