use std::{collections::HashMap, hash::Hash, sync::Arc};

use cortexkit_usage_steps::{Cause, StepRow, StepSource};

use super::{Health, history};

/// What was put on the request and what the provider actually reported are
/// independent. A missing report is not evidence that the request was served
/// at its requested speed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ServiceTiers {
    pub applied: Option<Arc<str>>,
    pub served: Option<Arc<str>>,
}

/// Only the facts a reader of the step feed uses. The store, charts and
/// step-log joins share one immutable step, even when a read updates it.
#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    text: Arc<Profile>,
    /// A reference, then a separator and message id if the host gave one.
    /// The byte offset, not the separator's value, identifies the boundary.
    ids: Box<str>,
    ref_len: usize,
    pub(super) order: u64,
    pub at_ms: u64,
    pub prompt: u64,
    counts: Quantities,
    /// One bit per count slot of `counts` that the producer estimated.
    estimated: u8,
    pub health: Health,
    pub(super) cause: Option<CacheCause>,
    /// Recorded (or any source other than a runner announcement).
    pub recorded: bool,
}

impl Step {
    fn new(row: StepRow, order: u64, text: Arc<Profile>) -> Self {
        let mut ids = row.step_ref;
        let ref_len = ids.len();
        if let Some(message) = row.message_id {
            ids.reserve_exact(1 + message.len());
            ids.push('\0');
            ids.push_str(&message);
        }
        let counts = [
            row.cache_read,
            row.cache_write,
            row.cache_write_5m,
            row.cache_write_1h,
            row.input,
            row.output,
            row.reasoning,
            row.view_version,
        ];
        Self {
            text,
            ids: ids.into_boxed_str(),
            ref_len,
            order,
            at_ms: row.occurred_at_ms,
            prompt: row.prompt,
            estimated: estimated_bits(&row.estimated, &counts),
            counts: Quantities::new(counts),
            health: Health::of(&row.verdict),
            cause: row.cause.as_ref().map(CacheCause::of),
            recorded: row.source != StepSource::Runner,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_row(row: StepRow) -> Arc<Self> {
        Shared::default().step(row, 0)
    }

    pub(super) fn harness_arc(&self) -> &Arc<str> {
        &self.text.harness
    }

    pub(super) fn session_arc(&self) -> &Arc<str> {
        &self.text.session
    }

    pub fn harness(&self) -> &str {
        &self.text.harness
    }

    pub fn session(&self) -> &str {
        &self.text.session
    }

    pub fn model(&self) -> Option<&str> {
        self.text.model.as_deref()
    }

    pub fn provider(&self) -> Option<&str> {
        self.text.provider.as_deref()
    }

    pub fn service_tiers(&self) -> &ServiceTiers {
        &self.text.service_tiers
    }

    pub fn run_id(&self) -> Option<&str> {
        self.text.run_id.as_deref()
    }

    /// An opaque grouping key from a compact bar, not a harness run ID.
    pub fn turn(&self) -> Option<&str> {
        self.text.turn.as_deref()
    }

    pub fn finish(&self) -> Option<&str> {
        self.text.finish.as_deref()
    }

    pub fn step_ref(&self) -> &str {
        &self.ids[..self.ref_len]
    }

    /// A number that names this step wherever it is read from: a stored step
    /// and the feed's row of it have the same. Its place in a list is no such
    /// name, as older steps read later move it.
    pub fn id(&self) -> u64 {
        use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};
        BuildHasherDefault::<DefaultHasher>::default().hash_one((self.harness(), self.step_ref()))
    }

    pub fn message_id(&self) -> Option<&str> {
        self.ids.get(self.ref_len + 1..)
    }

    pub fn reported_usage(&self) -> bool {
        super::has_prompt(self.prompt)
    }

    pub fn cache_read(&self) -> Option<u64> {
        self.counts.get(0)
    }

    pub fn cache_write(&self) -> Option<u64> {
        self.counts.get(1)
    }

    pub fn cache_write_5m(&self) -> Option<u64> {
        self.counts.get(2)
    }

    pub fn cache_write_1h(&self) -> Option<u64> {
        self.counts.get(3)
    }

    pub fn input(&self) -> Option<u64> {
        self.counts.get(4)
    }

    pub fn output(&self) -> Option<u64> {
        self.counts.get(5)
    }

    pub fn reasoning(&self) -> Option<u64> {
        self.counts.get(6)
    }

    pub(super) fn view_version(&self) -> Option<u64> {
        self.counts.get(7)
    }

    /// Whether `count` is the producer's estimate rather than a reported
    /// count: a stopped step's usage, which its provider never reported.
    /// Only a count the step has can be estimated. No mark is not a claim
    /// that the provider reported the count: a stored step older than the
    /// marks has none, whatever it once was.
    pub fn estimated(&self, count: Count) -> bool {
        self.estimated & count.bits() != 0
    }
}

/// A count of a step that the producer can mark as estimated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// The prompt total. The feed never marks it itself: it is the sum of
    /// the uncached input, the cache read and the cache write, so it is an
    /// estimate when any of those three is.
    Prompt,
    CacheRead,
    /// Every cache lifetime together. The split counts below are parts of
    /// it, never added to it again.
    CacheWrite,
    CacheWrite5m,
    CacheWrite1h,
    Input,
    Output,
    Reasoning,
}

