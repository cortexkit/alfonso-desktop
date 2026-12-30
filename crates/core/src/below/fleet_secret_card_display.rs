//! Tests of `crate::fleet_secret_card` that need a page: its words, rows or controls.

use crate::computer_labels::Machines;
use crate::fleet_secret_card::samples::card;
use crate::fleet_secret_card::samples::changed;
use crate::fleet_secret_card::samples::record;
use crate::model::Ask;
use crate::panes::ask_dialog::approval;
use crate::panes::ask_dialog::approval::grants;
use crate::panes::ask_dialog::approval::sheet;
use crate::vault_view;
use crate::vault_view::ItemView;
use crate::vault_view::Names;
use crate::vault_view::Route;
use crate::wire::consent::Approvals;
use crate::wire::consent::Card;
use crate::wire::consent::Update;
use serde_json::json;
use std::collections::HashMap;

fn item(ask: &Ask) -> &ItemView {
    let vault = ask.vault.as_ref().expect("a vault card");
    assert_eq!(vault.problem, None);
    let [item] = vault.items.as_slice() else {
        panic!("one request")
    };
    item
}

fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))
        .collect()
}

const STUDY: &str = "Study computer";

struct Known;

impl Names for Known {
    fn agent(&self, id: &str) -> Option<String> {
        match id {
            "agent-A" => Some("Cedar".into()),
            "agent-H" => Some("Hazel".into()),
            _ => None,
        }
    }

    fn computer(&self, _: &str) -> Option<String> {
        None
    }

    fn this_computer(&self) -> Option<String> {
        Some("Reviewing Mac".into())
    }
}

/// The answers of a card the vault filed for a named Fonso, with the app's
/// answers to fleet cards `on` or off: its Decline, and its Allow with them.
fn with_allow(on: bool) -> &'static [&'static str] {
    if on {
        &[
            crate::fleet_secret_card::ALLOW,
            crate::fleet_secret_card::DECLINE,
        ]
    } else {
        &[crate::fleet_secret_card::DECLINE]
    }
}

/// The approval the live model makes of `card`, listed here, or on the
/// paired computer with this fingerprint, which the app may have a name for.
fn model_ask(card: Card, paired: Option<(&str, Option<&str>)>) -> Ask {
    let mut approvals = Approvals::default();
    let paired_names: HashMap<String, String> = paired
        .and_then(|(fingerprint, name)| Some((fingerprint.to_owned(), name?.to_owned())))
        .into_iter()
        .collect();
    match paired {
        Some((fingerprint, _)) => {
            assert!(approvals.apply_there(fingerprint, Update::All(vec![card])))
        }
        None => assert!(approvals.apply(Update::All(vec![card]))),
    }
    let model = crate::live::build(
        &crate::live::Sources {
            fleet: &Default::default(),
            residences: &Default::default(),
            places: &Default::default(),
            steps: &Default::default(),
            stored_steps: &Default::default(),
            boards: &Default::default(),
            asks: &Default::default(),
            approvals: &approvals,
            module_names: &Default::default(),
            details: &Default::default(),
            machines: &Machines::default(),
            this_computer: Some("Reviewing Mac"),
            paired_names: &paired_names,
            holder: &|_| None,
            read_elsewhere: &HashMap::new(),
        },
        0,
    );
    let [ask] = model.asks.as_slice() else {
        panic!("one approval")
    };
    ask.clone()
}

#[test]
fn program_input_approval_names_the_run_in_the_list_and_notice() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-program-input-v1/routes.json"
    ))
    .unwrap();
    let card = card(&vectors["local-desktop"]["get"]["reply"]["result"]);
    for paired in [
        None,
        Some(("11111111111111111111111111111111", Some("Studio"))),
    ] {
        let ask = model_ask(card.clone(), paired);
        let title = "A Fonso wants to run restic with “restic-repo”";
        assert_eq!(ask.q, title);
        let (notice, warning) = crate::notify::ask_words(
            &ask,
            &crate::notify::Why::Asked,
            &crate::model::Model::sample(0),
            Some(&card),
            paired.and_then(|(_, name)| name),
        );
        assert_eq!(notice, title);
        assert_eq!(
            warning,
            "restic gets “restic-repo” itself. CortexKit can’t check what it does with it."
        );
    }
}

