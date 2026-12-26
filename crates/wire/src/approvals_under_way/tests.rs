use serde_json::{Value, json};

use super::disk::Disk;
use super::*;

fn entry(card: &str, request: &str) -> Entry {
    Entry {
        answer: Answer::Vault {
            choice: "allow".into(),
            duration: Some("once".into()),
        },
        computer: None,
        card: card.into(),
        round: Some(0),
        digest: "ab".into(),
        stage: Stage::Asked,
        operation: Operation::SecretApprove,
        request: request.into(),
        until: 100,
    }
}

fn on_disk(stage: &str) -> (String, String) {
    ("vault".into(), stage.into())
}

#[test]
fn an_entry_goes_from_asked_to_granted_to_gone_and_a_resend_keeps_its_stage() {
    let disk = Disk::default();
    let under_way = disk.start(0);
    let one = entry("one", "{}");
    under_way.asked(one.clone());
    assert_eq!(disk.stages(), [on_disk("asked")]);
    under_way.granted(&one.key());
    assert_eq!(disk.stages(), [on_disk("granted")]);
    under_way.asked(one.clone());
    assert_eq!(disk.stages(), [on_disk("granted")], "the same request");
    under_way.asked(entry("one", "a new press"));
    assert_eq!(disk.stages(), [on_disk("asked")], "another request");
    under_way.over(&one.key());
    assert!(disk.entries().is_empty());
}

/// Another card, a round, a list or a changed card under the same id has an
/// entry of its own.
#[test]
fn an_entry_is_only_the_very_cards_it_was_written_for() {
    let disk = Disk::default();
    let under_way = disk.start(0);
    let one = entry("one", "{}");
    let others = [
        Entry {
            card: "two".into(),
            ..one.clone()
        },
        Entry {
            round: Some(1),
            ..one.clone()
        },
        Entry {
            computer: Some("51c3".into()),
            ..one.clone()
        },
        Entry {
            digest: "cd".into(),
            ..one.clone()
        },
    ];
    under_way.asked(one.clone());
    for other in &others {
        under_way.asked(other.clone());
    }
    assert_eq!(disk.entries().len(), 5);
    under_way.over(&one.key());
    assert_eq!(disk.entries().len(), 4);
}

/// The start takes in what the file held, once: each entry waits until its
/// card is found, and one past its time goes, then and later.
#[test]
fn a_start_reads_the_entries_and_lets_go_of_the_ones_past_their_time() {
    let disk = Disk::default();
    let first = disk.start(0);
    first.asked(entry("one", "{}"));
    first.asked(Entry {
        until: 50,
        ..entry("old", "{}")
    });
    let second = disk.start(50);
    let waiting = second.waiting(Kind::Vault);
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0] == entry("one", "{}"));
    assert_eq!(disk.entries().len(), 1, "the old one is gone from the disk");
    assert!(second.waiting(Kind::Fleet).is_empty());
    second.found(&waiting[0].key());
    assert!(second.waiting(Kind::Vault).is_empty(), "found once");
    assert_eq!(disk.entries().len(), 1, "and still kept");
    second.prune(|_| 99);
    assert_eq!(disk.entries().len(), 1);
    second.prune(|_| 100);
    assert!(disk.entries().is_empty());
}

/// An entry that names an operation, a kind or a stage this version doesn't
/// know goes alone. A file that is no list holds nothing.
#[test]
fn an_entry_that_cant_be_read_goes_alone() {
    let whole = serde_json::to_value(entry("one", "{}")).unwrap();
    let with = |member: &str, value: Value| {
        let mut entry = whole.clone();
        entry[member] = value;
        entry
    };
    let disk = Disk::default();
    disk.plant(&[
        with("operation", json!("secret_delete")),
        with("kind", json!("later")),
        with("stage", json!("later")),
        with("until", json!(null)),
        json!("not an entry"),
        whole.clone(),
    ]);
    assert_eq!(disk.start(0).waiting(Kind::Vault).len(), 1);
    assert_eq!(disk.entries(), [whole]);
    assert!(reads(b"[]") && reads(br#"["not an entry"]"#));
    for bytes in [&b""[..], b"{}", b"[{\"half"] {
        assert!(!reads(bytes));
        let under_way = UnderWay::open(Some(bytes), 0, Box::new(disk.clone()));
        assert!(under_way.waiting(Kind::Vault).is_empty());
    }
}

/// The default, which a window that only looks has, saves nothing.
#[test]
fn without_a_file_nothing_is_kept() {
    let under_way = UnderWay::default();
    under_way.asked(entry("one", "{}"));
    assert!(under_way.waiting(Kind::Vault).is_empty());
}

#[test]
fn a_debug_dump_names_only_the_kind_and_the_stage() {
    let shown = format!("{:?}", entry("a card", "a request"));
    assert_eq!(shown, "Entry { kind: Vault, stage: Asked, .. }");
}
