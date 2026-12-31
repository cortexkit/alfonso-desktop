//! Setup streams made up, not recorded from `ck`, for what no recorded one
//! has yet: a safety question that says what each level means, and the last
//! page's notes of a newer `ck`. The recorded lines around them stay as they
//! are.

use alfonso_core::setup::Id;
use serde_json::{Value, json};

use super::{FULL, PLACED};

/// The id of the safety question in [`FULL`], which the made-up one keeps.
pub(crate) const SAFETY_ID: Id = Id::Number(4);

/// How the levels of a made-up safety question stand.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Levels {
    /// A first install: Balanced is recommended, and nothing is set yet.
    First,
    /// The computer is at Careful.
    Current,
    /// The computer is at no level, closest to Balanced.
    Closest,
    /// As [`Self::Closest`], with a dozen modules under each level.
    Long,
    /// As [`Self::First`], with one module under each level, so what stands
    /// under it is in sight.
    Few,
}

const NAMES: [(&str, [&str; 2]); 4] = [
    (
        "Open",
        [
            "Fonsos do almost everything on their own.",
            "For a computer that holds nothing you would mind losing.",
        ],
    ),
    (
        "Balanced",
        [
            "Fonsos do everyday work on their own and ask before anything that is hard to undo.",
            "They also ask before anything leaves this computer.",
        ],
    ),
    (
        "Careful",
        [
            "Fonsos ask before they change anything outside their own work.",
            "Expect to answer a few questions a day.",
        ],
    ),
    (
        "Locked",
        [
            "Fonsos ask before every action that touches this computer.",
            "Nothing runs while you are away.",
        ],
    ),
];

fn line(event: Value) -> String {
    event.to_string()
}

fn kept(lines: Vec<String>) -> &'static str {
    lines.join("\n").leak()
}

fn event(line: &str) -> Value {
    serde_json::from_str(line).expect("a recorded line is JSON")
}

fn level(at: usize, levels: Levels) -> Value {
    let (name, detail) = NAMES[at];
    let mut points = vec![
        json!({"name": "Voice and Media", "lines": [
            format!("At {name}, a Fonso asks before it records your voice."),
            "Pictures it makes stay on this computer.",
        ]}),
        json!({"name": "Service Connections", "lines": [
            "Reading your mail needs no question. Sending does.",
        ]}),
        json!({"name": "Credential Vault", "lines": [
            "A secret’s first use always asks.",
            "Every use after that is written down where you can read it.",
        ]}),
    ];
    match levels {
        Levels::Few => points.truncate(1),
        Levels::Long => points.extend((1..=9).map(|n| {
            json!({"name": format!("Module {n}"), "lines": [
                "It asks before it changes a file outside the project it works in, however small \
                 the change is and whoever asked for it.",
                "It keeps what it learned for thirty days.",
            ]})
        })),
        _ => {}
    }
    json!({
        "label": name,
        "tone": null,
        "detail": detail,
        "recommended": at == 1,
        "now": match levels {
            Levels::Current if at == 2 => json!("current"),
            Levels::Closest | Levels::Long if at == 1 => json!("closest"),
            _ => Value::Null,
        },
        "points": points,
        "every_setting": [
            "[daemon]",
            "confirm_update_undo = true",
            "routine_actions = \"prompt\"",
            "",
            "[media]",
            format!("record_voice = \"{}\"", if at == 0 { "allow" } else { "prompt" }),
        ],
    })
}

/// The recorded install up to its safety question, with that question as a
/// newer `ck` asks it.
pub(crate) fn safety(levels: Levels) -> &'static str {
    // Cut at the question itself: a later line would close the open question.
    let through_question = FULL
        .lines()
        .position(|line| event(line)["kind"] == "safety_level")
        .expect("the full install records a safety question")
        + 1;
    kept(
        FULL.lines()
            .take(through_question)
            .map(|recorded| {
                let mut event = event(recorded);
                if event["kind"] != "safety_level" {
                    return recorded.to_owned();
                }
                event["body"] = json!([
                    "How much Fonsos may do on this computer without asking you. You can change \
                     it later in Settings."
                ]);
                event["choices"] = (0..NAMES.len()).map(|at| level(at, levels)).collect();
                event["selected"] = json!(if levels == Levels::Current { 2 } else { 1 });
                line(event)
            })
            .collect(),
    )
}

/// The recorded first install that placed Alfonso, with the last page's
/// notes as a newer `ck` sends them: the recovery key by its kind and no
/// terminal command, then the safety level with what it means.
pub(crate) fn last_page() -> &'static str {
    kept(
        PLACED
            .lines()
            .filter_map(|recorded| {
                let mut event = event(recorded);
                match event["type"].as_str() {
                    Some("notice") => return None,
                    Some("summary_note") => {
                        event["kind"] = json!("recovery_key");
                        let mut level = event.clone();
                        level["kind"] = json!("safety_level");
                        level["text"] = json!("Safety level: Balanced.");
                        level["lines"] = json!([
                            "Fonsos do everyday work on their own and ask before anything that \
                             is hard to undo.",
                            "They also ask before anything leaves this computer.",
                        ]);
                        return Some(format!("{}\n{}", line(event), line(level)));
                    }
                    _ => {}
                }
                Some(line(event))
            })
            .collect(),
    )
}

/// What `ck setup alfonso-desktop --stream` says when it put Alfonso right
/// again: a plan of that one part, and no app to open on its last line.
pub(crate) fn repair() -> &'static str {
    const APP: &str = "alfonso-desktop";
    kept(
        PLACED
            .lines()
            .filter_map(|recorded| {
                let mut event = event(recorded);
                match event["type"].as_str() {
                    Some("notice" | "summary_note") => return None,
                    Some("plan") => event["parts"]
                        .as_array_mut()
                        .expect("a plan has parts")
                        .retain(|part| part["component"] == APP),
                    Some("part") if event["component"] != APP => return None,
                    Some("end") => {
                        event
                            .as_object_mut()
                            .expect("a line is an object")
                            .remove("installed_app");
                    }
                    _ => {}
                }
                Some(line(event))
            })
            .collect(),
    )
}
