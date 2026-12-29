//! Reads `ck hub move <computer> --json`: another computer becomes the hub,
//! the one computer through which a person's computers share rooms, moves
//! and memories. The program asks Connected Devices, which asks the person
//! "Verify it's you", and then watches for up to 15 minutes until every
//! computer has followed. It prints one object at its end and nothing before
//! (`ck.hub.move/v1`). The move belongs to CortexKit and goes on without it.
//!
//! What went wrong is a sentence on stderr, so this is the one command of
//! which the app reads that. No process lives here.

use serde_json::Value;

/// What stands before each reason why the hub is still the old one.
const NOT_MOVED: &str = "Not moved: ";
/// The program's sentence when the person said no, or let the check run out.
const DECLINED: &str = "Not moved: the change was declined.";
/// The command the program names when Connected Devices took the request and
/// its answer got lost: the hub may be the new one by then.
const LOOK_FIRST: &str = "ck hub status";
/// The longest reason that is shown. The program's own are one or two short
/// sentences.
const LONGEST: usize = 300;

/// The arguments that make the computer `fingerprint` the hub.
pub fn args(fingerprint: &str) -> Vec<String> {
    ["hub", "move", fingerprint, "--json"]
        .map(str::to_owned)
        .into()
}

/// A computer that was off while the others followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offline {
    pub fingerprint: String,
    /// Its name as the program gives it.
    pub name: Option<String>,
}

/// How a move stood when the program ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// Every computer that is on uses the new hub.
    Done { offline: Vec<Offline> },
    /// The program stopped watching. The move goes on.
    GoesOn { offline: Vec<Offline> },
    /// The person said no, or didn't answer the check. Nothing changed.
    Declined,
    /// The hub is still the old one, with the program's sentence for people.
    Failed { why: Option<String> },
    /// Nobody can say whether the hub changed.
    Unknown,
}

/// What the program came to, from its exit code and all it printed.
pub fn end(exit: Option<i32>, stdout: &[u8], stderr: &[u8]) -> End {
    let said = String::from_utf8_lossy(stderr);
    match (exit, offline(stdout)) {
        (Some(0), Some(offline)) => End::Done { offline },
        (Some(2), Some(offline)) => End::GoesOn { offline },
        (Some(1), _) if said.lines().any(|line| line.trim() == DECLINED) => End::Declined,
        (Some(1), _) if said.contains(LOOK_FIRST) => End::Unknown,
        (Some(1), _) => End::Failed { why: reason(&said) },
        // CortexKit isn't set up or doesn't run, so nothing was asked of it.
        // The texts name files and commands.
        (Some(2 | 3), _) => End::Failed { why: None },
        _ => End::Unknown,
    }
}

/// The computers that the status object says are off; none for anything that
/// isn't one.
fn offline(stdout: &[u8]) -> Option<Vec<Offline>> {
    let status: Value = serde_json::from_slice(stdout).ok()?;
    let computers = status.get("computers")?.as_array()?;
    let text = |row: &Value, key: &str| row.get(key)?.as_str().map(str::to_owned);
    let rows = computers
        .iter()
        .filter(|row| row.get("state").and_then(Value::as_str) == Some("offline"))
        .map(|row| Offline {
            fingerprint: text(row, "fingerprint").unwrap_or_default(),
            name: text(row, "name"),
        });
    Some(rows.collect())
}

