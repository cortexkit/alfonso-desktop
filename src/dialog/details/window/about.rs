//! About: who the Fonso is, what it does with a question nobody answers,
//! where and on what it works, and its project with its place among the heads.

use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::elsewhere::Change;
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::details_dialog::window as rules;
use alfonso_core::panes::details_dialog::{self as details_rules, Page};
use alfonso_core::panes::private_personas::Versions;
use alfonso_core::panes::{chat_start, hire};
use rune::{El, Tx, col, row};

use super::super::draw::{button, purpose_editor, wrap};
use super::super::{
    PERSONA, PURPOSE_CHANGE, RENAME, REPORTS_OPEN, avatar, computer, elsewhere, harness, open_name,
    open_persona, open_purpose, open_supervisor, pending_persona, place, questions, supervisor,
};
use super::cards::{ART, card, fact, glyph, listed, title, under};
use super::{Opened, PROJECT};
use crate::dialog::{Weight, persona_for_fonso as instructions};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{DETAILS_ROW_GAP, DETAILS_ROW_PAD, S4, S12, S16, TEXT};

mod pending;

/// How many lines a purpose takes in its row; the whole of it is its help.
const PURPOSE_LINES: usize = 3;

/// `ends` are Archive… and Retire…, which stand here where the column at the
/// left is too narrow for them.
pub(super) fn cards(
    s: &InWindow,
    opened: &Opened,
    agent: &Agent,
    tab: i32,
    ends: Option<El>,
) -> Vec<El> {
    let who = [
        name(s, opened, agent),
        purpose(s, opened, tab),
        persona(s, opened, &agent.name, tab),
    ];
    let mut works = vec![computer::section(s, opened, agent, tab)];
    if !agent.harness.is_empty() || harness::shows(s, opened, agent) {
        works.push(harness::section(s, opened, agent, tab));
    }
    not_started(s, opened, agent)
        .into_iter()
        .chain(approvals(s, opened, agent, tab))
        .chain([listed(s, who)])
        .chain(questions::card_of(s, opened, tab).map(|row| card(s).child(row)))
        .chain([listed(s, works), belongs(s, opened, agent, tab)])
        .chain(ends)
        .collect()
}

/// The controls the arrows go through, in the order they stand.
pub(super) fn keys(s: &App, held: &Opened, which: WindowId) -> Vec<String> {
    let agent = s.agent(held.agent()).unwrap_or(&held.original);
    let shows = |change| elsewhere::has_button(s, held, change);
    let mut keys = Vec::new();
    if elsewhere::setup_target(s, which).is_some() {
        keys.push(elsewhere::SETUP.to_owned());
    }
    if avatar::can_change(s, held) {
        keys.push(RENAME.to_owned());
    }
    if shows(Change::Purpose) {
        keys.push(PURPOSE_CHANGE.to_owned());
    }
    if pending_persona::question(s, held, which).is_some() {
        keys.push(pending_persona::CANCEL.to_owned());
        if !held.pending_persona.writing() {
            keys.push(pending_persona::CONFIRM.to_owned());
        }
    } else {
        if shows(Change::Persona) {
            keys.push(PERSONA.to_owned());
        }
        if instructions::offered(s, held.agent()) {
            keys.push(instructions::OPEN.to_owned());
        }
        if pending_persona::target(s, held, which).is_some() {
            keys.push(pending_persona::LINK.to_owned());
        }
    }
    if questions::has_change(s, held) {
        keys.push(questions::FIELD.to_owned());
    }
    if held.computer.refusal_message().is_some() {
        keys.push(computer::REFUSAL.to_owned());
    }
    keys.extend(computer::control(s, held, agent).map(str::to_owned));
    keys.extend(harness::control(s, held, agent).map(str::to_owned));
    if held.original.project_id.is_some() {
        keys.push(PROJECT.to_owned());
    }
    if supervisor(s, held.agent()).is_some_and(|head| s.agent(head).is_some()) {
        keys.push(REPORTS_OPEN.to_owned());
    }
    keys.extend(place::keys(s, held));
    if held.window.narrow.get() {
        keys.extend(super::draw::end_keys(s, held));
    }
    keys
}

/// Why its chat didn't start, or that it still starts, over everything else.
fn not_started(s: &App, opened: &Opened, agent: &Agent) -> Option<El> {
    let p = &s.palette;
    let status = s.data.chat_start(opened.agent())?;
    let words = chat_start::text(status)?;
    let sign = if status.admission_reason() == Some("computer_replaced") {
        icon(&icons::MONITOR, 18., p.ink_2)
    } else if chat_start::danger(status) {
        icon(&icons::CIRCLE_ALERT, 18., p.danger)
    } else {
        icon(&icons::CLOCK, 18., p.ink_2)
    };
    let art = row()
        .size(ART, ART)
        .shrink_by(0.)
        .center()
        .child(sign)
        .a11y_hidden();
    Some(card(s).child(fact(
        s,
        "details-chat-start",
        art,
        chat_start::title(status, &agent.name),
        [wrap(words, TEXT.size, p.ink_2)],
        None,
    )))
}

