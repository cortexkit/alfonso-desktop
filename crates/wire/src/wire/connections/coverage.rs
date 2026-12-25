//! Whether a project's Fonsos hear about its GitHub repository, as Service
//! Connections says it on `github.coverage {repositories}`: one row for each
//! name asked, in the same order. Pinned by
//! `fixtures/github-coverage-v1`.
//! An older Service Connections doesn't know the question, which reads as a
//! failure, and then nothing is said of any repository.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Op, Request, body_refusal, request as wire_request, result_or_bare};

/// The most repositories one question may name.
pub const MOST: usize = 100;

/// Asks about `repositories`, each as `owner/name`: 1 to [`MOST`] of them.
pub fn request(repositories: &[String]) -> Request {
    wire_request(Op::GithubCoverage, &json!({ "repositories": repositories }))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Coverage {
    /// Nobody knows right now. It never means that nobody hears.
    #[default]
    Unknown,
    Covered,
    NotCovered(Reason),
}

/// Why a project's Fonsos don't hear about a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// No GitHub connection can be used.
    NoSignIn,
    /// GitHub refuses the repository to the sign-in.
    NotReadable,
    /// CortexKit's GitHub app would bring its news, but the person hasn't
    /// chosen the repository for it on GitHub.
    NotChosen,
    /// Watching starts by itself.
    NotWatchedYet,
    /// More than one project has it, so it belongs to none. The ids of all
    /// of them.
    SeveralProjects(Vec<String>),
    NoProject,
    InvalidName,
    /// A reason newer than this app, or none given.
    Other,
}

#[derive(Deserialize)]
struct Row {
    repository: String,
    covered: Option<bool>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    projects: Vec<String>,
}

impl Row {
    fn read(self) -> (String, Coverage) {
        let coverage = match self.covered {
            None => Coverage::Unknown,
            Some(true) => Coverage::Covered,
            Some(false) => Coverage::NotCovered(match self.reason.as_deref() {
                Some("no_github_sign_in") => Reason::NoSignIn,
                Some("repository_not_readable") => Reason::NotReadable,
                Some("repository_not_chosen") => Reason::NotChosen,
                Some("not_watched_yet") => Reason::NotWatchedYet,
                Some("several_projects") => Reason::SeveralProjects(self.projects),
                Some("no_project") => Reason::NoProject,
                Some("invalid_name") => Reason::InvalidName,
                _ => Reason::Other,
            }),
        };
        (self.repository, coverage)
    }
}

/// The rows of the answer, each with the name exactly as it was asked. None
/// when the question failed or the answer can't be read.
pub fn reply(reply: Result<Vec<u8>, CallError>) -> Option<Vec<(String, Coverage)>> {
    let mut value = result_or_bare(&reply.ok()?).ok()?;
    if body_refusal(&value).is_some() {
        return None;
    }
    let rows: Vec<Row> =
        serde_json::from_value(value.get_mut("repositories").map(Value::take)?).ok()?;
    Some(rows.into_iter().map(Row::read).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! recorded {
        ($name:literal) => {
            serde_json::from_str::<Value>(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/github-coverage-v1/",
                $name
            )))
            .unwrap()
        };
    }

    fn asked(sample: &Value) -> Vec<String> {
        serde_json::from_value(sample["request"]["params"]["repositories"].clone()).unwrap()
    }

    #[test]
    fn github_coverage_reads_every_recorded_reply() {
        let not = Coverage::NotCovered;
        for (sample, coverages) in [
            (
                recorded!("several-repositories.json"),
                vec![
                    Coverage::Covered,
                    not(Reason::NotWatchedYet),
                    not(Reason::SeveralProjects(vec![
                        "project-1".into(),
                        "project-2".into(),
                    ])),
                    not(Reason::NoProject),
                    not(Reason::InvalidName),
                    Coverage::Covered,
                ],
            ),
            (
                recorded!("no-github-sign-in.json"),
                vec![not(Reason::NoSignIn)],
            ),
            (
                recorded!("repository-not-readable.json"),
                vec![not(Reason::NotReadable)],
            ),
            (
                recorded!("repository-not-chosen.json"),
                vec![Coverage::Covered, not(Reason::NotChosen)],
            ),
            (
                recorded!("unknown.json"),
                vec![Coverage::Covered, Coverage::Unknown],
            ),
        ] {
            let names = asked(&sample);
            let body: Value = serde_json::from_slice(&request(&names).2).unwrap();
            assert_eq!(body["method"], sample["request"]["method"]);
            assert_eq!(body["params"], sample["request"]["params"]);
            let expected: Vec<_> = names.into_iter().zip(coverages).collect();
            // The live reply can stand in `{"result": …}`, the samples don't.
            let bare = &sample["reply"]["body"];
            for reply_body in [bare.clone(), json!({ "result": bare })] {
                let bytes = serde_json::to_vec(&reply_body).unwrap();
                assert_eq!(reply(Ok(bytes)).as_ref(), Some(&expected));
            }
        }
    }

    #[test]
    fn github_coverage_a_refusal_says_nothing_of_any_repository() {
        let refused = recorded!("refused-empty-list.json");
        let body = json!({ "error": refused["reply"]["body"] });
        assert_eq!(reply(Ok(serde_json::to_vec(&body).unwrap())), None);
        for body in ["", "{}", "[]", r#"{"repositories":[{"covered":true}]}"#] {
            assert_eq!(reply(Ok(body.into())), None, "{body}");
        }
    }

    #[test]
    fn github_coverage_a_reason_of_later_is_not_covered_without_one() {
        let body = r#"{"repositories":[
            {"repository":"example-org/a","covered":false,"reason":"on_holiday"},
            {"repository":"example-org/b","covered":false}]}"#;
        let other = || Coverage::NotCovered(Reason::Other);
        assert_eq!(
            reply(Ok(body.into())),
            Some(vec![
                ("example-org/a".into(), other()),
                ("example-org/b".into(), other()),
            ])
        );
    }
}
