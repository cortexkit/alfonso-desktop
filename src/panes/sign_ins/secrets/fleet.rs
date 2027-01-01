//! The Secrets page's permissions once the vault takes them from fleet
//! records: this computer's grants with their states, and under them the
//! copies that serve on the person's other computers, one group a computer.

use std::rc::Rc;

use alfonso_core::panes::permissions::display;
use alfonso_core::sign_ins::secrets::fleet::{self, Place, Revoke};
use alfonso_core::wire::secrets::{Entry, FleetGrant, GrantState, Holder};
use rune::{El, GrowthSpec, Tx, col, row};

use super::{
    Question,
    detail::{column, heading, open_flow},
    draw::{self, CONFIRM},
    driver::{self, Call, Purpose},
};
use crate::panes::permissions::cards;
use crate::panes::sign_ins::{list::command, note};
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::avatar;
use crate::ui::scale::{PERMISSION_NARROW, S2, S4, S8, S16};

/// Below this pane width each row stacks its words, and Revoke goes on its
/// own line under them: the width the Sign-ins list stacks its rows at.
const NARROW: f32 = 620.;

/// Whether the rows of pane `pane` stack. Only a fleet-mode list stacks, so
/// a forwarded list draws as it always has.
pub(super) fn narrow(s: &App, pane: u64) -> bool {
    let page = &s.panes.sign_ins.secrets;
    page.book.fleet().is_some()
        && (page.preview == Some(super::scenes::Preview::FleetNarrow)
            || crate::panes::room(pane).is_some_and(|[width, _]| width < NARROW))
}

/// The room for a permission's row in pane `pane`.
pub(super) fn listed_width(s: &App, pane: u64) -> f32 {
    if s.panes.sign_ins.secrets.preview == Some(super::scenes::Preview::FleetNarrow) {
        PERMISSION_NARROW - S16
    } else {
        crate::panes::room(pane).map_or(PERMISSION_NARROW, |[width, _]| width - 2. * S16)
    }
}

/// What the computer the vault calls `member` is called, if this app knows it.
pub(in super::super) fn computer_name<'a>(s: &'a App, member: &str) -> Option<&'a str> {
    s.data.computer_label(member.strip_prefix("fed-computer:")?)
}

/// One line of a secret's permissions in fleet mode.
#[derive(Clone)]
enum Line {
    Own(FleetGrant),
    /// The heading over one computer's copies.
    Computer(String),
    /// The computer hasn't said recently which key it holds under the name.
    Differs,
    Copy {
        computer: String,
        grant: FleetGrant,
    },
}

/// The copies of the secret `name` on other computers, as lines.
fn copy_lines(s: &App, name: &str) -> Vec<Line> {
    let book = &s.panes.sign_ins.secrets.book;
    let here = book.entry(name).is_some();
    let mut lines = Vec::new();
    for (computer, copy) in book.copies(name) {
        lines.push(Line::Computer(fleet::computer_heading(computer_name(
            s, computer,
        ))));
        // A name this computer doesn't hold has no key here to differ from.
        if here && !copy.reported() {
            lines.push(Line::Differs);
        }
        lines.extend(copy.fleet_grants.iter().map(|grant| Line::Copy {
            computer: computer.to_owned(),
            grant: grant.clone(),
        }));
    }
    lines
}

/// A secret's permissions in fleet mode, after its facts in `details`.
pub(super) fn access(s: &App, pane: u64, entry: &Entry, details: El) -> El {
    let book = &s.panes.sign_ins.secrets.book;
    // While this computer catches up, the page's note says why nothing is
    // listed; no line here may say no one may use it.
    if book.catching_up() {
        return details;
    }
    let own = book.own_grants(entry).unwrap_or_default();
    let mut lines: Vec<Line> = own.iter().cloned().map(Line::Own).collect();
    let copies = copy_lines(s, &entry.name);
    let mut details = details;
    lines.extend(copies);
    if lines.is_empty() {
        return details;
    }
    if !own.is_empty() {
        details = details.child(heading(s, "WHO MAY USE IT"));
    }
    details
        .child(list(pane, &entry.name, lines))
        .child(note(s, "Revoking works at once on this computer, and on another one when that computer has heard of it. A Fonso then has to ask again, and an automation needs a new approval."))
}

/// What an opened secret that only other computers hold shows: their
/// copies, and the Revoke question when one of them is being asked about.
pub(super) fn away(s: &App, pane: u64, name: &str) -> El {
    let page = &s.panes.sign_ins.secrets;
    let details = column().child(list(pane, name, copy_lines(s, name)));
    match &page.question {
        Some(Question::RevokeFleet(revoke)) if revoke.name == name => {
            details.child(confirm(s, revoke))
        }
        _ => details,
    }
}

