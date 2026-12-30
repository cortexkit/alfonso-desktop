use super::*;
use crate::wire::harness_programs::{Answer, Refusal, status};

/// A sample reply, by its set and its name.
macro_rules! reply {
    ($path:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $path,
            ".reply.json"
        ))
        .as_slice()
    };
}

const MISSING: &[u8] = reply!("harness-install-made-up/status-not-installed");
const BROKEN: &[u8] = reply!("harness-install-made-up/status-needs-update");
const INSTALLING: &[u8] = reply!("harness-install-made-up/status-installing");
const READY: &[u8] = reply!("harness-install-made-up/status-ready");
const FAILED: &[u8] = reply!("harness-install-made-up/failed-download-failed");
const UNSAID: &[u8] = reply!("thalamus-harness-install-v1/status-not-installed");
const RECORDED_READY: &[u8] = reply!("thalamus-harness-install-v1/status-ready");
const SETTINGS_BROKEN: &[u8] = reply!("thalamus-harness-install-v1/explicit-known-broken");

const SIGNED_IN: Opening = Opening {
    signed_in: true,
    fresh: false,
};
const ELSEWHERE: Opening = Opening {
    signed_in: false,
    fresh: false,
};

fn programs(body: &[u8]) -> Programs {
    Programs::shown(status(body).unwrap())
}

/// The programs after `write` on Claude Code came to `answer`.
fn after(body: &[u8], write: Write, answer: Answer) -> Programs {
    let mut programs = programs(body);
    assert!(programs.begin(write, CLAUDE_CODE));
    programs.answered(CLAUDE_CODE, answer);
    programs
}

fn page(body: &[u8]) -> Page {
    install_page(CLAUDE_CODE, &programs(body), SIGNED_IN).unwrap()
}

fn labels(page: &Page) -> Vec<&str> {
    page.buttons.iter().map(|button| button.label).collect()
}

#[test]
fn a_ready_program_that_is_off_cannot_run_a_chat_or_be_repaired_by_installing() {
    let body = reply!("thalamus-harness-switched-off-v1/ready");
    let mut held = programs(body);
    let row = held.row(CLAUDE_CODE).unwrap();
    assert_eq!(row.state, State::Ready);
    assert!(!row.ready());
    assert!(!held.begin(Write::Install, CLAUDE_CODE));
    assert_eq!(labels(&page(body)), [CLOSE, OPEN_SETTINGS]);
    let hire = hire_line(&held, "claude-code").unwrap();
    assert_eq!(hire.line.words, "Claude Code is switched off.");
    assert!(matches!(hire.line.button, Some((_, Opens::Settings))));
    let needs = NeedsProgram {
        switched_off: true,
        broken: true,
        reason: None,
    };
    let say = |programs: &Programs, checked| {
        in_chat("claude-code", &needs, programs, checked, At::Here)
            .unwrap()
            .act
            .unwrap()
            .1
    };
    assert_eq!(say(&held, true), ChatAct::Settings);
    let enabled = programs(READY);
    assert_eq!(say(&enabled, false), ChatAct::Settings);
    assert_eq!(say(&enabled, true), ChatAct::SendAgain);
    let remote = in_chat(
        "claude-code",
        &needs,
        &enabled,
        true,
        At::Computer(Some("Studio")),
    )
    .unwrap();
    assert!(remote.words.contains("switched off on Studio") && remote.act.is_none());
}

#[test]
fn a_download_names_its_connection_failure_without_the_proxy_address() {
    for (body, words) in [
        (
            reply!("thalamus-harness-install-v1.6/failed-proxy-refused"),
            "proxy refused",
        ),
        (
            reply!("thalamus-harness-install-v1.6/failed-proxy-unreachable"),
            "proxy didn’t answer",
        ),
        (
            reply!("thalamus-harness-install-v1.6/failed-proxy-wants-sign-in"),
            "proxy requires",
        ),
        (
            reply!("thalamus-harness-install-v1.6/failed-tls-expired"),
            "clock",
        ),
        (
            reply!("thalamus-harness-install-v1.6/failed-tls-untrusted"),
            "trust",
        ),
        (
            reply!("thalamus-harness-install-v1.6/failed-tls-wrong-host"),
            "different address",
        ),
    ] {
        let failed = page(body);
        assert!(failed.lines[0].contains(words), "{:?}", failed.lines);
        assert!(failed.quiet.is_none());
        assert_eq!(labels(&failed), [CLOSE, TRY_AGAIN]);
    }
}