/// What has to be set up on this computer before some changes work, for a
/// Fonso on another one. The left column says where it is.
fn approvals(s: &InWindow, opened: &Opened, agent: &Agent, tab: i32) -> Option<El> {
    let (words, button) = elsewhere::setup(s, opened, &agent.name)?;
    Some(
        card(s).child(
            row()
                .key("details-elsewhere-note")
                .w_full()
                .min_w(0.)
                .px(S16)
                .py(DETAILS_ROW_PAD)
                .gap(DETAILS_ROW_GAP)
                .center_y()
                .child(glyph(s, &icons::SHIELD))
                .child(wrap(words, TEXT.size, s.palette.ink_2).grow(1.).shrink())
                .child(button.tab_index(tab)),
        ),
    )
}

fn name(s: &InWindow, opened: &Opened, agent: &Agent) -> El {
    if let Page::Identity(edit) = &opened.page {
        avatar::editor(s, opened, edit)
    } else {
        fact(
            s,
            "details-name-row",
            avatar::small(s, opened, agent),
            rules::NAME_AND_AVATAR,
            [under(
                s,
                rules::name_line(&agent.name, avatar::kind(s, opened, agent)),
            )],
            avatar::can_change(s, opened).then(|| {
                button(s, RENAME, rules::CHANGE, Weight::Plain, true, open_name)
                    .control
                    .label(format!("{}, {}", rules::NAME_AND_AVATAR, rules::CHANGE))
            }),
        )
    }
}

fn purpose(s: &InWindow, opened: &Opened, tab: i32) -> El {
    let art = glyph(s, &icons::BOOKMARK);
    if let Page::Purpose(change) = &opened.page {
        return purpose_editor(s, opened, change, art);
    }
    let details = s.data.details.by_agent.get(opened.agent());
    // Before the details answer, the purpose isn't known: a dash, never "none".
    let words = match details.map(|details| details.purpose.as_deref()) {
        None => under(s, "\u{2014}"),
        Some(None) => under(s, rules::NO_PURPOSE),
        Some(Some(purpose)) => under(s, purpose)
            .max_lines(PURPOSE_LINES)
            .help(purpose.to_owned()),
    };
    let action = elsewhere::action(
        s,
        opened,
        Change::Purpose,
        "details-purpose-there",
        |enabled| {
            let drawn = super::super::drawn(s, s.id(), "");
            button(
                s,
                PURPOSE_CHANGE,
                rules::CHANGE,
                Weight::Plain,
                enabled && details.is_some(),
                move |s, tx| open_purpose(s, drawn.as_ref(), tx),
            )
            .control
            .label(format!("{}, {}", hire::PURPOSE, rules::CHANGE))
            .tab_index(tab)
        },
    );
    fact(
        s,
        "details-purpose-row",
        art,
        hire::PURPOSE,
        [words],
        action,
    )
}