/// The line under the buttons names one of them, so both use the same words.
#[test]
fn program_input_approval_says_what_no_answer_does_in_its_buttons_words() {
    let _on = crate::fleet_secret_card::switched_for_tests(true);
    let vectors: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-program-input-v1/routes.json"
    ))
    .unwrap();
    let card = card(&vectors["local-desktop"]["get"]["reply"]["result"]);
    let ask = crate::live::tests_approval(&card);
    let choices = grants::VaultChoices::at(&ask, card.created_at);
    let shown = sheet_of(&card, &ask, &choices, None, None);
    let decline = shown.foot.ordinary.last().unwrap();
    assert!(matches!(decline.effect, sheet::Effect::Decline));
    assert_eq!(decline.label, "Don’t allow");
    assert_eq!(
        shown.foot.no_answer.as_deref(),
        Some("If you don't answer: Don’t allow")
    );
}

#[test]
fn a_fleet_card_names_the_computer_holding_it_then_the_one_that_filed_it() {
    // An API key's card: two rows, on this computer or a paired one,
    // named or not yet.
    for (paired, computer) in [
        (None, "This computer"),
        (Some(("vm-fingerprint", Some("Test VM"))), "Test VM"),
        (Some(("vm-fingerprint", None)), "Another computer"),
    ] {
        let ask = model_ask(card(&record("v4-get.json")), paired);
        assert_eq!(
            item(&ask).rows,
            rows(&[("Computer", computer), ("Issued by", STUDY)]),
            "{paired:?}"
        );
        assert_eq!(ask.q, "A Fonso wants to use a secret");
    }
    // Sudo: the question names the same computer, in lower case only for
    // this one; a paired computer's name stays as it is.
    let program = [
        ("Program", "sudo"),
        ("Command", "apt upgrade"),
        ("Target", "root"),
        ("Folder", "/home/alice"),
    ];
    for (paired, computer, question) in [
        (
            None,
            "This computer",
            "Use the sudo password on this computer?",
        ),
        (
            Some(("vm-fingerprint", Some("Ada's Study Mac"))),
            "Ada's Study Mac",
            "Use the sudo password on Ada's Study Mac?",
        ),
        (
            Some(("vm-fingerprint", None)),
            "Another computer",
            "Use the sudo password on another computer?",
        ),
    ] {
        let ask = model_ask(card(&record("local-v2-get.json")), paired);
        let mut expected = vec![("Computer", computer), ("Issued by", STUDY)];
        expected.extend(program);
        assert_eq!(item(&ask).rows, rows(&expected), "{paired:?}");
        assert_eq!(ask.q, question);
        assert!(
            !format!("{:?}{}", item(&ask).rows, ask.q).contains("Reviewing Mac"),
            "this computer's own name stands in for no route"
        );
    }
    // Ssh keeps its own question, with the same two rows first.
    let ask = model_ask(card(&record("local-v2-ssh-get.json")), None);
    assert_eq!(ask.q, "Log in to alice@127.0.0.1 with the ssh key?");
    assert_eq!(
        item(&ask).rows[..3],
        rows(&[
            ("Computer", "This computer"),
            ("Issued by", STUDY),
            ("Program", "ssh")
        ])[..]
    );
    // A legacy sudo card, the same statement in the local version 1 form
    // with no served computer, still names this computer as before.
    let mut legacy = changed(&record("local-v2-get.json"), |statement| {
        statement["v"] = json!("ck-secret-local-use-statement/v1");
        statement.as_object_mut().unwrap().remove("mode");
    });
    legacy["secretUse"]
        .as_object_mut()
        .unwrap()
        .remove("computer");
    let legacy = card(&legacy);
    assert!(legacy.fleet.is_none(), "a legacy card");
    let legacy = model_ask(legacy, None);
    assert_eq!(legacy.q, "Use the sudo password on Reviewing Mac?");
    assert_eq!(
        item(&legacy).rows[0],
        ("Computer".into(), "Reviewing Mac".into())
    );
    assert!(
        item(&legacy)
            .rows
            .iter()
            .all(|(label, _)| label != "Issued by")
    );
}

