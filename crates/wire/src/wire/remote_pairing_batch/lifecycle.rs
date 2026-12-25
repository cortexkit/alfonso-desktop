use super::{Failure, Opened, Reply, Snapshot, State, Write};

/// The state of the last request of its kind.
#[derive(Debug, PartialEq)]
pub enum WriteStatus {
    /// No answer yet.
    Sending,
    /// The answer, or why no usable one arrived.
    Answered(Result<Reply, Failure>),
}

/// The one batch this app follows on this computer: the press that opened
/// it, its states as the watch reported them, and a cancel.
#[derive(Default)]
pub struct Batch {
    open: Option<(Write, WriteStatus)>,
    cancel: Option<(Write, WriteStatus)>,
    /// The batch's latest state, once its watch has reported one.
    pub snapshot: Option<Snapshot>,
    /// Why updates stopped before the batch ended, if they did.
    pub watch_failure: Option<Failure>,
    watch_generation: u64,
    watching: bool,
}

impl Batch {
    /// The open this app sent, with its answer once it came.
    pub fn open(&self) -> Option<&(Write, WriteStatus)> {
        self.open.as_ref()
    }

    /// The cancel this app sent, with its answer once it came.
    pub fn cancel(&self) -> Option<&(Write, WriteStatus)> {
        self.cancel.as_ref()
    }

    /// The batch the open answer named.
    pub fn opened(&self) -> Option<&Opened> {
        match &self.open {
            Some((_, WriteStatus::Answered(Ok(Reply::Opened(opened))))) => Some(opened),
            _ => None,
        }
    }

    pub fn batch_id(&self) -> Option<&str> {
        self.opened().map(Opened::batch_id)
    }

    /// Whether the batch is over: its last state came, or it never opened.
    pub fn ended(&self) -> bool {
        match &self.open {
            None => true,
            Some((_, WriteStatus::Sending)) => false,
            Some((_, WriteStatus::Answered(Err(_)))) => true,
            Some((_, WriteStatus::Answered(Ok(_)))) => self
                .snapshot
                .as_ref()
                .is_some_and(|s| matches!(s.state, State::Ended(_))),
        }
    }

    /// Whether a watch is open or being opened.
    pub fn watching(&self) -> bool {
        self.watching
    }

    /// Records an open as on its way. Refused while another batch this app
    /// opened is still under way: one batch at a time.
    pub fn begin_open(&mut self, write: Write) -> bool {
        if !self.ended() || !matches!(write.op(), crate::wire::Op::CallosumRemotePairingBatchOpen) {
            return false;
        }
        self.put_away();
        self.open = Some((write, WriteStatus::Sending));
        true
    }

    /// Records the open's answer; true when there is now a batch to watch.
    pub fn finish_open(&mut self, write: &Write, result: Result<Reply, Failure>) -> bool {
        match &mut self.open {
            Some((sent, status)) if sent == write && *status == WriteStatus::Sending => {
                let opened = matches!(result, Ok(Reply::Opened(_)));
                *status = WriteStatus::Answered(result);
                opened
            }
            _ => false,
        }
    }

    /// Records a cancel of the batch under way as on its way, once.
    pub fn begin_cancel(&mut self) -> Option<Write> {
        let batch_id = self.batch_id()?.to_owned();
        if self.ended() || matches!(self.cancel, Some((_, WriteStatus::Sending))) {
            return None;
        }
        let write = Write::Cancel { batch_id };
        self.cancel = Some((write.clone(), WriteStatus::Sending));
        Some(write)
    }

    pub fn finish_cancel(&mut self, write: &Write, result: Result<Reply, Failure>) {
        if let Some((sent, status)) = &mut self.cancel
            && sent == write
        {
            *status = WriteStatus::Answered(result);
        }
    }

    /// Starts following the batch. The number tells this watch from one that
    /// may still be delivering its last states.
    pub fn begin_watch(&mut self) -> Option<(u64, String)> {
        let batch_id = self.batch_id()?.to_owned();
        self.watch_generation += 1;
        self.watching = true;
        self.watch_failure = None;
        Some((self.watch_generation, batch_id))
    }

    /// Stops following without forgetting what the watch said.
    pub fn stop_watch(&mut self) {
        self.watch_generation += 1;
        self.watching = false;
    }

    /// Takes a state only from the watch still open and for this batch.
    pub fn apply(&mut self, generation: u64, snapshot: Snapshot) {
        if generation == self.watch_generation && self.batch_id() == Some(&snapshot.batch_id) {
            self.snapshot = Some(snapshot);
        }
    }

    /// Records why updates ended, if this is still the watch being followed.
    pub fn finish_watch(&mut self, generation: u64, result: Result<(), Failure>) {
        if self.watch_generation == generation {
            self.watching = false;
            self.watch_failure = result.err();
        }
    }

    /// Forgets the batch. Nothing is sent: a batch still under way goes on
    /// without this app following it.
    pub fn put_away(&mut self) {
        self.stop_watch();
        self.open = None;
        self.cancel = None;
        self.snapshot = None;
        self.watch_failure = None;
    }
}
