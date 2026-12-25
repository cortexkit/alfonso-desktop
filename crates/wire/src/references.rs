//! Issue and pull request references, minted ask, artifact and work item ids,
//! and `@NAME` mentions in text, drawn as links and chips.
//!
//! An agent writes "PR #499" or "cortexkit/aft#12"; the app links them to the
//! repository's page. "@Clio" names an agent, and the app draws it as that
//! agent's chip. An `ask_`, `art_` or `wi_` id names that ask, artifact or
//! work item, and the app opens what it names. Which words count is not this
//! app's to decide: the rules live in `cortexkit-occipital-refs`, which the
//! phone and Prefrontal use too, so the apps mark exactly the words
//! Prefrontal reads as a mention when it tells an agent that a post names it.
//! This module holds the project facts the rules read and turns what they
//! find into Markdown.

use serde::Deserialize;

/// What Prefrontal says about an agent's project (`project-information-v1`).
/// Every member but `id` is optional, and members this app doesn't know are
/// left unread, so later additions don't break it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    // A project may be known only by id, without a display name.
    #[serde(default)]
    pub name: Option<String>,
    // A working folder need not have a checkout or an origin remote.
    #[serde(default)]
    pub repository: Option<Repository>,
}

/// The code repository a project pushes to, as `{host, owner, name}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Repository {
    pub host: String,
    pub owner: String,
    pub name: String,
}

/// The mentions in `text`, by the shared rules, for text written within
/// `project` (`None` where the text belongs to no project, as a room post by
/// the person).
pub fn find(text: &str, project: Option<&Project>) -> Vec<occipital_refs::Reference> {
    let repository = project
        .and_then(|project| project.repository.as_ref())
        .map(|repository| occipital_refs::Repository {
            host: &repository.host,
            owner: &repository.owner,
            name: &repository.name,
        });
    occipital_refs::references(text, &occipital_refs::Project { repository })
}

/// The kind the rules give an `@NAME` mention.
pub use occipital_refs::MENTION;

/// The title a mention's Markdown link carries, which tells the Markdown
/// view to draw the chip for the name its destination holds
/// ([`MENTION_PREFIX`]) in place of a link.
pub const MENTION_TITLE: &str = "ck-mention";

/// What a mention's link destination starts with, before the name.
pub const MENTION_PREFIX: &str = "ck-mention:";