/// The app learns what to call the paired computer, or another name for
/// it, while the card is open: the row and the sudo question say so, and
/// the card asks what it asked. The same card on another computer, on this
/// one, or with a changed statement is another request, whatever it is
/// called.
#[test]
fn another_name_for_the_paired_computer_is_no_other_request() {
    use crate::fleet_secret_card::naming::only_renamed;
    for sample in ["v4-get.json", "local-v2-get.json"] {
        let on = |computer, name| model_ask(card(&record(sample)), Some((computer, name)));
        let unnamed = on("vm-fingerprint", None);
        let named = on("vm-fingerprint", Some("Test VM"));
        let again = on("vm-fingerprint", Some("Bench"));
        for (was, now) in [(&unnamed, &named), (&named, &again), (&again, &unnamed)] {
            assert!(
                crate::panes::ask_dialog::asks_differently(was, now),
                "{sample}: the words didn't change"
            );
            assert!(only_renamed(was, now), "{sample}");
        }
        assert!(!only_renamed(&named, &named), "{sample}: nothing changed");
        assert!(
            !only_renamed(&named, &on("other-fingerprint", Some("Bench"))),
            "{sample}: another computer"
        );
        assert!(
            !only_renamed(&named, &model_ask(card(&record(sample)), None)),
            "{sample}: this computer"
        );
        let mut later = again.clone();
        later.vault.as_mut().unwrap().items[0].expires_at += 1;
        assert!(!only_renamed(&named, &later), "{sample}: another deadline");
        let mut answers = again.clone();
        answers.options.pop();
        assert!(!only_renamed(&named, &answers), "{sample}: other answers");
    }
    // The question changed in more than the name.
    let named = |name| {
        model_ask(
            card(&record("local-v2-get.json")),
            Some(("vm-fingerprint", Some(name))),
        )
    };
    let mut other = named("Bench");
    other.q = "Use the ssh key on Bench?".into();
    assert!(!only_renamed(&named("Test VM"), &other));
}

/// A name for a paired computer reaches only fleet cards: an older vault
/// card on the same list reads as it did without one.
#[test]
fn a_paired_computers_name_changes_no_older_vault_card() {
    let mut legacy = changed(&record("local-v2-get.json"), |statement| {
        statement["v"] = json!("ck-secret-local-use-statement/v1");
        statement.as_object_mut().unwrap().remove("mode");
    });
    legacy["secretUse"]
        .as_object_mut()
        .unwrap()
        .remove("computer");
    let on = |name| model_ask(card(&legacy), Some(("vm-fingerprint", name)));
    assert_eq!(on(None), on(Some("Test VM")));
}

/// The issuer takes its short id only beside a name another computer
/// shares, and never beside a name Approvals made up.
#[test]
fn the_issuer_takes_its_short_id_only_beside_a_shared_known_name() {
    let shell = record("v4-get.json");
    for (clash, source, name, shown) in [
        (false, "paired", STUDY, STUDY),
        (true, "paired", STUDY, "Study computer \u{b7} 11111111"),
        (true, "unknown", "Unknown computer", "Unknown computer"),
        (false, "unknown", "Unknown computer", "Unknown computer"),
    ] {
        let mut record = shell.clone();
        let computer = &mut record["secretUse"]["computer"];
        computer["clash"] = json!(clash);
        computer["name_source"] = json!(source);
        computer["name"] = json!(name);
        let ask = model_ask(card(&record), None);
        assert_eq!(item(&ask).rows[1], ("Issued by".into(), shown.into()));
    }
}

/// A card whose statement disagrees with it shows no issuer or computer
/// row: only the notice the reader gives.
#[test]
fn an_unreadable_fleet_card_invents_no_issuer() {
    let mut record = record("v4-get.json");
    record["secretUse"]["computer"]["member_id"] =
        json!("fed-computer:44444444444444444444444444444444");
    record["secretUse"]["computer"]["short_id"] = json!("44444444");
    let ask = model_ask(card(&record), Some(("vm-fingerprint", Some("Test VM"))));
    let vault = ask.vault.as_ref().unwrap();
    assert!(vault.items.is_empty() && vault.problem.is_some());
}

/// The sheet as the window builds it for `card`, with the name the window
/// would give for the card's Alfonso.
fn sheet_of<'a>(
    card: &'a Card,
    ask: &'a Ask,
    choices: &'a grants::VaultChoices,
    name: Option<&str>,
    computer: Option<&'a str>,
) -> sheet::Sheet<'a> {
    sheet::show(
        Some(card),
        ask,
        name,
        sheet::State {
            now: card.created_at,
            clock: Default::default(),
            folds: &sheet::Folds::default(),
            vault: choices,
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: true,
            notice: None,
            computer,
            connect_here: computer.is_none(),
            settings_here: false,
            picks: None,
            flow_keys: None,
            headline_lines: &|_| 1,
        },
    )
}

