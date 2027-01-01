use subc_client_rs::RouteTargetPin;

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ChoiceMode {
    Quiet,
    Pressed,
    Legacy,
}

#[derive(Clone)]
pub(super) struct ChoiceRead {
    mode: ChoiceMode,
    at: AccessAt,
    process: Option<(u64, RouteTargetPin)>,
}

impl ChoiceRead {
    pub(super) fn due(
        data: &Data,
        followed: &Followed,
        ability: &str,
        at: &AccessAt,
        mode: ChoiceMode,
    ) -> Self {
        let process = Self::process(data, at).cloned();
        let legacy =
            matches!(at, AccessAt::Here) && process.is_some() && data.ability_choices_legacy;
        let fallback = followed
            .choices_fallback
            .get(ability)
            .is_some_and(|read| &read.at == at && read.process == process);
        let mode = if mode == ChoiceMode::Quiet && (legacy || fallback) {
            ChoiceMode::Legacy
        } else {
            mode
        };
        Self {
            mode,
            at: at.clone(),
            process,
        }
    }

    fn process<'a>(data: &'a Data, at: &AccessAt) -> Option<&'a (u64, RouteTargetPin)> {
        let process = data.ability_choices_process.as_ref()?;
        (matches!(at, AccessAt::Here) && data.sign_ins_transport_epoch == Some(process.0))
            .then_some(process)
    }

    pub(super) fn request(&self, agent: &str, ability: &str) -> Request {
        if self.mode == ChoiceMode::Quiet {
            abilities_wire::quiet_choices(agent, ability)
        } else {
            abilities_wire::choices(agent, ability)
        }
    }

    pub(super) fn start(self, s: &mut App, agent: String, ability: String, number: u64) {
        if let AccessAt::Paired(at) = &self.at {
            paired::read_choices(s, agent, ability, number, at.clone(), self);
            return;
        }
        let request = self.request(&agent, &ability);
        #[cfg(test)]
        if let Some(calls) = &mut s.data.agent_dialogs.calls {
            let reply = calls(request.op(), request.params().clone());
            let apply = move |data: &mut Data| self.land(data, &agent, &ability, number, reply);
            match &mut s.data.agent_dialogs.held_choices {
                Some(held) => held.push(Box::new(apply)),
                None => apply(&mut s.data),
            }
            return;
        }
        let pin = (self.mode == ChoiceMode::Legacy)
            .then(|| self.process.clone())
            .flatten();
        read_bound(
            s,
            &agent,
            true,
            |conn| async move {
                if let (Conn::Here(consumer), Some((epoch, pin))) = (&conn, pin) {
                    if consumer.current_epoch() != epoch {
                        return None;
                    }
                    let (target, identity, body) =
                        alfonso_core::wire::request(request.op(), request.params());
                    return Some(
                        consumer
                            .call_with_target_pin(target, identity, pin, body, request.options())
                            .await,
                    );
                }
                Some(
                    conn.call(request.op(), request.params(), request.options())
                        .await,
                )
            },
            move |data, agent, result| {
                if let Some(result) = result {
                    self.land(data, agent, &ability, number, result);
                }
            },
        );
    }

    pub(super) fn land(
        self,
        data: &mut Data,
        agent: &str,
        ability: &str,
        number: u64,
        reply: Result<Vec<u8>, CallError>,
    ) {
        let unsupported =
            self.mode == ChoiceMode::Quiet && abilities_wire::rejects_quiet_choices(&reply);
        let same_process = Self::process(data, &self.at) == self.process.as_ref();
        if unsupported && same_process && self.process.is_some() {
            data.ability_choices_legacy = true;
        }
        Shown::apply(&mut data.configurations, |held| {
            let Some(followed) = held.reads.get_mut(agent).filter(|followed| {
                followed.abilities_at.as_ref() == Some(&self.at)
                    && followed.choices_in_flight.get(ability) == Some(&number)
            }) else {
                return false;
            };
            if unsupported {
                // Retry from the poll so a refusal arriving on a different
                // tab can't prompt there. Recheck the process before retrying.
                followed.choices_in_flight.remove(ability);
                followed.choices_due.insert(ability.to_owned());
                if same_process {
                    followed.choices_fallback.insert(ability.to_owned(), self);
                }
                return true;
            }
            let reply = abilities_wire::choices_reply(reply);
            if self.mode == ChoiceMode::Quiet && reply == Err(AbilityRefusal::SetupNeeded) {
                land_choice_state(followed, ability, number, ChoicesRead::SetupNotAsked)
            } else {
                land_choices(followed, ability, number, reply)
            }
        });
    }
}
