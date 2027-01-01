//! Connects the shared model choice to the picker’s reads and the window’s gate.

use std::{rc::Rc, time::Instant};

use alfonso_core::gate::{ModelPick, ModelPickAnswer, ModelPickToken};
use alfonso_core::panes::model_dialog as names;
use alfonso_core::wire::head_model::{Billing, Selection};
use alfonso_core::wire::model_change::{Moment, Target};
use alfonso_core::wire::transcript::{Key, NextModel};
use model_change::{
    About, AskId, ButtonId, Choosing, CostsAnswer, Does, Facts, Model, Pays, Sheet, Turn,
};
use rune::Tx;

use super::{Dialog, model};
use crate::shown::Shown;
use crate::source::agent_dialogs::{self, CostsRead};
use crate::source::quick_sessions::{deletes::Asked, models};
use crate::source::reach::{ChatDestination, QuickReached};
use crate::state::{App, WindowId};

mod view;
#[cfg(test)]
tests_in! { dialogs: mod pictures; }
pub(crate) use view::{draw, fonso_row, pending_frame, quick_row};

const EXPIRED: &str = "That press took too long. Press again to change the model.";

#[derive(Clone)]
pub(super) enum For {
    Fonso {
        agent: String,
        destination: ChatDestination,
        runner: String,
        picker: String,
    },
    Quick {
        asked: Asked,
        link: QuickReached,
    },
}

impl For {
    fn target(&self) -> Target<'_> {
        match self {
            Self::Fonso { agent, .. } => Target::Fonso(agent),
            Self::Quick { asked, .. } => Target::QuickSession(&asked.shown.row.id),
        }
    }

    fn key(&self) -> Option<Key> {
        match self {
            Self::Fonso { destination, .. } => destination.at.key.clone(),
            Self::Quick { asked, .. } => Some(asked.shown.chat.listed()),
        }
    }

    fn current(&self, s: &App, which: WindowId) -> Option<Selection> {
        match self {
            Self::Fonso {
                agent,
                destination,
                runner,
                ..
            } => {
                if *destination != ChatDestination::of(&s.data, agent) {
                    return None;
                }
                let details = crate::shown::ShownBy::of(&s.data.details, agent);
                let (now_runner, model) = names::hosted(details, agent)?;
                (now_runner == runner).then(|| model.clone())
            }
            Self::Quick { asked, link } => {
                if !asked.stands(s, which)
                    || !models::offered(s, &asked.shown)
                    || !models::link(s, &asked.shown).is_some_and(|now| now.same_route(link))
                    || models::change(s, &asked.shown).is_some_and(|(_, state)| state.is_pending())
                {
                    return None;
                }
                models::current(s, &asked.shown).cloned()
            }
        }
    }

    fn gate_pick(&self, picked: Selection) -> ModelPick {
        let scope = match self {
            Self::Fonso { destination, .. } => format!("{destination:?}"),
            Self::Quick { link, .. } => link.model_scope(),
        };
        ModelPick::new(scope, self.target(), picked)
    }

    fn about(&self, s: &App) -> About {
        match self {
            Self::Fonso { agent, .. } => {
                About::Fonso(s.agent(agent).map_or_else(String::new, |a| a.name.clone()))
            }
            Self::Quick { .. } => About::ThisChat,
        }
    }

    fn paired(&self) -> Option<&str> {
        match self {
            Self::Fonso { destination, .. } => destination.at.place.fingerprint(),
            Self::Quick { link, .. } => link.conn.paired_fingerprint(),
        }
    }
}

fn to_shared(model: &Selection) -> model_change::Selection {
    model_change::Selection {
        provider: model.provider.clone(),
        model: model.model.clone(),
        variant: model.variant.clone(),
        service_tier: model.service_tier.clone(),
    }
}

fn to_wire(model: model_change::Selection) -> Selection {
    Selection {
        provider: model.provider,
        model: model.model,
        variant: model.variant,
        service_tier: model.service_tier,
    }
}

fn next_model(model: &NextModel) -> Selection {
    Selection {
        provider: model.provider.clone(),
        model: model.model.clone(),
        variant: model.variant.clone(),
        service_tier: model.service_tier.clone(),
    }
}

/// A saved selection can lead the running model. While the chat reports an
/// outstanding change, the model beside its message box is the running one.
pub(crate) fn running_model(s: &App, key: &Key) -> Option<Selection> {
    let now = s.data.chat_now(key)?;
    now.in_turn()
        .then_some(now.model_change.as_ref()?)
        .map(|change| to_wire(change.running.clone()))
}

