//! Replay the recorded messages through the list Desktop consumes. A list
//! identifies the parts of a reply separately, even on a retry of the step.

use super::cases;
use alfonso_chat::chat_levels::Level;
use alfonso_chat::list::{sample::Sample, shared::Kind};
use alfonso_chat::rows::items::{Entry, Item};
use alfonso_chat::rows::steps::{List, Parts, Thing, View, ViewChange, What};
use alfonso_chat::transcript::NoFacts;
use serde_json::{Value, json};

fn sample(case: &Value) -> Sample {
    let mut row = case["row"].clone();
    let facts = &case["facts"];
    if facts["answersAsk"] == true {
        row["wake"] = json!({"items": [{"kind": "ask_answer"}]});
    }
    if let Some(said) = facts["turnSaid"].as_bool() {
        row["turnSaid"] = said.into();
    }
    Sample::of_page(&json!({"messages": [row]}))
}

#[test]
fn a_page_keeps_the_recorded_speakers_and_the_position_of_each_answer() {
    let data = cases();
    let messages = data["items"].as_array().unwrap();
    assert_eq!(messages.len(), 17);
    for case in messages {
        let name = &case["name"];
        let opening = sample(case).opening();
        let mut actual = Vec::new();
        for entry in opening.entries.iter().filter(|e| e.kind != Kind::Chat) {
            assert_eq!(
                entry.message.as_deref(),
                case["row"]["messageId"].as_str(),
                "{name}"
            );
            actual.push(match entry.kind {
                Kind::Person => "person",
                Kind::AskAnswer => "askAnswer",
                Kind::Arrival => "arrival",
                Kind::Say => "say",
                Kind::Passage if entry.simple => "final",
                Kind::Passage => "commentary",
                Kind::Call if entry.simple => "ask",
                Kind::Call => "call",
                Kind::Thinking => "thinking",
                Kind::Unreadable => "unreadable",
                other => panic!("{name}: unexpected entry {other:?}"),
            });
        }
        // A closing marker in a step with words is not a separate list
        // entry. Host-only messages are arrivals, never the person's words.
        let expected: Vec<_> = case["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["kind"].as_str().unwrap())
            .filter(|kind| *kind != "turnEnd")
            .collect();
        if name == "person-host-only" {
            assert_eq!(actual, ["arrival"]);
        } else {
            assert_eq!(actual, expected, "{name}");
        }
    }
}

fn items(sample: &Sample) -> Vec<Item> {
    sample
        .things(sentences::Language::English)
        .into_iter()
        .map(|thing| match thing {
            Thing::Item(item) => (*item).clone(),
            Thing::Entry(entry) => Item::Work {
                id: format!("work:{}", entry.id()),
                entries: vec![(*entry).clone()],
            },
        })
        .collect()
}

#[test]
fn changes_leave_the_desktop_list_equal_to_a_fresh_read_at_every_level() {
    let data = cases();
    let messages = data["items"].as_array().unwrap();
    let mut checked = 0;
    for level in Level::ALL {
        let mut parts = Parts::default();
        let mut view = View::new(level.view(), sentences::Language::English);
        let mut list = List::default();
        let mut held = Vec::new();
        for case in messages {
            held.extend(items(&sample(case)));
            let touched = parts.take(&held, &|_| false, &NoFacts);
            list.apply(view.update(&parts, &touched));
            let mut fresh = View::new(level.view(), sentences::Language::English);
            let mut whole = Parts::default();
            let all = whole.take(&held, &|_| false, &NoFacts);
            fresh.update(&whole, &all);
            assert!(
                list.rows().iter().map(|r| &r.row).eq(fresh.rows()),
                "{level:?}: {}",
                case["name"]
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 68);
}

#[test]
fn a_joined_group_keeps_its_choice_or_inherits_only_from_the_first_group() {
    let data = cases();
    let messages = data["items"].as_array().unwrap();
    let find = |name: &str| messages.iter().find(|c| c["name"] == name).unwrap();
    let separator = items(&sample(find("person")));
    assert!(matches!(separator.as_slice(), [Item::User(_)]));
    let template = sample(find("text-mid-turn"))
        .things(sentences::Language::English)
        .into_iter()
        .find_map(|thing| {
            let Thing::Entry(entry) = thing else {
                return None;
            };
            let Entry::Call(call) = &*entry else {
                return None;
            };
            Some(call.clone())
        })
        .unwrap();
    let calls = |keys: &[&str]| Item::Work {
        id: format!("work:{}", keys[0]),
        entries: keys
            .iter()
            .map(|key| {
                let mut call = template.clone();
                call.id = (*key).into();
                Entry::Call(call)
            })
            .collect(),
    };
    for (new_key, first, later, chosen) in [
        (false, Some(false), true, Some(false)),
        (false, None, true, None),
        (true, Some(true), false, Some(true)),
        (true, None, true, None),
    ] {
        let mut parts = Parts::default();
        let mut view = View::new(Level::Activity.view(), sentences::Language::English);
        let before = [calls(&["a"]), separator[0].clone(), calls(&["d"])];
        let touched = parts.take(&before, &|_| false, &NoFacts);
        view.update(&parts, &touched);
        let lines = |view: &View| {
            view.rows()
                .filter(|r| matches!(r.what, What::Line { .. }))
                .map(|r| r.key.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(lines(&view), ["run:a", "run:d"]);
        for (key, open) in [("run:a", first), ("run:d", Some(later))] {
            if let Some(open) = open {
                view.set(
                    &parts,
                    ViewChange::Opened {
                        key: key.into(),
                        open,
                    },
                );
            }
        }
        let (after, key) = if new_key {
            (calls(&["b", "a", "d"]), "run:b")
        } else {
            (calls(&["a", "d"]), "run:a")
        };
        let touched = parts.take(&[after], &|_| false, &NoFacts);
        view.update(&parts, &touched);
        assert_eq!(lines(&view), [key]);
        assert_eq!(view.chosen().get(key).copied(), chosen);
    }
}