/// `text` with each issue or pull request reference made a Markdown link to
/// its page, each ask, artifact or work item id a link opening what it
/// names, and each `@NAME` mention a link the Markdown view draws as a
/// chip ([`mention_link`]), the words unchanged. The rules never find any
/// of these inside code (besides an id alone in a code span), a link, an
/// HTML tag or a URL, so wrapping one can't break the Markdown around it.
///
/// What is stored, quoted and copied stays the agent's own text: only the
/// copy handed to the Markdown view is linked, and it reads the same.
pub fn linked(text: &str, project: Option<&Project>) -> String {
    let found = find(text, project);
    if found.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + found.len() * 48);
    let mut at = 0;
    for reference in &found {
        if matches!(
            reference.kind,
            occipital_refs::ASK | occipital_refs::ARTIFACT | occipital_refs::WORK_ITEM
        ) {
            let (link, open, close) = id_link(text, reference);
            // The rules report references in order and apart. One that starts
            // inside text already written is left as plain words, so a
            // future rules change can't make this panic.
            if open < at {
                continue;
            }
            out.push_str(&text[at..open]);
            out.push_str(&link);
            at = close;
        } else {
            if reference.start < at {
                continue;
            }
            out.push_str(&text[at..reference.start]);
            if reference.kind == occipital_refs::MENTION {
                out.push_str(&mention_link(&reference.target));
            } else {
                out.push('[');
                out.push_str(&text[reference.start..reference.end]);
                out.push_str("](");
                out.push_str(&reference.target);
                out.push(')');
            }
            at = reference.end;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// The Markdown link for the ask, artifact or work item id `reference` names:
/// the id as its words, opening the id itself by the app's link path. With
/// it, the byte range of `text` the link replaces: the id widened over the
/// backticks where it sits in a code span holding only it.
///
/// The rules report only the id's bytes inside the backticks, so the link's
/// words widen over them (`` [`id`](id) ``), keeping the code look: wrapping
/// the id alone would leave link syntax drawn as code text, which no press
/// could open.
fn id_link(text: &str, reference: &occipital_refs::Reference) -> (String, usize, usize) {
    let bytes = text.as_bytes();
    let mut open = reference.start;
    while open > 0 && bytes[open - 1] == b'`' {
        open -= 1;
    }
    let mut close = reference.end;
    while close < bytes.len() && bytes[close] == b'`' {
        close += 1;
    }
    let (open, close) = if open < reference.start && close > reference.end {
        (open, close)
    } else {
        (reference.start, reference.end)
    };
    (
        format!("[{}]({})", &text[open..close], reference.target),
        open,
        close,
    )
}

/// The Markdown link a mention of `name` becomes: `@NAME` as its words, so a
/// view that draws it as a link still reads the same, and the name in its
/// destination. A name holds only letters, digits, `_` and `-`; `_` is
/// escaped, since it would start emphasis.
pub fn mention_link(name: &str) -> String {
    format!(
        "[@{}]({MENTION_PREFIX}{name} \"{MENTION_TITLE}\")",
        name.replace('_', "\\_")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn assert_project(actual: Option<&Project>, expected: &Value) {
        if expected.is_null() {
            assert_eq!(actual, None);
            return;
        }
        let actual = actual.expect("the recorded project must survive decoding");
        assert_eq!(actual.id, expected["id"].as_str().unwrap());
        assert_eq!(actual.name.as_deref(), expected["name"].as_str());
        match (&actual.repository, &expected["repository"]) {
            (None, Value::Null) => {}
            (Some(repository), expected) => {
                assert_eq!(repository.host, expected["host"].as_str().unwrap());
                assert_eq!(repository.owner, expected["owner"].as_str().unwrap());
                assert_eq!(repository.name, expected["name"].as_str().unwrap());
            }
            _ => panic!("the recorded repository must survive decoding"),
        }
    }

    #[test]
    fn project_information_samples_decode_on_fleet_watch_and_details() {
        use crate::wire::{
            details::details,
            residence::{self, Residence, Residences, Update, Workspace},
        };

        let samples = [
            fixture!("project-information-v1/github.json"),
            fixture!("project-information-v1/id-only.json"),
            fixture!("project-information-v1/multi-root.json"),
            fixture!("project-information-v1/no-remote.json"),
            fixture!("project-information-v1/subgroup.json"),
            fixture!("project-information-v1/workspace.json"),
        ];
        for sample in samples {
            let sample: Value = serde_json::from_str(sample).unwrap();
            let id = sample["agentId"].as_str().unwrap();
            let expected = &sample["fleet"]["project"];
            let workspace = (id == "agent_project_04").then(|| Workspace {
                id: "ws-project-information".into(),
                name: None,
            });
            let seat = workspace.as_ref().map(|_| "workspace_head");
            let row: Residence = serde_json::from_value(sample["fleet"].clone()).unwrap();
            assert_project(row.project.as_ref(), expected);
            assert_eq!(row.seat.as_deref(), seat);
            assert_eq!(row.workspace, workspace);
            // The set records the handler body; agent.details transports it
            // inside a result envelope, as the agent-details vectors do.
            let body = serde_json::json!({"result": sample["details"]});
            let (read, unreadable) = details(&serde_json::to_vec(&body).unwrap()).unwrap();
            assert!(unreadable.is_empty());
            assert_project(read.project.as_ref(), expected);
            assert_eq!(read.seat.as_deref(), seat);
            assert_eq!(read.workspace, workspace);

            // The tagged set holds rows, not envelopes. Wrap them as
            // Prefrontal's watch sends them; construct patches without
            // changing a sample.
            let mut held = Residences::default();
            let apply = |held: &mut Residences, kind: &str, row: Value, last: bool| {
                let bytes = serde_json::to_vec(&serde_json::json!({
                    "kind": kind, "cursor": "project:1", "final": last, "agents": [row],
                }))
                .unwrap();
                held.apply(Update::Notice(residence::notice_for_tests(&bytes)));
            };
            apply(&mut held, "resync", sample["watch"].clone(), false);
            assert!(held.rows.is_empty(), "a partition must not publish early");
            apply(
                &mut held,
                "changes",
                serde_json::json!({"agentId": id}),
                true,
            );
            assert_project(held.rows[id].project.as_ref(), expected);
            assert_eq!(held.rows[id].seat.as_deref(), seat);
            assert_eq!(held.rows[id].workspace, workspace);
            apply(
                &mut held,
                "changes",
                serde_json::json!({"agentId": id, "project": null}),
                true,
            );
            assert_eq!(held.rows[id].project, None);
            let mut patch = serde_json::json!({"agentId": id});
            if !expected.is_null() {
                patch["project"] = expected.clone();
            }
            apply(&mut held, "changes", patch, true);
            assert_project(held.rows[id].project.as_ref(), expected);
            // A patch to another member must keep the project already held.
            apply(
                &mut held,
                "changes",
                serde_json::json!({"agentId": id, "pendingAskCount": 3}),
                true,
            );
            assert_project(held.rows[id].project.as_ref(), expected);
        }
    }

    /// A project must name its id. One without it is read as no project, so
    /// the details beside it still read.
    #[test]
    fn project_information_requires_the_project_id() {
        assert!(
            serde_json::from_value::<Project>(serde_json::json!({"name": "Missing id"})).is_err()
        );
        let (read, _) =
            crate::wire::details::details(br#"{"result":{"project":{"name":"Missing id"}}}"#)
                .unwrap();
        assert_eq!(read.project, None);
    }

    /// Every case of the tagged `text-references-v4.1` set: the shared rules
    /// find exactly the expected references and mentions in the project as
    /// Prefrontal serves it, and `linked` wraps exactly those, leaving every
    /// other byte alone: a reference as a link to its page, an ask, artifact
    /// or work item id as a link to the id itself, and a mention as the link
    /// the Markdown view draws as a chip.
    #[test]
    fn mentions_follow_the_shared_rules_and_link_only_their_words() {
        let cases: Vec<Value> =
            serde_json::from_str(fixture!("text-references-v4.1/cases.json")).unwrap();
        assert!(cases.len() >= 38, "the tagged set has 38 cases");
        assert_eq!(occipital_refs::RULES_VERSION, 4);
        for case in &cases {
            let name = case["name"].as_str().unwrap();
            let text = case["text"].as_str().unwrap();
            let project: Option<Project> = serde_json::from_value(case["project"].clone()).unwrap();
            let found: Vec<(usize, usize, String, String)> = find(text, project.as_ref())
                .into_iter()
                .map(|r| (r.start, r.end, r.kind.to_string(), r.target))
                .collect();
            let expected: Vec<(usize, usize, String, String)> = case["references"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["start"].as_u64().unwrap() as usize,
                        r["end"].as_u64().unwrap() as usize,
                        r["kind"].as_str().unwrap().to_string(),
                        r["target"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
            assert_eq!(found, expected, "{name}");

            let mut wanted = String::new();
            let mut at = 0;
            for (start, end, kind, target) in &expected {
                // A code span holding only an id reports the id's bytes inside
                // the backticks: the link replaces them too, keeping the code
                // look. Other references replace exactly their range.
                let (mut open, mut close) = (*start, *end);
                if ["ask", "artifact", "work_item"].contains(&kind.as_str()) {
                    assert_eq!(&text[*start..*end], *target, "{name}");
                    let bytes = text.as_bytes();
                    while open > 0 && bytes[open - 1] == b'`' {
                        open -= 1;
                    }
                    while close < bytes.len() && bytes[close] == b'`' {
                        close += 1;
                    }
                    if open == *start || close == *end {
                        open = *start;
                        close = *end;
                    }
                }
                wanted.push_str(&text[at..open]);
                if kind == "mention" {
                    assert_eq!(&text[*start..*end], format!("@{target}"), "{name}");
                    wanted.push_str(&format!(
                        "[@{}](ck-mention:{target} \"ck-mention\")",
                        target.replace('_', "\\_")
                    ));
                } else if ["ask", "artifact", "work_item"].contains(&kind.as_str()) {
                    wanted.push_str(&format!("[{w}]({target})", w = &text[open..close]));
                } else {
                    wanted.push_str(&format!("[{}]({target})", &text[*start..*end]));
                }
                at = close;
            }
            wanted.push_str(&text[at..]);
            assert_eq!(linked(text, project.as_ref()), wanted, "{name}");
        }
    }

    /// Ask, artifact and work item ids link to the id itself, opening what the
    /// id names by the app's link path. An id in a code span keeps its code
    /// look: the link's words hold the backticks.
    #[test]
    fn minted_ids_link_to_what_they_name() {
        assert_eq!(
            linked("Answer ask_1c9bc2164e7a3b05.", None),
            "Answer [ask_1c9bc2164e7a3b05](ask_1c9bc2164e7a3b05)."
        );
        assert_eq!(
            linked("See art_0123456789abcdef.", None),
            "See [art_0123456789abcdef](art_0123456789abcdef)."
        );
        assert_eq!(
            linked("Open `ask_1c9bc2164e7a3b05` or ``wi_43c49510``.", None),
            "Open [`ask_1c9bc2164e7a3b05`](ask_1c9bc2164e7a3b05) \
             or [``wi_43c49510``](wi_43c49510)."
        );
        // A post naming nothing linkable stays as written.
        assert_eq!(
            linked(
                "The northern trail is clear as far as the old overlook.",
                None
            ),
            "The northern trail is clear as far as the old overlook."
        );
    }

    /// A project as Prefrontal serves it reads with members this app
    /// doesn't know.
    #[test]
    fn a_project_reads_with_members_it_does_not_know() {
        let project: Project = serde_json::from_value(serde_json::json!({
            "id": "pj-1",
            "roots": ["/a", "/b"],
            "tracker": {"kind": "linear"},
        }))
        .unwrap();
        assert_eq!(project.repository, None);
        assert_eq!(linked("PR 12", Some(&project)), "PR 12");
    }
}
