//! Whether a project's Fonsos hear about its GitHub repository, as Service
//! Connections says it on `github.coverage {repositories}`: one row for each
//! name asked, in the same order. Pinned by `fixtures/github-coverage-v1`, and
//! by `fixtures/github-coverage-v1.1`:
//! there a repository that several projects have is covered, and a row tells the
//! name that the repository has on GitHub now.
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

/// What one row says of its repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub coverage: Coverage,
    /// The ids of the projects whose Fonsos all hear about it. Empty where one
    /// project alone has it, and where nobody hears.
    pub projects: Vec<String>,
    /// Its name on GitHub now, as `owner/name` in lower case, where that isn't
    /// the name asked any more. A folder's own Git settings keep the old one.
    pub current_name: Option<String>,
}

impl From<Coverage> for Known {
    fn from(coverage: Coverage) -> Self {
        Self {
            coverage,
            ..Self::default()
        }
    }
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
    /// Other accounts can still be connected. Choosing repositories on
    /// one of those accounts cannot restore this account's notices.
    AccountDisconnected {
        account: String,
        cause: Ended,
    },
    /// Another CortexKit account had connected this account first. Choosing
    /// the repository on GitHub changes nothing until it's free there.
    AccountHeldElsewhere {
        account: String,
    },
    /// Watching starts by itself.
    NotWatchedYet,
    /// More than one project has it, and a Service Connections that gives this
    /// reason counts it to none of them. The ids of all of them.
    SeveralProjects(Vec<String>),
    NoProject,
    InvalidName,
    /// A reason newer than this app, or none given.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    AdminLeft,
    AppRemoved,
    Moved,
    Disconnected,
    Unknown,
}

