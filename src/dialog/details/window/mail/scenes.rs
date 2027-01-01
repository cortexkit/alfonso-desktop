//! Made-up replies that draw the receiving page without asking a service.

use alfonso_core::panes::details_dialog::mail::{
    AccessLimit, Address, Addresses, Agent, Assignments, Availability, Change, Check, Computer,
    Direction, Gap, Limit, Limits, Mailbox, Owner, PermissionState, Prepare, Prepared, Refusal,
    Review, ReviewKey, Revision, Rule, SavedAssignment, SignIn, Source, SourceRead, Status, Target,
    Unreachable, Waiting, WaitingFor,
};
use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::wire::permission_setup::mail::Answer as PermissionAnswer;

use super::super::scenes::{agent, held, page};
use super::{Editor, draw, rule_box};
use crate::dialog::details::scenes::elsewhere;
use crate::state::{App, SCENE};
use crate::{Scene, ui::picker};

pub(in crate::dialog::details) const SCENES: &[Scene] = &[
    ("mail-empty", |s| show(s, 1)),
    ("mail-pick", |s| show(s, 2)),
    ("mail-pick-search", |s| show(s, 3)),
    ("mail-twice", |s| show(s, 4)),
    ("mail-assign", |s| show(s, 5)),
    ("mail-assign-mac", |s| show(s, 6)),
    ("mail-rule-add", |s| show(s, 7)),
    ("mail-rules", |s| show(s, 8)),
    ("mail-help", |s| show(s, 9)),
    ("mail-wider", |s| show(s, 10)),
    ("mail-pending", |s| show(s, 11)),
    ("mail-list", |s| show(s, 12)),
    ("mail-address", |s| show(s, 13)),
    ("mail-edit", |s| show(s, 14)),
    ("mail-taken", |s| show(s, 15)),
    ("mail-unassign", |s| show(s, 16)),
    ("mail-waiting", |s| show(s, 17)),
    ("mail-long-narrow", long_narrow),
    ("mail-pick-accounts", |s| show(s, 19)),
    ("mail-pick-unchecked", |s| show(s, 20)),
    ("mail-automation-not-requested", |s| show(s, 21)),
    ("mail-automation-denied", |s| show(s, 22)),
    ("mail-picker-automation-turn-on", |s| show(s, 23)),
    ("mail-picker-automation-settings", |s| show(s, 24)),
    ("mail-picker-automation-allow", |s| show(s, 25)),
    ("mail-change-too-old", |s| show(s, 26)),
    ("mail-change-try-again", |s| show(s, 27)),
    ("mail-closed-list", |s| show(s, 28)),
    ("mail-closed-address", |s| show(s, 29)),
];

pub(super) const BILLING: &str = "billing@example.com";
const REPAIRS: &str = "repairs@example.com";
const STUDIO: &str = "studio@example.com";
const OFFICE: &str = "office@example.net";
const ORDERS: &str = "orders@example.com";
const ADA: &str = "ada@example.org";
const BO: &str = "bo@example.org";
pub(super) const UNCHECKED: &str = "orders.and.returns@northwind-bakery.example";
pub(super) const NOW: i64 = at(0, 9, 41);

const fn at(day: i64, hour: i64, minute: i64) -> i64 {
    1_798_502_400_000 + ((day * 24 + hour) * 60 + minute) * 60_000
}

fn show(s: &mut App, picture: u8) {
    if matches!(picture, 21..=29) {
        s.pick_theme(alfonso_core::appearance::Theme::Light);
    }
    s.pin_sample_time(NOW);
    s.data.mail.offer(true);
    page(s, Part::Mail);
    let id = agent(s);
    elsewhere::rename(s, &id, "Mira");
    let cedar = s
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.name == "Celia")
        .map(|agent| {
            agent.name = "Cedar".into();
            agent.id.clone()
        })
        .unwrap_or_else(|| "cedar".into());
    fill(s, &id, &cedar, picture);
    match picture {
        2 | 3 | 19 | 20 => {
            if picture == 20 {
                s.data
                    .mail
                    .source_answer(&id, Source::Gmail, Ok(unchecked(&id, &cedar)));
            }
            if picture == 19 {
                s.data
                    .mail
                    .source_answer(&id, Source::AppleMail, Ok(renamed_accounts()));
                s.data
                    .mail
                    .source_answer(&id, Source::Gmail, Ok(SourceRead::default()));
            }
            let opened = super::super::opened(s, SCENE).unwrap();
            let picker = draw::addresses(s, opened, s.windows.id_of(SCENE));
            *s.windows.scene_mut().picker =
                picker::Window::scene(picker, if picture == 3 { "bil" } else { "" });
        }
        4..=10 | 13..=16 | 26 | 27 | 29 => {
            let editor = editor(s, &id, picture);
            if picture == 7 {
                *s.windows.scene_mut().menu = Some(rule_box::menu(&editor));
            }
            held(s).window.mail.editor = Some(editor);
        }
        23..=25 => {
            let answer = if picture == 24 {
                PermissionAnswer::Denied
            } else {
                PermissionAnswer::NotRequested
            };
            let (read, computer) = missing_automation();
            s.data.mail.source_answer_with_permission(
                &id,
                Source::AppleMail,
                Ok(read),
                Some((computer, answer)),
            );
            let window = s.windows.id_of(SCENE);
            let opened = super::super::opened(s, SCENE).unwrap();
            if picture == 25 {
                let opening = opened.opening.clone();
                s.data
                    .mail
                    .sample_picker_reply(&id, window, opening, answer);
            } else {
                let picker = draw::addresses(s, opened, window);
                *s.windows.scene_mut().picker = picker::Window::scene(picker, "");
            }
        }
        _ => {}
    }
}