/// The review keeps the statement's Fonso apart from the card's head: a
/// head that alone differs doesn't take the Fonso's row, a subject agent
/// that alone differs makes the card unreadable, and a card naming no Fonso
/// shows the vault asking, whatever its subject hints.
#[test]
fn the_review_keeps_the_statements_fonso_apart_from_the_head() {
    let shell = record("v4-get.json");
    let mut headed = shell.clone();
    headed["subject"]["headAgentId"] = json!("agent-H");
    let headed = card(&headed);
    let vault = headed.vault.as_ref().expect("a vault card");
    assert!(vault.is_ok(), "readable");
    let view = vault_view::view_on(
        vault,
        headed.expires_at,
        headed.agent.as_deref(),
        &Known,
        Route::Here,
    );
    assert_eq!(view.items[0].agent.as_ref().unwrap().text, "Cedar");
    // Only the subject's agent changed: unreadable, and no Allow anywhere.
    let mut moved = shell.clone();
    moved["subject"]["agentId"] = json!("agent-H");
    let moved = card(&moved);
    assert!(matches!(moved.vault, Some(Err(_))));
    let _on = crate::fleet_secret_card::allow_for_tests();
    for route in [
        crate::fleet_secret_card::Route::Local,
        crate::fleet_secret_card::Route::Paired,
    ] {
        assert_eq!(
            crate::fleet_secret_card::allow_eligibility(&moved, route).err(),
            Some(crate::fleet_secret_card::Refusal::Unreadable)
        );
    }
    // No Fonso named, with a head and a name hinted at anyway.
    for name in [
        "null-agent-v4-get.json",
        "null-agent-local-v2-sudo-get.json",
        "null-agent-local-v2-ssh-get.json",
    ] {
        let mut hinted = record(name);
        hinted["subject"]["headAgentId"] = json!("agent-H");
        hinted["subject"]["label"] = json!("Hazel");
        let hinted = card(&hinted);
        assert!(crate::fleet_secret_card::names_no_fonso(&hinted), "{name}");
        let ask = crate::live::tests_approval(&hinted);
        assert_eq!(ask.agent, "", "{name}: on no Alfonso");
        assert_eq!(item(&ask).agent, None, "{name}: no Fonso row");
        let choices = grants::VaultChoices::at(&ask, hinted.created_at);
        for computer in [None, Some("Test VM")] {
            let shown = sheet_of(&hinted, &ask, &choices, Some("Hazel"), computer);
            assert_eq!(shown.asker, "Credential Vault asks", "{name}");
            assert_eq!(shown.question.module, None, "{name}");
        }
    }
    // A named worker and a named head are each named as before.
    let worker = card(&record("vault-worker-get.json"));
    let ask = crate::live::tests_approval(&worker);
    let choices = grants::VaultChoices::at(&ask, worker.created_at);
    assert_eq!(
        sheet_of(&worker, &ask, &choices, None, None).asker,
        "One of Cedar's workers asks"
    );
    let head = card(&shell);
    let ask = crate::live::tests_approval(&head);
    let choices = grants::VaultChoices::at(&ask, head.created_at);
    assert_eq!(
        sheet_of(&head, &ask, &choices, Some("Cedar"), None).asker,
        "Cedar asks"
    );
}

/// What the foot of the sheet offers: each answer's words, each with the
/// effect its words say.
fn answers(shown: &sheet::Sheet<'_>) -> Vec<String> {
    assert!(shown.foot.danger.is_none());
    shown
        .foot
        .ordinary
        .iter()
        .map(|choice| {
            let grants = matches!(choice.effect, sheet::Effect::Grant);
            let declines = matches!(choice.effect, sheet::Effect::Decline);
            assert!(
                if choice.label == crate::fleet_secret_card::ALLOW {
                    grants
                } else {
                    declines
                },
                "{}",
                choice.label
            );
            choice.label.to_string()
        })
        .collect()
}