#[test]
fn the_question_names_the_sign_in_the_size_and_the_terms() {
    let page = page(MISSING);
    assert_eq!(page.title, "Install Claude Code?");
    assert_eq!(
        page.lines,
        [
            "Your Claude subscription works only through Claude Code, Anthropic’s own program. \
             It isn’t on this computer yet.",
            "CortexKit downloads a version it has tested, 231 MB, and keeps it for itself.",
        ]
    );
    assert_eq!(page.terms.unwrap().0, "Anthropic’s terms");
    assert_eq!(labels(&page), ["Not now", "Install"]);
    assert!(!page.return_presses);

    let google = install_page(ANTIGRAVITY, &programs(MISSING), SIGNED_IN).unwrap();
    assert_eq!(google.title, "Install Antigravity?");
    assert!(google.lines[0].starts_with(
        "Your Google sign-in works only through Antigravity, Google’s own agent program."
    ));
    let opencode = install_page(OPENCODE, &programs(MISSING), SIGNED_IN).unwrap();
    assert!(
        opencode.lines[0].starts_with("Some chats run only in OpenCode 2."),
        "{:?}",
        opencode.lines
    );
}

#[test]
fn without_a_size_the_sentence_leaves_it_out_and_nobody_is_told_of_a_sign_in() {
    let page = install_page(CLAUDE_CODE, &programs(UNSAID), ELSEWHERE).unwrap();
    assert!(page.lines[0].starts_with("A Claude subscription works only through"));
    assert_eq!(
        page.lines[1],
        "CortexKit downloads a version it has tested and keeps it for itself."
    );
}

#[test]
fn a_copy_that_doesnt_work_is_named_with_its_reason() {
    let page = page(BROKEN);
    assert_eq!(page.title, "Install a Claude Code that works?");
    assert_eq!(
        page.lines,
        [
            "Your Claude Code 2.1.9 doesn’t work with CortexKit: Stalls before the first reply.",
            "CortexKit downloads a version it has tested, 231 MB, and keeps it for itself. Yours \
             stays as it is.",
        ]
    );
}

#[test]
fn an_installation_says_how_far_it_is() {
    let running = page(INSTALLING);
    assert_eq!(running.title, "Installing Claude Code…");
    assert_eq!(running.lines, ["84 of 231 MB"]);
    assert_eq!(
        running.quiet.as_deref(),
        Some("It goes on when you close this.")
    );
    assert_eq!(labels(&running), ["Close"]);
    let far = |received: u64, total: Option<u64>| {
        let mut row = status(INSTALLING).unwrap().remove(0);
        row.received_bytes = Some(received);
        row.total_bytes = total;
        progress(&row)
    };
    assert_eq!(far(0, None), ("Starting…".into(), Some(0.)));
    assert_eq!(far(0, Some(9_000_000)), ("Starting…".into(), Some(0.)));
    assert_eq!(far(84_900_000, None), ("84 MB".into(), None));
    assert_eq!(far(230_600_000, Some(230_500_001)).0, "Checking…");
    assert_eq!(far(2, Some(4)).0, "0 of 1 MB");
    assert_eq!(
        page(reply!(
            "thalamus-harness-install-v1/download-before-headers"
        ))
        .lines,
        ["Starting…"]
    );

    // From the press until the service's answer it starts, too.
    let mut pressed = programs(MISSING);
    assert!(pressed.begin(Write::Install, CLAUDE_CODE));
    let starting = install_page(CLAUDE_CODE, &pressed, SIGNED_IN).unwrap();
    assert_eq!(starting.lines, ["Starting…"]);
}