impl Count {
    /// The count's slot in a step's counts, as a bit. The prompt has no
    /// slot of its own: it takes the bits of its three parts.
    const fn bits(self) -> u8 {
        match self {
            Self::Prompt => Self::CacheRead.bits() | Self::CacheWrite.bits() | Self::Input.bits(),
            Self::CacheRead => 1,
            Self::CacheWrite => 1 << 1,
            Self::CacheWrite5m => 1 << 2,
            Self::CacheWrite1h => 1 << 3,
            Self::Input => 1 << 4,
            Self::Output => 1 << 5,
            Self::Reasoning => 1 << 6,
        }
    }

    /// The count a row's `estimated` member names, by the usage feed's
    /// counter names. A name this app doesn't know names no count.
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "cache_read" => Self::CacheRead,
            "cache_write" => Self::CacheWrite,
            "cache_write_5m" => Self::CacheWrite5m,
            "cache_write_1h" => Self::CacheWrite1h,
            "input" => Self::Input,
            "output" => Self::Output,
            "reasoning" => Self::Reasoning,
            _ => return None,
        })
    }
}

/// The bits of the counts `names` marks as estimated, for the counts in
/// `counts`' slots. A mark on a count the row leaves out marks nothing: an
/// absent count is unknown, never an estimate of zero.
fn estimated_bits(names: &[String], counts: &[Option<u64>; 8]) -> u8 {
    names
        .iter()
        .filter_map(|name| Count::named(name))
        .map(Count::bits)
        .filter(|bit| counts[bit.trailing_zeros() as usize].is_some())
        .fold(0, |bits, bit| bits | bit)
}

/// Counts normally fit inline. Keep the full wire range, including the value
/// used as the inline missing marker, by storing an outlier's counts wide.
#[derive(Debug, PartialEq, Eq)]
enum Quantities {
    Inline([u32; 8]),
    Wide(Box<[Option<u64>; 8]>),
}

impl Quantities {
    fn new(values: [Option<u64>; 8]) -> Self {
        let mut inline = [u32::MAX; 8];
        for (slot, value) in inline.iter_mut().zip(values) {
            if let Some(value) = value {
                if value >= u64::from(u32::MAX) {
                    return Self::Wide(Box::new(values));
                }
                *slot = value as u32;
            }
        }
        Self::Inline(inline)
    }

    fn get(&self, at: usize) -> Option<u64> {
        match self {
            Self::Inline(values) => (values[at] != u32::MAX).then(|| u64::from(values[at])),
            Self::Wide(values) => values[at],
        }
    }
}