pub(crate) fn fonso_running_model(s: &App, agent: &str) -> Option<Selection> {
    let key = s.data.chat_of(agent)?;
    let running = running_model(s, &key)?;
    fonso_entry_agrees(s, agent, &key, &running).then_some(running)
}

fn fonso_entry_agrees(s: &App, agent: &str, chat: &Key, running: &Selection) -> bool {
    let details = crate::shown::ShownBy::of(&s.data.details, agent);
    if details.moved_from(agent).is_none() {
        return true;
    }
    let Some((_, saved)) = names::hosted(details, agent) else {
        return false;
    };
    if !s.data.model_entry_is_current(agent, chat) {
        return false;
    }
    if running.same_as(saved) {
        return true;
    }
    // A copy of the previous chat can still name its running model. When the
    // new chat names a change to the saved selection, use its running side
    // only if it isn't the selection we already know was left behind.
    if !details.entry_confirmed(agent)
        && details
            .previous_models(agent)
            .any(|old| running.same_as(old))
    {
        return false;
    }
    s.data
        .chat_model_inputs(agent)
        .1
        .is_some_and(|next| next_model(&next).same_as(saved))
}

fn named(s: &App, selection: &Selection) -> Model {
    let name = names::chat_model_name(Some(selection), None, "", &s.data.model_names)
        .unwrap_or_else(|| alfonso_core::wire::model_names::made_of_id(&selection.model));
    let words = names::chat_model(Some(selection), None, "", &s.data.model_names)
        .map_or_else(|| name.clone(), |label| label.words);
    Model {
        name,
        full: model_change::Shown {
            language: model_change::Language::English,
            pieces: vec![sentences::Piece::Words(words)],
        },
        selection: to_shared(selection),
    }
}

fn facts(
    s: &App,
    key: Option<&Key>,
    about: About,
    current: &Selection,
    picked: &Selection,
    pays: &Pays,
) -> Facts {
    let now = key.and_then(|key| s.data.chat_now(key));
    let turn = now.as_ref().map_or(Turn::None, |now| now.turn_to_change());
    let running = now.as_ref().and_then(|now| {
        now.model_change
            .as_ref()
            .filter(|_| turn != Turn::None)
            .map(|change| to_wire(change.running.clone()))
            .or_else(|| now.model.as_ref().map(next_model))
    });
    Facts {
        language: model_change::Language::English,
        about,
        turn,
        picked: named(s, picked),
        current: named(s, running.as_ref().unwrap_or(current)),
        pays: pays.clone(),
    }
}

pub(super) fn pays(billing: Option<Billing>) -> Pays {
    match billing {
        Some(Billing::Subscription) => Pays::Plan(None),
        Some(Billing::PayPerToken) => Pays::ByUse(None),
        _ => Pays::Unknown,
    }
}

pub(crate) struct Choice {
    id: u64,
    version: u64,
    picker: Option<(u64, u64)>,
    target: For,
    picked: Selection,
    facts: Facts,
    waiting: Option<model_change::ModelChange>,
    choosing: Choosing,
    token: Option<ModelPickToken>,
    pressed_at: Option<Instant>,
    ask: Option<AskId>,
    reveal: Option<Instant>,
    sheet: Option<Sheet>,
    intent: Option<(ButtonId, Selection, Moment)>,
}

impl Choice {
    fn button_operation(&self, model: Selection, moment: &Moment) -> alfonso_core::gate::Operation {
        let mut operation = self.target.gate_pick(model).operation(moment);
        // A confirmation for a button belongs to the particular cost answer
        // that was drawn, even if a later sheet offers the same model again.
        operation.target = format!("{:?}", (operation.target, self.id, self.version));
        operation
    }

    fn shown(&self, s: &App, which: WindowId) -> bool {
        match self.picker {
            Some(picker) => model::picker_stamp(s, which) == Some(picker),
            None => matches!(&*s.windows.get(which).dialog, Some(Dialog::ModelMoment)),
        }
    }

    fn sheet(&mut self, s: &mut App, which: WindowId) {
        self.sheet = self.choosing.sheet(&view::around(s, self.target.paired()));
        if self.sheet.as_ref().is_some_and(|sheet| {
            !sheet
                .lines
                .iter()
                .any(|line| line.kind == model_change::LineKind::Reading)
        }) {
            self.token = None;
            s.windows.get_mut(which).gate.drop_model_pick();
        }
    }