pub(super) fn missing_automation() -> (SourceRead, String) {
    let computer = computer("Birch", true);
    let id = computer.id.clone();
    let mut read = SourceRead::default();
    read.addresses.incomplete.push(computer);
    (read, id)
}

/// Gmail's addresses, of which the first is long and couldn't be checked.
pub(super) fn unchecked(id: &str, cedar: &str) -> SourceRead {
    let (_, mut gmail, _) = replies(id, cedar, 2);
    let first = &mut gmail.addresses.rows[0];
    first.mailbox.address = UNCHECKED.into();
    first.availability = Availability::Unknown;
    gmail
}

pub(super) fn renamed_accounts() -> SourceRead {
    use alfonso_core::{panes::details_dialog::mail::service, wire::mail};
    struct Names;
    impl service::Names for Names {
        fn computer(&self, id: &str) -> Computer {
            Computer {
                id: id.into(),
                name: "Birch".into(),
                here: true,
            }
        }

        fn agent(&self, id: &str) -> Agent {
            Agent {
                id: id.into(),
                name: "Cedar".into(),
            }
        }
    }
    let response =
        include_str!("../../../../../fixtures/apple-mail-source-draft-3/management.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .find(|sample| sample["case"] == "picker-renamed")
            .unwrap()["response"]
            .to_string();
    let fleet = mail::decode(
        br#"{"result":{"sync_state":"current","log_position":"11","assignments":[]}}"#,
    )
    .unwrap();
    SourceRead {
        addresses: service::addresses(
            mail::decode(response.as_bytes()).unwrap(),
            Some(fleet),
            &service::Names::computer(&Names, "birch"),
            &Names,
        ),
        ..Default::default()
    }
}

pub(super) fn fill(s: &mut App, id: &str, cedar: &str, picture: u8) {
    let (assignments, gmail, apple) = replies(id, cedar, picture);
    s.data.mail.assignment_answer(id, Ok(assignments));
    s.data.mail.source_answer(id, Source::Gmail, Ok(gmail));
    s.data.mail.source_answer(id, Source::AppleMail, Ok(apple));
}

pub(super) fn editor(s: &App, agent: &str, picture: u8) -> Editor {
    let inbox = s.data.mail.inbox(agent).expect("the sample read answered");
    let overview = inbox.overview.as_ref().unwrap();
    let target = if picture == 29 {
        Target::Existing(Box::new(overview.assignment("repairs").unwrap().clone()))
    } else if matches!(picture, 13 | 14 | 16) {
        Target::Existing(Box::new(overview.assignment("billing").unwrap().clone()))
    } else {
        let id = match picture {
            4 => "office",
            6 => "repairs",
            15 => "studio",
            _ => "billing",
        };
        Target::New(Box::new(inbox.addresses.get(id).unwrap().clone()))
    };
    let mut editor = Editor::new(target);
    match picture {
        7 => editor.change.draft.from = Some(vec![ADA.into()]),
        8..=10 => {
            editor.change.draft = super::rules::Draft::new(&rule());
            editor.subject = rune::TextEdit::new("Invoice");
            editor.help = picture == 9;
        }
        14 => editor.change.draft.subject = None,
        16 => editor.change.unassign = true,
        _ => {}
    }
    if let Some(request) = editor.change.prepare(agent, overview.limits) {
        let prepared = prepare(request.clone(), &editor.change.target, picture);
        editor.attempt = Some((1, inbox.facts, request.clone()));
        editor.review = Review::take(prepared, &request, &editor.change.target, inbox.facts, 1);
    }
    let refusal = match picture {
        26 => Some(Refusal::TooOld(computer(
            "Northwind’s front office computer",
            false,
        ))),
        27 => Some(Refusal::Other),
        _ => None,
    };
    if let Some(refusal) = refusal {
        editor.invalidate();
        editor.refusal = Some(refusal);
    }
    editor
}

pub(super) fn prepare(request: Prepare, target: &Target, picture: u8) -> Prepared {
    let mailbox = target.mailbox().clone();
    let verifies = !matches!(request.change, Change::Unassign { .. }) && picture != 18;
    let previous_owner = match (target, &request.change) {
        (_, Change::Move { from, .. }) => Some(from.clone()),
        (Target::Existing(assignment), _) => Some(Owner {
            agent: Agent {
                id: request.agent.clone(),
                name: "Mira".into(),
            },
            assignment: assignment.key.clone(),
        }),
        _ => None,
    };
    Prepared {
        key: ReviewKey {
            id: format!("review-{picture}"),
            digest: format!("digest-{picture}"),
        },
        expires_ms: i64::MAX,
        previous_owner,
        affected_sources: vec![mailbox.source],
        affected_computers: vec![mailbox.computer.clone()],
        mailbox: Some(mailbox),
        request,
        verifies,
        wider_access: None,
        limit: (picture == 10).then_some(AccessLimit {
            to: vec![Source::Gmail, Source::AppleMail],
            from_ms: None,
        }),
        direction: match picture {
            14 => Direction::Wider,
            18 => Direction::Narrower,
            _ => Direction::Neither,
        },
    }
}

pub(super) fn replies(
    agent: &str,
    cedar: &str,
    picture: u8,
) -> (Assignments, SourceRead, SourceRead) {
    let owner = |id: &str, name: &str, assignment: &str| Owner {
        agent: Agent {
            id: id.into(),
            name: name.into(),
        },
        assignment: revision(assignment),
    };
    let billing = assigned("billing", BILLING, Source::Gmail, rule(), picture == 11);
    let repairs = assigned(
        "repairs",
        REPAIRS,
        Source::AppleMail,
        Rule::default(),
        false,
    );
    let mut assignments = Assignments {
        limits: Limits {
            assignments: Some(32),
            from: Some(32),
            subject: Some(256),
        },
        ..Assignments::default()
    };
    let repairs_check = check(&repairs, Some(at(0, 9, 38)), vec![]);
    let billing_check = check(&billing, Some(at(0, 9, 41)), vec![]);
    assignments.rows = match picture {
        1 | 23..=25 => vec![],
        6 => vec![assigned(
            "orders",
            ORDERS,
            Source::Gmail,
            Rule::default(),
            false,
        )],
        11..=16 => vec![billing, repairs],
        17 => vec![],
        _ => vec![repairs],
    };
    if picture == 11 {
        assignments.limit = Limit {
            active: true,
            waiting: vec![Waiting {
                computer: computer("Oak", false),
                for_what: WaitingFor::Off,
            }],
            ..Limit::default()
        };
    }
    let mut gmail = SourceRead {
        addresses: Addresses {
            rows: vec![
                address(
                    "billing",
                    BILLING,
                    Source::Gmail,
                    None,
                    Availability::Available,
                ),
                address(
                    "orders",
                    ORDERS,
                    Source::Gmail,
                    None,
                    Availability::Available,
                ),
                address(
                    "studio",
                    STUDIO,
                    Source::Gmail,
                    Some(owner(cedar, "Cedar", "cedar-studio")),
                    Availability::Available,
                ),
            ],
            incomplete: vec![],
            not_yet: false,
        },
        checks: vec![billing_check],
    };
    let mut apple = SourceRead {
        addresses: Addresses {
            rows: vec![
                address(
                    "billing-apple",
                    BILLING,
                    Source::AppleMail,
                    None,
                    Availability::UseGmail,
                ),
                address(
                    "office",
                    OFFICE,
                    Source::AppleMail,
                    None,
                    Availability::Twice {
                        accounts: vec!["Office".into(), "Office".into()],
                    },
                ),
                address(
                    "repairs",
                    REPAIRS,
                    Source::AppleMail,
                    (picture != 6).then(|| owner(agent, "Mira", "repairs")),
                    Availability::Available,
                ),
            ],
            incomplete: vec![],
            not_yet: false,
        },
        checks: vec![repairs_check],
    };
    if matches!(picture, 21 | 22) {
        apple.checks[0].last_checked = None;
        let state = match picture {
            21 => PermissionState::NotRequested,
            _ => PermissionState::Denied,
        };
        apple.checks[0].problems = vec![Status::PermissionMissing(Some(state))];
        if picture == 22 {
            assignments.rows[0].mailbox.address = UNCHECKED.into();
        }
    }
    if matches!(picture, 28 | 29) {
        apple.checks[0].problems = vec![Status::MailClosed];
    }
    if picture == 17 {
        for (id, address, source, status, last_checked) in [
            (
                "repairs",
                REPAIRS,
                Source::AppleMail,
                Status::MailClosed,
                Some(at(-1, 18, 20)),
            ),
            (
                "billing",
                BILLING,
                Source::Gmail,
                Status::SignInNeeded(SignIn::Here {
                    credential: "gmail-billing".into(),
                }),
                Some(at(0, 8, 15)),
            ),
            (
                "orders",
                ORDERS,
                Source::Gmail,
                Status::LimitReached {
                    resumes: Some(at(1, 9, 0)),
                },
                None,
            ),
            (
                "support",
                "support@example.com",
                Source::Gmail,
                Status::Unreachable(Unreachable::Asleep),
                Some(at(-1, 18, 20)),
            ),
            (
                "old",
                "billing.old@example.com",
                Source::Gmail,
                Status::Missed(Gap {
                    id: "gap-old".into(),
                    span: Some((at(-2, 18, 20), at(-1, 9, 5))),
                }),
                None,
            ),
            (
                "studio",
                "studio@example.net",
                Source::AppleMail,
                Status::FonsoElsewhere(computer("Studio", false)),
                None,
            ),
        ] {
            let row = assigned(id, address, source, Rule::default(), false);
            let source = if source == Source::Gmail {
                &mut gmail
            } else {
                &mut apple
            };
            source.checks.retain(|check| check.key != row.key);
            source.checks.push(check(&row, last_checked, vec![status]));
            assignments.rows.push(row);
        }
    }
    (assignments, gmail, apple)
}

fn rule() -> Rule {
    Rule {
        from: vec![ADA.into(), BO.into()],
        subject: Some("Invoice".into()),
    }
}

pub(super) fn computer(name: &str, here: bool) -> Computer {
    Computer {
        id: name.to_ascii_lowercase(),
        name: name.into(),
        here,
    }
}

fn revision(id: &str) -> Revision {
    Revision {
        assignment_id: id.into(),
        revision: "first".into(),
    }
}

fn mailbox(address: &str, source: Source) -> Mailbox {
    Mailbox {
        address: address.into(),
        source,
        computer: computer("Birch", true),
    }
}

fn address(
    id: &str,
    email: &str,
    source: Source,
    owner: Option<Owner>,
    availability: Availability,
) -> Address {
    Address {
        id: id.into(),
        mailbox: mailbox(email, source),
        account_name: None,
        owner,
        availability,
    }
}

fn assigned(id: &str, email: &str, source: Source, rule: Rule, pending: bool) -> SavedAssignment {
    SavedAssignment {
        key: revision(id),
        mailbox: mailbox(email, source),
        rule,
        pending,
    }
}

fn check(row: &SavedAssignment, last_checked: Option<i64>, problems: Vec<Status>) -> Check {
    Check {
        key: row.key.clone(),
        last_checked,
        checks_less_often: row.key.assignment_id == "billing",
        problems,
    }
}

fn long_narrow(s: &mut App) {
    show(s, 3);
    let id = agent(s);
    let long = "Alongnamewithoutmanyplacestowrap".repeat(3);
    elsewhere::rename(s, &id, &long);
    let (mut assignments, mut gmail, mut apple) = replies(&id, "cedar", 11);
    for row in &mut assignments.rows {
        row.mailbox.address = format!("{long}@example.net");
    }
    assignments.limit.waiting[0].computer.name = long.clone();
    for row in gmail
        .addresses
        .rows
        .iter_mut()
        .chain(&mut apple.addresses.rows)
    {
        row.mailbox.address = format!(
            "{}-{long}@example.net",
            row.mailbox.address.replace('@', "-")
        );
        row.mailbox.computer.name = long.clone();
        if let Some(owner) = &mut row.owner {
            owner.agent.name = long.clone();
        }
    }
    s.data.mail.assignment_answer(&id, Ok(assignments));
    s.data.mail.source_answer(&id, Source::Gmail, Ok(gmail));
    s.data.mail.source_answer(&id, Source::AppleMail, Ok(apple));
    let picker = draw::addresses(
        s,
        super::super::opened(s, SCENE).unwrap(),
        s.windows.id_of(SCENE),
    );
    *s.windows.scene_mut().picker = picker::Window::scene(picker, "");
    held(s).window.scene_width = Some(820.);
}
