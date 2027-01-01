//! Pictures of installing a program some sign-ins need: the dialog's pages
//! over Sign-ins & keys, the line under a sign-in's row, a refused message
//! in a chat, the hire form and Third-Party Harnesses' settings page. How
//! the programs stand comes from the service's recorded replies and, for
//! what they don't hold yet, from samples written by hand
//! (`fixtures/harness-install-made-up`). Nothing here sends.

use alfonso_core::wire::harness_programs::{
    self as wire, Answer, CLAUDE_CODE, Programs, Refusal, Write,
};
use alfonso_core::wire::outbox::{self, NeedsProgram, SendState};

use super::{Dialog, Opened, Opening};
use crate::shown::Shown;
use crate::state::App;

/// A reply about the programs, from the folder it stands in.
macro_rules! reply {
    ($path:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/",
            $path,
            ".reply.json"
        ))
    };
}

pub(crate) const MISSING: &[u8] = reply!("harness-install-made-up/status-not-installed");
pub(crate) const BROKEN: &[u8] = reply!("harness-install-made-up/status-needs-update");
pub(crate) const INSTALLING: &[u8] = reply!("harness-install-made-up/status-installing");
pub(crate) const READY: &[u8] = reply!("harness-install-made-up/status-ready");
pub(crate) const FAILED: &[u8] = reply!("harness-install-made-up/failed-download-failed");
/// Antigravity alone is ready.
#[cfg(test)]
pub(crate) const READY_FOR_GOOGLE: &[u8] =
    reply!("harness-install-made-up/status-antigravity-ready");
/// From a service that doesn't say which sign-ins a program serves.
#[cfg(test)]
pub(crate) const NAMES_NOTHING: &[u8] = reply!("thalamus-harness-install-v1/status-not-installed");
const NOT_STARTED: &[u8] = reply!("thalamus-harness-install-v1/download-before-headers");
const SETTINGS_COPY: &[u8] = reply!("thalamus-harness-install-v1/explicit-known-broken");
const RECORDED: &[u8] = reply!("thalamus-harness-install-v1/status-ready");
const NO_LIST: &[u8] = reply!("thalamus-harness-install-v1/refusal-no-list");
const UPDATE: &[u8] = reply!("thalamus-harness-install-v1/refusal-update-required");
const DAMAGED: &[u8] = reply!("thalamus-harness-install-v1/refusal-install-state-damaged");
const BUSY: &[u8] = reply!("thalamus-harness-install-v1/refusal-busy");
/// As Linux answered where the administrator's password was left out of setup.
const CANNOT_ASK: &[u8] = reply!("harness-install-made-up/refusal-cannot-ask");
const REFUSED_BROKEN: &[u8] = reply!("thalamus-harness-install-v1/refusal-harness-broken");

pub(crate) const SCENES: &[crate::Scene] = &[
    ("harness-install-signed-in", |s| {
        dialog(s, MISSING, after_sign_in(CLAUDE_CODE))
    }),
    ("harness-install-asks", |s| {
        dialog(s, MISSING, beside(CLAUDE_CODE, true))
    }),
    ("harness-install-asks-google", |s| {
        dialog(s, MISSING, beside(wire::ANTIGRAVITY, true))
    }),
    ("harness-install-asks-elsewhere", |s| {
        dialog(s, MISSING, beside(CLAUDE_CODE, false))
    }),
    ("harness-install-asks-broken", |s| {
        dialog(s, BROKEN, beside(CLAUDE_CODE, true))
    }),
    ("harness-install-starting", |s| {
        dialog(s, NOT_STARTED, beside(CLAUDE_CODE, true))
    }),
    ("harness-install-running", |s| {
        dialog(s, INSTALLING, beside(CLAUDE_CODE, true))
    }),
    ("harness-install-ready", |s| {
        dialog(s, READY, beside(CLAUDE_CODE, true))
    }),
    ("harness-install-failed", |s| {
        dialog(s, FAILED, beside(CLAUDE_CODE, true))
    }),
    ("harness-install-proxy", |s| {
        dialog(
            s,
            reply!("thalamus-harness-install-v1.6/failed-proxy-refused"),
            beside(CLAUDE_CODE, true),
        )
    }),
    ("harness-chat-off", |s| {
        chat(
            s,
            reply!("thalamus-harness-switched-off-v1/ready"),
            "claude-code",
            None,
            true,
        )
    }),
    ("harness-install-no-list", |s| refused(s, NO_LIST)),
    ("harness-install-update-first", |s| refused(s, UPDATE)),
    ("harness-install-damaged", |s| refused(s, DAMAGED)),
    ("harness-install-cannot-ask", |s| {
        refused(s, CANNOT_ASK);
        crate::dialog::setup::scenes::service_setup_required(s);
    }),
    ("harness-install-settings-copy", |s| {
        refused(s, REFUSED_BROKEN)
    }),
    ("harness-remove", |s| {
        crate::panes::settings::programs::scene(s);
        programs(s, READY);
        place(s, remove());
    }),
    ("harness-remove-waiting", |s| {
        crate::panes::settings::programs::scene(s);
        programs(s, READY);
        let mut opened = remove();
        opened.removing = opened.page(s);
        s.data
            .harness_programs
            .programs
            .begin(Write::Remove, CLAUDE_CODE);
        place(s, opened);
    }),
    ("harness-remove-busy", |s| {
        crate::panes::settings::programs::scene(s);
        programs(s, READY);
        refuse(s, Write::Remove, BUSY);
        place(s, remove());
    }),
    ("harness-row-missing", |s| row(s, MISSING)),
    ("harness-row-running", |s| row(s, INSTALLING)),
    ("harness-row-failed", |s| row(s, FAILED)),
    ("harness-row-broken", |s| row(s, BROKEN)),
    ("harness-row-ready", |s| row(s, READY)),
    ("harness-chat-missing", |s| {
        chat(s, MISSING, "claude-code", None, false)
    }),
    ("harness-chat-broken", |s| {
        chat(s, BROKEN, "claude-code", None, true)
    }),
    ("harness-chat-running", |s| {
        chat(s, INSTALLING, "claude-code", None, false)
    }),
    ("harness-chat-ready", |s| {
        chat(s, READY, "claude-code", None, false)
    }),
    ("harness-chat-by-hand", |s| {
        chat(s, MISSING, "opencode2", None, false)
    }),
    ("harness-chat-elsewhere", |s| {
        chat(s, MISSING, "claude-code", Some("Studio"), false)
    }),
    ("harness-hire-missing", |s| hire(s, MISSING)),
    ("harness-hire-running", |s| hire(s, INSTALLING)),
    ("harness-hire-by-hand", |s| {
        crate::dialog::hire::scenes::on_harness(s, "opencode2");
        programs(s, MISSING);
    }),
    ("harness-settings", |s| {
        crate::panes::settings::programs::scene(s);
        programs(s, RECORDED);
    }),
    ("harness-settings-missing", |s| {
        crate::panes::settings::programs::scene(s);
        programs(s, MISSING);
    }),
    ("harness-settings-copy", |s| {
        crate::panes::settings::programs::scene(s);
        programs(s, SETTINGS_COPY);
    }),
];