/// With the switch off, every served fleet card offers only its Decline,
/// here or on a paired computer, with no duration to pick. With it on, the
/// sheet offers the Allow of a card the vault filed for a named Fonso
/// beside its Decline, with exactly the durations its statement offers, on
/// either list: both routes have their own checks, and the window keeps
/// that Allow only where its route's own review holds
/// ([`super::local::review`], [`super::paired::review`]). A card naming no
/// Fonso, or with no computer to bind, stays Decline only on either list.
#[test]
fn fleet_cards_offer_allow_on_both_checked_routes_with_the_switch_on() {
    use crate::wire::vault_approval::Duration::{Once, Session};
    for (name, local) in [
        ("v4-get.json", Some(vec![Once, Session])),
        ("v4-flat-host-get.json", Some(vec![Once, Session])),
        ("v4-flat-login-get.json", Some(vec![Once, Session])),
        ("vault-worker-get.json", Some(vec![Once, Session])),
        ("local-v2-get.json", Some(vec![Once])),
        ("local-v2-ssh-get.json", Some(vec![Once])),
        ("null-agent-local-v2-ssh-get.json", None),
        ("unmatched-member-get.json", None),
        ("null-agent-v4-get.json", None),
        ("local-desktop-v4-get.json", Some(vec![Once, Session])),
        ("local-desktop-local-v2-get.json", Some(vec![Once])),
    ] {
        let card = card(&record(name));
        let ask = crate::live::tests_approval(&card);
        let choices = grants::VaultChoices::at(&ask, card.created_at);
        for on in [false, true] {
            let _set = crate::fleet_secret_card::switched_for_tests(on);
            for computer in [None, Some("Test VM")] {
                let shown = sheet_of(&card, &ask, &choices, None, computer);
                let offered = local.as_ref().filter(|_| on);
                let words: &[&str] = match offered {
                    Some(_) => &[
                        crate::fleet_secret_card::ALLOW,
                        crate::fleet_secret_card::DECLINE,
                    ],
                    None => &[crate::fleet_secret_card::DECLINE],
                };
                assert_eq!(answers(&shown), words, "{name} {computer:?} on {on}");
                let durations: Vec<_> = shown.foot.durations.iter().map(|d| d.duration).collect();
                assert_eq!(
                    durations,
                    offered.cloned().unwrap_or_default(),
                    "{name} {computer:?} on {on}"
                );
                assert!(!shown.foot.no_duration, "{name}");
                assert!(shown.foot.notice.is_none(), "{name}");
                assert!(shown.foot.retry.is_none(), "{name}");
            }
        }
    }
}

/// A card with no usable Decline offers nothing, and says only that it
/// takes no answer here: no row, no hint that it can be declined, no line
/// about not answering. A card with one usable Decline keeps its row, with
/// its Allow beside it only while the app answers fleet cards.
#[test]
fn a_fleet_card_without_one_usable_decline_says_only_that_it_takes_no_answer() {
    let allow = json!({"id": "allow", "label": "Allow", "effect": "grant"});
    let shell = record("v4-get.json");
    let mut unreadable = changed(&shell, |s| s["durations"] = json!(["permanent"]));
    let mut controls = Vec::new();
    for options in [
        json!([allow]),
        json!([allow, {"id": "decline", "label": "Decline", "effect": "decline"}, {"id": "decline", "effect": "decline"}]),
        json!([allow, {"id": "decline", "label": "Decline", "effect": "grant"}]),
    ] {
        let mut readable = shell.clone();
        readable["options"] = options.clone();
        unreadable["options"] = options;
        controls.push(readable);
        controls.push(unreadable.clone());
    }
    // The positive control: one usable Decline keeps its row and its line.
    let usable = card(&shell);
    for on in [false, true] {
        let _set = crate::fleet_secret_card::switched_for_tests(on);
        for record in &controls {
            takes_no_answer(&card(record));
        }
        let ask = crate::live::tests_approval(&usable);
        let choices = grants::VaultChoices::at(&ask, usable.created_at);
        let shown = sheet_of(&usable, &ask, &choices, None, None);
        assert_eq!(answers(&shown), with_allow(on), "on {on}");
        assert!(shown.foot.notice.is_none());
        assert_eq!(
            shown.foot.no_answer.as_deref(),
            Some("If you don't answer: Decline")
        );
    }
}

/// `card`'s sheet, on either list, says only that it takes no answer here.
fn takes_no_answer(card: &Card) {
    let ask = crate::live::tests_approval(card);
    let choices = grants::VaultChoices::at(&ask, card.created_at);
    for computer in [None, Some("Test VM")] {
        let shown = sheet_of(card, &ask, &choices, None, computer);
        assert!(shown.foot.ordinary.is_empty() && shown.foot.danger.is_none());
        assert_eq!(
            shown.foot.notice.as_ref().map(sheet::Notice::words),
            Some(approval::NO_CHOICE)
        );
        assert!(shown.foot.no_answer.is_none());
        assert!(shown.foot.durations.is_empty());
        assert!(
            !shown
                .sections
                .iter()
                .any(|section| matches!(section, sheet::Section::Unreadable(_))),
            "no notice saying it can be declined"
        );
    }
}

