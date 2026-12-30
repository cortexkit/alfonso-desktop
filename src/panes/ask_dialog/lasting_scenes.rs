//! Pictures of approval cards whose answers give permissions that count on
//! several of the person's computers: one that also allows later emails to
//! the same address, with the sentence it signs and the computers under its
//! label; the same with a computer that this one can't name and a very long
//! address; one answer for three sites that a press alone gives; the first
//! everyday permission, whose check also covers later ones, the next one,
//! which needs only the press, and one that needed the check after all; an
//! answer that can't be signed yet; and an installation that asks which Fonsos may use
//! it, with what the ticks sign under them, while that is being prepared
//! and when it couldn't be, with one tick that a press gives and with two
//! that need the check.
//!
//! The cards are the samples other scenes draw. The sentences and the
//! computers' names are made up, and nothing reads, signs or sends one.

use alfonso_core::panes::lasting::{
    Answer, Blocked, CHECK_NOW, Computers, OnCard, Presented, Said, Sentence, Signs, Who,
};
use alfonso_core::permission_words::UNTIL_REVOKED;
use alfonso_core::wire::consent;
use serde_json::{Value, json};

use super::email_scenes::{self, APP, GMAIL};
use super::{Dialog, connect_scenes, picks_scenes};
use crate::panes::catalog::sample_logos;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-lasting-email", |s| {
        email(s, ZOE, computers(0), None)
    }),
    ("approval-lasting-email-long", |s| {
        email(s, LONG, computers(1), None)
    }),
    ("approval-lasting-sites", sites),
    ("approval-lasting-first", |s| one_site(s, Site::First)),
    ("approval-lasting-press", |s| one_site(s, Site::Press)),
    ("approval-lasting-check-now", |s| {
        one_site(s, Site::CheckNow)
    }),
    ("approval-lasting-blocked", |s| {
        let blocked = Blocked::NotSetUp { once_sets_up: true };
        email(s, ZOE, computers(0), Some(blocked))
    }),
    ("approval-lasting-ticks", |s| install(s, Look::Ready)),
    ("approval-lasting-ticks-reading", |s| {
        install(s, Look::Reading)
    }),
    ("approval-lasting-ticks-failed", |s| {
        install(s, Look::Failed)
    }),
    ("approval-lasting-tick-press", |s| install(s, Look::One)),
    ("approval-lasting-ticks-check", |s| install(s, Look::Two)),
];

const ZOE: &str = "zoe@example.com";
const LONG: &str = "zoe.at.the.willow.street.studio.and.printmaking.workshop@example.com";
/// The Fonso that asks, and the others that may use what it installs.
const ASKER: &str = "Cedar";
const FONSOS: [&str; 3] = [ASKER, "Marble", "Juniper"];
/// The list whose ticks sign, on the installation's card.
pub(super) const LIST: &str = "gmail";

fn computers(unknown: usize) -> Computers {
    Computers {
        names: vec!["studio".into(), "laptop".into()],
        unknown,
        asked: "studio".into(),
    }
}

/// Names the sample fleet's first Fonsos as these cards do, so that each
/// stands with its picture. Returns their ids.
fn fonsos(s: &mut App) -> [String; 3] {
    let mut agents = s.model.agents.iter_mut();
    FONSOS.map(|name| {
        let agent = agents.next().expect("the sample fleet has three Fonsos");
        agent.name = name.into();
        agent.id.clone()
    })
}

/// What the sample answers and ticks sign, for the Fonsos `who`.
pub(super) fn said(sentences: &[&str], who: &[String]) -> Said {
    Said {
        sentences: sentences
            .iter()
            .map(|words| Sentence {
                words: (*words).into(),
                who: Some(Who::Fonsos(who.to_vec())),
                service: None,
            })
            .collect(),
        computers: computers(0),
        lasts: UNTIL_REVOKED.into(),
        ..Said::default()
    }
}

/// Gives the open card `held`.
pub(super) fn put(s: &mut App, held: OnCard) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.lasting = Presented::sample(held);
    }
}

fn answer(id: &str, answer: Answer) -> OnCard {
    OnCard {
        answers: [(id.to_owned(), answer)].into(),
        ..OnCard::default()
    }
}

fn email(s: &mut App, to: &str, computers: Computers, blocked: Option<Blocked>) {
    if !s.sample() {
        return;
    }
    sample_logos::hold(s);
    let [cedar, ..] = fonsos(s);
    email_scenes::email(s, GMAIL, to, (&cedar, ASKER));
    put(s, email_answer(to, &cedar, computers, blocked));
}

fn email_answer(to: &str, who: &str, computers: Computers, blocked: Option<Blocked>) -> OnCard {
    let sentence = Sentence {
        words: format!("{ASKER} may send email with Gmail to {to}"),
        who: Some(Who::Fonsos(vec![who.into()])),
        service: Some(sample_logos::GMAIL.into()),
    };
    answer(
        "always_exact",
        Answer {
            said: Said {
                sentences: vec![sentence],
                computers,
                lasts: UNTIL_REVOKED.into(),
                ..Said::default()
            },
            checks: true,
            press_enough_after: false,
            blocked,
        },
    )
}