#[test]
fn a_ready_program_says_what_is_possible_now() {
    let ready = page(READY);
    assert_eq!(ready.title, "Claude Code is ready");
    assert_eq!(ready.lines, ["Your Claude models can be used now."]);
    assert_eq!(labels(&ready), ["Done"]);
    assert!(ready.return_presses);
    let from_chat = install_page(CLAUDE_CODE, &programs(READY), ELSEWHERE).unwrap();
    assert_eq!(from_chat.lines, ["Chats can run in it now."]);
}

#[test]
fn every_failure_has_a_sentence_of_its_own_over_the_served_reason() {
    let mut said = std::collections::BTreeSet::new();
    for (body, starts, reason, other) in [
        (
            FAILED,
            "The download didn’t finish.",
            "artifact request returned",
            TRY_AGAIN,
        ),
        (
            reply!("harness-install-made-up/failed-checksum-mismatch"),
            "What arrived isn’t the version",
            "downloaded artifact",
            TRY_AGAIN,
        ),
        (
            reply!("harness-install-made-up/failed-disk-full"),
            "This computer’s disk is full.",
            "write failed",
            TRY_AGAIN,
        ),
        (
            reply!("harness-install-made-up/failed-doesnt-start"),
            "It was downloaded, but it doesn’t start",
            "--version exited",
            TRY_AGAIN,
        ),
        (
            reply!("harness-install-made-up/failed-unsafe-path"),
            "CortexKit can’t read its record",
            "/fixture/harnesses",
            CHECK_CORTEXKIT,
        ),
        (
            reply!("harness-install-made-up/failed-internal"),
            "Something went wrong on this computer.",
            "the install task",
            TRY_AGAIN,
        ),
    ] {
        let page = page(body);
        assert_eq!(page.title, "Claude Code couldn’t be installed");
        assert!(page.lines[0].starts_with(starts), "{:?}", page.lines);
        assert!(page.quiet.as_deref().unwrap().starts_with(reason));
        assert_eq!(labels(&page), [CLOSE, other]);
        said.insert(page.lines[0].clone());
    }
    assert_eq!(said.len(), 6);
    // A code newer than the app, or none, reads like an internal fault.
    for body in [
        reply!("harness-install-made-up/failed-a-newer-code"),
        reply!("thalamus-harness-install-v1/download-failed"),
        reply!("thalamus-harness-install-v1/download-failed-before-transfer"),
    ] {
        assert!(page(body).lines[0].starts_with("Something went wrong"));
    }
    // At the end of a sign-in the question comes before an old failure.
    let fresh = Opening {
        signed_in: true,
        fresh: true,
    };
    assert_eq!(
        install_page(CLAUDE_CODE, &programs(FAILED), fresh)
            .unwrap()
            .title,
        "Install Claude Code?"
    );
}

#[test]
fn an_unusable_pi_and_a_slow_program_have_their_own_reasons() {
    for (body, words) in [
        (
            reply!("thalamus-harness-install-v1.6/pi-needs-newer-node"),
            "Node.js 99",
        ),
        (
            reply!("thalamus-harness-install-v1.6/pi-changed-while-copied"),
            "while CortexKit copied it",
        ),
    ] {
        let held = programs(body);
        let pi = rows(&held)
            .into_iter()
            .find(|row| row.harness == PI)
            .unwrap();
        assert!(pi.facts.contains(words));
        let failed = install_page(PI, &held, ELSEWHERE).unwrap();
        assert!(failed.lines[0].contains(words));
        assert_eq!(
            labels(&failed).contains(&TRY_AGAIN),
            held.row(PI).unwrap().can_install()
        );
    }
    let failed = page(reply!("thalamus-harness-install-v1.6/failed-took-too-long"));
    assert!(failed.lines[0].contains("didn’t answer in time"));
    assert!(failed.quiet.is_none());
}

