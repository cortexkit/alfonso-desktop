use super::noting::look;
use super::retention::tool_keys;
use super::*;

#[cfg(feature = "test-support")]
impl Held {
    /// Begin an offline transcript watch on the page the window actually read.
    pub fn replay_from(page: &Page) -> Self {
        Self::from_page(page).expect("a nonempty, versioned replay page")
    }

    /// Keep the real watch's claim checks, message replacement and update order.
    /// Injecting decoded messages directly would skip the distinction between
    /// an append and a rewrite of the same step.
    pub fn replay_notice(&mut self, body: &[u8]) -> Vec<Update> {
        let claim = notice(body).expect("a readable transcript notice");
        assert!(claim.unreadable.is_empty(), "{:?}", claim.unreadable);
        let mut updates = Vec::new();
        *self = apply_claimed(self, &claim, &mut updates).expect("notice follows this page");
        updates
    }
}

impl Transcript {
    pub(super) fn simple_request_at(&self, before: Option<Before>) -> SimpleRequest {
        SimpleRequest {
            before,
            generation: self.generation,
            history_cut: self.history_cut,
            simple_cut: self.simple_cut,
        }
    }

    /// Lets go of what the older conversation holds of messages held in
    /// full now.
    fn drop_simple_overlaps(&mut self) {
        if self.simple.messages.is_empty() {
            return;
        }
        let oldest = self
            .messages
            .iter()
            .inspect(|_| look(1))
            .find_map(|m| m.ordinal);
        look(self.simple.messages.len());
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.simple.messages)
            .into_iter()
            .partition(|m| {
                self.place(&m.message_id).is_none()
                    && match (m.ordinal, oldest) {
                        (Some(ordinal), Some(oldest)) => ordinal < oldest,
                        _ => true,
                    }
            });
        self.simple.messages = kept;
        for row in &gone {
            self.noted.message(&row.message_id);
        }
        self.noted.rows_changed |= !gone.is_empty();
    }

    pub(super) fn apply(&mut self, update: Update) {
        self.apply_at(update, None);
    }

    /// Applies `update`, which the chat's follow gave, for an app that holds
    /// this one chat itself and needs no store of chats
    /// ([`super::Transcripts`]). `received` is when it arrived, in Unix
    /// milliseconds, or `None` when it came from a kept copy.
    ///
    /// Wake records aren't looked up here: a notice shows without its record.
    /// [`Update::NotReadable`] changes nothing. It means that the chat can't
    /// be read at all, and the app then lets go of it, as the store does.
    pub fn take_update(&mut self, update: Update, received: Option<i64>) {
        if !matches!(update, Update::NotReadable(_)) {
            self.apply_at(update, received);
        }
    }

    /// Applies `update` as its follow would, for the tests of the crates
    /// above.
    #[cfg(any(test, feature = "test-support"))]
    pub fn apply_alone(&mut self, update: Update) {
        self.apply(update);
    }

    /// What this copy of the chat stands on, for the tests of the crates
    /// above.
    #[cfg(any(test, feature = "test-support"))]
    pub fn held_copy(&self) -> Option<&super::Held> {
        self.held.as_ref()
    }

    pub(super) fn apply_at(&mut self, update: Update, received: Option<i64>) {
        self.noting(|chat| {
            if chat.stale_after_cut(&update) {
                return;
            }
            match update {
                Update::ClaimHistory(history) => history.apply(chat, received),
                update => chat.apply_admitted(update, received),
            }
        });
    }

    pub(super) fn apply_admitted(&mut self, update: Update, received: Option<i64>) {
        // Every facts reply repeats the running call. Only a different one
        // changes what the pane can show.
        if let Update::Running(running) = &update
            && *running == self.running
        {
            return;
        }
        if let Update::Unlocking { cause, diagnostic } = &update {
            if self.state == State::Unlocking(*cause) {
                return;
            }
            log_line!("{diagnostic}");
        }
        match &update {
            // These only change display replies or track what to read next.
            Update::Display(_)
            | Update::Running(_)
            | Update::LiveIds(_)
            | Update::Unwatched
            | Update::Held(_)
            | Update::NoticesListening
            | Update::NoticesNamed(_) => self.changed(),
            // Wake records and notices that came with a call are read before
            // the messages that need them are published, so publishing the
            // messages marks the change for the records too.
            Update::Page(_)
            | Update::Turns(_)
            | Update::Rewritten(_)
            | Update::Replaced(..)
            | Update::Older(_)
            | Update::SimpleOlder(_)
            | Update::Readable(_)
            | Update::Run(_)
            | Update::Sender(_)
            | Update::Activity(_)
            | Update::Model(_)
            | Update::Intake
            | Update::HostUnknown(_)
            | Update::Queued(_)
            | Update::Failed(_)
            | Update::Unlocking { .. } => self.content_changed(),
            Update::NotReadable(_) => unreachable!("a refusal drops the transcript"),
            Update::ClaimHistory(_) => unreachable!("a claim is applied with its history"),
            // Most notices repeat the round already held, and a pane needn't
            // be drawn again for that.
            Update::Fallback(round) => {
                if *round != self.fallback {
                    self.content_changed();
                }
            }
        }
        // A redraw or a new message can still see yesterday's idle flag.
        // Only a fresh activity or run report can confirm the idle interval.
        let reported_idle = match &update {
            Update::Activity(Activity::Idle) => true,
            Update::Page(page) => page.activity == Some(Activity::Idle),
            Update::Run(_) => self.in_turn() && self.activity == Some(Activity::Idle),
            _ => false,
        };
        self.apply_one(update, received);
        if reported_idle && !self.in_turn() && received.is_some() {
            self.idle_observed_at = received;
        }
        let (now, in_turn, calls_run) = (Instant::now(), self.in_turn(), self.calls_run());
        let finished = std::mem::take(&mut self.finished);
        // Replies are stored in the order they were written, so one the
        // stream no longer names never comes once a later one is stored: its
        // runner stopped before storing it. Latest first, to know that.
        let mut later_stored = self
            .live
            .as_ref()
            .is_some_and(|live| !self.copy_of(&live.message_id).is_empty());
        let mut kept: Vec<_> = finished
            .into_iter()
            .rev()
            .filter(|live| {
                let copy = self.copy_of(&live.message_id);
                let lost = later_stored && live.unconfirmed && copy.is_empty();
                // The next reply begins only once this one's calls have
                // ended. Their ends may have been told while nobody watched,
                // so nothing waits for them any more.
                let over = live.passed_at.is_some() && live.unconfirmed && !copy.is_empty();
                later_stored |= !copy.is_empty();
                !lost
                    && !over
                    && !live.landed(copy, calls_run)
                    && !live.unmatched(copy, in_turn, now)
            })
            .collect();
        kept.reverse();
        self.finished = kept;
        // While the stream is closed nothing moves on from the reply it was
        // writing, so its stored copy takes its place here.
        if self.left_at.is_some()
            && self
                .live
                .as_ref()
                .is_some_and(|live| live.landed(self.copy_of(&live.message_id), calls_run))
        {
            self.live = None;
        }
        let mut misplaced = std::mem::take(&mut self.misplaced);
        for live in self.live.iter().chain(&self.finished) {
            handover::log_misplaced(&mut misplaced, &[live], self.copy_of(&live.message_id));
        }
        self.misplaced = misplaced;
    }

    /// Whether the session is in a turn: busy, or its last run is still
    /// going.
    pub fn in_turn(&self) -> bool {
        self.activity == Some(Activity::Busy)
            || self
                .last_run
                .as_ref()
                .is_some_and(|run| run.state == "active")
    }

    /// Whether a call the display stream shows running can still be running
    /// on screen: the session is in a turn and its run isn't paused. A run
    /// paused on a call its provider holds says what it waits for instead
    /// ([`LastRun::awaits`]), and a watch opened after the pause gets no
    /// start for that call, so its time isn't counted at all.
    pub fn calls_run(&self) -> bool {
        self.in_turn()
            && !self
                .last_run
                .as_ref()
                .is_some_and(|run| run.state == "paused")
    }

    fn apply_one(&mut self, update: Update, received: Option<i64>) {
        if matches!(
            update,
            Update::Page(_)
                | Update::Older(_)
                | Update::SimpleOlder(_)
                | Update::Turns(_)
                | Update::Rewritten(_)
                | Update::Replaced(..)
                | Update::Held(_)
        ) {
            self.unsaved = true;
        }
        let calls_may_change = matches!(
            update,
            Update::Page(_)
                | Update::Older(_)
                | Update::Turns(_)
                | Update::Rewritten(_)
                | Update::Replaced(..)
                | Update::NoticesListening
        );
        self.learn_by_calls(update.rows());
        match update {
            Update::Page(page) => {
                self.learn_live_ids(&page.live_ids);
                for line in &page.unreadable {
                    log_line!("transcript: skipped a message this app cannot read, {line}");
                }
                self.state = if page.messages.is_empty() {
                    State::Empty(page.empty_reason)
                } else {
                    State::Live
                };
                self.turn_ends.at_version(page.version.as_deref());
                self.turn_ends.retain(&page.messages);
                self.turn_ends.learn(
                    page.turn_ends.as_ref(),
                    page.turn_said.as_ref(),
                    &page.messages,
                );
                self.replace_rows(page.messages);
                self.older = page.before;
                self.older_error = None;
                self.replace_last_run(page.last_run, received);
                self.model = page.model;
                self.fallback = page.fallback;
                self.running = page.running;
                self.sender = page.sender.unwrap_or_default();
                // Chat Views leaves `activity` out when a run started, ended
                // or paused between its last reading and this reply: it has
                // no reading, which is not the same as idle. The last
                // reading stands until the next one arrives on the watch.
                if page.activity.is_some() {
                    self.activity = page.activity;
                }
                self.intake = page.history_intake;
                self.host_unknown = page.host_unknown;
                self.queued = page.queued;
                if page.accepts.is_some() {
                    self.accepts = page.accepts;
                }
            }
            Update::Older(page) => {
                self.reading_older = false;
                self.learn_live_ids(&page.live_ids);
                for line in &page.unreadable {
                    log_line!("transcript: skipped a message this app cannot read, {line}");
                }
                // Only messages older than those held go before them, so a
                // page that overlaps what is held repeats nothing: a message
                // already held is left out, and so is a numbered one at or
                // past the oldest numbered message held. Unnumbered history
                // is always older than numbered.
                let oldest = self.messages.iter().find_map(|m| m.ordinal);
                let older: Vec<Message> = page
                    .messages
                    .into_iter()
                    .filter(|m| self.place(&m.message_id).is_none())
                    .filter(|m| match (m.ordinal, oldest) {
                        (Some(ordinal), Some(oldest)) => ordinal < oldest,
                        _ => true,
                    })
                    .collect();
                self.turn_ends.learn_older(
                    page.version.as_deref(),
                    page.turn_ends.as_ref(),
                    page.turn_said.as_ref(),
                    &older,
                );
                self.put_older(older);
                self.older = page.before;
                self.older_error = None;
                self.drop_simple_overlaps();
                // Older messages read from behind an empty newest page are
                // the transcript's first rows.
                if !self.messages.is_empty() && matches!(self.state, State::Empty(_)) {
                    self.state = State::Live;
                }
            }
            Update::SimpleOlder(page) => {
                for line in &page.unreadable {
                    log_line!("transcript: skipped a message this app cannot read, {line}");
                }
                let mut simple = std::mem::take(&mut self.simple);
                simple.reading = false;
                simple.error = None;
                simple.reads += 1;
                simple.at_start = page.before.is_none();
                simple.next = page.before;
                // Only rows older than everything held go before it, once.
                let oldest = simple
                    .messages
                    .iter()
                    .chain(&self.messages)
                    .find_map(|m| m.ordinal);
                let held: HashSet<_> = simple
                    .messages
                    .iter()
                    .map(|m| m.message_id.as_str())
                    .collect();
                let mut older: Vec<Message> = page
                    .messages
                    .into_iter()
                    .filter(|m| {
                        !held.contains(m.message_id.as_str()) && self.place(&m.message_id).is_none()
                    })
                    .filter(|m| match (m.ordinal, oldest) {
                        (Some(ordinal), Some(oldest)) => ordinal < oldest,
                        _ => true,
                    })
                    .collect();
                for row in &older {
                    self.noted.message(&row.message_id);
                }
                self.noted.rows_changed |= !older.is_empty();
                older.append(&mut simple.messages);
                simple.messages = older;
                self.simple = simple;
            }
            Update::Turns(turns) => {
                // A message still being written arrives again as it grows, so
                // a known id replaces the message rather than repeating it.
                for turn in turns {
                    self.put_row(turn);
                }
                self.state = State::Live;
            }
            Update::Rewritten(messages) => {
                // Held messages from the first rewritten one on are replaced;
                // what is held before it, unnumbered history included, stays.
                self.rewrite_rows(messages);
                self.drop_simple_overlaps();
                self.state = State::Live;
            }
            Update::Replaced(messages, older) => {
                self.turn_ends.clear();
                self.replace_rows(messages);
                self.older = older;
                self.state = State::Live;
            }
            Update::Display(display) => self.display(display),
            Update::LiveIds(ids) => self.learn_live_ids(&ids),
            Update::Readable(readable) => self.readable = readable,
            Update::Run(run) => self.replace_last_run(Some(run), received),
            Update::Sender(sender) => self.sender = sender,
            Update::Intake => self.intake = true,
            Update::HostUnknown(lost) => self.host_unknown = lost,
            Update::Queued(queued) => self.queued = queued,
            Update::Unwatched => self.unwatched(),
            Update::Activity(activity) => self.activity = Some(activity),
            Update::Model(model) => self.model = Some(model),
            Update::Fallback(round) => self.fallback = round,
            Update::Running(running) => self.running = running,
            Update::Held(held) => {
                if let Some(held) = &held
                    && self.turn_ends.at_version(Some(&held.version))
                {
                    self.content_changed();
                }
                self.held = held;
            }
            Update::NoticesListening => {
                // Notices may have ridden calls while nothing listened, so
                // every call held is read once more.
                self.notices_listening = true;
                self.notices_read.clear();
                self.notices_begun.clear();
                look(self.messages.len());
                self.calls_came = tool_keys(&self.messages).map(str::to_owned).collect();
            }
            Update::NoticesNamed(calls) => {
                for call in calls {
                    self.notices_read.remove(&call);
                    if !self.notices_due.contains(&call) {
                        self.notices_due.push(call);
                    }
                }
            }
            Update::Failed(reason) => self.state = State::Failed(reason),
            Update::Unlocking { cause, .. } => self.state = State::Unlocking(cause),
            Update::NotReadable(_) => unreachable!("a refusal drops the transcript"),
            Update::ClaimHistory(_) => unreachable!("a claim is applied with its history"),
        }
        // Each call held is read once while the watch listens, calls that
        // arrive later included.
        if self.notices_listening && calls_may_change {
            self.calls_came_due();
        }
    }

    /// Makes due each call that arrived and whose notices weren't read, and
    /// again each one a read was begun for that brought no answer, while it
    /// is still held.
    fn calls_came_due(&mut self) {
        let mut unread = Vec::new();
        let mut left = std::mem::take(&mut self.notices_begun);
        left.retain(|call| !self.notices_read.contains(call));
        // A read goes out for calls that just arrived, so they stand near
        // the end of the chat.
        for row in self.messages.iter().rev() {
            if left.is_empty() {
                break;
            }
            look(1);
            let calls: Vec<&str> = tool_keys(std::slice::from_ref(row))
                .filter(|call| left.remove(*call))
                .collect();
            unread.extend(calls.into_iter().rev().map(str::to_owned));
        }
        unread.reverse();
        unread.append(&mut self.calls_came);
        for call in unread {
            if !self.notices_read.contains(&call) && !self.notices_due.contains(&call) {
                self.notices_due.push(call);
            }
        }
        #[cfg(test)]
        for call in tool_keys(&self.messages) {
            assert!(
                self.notices_read.contains(call) || self.notices_due.iter().any(|due| due == call),
                "{call} is held, wasn't read and isn't due"
            );
        }
    }
}