    fn read(&mut self, s: &mut App, id: AskId, tx: &mut Tx) {
        self.ask = Some(id);
        self.reveal = Some(crate::gate::now(s) + model_change::OPENS_AFTER);
        let conn = match &self.target {
            For::Quick { link, .. } => Some(link.conn.clone()),
            For::Fonso { .. } => None,
        };
        agent_dialogs::model_costs(s, self.target.target(), conn, &self.picked, self.id, id);
        tx.wake_after(model_change::OPENS_AFTER);
        if !s.data.agent_dialogs.replies.is_empty() {
            tx.wake_after(std::time::Duration::ZERO);
        }
    }
}

/// A pick at rest keeps the picker’s existing immediate write. Only a chat
/// with a turn to consider starts a cost read here.
pub(super) fn pick(
    s: &mut App,
    target: For,
    picked: Selection,
    pays: Pays,
    control: &'static str,
    reviewed: Option<Rc<model::Reviewed>>,
    tx: &mut Tx,
) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(current) = target.current(s, which) else {
        return true;
    };
    let facts = facts(
        s,
        target.key().as_ref(),
        target.about(s),
        &current,
        &picked,
        &pays,
    );
    if facts.turn == Turn::None {
        return false;
    }
    leave(s, which);
    let gate_pick = target.gate_pick(picked.clone());
    if let Some(reviewed) = reviewed {
        use crate::source::screen_reader::{self, Target};
        let still_drawn = reviewed.clone();
        let operation = gate_pick.operation(&Moment::Unspecified);
        let current = move |s: &App, which: WindowId| {
            still_drawn.current(s, which).map(|_| operation.clone())
        };
        screen_reader::pick_model(
            s,
            tx,
            control,
            reviewed.summary(s),
            Target::new(current, move |data, _| reviewed.arrived(data)),
            gate_pick,
            move |s, tx, token| start(s, which, target, picked, facts, token, tx),
        );
    } else if let Some(token) = s.authorizes_model_pick(control, gate_pick, tx) {
        start(s, which, target, picked, facts, token, tx);
    }
    true
}

fn start(
    s: &mut App,
    which: WindowId,
    target: For,
    picked: Selection,
    facts: Facts,
    token: ModelPickToken,
    tx: &mut Tx,
) {
    let (choosing, does) = Choosing::pick(facts.clone());
    let mut choice = Choice {
        id: super::next_opening(),
        version: 0,
        picker: model::picker_stamp(s, which),
        target,
        picked,
        facts,
        waiting: None,
        choosing,
        token: Some(token),
        pressed_at: Some(crate::gate::now(s)),
        ask: None,
        reveal: None,
        sheet: None,
        intent: None,
    };
    if let Does::Read(id) = does {
        choice.read(s, id, tx);
        *s.windows.get_mut(which).model_moment = Some(Box::new(choice));
    }
}

pub(super) fn leave(s: &mut App, which: WindowId) {
    let window = s.windows.get_mut(which);
    if Shown::peek(&window.model_moment).is_some() {
        *window.model_moment = None;
    }
    window.gate.drop_model_pick();
}

fn open_pending(
    s: &mut App,
    target: For,
    change: &model_change::ModelChange,
    picked: &Selection,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    let Some(current) = target.current(s, which) else {
        return;
    };
    let key = target.key();
    if !key
        .as_ref()
        .and_then(|key| s.data.chat_now(key))
        .is_some_and(|now| {
            now.model_change.as_ref() == Some(change)
                && now.model.as_ref().map(next_model).as_ref() == Some(picked)
        })
    {
        return;
    }
    let facts = facts(
        s,
        key.as_ref(),
        target.about(s),
        &current,
        picked,
        &Pays::Unknown,
    );
    let (choosing, does) = Choosing::waiting(change.clone(), facts.clone());
    let mut choice = Choice {
        id: super::next_opening(),
        version: 0,
        picker: None,
        target,
        picked: picked.clone(),
        facts,
        waiting: Some(change.clone()),
        choosing,
        token: None,
        pressed_at: None,
        ask: None,
        reveal: None,
        sheet: None,
        intent: None,
    };
    choice.sheet(s, which);
    if choice.sheet.is_none() {
        return;
    }
    s.open_dialog(which, Dialog::ModelMoment);
    if let Some(Does::Read(id)) = does {
        choice.read(s, id, tx);
    }
    *s.windows.get_mut(which).model_moment = Some(Box::new(choice));
    tx.instant();
}