#[test]
fn every_refusal_says_what_helps() {
    let refused = |body: &[u8]| {
        let sent: serde_json::Value = serde_json::from_slice(body).unwrap();
        let refusal = Refusal::of(
            sent["code"].as_str().unwrap(),
            sent["message"].as_str().unwrap(),
            sent.get("detail"),
        );
        let programs = after(MISSING, Write::Install, Answer::Refused(refusal));
        install_page(CLAUDE_CODE, &programs, SIGNED_IN).unwrap()
    };
    let list = "CortexKit doesn’t have its list of tested versions yet. Check the internet \
                connection, then try again.";
    let record = "CortexKit can’t read its record of installed programs.";
    let asked = refused(reply!(
        "thalamus-harness-install-v1.6/refusal-already-asking"
    ));
    assert_eq!(labels(&asked), [CLOSE]);
    assert!(asked.lines[0].contains("already open"));
    for body in [
        reply!("thalamus-harness-install-v1.6/refusal-clock-wrong"),
        reply!("thalamus-harness-install-v1.6/refusal-list-expired"),
    ] {
        let sample: serde_json::Value = serde_json::from_slice(body).unwrap();
        assert_eq!(refused(body).quiet.as_deref(), sample["message"].as_str());
    }
    for (body, line, buttons) in [
        (
            reply!("thalamus-harness-install-v1/refusal-no-list"),
            list,
            vec![CLOSE, TRY_AGAIN],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-not-listed"),
            list,
            vec![CLOSE, TRY_AGAIN],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-busy"),
            "Claude Code is in use right now. Try again in a moment.",
            vec![CLOSE, TRY_AGAIN],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-update-required"),
            "This needs a newer CortexKit.",
            vec![CLOSE, OPEN_UPDATES],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-unsupported-platform"),
            "There is no Claude Code for this kind of computer.",
            vec![CLOSE],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-harness-broken"),
            "The Claude Code named in the settings doesn’t work with CortexKit: Stalls before \
             the first reply.",
            vec![CLOSE, OPEN_SETTINGS],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-list-damaged"),
            record,
            vec![CLOSE, CHECK_CORTEXKIT],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-install-state-damaged"),
            record,
            vec![CLOSE, CHECK_CORTEXKIT],
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-unsafe-path"),
            record,
            vec![CLOSE, CHECK_CORTEXKIT],
        ),
    ] {
        let page = refused(body);
        assert_eq!(page.title, "Claude Code couldn’t be installed");
        assert_eq!(page.lines, [line]);
        assert_eq!(labels(&page), buttons);
        assert_eq!(page.quiet, None);
    }
    // Any other: the title says it once, over the service's own words.
    for (body, quiet) in [
        (
            reply!("thalamus-harness-install-v1/refusal-unsupported-harness"),
            "this harness does not support a private install",
        ),
        (
            reply!("thalamus-harness-install-v1/refusal-invalid-params"),
            "unknown harness \"unknown\"",
        ),
    ] {
        let page = refused(body);
        assert!(page.lines.is_empty());
        assert_eq!(page.quiet.as_deref(), Some(quiet));
        assert_eq!(labels(&page), [CLOSE, TRY_AGAIN]);
    }
}

#[test]
fn a_press_that_came_to_nothing_says_so() {
    let page = |answer| {
        install_page(
            CLAUDE_CODE,
            &after(MISSING, Write::Install, answer),
            SIGNED_IN,
        )
        .unwrap()
    };
    let unsent = page(Answer::NotSent(
        "Third-Party Harnesses can’t be reached.".into(),
    ));
    assert_eq!(unsent.lines, ["Third-Party Harnesses can’t be reached."]);
    // While the read after a lost answer is out, it still starts.
    assert_eq!(page(Answer::Lost).lines, ["Starting…"]);
}

#[test]
fn a_sign_in_says_which_program_it_needs() {
    let line = |body, id| sign_in_line(&programs(body), id);
    let says = |body, words: &str, button: Option<(&str, Opens)>| {
        let line = line(body, "oauth:anthropic:work").unwrap();
        assert_eq!(line.words, words);
        assert_eq!(
            line.button,
            button.map(|(label, opens)| (label.to_owned(), opens))
        );
    };
    let install = Some((INSTALL_MORE, Opens::Install));
    says(
        MISSING,
        "Needs Claude Code, which isn’t on this computer.",
        install,
    );
    says(INSTALLING, "Installing Claude Code, 84 of 231 MB", None);
    says(
        FAILED,
        "Claude Code couldn’t be installed.",
        Some((TRY_AGAIN_MORE, Opens::Install)),
    );
    says(
        BROKEN,
        "Needs Claude Code, and the one on this computer doesn’t work with CortexKit.",
        install,
    );
    assert_eq!(line(READY, "oauth:anthropic"), None);
    assert_eq!(line(MISSING, "apikey:openai"), None);
    assert_eq!(
        line(UNSAID, "oauth:anthropic"),
        None,
        "nothing says who needs it"
    );
    // CortexKit can't install OpenCode 2 yet, so nothing offers to.
    let opencode = line(MISSING, "apikey:opencode-zen").unwrap();
    assert_eq!(
        opencode.words,
        "Needs OpenCode 2, which isn’t on this computer."
    );
    assert_eq!(opencode.button, None);
}

