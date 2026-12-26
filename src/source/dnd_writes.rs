//! Run an authorized hold write once, then take its answer on the
//! window thread. The fleet status watch, not a write's reply, shows the hold.

use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use alfonso_core::dnd::{HoldKind, Refused, Sleep, personal_layer};
use alfonso_core::model::{Agent, DndLayer, Model};
use alfonso_core::wire::dnd::{self, Change, Done, Failure};
use rune::Tx;

use super::reach::{Away, WritePlace};
use super::screen_reader::{self, Target};
use super::{Data, Live};
use crate::shown::{Change as Changed, Shown, ShownBy};
use crate::state::{App, WindowId};

pub(crate) type WakeReply = Result<Done, Failure>;

#[cfg(test)]
pub(crate) type WakeCalls =
    Box<dyn FnMut(alfonso_core::wire::Op, serde_json::Value, mpsc::Sender<WakeReply>)>;

/// A send's press already authorized both the clear and the message. Give
/// the clear only the time left before the message must go out independently.
pub(crate) fn wake_for_send(
    s: &mut App,
    agent: &str,
    until: Instant,
) -> Option<Receiver<WakeReply>> {
    s.data.keep_dnd_refusal(agent, HoldKind::Sleep, None);
    if s.data.write_place(agent) == WritePlace::Here
        && s.data
            .health
            .known_unreachable(&s.data.link, alfonso_core::wire::PREFRONTAL)
    {
        return None;
    }
    #[cfg(test)]
    if let Some(calls) = &mut s.data.dnd_wake_calls {
        let (reply, receive) = mpsc::channel();
        calls(Change::Wake.op(), Change::Wake.params(agent), reply);
        return Some(receive);
    }
    s.live.as_ref()?.wake_for_send(&mut s.data, agent, until)
}

/// The person picked `change` for the Fonso `agent`, in its rail menu or
/// in the command list, which has closed. Their own pointer or keyboard
/// sends it at once; any other press first asks the computer check, and
/// the same change goes once that is confirmed, while the Fonso and its
/// hold of that kind are still as the press found them
/// ([`screen_reader::perform`]). A picked time was worked out before this
/// call and is never worked out again: a confirmation that comes after it
/// has passed sends it as picked, and Agent Coordination refuses it.
pub(crate) fn pick(s: &mut App, tx: &mut Tx, reviewed: &Reviewed, change: Change) {
    // Clicks are counted as one run for each kind of hold, so the second
    // click of a double click on that kind's times does nothing.
    let press = s.press_kind(change.hold().label(), tx);
    if reviewed.kind != change.hold() || !reviewed.holds(&s.data, &s.model) {
        return;
    }
    let agent = reviewed.agent.clone();
    let reviewed = reviewed.clone();
    let (control, summary) = checked(change);
    let place = reviewed.place.clone();
    if matches!(place, WritePlace::Waiting(_)) {
        return;
    }
    let operation = place.operation(None, change.operation(&agent));
    let mut seen = versions(&s.data);
    let arrived = reviewed.clone();
    let arrival = move |data: &Data, _: &Model| {
        let versions = versions(data);
        if versions == seen {
            return true;
        }
        seen = versions;
        arrived.arrived(data)
    };
    let shown = place.clone();
    let current = move |s: &App, _: WindowId| {
        (reviewed.holds(&s.data, &s.model) && s.data.write_place(&reviewed.agent) == shown)
            .then(|| operation.clone())
    };
    screen_reader::perform(
        s,
        tx,
        control,
        summary.into(),
        press,
        Target::new(current, arrival),
        move |s, _| send(s, &agent, change, &place),
    );
}

/// The name the input gate logs a refused press by, and the words the
/// computer check asks with, for each change. Neither names the Alfonso
/// or the time picked: both reach places outside the window.
fn checked(change: Change) -> (&'static str, &'static str) {
    match change {
        Change::Set(_) => (
            "agent-dnd-set",
            "Turn on Do not disturb for the selected Fonso",
        ),
        Change::Clear => (
            "agent-dnd-clear",
            "Turn off Do not disturb for the selected Fonso",
        ),
        Change::Sleep(_) => ("agent-sleep", "Put the selected Fonso to sleep"),
        Change::Wake => ("agent-wake", "Wake the selected Fonso"),
    }
}

