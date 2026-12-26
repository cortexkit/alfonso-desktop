use super::*;
use alfonso_chat::list::shared::{Entry, Held as List};
use alfonso_core::wire::quick_chat::listed_session;

type Permit = tokio::sync::OwnedSemaphorePermit;

pub(super) struct Driver<'a> {
    pub now: f64,
    pub live: Option<&'a Live>,
    pub reached: Option<&'a Reached>,
    /// Whether the call is a quick session's.
    pub quick: bool,
    /// Each Alfonso's command rows, which an open shell call picks its own
    /// row from.
    pub shells: &'a crate::source::shells::Held,
    /// The link the reads sent now go over.
    pub route: super::Route,
    /// Whether the window shows the call's page, and it can still change.
    pub in_sight: bool,
    #[cfg(test)]
    pub calls: Option<&'a mut Vec<Recorded>>,
}

pub(super) struct Input<'a> {
    pub id: &'a CallId,
    pub ordinal: Option<u64>,
    pub part: &'a transcript::Part,
    pub runs: bool,
    /// The call's entry in the chat's list, which has what is recorded of it.
    pub entry: Option<&'a Entry>,
}

impl<'a> Input<'a> {
    /// `list` is the list of the chat that `held` is in.
    pub fn of(held: &'a call::Held<'a>, list: Option<&'a List>) -> Self {
        Self {
            entry: list.and_then(|list| list.entry(held.entry)),
            id: &held.id,
            ordinal: held.message.ordinal,
            part: held.part,
            runs: held.runs,
        }
    }
}

pub(super) enum Demand<'a> {
    /// The call the window shows (`shown`), or the one it steps to and
    /// shows once it can be drawn.
    Foreground { shown: bool },
    Ahead {
        budget: &'a ReadAhead,
        launch: bool,
        read_message: bool,
    },
}