/// The readable outcomes use a fixed vocabulary. A future cause still has
/// its own label, but its wire spelling is never displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CacheCause {
    AccountOrModelChanged,
    CacheExpired,
    ToolsOrSystemChanged,
    ViewChanged,
    SignedFloorMoved,
    Unexplained,
    Other,
}

impl CacheCause {
    pub(super) fn of(cause: &Cause) -> Self {
        match cause {
            Cause::AccountOrModelChanged => Self::AccountOrModelChanged,
            Cause::CacheExpired => Self::CacheExpired,
            Cause::ToolsOrSystemChanged => Self::ToolsOrSystemChanged,
            Cause::ViewChanged => Self::ViewChanged,
            Cause::SignedFloorMoved => Self::SignedFloorMoved,
            Cause::Unexplained => Self::Unexplained,
            _ => Self::Other,
        }
    }

    pub(super) fn words(self) -> &'static str {
        match self {
            Self::AccountOrModelChanged => "the model or its account changed",
            Self::CacheExpired => "the cache expired between steps",
            Self::ToolsOrSystemChanged => "its tools or system prompt changed",
            Self::ViewChanged => "Magic Context changed what the model sees",
            Self::SignedFloorMoved => "its signed reasoning changed",
            Self::Unexplained => "no cause was recorded",
            Self::Other => "a cause this app does not know",
        }
    }
}

/// Most steps of a run agree on these fields, so each row only needs one
/// pointer. The individual strings are shared even across different runs.
#[derive(Debug, PartialEq, Eq, Hash)]
struct Profile {
    harness: Arc<str>,
    session: Arc<str>,
    model: Option<Arc<str>>,
    provider: Option<Arc<str>>,
    run_id: Option<Arc<str>>,
    turn: Option<Arc<str>>,
    finish: Option<Arc<str>>,
    service_tiers: ServiceTiers,
}

impl Profile {
    fn new(row: &StepRow, mut text: impl FnMut(&str) -> Arc<str>) -> Self {
        Self {
            harness: text(&row.harness),
            session: text(&row.session),
            model: row.model.as_deref().map(&mut text),
            provider: row.provider.as_deref().map(&mut text),
            run_id: row.run_id.as_deref().map(&mut text),
            turn: None,
            finish: row.finish.as_deref().map(&mut text),
            service_tiers: ServiceTiers {
                applied: row.service_tier_applied.as_deref().map(&mut text),
                served: row.service_tier_served.as_deref().map(&mut text),
            },
        }
    }

    fn texts(&self) -> impl Iterator<Item = &Arc<str>> {
        [
            Some(&self.harness),
            Some(&self.session),
            self.model.as_ref(),
            self.provider.as_ref(),
            self.run_id.as_ref(),
            self.turn.as_ref(),
            self.finish.as_ref(),
            self.service_tiers.applied.as_ref(),
            self.service_tiers.served.as_ref(),
        ]
        .into_iter()
        .flatten()
    }
}

/// Counts store rows only: a chart or join can outlive its row in the store
/// without keeping unused entries in the intern table.
#[derive(Default)]
pub(super) struct Shared {
    texts: HashMap<Arc<str>, usize>,
    profiles: HashMap<Arc<Profile>, usize>,
}