/// Sends `change` for `agent`, once, after its press passed the gate.
fn send(s: &mut App, agent: &str, change: Change, place: &WritePlace) {
    if change.hold() == HoldKind::Sleep {
        s.data.keep_dnd_refusal(agent, HoldKind::Sleep, None);
    }
    #[cfg(test)]
    if let Some(calls) = &mut s.data.dnd_calls {
        let answer = calls(change.op(), change.params(agent));
        s.data
            .finish_dnd(agent, change, dnd::outcome(change, answer));
        return;
    }

    if !s
        .live
        .as_ref()
        .is_some_and(|live| live.write_dnd(&mut s.data, agent, change, place))
    {
        s.data.finish_dnd(agent, change, Err(Failure::Unanswered));
    }
}

/// A choice in the menu or command list refers to the hold shown when the
/// list opened. A new hold may have the same label but a different end.
#[derive(Clone)]
pub(crate) struct Reviewed {
    agent: String,
    place: WritePlace,
    kind: HoldKind,
    name: String,
    binding: Option<u64>,
    away: Option<Away>,
    fleet_name: Option<String>,
    shown: Option<DndLayer>,
    // A missing status row differs from a row without this kind of hold.
    row: Option<Option<DndLayer>>,
}

impl Reviewed {
    pub(crate) fn new(data: &Data, shown: &Agent, kind: HoldKind) -> Self {
        let id = &shown.id;
        Self {
            agent: id.clone(),
            place: data.write_place(id),
            kind,
            name: shown.name.clone(),
            fleet_name: Shown::peek(&data.fleet).name(id).map(str::to_owned),
            binding: data.binding_number(id),
            away: data.away(id),
            shown: hold(kind, &shown.dnd).cloned(),
            row: row_hold(data, id, kind).map(|held| held.cloned()),
        }
    }

    pub(crate) fn matches(&self, agent: &str, kind: HoldKind) -> bool {
        self.agent == agent && self.kind == kind
    }

    fn holds(&self, data: &Data, model: &Model) -> bool {
        model.agent(&self.agent).is_some_and(|shown| {
            shown.name == self.name && hold(self.kind, &shown.dnd) == self.shown.as_ref()
        }) && self.arrived(data)
    }

    // A list or status update can arrive before the next model is built.
    fn arrived(&self, data: &Data) -> bool {
        let fleet = Shown::peek(&data.fleet);
        let name = fleet.name(&self.agent);
        let row = row_hold(data, &self.agent, self.kind);
        name == self.fleet_name.as_deref()
            && data.write_place(&self.agent) == self.place
            && (!fleet.read || name == Some(self.name.as_str()))
            && data.binding_number(&self.agent) == self.binding
            && data.away(&self.agent) == self.away
            && row == self.row.as_ref().map(Option::as_ref)
            && row.is_none_or(|held| held == self.shown.as_ref())
    }
}

fn hold(kind: HoldKind, layers: &[DndLayer]) -> Option<&DndLayer> {
    match kind {
        HoldKind::DoNotDisturb => personal_layer(layers),
        HoldKind::Sleep => Sleep::in_layers(layers).map(Sleep::layer),
    }
}

fn row_hold<'a>(data: &'a Data, agent: &str, kind: HoldKind) -> Option<Option<&'a DndLayer>> {
    ShownBy::peek(&data.residences)
        .rows
        .get(agent)
        .map(|row| hold(kind, &row.dnd_layers))
}

/// The versions of the stores a hold's press reads. While none has moved,
/// nothing the press found can have changed; one moving says only that
/// something in that store may have, maybe for another Alfonso.
fn versions(data: &Data) -> [u64; 3] {
    [
        Shown::version(&data.fleet),
        ShownBy::version(&data.residences),
        ShownBy::version(&data.bindings),
    ]
}

