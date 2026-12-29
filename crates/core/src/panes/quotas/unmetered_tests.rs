//! Pools a provider doesn't measure (`fixtures/insula-unmetered-v1-pretag`),
//! such as a Google Workspace Antigravity login's: each shows its name and
//! "Quota unknown" or "Pay as you go" where a limit's bar goes, and nothing
//! that adds up or ranks usage counts it as 0% or 100%.

use super::*;
use crate::wire::quota::{Event, reply};

const UNMETERED: &[u8] = fixture_bytes!("insula-unmetered-v1-pretag/usage-get-unmetered.json");
const UNKNOWN_CHARGE: &[u8] =
    fixture_bytes!("insula-unmetered-v1-pretag/usage-get-unknown-charge.json");

/// Five minutes after the samples were read.
const NOW: i64 = 1_797_696_300_000;

fn read(bytes: &[u8]) -> Quotas {
    let mut quotas = Quotas::default();
    quotas.apply(Event::Read(reply(bytes).unwrap()));
    quotas
}

fn cards(quotas: &Quotas) -> Cards {
    match view(quotas, NOW, [1280., 800.], 20., Zone::Utc) {
        View::Cards(cards) => cards,
        other => panic!("not cards: {other:?}"),
    }
}

fn strip(quotas: &Quotas) -> Vec<String> {
    match view(quotas, NOW, [1280., 60.], 20., Zone::Utc) {
        View::Strip(items) => items.into_iter().map(|item| item.text).collect(),
        other => panic!("not a strip: {other:?}"),
    }
}

fn pool(name: &str, line: &'static str) -> Unmetered {
    Unmetered {
        name: name.into(),
        line,
    }
}

fn account_named<'a>(cards: &'a Cards, name: &str) -> &'a Account {
    cards
        .columns
        .iter()
        .flatten()
        .flat_map(|card| &card.accounts)
        .find(|account| account.name == name)
        .unwrap_or_else(|| panic!("no account {name}"))
}

#[test]
fn the_clock_is_just_after_the_samples_reading() {
    assert_eq!(
        millis("2026-12-19T16:05:00Z"),
        Some(NOW),
        "the tests' clock moved"
    );
}

#[test]
fn an_account_with_only_unmetered_pools_shows_them_where_bars_go() {
    let quotas = read(UNMETERED);
    let cards = cards(&quotas);
    let member = account_named(&cards, "member@example.com");
    // A serving row: no note says it failed or has no plan.
    assert_eq!(member.notes, Vec::<String>::new());
    assert_eq!(member.limits, []);
    assert_eq!(
        member.unmetered,
        [
            pool("Gemini Models", QUOTA_UNKNOWN),
            pool("Third-Party Models", PAY_AS_YOU_GO)
        ]
    );
    let personal = account_named(&cards, "personal@example.com");
    assert_eq!(personal.unmetered, []);
    assert_eq!(personal.limits.len(), 1);
    assert_eq!(personal.limits[0].line, "42% used \u{b7} resets in 4d 16h");

    let dialog = account_dialog(&quotas, &member.id, &HashMap::new(), NOW, Zone::Utc).unwrap();
    assert_eq!(dialog.note, None);
    assert_eq!(dialog.limits, []);
    assert_eq!(dialog.unmetered, member.unmetered);
    assert_eq!(dialog.reading, [("Read", "5 min ago".to_string())]);
}

/// The provider's summary is the one window it has: the account with only
/// unmetered pools adds no share to it, as neither 0% nor 100% used.
#[test]
fn the_summary_skips_unmetered_pools() {
    let quotas = read(UNMETERED);
    let groups = groups(&quotas.entries);
    let [(provider, accounts)] = &groups[..] else {
        panic!("one provider: {groups:?}");
    };
    assert_eq!(provider, "antigravity");
    assert_eq!(accounts.len(), 2);
    // Counted as 0% the pool would make a shared "0.4 of 2 used"; as 100%
    // a "1.4 of 2 used".
    assert_eq!(pooled(accounts), []);
    let cards = cards(&quotas);
    assert_eq!(
        cards.tiles,
        [Tile {
            name: "Antigravity".into(),
            figure: Some("42% used".into()),
            line: "Gemini Models weekly \u{b7} resets in 4d 16h".into(),
            bar: Some(Bar {
                fraction: 0.42,
                tone: Tone::Plenty,
            }),
        }]
    );
    assert_eq!(cards.columns[0][0].shared, []);
    assert_eq!(strip(&quotas), ["Antigravity 42% used"]);
}

#[test]
fn an_unknown_charge_reads_as_pay_as_you_go() {
    let quotas = read(UNKNOWN_CHARGE);
    let cards = cards(&quotas);
    assert_eq!(
        account_named(&cards, "member@example.com").unmetered,
        [pool("Gemini Models", PAY_AS_YOU_GO)]
    );
    assert_eq!(
        cards.tiles,
        [Tile {
            name: "Antigravity".into(),
            figure: None,
            line: PAY_AS_YOU_GO.into(),
            bar: None,
        }]
    );
    assert_eq!(strip(&quotas), ["Antigravity pay as you go"]);
}

#[test]
fn a_provider_with_only_unmetered_pools_says_quota_unknown_while_one_is_included() {
    let mut value: serde_json::Value = serde_json::from_slice(UNMETERED).unwrap();
    value["result"].as_array_mut().unwrap().truncate(1);
    let quotas = read(&serde_json::to_vec(&value).unwrap());
    let cards = cards(&quotas);
    assert_eq!(cards.tiles[0].figure, None);
    assert_eq!(cards.tiles[0].line, QUOTA_UNKNOWN);
    assert_eq!(cards.tiles[0].bar, None);
    assert_eq!(strip(&quotas), ["Antigravity quota unknown"]);
}

/// One account with a window and an unmetered pool: the window keeps its
/// bar and figure, the pool follows it with words only, and the summary is
/// the window's alone.
#[test]
fn a_row_with_a_window_and_an_unmetered_pool_shows_both() {
    let entries: Vec<Entry> = serde_json::from_value(serde_json::json!([{
        "provider": "antigravity",
        "account": "both@example.com",
        "fetchedAt": "2026-12-19T16:00:00Z",
        "usage": {
            "extraRateWindows": [{
                "id": "gemini-weekly",
                "title": "Gemini Models weekly",
                "window": {"usedPercent": 30.0, "windowMinutes": 10080}
            }],
            "unmeteredPools": [{"id": "3p", "charge": "pay_as_you_go"}]
        }
    }]))
    .unwrap();
    let quotas = Quotas {
        entries,
        state: QuotaState::Live,
    };
    let cards = cards(&quotas);
    let both = account_named(&cards, "both@example.com");
    assert_eq!(both.limits.len(), 1);
    assert_eq!(both.limits[0].line, "30% used");
    // Without a title the pool is named by its id.
    assert_eq!(both.unmetered, [pool("3p", PAY_AS_YOU_GO)]);
    assert_eq!(cards.tiles[0].figure.as_deref(), Some("30% used"));
    assert_eq!(card_lines(&groups(&quotas.entries)[0].1), 4);
}