#[test]
fn the_end_of_a_sign_in_asks_only_for_what_can_be_installed() {
    let asks = |body, id| asked_after_sign_in(&programs(body), id).map(str::to_owned);
    assert_eq!(
        asks(MISSING, "oauth:anthropic").as_deref(),
        Some(CLAUDE_CODE)
    );
    assert_eq!(
        asks(FAILED, "oauth:anthropic").as_deref(),
        Some(CLAUDE_CODE)
    );
    assert_eq!(
        asks(INSTALLING, "oauth:anthropic").as_deref(),
        Some(CLAUDE_CODE)
    );
    assert_eq!(asks(READY, "oauth:anthropic"), None);
    assert_eq!(asks(MISSING, "apikey:opencode-zen"), None);
    assert_eq!(asks(MISSING, "apikey:openai"), None);
    assert_eq!(asks(UNSAID, "oauth:anthropic"), None);
    assert_eq!(
        signed_in(Some("ada@example.com")),
        "Signed in as ada@example.com."
    );
    assert_eq!(signed_in(None), "Signed in.");
}

#[test]
fn a_refused_message_says_what_its_chat_waits_for() {
    let missing = NeedsProgram {
        switched_off: false,
        broken: false,
        reason: Some("Claude Code isn't installed on this computer.".into()),
    };
    let broken = NeedsProgram {
        switched_off: false,
        broken: true,
        reason: Some("It stalls before the first reply.".into()),
    };
    let here = |body, chat, needs: &NeedsProgram, checked| {
        in_chat(chat, needs, &programs(body), checked, At::Here).unwrap()
    };
    let act = |line: &InChat| line.act.as_ref().map(|(label, act)| (label.clone(), *act));
    let line = here(MISSING, "claude-code", &missing, true);
    assert_eq!(
        line.words,
        "Claude Code isn’t on this computer, so this chat can’t go on."
    );
    assert_eq!(line.reason, None);
    let install = Some(("Install Claude Code…".to_owned(), ChatAct::Install));
    assert_eq!(act(&line), install);

    let line = here(BROKEN, "claude-code", &broken, true);
    assert_eq!(
        line.words,
        "Claude Code on this computer doesn’t work with CortexKit."
    );
    assert_eq!(line.reason, broken.reason);
    assert_eq!(act(&line), install);

    let line = here(INSTALLING, "claude-code", &missing, true);
    assert_eq!(line.words, "Installing Claude Code, 84 of 231 MB");
    assert_eq!(act(&line), None);
    assert!(line.calm);

    let line = here(FAILED, "claude-code", &missing, true);
    assert_eq!(act(&line), Some((TRY_AGAIN_MORE.into(), ChatAct::Install)));

    let line = here(READY, "claude-code", &missing, true);
    assert_eq!(line.words, "Claude Code is ready.");
    assert_eq!(act(&line), Some(("Send again".into(), ChatAct::SendAgain)));
    // What was read before the refusal can't say that all is well.
    let line = here(READY, "claude-code", &missing, false);
    assert_eq!(act(&line), install);

    let line = here(SETTINGS_BROKEN, "claude-code", &broken, true);
    assert_eq!(act(&line), Some((OPEN_SETTINGS.into(), ChatAct::Settings)));

    let line = here(MISSING, "opencode2", &missing, true);
    assert_eq!(
        line.words,
        "OpenCode 2 isn’t on this computer, so this chat can’t go on. CortexKit can’t install it in this version yet."
    );
    assert_eq!(act(&line), None);

    let there = in_chat(
        "claude-code",
        &missing,
        &programs(READY),
        true,
        At::Computer(Some("Studio")),
    )
    .unwrap();
    assert_eq!(
        there.words,
        "Claude Code isn’t on Studio. Install it there in Alfonso, or in a terminal there: ck harness install claude-code"
    );
    let pi = in_chat(
        "pi",
        &missing,
        &programs(READY),
        true,
        At::Computer(Some("Studio")),
    )
    .unwrap();
    assert_eq!(
        pi.words,
        "Pi isn’t on Studio. Install Pi there, then run in a terminal there: ck harness install pi"
    );
    assert_eq!(there.act, None);
    assert_eq!(
        in_chat("broca", &missing, &programs(READY), true, At::Here),
        None
    );
    // Nothing read yet: the button's dialog finds out.
    let line = in_chat(
        "claude-code",
        &missing,
        &Programs::default(),
        true,
        At::Here,
    )
    .unwrap();
    assert_eq!(act(&line), install);
}

