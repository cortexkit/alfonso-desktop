use super::driver::Demand;
use super::*;

use alfonso_chat::list::shared::Held as List;
use alfonso_core::{step_log::ExactReads, wire::transcript::NotReadable};

use crate::dialog::call::Held;

pub(super) struct Poll<'a, 'b> {
    pub driver: &'a mut Driver<'b>,
    pub cache: &'a mut Cache,
    pub ahead: &'a ReadAhead,
    pub exact_steps: &'a ExactReads,
    pub chat: &'a Key,
    /// The part of the chat the dialog reads.
    pub held: Option<&'a Messages>,
    /// All that is held of the chat.
    pub list: Option<&'a List>,
    pub local: bool,
    pub agent: Option<&'a str>,
    pub view_clock: (u64, alfonso_core::clock::Zone),
    /// Whether the call the View shows may have its page's named reads.
    pub named: super::named_reads::Plan,
}

impl Poll<'_, '_> {
    pub fn opened(
        &mut self,
        opened: &mut call::Opened,
        found: Option<Held<'_>>,
        tx: &mut Tx,
    ) -> Result<bool, NotReadable> {
        let mut changed = false;
        let mut ready = false;
        let (now, zone) = self.view_clock;
        if let Some(step) = &mut opened.pending_step {
            let current = self.held.and_then(|held| Held::of(held, &step.entry));
            let input = match &current {
                Some(held) => Input::of(held, self.list),
                None => Input {
                    id: &step.id,
                    ordinal: None,
                    part: &step.part,
                    runs: step.runs,
                    entry: None,
                },
            };
            let called = (input.id, input.part, input.runs);
            self.driver.call(
                self.cache,
                self.chat,
                input,
                &mut step.reads,
                Demand::Foreground { shown: false },
            )?;
            let drawable = if step.refresh {
                step.reads.ready(self.chat, called.1)
            } else {
                step.reads.ready_to_draw(self.chat, called, now, zone)
            };
            if drawable {
                let step = opened.pending_step.take().unwrap();
                if !step.refresh
                    || step
                        .reads
                        .exact_message()
                        .is_some_and(|exact| exact.unavailable.is_none())
                {
                    opened.show_step(step);
                }
                changed = true;
                ready = true;
            }
        } else {
            if let Some(held) = &found {
                let message = held.message;
                let followed = self
                    .held
                    .and_then(|held| held.all().last())
                    .is_some_and(|last| last.message_id != message.message_id);
                if opened.reads.output_may_be_stored(message, followed) {
                    self.driver.exact_again(
                        self.chat,
                        &held.id,
                        message.ordinal,
                        &mut opened.reads,
                    );
                }
            }
            let input = match &found {
                Some(held) => Input::of(held, self.list),
                // What was asked before the chat lost the call still lands.
                None => Input {
                    id: &opened.id,
                    ordinal: None,
                    part: &opened.part,
                    runs: opened.runs,
                    entry: None,
                },
            };
            let called = (input.id, input.part, input.runs);
            changed |= self.driver.call(
                self.cache,
                self.chat,
                input,
                &mut opened.reads,
                Demand::Foreground { shown: true },
            )?;
            ready = opened.reads.ready_to_draw(self.chat, called, now, zone);
            let has_ended = !called.2;
            if opened.ran && has_ended && !opened.reads.reads_the_result() {
                opened.ran = false;
                changed = true;
            }
        }
        if opened.pending_step.is_none() {
            // Only a call that can be drawn starts a live shell watch. A
            // shell that ends may need one more exact read for its output.
            let current = self.held.and_then(|held| opened.held(held));
            if let Some(target) = opened.page_shell() {
                changed |=
                    self.driver
                        .page_shell(&mut opened.reads, target, self.local, self.agent);
            } else {
                let input = match &current {
                    Some(held) => Input::of(held, self.list),
                    None => Input {
                        id: &opened.id,
                        ordinal: None,
                        part: &opened.part,
                        runs: opened.runs,
                        entry: None,
                    },
                };
                changed |=
                    self.driver
                        .shell(input, self.chat, &mut opened.reads, self.local, self.agent);
            }
        }
        if ready {
            if let Some(visit) = opened.visit.take() {
                changed |= visit.progress();
                visit.finish(
                    self.driver.now,
                    &opened.reads.measurements,
                    opened.reads.context_cost,
                );
            }
        } else if let Some(visit) = &mut opened.visit {
            changed |= visit.wait(tx);
        }
        // After the reads above landed and the call's entry was looked at, so a
        // change of it is answered in this same poll.
        changed |= self
            .driver
            .named_reads(&mut opened.reads, std::mem::take(&mut self.named), tx);
        self.prefetch(opened, ready)?;
        Ok(changed)
    }

    fn prefetch(&mut self, opened: &mut call::Opened, launch: bool) -> Result<(), NotReadable> {
        let Some(held) = self
            .held
            .filter(|_| self.local && self.driver.can_prefetch())
        else {
            opened.ahead.clear();
            return Ok(());
        };
        let selected = opened
            .pending_step
            .as_ref()
            .map(|step| step.entry.as_str())
            .or(opened.entry());
        let Some(selected) = selected.and_then(|entry| held.call(entry)) else {
            return Ok(());
        };
        let own = selected.message.message_id.as_str();
        let neighbours = held.neighbours(selected.entry).near;
        opened
            .ahead
            .retain(|(entry, _)| neighbours.contains(&entry.as_str()));
        // Take all available answers before asking for permits, so a later
        // neighbour cannot leave an earlier one waiting on a finished read.
        for (entry, slot) in &mut opened.ahead {
            if let Some(reads) = slot
                && let Some(call) = Held::of(held, entry)
            {
                self.driver.call(
                    self.cache,
                    self.chat,
                    Input::of(&call, self.list),
                    reads,
                    Demand::Ahead {
                        budget: self.ahead,
                        launch: false,
                        read_message: false,
                    },
                )?;
                if reads.ready(self.chat, call.part) {
                    *slot = None;
                }
            }
        }
        if !launch {
            return Ok(());
        }
        for entry in neighbours {
            let Some(call) = Held::of(held, entry) else {
                continue;
            };
            let (id, part) = (&call.id, call.part);
            let index = match opened
                .ahead
                .iter()
                .position(|(existing, _)| existing == entry)
            {
                Some(index) => index,
                None => {
                    let exact = self.exact_steps.of(self.chat, &id.message).cloned();
                    let listed = self.list.and_then(|list| list.entry(entry));
                    let call = (id, part, listed);
                    let (reads, _) = Reads::prepare_cached(self.cache, exact, self.chat, call);
                    opened.ahead.push((entry.to_owned(), Some(reads)));
                    opened.ahead.len() - 1
                }
            };
            let slot = &mut opened.ahead[index].1;
            let Some(reads) = slot else { continue };
            if reads.exact.is_none() && reads.exact_job.is_none() {
                // A nearer call may just have loaded this same message.
                reads.seed_whole(self.cache, self.chat, id, part);
            }
            self.driver.call(
                self.cache,
                self.chat,
                Input::of(&call, self.list),
                reads,
                // The selected call already asks for its whole message.
                // Neighbours in it can request their own pages, but not a
                // second copy of the message while the reader holds it.
                Demand::Ahead {
                    budget: self.ahead,
                    launch: true,
                    read_message: id.message != own,
                },
            )?;
            if reads.ready(self.chat, part) {
                *slot = None;
            }
        }
        Ok(())
    }
}