pub(super) fn visible(s: &App, which: WindowId) -> bool {
    s.windows
        .get(which)
        .model_moment
        .as_ref()
        .is_some_and(|choice| choice.sheet.is_some() && choice.shown(s, which))
}

pub(super) fn sent(s: &App, opening: u64) -> Option<WindowId> {
    s.windows.ids().into_iter().find(|which| {
        Shown::peek(&s.windows.get(*which).model_moment)
            .as_ref()
            .is_some_and(|c| c.id == opening)
    })
}

fn cancel(s: &mut App, which: WindowId, tx: &mut Tx) {
    leave(s, which);
    super::close_now(s, tx);
}

fn dispatch(
    s: &mut App,
    which: WindowId,
    target: &For,
    model: Selection,
    moment: Moment,
    tx: &mut Tx,
) {
    match target {
        For::Fonso {
            agent,
            runner,
            picker,
            destination,
            ..
        } => model::send(
            s,
            which,
            agent_dialogs::ModelChange {
                opening: picker.clone(),
                agent: agent.clone(),
                runner: runner.clone(),
                to: model,
                moment,
                destination: destination.clone(),
                quota: None,
            },
            tx,
        ),
        For::Quick { asked, link } => {
            if let Some(link) = models::change_link(s, tx, asked, link)
                && let Some(number) = models::send_at(s, &asked.shown, link, &model, &moment, tx)
            {
                super::choose_model::note_sent(s, which, number, tx);
            }
        }
    }
}

fn automatic(
    s: &mut App,
    which: WindowId,
    mut choice: Box<Choice>,
    does: Does,
    answer: ModelPickAnswer<'_>,
    tx: &mut Tx,
) {
    match does {
        Does::Read(id) => {
            choice.read(s, id, tx);
            choice.sheet(s, which);
            *s.windows.get_mut(which).model_moment = Some(choice);
        }
        Does::Close => cancel(s, which, tx),
        Does::Send {
            model,
            model_from,
            model_basis,
        } => {
            let model = to_wire(model);
            let pick = choice.target.gate_pick(model.clone());
            if let (Some(token), Some(moment)) = (
                choice.token.take(),
                Moment::from_parts(model_from, model_basis),
            ) && s.consumes_model_pick(which, token, &pick, &moment, answer)
            {
                dispatch(s, which, &choice.target, model, moment, tx);
            } else {
                let expired = choice.pressed_at.is_some_and(|at| {
                    crate::gate::now(s).duration_since(at) > alfonso_core::gate::EXPIRY
                });
                if let Some(panel) = model::panel_mut(s, which) {
                    panel.edit_picks(|picker, _| {
                        picker.stands(false, expired.then(|| EXPIRED.into()))
                    });
                    crate::ui::focus(tx, model::LIST);
                }
            }
            leave(s, which);
            tx.instant();
        }
    }
}

fn update(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    let Some(choice) = Shown::peek(&s.windows.get(which).model_moment).as_ref() else {
        return false;
    };
    if !choice.shown(s, which) {
        leave(s, which);
        return true;
    }
    let waiting_is_current = choice.waiting.as_ref().is_none_or(|old| {
        choice
            .target
            .key()
            .as_ref()
            .and_then(|key| s.data.chat_now(key))
            .is_some_and(|now| {
                now.model_change.as_ref() == Some(old)
                    && now.model.as_ref().map(next_model) == Some(choice.picked.clone())
            })
    });
    let Some(current) = choice
        .target
        .current(s, which)
        .filter(|_| waiting_is_current)
    else {
        cancel(s, which, tx);
        return true;
    };
    let now = facts(
        s,
        choice.target.key().as_ref(),
        choice.target.about(s),
        &current,
        &choice.picked,
        &choice.facts.pays,
    );
    let reveal = choice.reveal.is_some_and(|at| crate::gate::now(s) >= at);
    if now == choice.facts && !reveal {
        return false;
    }
    let Some(mut choice) = s.windows.get_mut(which).model_moment.take() else {
        return false;
    };
    if reveal {
        choice.reveal = None;
        choice.choosing.slow();
    }
    if now != choice.facts {
        if choice.intent.take().is_some() {
            // The input gate may have asked for another press. That press
            // cannot use the operation from the earlier facts.
            cancel(s, which, tx);
            return true;
        }
        choice.facts = now.clone();
        if let Some(does) = choice.choosing.facts(now) {
            choice.version += 1;
            automatic(s, which, choice, does, ModelPickAnswer::TurnEnded, tx);
            return true;
        }
    }
    choice.version += 1;
    let first = choice.sheet.is_none();
    choice.sheet(s, which);
    if first && choice.sheet.is_some() {
        crate::ui::focus(tx, super::SURFACE);
    }
    *s.windows.get_mut(which).model_moment = Some(choice);
    true
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    update(s, s.windows.id_of(tx.window_key()), tx)
}