fn list(pane: u64, name: &str, lines: Vec<Line>) -> El {
    let label = name.to_owned();
    let lines = Rc::new(lines);
    let count = lines.len();
    let name = name.to_owned();
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            40.,
            move |_: &App, i| format!("secrets-access-{label}-{i}").into(),
            move |s: &App, i| {
                lines
                    .get(i)
                    .map_or_else(rune::el, |line| draw_line(s, pane, &name, line))
            },
        )
        .virtual_overscan(0.5, 0.25)
}

fn draw_line(s: &App, pane: u64, name: &str, item: &Line) -> El {
    match item {
        Line::Own(grant) => grant_row(
            s,
            pane,
            name,
            Place::Own,
            grant,
            fleet::own_state(grant.state).map(str::to_owned),
        ),
        Line::Computer(words) => heading(s, words).wrap_anywhere(),
        Line::Differs => note(s, fleet::MAY_DIFFER),
        Line::Copy { computer, grant } => grant_row(
            s,
            pane,
            name,
            Place::Copy {
                computer: computer.clone(),
            },
            grant,
            Some(fleet::copy_state(
                grant.state,
                is_removing(s, computer, grant),
                computer_name(s, computer),
            )),
        ),
    }
}

fn is_removing(s: &App, computer: &str, grant: &FleetGrant) -> bool {
    let book = &s.panes.sign_ins.secrets.book;
    book.is_removing(computer, grant)
}

/// The other computer that `revoke` takes a grant away on, as its name stands
/// inside a sentence. None for a grant on this computer.
pub(super) fn elsewhere(s: &App, revoke: &Revoke) -> Option<String> {
    match &revoke.place {
        Place::Own => None,
        Place::Copy { computer } => Some(fleet::computer_in_sentence(computer_name(s, computer))),
    }
}

fn holder(s: &App, grant: &FleetGrant) -> String {
    fleet::holder(grant, agent_name(s, grant))
}

fn agent_name<'a>(s: &'a App, grant: &FleetGrant) -> Option<&'a str> {
    match &grant.holder {
        Holder::Agent { agent_id, .. } => s.agent(agent_id).map(|agent| agent.name.as_str()),
        Holder::Flow(_) => None,
    }
}