/// A card's own line about not answering is shown beside a usable Decline,
/// and, like the line made from its default, never on a card that takes no
/// answer here: there it says only that.
#[test]
fn a_supplied_no_answer_line_shows_only_beside_a_usable_decline() {
    const LINE: &str = "If nobody answers, the key stays unused.";
    let allow = json!({"id": "allow", "label": "Allow", "effect": "grant"});
    let decline = json!({"id": "decline", "label": "Decline", "effect": "decline"});
    let mut shell = record("v4-get.json");
    shell["noAnswer"] = json!(LINE);
    for (options, usable) in [
        (json!([allow, decline]), true),
        (json!([allow]), false),
        (
            json!([allow, decline, {"id": "decline", "effect": "decline"}]),
            false,
        ),
        (
            json!([allow, {"id": "decline", "label": "Decline", "effect": "grant"}]),
            false,
        ),
    ] {
        let mut record = shell.clone();
        record["options"] = options.clone();
        let card = card(&record);
        assert_eq!(card.no_answer.as_deref(), Some(LINE), "{options}");
        let ask = crate::live::tests_approval(&card);
        let choices = grants::VaultChoices::at(&ask, card.created_at);
        for (on, computer) in [false, true]
            .into_iter()
            .flat_map(|on| [(on, None), (on, Some("Test VM"))])
        {
            let _set = crate::fleet_secret_card::switched_for_tests(on);
            let shown = sheet_of(&card, &ask, &choices, None, computer);
            if usable {
                assert_eq!(answers(&shown), with_allow(on), "on {on}");
                assert_eq!(shown.foot.no_answer.as_deref(), Some(LINE));
                assert!(shown.foot.notice.is_none());
            } else {
                assert!(shown.foot.ordinary.is_empty(), "{options}");
                assert_eq!(shown.foot.no_answer, None, "{options}");
                assert_eq!(
                    shown.foot.notice.as_ref().map(sheet::Notice::words),
                    Some(approval::NO_CHOICE),
                    "{options}"
                );
            }
        }
    }
}

/// The question, header, Fonso row and coverage of a card on both routes.
fn review(card: &Card, paired: bool) -> (String, Option<String>, ItemView, String) {
    let on = paired.then_some(("vm-fingerprint", Some("Test VM")));
    let ask = model_ask(card.clone(), on);
    let choices = grants::VaultChoices::at(&ask, card.created_at);
    let shown = sheet_of(card, &ask, &choices, None, paired.then_some("Test VM"));
    let vault = ask.vault.as_ref().unwrap();
    (
        ask.q.clone(),
        vault.header.clone(),
        item(&ask).clone(),
        shown.question.prompt.to_owned(),
    )
}

/// A card naming no Fonso is the vault's own request: an API key or a
/// login asks with the card's own prompt, a program keeps its own question,
/// and none shows a Fonso row or a line saying which Fonso or workers it
/// covers. Every card naming a Fonso keeps all three.
#[test]
fn a_card_naming_no_fonso_asks_in_its_own_words_and_claims_no_fonso_coverage() {
    const PROMPT: &str = "Review the vault's requested access.";
    for paired in [false, true] {
        let (computer, sudo_on) = if paired {
            ("Test VM", "Test VM")
        } else {
            ("This computer", "this computer")
        };
        for (name, question) in [
            ("null-agent-v4-get.json", None),
            (
                "null-agent-local-v2-sudo-get.json",
                Some(format!("Use the sudo password on {sudo_on}?")),
            ),
            (
                "null-agent-local-v2-ssh-get.json",
                Some("Log in to alice@127.0.0.1 with the ssh key?".to_owned()),
            ),
        ] {
            let card = card(&record(name));
            assert!(crate::fleet_secret_card::names_no_fonso(&card), "{name}");
            let (q, header, item, prompt) = review(&card, paired);
            assert_eq!(header, question, "{name}");
            let asked = question.unwrap_or_else(|| PROMPT.to_owned());
            assert_eq!(q, asked, "{name} paired {paired}");
            assert_eq!(prompt, asked, "{name} paired {paired}");
            assert_eq!(item.agent, None, "{name}: no Fonso row");
            assert_eq!(item.coverage, None, "{name}: no Fonso coverage");
            assert_eq!(item.rows[0], ("Computer".into(), computer.into()));
        }
        // The named controls keep their question, Fonso row and coverage.
        let ssh = record("local-v2-ssh-get.json");
        for (record, question, coverage) in [
            (
                record("v4-get.json"),
                "A Fonso wants to use a secret".to_owned(),
                "Covers only this Fonso, not its workers.",
            ),
            (
                record("vault-worker-get.json"),
                "A Fonso wants to use a secret".to_owned(),
                "Covers only this worker.",
            ),
            (
                record("local-v2-get.json"),
                format!("Use the sudo password on {sudo_on}?"),
                "Covers only this Fonso, not its workers.",
            ),
            (
                ssh,
                "Log in to alice@127.0.0.1 with the ssh key?".to_owned(),
                "Covers only this Fonso, not its workers.",
            ),
        ] {
            let card = card(&record);
            assert!(!crate::fleet_secret_card::names_no_fonso(&card));
            let (q, header, item, prompt) = review(&card, paired);
            assert_eq!(header.as_deref(), Some(question.as_str()));
            assert_eq!(
                (q.as_str(), prompt.as_str()),
                (question.as_str(), question.as_str())
            );
            assert!(item.agent.is_some(), "{question}: the Fonso row");
            assert_eq!(item.coverage.as_deref(), Some(coverage), "{question}");
        }
    }
    // Naming no Fonso, a grant over a Fonso and its workers claims one and
    // loses its line; a scope that names neither keeps its own.
    for (coverage, kind, line) in [
        ("agent_and_workers", "head", None),
        ("scope", "worker", None),
        ("scope", "flow", Some("Covers only what asked.")),
    ] {
        let card = card(&changed(&record("null-agent-v4-get.json"), |s| {
            s["coverage"] = json!(coverage);
            s["scope"]["kind"] = json!(kind);
        }));
        let (_, _, item, _) = review(&card, false);
        assert_eq!(item.coverage.as_deref(), line, "{coverage} {kind}");
    }
}