impl Driver<'_> {
    pub fn can_prefetch(&self) -> bool {
        #[cfg(test)]
        if self.calls.is_some() {
            return true;
        }
        self.reached.is_some()
    }

    fn start<T, E, F>(&self, permit: Option<Permit>, read: impl FnOnce(Conn) -> F) -> Pending<T, E>
    where
        T: Send + 'static,
        E: From<&'static str> + Send + 'static,
        F: std::future::Future<Output = Answer<(T, usize), E>> + Send + 'static,
    {
        let (Some(live), Some(reached)) = (self.live, self.reached) else {
            let why = match self.quick {
                true => crate::source::quick_sessions::look::UNAVAILABLE,
                false => alfonso_core::wire::reconnect::THERE_IS_NO_LINK,
            };
            return Pending::Answer(Err(why.into()));
        };
        let future = read(reached.conn.clone());
        let (send, receive) = mpsc::channel();
        let wake = live.poll_waker();
        let task = live.runtime.spawn(async move {
            let started = Instant::now();
            let answer = future.await;
            if send.send((answer, started.elapsed().as_secs_f64())).is_ok() {
                wake();
            }
        });
        Pending::Reading(Job {
            live: Some(receive),
            task: Some(task),
            permit,
            #[cfg(test)]
            recorded: None,
        })
    }

    #[cfg(test)]
    fn record<T, E>(
        &mut self,
        permit: &mut Option<Permit>,
        record: impl FnOnce(mpsc::Sender<Answer<T, E>>) -> Recorded,
    ) -> Option<Pending<T, E>> {
        let calls = self.calls.as_deref_mut()?;
        let (send, receive) = mpsc::channel();
        calls.push(record(send));
        Some(Pending::Reading(Job {
            live: None,
            task: None,
            permit: permit.take(),
            recorded: Some((receive, self.now)),
        }))
    }

    pub fn context(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        reads: &mut Reads,
        held: Option<Arc<Part>>,
    ) -> bool {
        let mut changed = false;
        if matches!(reads.context, Pending::Queued) {
            if let Some(context) = held.or_else(|| cache.context(chat)) {
                reads.context = Pending::Answer(Ok(context));
                reads.context_cost = Some(Cost::Cache);
            } else {
                reads.context = self.read_context(chat);
                reads.context_cost =
                    matches!(reads.context, Pending::Answer(_)).then_some(Cost::Read(0.));
            }
            changed = true;
        }
        if let Some((bytes, cost)) = reads.context.take(self.now) {
            if let Pending::Answer(Ok(context)) = &reads.context {
                cache.keep_context(chat, context.clone(), bytes);
            }
            reads.context_cost = Some(cost);
            changed = true;
        }
        changed
    }

    fn read_context(&mut self, chat: &Key) -> Pending<Arc<Part>> {
        #[cfg(test)]
        if let Some(pending) = self.record(&mut None, |sender| {
            Recorded::Context(Request::Context(chat.clone()), sender)
        }) {
            return pending;
        }
        let key = chat.clone();
        self.start(None, move |conn| async move {
            plan_view::fetch_sized(&conn, &key.0, listed_session(&key), Row::ToolDefinitions)
                .await
                .map(|(part, bytes)| (Arc::new(part), bytes))
        })
    }

    pub fn exact(
        &mut self,
        chat: &Key,
        id: &str,
        ordinal: u64,
        permit: Option<Permit>,
    ) -> Pending<ExactMessage, ReadError> {
        #[cfg(test)]
        let mut permit = permit;
        #[cfg(test)]
        if let Some(pending) = self.record(&mut permit, |send| {
            Recorded::Exact(Request::Exact(chat.clone(), ordinal, id.to_owned()), send)
        }) {
            return pending;
        }
        let (key, id) = (chat.clone(), id.to_owned());
        self.start(permit, |conn| async move {
            transcript::fetch_exact_sized(&conn, &key, ordinal, &id).await
        })
    }

    /// Reads the open call's whole message once more. What the dialog shows
    /// stays until the new answer lands.
    pub(super) fn exact_again(
        &mut self,
        chat: &Key,
        id: &CallId,
        ordinal: Option<u64>,
        reads: &mut Reads,
    ) {
        if let Some(ordinal) = ordinal {
            reads.exact_job = Some(self.exact(chat, &id.message, ordinal, None));
        }
    }

    pub(super) fn page(&mut self, read: &Read, permit: Option<Permit>) -> Pending<Vec<u8>> {
        #[cfg(test)]
        let mut permit = permit;
        #[cfg(test)]
        if let Some(pending) = self.record(&mut permit, |send| {
            Recorded::Page(Request::Page(read.clone()), send)
        }) {
            return pending;
        }
        let read = read.clone();
        self.start(permit, |conn| async move {
            read.fetch(&conn).await.map(|bytes| (bytes, 0))
        })
    }

    /// With a budget, every wire request takes its own permit. While a
    /// destination is loading, still collect answers for neighbours that
    /// remain in range, but don't launch more work for them yet.
    pub fn call(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        input: Input<'_>,
        reads: &mut Reads,
        demand: Demand<'_>,
    ) -> Result<bool, transcript::NotReadable> {
        let mut changed = false;
        let Input {
            id,
            ordinal,
            part,
            runs,
            entry,
        } = input;
        changed |= entry.is_some_and(|entry| reads.take_entry(chat, entry));
        reads.unstored = ordinal.is_none();
        let (ahead, launch, read_message, shown) = match demand {
            Demand::Foreground { shown } => (None, true, true, Some(shown)),
            Demand::Ahead {
                budget,
                launch,
                read_message,
            } => (Some(budget), launch, read_message, None),
        };
        // Without a number the message isn't stored, and there is nothing to
        // read until it is.
        if launch
            && read_message
            && reads.exact.is_none()
            && let Some(ordinal) = ordinal
        {
            let permit = ahead.and_then(ReadAhead::try_start);
            if ahead.is_none() || permit.is_some() {
                reads.exact = Some(ExactRead::Reading);
                reads.exact_job = Some(self.exact(chat, &id.message, ordinal, permit));
                reads
                    .measurements
                    .set(Op::OccipitalTranscriptPage, Cost::Pending);
                changed = true;
            }
        }
        if let Some(job) = reads.exact_job.as_mut() {
            let timing = job.take(self.now);
            if matches!(job, Pending::Answer(_))
                && let Some(Pending::Answer(answer)) = reads.exact_job.take()
            {
                let (size, cost) = timing.unwrap_or((0, Cost::Read(0.)));
                reads.measurements.set(Op::OccipitalTranscriptPage, cost);
                match answer {
                    Ok(exact) => {
                        if ahead.is_none()
                            && matches!(part, transcript::Part::Tool { tool, .. } if aft::is_bash(tool))
                        {
                            log_shell_note(&exact);
                        }
                        reads.exact = Some(ExactRead::answered(Ok(exact)));
                        reads.exact_size = Some(size);
                        reads.published = false;
                    }
                    Err(ReadError::Failed(reason)) => {
                        if reads.exact_message().is_none() {
                            reads.exact = Some(ExactRead::answered(Err(reason)));
                        }
                    }
                    Err(ReadError::NotReadable(refusal)) => return Err(refusal),
                }
                if let Some(shell) = &mut reads.shell {
                    shell.finish_refresh();
                }
                changed = true;
            }
        }
        reads
            .pages
            .retain(|_, pending| !matches!(pending, Pending::Queued));
        let mut finished = Vec::new();
        for (read, pending) in &mut reads.pages {
            let cost = pending
                .take(self.now)
                .map_or(Cost::Read(0.), |(_, cost)| cost);
            if matches!(pending, Pending::Answer(_)) {
                finished.push((read.clone(), cost));
            }
        }
        for (read, cost) in finished {
            if let Some(Pending::Answer(answer)) = reads.pages.remove(&read) {
                reads.measurements.page(&read, cost);
                reads.land_page(cache, chat, &read, answer.map(Arc::from));
                changed = true;
            }
        }
        if let Some(shown) = shown
            && let Some(call) = tool_display::Call::of(part)
        {
            changed |= self.opened_page(cache, chat, call, reads, shown);
        } else if launch && let Some(call) = tool_display::Call::of(part) {
            for read in page::reads(&reads.display, chat, &call) {
                if reads.attempted.contains(&read) {
                    continue;
                }
                if let Some(bytes) = cache.page(chat, &read) {
                    reads.land_page(cache, chat, &read, Ok(bytes));
                    reads.measurements.page(&read, Cost::Cache);
                } else {
                    let permit = ahead.and_then(ReadAhead::try_start);
                    if ahead.is_some() && permit.is_none() {
                        break;
                    }
                    let mut job = self.page(&read, permit);
                    // A missing connection answers immediately, with no waker.
                    if let Pending::Answer(answer) = &mut job {
                        let answer = std::mem::replace(answer, Ok(Vec::new()));
                        reads.measurements.page(&read, Cost::Read(0.));
                        reads.land_page(cache, chat, &read, answer.map(Arc::from));
                    } else {
                        reads.pages.insert(read.clone(), job);
                        reads.measurements.page(&read, Cost::Pending);
                    }
                }
                reads.attempted.insert(read);
                changed = true;
            }
        }
        reads.publish(cache, chat, (id, part, runs));
        Ok(changed)
    }

    pub fn shell(
        &mut self,
        input: Input<'_>,
        chat: &Key,
        reads: &mut Reads,
        local: bool,
        agent: Option<&str>,
    ) -> bool {
        let Input {
            id, ordinal, part, ..
        } = input;
        // A bash call that AFT moved to the background has a result text (the
        // hand-off) while its shell still runs: its state comes from AFT's
        // record and the live shell, never from the runner's status. Any
        // other bash call follows the row of its own command, which says how
        // the command went whatever the runner says of the call.
        let Some(launch) = shell::plan(chat, id, part, reads) else {
            return reads.shell.take().is_some();
        };
        let launch = launch.map(str::to_owned);
        let has_result =
            launch.is_none() && rules::result_text(id, part, reads.exact.as_ref()).is_some();
        let was_page = reads
            .shell
            .as_ref()
            .and_then(shell::Following::page_target)
            .is_some();
        if reads.shell.is_none() || was_page {
            reads.shell = shell::begin(chat, id, part, reads.exact.as_ref(), launch.as_deref());
        }
        let Some(shell) = &mut reads.shell else {
            return was_page;
        };
        let changed = self.poll_shell(shell, local, agent);
        if launch.is_some() || has_result {
            // Nothing more on an ended row changes what the call holds.
            shell.stop_ended_watch();
        }
        if reads.exact_job.is_none()
            && let Some(ordinal) = ordinal
            && shell.refresh_due(has_result)
        {
            shell.mark_refresh();
            // Keep the previous answer visible until the read for the ended shell lands.
            reads.exact_job = Some(self.exact(chat, &id.message, ordinal, None));
        }
        changed || was_page
    }

    pub fn page_shell(
        &mut self,
        reads: &mut Reads,
        target: alfonso_core::wire::shells::Target,
        local: bool,
        agent: Option<&str>,
    ) -> bool {
        let replaced =
            reads.shell.as_ref().and_then(shell::Following::page_target) != Some(&target);
        if replaced {
            reads.shell = Some(shell::Following::for_page(target));
        }
        let shell = reads.shell.as_mut().unwrap();
        let changed = self.poll_shell(shell, local, agent);
        shell.stop_ended_watch();
        changed || replaced
    }

    fn poll_shell(
        &mut self,
        shell: &mut shell::Following,
        local: bool,
        agent: Option<&str>,
    ) -> bool {
        let live = self
            .live
            .filter(|_| local)
            .and_then(|live| Some((live, live.here_conn()?)));
        shell.poll(
            self.shells,
            &live,
            agent,
            local,
            #[cfg(test)]
            self.calls.as_deref_mut(),
        )
    }
}
