//! The Alfonso pane: whose group this is and how it is doing.
//!
//! The measured pane chooses the placement of its name, state and needs.
//! After the head is laid out, the remaining height chooses the detail lines.

use crate::model::{Agent, AgentState, Model, ago};

/// Below this height the pane is a single line.
const ONE_LINE: f32 = 84.;

/// Below this width the state and the count of asks and approvals sit under
/// the name, so the name keeps the room it needs.
const NARROW: f32 = 300.;

/// The width at which the state chip can keep its age without squeezing the
/// project line in the inline form or the status in the strip.
const WITH_AGE: f32 = 380.;

/// How the pane lays out who the Alfonso is and how it is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Creature, name, state, status and needs in one row.
    Strip,
    /// Creature and name with project, then a separate state and needs row.
    Stacked,
    /// Creature, name with project, and state and needs in a single head.
    Inline,
}

/// The pane's form and whether its state chip is short (without the age).
/// Before the first measurement, draw the full inline form.
pub fn form(size: Option<[f32; 2]>) -> (Form, bool) {
    let Some([w, h]) = size else {
        return (Form::Inline, false);
    };
    let form = if h < ONE_LINE {
        Form::Strip
    } else if w < NARROW {
        Form::Stacked
    } else {
        Form::Inline
    };
    (form, (NARROW..WITH_AGE).contains(&w))
}

/// The heights and gap in points of the detail lines.
#[derive(Clone, Copy)]
pub struct LineSizes {
    pub status: f32,
    pub model: f32,
    pub gap: f32,
}

/// How many lines of nonblank status fit in `room`, the height measured below
/// the head, at most three, and whether a nonblank model line fits below them.
/// Only whole lines show, so none is cut in half, and the status comes first:
/// when not one line of it fits, the model's line doesn't show either.
pub fn fit(room: f32, status: &str, model: &str, sizes: LineSizes) -> (usize, bool) {
    let has_status = !status.trim().is_empty();
    let lines = if has_status {
        ((room / sizes.status).floor().max(0.) as usize).min(3)
    } else {
        0
    };
    if has_status && lines == 0 {
        return (0, false);
    }
    let used = if lines > 0 {
        lines as f32 * sizes.status + sizes.gap
    } else {
        0.
    };
    (
        lines,
        room - used >= sizes.model && !model.trim().is_empty(),
    )
}

/// The line under the name: the project the Alfonso works in, and the
/// program that runs it where that is known. An Alfonso in no project has
/// the program alone, with nothing to separate it from.
pub fn place_words(agent: &Agent) -> String {
    if agent.harness.is_empty() {
        return agent.project.clone();
    }
    let harness = crate::model::harness_name(&agent.harness);
    if agent.project.is_empty() {
        harness
    } else {
        format!("{} \u{b7} {harness}", agent.project)
    }
}

/// The model line under the status.
pub fn model_words(agent: &Agent) -> String {
    // A partial read leaves the last values on screen. Say so instead of
    // showing the model as if the row were current.
    agent
        .unreadable_note()
        .unwrap_or_else(|| agent.model.clone())
}

/// How many asks and approvals of `agent` wait on the person, for the
/// pane's count. `None` when nothing waits, so no count is drawn.
pub fn needs_count(model: &Model, agent: &str) -> Option<usize> {
    let count = model.needs(agent);
    (count > 0).then_some(count)
}

/// How the state chip reads, which a front end turns into its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateTone {
    /// In the Alfonso's own colour, with a dot.
    Working,
    Waiting,
    Quiet,
}

/// The chip beside an Alfonso's name: what it is doing, in words.
pub struct StateChip {
    pub text: String,
    pub tone: StateTone,
}

/// What an Alfonso is doing: working, waiting on something by its own
/// account, idle, or when it last ran a step. What waits on the person is
/// never here: separate ask and approval counts say that, so a fleet where
/// most Alfonsos wait on the person doesn't repeat it on every card.
pub fn state_chip(agent: &Agent, now: i64, short: bool) -> Option<StateChip> {
    let (word, tone) = match agent.state {
        AgentState::Working => ("Working", StateTone::Working),
        AgentState::Waiting => ("Waiting", StateTone::Waiting),
        // The only signal for an unknown Alfonso is the time of its last
        // model step, if Entorhinal has identified its session. The short
        // chip has no room for that time.
        AgentState::Unknown if agent.since == 0 || short => return None,
        AgentState::Unknown => ("Last step", StateTone::Quiet),
        AgentState::Idle => ("Idle", StateTone::Quiet),
    };
    let text = if short {
        word.to_string()
    } else {
        format!("{word} \u{b7} {}", ago(now, agent.since))
    };
    Some(StateChip { text, tone })
}