fn grant_row(
    s: &App,
    pane: u64,
    name: &str,
    place: Place,
    grant: &FleetGrant,
    state: Option<String>,
) -> El {
    let page = &s.panes.sign_ins.secrets;
    let now = s.fleet_model().now;
    let width = listed_width(s, pane);
    let face_key = match &place {
        Place::Own => format!("secret-fleet-grant-avatar-{}", grant.grant_id),
        Place::Copy { computer } => format!(
            "secret-fleet-grant-avatar-{computer}-{}-{}",
            grant.grant_id,
            grant.record_digest.as_deref().unwrap_or("local")
        ),
    };
    let face = match &grant.holder {
        Holder::Agent { agent_id, .. } => s
            .agent(agent_id)
            .map(|agent| avatar(s, agent, S16).key(&face_key).a11y_hidden()),
        Holder::Flow(_) => None,
    };
    let removing = match &place {
        Place::Copy { computer } => is_removing(s, computer, grant),
        Place::Own => grant.state == GrantState::Removed,
    };
    let detail = fleet::permission_line(grant, &place, now);
    let entry = if matches!(place, Place::Own) {
        page.book.entry(name)
    } else {
        None
    };
    let coverage = grant
        .covers
        .as_ref()
        .and_then(|covers| super::rules::edit::coverage(covers, entry));
    let title = fleet::listed_holder(grant, agent_name(s, grant));
    let copy = [
        Some(title.as_str()),
        Some(detail.as_str()),
        state.as_deref(),
        coverage.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n");
    // Keep the room for a held grant's status after it becomes active.
    let keeps_state_room =
        matches!(place, Place::Own) && matches!(grant.state, GrantState::Held | GrantState::Live);
    let status = keeps_state_room.then(|| {
        state.as_deref().map_or_else(
            || note(s, fleet::NOT_ACTIVE).opacity(0.).a11y_hidden(),
            |state| note(s, state).color(s.palette.page_warning),
        )
    });
    let notes = state
        .as_ref()
        .filter(|_| !keeps_state_room)
        // The heading over a copy names its computer already.
        .filter(|_| matches!(place, Place::Own) || grant.state != GrantState::Live || removing)
        .map(|words| display::Note {
            words: words.clone(),
            // A removal under way needs nothing from the person.
            warning: !removing && grant.state != GrantState::Removed,
        })
        .into_iter()
        .chain(coverage.map(|words| display::Note {
            words,
            warning: false,
        }))
        .collect();
    let line = display::Line {
        title: Some(&title),
        scope: fleet::listed_use(grant, &place, now),
        date: None,
        notes,
    };
    // An automation on this computer opens on its page, as in forwarded mode.
    let open = match (&place, &grant.holder) {
        (Place::Own, Holder::Flow(flow)) => Some(open_flow(s, flow)),
        _ => None,
    };
    let revoke = ((removing || fleet::revocable(grant, now)) && page.book.writable()).then(|| {
        let key = match &place {
            Place::Own => format!("secrets-revoke-{}", grant.grant_id),
            Place::Copy { computer } => format!(
                "secrets-revoke-{computer}-{}-{}",
                grant.grant_id,
                grant.record_digest.as_deref().unwrap_or("local")
            ),
        };
        let revoke = Revoke {
            name: name.to_owned(),
            place,
            grant: grant.clone(),
        };
        let control = key.clone();
        // One grant can stand under several computers.
        let on = match &revoke.place {
            Place::Own => String::new(),
            Place::Copy { computer } => computer_name(s, computer)
                .map_or_else(String::new, |computer| format!(" on {computer}")),
        };
        let who = format!("{}{on}", fleet::loses(grant, agent_name(s, grant)));
        let spoken = super::detail::revoke_name(name, &who, &detail, state.as_deref());
        command(
            s,
            display::REVOKE_REVIEW,
            Weight::Plain,
            Size::Compact,
            !(removing
                || page.busy
                || page.waits()
                || page.add.is_some()
                || page.question.is_some()),
            move |s: &mut App, tx: &mut Tx| ask_revoke(s, &control, &revoke, tx),
        )
        .key(key)
        .label(spoken)
    });
    let two = open.is_some() && revoke.is_some();
    let buttons =
        (open.is_some() || revoke.is_some()).then(|| row().gap(S8).children(open).children(revoke));
    // Two buttons would leave a narrow row's words no room beside them.
    let (control, below) = if two && width < PERMISSION_NARROW {
        (None, buttons.map(|buttons| buttons.pt(S4)))
    } else {
        (buttons, None)
    };
    let key = format!("{face_key}-permission");
    let mark = face.unwrap_or_else(|| {
        let sign = match &grant.holder {
            Holder::Agent { .. } => &crate::icons::KEY_ROUND,
            Holder::Flow(_) => &crate::icons::WORKFLOW,
        };
        crate::ui::icon(sign, S16, s.palette.ink_3)
    });
    let built = cards::listed(
        &s.palette,
        mark,
        width,
        cards::Part {
            key,
            line,
            control,
            help: match (status, below) {
                (Some(status), Some(below)) => {
                    Some(col().min_w(0.).gap(S2).child(status).child(below))
                }
                (status, below) => status.or(below),
            },
            copy,
            reached: false,
            focusable: true,
        },
    );
    // Read with the row as its state, after the row's words, and quiet like
    // them: no live region announces it while the person reads elsewhere.
    if removing {
        built.description(fleet::REMOVING)
    } else {
        built
    }
}

fn ask_revoke(s: &mut App, control: &str, revoke: &Revoke, tx: &mut Tx) {
    let ready = driver::control(s, control, tx, |page, input| {
        if !page.book.writable() || input.gate.check_press(input.press, input.now).is_err() {
            return false;
        }
        page.question = Some(Question::RevokeFleet(revoke.clone()));
        true
    });
    if ready == Some(true) {
        draw::show_question(s, tx);
    }
}

/// The question Revoke asks before anything is sent.
pub(super) fn confirm(s: &App, revoke: &Revoke) -> El {
    let who = holder(s, &revoke.grant);
    draw::confirm_panel(
        s,
        &format!("Revoke access to {}?", revoke.name),
        Some(&fleet::revoke_means(
            &revoke.grant,
            &who,
            elsewhere(s, revoke).as_deref(),
        )),
        "Revoke",
        false,
        send_revoke,
    )
}

/// The confirmed Revoke: the one request core allows for the grant as the
/// page showed it. A lost answer leaves the list to be read again; nothing
/// is sent again on its own.
fn send_revoke(s: &mut App, tx: &mut Tx) {
    let now = s.fleet_model().now;
    let allowed = driver::control(s, CONFIRM, tx, |page, input| {
        let Some(Question::RevokeFleet(revoke)) = &page.question else {
            return None;
        };
        let request = page.book.revoke_fleet(revoke, now, input)?;
        Some((request, revoke.clone()))
    })
    .flatten();
    if let Some((request, revoke)) = allowed {
        s.panes.sign_ins.secrets.question = None;
        driver::send(s, Call::Plain(request), Purpose::Revoke(Some(revoke)), tx);
    }
}