/// The card with which a Fonso asks to open web pages, with an answer that
/// allows them from now on.
fn website(s: &mut App, prompt: &str, target: &str, always: &str) -> String {
    let [cedar, ..] = fonsos(s);
    s.windows.scene_mut().gate.look_only();
    let list = serde_json::from_str::<Value>(APP).expect("pinned list");
    let mut card = list["reply"]["records"][0].clone();
    email_scenes::asked_now(&mut card, s.model.now, (&cedar, ASKER));
    card["title"] = json!("Open a website");
    card["prompt"] = json!(prompt);
    card["target"] = json!({"kind": "website", "label": target});
    card["scope"] = json!({"site": target});
    card["options"] = json!([
        {"effect": "grant", "id": "site_30m", "label": "Allow for 30 minutes"},
        {"effect": "grant", "id": "site_always", "label": always},
        {"effect": "decline", "id": "deny", "label": "Don\u{2019}t allow"},
    ]);
    connect_scenes::install(s, consent::card(&card).expect("example card"));
    cedar
}

/// One answer for three sites, given by the press alone.
fn sites(s: &mut App) {
    if !s.sample() {
        return;
    }
    let cedar = website(
        s,
        "Cedar wants to open pages on example.com, www.example.org and example.net.",
        "example.com and 2 more",
        "Always allow these 3 sites",
    );
    let sentences = [
        "Cedar may open example.com and everything below it",
        "Cedar may open www.example.org only",
        "Cedar may open example.net and everything below it",
    ];
    let said = said(&sentences, &[cedar]);
    put(
        s,
        answer(
            "site_always",
            Answer {
                said,
                checks: false,
                press_enough_after: false,
                blocked: None,
            },
        ),
    );
}

/// Where the second key stands for the card about one site.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    /// The first everyday permission: its check covers later ones, too.
    First,
    /// The next one, which the press alone gives.
    Press,
    /// The press wasn't enough after all, and the card says so.
    CheckNow,
}

/// An everyday permission for one site.
fn one_site(s: &mut App, site: Site) {
    if !s.sample() {
        return;
    }
    let cedar = website(
        s,
        "Cedar wants to open pages on example.com.",
        "example.com",
        "Always allow example.com",
    );
    put(
        s,
        answer(
            "site_always",
            Answer {
                said: said(
                    &["Cedar may open example.com and everything below it"],
                    &[cedar],
                ),
                checks: site != Site::Press,
                press_enough_after: site == Site::First,
                blocked: None,
            },
        ),
    );
    if site == Site::CheckNow
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog
    {
        opened.exchange.failure = Some(CHECK_NOW.into());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Ready,
    /// A tick changed, and what it signs is still being prepared.
    Reading,
    Failed,
    /// One tick, which the press alone gives.
    One,
    /// Two, which a press never gives.
    Two,
}

/// An installation's card that asks which Fonsos may use what it installs,
/// those with the ids `may`.
pub(super) fn install_record(agent: &str, label: &str, may: [&str; 3], now: i64) -> Value {
    let mut record = picks_scenes::garden_record(agent, label, now);
    record["title"] = json!("Install Gmail");
    record["prompt"] = json!("Fonsos you choose can then read and send email with Gmail.");
    record["target"] = json!({"kind": "pack", "label": "Gmail", "id": sample_logos::GMAIL});
    record["scope"] = json!({"pack": "plugin-google-gmail"});
    record["cardPicks"] = json!({"sections": [{
        "key": LIST,
        "kind": "agents",
        "label": "Which Fonsos may use Gmail?",
        "min": 0,
        "max": 3,
        "options": may
            .iter()
            .zip(FONSOS)
            .map(|(id, name)| json!({"id": id, "label": name}))
            .collect::<Vec<_>>(),
    }]});
    record["picksDigest"] = json!("gmail example v1");
    record
}

/// Ticks `ids` in the open card and has its lasting permissions follow.
/// Returns the number of the preparation that calls for.
pub(super) fn tick(s: &mut App, ids: &[&str]) -> Option<u64> {
    let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog else {
        return None;
    };
    for id in ids {
        opened.card_picks.toggle(LIST, id);
    }
    let digest = opened.card_picks.digest().unwrap_or_default();
    let signs = &mut opened.lasting.get_mut()?.signs;
    signs.choose(digest, opened.card_picks.picked())
}

/// Takes the answer to preparation `asked`.
pub(super) fn prepared(s: &mut App, asked: Option<u64>, said: Option<Said>) {
    if let Some(asked) = asked
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog
        && let Some(held) = opened.lasting.get_mut()
    {
        held.signs.answered(asked, said.map(|said| vec![said]));
    }
}

fn install(s: &mut App, look: Look) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    sample_logos::hold(s);
    let ids = fonsos(s);
    let [cedar, marble, juniper] = ids.each_ref().map(String::as_str);
    let record = install_record(cedar, ASKER, [cedar, marble, juniper], s.model.now);
    connect_scenes::install(s, consent::card(&record).expect("a card with picks"));
    put(
        s,
        OnCard {
            signs: Signs::new([LIST.to_owned()]),
            ..OnCard::default()
        },
    );
    let alone = look == Look::One;
    let both = [cedar, marble];
    let asked = tick(s, if alone { &both[..1] } else { &both });
    let words = if alone {
        said(&["Cedar may use Gmail"], &ids[..1])
    } else {
        said(&["Cedar and Marble may use Gmail"], &ids[..2])
    };
    prepared(s, asked, (look != Look::Failed).then_some(words));
    if matches!(look, Look::One | Look::Two)
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog
        && let Some(allows) = opened.taken.options.iter().find(|option| option.grant)
        && let (Some(id), Some(held)) = (allows.id.clone(), opened.lasting.get_mut())
    {
        let row = Answer {
            said: Said::default(),
            checks: look == Look::Two,
            press_enough_after: false,
            blocked: None,
        };
        held.answers.insert(id, row);
    }
    if look == Look::Reading {
        tick(s, &[juniper]);
    }
}