/// The words of [`state_chip`] alone, where no chip is drawn, such as the
/// list of Alfonsos to mention.
pub fn state_words(agent: &Agent, now: i64, short: bool) -> Option<String> {
    state_chip(agent, now, short).map(|chip| chip.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_uses_the_measured_height_and_width() {
        assert_eq!(form(None), (Form::Inline, false));
        assert_eq!(form(Some([760., 83.])), (Form::Strip, false));
        assert_eq!(form(Some([299., 84.])), (Form::Stacked, false));
        assert_eq!(form(Some([300., 84.])), (Form::Inline, true));
        assert_eq!(form(Some([379., 83.])), (Form::Strip, true));
        assert_eq!(form(Some([380., 84.])), (Form::Inline, false));
    }

    #[test]
    fn only_whole_lines_of_the_status_show_and_the_model_only_below_them() {
        let sizes = LineSizes {
            status: 18.,
            model: 15.,
            gap: 6.,
        };
        let details = |room, status| fit(room, status, "the model", sizes);
        // Room for two lines of status, but not the model below them.
        assert_eq!(details(42., "a status"), (2, false));
        // Taller: three lines, then the model too.
        assert_eq!(details(80., "a status"), (3, true));
        // No status: the model has the room.
        assert_eq!(details(42., ""), (0, true));
        // Too short for a whole line: nothing, not even the model.
        assert_eq!(details(17., "a status"), (0, false));
        assert_eq!(details(74., "a status"), (3, false));
        assert_eq!(details(75., "a status"), (3, true));
        assert_eq!(details(15., "  \n"), (0, true));
        assert_eq!(details(200., "a status"), (3, true));
        assert_eq!(fit(80., "a status", " \t", sizes), (3, false));
    }

    #[test]
    fn the_place_line_only_adds_a_separator_when_it_names_the_harness() {
        let mut agent = Model::sample(0).agents[0].clone();
        agent.project = "bakery-orders".into();
        agent.harness.clear();
        assert_eq!(place_words(&agent), "bakery-orders");
        agent.harness = "OpenCode".into();
        assert_eq!(place_words(&agent), "bakery-orders · OpenCode");
        agent.project.clear();
        assert_eq!(place_words(&agent), "OpenCode");
    }

    #[test]
    fn a_partial_read_replaces_the_model_line() {
        let mut agent = Model::sample(0).agents[0].clone();
        agent.model = "opus 4.x · max".into();
        agent.unreadable.clear();
        assert_eq!(model_words(&agent), "opus 4.x · max");
        agent.unreadable = vec!["board".into(), "asks".into()];
        assert_eq!(
            model_words(&agent),
            concat!(
                crate::module_name!(PREFRONTAL),
                " couldn’t read its board and asks just now."
            )
        );
    }

    #[test]
    fn the_needs_count_only_shows_when_something_waits() {
        let mut model = Model::sample(0);
        model.asks.clear();
        let id = model.agents[0].id.clone();
        model.agents[0].pending = Some(0);
        assert_eq!(needs_count(&model, &id), None);
        model.agents[0].pending = Some(2);
        assert_eq!(needs_count(&model, &id), Some(2));
    }

    #[test]
    fn the_state_chip_says_what_an_alfonso_does_not_what_waits_on_you() {
        let now = 1_800_000_000_000;
        let model = Model::sample(now);
        // An idle Alfonso with asks waiting reads as idle; its count says the
        // rest.
        let mut agent = model
            .agents
            .iter()
            .find(|a| model.needs(&a.id) > 0)
            .expect("a sample Fonso with asks")
            .clone();
        agent.state = AgentState::Idle;
        agent.since = now - 120_000;
        assert_eq!(
            state_words(&agent, now, false).as_deref(),
            Some("Idle · 2m")
        );
        assert_eq!(state_words(&agent, now, true).as_deref(), Some("Idle"));
        assert_eq!(
            state_chip(&agent, now, false).unwrap().tone,
            StateTone::Quiet
        );
        agent.state = AgentState::Working;
        assert_eq!(state_words(&agent, now, true).as_deref(), Some("Working"));
        assert_eq!(
            state_chip(&agent, now, true).unwrap().tone,
            StateTone::Working
        );
        agent.state = AgentState::Waiting;
        assert_eq!(
            state_words(&agent, now, false).as_deref(),
            Some("Waiting · 2m")
        );
        assert_eq!(
            state_chip(&agent, now, false).unwrap().tone,
            StateTone::Waiting
        );
        // Nothing says what it does: only when it last ran a step, which
        // needs its time, so a short chip says nothing.
        agent.state = AgentState::Unknown;
        assert_eq!(
            state_words(&agent, now, false).as_deref(),
            Some("Last step · 2m")
        );
        assert_eq!(
            state_chip(&agent, now, false).unwrap().tone,
            StateTone::Quiet
        );
        assert_eq!(state_words(&agent, now, true), None);
        // Nor when it never ran a step.
        agent.since = 0;
        assert_eq!(state_words(&agent, now, false), None);
    }
}
