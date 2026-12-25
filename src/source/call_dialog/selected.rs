use super::driver::Demand;
use super::*;

use alfonso_core::{
    step_log::ExactReads,
    wire::transcript::{Message, NotReadable, Transcript},
};

type Stored<'a> = (CallId, &'a Message, &'a transcript::Part);

pub(super) struct Poll<'a, 'b> {
    pub driver: &'a mut Driver<'b>,
    pub cache: &'a mut Cache,
    pub ahead: &'a ReadAhead,
    pub exact_steps: &'a ExactReads,
    pub chat: &'a Key,
    pub held: Option<&'a Transcript>,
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
        found: Option<Stored<'_>>,
        tx: &mut Tx,
    ) -> Result<bool, NotReadable> {
        let mut changed = false;
        let mut ready = false;
        let (now, zone) = self.view_clock;
        if let Some(step) = &mut opened.pending_step {
            let (ordinal, part) = self
                .held
                .and_then(|held| step.id.find(&held.messages))
                .map_or((None, &step.part), |(message, part)| {
                    (message.ordinal, part)
                });
            let input = Input {
                id: &step.id,
                ordinal,
                part,
            };
            self.driver.call(
                self.cache,
                self.chat,
                input,
                &mut step.reads,
                Demand::Foreground { shown: false },
            )?;
            let drawable = if step.refresh {
                step.reads.ready(self.chat, part)
            } else {
                step.reads
                    .ready_to_draw(self.chat, &step.id, part, now, zone)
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
        } else if let Some((id, message, part)) = found.as_ref() {
            let followed = self
                .held
                .and_then(|held| held.messages.last())
                .is_some_and(|last| last.message_id != message.message_id);
            if opened.reads.output_may_be_stored(message, followed) {
                self.driver
                    .exact_again(self.chat, id, message.ordinal, &mut opened.reads);
            }
            changed |= self.driver.call(
                self.cache,
                self.chat,
                Input {
                    id,
                    ordinal: message.ordinal,
                    part,
                },
                &mut opened.reads,
                Demand::Foreground { shown: true },
            )?;
            ready = opened.reads.ready_to_draw(self.chat, id, part, now, zone);
        } else if opened.reads.unstored {
            // A call the chat holds only as it streams in is drawn from
            // what the stream holds; no read of it is coming to wait for.
            ready = opened
                .reads
                .ready_to_draw(self.chat, &opened.id, &opened.part, now, zone);
        }
        if opened.pending_step.is_none() {
            // Only a call that can be drawn starts a live shell watch. A
            // shell that ends may need one more exact read for its output.
            let current = self.held.and_then(|held| opened.stored(held));
            let (id, ordinal, part) = current
                .as_ref()
                .map_or((&opened.id, None, &opened.part), |(id, message, part)| {
                    (id, message.ordinal, *part)
                });
            if let Some(target) = opened.page_shell() {
                changed |=
                    self.driver
                        .page_shell(&mut opened.reads, target, self.local, self.agent);
            } else {
                changed |= self.driver.shell(
                    Input { id, ordinal, part },
                    self.chat,
                    &mut opened.reads,
                    self.local,
                    self.agent,
                );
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
        // After the reads above landed, and the watch's notices were heard,
        // so a notice naming the call is answered in this same poll.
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
            .map(|step| step.id.clone())
            .or_else(|| opened.stored(held).map(|(id, _, _)| id));
        let Some(selected) = selected else {
            return Ok(());
        };
        let neighbours = rules::neighbours(&held.messages, &selected);
        opened.ahead.retain(|(id, _)| neighbours.contains(id));
        // Take all available answers before asking for permits, so a later
        // neighbour cannot leave an earlier one waiting on a finished read.
        for (id, slot) in &mut opened.ahead {
            if let Some(reads) = slot
                && let Some((message, part)) = id.find(&held.messages)
            {
                self.driver.call(
                    self.cache,
                    self.chat,
                    Input {
                        id,
                        ordinal: message.ordinal,
                        part,
                    },
                    reads,
                    Demand::Ahead {
                        budget: self.ahead,
                        launch: false,
                        read_message: false,
                    },
                )?;
                if reads.ready(self.chat, part) {
                    *slot = None;
                }
            }
        }
        if !launch {
            return Ok(());
        }
        for id in neighbours {
            let Some((message, part)) = id.find(&held.messages) else {
                continue;
            };
            let index = match opened
                .ahead
                .iter()
                .position(|(existing, _)| *existing == id)
            {
                Some(index) => index,
                None => {
                    let exact = self.exact_steps.of(self.chat, &id.message).cloned();
                    let (reads, _) = Reads::prepare_cached(self.cache, exact, self.chat, &id, part);
                    opened.ahead.push((id.clone(), Some(reads)));
                    opened.ahead.len() - 1
                }
            };
            let slot = &mut opened.ahead[index].1;
            let Some(reads) = slot else { continue };
            if reads.exact.is_none() && reads.exact_job.is_none() {
                // A nearer call may just have loaded this same message.
                reads.seed_whole(self.cache, self.chat, &id, part);
            }
            self.driver.call(
                self.cache,
                self.chat,
                Input {
                    id: &id,
                    ordinal: message.ordinal,
                    part,
                },
                reads,
                // The selected call already asks for its whole message.
                // Neighbours in it can request their own pages, but not a
                // second copy of the message while the reader holds it.
                Demand::Ahead {
                    budget: self.ahead,
                    launch: true,
                    read_message: id.message != selected.message,
                },
            )?;
            if reads.ready(self.chat, part) {
                *slot = None;
            }
        }
        Ok(())
    }
}
