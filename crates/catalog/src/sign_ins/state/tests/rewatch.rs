//! The watch of the vault's list, which ends when the vault starts again while
//! the connection stays as it is.

use std::time::Duration;

use subc_client_rs::CallError;

use super::*;
use crate::wire::out_of_reach;

impl Route {
    fn watch_ended(&mut self, watch: InventoryWatch) {
        self.effects.extend(self.state.inventory_ended(watch));
        self.flush();
    }

    fn watch_opened(&mut self) {
        let watch = self.watch.unwrap();
        self.effects.extend(self.state.inventory_opened(watch));
        self.flush();
    }

    fn lists_read(&self) -> usize {
        let list = |read: &&Read| read.kind == ReadKind::List;
        self.reads.iter().filter(list).count()
    }

    /// The vault didn't answer the newest read of `kind`.
    fn read_failed(&mut self, kind: ReadKind) {
        let read = self.read(kind);
        let down = CallError::OutcomeUnknown("the vault is starting".into());
        self.effects
            .extend(self.state.read_reply(&read, Err(&down)));
        self.flush();
    }
}

/// The vault ends the watch when it starts again. Another one takes its
/// place, and since nobody reported what changed in between, the list is
/// read once it is open.
#[test]
fn a_watch_that_ended_is_opened_again_and_the_list_read_once_it_is_open() {
    let mut route = Route::new();
    route.list(vec![row("a", "ok"), row("b", "ok")]);
    let first = route.watch.unwrap();
    assert_eq!(first.after(), Duration::ZERO);
    route.watch_opened();
    assert_eq!(route.lists_read(), 1, "the page's own first read is enough");

    route.watch_ended(first);
    let second = route.watch.unwrap();
    assert_ne!(second, first, "another watch");
    assert_eq!(second.after(), Duration::from_secs(1));
    assert_eq!(route.lists_read(), 1, "the vault may still be starting");
    route.watch_ended(first);
    assert_eq!(route.watch, Some(second), "the first one ends once");

    route.watch_opened();
    assert_eq!(route.lists_read(), 2);
    route.list(vec![row("b", "ok")]);
    assert_eq!(route.state.rows().unwrap().len(), 1);
    route.watch_opened();
    assert_eq!(route.lists_read(), 2, "opened once");
    // It reports changes as the first one did.
    route.notice();
    assert_eq!(route.lists_read(), 3);
}

/// A vault that stays away is asked less and less often, and one that
/// reports a change again starts afresh.
#[test]
fn a_vault_that_stays_away_is_tried_further_and_further_apart() {
    let mut route = Route::new();
    let waits: Vec<u64> = (0..8)
        .map(|_| {
            route.watch_ended(route.watch.unwrap());
            route.watch.unwrap().after().as_secs()
        })
        .collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
    route.watch_opened();
    route.notice();
    route.watch_ended(route.watch.unwrap());
    assert_eq!(route.watch.unwrap().after(), Duration::from_secs(1));
}

/// Someone who came to the page while the vault was away sees the list once
/// it is back, without pressing anything, and what can be added too.
#[test]
fn a_first_read_that_failed_is_made_good_by_the_next_watch() {
    let mut route = Route::new();
    route.read_failed(ReadKind::List);
    route.read_failed(ReadKind::Providers);
    let down = CallError::OutcomeUnknown("the vault is starting".into());
    let sentence = out_of_reach("The vault", &down);
    assert_eq!(route.state.list_failure(), Some(sentence.as_str()));
    let waiting = route.watch.unwrap();
    assert_eq!(waiting.after(), Duration::from_secs(1));
    // The sentence stays while nothing new is known.
    route.watch_ended(waiting);
    assert_eq!(route.state.list_failure(), Some(sentence.as_str()));

    route.watch_opened();
    route.list(vec![row("a", "ok")]);
    route.providers();
    assert_eq!(route.state.list_failure(), None);
    assert_eq!(route.state.rows().unwrap().len(), 1);
    assert!(route.state.providers().is_some());
}

/// A closed page and a connection that went away open no watch.
#[test]
fn no_watch_is_opened_for_a_page_nobody_sees_or_over_a_lost_connection() {
    let mut route = Route::new();
    let first = route.watch.unwrap();
    route.state.route_lost();
    assert!(route.state.inventory_ended(first).is_none());
    route.reconnect();
    assert!(route.state.inventory_ended(first).is_none(), "an older one");
    let shown = route.watch.unwrap();
    route.action(Press::Direct, |s, i| s.close(Close::Place, i));
    assert!(route.state.inventory_ended(shown).is_none());
}

/// What the person changed shows from the list read after it, whatever the
/// watch says or doesn't.
#[test]
fn every_change_the_vault_made_reads_the_list_again() {
    let mut route = Route::new();
    route.list(vec![row("a", "signed_out")]);
    let a = route.state.row_key("a").unwrap();
    let write = route
        .action(Press::Direct, |s, i| {
            s.press_row(&a, RowWrite::Reactivate, i)
        })
        .unwrap();
    assert_eq!(route.lists_read(), 1);
    route.operator_reply(write, json!({"result": {"ok": true}}));
    assert_eq!(route.state.row_notice("a"), None, "the vault took it");
    assert_eq!(route.lists_read(), 2);
}

/// While the vault may be asking the person, the row says so.
#[test]
fn a_removal_on_its_way_says_that_it_waits_for_the_person() {
    use crate::panes::computer_check::WAITING;

    let mut route = Route::new();
    route.list(vec![row("a", "ok")]);
    route.state.open_row("a");
    let a = route.state.row_key("a").unwrap();
    assert_eq!(route.state.row_notice("a"), None);
    for press in 0..4 {
        if press == 2 {
            route.confirm();
        }
        route.action(Press::Assistive, |s, i| {
            s.press_row(&a, RowWrite::Remove, i)
        });
    }
    assert_eq!(route.writes.len(), 1);
    assert_eq!(route.writes[0].1, WriteKind::Remove);
    assert_eq!(route.state.row_notice("a"), Some(WAITING));
    route.reconnect();
    assert_eq!(route.state.row_notice("a"), None, "nothing waits any more");
}
