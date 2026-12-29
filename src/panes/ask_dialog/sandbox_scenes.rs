//! Sample command approvals drawn from a recorded Cingulate reply.

use alfonso_core::panes::ask_dialog::approval::sandbox;
use alfonso_core::wire::consent::{self, Update};
use serde_json::{Value, json};

use super::{Dialog, open, picture_approval_sending};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("sandbox-approval-rest", |s| show(s, Picture::Rest)),
    ("sandbox-approval-checking", |s| show(s, Picture::Checking)),
    ("sandbox-approval-refused", |s| show(s, Picture::Refused)),
    ("sandbox-approval-lookalike", |s| {
        show(s, Picture::Lookalike)
    }),
    ("sandbox-approval-note", |s| show(s, Picture::Note)),
    ("sandbox-approval-not-here", |s| show(s, Picture::NotHere)),
    ("sandbox-approval-long", |s| show(s, Picture::Long)),
    ("sandbox-approval-30-lines", |s| {
        show(s, Picture::ThirtyLines)
    }),
    ("sandbox-always-rest", |s| show(s, Picture::AlwaysRest)),
    ("sandbox-always-worktrees", |s| {
        show(s, Picture::AlwaysWorktrees)
    }),
    ("sandbox-always-ticked", |s| show(s, Picture::AlwaysTicked)),
    ("sandbox-always-checking", |s| {
        show(s, Picture::AlwaysChecking)
    }),
    ("sandbox-always-long", |s| show(s, Picture::AlwaysLong)),
    ("sandbox-always-long-names", |s| {
        show(s, Picture::AlwaysLongNames)
    }),
];

#[derive(Clone, Copy)]
enum Picture {
    Rest,
    Checking,
    Refused,
    Lookalike,
    /// Agent Foundational Toolkit couldn't read every part of the command.
    Note,
    NotHere,
    Long,
    /// A command of more lines than the card has room for.
    ThirtyLines,
    /// The card with its third answer, "Always allow these programs for
    /// this project", for a project without other worktrees.
    AlwaysRest,
    /// The same for a project with other worktrees, their box unticked.
    AlwaysWorktrees,
    AlwaysTicked,
    /// The third answer pressed, waiting on the computer's check.
    AlwaysChecking,
    /// A program's path too long for its line.
    AlwaysLong,
    /// The project's folder and one of its other worktrees too long for
    /// their lines.
    AlwaysLongNames,
}

pub(crate) fn vector(now: i64, lookalike: bool) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../fixtures/sandbox-escape-v1/cases.json"
    ))
    .expect("pinned approval vectors");
    let mut record = vectors["desktop-get"]["reply"]["result"].clone();
    record["createdAtMs"] = json!(now);
    record["expiresAtMs"] = json!(now + 600_000);
    if lookalike {
        record["sandboxEscape"]["command"] = json!(
            "printf '%s\\n' 'Garden\u{200b} inventory'\nprintf '%s\\n' 'https://exаmple.test/orchard'"
        );
    }
    record
}

/// A command that Agent Foundational Toolkit couldn't read in full, with the warning from Approvals.
pub(crate) fn partly_read(now: i64) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../fixtures/sandbox-escape-v1/partly-read.json"
    ))
    .expect("pinned approval vectors");
    let mut record = samples["desktop-get"]["reply"]["result"].clone();
    record["createdAtMs"] = json!(now);
    record["expiresAtMs"] = json!(now + 600_000);
    record
}

/// The same card as [`vector`], for a command of 30 lines.
pub(crate) fn thirty_lines(now: i64) -> Value {
    let mut record = vector(now, false);
    record["sandboxEscape"]["command"] = json!(THIRTY_LINES);
    record
}

const THIRTY_LINES: &str = "\
set -euo pipefail
export ORCHARD_SEASON=autumn
export ORCHARD_REPORTS=/example/orchard/reports
mkdir -p \"$ORCHARD_REPORTS\"

for garden in north south east west; do
  echo \"Counting the $garden garden\"
  orchard count --garden \"$garden\" --season \"$ORCHARD_SEASON\" \\
    --out \"$ORCHARD_REPORTS/$garden.json\"
done