fn persona(s: &InWindow, opened: &Opened, agent_name: &str, tab: i32) -> El {
    let p = &s.palette;
    let details = s.data.details.by_agent.get(opened.agent());
    let persona = details.and_then(|details| details.persona.as_ref());
    let pending = details.and_then(|details| details.persona_pending.as_ref());
    // A private persona of this computer is called what the person called it.
    // This computer's list says nothing of one that another computer keeps.
    let versions = match s.data.shown_source(opened.agent()) {
        ShownSource::Local if persona.into_iter().chain(pending).any(|p| p.is_private()) => {
            crate::source::persona_list::versions(&s.data.persona_list)
        }
        _ => Versions::Reading,
    };
    let waiting = pending_persona::words(s, opened, &versions, agent_name);
    if let Some((waiting, question)) =
        waiting
            .as_ref()
            .zip(pending_persona::question(s, opened, s.id()))
    {
        return pending::question(s, opened, waiting, question.clone(), agent_name, tab);
    }
    let source = details_rules::persona_subtitle(persona);
    let (name, words) = match persona.map(|persona| versions.title(persona)) {
        Some(name) => (name, rules::persona_line(source.as_deref())),
        // Before the details answer, nothing can be said of it yet.
        None if details.is_none() && !s.data.details.failed.contains_key(opened.agent()) => {
            (details_rules::PERSONA, "\u{2014}".to_owned())
        }
        None => (
            details_rules::PERSONA,
            details_rules::PERSONA_NOT_REPORTED.to_owned(),
        ),
    };
    let action = elsewhere::action(
        s,
        opened,
        Change::Persona,
        "details-persona-there",
        |enabled| {
            let drawn = super::super::drawn(s, s.id(), "");
            button(
                s,
                PERSONA,
                rules::CHANGE,
                Weight::Plain,
                enabled && opened.persona_write.is_none() && !opened.pending_persona.writing(),
                move |s, tx| open_persona(s, drawn.as_ref(), tx),
            )
            .control
            .label(format!("{}, {}", details_rules::PERSONA, rules::CHANGE))
            .tab_index(tab)
        },
    );
    let action = if instructions::offered(s, opened.agent()) {
        let drew = super::super::drawn(s, s.id(), "");
        let agent = opened.agent().to_owned();
        let persona = persona.cloned();
        let change = button(
            s,
            instructions::OPEN,
            alfonso_core::panes::persona_for_fonso::OPEN,
            Weight::Plain,
            opened.persona_write.is_none() && !opened.pending_persona.writing(),
            move |s, tx| {
                if super::super::opened(s, tx.window_key()).is_some_and(|open| {
                    open.agent() == agent
                        && open.persona_write.is_none()
                        && !open.pending_persona.writing()
                        && super::super::opens_as_drawn(s, open, drew.as_ref())
                }) && s
                    .data
                    .details
                    .by_agent
                    .get(&agent)
                    .and_then(|d| d.persona.as_ref())
                    == persona.as_ref()
                {
                    instructions::open(s, &agent, tx);
                }
            },
        )
        .control
        .tab_index(tab);
        Some(
            row()
                .min_w(0.)
                .shrink()
                .gap(S4)
                .flex_wrap()
                .justify_end()
                .children(action)
                .child(change),
        )
    } else {
        action
    };
    let link = waiting
        .as_ref()
        .and_then(|waiting| waiting.link)
        .zip(pending_persona::target(s, opened, s.id()))
        .map(|(label, target)| pending::link(s, label, target, tab));
    let note =
        pending_persona::note(s, opened, s.id()).map(|words| wrap(words, TEXT.size, p.danger));
    if let Some(waiting) = waiting {
        let heading = col().gap(1.).child(title(s, name)).child(under(s, words));
        pending::row_of(
            s,
            heading,
            action,
            [wrap(waiting.sentence, TEXT.size, p.ink).mt(S4)]
                .into_iter()
                .chain(link)
                .chain(note),
        )
    } else {
        fact(
            s,
            "details-persona-row",
            glyph(s, &icons::USER),
            name,
            [under(s, words)],
            action,
        )
    }
}

/// Its project, or its workspace where it has none, whom it reports to, and
/// its place among the heads.
fn belongs(s: &InWindow, opened: &Opened, agent: &Agent, tab: i32) -> El {
    let workspace = agent.workspace.as_ref().map(|space| space.name.as_str());
    let project = opened.original.project_id.clone();
    let seat = super::super::draw::seat(s, agent);
    let own = match &project {
        Some(id) => {
            let id = id.clone();
            fact(
                s,
                "details-project-row",
                glyph(s, &icons::USERS),
                agent.project.clone(),
                [under(s, rules::project_line(workspace))],
                Some(
                    button(
                        s,
                        PROJECT,
                        rules::OPEN,
                        Weight::Plain,
                        true,
                        move |s, tx| open_project(s, &id, tx),
                    )
                    .control
                    .label(format!("{} {}", rules::OPEN, agent.project))
                    .tab_index(tab),
                ),
            )
        }
        None => fact(
            s,
            "details-project-row",
            glyph(s, &icons::USERS),
            workspace
                .filter(|name| !name.is_empty())
                .unwrap_or(rules::NO_PROJECT),
            [under(s, details_rules::seat_words(&seat, workspace))],
            None,
        ),
    };
    let tree = place::tree(s, opened, tab).map(|tree| {
        col()
            .key("details-place-row")
            .w_full()
            .min_w(0.)
            .px(S16)
            .py(S12)
            .gap(S4)
            .child(title(s, alfonso_core::panes::heads::PLACE))
            .child(tree)
    });
    listed(
        s,
        [own]
            .into_iter()
            .chain(reports_to(s, opened, tab))
            .chain(tree),
    )
}

/// The head a hire reports to, with the way to its page.
fn reports_to(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    let head = supervisor(s, opened.agent())?;
    let held = s.agent(head);
    let name = held.map(|agent| agent.name.clone()).or_else(|| {
        let identity = s.data.fleet.agents.get(head)?;
        Some(identity.display_name.clone())
    })?;
    let art = match held {
        Some(agent) => crate::ui::avatar(s, agent, 36.).a11y_hidden(),
        None => glyph(s, &icons::USER),
    };
    Some(fact(
        s,
        "details-reports-row",
        art,
        name.clone(),
        [under(s, hire::REPORTS_TO)],
        held.map(|_| {
            button(
                s,
                REPORTS_OPEN,
                rules::OPEN,
                Weight::Plain,
                true,
                open_supervisor,
            )
            .control
            .label(format!("{} {name}", rules::OPEN))
            .tab_index(tab)
        }),
    ))
}

/// The project's page in Projects, which the details make way for.
fn open_project(s: &mut App, id: &str, tx: &mut Tx) {
    let id = id.to_owned();
    super::leave(s, tx, move |s, tx| {
        s.close_dialog(tx.window_key());
        crate::panes::projects::show_project(s, id.clone(), tx);
    });
}