impl Shared {
    pub(super) fn current_step(&mut self, session: &str, row: super::current::Mini) -> Arc<Step> {
        let profile = self.profile(|text| Profile {
            harness: text(&row.harness),
            session: text(session),
            model: None,
            provider: None,
            run_id: None,
            turn: row.detail.turn.as_deref().map(&mut *text),
            finish: None,
            service_tiers: ServiceTiers {
                applied: row.detail.service_tier_applied.as_deref().map(&mut *text),
                served: row.detail.service_tier_served.as_deref().map(text),
            },
        });
        let cause = row.detail.cause.as_ref().map(CacheCause::of);
        let view_version = row
            .detail
            .view_version
            .filter(|_| cause == Some(CacheCause::ViewChanged));
        let counts = [
            row.cache_read,
            None,
            None,
            None,
            None,
            None,
            None,
            view_version,
        ];
        // A summary omits input and cache write counts, but their estimates
        // still make the prompt total approximate. Keep those marks without
        // making up values for the step log.
        let estimated = row
            .estimated
            .iter()
            .filter_map(|name| Count::named(name))
            .filter(|count| matches!(count, Count::Input | Count::CacheWrite))
            .fold(estimated_bits(&row.estimated, &counts), |bits, count| {
                bits | count.bits()
            });
        Arc::new(Step {
            text: profile,
            ref_len: row.step_ref.len(),
            ids: row.step_ref.into_boxed_str(),
            order: row.order,
            at_ms: row.occurred_at_ms,
            prompt: row.prompt,
            counts: Quantities::new(counts),
            estimated,
            health: Health::of(&row.verdict),
            cause,
            recorded: row.source != StepSource::Runner,
        })
    }

    pub(super) fn step(&mut self, row: StepRow, order: u64) -> Arc<Step> {
        let profile = self.profile(|text| Profile::new(&row, text));
        Arc::new(Step::new(row, order, profile))
    }

    pub(super) fn stored_step(
        &mut self,
        session: &history::Session,
        row: history::Row,
        order: u64,
    ) -> Arc<Step> {
        let text = self.profile(|text| Profile {
            harness: text(&session.harness),
            session: text(&session.session),
            model: row.model.as_deref().map(&mut *text),
            provider: row.provider.as_deref().map(&mut *text),
            run_id: row.run_id.as_deref().map(&mut *text),
            turn: None,
            finish: row.finish.as_deref().map(&mut *text),
            service_tiers: ServiceTiers {
                applied: row.service_tier_applied.as_deref().map(&mut *text),
                served: row.service_tier_served.as_deref().map(text),
            },
        });
        let counts = [
            row.cache_read,
            row.cache_write,
            // Only the feed can report the split cache write counts.
            None,
            None,
            row.input,
            row.output,
            row.reasoning,
            row.view_version,
        ];
        Arc::new(Step {
            text,
            ref_len: row.step_ref.len(),
            ids: row.step_ref.into_boxed_str(),
            order,
            at_ms: row.occurred_at_ms,
            prompt: row.prompt,
            // A stored step older than the marks has none.
            estimated: estimated_bits(row.estimated.as_deref().unwrap_or_default(), &counts),
            counts: Quantities::new(counts),
            health: Health::of(&row.verdict),
            cause: row.cause.as_ref().map(CacheCause::of),
            recorded: true,
        })
    }

    fn profile(
        &mut self,
        make: impl FnOnce(&mut dyn FnMut(&str) -> Arc<str>) -> Profile,
    ) -> Arc<Profile> {
        let profile = make(&mut |text| {
            let text = self
                .texts
                .get_key_value(text)
                .map_or_else(|| Arc::from(text), |(held, _)| held.clone());
            *self.texts.entry(text.clone()).or_default() += 1;
            text
        });
        let held = self
            .profiles
            .get_key_value(&profile)
            .map_or_else(|| Arc::new(profile), |(held, _)| held.clone());
        *self.profiles.entry(held.clone()).or_default() += 1;
        held
    }

    pub(super) fn release(&mut self, row: &Step) {
        for text in row.text.texts() {
            release(&mut self.texts, text);
        }
        release(&mut self.profiles, &row.text);
    }

    #[cfg(test)]
    pub(super) fn counts(&self) -> (usize, usize) {
        (self.texts.len(), self.profiles.len())
    }

    #[cfg(test)]
    pub(super) fn holds(&self, text: &str) -> bool {
        self.texts.contains_key(text)
    }
}

fn release<T: Hash + Eq>(held: &mut HashMap<T, usize>, value: &T) {
    let count = held.get_mut(value).expect("each store row counts one use");
    *count -= 1;
    if *count == 0 {
        held.remove(value);
    }
}