#[test]
fn a_hire_waits_for_its_program() {
    let says = |body, chat| hire_line(&programs(body), chat);
    let missing = says(MISSING, "claude-code").unwrap();
    assert_eq!(
        missing.line.words,
        "Runs in Claude Code, which isn’t on this computer."
    );
    assert_eq!(missing.line.button.unwrap().0, INSTALL_MORE);
    assert_eq!(
        missing.foot,
        "Claude Code isn’t ready on this computer yet."
    );
    assert_eq!(
        says(MISSING, "opencode2").unwrap().line.words,
        "Runs in OpenCode 2, which isn’t on this computer. CortexKit can’t install it in this version yet."
    );
    assert_eq!(says(MISSING, "opencode2").unwrap().line.button, None);
    assert_eq!(says(READY, "claude-code"), None);
    assert_eq!(
        says(MISSING, "broca"),
        None,
        "Model Runner needs no program"
    );
    assert_eq!(says(UNSAID, "claude-code"), None);
}

/// Once a row says that CortexKit can install OpenCode 2, each place offers
/// it instead of sending the person to install it.
#[test]
fn a_row_that_can_be_installed_is_offered_everywhere() {
    let programs = programs(reply!("harness-install-made-up/status-opencode-missing"));
    let hire = hire_line(&programs, "opencode2").unwrap().line;
    assert_eq!(
        hire.words,
        "Runs in OpenCode 2, which isn’t on this computer."
    );
    assert_eq!(hire.button, Some((INSTALL_MORE.to_owned(), Opens::Install)));
    let chat = in_chat(
        "opencode2",
        &NeedsProgram {
            switched_off: false,
            broken: false,
            reason: None,
        },
        &programs,
        true,
        At::Here,
    )
    .unwrap();
    assert_eq!(
        chat.act,
        Some(("Install OpenCode 2…".to_owned(), ChatAct::Install))
    );
    let pi = hire_line(&programs, "pi").unwrap().line;
    assert_eq!(pi.button, None);
}

#[test]
fn the_settings_say_whose_copy_each_program_is() {
    let facts = |body| {
        rows(&programs(body))
            .into_iter()
            .map(|row| {
                let buttons: Vec<String> =
                    row.buttons.into_iter().map(|(label, _)| label).collect();
                (row.name, row.facts, buttons.join(" "))
            })
            .collect::<Vec<_>>()
    };
    let row = |name, facts: &str, buttons: &str| (name, facts.to_owned(), buttons.to_owned());
    assert_eq!(
        facts(RECORDED_READY),
        [
            row(
                "Claude Code",
                "2.1.8 · Not tested yet · CortexKit’s",
                "Remove…"
            ),
            row("Antigravity", "1.5.29 · Tested · Yours", ""),
            row("OpenCode 2", "Not on this computer", ""),
            row("Pi", "Named in the settings", ""),
        ]
    );
    assert_eq!(
        facts(MISSING),
        [
            row("Claude Code", "Not on this computer", "Install…"),
            row("Antigravity", "Not on this computer", "Install…"),
            row("OpenCode 2", "Not on this computer", ""),
            row("Pi", "Not on this computer", ""),
        ]
    );
    assert_eq!(
        facts(BROKEN)[0],
        row(
            "Claude Code",
            "2.1.9 · Doesn’t work: Stalls before the first reply · Yours",
            "Install…"
        )
    );
    assert_eq!(
        facts(SETTINGS_BROKEN)[0],
        row(
            "Claude Code",
            "2.1.9 · Doesn’t work: Stalls before the first reply · Named in the settings",
            ""
        )
    );
    assert_eq!(
        facts(INSTALLING)[0],
        row("Claude Code", "Installing, 84 of 231 MB", "")
    );
    assert_eq!(
        facts(FAILED)[0],
        row("Claude Code", "Couldn’t be installed", "Try again…")
    );
    assert!(
        rows(&Programs::default()).is_empty(),
        "nothing was read yet"
    );
}

