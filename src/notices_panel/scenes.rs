//! Made-up notices for the panel at its usual width: bodies that fit or are
//! cut, resolved notices with their reasons, and a notice said in a chat.

use alfonso_core::panes::notices_panel::Panel;
use alfonso_core::wire::{
    snapshot::Update,
    user_notices::{self, FirstPage},
};
use serde_json::{Value, json};

use super::{App, Opened};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("notices-body-fits", |s| body(s, false)),
    ("notices-body-cut", |s| body(s, true)),
    ("notices-resolved", resolved),
    ("notices-resolved-markdown", resolved_markdown),
    ("notices-read-all-off-page", read_all_off_page),
    ("notices-said", |s| said(s, SAID, false)),
    ("notices-said-card", |s| said(s, SAID_CARD, true)),
    ("notices-said-long", said_long),
];

pub(super) const FITTING: &str = "The field notes are ready.\nThe printed map stays as it is.";
pub(super) const CUT: &str = "The field notes are ready.\nThe printed map stays as it is.\nThe guide's copy needs one correction.\nBring it to the station before Friday.";

fn body(s: &mut App, cut: bool) {
    let reply = json!({"result": {"notices": [{
        "id": 1,
        "senderId": "scout",
        "senderName": "ObservatoryNotebookReviewAndMapCorrectionsTeam",
        "senderKind": "agent",
        "title": "The notes from this week's walk",
        "body": if cut { CUT } else { FITTING },
        "severity": "attention",
        "state": "unread",
        "createdAt": s.model.now,
        "updatedAt": s.model.now,
    }]}});
    let page = user_notices::page(&serde_json::to_vec(&reply).unwrap()).expect("sample notice");
    s.data.notices.apply(Update::All {
        rows: vec![FirstPage(page)],
        at: None,
    });
    s.windows.scene_mut().notices_panel.open = Some(Opened::default());
}

/// The words of a notice said in a chat with `say`, as Markdown: bold and
/// code marks that must draw as bold and code, never as `**` or backticks.
pub(super) const SAID: &str = "**Maps 2.14.0 is published.**\n\nUpdate with `npm i -g @ada-example/maps` and restart the `maps` service on each computer. The release notes list every change since 2.13, and the old `maps-mac` package is retired.";

/// Words with display tags, which the chat draws as cards.
pub(super) const SAID_CARD: &str = "**Maps 2.14.0 is published.** It runs on all five systems.\n\n<LinkCard href=\"https://example.com/maps/releases/2.14.0\" title=\"Maps 2.14.0 on the web\" />\n\n<Callout tone=\"warning\" title=\"Restart needed\">\nThe `maps` service on each computer keeps the old version until then.\n</Callout>";

fn show(s: &mut App, notices: Vec<Value>, panel: Panel) {
    let reply = json!({"result": {"notices": notices}});
    let page = user_notices::page(&serde_json::to_vec(&reply).unwrap()).expect("sample notices");
    s.data.notices.apply(Update::All {
        rows: vec![FirstPage(page)],
        at: None,
    });
    s.windows.scene_mut().notices_panel.open = Some(Opened {
        panel,
        ..Opened::default()
    });
}

/// The panel open over `count` notices of the last weeks, some said in a few
/// words and some at length.
#[cfg(test)]
pub(crate) fn many(s: &mut App, count: usize) {
    let hour = 60 * 60 * 1_000;
    let notices = (0..count).map(|n| {
        let at = s.model.now - n as i64 * hour;
        let mut notice = json!({
            "id": count - n,
            "senderId": "scout",
            "senderName": "Scout",
            "senderKind": "agent",
            "title": format!("The notes from walk {n}"),
            "severity": "attention",
            "state": "read",
            "createdAt": at,
            "updatedAt": at,
        });
        if n % 3 > 0 {
            notice["body"] = if n % 3 == 1 { "Done." } else { CUT }.into();
        }
        notice
    });
    let notices = notices.collect();
    show(s, notices, Panel::default());
    assert_eq!(s.data.notices.list().len(), count);
}

/// The panel open over a computer that has no notices at all.
pub(crate) fn empty(s: &mut App) {
    show(s, Vec::new(), Panel::default());
}

fn resolved_notice(s: &App, id: u64, title: &str, reason: &str) -> Value {
    json!({
        "id": id,
        "senderId": "scout",
        "senderName": "Scout",
        "senderKind": "agent",
        "title": title,
        "severity": "attention",
        "state": "resolved",
        "resolvedAt": s.model.now,
        "resolution": reason,
        "createdAt": s.model.now,
        "updatedAt": s.model.now,
    })
}

