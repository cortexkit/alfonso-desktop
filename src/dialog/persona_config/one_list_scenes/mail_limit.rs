//! Draws the real mail switches and question from held mail replies.

use std::collections::BTreeMap;

use alfonso_core::panes::details_dialog::mail::{
    Assignments, Computer, Direction, Facts, Limit, Prepare, Prepared, Review, ReviewKey, Waiting,
    WaitingFor, WiderAccess,
};
use alfonso_core::panes::persona_config::abilities::ChoicesRead;
use alfonso_core::wire::ability_access;
use alfonso_core::wire::mail::{self, APPLE_MAIL, GMAIL, Permission};
use alfonso_core::wire::plugin_access;

use super::{CALENDAR, reply};
use crate::dialog::Dialog;
use crate::dialog::persona_config::mail_limit::{Question, Step};
use crate::dialog::persona_config::scenes::{hold_plugins, plugin_list};
use crate::panes::catalog::sample_logos::NOTION;
use crate::shown::Shown;
use crate::state::App;

pub(in crate::dialog) enum Show {
    Limited,
    Allow,
    Assigned,
    Waiting,
    UnknownApple,
}

const GRANTED: &[u8] = include_bytes!("../../../../fixtures/apple-mail-access-lift/granted.json");
const UNKNOWN: &[u8] = include_bytes!("../../../../fixtures/apple-mail-access-lift/unknown.json");

pub(in crate::dialog) fn draw(s: &mut App, agent: &str, show: Show) {
    assert!(s.sample());
    hold(s, agent, matches!(show, Show::Waiting));

    let step = match show {
        Show::Allow | Show::UnknownApple => {
            let access = if matches!(show, Show::UnknownApple) {
                UNKNOWN
            } else {
                GRANTED
            };
            let prepared = prepared(agent, access);
            let request = prepared.request.clone();
            Step::Review(Box::new(
                Review::take_lift(prepared, &request, Facts::default(), 0).unwrap(),
            ))
        }
        Show::Assigned => Step::Assigned(vec!["billing@example.com".into()]),
        Show::Limited | Show::Waiting => return,
    };
    let question = Question {
        agent: agent.into(),
        name: "Mira".into(),
        step,
    };
    s.cover_with_reader(s.windows.first_id(), Dialog::Of(Box::new(question)), None);
}

pub(in crate::dialog::persona_config) fn hold(s: &mut App, agent: &str, waiting: bool) {
    *s.data.this_computer = Some("Birch".into());
    let mut services = plugin_list("granted");
    services.retain(|row| row.package == NOTION);
    services.push(plugin_access::Access {
        package: GMAIL.into(),
        state: plugin_access::State::Granted,
        shared: false,
        title: Some("Gmail".into()),
        record: None,
    });
    hold_plugins(s, agent, services);

    let mut own = ability_access::listed(reply("list.granted").as_bytes())
        .expect("the pinned abilities read");
    own.retain(|row| row.ability == CALENDAR);
    own.extend(
        ability_access::listed(GRANTED)
            .unwrap()
            .into_iter()
            .filter(|row| row.ability == APPLE_MAIL),
    );
    let calendar = ability_access::chosen(reply("choices.granted").as_bytes())
        .expect("the pinned choices read");
    Shown::apply(&mut s.data.configurations, |held| {
        let choices = BTreeMap::from([(CALENDAR.into(), ChoicesRead::Read(calendar))]);
        held.set_abilities(agent, Ok(own), choices);
        true
    });

    s.data.mail.offer(true);
    s.data.mail.assignment_answer(
        agent,
        Ok(Assignments {
            limit: Limit {
                active: !waiting,
                revision: if waiting { "2" } else { "1" }.into(),
                waiting: if waiting {
                    vec![Waiting {
                        computer: Computer {
                            id: "birch".into(),
                            name: "Birch".into(),
                            here: true,
                        },
                        for_what: WaitingFor::Confirmation,
                    }]
                } else {
                    vec![]
                },
            },
            ..Assignments::default()
        }),
    );
}

pub(in crate::dialog::persona_config) fn prepared(agent: &str, access: &[u8]) -> Prepared {
    Prepared {
        key: ReviewKey {
            id: "sample-review".into(),
            digest: "sample-digest".into(),
        },
        expires_ms: i64::MAX,
        request: Prepare {
            agent: agent.into(),
            change: alfonso_core::panes::details_dialog::mail::Change::LiftLimit,
        },
        mailbox: None,
        previous_owner: None,
        affected_sources: vec![],
        affected_computers: vec![],
        limit: None,
        direction: Direction::Neither,
        verifies: true,
        wider_access: Some(WiderAccess {
            gmail: Permission::Granted,
            gmail_account: Some("billing@example.com".into()),
            apple_mail: mail::apple_mail_permission(access),
        }),
    }
}