/// The program's reason as a sentence. It prints its notices first and the
/// reason last. One that sends the person to a terminal isn't shown.
fn reason(said: &str) -> Option<String> {
    let lines = || said.lines().map(str::trim).filter(|line| !line.is_empty());
    let line = lines()
        .find(|line| line.starts_with(NOT_MOVED))
        .or_else(|| lines().next_back())?;
    let line = line.strip_prefix(NOT_MOVED).unwrap_or(line);
    let commands = line.contains('`') || line.split_whitespace().any(|word| word == "ck");
    let shows = !commands && line.chars().count() <= LONGEST && !line.contains(char::is_control);
    shows.then(|| crate::phrases::capitalized(&line.replace('\'', "\u{2019}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The object as the contract's `ck.hub.status/v1` describes it, with the
    /// computers in `rows` as (name, fingerprint, state).
    fn status(rows: &[(&str, &str, &str)]) -> Vec<u8> {
        let computers: Vec<_> = rows
            .iter()
            .map(|(name, fingerprint, state)| {
                json!({
                    "name": name, "fingerprint": fingerprint, "this_computer": false,
                    "state": state, "hub_id": null, "entorhinal_state": null,
                })
            })
            .collect();
        serde_json::to_vec(&json!({"computers": computers, "new_hub_id": null})).unwrap()
    }

    fn off(name: &str, fingerprint: &str) -> Offline {
        Offline {
            fingerprint: fingerprint.into(),
            name: Some(name.into()),
        }
    }

    #[test]
    fn the_program_gets_the_whole_fingerprint() {
        assert_eq!(args("a1b2"), ["hub", "move", "a1b2", "--json"]);
    }

    #[test]
    fn a_move_that_is_through_names_the_computers_that_were_off() {
        let said = status(&[
            ("Studio", "s", "done"),
            ("Office", "o", "offline"),
            ("Attic", "a", "offline"),
        ]);
        let offline = vec![off("Office", "o"), off("Attic", "a")];
        assert_eq!(
            end(Some(0), &said, b""),
            End::Done {
                offline: offline.clone()
            }
        );
        let stopped = b"Stopped waiting. The move carries on by itself; run `ck hub status` to see its progress.\n";
        assert_eq!(end(Some(2), &said, stopped), End::GoesOn { offline });
        let still = status(&[("Studio", "s", "connecting"), ("Office", "o", "unknown")]);
        assert_eq!(
            end(Some(2), &still, stopped),
            End::GoesOn {
                offline: Vec::new()
            },
            "one that is still connecting doesn't count as off"
        );
    }

    #[test]
    fn a_check_that_was_declined_or_ran_out_is_no_failure() {
        let declined = b"Not moved: the change was declined.\n";
        assert_eq!(end(Some(1), b"", declined), End::Declined);
        let held = b"Could not release the hold on Fonso moves. It expires on its own.\nNot moved: the change was declined.\n";
        assert_eq!(end(Some(1), b"", held), End::Declined);
    }

    #[test]
    fn a_refused_move_gives_the_reason_as_a_sentence() {
        let failed = |said: &str| match end(Some(1), b"", said.as_bytes()) {
            End::Failed { why } => why,
            other => panic!("{said}: {other:?}"),
        };
        assert_eq!(
            failed("Not moved: the target is unavailable. Try again when it reconnects.\n")
                .as_deref(),
            Some("The target is unavailable. Try again when it reconnects.")
        );
        assert_eq!(
            failed("Could not release the hold on Fonso moves. It expires on its own.\nNot moved: Connected Devices isn't ready. Try again shortly.\n").as_deref(),
            Some("Connected Devices isn\u{2019}t ready. Try again shortly.")
        );
        assert_eq!(
            failed("These Fonso moves are still open: Ada, Bo; finish or abort them first")
                .as_deref(),
            Some("These Fonso moves are still open: Ada, Bo; finish or abort them first")
        );
        for without in [
            "",
            "\n",
            "Two computers have this name. Run `ck hub move` with a fingerprint.",
            "Try ck callosum pair first.",
            &"x".repeat(LONGEST + 1),
        ] {
            assert_eq!(failed(without), None, "{without}");
        }
    }

    /// Only a refusal proves that the hub is still the old one.
    #[test]
    fn a_lost_answer_is_never_said_to_have_changed_nothing() {
        let lost = b"Connected Devices did not confirm the hub change. Check `ck hub status` before retrying.\n";
        assert_eq!(end(Some(1), b"", lost), End::Unknown);
        assert_eq!(end(None, b"", b""), End::Unknown);
        assert_eq!(end(Some(4), b"", b""), End::Unknown);
        assert_eq!(
            end(Some(0), b"no object", b""),
            End::Unknown,
            "an answer this app can't read"
        );
    }

    #[test]
    fn without_a_status_object_exit_2_is_no_move_that_goes_on() {
        let nothing = End::Failed { why: None };
        assert_eq!(
            end(Some(2), b"", b"no usable subc connection file found"),
            nothing
        );
        assert_eq!(end(Some(2), br#"{"error":"not_set_up"}"#, b""), nothing);
        assert_eq!(
            end(Some(3), b"", b"CortexKit service at /x did not answer"),
            nothing
        );
    }
}
