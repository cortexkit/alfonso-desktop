//! The Agent Foundational Toolkit's calls can get new summary words while an
//! older read of their views is still in flight. Both recordings go into one
//! chat's cache, and the line of the calls keeps the newer words.

use std::collections::HashMap;
use std::sync::Arc;

use alfonso_chat::chat_levels::{Kind, KindView, Level, Stretches};
use alfonso_chat::list::sample::Sample;
use alfonso_chat::rows::call_facts::HeldFacts;
use alfonso_chat::rows::items::{Entry, Item};
use alfonso_chat::rows::steps::Thing;
use alfonso_chat::rows::{What, rows_with};

use crate::panes::call_dialog::cache::Cache;
use crate::wire::tool_display::{self, PinView, Read, ViewAnswer};

fn key(entry: &Entry) -> String {
    let Entry::Call(call) = entry else {
        panic!("not a call: {entry:?}")
    };
    call.pinned.as_ref().unwrap().key.clone()
}

/// The words of the one line a stretch of `entries` folds into.
fn line(entries: &[Entry], facts: &HeldFacts) -> Vec<String> {
    let mut view = Level::Work.view();
    view.stretches = Stretches::Collapsed;
    for kind in Kind::ALL {
        *view.kind_mut(kind) = KindView {
            show: true,
            group: true,
            collapse: false,
        };
    }
    let work = [Item::Work {
        id: "work".into(),
        entries: entries.to_vec(),
    }];
    let mut lines = rows_with(
        &work,
        &view,
        &HashMap::new(),
        false,
        facts,
        sentences::Language::English,
    )
    .into_iter()
    .filter_map(|row| match row.what {
        What::Stretch { summary, .. } => Some(summary.phrases),
        _ => None,
    });
    let line = lines.next().expect("the calls fold into a line");
    assert!(lines.next().is_none(), "one stretch");
    line
}

fn calls() -> (Vec<Entry>, HeldFacts) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-aft-read-side-v2");
    let read = |file: &str| std::fs::read(path.join(file)).unwrap();
    let page = serde_json::from_slice(&read("01-page.json")).unwrap();
    let things = Sample::of_page(&page)
        .things(sentences::Language::English)
        .into_iter();
    let entries: Vec<_> = things
        .filter_map(|thing| match thing {
            Thing::Entry(entry) if matches!(*entry, Entry::Call(_)) => Some((*entry).clone()),
            _ => None,
        })
        .collect();
    assert_eq!(entries.len(), 32);
    let views = tool_display::views(&read("02-views.json")).unwrap();
    assert!(views.skipped.is_empty());
    let mut facts = HeldFacts::default();
    for (pin, answer) in views.values {
        let ViewAnswer::Kept(PinView::View(view)) = answer else {
            panic!("missing {pin}")
        };
        facts.summaries.insert(pin, *view.summary.unwrap());
    }
    assert_eq!(facts.summaries.len(), 13);
    assert!(facts.take_records(&tool_display::records(&read("03-records.json")).unwrap()));
    assert_eq!(facts.records.len(), 32);
    (entries, facts)
}

#[test]
fn aft_summary_replaces_old_views_without_using_late_words() {
    let (entries, mut facts) = calls();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let bytes = |name: &str| {
        Arc::<[u8]>::from(std::fs::read(path.join(name).join("02-views.json")).unwrap())
    };
    let old = bytes("phone-reader-aft-read-side-v1");
    let new = bytes("phone-reader-aft-read-side-v2");
    let mut cache = Cache::default();
    let chat = ("broca".into(), "recording".into());
    let pins: Vec<_> = facts.summaries.keys().cloned().collect();
    let plain = Read::Views(pins.clone(), Default::default());
    cache.keep_page(&chat, &plain, old.clone());
    let held = pins
        .iter()
        .map(|pin| (pin.clone(), cache.summary(&chat, pin).unwrap().0))
        .collect();
    let previous = cache.revision();
    let sync = |facts: &mut HeldFacts, cache: &Cache| {
        for pin in &pins {
            let (_, Some(words)) = cache.summary(&chat, pin).unwrap() else {
                panic!("missing summary: {pin}")
            };
            facts.summaries.insert(pin.clone(), words.clone());
        }
    };
    let one = |k: &str, facts: &HeldFacts| {
        line(
            std::slice::from_ref(entries.iter().find(|e| key(e) == k).unwrap()),
            facts,
        )
    };
    sync(&mut facts, &cache);
    assert_eq!(
        one("bash-kill-already-finished", &facts),
        ["Stopped 1 command"]
    );
    cache.keep_page(&chat, &Read::Views(pins.clone(), held), new);
    assert!(cache.revision() > previous);
    cache.keep_page(&chat, &plain, old);
    sync(&mut facts, &cache);
    assert_eq!(
        pins.iter()
            .filter(|pin| cache.summary(&chat, pin).unwrap().0 == 2)
            .count(),
        7
    );
    for (name, expected) in [
        ("bash-kill-already-finished", "Tried to stop 1 command"),
        ("bash-kill-not-stopped", "Tried to stop 1 command"),
        ("bash-kill-stopped", "Stopped 1 command"),
        ("outline-files", "Listed 1 folder"),
        ("outline-not-found", "Tried to read 1 file"),
        ("read-issue", "Read 1 issue"),
        ("read-pull-request", "Read 1 pull request"),
        ("read-file", "Read 1 file"),
        ("read-failed", "Tried to read 1 file"),
        ("read-not-found", "Tried to read 1 file"),
        ("read-not-allowed", "Tried to read 1 file"),
    ] {
        assert_eq!(one(name, &facts), [expected], "{name}");
    }
}