/// Resolved notices: the reached one with a reason longer than its line,
/// one with a short reason that ends in line breaks, and one whose reason
/// is a single long word.
fn resolved(s: &mut App) {
    let notices = vec![
        resolved_notice(
            s,
            1,
            "The bread order is done",
            "The flour arrived at both shops and the evening checks of the ovens all passed without any repeats.",
        ),
        resolved_notice(s, 2, "The map is corrected", "Done.\n\n\n"),
        resolved_notice(
            s,
            3,
            "The test page is up",
            "copied-to-the-shop-tablet-beside-the-kitchen-door-after-trying-the-printer",
        ),
    ];
    show(
        s,
        notices,
        Panel {
            cursor: Some(1),
            ..Panel::default()
        },
    );
}

fn resolved_markdown(s: &mut App) {
    let notice = resolved_notice(
        s,
        1,
        "Internet access on this Mac",
        "Restored internet access **only on request** on this Mac.\n\nCheck `net_status` in [Settings](https://example.com).",
    );
    show(s, vec![notice], Panel::default());
}

fn read_all_off_page(s: &mut App) {
    let mut read = resolved_notice(s, 1, "The map is corrected", "Done.");
    read["state"] = "read".into();
    show(s, vec![read], Panel::default());
    crate::shown::ShownBy::apply(&mut s.data.residences, |fleet| {
        fleet.unread_notices = Some(49);
        crate::shown::Change::All
    });
}

/// A notice an Alfonso said in its chat, reached so its actions show, with
/// Open in chat first among them, and `open` when all of it shows.
fn said(s: &mut App, words: &str, open: bool) {
    let agent = s.model.agents.first().map(|agent| agent.id.clone());
    let notice = json!({
        "id": 1,
        "senderId": agent.as_deref().unwrap_or("scout"),
        "senderName": "Scout",
        "senderKind": "agent",
        "title": "Maps 2.14.0 is published.",
        "body": words,
        "severity": "attention",
        "state": "unread",
        "createdAt": s.model.now,
        "updatedAt": s.model.now,
        "message": {
            "runner": "broca",
            "harness": "broca",
            "sessionId": "session",
            "callKey": "say",
            "deliver": "desktop",
        },
    });
    let plain = json!({
        "id": 2,
        "senderId": "scout",
        "senderName": "Scout",
        "senderKind": "agent",
        "title": "The notes from this week's walk",
        "body": FITTING,
        "severity": "attention",
        "state": "read",
        "createdAt": s.model.now,
        "updatedAt": s.model.now,
    });
    show(
        s,
        vec![notice, plain],
        Panel {
            cursor: Some(1),
            open: open.then_some(1).into_iter().collect(),
            ..Panel::default()
        },
    );
}

/// A notice said in a chat, as the panel receives one: the title is the
/// first 160 characters of the Markdown source.
fn said_notice(s: &App, id: u64, at: usize, body: &str) -> Value {
    let agent = s.model.agents.get(at).map(|agent| agent.id.clone());
    json!({
        "id": id,
        "senderId": agent.as_deref().unwrap_or("scout"),
        "senderName": s.model.agents.get(at).map_or("Scout", |agent| agent.name.as_str()),
        "senderKind": "agent",
        "title": body.chars().take(160).collect::<String>(),
        "body": body,
        "severity": "attention",
        "state": if id == 1 { "read" } else { "unread" },
        "createdAt": s.model.now - id as i64 * 3_600_000,
        "updatedAt": s.model.now - id as i64 * 3_600_000,
        "message": {
            "runner": "broca",
            "harness": "broca",
            "sessionId": "session",
            "callKey": format!("say-{id}"),
            "deliver": "desktop",
        },
    })
}

/// Long said messages of the shapes that come in a morning: paragraphs, a
/// list whose title kept its dashes, inline code that makes lines taller,
/// and a short one. The first is reached, so its actions show.
fn said_long(s: &mut App) {
    let notices = vec![
        said_notice(
            s,
            1,
            0,
            "Good morning. Here's what happened overnight; nothing broke.\n\nAdded to the order page (all tests pass): the fix so a cake without a message keeps its price, and the kitchen box reads its hours again after a restart.\n\nNothing needs you.",
        ),
        said_notice(
            s,
            2,
            1,
            "Four walks are nearly full. Members can sign up for each until the time shown:\n- lake: until tonight, Sun 6 Dec 22:15\n- ridge: until Tue 8 Dec 09:30\n- forest: until Wed 9 Dec 14:00\n- dunes: until Thu 10 Dec 08:00",
        ),
        said_notice(
            s,
            3,
            2,
            "Walk `forest` gave out its last seat at 06:30 and is full until 10 Dec, 21:00. Its waiting list moved to `dunes`, which opened early (15% taken now). Nothing else changed.",
        ),
        said_notice(s, 4, 3, "I'm holding 2.15.0 for a wrong map found tonight."),
    ];
    show(
        s,
        notices,
        Panel {
            cursor: Some(1),
            ..Panel::default()
        },
    );
}
