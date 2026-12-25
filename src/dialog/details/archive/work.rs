use alfonso_core::model::Work;
use alfonso_core::panes::archive::{self as rules, work_group_words, work_groups};
use alfonso_core::panes::work_side;
use alfonso_core::wire::agent_details::{OpenWork, WorkKind};
use rune::{El, Tx, col, row};

use super::super::draw::{button, wrap};
use super::{App, visible};
use crate::dialog::{Weight, words};
use crate::ui::MEDIUM;
use crate::ui::scale::{S4, S8, S10, S12};

pub(super) fn blocked(s: &App, agent: &str, work: &OpenWork) -> El {
    let p = &s.palette;
    col()
        .key("details-archive-blocked")
        .w_full()
        .min_w(0.)
        .px(14.)
        .py(S10)
        .gap(S4)
        .radius(8.)
        .fill(p.ask_wash)
        .border(1., p.ask_rule)
        .border_layout()
        .child(words(rules::FINISH_FIRST, 12., MEDIUM, p.ink).wrap_anywhere())
        .children(work_groups(work).map(|(kind, count)| {
            let line = work_group_words(kind, count);
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .pl(S12)
                .center_y()
                .child(wrap(&line, 12., p.ink).grow(1.).shrink())
                .children(destination(s, agent, work, kind).map(|_| {
                    button(
                        s,
                        key(kind),
                        rules::OPEN,
                        Weight::Plain,
                        true,
                        move |s, tx| open(s, kind, tx),
                    )
                    .control
                    .help(line)
                }))
        }))
}

fn key(kind: WorkKind) -> &'static str {
    use WorkKind::*;
    match kind {
        Worker => "details-archive-open-worker",
        Campaign => "details-archive-open-campaign",
        Consult => "details-archive-open-consult",
        Sidekick => "details-archive-open-sidekick",
        DeliveryReview => "details-archive-open-review",
        WorkerQuestion => "details-archive-open-question",
        ModuleWork | Unknown => "details-archive-open-other",
    }
}

enum Destination<'a> {
    Work(&'a Work),
    Ask(&'a str),
}

fn destination<'a>(
    s: &'a App,
    agent: &str,
    work: &'a OpenWork,
    kind: WorkKind,
) -> Option<Destination<'a>> {
    work.open_work
        .iter()
        .filter(|item| item.kind == kind)
        .find_map(|item| match kind {
            WorkKind::WorkerQuestion => s
                .model
                .asks
                .iter()
                .find(|ask| ask.agent == agent && ask.id == item.id && ask.answer.is_none())
                .map(|ask| Destination::Ask(&ask.id)),
            WorkKind::ModuleWork | WorkKind::Unknown => None,
            _ => s
                .model
                .work
                .get(agent)?
                .iter()
                .find(|work| work.id == item.id && work_side::opening(work).is_some())
                .map(Destination::Work),
        })
}

fn open(s: &mut App, kind: WorkKind, tx: &mut Tx) {
    let Some((opened, form)) = visible(s, tx.window_key()) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let super::BeforeArchive::Blocked(work) = form.before() else {
        return;
    };
    match destination(s, &agent, work, kind) {
        Some(Destination::Work(work)) => {
            let work = work.clone();
            crate::dialog::work::open_item(s, &agent, &work, tx);
        }
        Some(Destination::Ask(ask)) => {
            let ask = ask.to_owned();
            crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
        }
        None => return,
    }
    tx.instant();
}