pub(super) fn answered(
    s: &mut App,
    which: WindowId,
    opening: u64,
    ask: AskId,
    reply: CostsRead,
    tx: &mut Tx,
) -> bool {
    update(s, which, tx);
    let window = s.windows.get_mut(which);
    if !Shown::peek(&window.model_moment)
        .as_ref()
        .is_some_and(|c| c.id == opening && c.ask == Some(ask))
    {
        return false;
    }
    let Some(mut choice) = window.model_moment.take() else {
        return false;
    };
    choice.ask = None;
    choice.reveal = None;
    choice.version += 1;
    if choice.intent.take().is_some() {
        // A press on an offered action can wait for confirmation while
        // the cost read is still under way. Its answer invalidates the intent.
        if choice.picker.is_none() {
            cancel(s, which, tx);
        } else {
            leave(s, which);
            crate::ui::focus(tx, model::LIST);
        }
        return true;
    }
    let (shared, answer) = match &reply {
        CostsRead::Answer(body) => {
            let raw = choice.target.target().result(body).filter(|bytes| {
                let Some(costs) = model_change::Costs::read(bytes) else { return false };
                let latest = match &choice.facts.turn {
                    Turn::Running { run_id } | Turn::WaitingForLimit { run_id, .. } => run_id.as_deref(),
                    Turn::None => None,
                };
                !matches!((latest, costs.run_id.as_deref()), (Some(latest), Some(read)) if latest != read)
                    && costs.model.is_none_or(|model| model.provider == choice.picked.provider && model.model == choice.picked.model)
            });
            (
                raw.map_or(CostsAnswer::Lost, CostsAnswer::Answer),
                ModelPickAnswer::Costs(body),
            )
        }
        CostsRead::NotOffered => (CostsAnswer::NotOffered, ModelPickAnswer::CostsNotOffered),
        CostsRead::Lost => (CostsAnswer::Lost, ModelPickAnswer::CostsNotOffered),
    };
    if let Some(does) = choice.choosing.costs(ask, shared) {
        automatic(s, which, choice, does, answer, tx);
    } else {
        let first = choice.sheet.is_none();
        choice.sheet(s, which);
        if first && choice.sheet.is_some() {
            crate::ui::focus(tx, super::SURFACE);
        }
        *s.windows.get_mut(which).model_moment = Some(choice);
    }
    true
}

fn press(s: &mut App, id: u64, version: u64, button: ButtonId, control: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    update(s, which, tx);
    let window = s.windows.get_mut(which);
    if !Shown::peek(&window.model_moment)
        .as_ref()
        .is_some_and(|c| c.id == id && c.version == version)
    {
        return;
    }
    let Some(mut choice) = window.model_moment.take() else {
        return;
    };
    let does = match &choice.intent {
        Some((act, _, _)) if *act == button => None,
        Some(_) if matches!(button, ButtonId::Cancel | ButtonId::Close) => Some(Does::Close),
        Some(_) => None,
        None => choice.choosing.press(button),
    };
    match does {
        Some(Does::Send {
            model,
            model_from,
            model_basis,
        }) => {
            let Some(moment) = Moment::from_parts(model_from, model_basis) else {
                cancel(s, which, tx);
                return;
            };
            choice.intent = Some((button, to_wire(model), moment));
        }
        Some(other) => {
            choice.version += 1;
            automatic(s, which, choice, other, ModelPickAnswer::AtRest, tx);
            return;
        }
        None => {}
    }
    if let Some((act, model, moment)) = &choice.intent
        && *act == button
        && s.allows(control, &choice.button_operation(model.clone(), moment), tx)
    {
        dispatch(s, which, &choice.target, model.clone(), moment.clone(), tx);
        if choice.picker.is_none() {
            cancel(s, which, tx);
        } else {
            leave(s, which);
        }
    } else {
        *s.windows.get_mut(which).model_moment = Some(choice);
    }
    tx.instant();
}