impl Live {
    fn wake_for_send(
        &self,
        data: &mut Data,
        agent: &str,
        until: Instant,
    ) -> Option<Receiver<WakeReply>> {
        let write = self.write_to(data, agent)?;
        let agent = agent.to_owned();
        let waker = self.out.waker.clone();
        let (reply, receive) = mpsc::channel();
        let task = self.runtime.spawn(async move {
            let options = subc_client_rs::CallOptions {
                timeout: until.saturating_duration_since(Instant::now()),
                ..alfonso_core::wire::call_options()
            };
            tokio::select! {
                // If the task first runs after the deadline, don't start a
                // clear after the message is already free to go out.
                biased;
                () = tokio::time::sleep_until(until.into()) => Err(Failure::Unanswered),
                answer = dnd::send(&write, &agent, Change::Wake, options) => answer,
            }
        });
        self.runtime.spawn(async move {
            let answer = task.await.unwrap_or(Err(Failure::Unanswered));
            let _ = reply.send(answer);
            waker();
        });
        Some(receive)
    }

    fn write_dnd(&self, data: &mut Data, agent: &str, change: Change, place: &WritePlace) -> bool {
        if data.write_place(agent) != *place {
            return false;
        }
        let Some(write) = self.write_to(data, agent) else {
            return false;
        };
        let from = write.conn().paired_fingerprint().map(str::to_owned);
        let (out, task, agent) = (
            self.out.clone(),
            self.runtime.handle().clone(),
            agent.to_owned(),
        );
        self.runtime.spawn(async move {
            let target = agent.clone();
            let answer = task
                .spawn(async move {
                    dnd::send(&write, &target, change, alfonso_core::wire::call_options()).await
                })
                .await
                .unwrap_or_else(|error| {
                    alfonso_core::log_line!("{}: the call stopped: {error}", change.hold().label());
                    Err(Failure::Unanswered)
                });
            out.change(move |data| data.finish_dnd_from(&agent, change, from, answer));
        });
        true
    }
}

impl Data {
    pub(crate) fn dnd_refusals(&self, agent: &str) -> &[Refused] {
        ShownBy::of(&self.dnd_refused, agent)
            .get(agent)
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn dnd_refusal_words(&self, agent: &Agent, refused: &Refused) -> String {
        let computer = self.move_computer_after(&agent.id, refused.from.as_deref());
        refused.words_on(&agent.name, computer.as_deref())
    }

    pub(crate) fn finish_dnd(
        &mut self,
        agent: &str,
        change: Change,
        answer: Result<Done, Failure>,
    ) {
        self.finish_dnd_from(agent, change, None, answer);
    }

    pub(crate) fn finish_dnd_from(
        &mut self,
        agent: &str,
        change: Change,
        from: Option<String>,
        answer: Result<Done, Failure>,
    ) {
        if answer == Err(Failure::Moved) {
            self.refresh_holder(agent);
        }
        let refused = answer
            .err()
            .map(|why| Refused { change, why, from })
            .filter(|refused| {
                // The fleet status watch may have confirmed the write before the reply arrived.
                !ShownBy::peek(&self.residences)
                    .rows
                    .get(agent)
                    .is_some_and(|row| refused.resolved_by(&row.dnd_layers))
            });
        self.keep_dnd_refusal(agent, change.hold(), refused);
    }

    pub(crate) fn keep_dnd_refusal(&mut self, agent: &str, kind: HoldKind, next: Option<Refused>) {
        ShownBy::apply_key(&mut self.dnd_refused, agent, |held| {
            let prev = held.get(agent).and_then(|refusals| {
                refusals
                    .iter()
                    .find(|refused| refused.change.hold() == kind)
            });
            if prev == next.as_ref() {
                return false;
            }
            let refusals = held.entry(agent.to_owned()).or_default();
            refusals.retain(|refused| refused.change.hold() != kind);
            refusals.extend(next);
            if refusals.is_empty() {
                held.remove(agent);
            }
            true
        });
    }

    pub(super) fn reconcile_dnd_writes(&mut self) {
        let rows = &ShownBy::peek(&self.residences).rows;
        ShownBy::apply(&mut self.dnd_refused, |held| {
            let mut cleared = Vec::new();
            held.retain(|agent, refusals| {
                let before = refusals.len();
                if let Some(row) = rows.get(agent) {
                    refusals.retain(|refused| !refused.resolved_by(&row.dnd_layers));
                }
                if refusals.len() != before {
                    cleared.push(agent.clone());
                }
                !refusals.is_empty()
            });
            Changed::Keys(cleared)
        });
    }
}