#[test]
fn removing_cortexkits_copy_asks_first_and_closes_once_it_is_gone() {
    let asks = remove_page(CLAUDE_CODE, &programs(READY)).unwrap();
    assert_eq!(asks.title, "Remove CortexKit’s Claude Code?");
    assert_eq!(
        asks.lines,
        ["Chats that run in it can’t go on until it’s installed again."]
    );
    assert_eq!(labels(&asks), [CANCEL, REMOVE]);
    assert_eq!(remove_page(CLAUDE_CODE, &programs(MISSING)), None);
    assert_eq!(
        remove_page(ANTIGRAVITY, &programs(RECORDED_READY)),
        None,
        "the person's own copy is theirs"
    );
    let busy = after(
        READY,
        Write::Remove,
        Answer::Refused(Refusal::of("busy", "private install state is in use", None)),
    );
    let page = remove_page(CLAUDE_CODE, &busy).unwrap();
    assert_eq!(
        page.lines,
        ["Claude Code is in use right now. Try again in a moment."]
    );
    assert_eq!(labels(&page), [CLOSE, TRY_AGAIN]);
}

/// A computer that has no way to ask whether it's the person says that in the
/// app's own words, with the shared way to set it up under it. A question that
/// was asked and ended without an answer isn't that.
#[test]
fn a_computer_that_cannot_ask_says_so_instead_of_the_services_words() {
    assert_eq!(
        crate::wire::projects::presence_words(crate::wire::projects::PRESENCE_UNAVAILABLE),
        Some(CANNOT_ASK)
    );
    let refused = |write, reason: Option<&str>| {
        let detail = reason.map(|reason| serde_json::json!({ "reason": reason }));
        let refusal = Refusal::of(
            "operator_presence_unavailable",
            "operator confirmation refused",
            detail.as_ref(),
        );
        let state = if write == Write::Install {
            MISSING
        } else {
            READY
        };
        after(state, write, Answer::Refused(refusal))
    };
    for reason in [
        None,
        Some("no_presence"),
        Some("operator_prompt_setup_required"),
    ] {
        let mut programs = refused(Write::Install, reason);
        let page = install_page(CLAUDE_CODE, &programs, ELSEWHERE).unwrap();
        assert_eq!(page.lines, [CANNOT_ASK], "{reason:?}");
        assert!(page.cannot_ask && page.quiet.is_none());
        assert_eq!(labels(&page), [CLOSE, TRY_AGAIN]);
        // Once the computer can ask, the question stands as before.
        assert!(programs.put_away_cannot_ask() && !programs.put_away_cannot_ask());
        assert!(
            !install_page(CLAUDE_CODE, &programs, ELSEWHERE)
                .unwrap()
                .cannot_ask
        );
    }
    let page = remove_page(CLAUDE_CODE, &refused(Write::Remove, None)).unwrap();
    assert!(page.cannot_ask);
    assert_eq!(page.lines, [CANNOT_ASK]);
    let mut late = refused(Write::Install, Some("timeout"));
    let page = install_page(CLAUDE_CODE, &late, ELSEWHERE).unwrap();
    assert!(!page.cannot_ask && !late.put_away_cannot_ask());
    assert_eq!(
        page.lines,
        ["Verifying it’s you didn’t complete, so nothing was installed."]
    );
}