/// The permission card that offers a choice of records, as recorded.
fn offering() -> serde_json::Value {
    let mut suite: serde_json::Value =
        serde_json::from_str(fixture!("grant-card-alternatives-v1.1/cases.json")).unwrap();
    suite["served"]["get"]["reply"]["result"].take()
}

/// A Fonso's own request for a secret comes as a permission card, a worker's
/// as a secret-use card. The person is asked the same thing in the same words
/// either way: here the very statement of the permission card is filed as a
/// secret-use card too, and only what one of them can't say differs.
#[test]
fn a_card_that_offers_records_reads_as_the_secret_card_of_the_same_request() {
    use crate::fleet_secret_card::samples::{decode, with_statement};
    let record_of_choice = offering();
    let statement = decode(
        record_of_choice["grant"]["local_statement_b64url"]
            .as_str()
            .unwrap(),
    );
    let mut today = with_statement(&record("local-desktop-v4-get.json"), &statement);
    today["createdAtMs"] = record_of_choice["createdAtMs"].clone();
    // What each filer says of the Fonso besides its id isn't part of the
    // request.
    today["subject"] = json!({
        "agentId": "agent-A", "headAgentId": "agent-A", "label": "agent-A",
    });
    for paired in [None, Some(("vm-fingerprint", Some("Test VM")))] {
        let mut worker = model_ask(card(&today), paired);
        let mut own = model_ask(card(&record_of_choice), paired);
        let item = |ask: &mut Ask| ask.vault.as_mut().unwrap().items[0].clone();
        let (theirs, ours) = (item(&mut worker), item(&mut own));
        assert_eq!(ours.agent, theirs.agent);
        assert_eq!(ours.secret, theirs.secret);
        assert_eq!(ours.place, theirs.place);
        assert_eq!(ours.use_lines, theirs.use_lines);
        assert_eq!(ours.coverage, theirs.coverage);
        assert_eq!(ours.rows[0], theirs.rows[0], "the computer");
        // This card doesn't name who filed it: it was the vault of the
        // computer whose list holds it.
        let issuer = if paired.is_some() {
            "Test VM"
        } else {
            "Reviewing Mac"
        };
        assert_eq!(ours.rows[1], ("Issued by".into(), issuer.into()));
        assert_eq!(ours.rows.len(), theirs.rows.len());
        // Everything around the request is the same to the word.
        worker.vault.as_mut().unwrap().items.clear();
        own.vault.as_mut().unwrap().items.clear();
        assert_eq!(own, worker);
    }
}