impl Ended {
    fn read(value: Option<&str>) -> Self {
        match value {
            Some("admin_left") => Self::AdminLeft,
            Some("app_removed") => Self::AppRemoved,
            Some("moved") => Self::Moved,
            Some("disconnected") => Self::Disconnected,
            _ => Self::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct Row {
    repository: String,
    covered: Option<bool>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    projects: Vec<String>,
    #[serde(default)]
    current_name: Option<String>,
    // Older answers omit both. A malformed detail must not hide a
    // neighbouring repository or turn into a claim about its owner.
    account: Option<Value>,
    disconnected: Option<Value>,
}

impl Row {
    /// The GitHub account the reason is about, only while it's the one that
    /// has the repository.
    fn owner(&self) -> Option<String> {
        let now = self.current_name.as_deref().filter(|name| !name.is_empty());
        let (owner, _) = now.unwrap_or(&self.repository).split_once('/')?;
        let account = self.account.as_ref()?.as_str()?;
        (!account.is_empty()
            && owner.eq_ignore_ascii_case(account)
            && !account.chars().any(char::is_whitespace))
        .then(|| account.to_owned())
    }

    fn read(self) -> (String, Known) {
        let owner = self.owner();
        let asked = &self.repository;
        let current_name = self
            .current_name
            .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case(asked));
        let projects = match self.covered {
            Some(true) => self.projects.clone(),
            _ => Vec::new(),
        };
        let coverage = match self.covered {
            None => Coverage::Unknown,
            Some(true) => Coverage::Covered,
            Some(false) => Coverage::NotCovered(match self.reason.as_deref() {
                Some("no_github_sign_in") => Reason::NoSignIn,
                Some("repository_not_readable") => Reason::NotReadable,
                Some("repository_not_chosen") => Reason::NotChosen,
                Some("github_account_disconnected") => {
                    owner.map_or(Reason::Other, |account| Reason::AccountDisconnected {
                        account,
                        cause: Ended::read(self.disconnected.as_ref().and_then(Value::as_str)),
                    })
                }
                Some("github_account_held_elsewhere") => owner.map_or(Reason::Other, |account| {
                    Reason::AccountHeldElsewhere { account }
                }),
                Some("not_watched_yet") => Reason::NotWatchedYet,
                Some("several_projects") => Reason::SeveralProjects(self.projects),
                Some("no_project") => Reason::NoProject,
                Some("invalid_name") => Reason::InvalidName,
                _ => Reason::Other,
            }),
        };
        let known = Known {
            coverage,
            projects,
            current_name,
        };
        (self.repository, known)
    }
}

/// The rows of the answer, each with the name exactly as it was asked. None
/// when the question failed or the answer can't be read.
pub fn reply(reply: Result<Vec<u8>, CallError>) -> Option<Vec<(String, Known)>> {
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
            recorded!("github-coverage-v1", $name)
        };
        ($set:literal, $name:literal) => {
            serde_json::from_str::<Value>(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/",
                $set,
                "/",
                $name
            )))
            .unwrap()
        };
    }

    /// Every row of `sample`, whose request the app sends just so.
    fn read(sample: &Value) -> Vec<(String, Known)> {
        let names = asked(sample);
        let body: Value = serde_json::from_slice(&request(&names).2).unwrap();
        assert_eq!(body["method"], sample["request"]["method"]);
        assert_eq!(body["params"], sample["request"]["params"]);
        // The live reply can stand in `{"result": …}`, the samples don't.
        let bare = &sample["reply"]["body"];
        let [read, wrapped] = [bare.clone(), json!({ "result": bare })]
            .map(|body| reply(Ok(serde_json::to_vec(&body).unwrap())).unwrap());
        assert_eq!(read, wrapped);
        read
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
            let coverages = coverages.into_iter().map(Known::from);
            let expected: Vec<_> = asked(&sample).into_iter().zip(coverages).collect();
            assert_eq!(read(&sample), expected);
        }
    }

    #[test]
    fn github_coverage_distinguishes_the_account_from_the_repository() {
        let mut sample = recorded!("github-coverage-v1.3", "account-disconnected.json");
        let ended = |cause| {
            Coverage::NotCovered(Reason::AccountDisconnected {
                account: "example-org".into(),
                cause,
            })
        };
        let rows = read(&sample);
        assert_eq!(rows[0].1.coverage, ended(Ended::AdminLeft));
        assert_eq!(rows[1].1.coverage, Coverage::NotCovered(Reason::NotChosen));
        for (detail, cause) in [
            (json!("app_removed"), Ended::AppRemoved),
            (json!("moved"), Ended::Moved),
            (json!("disconnected"), Ended::Disconnected),
            (json!("later"), Ended::Unknown),
            (json!(1), Ended::Unknown),
        ] {
            sample["reply"]["body"]["repositories"][0]["disconnected"] = detail;
            assert_eq!(read(&sample)[0].1.coverage, ended(cause));
        }
        sample["reply"]["body"]["repositories"][0]
            .as_object_mut()
            .unwrap()
            .remove("disconnected");
        assert_eq!(read(&sample)[0].1.coverage, ended(Ended::Unknown));
        for account in [json!("another-org"), json!(null), json!([])] {
            sample["reply"]["body"]["repositories"][0]["account"] = account;
            let rows = read(&sample);
            assert_eq!(rows[0].1.coverage, Coverage::NotCovered(Reason::Other));
            assert_eq!(rows[1].1.coverage, Coverage::NotCovered(Reason::NotChosen));
        }
    }

    #[test]
    fn github_coverage_names_the_account_that_another_cortexkit_account_holds() {
        let mut sample = recorded!("github-coverage-v1.3", "account-held-elsewhere.json");
        let held = Coverage::NotCovered(Reason::AccountHeldElsewhere {
            account: "example-org".into(),
        });
        assert_eq!(read(&sample)[0].1.coverage, held);
        sample["reply"]["body"]["repositories"][0]["account"] = json!("another-org");
        let other = Coverage::NotCovered(Reason::Other);
        assert_eq!(read(&sample)[0].1.coverage, other);
    }

    #[test]
    fn github_coverage_the_next_version_covers_a_repository_of_two_projects() {
        let sample = recorded!("github-coverage-v1.1", "several-repositories.json");
        let rows = read(&sample);
        let both = Known {
            projects: vec!["project-1".into(), "project-2".into()],
            ..Coverage::Covered.into()
        };
        assert_eq!(rows[2], ("Example-Org/Shared".into(), both));
        // One that a single project has names none.
        assert_eq!(
            rows[0],
            ("example-org/alpha".into(), Coverage::Covered.into())
        );
        assert_eq!(
            rows[1].1,
            Coverage::NotCovered(Reason::NotWatchedYet).into()
        );
    }

    #[test]
    fn github_coverage_a_renamed_repository_tells_its_name_now() {
        let mut sample = recorded!("github-coverage-v1.1", "renamed.json");
        let now = Known {
            current_name: Some("example-org/omega".into()),
            ..Coverage::Covered.into()
        };
        let rows = read(&sample);
        assert_eq!(rows[0], ("example-org/alpha".into(), now.clone()));
        assert_eq!(rows[1].1, Coverage::Covered.into());
        // Whether anybody hears about it is another matter.
        let row = &mut sample["reply"]["body"]["repositories"][0];
        row["covered"] = json!(false);
        row["reason"] = json!("not_watched_yet");
        let unheard = Known {
            coverage: Coverage::NotCovered(Reason::NotWatchedYet),
            ..now
        };
        assert_eq!(read(&sample)[0].1, unheard);
        // GitHub tells no upper from lower case, so that isn't another name.
        let row = &mut sample["reply"]["body"]["repositories"][0];
        row["current_name"] = json!("Example-Org/Alpha");
        assert_eq!(read(&sample)[0].1.current_name, None);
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
        let other = || Known::from(Coverage::NotCovered(Reason::Other));
        assert_eq!(
            reply(Ok(body.into())),
            Some(vec![
                ("example-org/a".into(), other()),
                ("example-org/b".into(), other()),
            ])
        );
    }
}
