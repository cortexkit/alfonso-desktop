//! The recorded automation installs of `fixtures/flow-install-grants-v1.6`
//! on the approval sheet, once their key uses were checked against the
//! route that holds them. The uses come first, in the card's order, and the
//! vault's own reading of the card still decides every answer.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

use super::*;
use crate::panes::ask_dialog::approval::flow_keys::{COVERS_ALL, FilingRoute, KEY_ACCESS};
use crate::wire::consent::{self, SpendScope, Spending};

const DECLARED: &str = fixture!("flow-install-grants-v1.6/vault-declared.json");
const BOUND: &str = fixture!("flow-install-grants-v1.6/fleet-bound-credential.json");
const CONNECT: &str = fixture!("flow-install-grants-v1.6/fleet-connect-only.json");
const MIXED: &str = fixture!("flow-install-grants-v1.6/fleet-mixed-flow-and-connection-batch.json");
/// Connected Devices and the daemon identify the filing computer differently.
const FILER: &str = "0000000000000000000000000000000a";
const MACHINE: &str = "0000000000000000000000000000000b";
const DEADLINE: i64 = 1_800_086_400_000;
const ROUTES: [&str; 3] = ["local-desktop", "paired-desktop", "paired-phone"];

fn filed() -> FilingRoute<'static> {
    FilingRoute {
        fingerprint: Some(FILER),
        machine_id: Some(MACHINE),
    }
}

fn reply(sample: &str, route: &str) -> Value {
    let book: Value = serde_json::from_str(sample).unwrap();
    book["routes"][route]["get"]["reply"].clone()
}

fn card_of(reply: &Value) -> Card {
    consent::card_from_bytes(&serde_json::to_vec(reply).unwrap()).unwrap()
}

fn sheet<'a>(
    card: &'a Card,
    ask: &'a Ask,
    keys: Option<&'a CheckedFlowKeys>,
    computer: Option<&'a str>,
    now: i64,
) -> Sheet<'a> {
    show(
        Some(card),
        ask,
        None,
        State {
            now,
            clock: Default::default(),
            folds: &Folds::default(),
            vault: &grants::VaultChoices::at(ask, now),
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: true,
            notice: None,
            computer,
            connect_here: true,
            settings_here: false,
            picks: None,
            flow_keys: keys,
            headline_lines: &|_| 1,
        },
    )
}

fn answers(sheet: &Sheet<'_>) -> Vec<String> {
    sheet
        .foot
        .ordinary
        .iter()
        .chain(sheet.foot.danger.iter().flat_map(|danger| &danger.choices))
        .map(|choice| choice.label.to_string())
        .collect()
}