/// The durations stand from the narrowest, "Once" picked, and Allow and
/// Decline are the card's two answers. Picking one with a record behind it
/// picks that record, and the box for the workers comes with the last one
/// alone and never stays ticked for another.
#[test]
fn a_card_that_offers_records_picks_the_record_its_duration_stands_for() {
    use crate::wire::vault_approval::Duration::{Hour, Once, Permanent, Session};
    let _on = crate::fleet_secret_card::switched_for_tests(true);
    let card = card(&offering());
    let ask = crate::live::tests_approval(&card);
    let at = card.created_at;
    let vault = ask.vault.as_ref();
    let mut choices = grants::VaultChoices::at(&ask, at);
    let shown = sheet_of(&card, &ask, &choices, Some("Cedar"), None);
    assert_eq!(shown.asker, "Cedar asks");
    assert_eq!(answers(&shown), with_allow(true));
    let chips: Vec<_> = shown
        .foot
        .durations
        .iter()
        .map(|chip| (chip.duration, chip.label, chip.picked))
        .collect();
    assert_eq!(
        chips,
        [
            (Once, "Once", true),
            (Hour, "For an hour", false),
            (Session, "For a day", false),
            (Permanent, "Until you revoke it", false),
        ]
    );
    drop(shown);
    let picked = |choices: &grants::VaultChoices| {
        let record = choices.record_at(vault, at);
        record.map(|one| (one.duration, one.workers, one.coverage))
    };
    assert_eq!(picked(&choices), None);
    assert_eq!(choices.workers_at(vault, at), None);
    choices.choose_duration(Hour);
    let hour = picked(&choices).unwrap();
    assert_eq!((hour.0, hour.1), (Hour, false));
    assert_eq!(choices.workers_at(vault, at), None);
    choices.toggle_workers(vault, at);
    choices.choose_duration(Permanent);
    assert_eq!(choices.workers_at(vault, at), Some(false));
    let alone = picked(&choices).unwrap();
    assert_eq!((alone.0, alone.1), (Permanent, false));
    choices.toggle_workers(vault, at);
    let both = picked(&choices).unwrap();
    assert_eq!((both.0, both.1), (Permanent, true));
    assert_ne!(alone.2, both.2, "it says who is covered");
    choices.choose_duration(Session);
    assert_eq!(
        (picked(&choices), choices.workers_at(vault, at)),
        (None, None)
    );
    choices.choose_duration(Permanent);
    assert_eq!(choices.workers_at(vault, at), Some(false), "unticked again");
}

#[test]
fn an_hour_from_the_yes_has_no_prepared_record_or_permission_end_to_show() {
    use crate::fleet_secret_card::samples::{HOUR, recording};
    use crate::wire::vault_approval::Duration::{Hour, Once, Session};

    let _on = crate::fleet_secret_card::allow_for_tests();
    for file in ["main-agent-card.json", "worker-card.json"] {
        let recording = recording(HOUR, file);
        for route in ["local-desktop", "paired-desktop", "paired-phone"] {
            let card = card(&recording[route]["get"]["reply"]["result"]);
            let ask = crate::live::tests_approval(&card);
            let at = card.created_at + 60_000;
            let mut choices = grants::VaultChoices::at(&ask, at);
            choices.choose_duration(Hour);
            let vault = ask.vault.as_ref();
            assert!(choices.record_at(vault, at).is_none(), "{file} {route}");
            assert_eq!(
                vault.unwrap().deadline_ms,
                card.expires_at,
                "the deadline is for the answer"
            );
            let shown = sheet_of(&card, &ask, &choices, Some("Cedar"), None);
            let chips: Vec<_> = shown
                .foot
                .durations
                .iter()
                .map(|one| (one.duration, one.label, one.picked))
                .collect();
            assert_eq!(
                &chips[..3],
                &[
                    (Once, "Once", false),
                    (Hour, "For an hour", true),
                    (Session, "For a day", false)
                ]
            );
        }
    }
}

/// Where a record holds is said when it is more than the computer whose list
/// holds the card, that one first.
#[test]
fn a_record_names_the_other_computers_it_holds_on() {
    let ask = crate::live::tests_approval(&card(&offering()));
    let record = &item(&ask).records[0];
    let there = "10000000000000000000000000000000";
    assert_eq!(record.computers(Some(there)), None);
    let (label, names) = record.computers(None).unwrap();
    assert_eq!((label, names.len()), ("Computer", 1));
}

/// One that can't be read reads as any permission card this app can't check.
#[test]
fn a_card_that_offers_records_it_cannot_check_has_no_durations_and_no_allow() {
    let mut record = offering();
    record["options"][0]["id"] = json!("week");
    let card = card(&record);
    assert!(card.is_grant() && !card.offers_records());
    assert!(card.grant_review().is_none());
    let ask = crate::live::tests_approval(&card);
    assert!(ask.options.is_empty() && ask.vault.is_none());
}