orchard check \"$ORCHARD_REPORTS\" --strict
orchard merge \"$ORCHARD_REPORTS\" --out \"$ORCHARD_REPORTS/all.json\"

if [ -f \"$ORCHARD_REPORTS/missing.txt\" ]; then
  echo \"Some trees were not counted:\"
  cat \"$ORCHARD_REPORTS/missing.txt\"
fi

git -C /example/orchard add reports
git -C /example/orchard commit -m \"Count the $ORCHARD_SEASON trees\"
git -C /example/orchard pull --rebase
git -C /example/orchard push origin main

orchard publish \"$ORCHARD_REPORTS/all.json\" --to garden-club
orchard notify --group helpers --message \"The count is in.\"

rm -rf /example/orchard/reports/drafts
rm -rf /example/orchard/reports/archive
echo \"Done.\"";

/// The same card as [`vector`], served with its third answer from the
/// `always.json` sample: its option and the programs it allows in the
/// project, with the project's other worktrees when `worktrees`.
pub(crate) fn always_vector(now: i64, worktrees: bool) -> Value {
    let always: Value = serde_json::from_str(include_str!(
        "../../../fixtures/sandbox-escape-v1/always.json"
    ))
    .expect("pinned approval vectors");
    let served = &always["get-with-feature"]["reply"]["result"];
    let mut record = vector(now, false);
    record["options"] = served["options"].clone();
    record["sandboxEscape"]["always_programs"] = served["sandboxEscape"]["always_programs"].clone();
    if !worktrees {
        record["sandboxEscape"]["always_programs"]
            .as_object_mut()
            .expect("the program set")
            .remove("worktrees");
    }
    record
}

pub(super) fn install(s: &mut App, record: &Value) -> String {
    let card = consent::card(record).expect("command approval");
    let id = card.id.clone();
    s.data.approvals.apply(Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
    id
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let mut record = match picture {
        Picture::AlwaysRest | Picture::AlwaysLong => always_vector(s.model.now, false),
        Picture::AlwaysWorktrees
        | Picture::AlwaysTicked
        | Picture::AlwaysChecking
        | Picture::AlwaysLongNames => always_vector(s.model.now, true),
        Picture::ThirtyLines => thirty_lines(s.model.now),
        Picture::Note => partly_read(s.model.now),
        _ => vector(s.model.now, matches!(picture, Picture::Lookalike)),
    };
    if matches!(picture, Picture::AlwaysLong) {
        record["sandboxEscape"]["always_programs"]["programs"]
            .as_array_mut()
            .expect("the programs")
            .push(json!(
                "/example/tools/integration-suite/bin/run-integration-suite-with-coverage-and-retries"
            ));
    }
    if matches!(picture, Picture::AlwaysLongNames) {
        let word = "OrchardInventoryReportForTheGardensAndOutbuildings";
        let always = &mut record["sandboxEscape"]["always_programs"];
        always["project_root"] = json!(format!("/example/{}", word.repeat(3)));
        always["worktrees"][1] = json!(format!("/example/{}-autumn", word.repeat(3)));
    }
    if matches!(picture, Picture::Long) {
        let word = "OrchardInventoryReportForTheGardensAndOutbuildings";
        record["subject"]["label"] = json!(word.repeat(4));
        record["sandboxEscape"]["command"] = json!(format!("printf '%s\\n' '{}'", word.repeat(6)));
        record["sandboxEscape"]["cwd"] = json!(format!("/example/{}", word.repeat(4)));
        record["sandboxEscape"]["shell"] = json!(format!("/example/bin/{}", word.repeat(4)));
        record["sandboxEscape"]["reason"] = json!(word.repeat(3));
    }
    install(s, &record);
    if matches!(picture, Picture::Checking) {
        picture_approval_sending(s, s.windows.first_id());
    }
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        match picture {
            Picture::Refused => opened.exchange.failure = Some(sandbox::DID_NOT_CONFIRM.into()),
            Picture::NotHere => opened.sandbox_may_answer = false,
            Picture::AlwaysTicked => opened.sandbox_worktrees = true,
            Picture::AlwaysChecking => {
                // The third answer is the card's second row.
                opened.exchange.start(true);
                opened.approval_sending = opened.approval_round.map(|round| (1, round));
            }
            _ => {}
        }
    }
}