/// Each section's kind, in order, with a request's id or a caption.
fn outline(sheet: &Sheet<'_>) -> Vec<String> {
    sheet
        .sections
        .iter()
        .map(|section| match section {
            Section::KeyAccess { caption, uses } => format!(
                "{caption}: {}",
                uses.iter()
                    .map(|one| format!("{}@{}", one.item.request_id, one.index))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Section::Connect(needs) => format!(
                "Connect: {}",
                needs
                    .iter()
                    .map(|need| need.provider.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Section::Capabilities(caption, _) => (*caption).to_owned(),
            Section::Text { caption, .. } => format!("Text: {caption}"),
            Section::Request { item, .. } => format!("Request: {}", item.request_id),
            Section::Unreadable(problem) => format!("Unreadable: {problem}"),
            _ => "other".to_owned(),
        })
        .collect()
}

fn key_access<'s, 'a>(sheet: &'s Sheet<'a>) -> &'s [KeyUse<'a>] {
    match sheet.sections.first() {
        Some(Section::KeyAccess { uses, .. }) => uses,
        _ => panic!("the uses come first: {:?}", outline(sheet)),
    }
}

#[test]
fn checked_fleet_installs_list_every_use_first_and_still_offer_only_decline() {
    let mut cases = 0;
    for (sample, uses) in [(DECLARED, 1), (BOUND, 1), (CONNECT, 1), (MIXED, 2)] {
        for route in ROUTES {
            let card = card_of(&reply(sample, route));
            let ask = crate::live::tests_approval(&card);
            let now = card.created_at;
            let plain = sheet(&card, &ask, None, None, now);
            assert!(
                plain
                    .sections
                    .iter()
                    .all(|section| matches!(section, Section::Unreadable(_))),
                "{route}: an unchecked card keeps its notice"
            );
            assert!(plain.details.is_none());
            assert_eq!(answers(&plain), ["Decline"], "{route}");

            let keys = CheckedFlowKeys::check(&card, filed()).expect("the filing route");
            let review = keys.review();
            assert_eq!(review.uses.len(), uses);
            for computer in [None, Some("Study computer")] {
                let shown = sheet(&card, &ask, Some(&keys), computer, now);
                let listed = key_access(&shown);
                assert_eq!(listed.len(), uses);
                for (at, (one, checked)) in listed.iter().zip(&review.uses).enumerate() {
                    assert_eq!(one.index, at);
                    assert_eq!(Some(one.item), checked.item());
                    assert!(!one.expired);
                }
                let order = outline(&shown);
                assert!(order[0].starts_with(KEY_ACCESS), "{route}: {order:?}");
                assert_eq!(order[1], CAPABILITIES_CAPTION, "{route}: {order:?}");
                assert!(
                    !order.iter().any(|one| one.starts_with("Request")
                        || one.starts_with("Unreadable")
                        || one.starts_with("Connect")),
                    "{route}: {order:?}"
                );
                assert_eq!(shown.question.extra, Some("Version 7 \u{b7} install-A"));
                assert_eq!(shown.question.explanation, Some(COVERS_ALL));
                assert!(shown.details.is_some(), "{route}: Details follow the uses");
                // The vault's reading still decides the answers.
                assert_eq!(answers(&shown), answers(&plain), "{route}");
                assert!(shown.foot.durations.is_empty() && !shown.foot.no_duration);
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 12);
}

#[test]
fn a_check_of_another_delivery_lists_no_use() {
    let reply = reply(MIXED, "local-desktop");
    let first = card_of(&reply);
    let keys = CheckedFlowKeys::check(&first, filed()).unwrap();
    let again = card_of(&reply);
    let ask = crate::live::tests_approval(&again);
    let shown = sheet(&again, &ask, Some(&keys), None, again.created_at);
    assert!(
        shown
            .sections
            .iter()
            .all(|section| matches!(section, Section::Unreadable(_)))
    );
    assert_eq!(shown.question.explanation, None);
}

/// A problem other than the vault reader's lack of support for the checked
/// fleet entries keeps its notice and lists no use, as it does unchecked.
#[test]
fn an_independent_failure_keeps_its_notice_over_checked_uses() {
    let reply = reply(MIXED, "local-desktop");
    let spend = |card: &mut Card, _: &mut Ask| {
        card.spend_scope = Some(SpendScope {
            kind: Spending::Unreadable,
            agent_id: None,
            project_id: None,
            credential_id: None,
        });
    };
    let picks = |card: &mut Card, _: &mut Ask| card.picks = Some(Err("unreadable lists".into()));
    let secret = |_: &mut Card, ask: &mut Ask| ask.secret = Some(Secret::Unsupported);
    let vault = |_: &mut Card, ask: &mut Ask| {
        ask.vault.as_mut().unwrap().problem = Some("The vault read this card otherwise.".into());
    };
    type Break<'b> = (&'b str, &'b dyn Fn(&mut Card, &mut Ask));
    let breaks: [Break<'_>; 4] = [
        ("spend", &spend),
        ("picks", &picks),
        ("secret", &secret),
        ("vault", &vault),
    ];
    for (case, edit) in breaks {
        let mut card = card_of(&reply);
        let mut ask = crate::live::tests_approval(&card);
        let keys = CheckedFlowKeys::check(&card, filed()).unwrap();
        edit(&mut card, &mut ask);
        assert!(keys.binds(&card), "{case}");
        let unchecked = outline(&sheet(&card, &ask, None, None, card.created_at));
        let shown = sheet(&card, &ask, Some(&keys), None, card.created_at);
        assert_eq!(outline(&shown), unchecked, "{case}");
        assert!(
            matches!(shown.sections.as_slice(), [Section::Unreadable(_)]),
            "{case}"
        );
        assert!(shown.details.is_none(), "{case}");
        assert_eq!(shown.question.explanation, None, "{case}");
        assert_eq!(answers(&shown), ["Decline"], "{case}");
    }
}

/// Each use keeps its own deadline: moving the clock past one marks that
/// use expired, with no new delivery of the card.
#[test]
fn each_use_is_judged_by_its_own_deadline() {
    let mut reply = reply(MIXED, "local-desktop");
    let entry = &mut reply["result"]["flowInstall"]["secrets"][1];
    let mut statement: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(entry["statement_b64url"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    statement["request_expires_at_ms"] = json!(DEADLINE + 60_000);
    let canonical =
        cingulate_grant::canonicalize(&serde_json::to_vec(&statement).unwrap()).unwrap();
    entry["statement_b64url"] = URL_SAFE_NO_PAD.encode(canonical).into();
    let card = card_of(&reply);
    let ask = crate::live::tests_approval(&card);
    let keys = CheckedFlowKeys::check(&card, filed()).unwrap();
    for (now, expired) in [
        (DEADLINE - 1, [false, false]),
        (DEADLINE, [true, false]),
        (DEADLINE + 60_000, [true, true]),
    ] {
        let shown = sheet(&card, &ask, Some(&keys), None, now);
        let listed: Vec<bool> = key_access(&shown).iter().map(|one| one.expired).collect();
        assert_eq!(listed, expired, "at {now}");
    }
}
