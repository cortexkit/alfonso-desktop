//! Tests of `crate::wire::consent` that need a page: its words, rows or controls.

use crate::panes::ask_dialog::approval::who_asks;
use crate::wire::consent::*;
use serde_json::Value;

fn served(name: &str) -> Card {
    let file = match name {
        "here" => {
            fixture_bytes!("consent-requester-engram-v1/phone-approval-desktop-get-reply.json")
                .as_slice()
        }
        "paired" => {
            fixture_bytes!("consent-requester-engram-v1/paired-approval-paired-get-reply.json")
                .as_slice()
        }
        other => panic!("{other}"),
    };
    card(&serde_json::from_slice::<Value>(file).unwrap()).unwrap()
}

#[test]
fn a_computer_that_asks_for_the_backups_reads_as_a_card_with_a_check() {
    for (name, computer, asks) in [
        ("here", None, "Backup and Restore"),
        ("paired", Some("Studio"), "Backup and Restore on Studio"),
    ] {
        let card = served(name);
        assert_eq!(card.prompt, "Let Laptop use your backups?", "{name}");
        assert_eq!(card.agent, None, "{name}: no Fonso asks");
        assert_eq!(who_asks(Some(&card), None, computer).as_deref(), Some(asks));
        assert_eq!(card.require_presence, Some(true), "{name}");
        assert!(card.can_grant(), "{name}");
        assert_eq!(card.default.as_deref(), Some("deny"), "{name}");
        let options: Vec<_> = card.options.iter().map(|each| &*each.label).collect();
        assert_eq!(options, ["Let it use my backups", "Don't allow"], "{name}");
        assert_eq!(card.facts.len(), 3, "{name}");
    }
}