/// The programs as the reply `body` says they stand.
pub(crate) fn programs(s: &mut App, body: &[u8]) {
    let rows = wire::status(body).expect("the sample reply reads");
    s.data.harness_programs.programs = Programs::shown(rows);
}

/// The programs of the reply `body`, as a test plays one back.
#[cfg(test)]
pub(crate) fn rows(body: &[u8]) -> Vec<wire::Program> {
    wire::status(body).expect("the sample reply reads")
}

fn after_sign_in(harness: &str) -> Opened {
    Opened {
        opening: Opening {
            signed_in: true,
            fresh: true,
        },
        signed_in: Some(super::rules::signed_in(Some("ada@example.com"))),
        ..beside(harness, true)
    }
}

fn beside(harness: &str, signed_in: bool) -> Opened {
    Opened {
        harness: harness.into(),
        write: Write::Install,
        opening: Opening {
            signed_in,
            fresh: false,
        },
        removing: None,
        signed_in: None,
        return_focus: None,
    }
}

fn remove() -> Opened {
    Opened {
        write: Write::Remove,
        ..beside(CLAUDE_CODE, false)
    }
}

fn place(s: &mut App, opened: Opened) {
    s.windows.scene_mut().gate.look_only();
    s.open_dialog(
        s.windows.first_id(),
        Dialog::HarnessProgram(Box::new(opened)),
    );
}

fn dialog(s: &mut App, body: &[u8], opened: Opened) {
    row(s, body);
    place(s, opened);
}

/// The answer the recorded refusal `body` gives to a press that sent
/// `write`.
fn refuse(s: &mut App, write: Write, body: &[u8]) {
    let refusal: serde_json::Value = serde_json::from_slice(body).expect("the refusal reads");
    let of = |member: &str| refusal[member].as_str().unwrap_or_default();
    let programs = &mut Shown::quiet(&mut s.data.harness_programs).programs;
    assert!(programs.begin(write, CLAUDE_CODE));
    programs.answered(
        CLAUDE_CODE,
        Answer::Refused(Refusal::of(
            of("code"),
            of("message"),
            refusal.get("detail"),
        )),
    );
}

fn refused(s: &mut App, body: &[u8]) {
    row(s, MISSING);
    refuse(s, Write::Install, body);
    place(s, beside(CLAUDE_CODE, true));
}

/// Sign-ins & keys with a Claude account, a Google one and a key of
/// OpenCode's.
fn row(s: &mut App, body: &[u8]) {
    crate::panes::sign_ins::scenes::programs(s);
    programs(s, body);
}

/// A message the runner refused over the program its chat, `harness`, runs
/// in, once the programs were looked at again. `computer` names the paired
/// computer the chat runs on.
fn chat(s: &mut App, body: &[u8], harness: &str, computer: Option<&str>, broken: bool) {
    let Some(agent) = crate::chat::scenes::show(s) else {
        return;
    };
    programs(s, body);
    let mut sent = outbox::new_sent(
        &agent,
        &(harness.into(), "sample-program".into()),
        "Did the printer script keep the old slips beside the new ones?".into(),
        Vec::new(),
        s.model.now,
        false,
        None,
    );
    sent.id = "scene-program".into();
    sent.state = SendState::NeedsProgram(NeedsProgram {
        switched_off: false,
        broken,
        reason: broken.then(|| "Claude Code 2.1.9 stalls before the first reply.".into()),
    });
    if let Some(name) = computer {
        sent.computer = Some("scene-studio".into());
        crate::source::harness_programs::scene_computer(s, name);
    }
    crate::source::harness_programs::scene_checked(s, &sent.id);
    s.data.outbox.sent.push(sent);
}

fn hire(s: &mut App, body: &[u8]) {
    crate::dialog::hire::scenes::on_harness(s, CLAUDE_CODE);
    programs(s, body);
}