/// A copy of the person's own that CortexKit doesn't use yet is on this
/// computer, so no place says that it is missing, and the press that takes it
/// into use says so.
#[test]
fn a_persons_own_copy_is_set_up_and_never_called_missing() {
    let found = programs(reply!("thalamus-harness-install-v1.5/pi-found"));
    let page = install_page(PI, &found, ELSEWHERE).unwrap();
    assert_eq!(page.title, "Set up your Pi for CortexKit?");
    assert_eq!(
        page.lines,
        [
            "Pi 1.11.0 is on this computer, and CortexKit doesn’t use it yet.",
            "CortexKit downloads what it adds, 16 MB, and keeps it for itself. Your Pi stays \
             as it is."
        ]
    );
    assert_eq!(labels(&page), [NOT_NOW, SET_UP]);
    let hire = hire_line(&found, "pi").unwrap().line;
    assert_eq!(
        hire.words,
        "Runs in Pi, and yours isn’t set up for CortexKit yet."
    );
    assert_eq!(hire.button, Some((SET_UP_MORE.into(), Opens::Install)));
    let settings = rows(&found);
    let pi = settings.iter().find(|row| row.harness == PI).unwrap();
    assert_eq!(pi.facts, "1.11.0 · Not set up for CortexKit yet · Yours");
    assert_eq!(pi.buttons, [(SET_UP_MORE.to_owned(), Opens::Install)]);

    let runs = programs(reply!("thalamus-harness-install-v1.5/pi-in-progress"));
    let page = install_page(PI, &runs, ELSEWHERE).unwrap();
    assert_eq!(page.title, "Setting up Pi…");
    let ready = programs(reply!("thalamus-harness-install-v1.5/pi-ready"));
    assert_eq!(
        install_page(PI, &ready, ELSEWHERE).unwrap().title,
        "Pi is ready"
    );
    let failed = programs(reply!("thalamus-harness-install-v1.5/pi-failed"));
    assert_eq!(
        install_page(PI, &failed, ELSEWHERE).unwrap().title,
        "Pi couldn’t be set up"
    );
    // A person's OpenCode that is too old stays, and CortexKit brings its own.
    let old = programs(reply!("thalamus-harness-install-v1.5/opencode-1-only"));
    let page = install_page(OPENCODE, &old, ELSEWHERE).unwrap();
    assert_eq!(page.title, "Install OpenCode 2?");
    assert_eq!(
        page.lines,
        [
            "This computer has OpenCode 1, and CortexKit needs OpenCode 2.",
            "CortexKit downloads a version it has tested, 145 MB, and keeps it for itself. Your \
             OpenCode 1 and its chats stay as they are.",
        ]
    );
    assert_eq!(labels(&page), [NOT_NOW, INSTALL]);
}

/// CortexKit installs no Pi, so the form says what the person can do.
#[test]
fn a_pi_that_is_missing_or_too_old_is_the_persons_to_install() {
    let hire = |body: &[u8]| hire_line(&programs(body), "pi").unwrap().line;
    let none = hire(reply!("thalamus-harness-install-v1.5/opencode-own-found"));
    assert_eq!(
        none.words,
        "Runs in Pi, which isn’t on this computer. CortexKit uses the Pi that you install \
         yourself."
    );
    assert_eq!(none.button, None);
    let old = hire(reply!("thalamus-harness-install-v1.5/pi-too-old"));
    assert_eq!(
        old.words,
        "Runs in Pi, and the one on this computer doesn’t work with CortexKit. Update it first."
    );
    assert_eq!(old.button, None);
}

#[test]
fn a_name_that_ends_in_a_number_doesnt_say_it_twice() {
    for (name, version, said) in [
        ("OpenCode 2", "2.5.1", "OpenCode 2.5.1"),
        ("OpenCode 2", "1.9.0", "OpenCode 2 1.9.0"),
        ("OpenCode 2", "20.1", "OpenCode 2 20.1"),
        ("Claude Code", "2.1.358", "Claude Code 2.1.358"),
        ("Pi", "1.11.0", "Pi 1.11.0"),
    ] {
        assert_eq!(with_version(name, version), said);
    }
}
