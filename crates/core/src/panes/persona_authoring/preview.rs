//! The instruction previews an opening shows: what a persona's prompt comes
//! to for one agent, as the service renders it with `persona.preview`.
//!
//! The caller gives the opening what to preview ([`PreviewInputs`]): the
//! draft or kept version, what it renders against (a sample context for a
//! head or a quick session, or the live context of one named Fonso, one of
//! the person's head agents) and the
//! option values the person picked. Its preview freshness is a counter that
//! moves on every change to any of these, to the opening's typed text or
//! chosen version, to the installed selection, or to the computer or
//! connection, even when a later change brings back what was there before.
//! Each move drops every preview asked for and every preview shown: an
//! answer to an earlier setup never shows against a later one, and the
//! person asks again.
//!
//! A preview is asked for as one request (a single), or as a pair that
//! compares two requests differing in exactly one thing. Only the newest
//! issuance may show: a newer single or pair drops what an older one still
//! waits for, and a pair shows only when both of its own sides have
//! answered, each side once. No preview ticket touches a list or a read.
//!
//! A pair is built from one frozen setup and one dimension: one option's
//! value (left and right, either one possibly left unsent so the option's
//! default applies), or one tool's availability in the sample context
//! (false on the left, true on the right). A named Fonso is never compared:
//! the service gives no token for the live setup it rendered against, and
//! the same Fonso can render differently between two calls when its model
//! changes, so two of its answers are two setups. Its single preview
//! renders, and it is never swapped for sample values.
//!
//! Whether the two answers of a pair may be set side by side is decided
//! from what each reply echoes (target, context source, context keys, the
//! compiled options), never from the rendered text, and nothing here
//! renders a template.

use std::collections::BTreeMap;

use serde_json::Value;
use subc_client_rs::CallError;

use super::{ComputerId, Opening, OpeningToken};
use crate::wire::persona_authoring::{
    Failure,
    preview::{
        Outcome, Preview, PreviewDraft, PreviewRequest, SampleContext, Source, preview_reply,
    },
};

/// What the caller wants previewed. Each member goes out as given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewInputs {
    pub draft: PreviewDraft,
    pub source: Source,
    /// Option ids mapped to the value ids the person picked; `None` picks
    /// nothing, and the service takes each option's default.
    pub option_values: Option<BTreeMap<String, String>>,
}

/// The one thing that differs between the two sides of a pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dimension {
    /// The value picked for the option `id`: `left` on the left side and
    /// `right` on the right. `None` sends no value for it, so its default
    /// applies. Every other picked value is the same on both sides.
    Option {
        id: String,
        left: Option<String>,
        right: Option<String>,
    },
    /// Whether the tool `key` is available in the sample context: false on
    /// the left side and true on the right. The picked option values are
    /// the same on both sides.
    Tool { key: String },
}

/// Which side of a pair a ticket asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

/// The ticket of one `persona.preview` asked for, alone or as one side of
/// a pair: send `request()`, then give its answer back with it to
/// [`Opening::preview_landed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewTicket {
    opening: OpeningToken,
    computer: ComputerId,
    generation: u64,
    number: u64,
    freshness: u64,
    side: Option<Side>,
    request: PreviewRequest,
}

impl PreviewTicket {
    pub fn request(&self) -> &PreviewRequest {
        &self.request
    }

    /// The side of a pair the ticket asks for; `None` for a single.
    pub fn side(&self) -> Option<Side> {
        self.side
    }
}

/// The two tickets of one pair, each answered on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairTickets {
    pub left: PreviewTicket,
    pub right: PreviewTicket,
}

/// Why no preview was asked for. Nothing is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPreview {
    /// The caller has given nothing to preview.
    NoInputs,
    /// The draft was built from an installed selection that isn't the one
    /// the opening holds now.
    StaleSelection,
}

/// Why no pair was asked for. Nothing is sent, and whatever was asked for
/// or shown before stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoComparison {
    NoPreview(NoPreview),
    /// Both sides need the same sample, not two independent defaults.
    AwaitingSample,
    /// The preview renders against a named Fonso, whose live setup can't
    /// be held still between two calls.
    NamedAgent,
    /// The option dimension names no option.
    NoOption,
    /// Both sides would pick the same value.
    Unchanged,
    /// The tool dimension names no tool, or the sample context has no
    /// `tools` object to set it in.
    NoTools,
}

/// What an answer did when it landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewLanded {
    /// The answer, or the pair it completed, is shown.
    Shown,
    /// One side of the newest pair answered; it shows when the other does.
    Waiting,
    /// Not a ticket the opening waits for: an older issuance, a side that
    /// already answered, a cancelled one, or one asked under an earlier
    /// freshness, opening, computer or connection. The answer is dropped
    /// unseen.
    Stale,
}

/// The preview shown: the newest issuance's, once it completed. Both kinds
/// are boxed, as previews are large.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShownPreview {
    /// A single's answer: a preview, or why there is none.
    Single(Box<Result<Preview, Failure>>),
    Pair(Box<PairShown>),
}

/// Both answers of a pair, each the reply to its own side, and whether
/// they may be set side by side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairShown {
    dimension: Dimension,
    left: Result<Preview, Failure>,
    right: Result<Preview, Failure>,
    compared: Result<(), NotCompared>,
}

impl PairShown {
    pub fn dimension(&self) -> &Dimension {
        &self.dimension
    }

    pub fn left(&self) -> &Result<Preview, Failure> {
        &self.left
    }

    pub fn right(&self) -> &Result<Preview, Failure> {
        &self.right
    }

    /// Both previews, left then right, when they may be compared; else why
    /// not. Each side's own answer is still there to show on its own.
    pub fn compared(&self) -> Result<(&Preview, &Preview), NotCompared> {
        self.compared?;
        match (&self.left, &self.right) {
            (Ok(left), Ok(right)) => Ok((left, right)),
            _ => Err(NotCompared::Failed),
        }
    }
}

/// Why the two answers of a pair are not set side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotCompared {
    /// A side was refused, unanswered or malformed.
    Failed,
    /// A side has diagnostics instead of instructions.
    Diagnosed,
    /// The replies echo different targets.
    OtherTarget,
    /// The replies echo different context sources.
    OtherContextSource,
    /// The replies rendered against different context keys.
    OtherContextKeys,
    /// The replies list different compiled options, or only one lists
    /// them.
    OtherOptions,
    /// A side's reply doesn't report the compared tool as a boolean
    /// context key, so nothing shows its availability was what differed.
    ToolNotBoolean,
}

/// The previews an opening asked for and the one it shows.
#[derive(Clone, Debug, Default)]
pub(super) struct PreviewState {
    freshness: u64,
    inputs: Option<PreviewInputs>,
    pending: Option<Pending>,
    shown: Option<ShownPreview>,
}

/// The newest issuance still waiting for answers.
#[derive(Clone, Debug)]
enum Pending {
    Single(u64),
    Pair {
        dimension: Dimension,
        left: SideSlot,
        right: SideSlot,
    },
}

/// One side of a waiting pair: its ticket number and, once it answered,
/// the answer (boxed, so a waiting single stays small).
#[derive(Clone, Debug)]
struct SideSlot {
    number: u64,
    landed: Option<Box<Result<Preview, Failure>>>,
}

impl PreviewState {
    /// Something a preview depends on changed: every preview asked for or
    /// shown is dropped, and answers to them are stale from now on.
    pub(super) fn advance(&mut self) {
        self.freshness += 1;
        self.pending = None;
        self.shown = None;
    }
}

impl Opening {
    /// Gives what to preview, or nothing. A change from what was given
    /// before moves the preview freshness; the same inputs again change
    /// nothing.
    pub fn set_preview(&mut self, inputs: Option<PreviewInputs>) {
        if inputs == self.previews.inputs {
            return;
        }
        self.previews.inputs = inputs;
        self.previews.advance();
    }

    pub fn preview_inputs(&self) -> Option<&PreviewInputs> {
        self.previews.inputs.as_ref()
    }

    /// The preview freshness: it moves on every change a preview depends
    /// on, and never comes back to an earlier value.
    pub fn preview_freshness(&self) -> u64 {
        self.previews.freshness
    }

    /// Whether an issuance is still waiting for answers.
    pub fn preview_pending(&self) -> bool {
        self.previews.pending.is_some()
    }

    /// The preview shown, if the newest issuance under the current
    /// freshness completed.
    pub fn shown_preview(&self) -> Option<&ShownPreview> {
        self.previews.shown.as_ref()
    }

    /// Asks for a single preview of the inputs. It replaces any issuance
    /// still waiting, a pair's two sides included.
    pub fn issue_preview(&mut self) -> Result<PreviewTicket, NoPreview> {
        let inputs = self.fresh_inputs()?.clone();
        let request = PreviewRequest::new(inputs.draft, inputs.source, inputs.option_values);
        let ticket = self.preview_ticket(None, request);
        self.previews.pending = Some(Pending::Single(ticket.number));
        Ok(ticket)
    }

    /// Asks for a pair of previews of the inputs, differing only in
    /// `dimension`. It replaces any issuance still waiting. A named Fonso,
    /// a dimension that changes nothing, or a tool with no sample `tools`
    /// to set it in asks for nothing.
    pub fn issue_comparison(&mut self, dimension: Dimension) -> Result<PairTickets, NoComparison> {
        let inputs = self.fresh_inputs().map_err(NoComparison::NoPreview)?;
        let (context, target) = match &inputs.source {
            Source::Default(_) => return Err(NoComparison::AwaitingSample),
            Source::Agent(_) => return Err(NoComparison::NamedAgent),
            Source::Sample { context, target } => (context, *target),
        };
        let draft = inputs.draft.clone();
        let picked = inputs.option_values.clone();
        let (left, right) = match &dimension {
            Dimension::Option { id, left, right } => {
                if id.is_empty() {
                    return Err(NoComparison::NoOption);
                }
                if left == right {
                    return Err(NoComparison::Unchanged);
                }
                let source = inputs.source.clone();
                let side = |value: &Option<String>| {
                    let values = with_value(picked.clone(), id, value.clone());
                    PreviewRequest::new(draft.clone(), source.clone(), values)
                };
                (side(left), side(right))
            }
            Dimension::Tool { key } => {
                let side = |available: bool| {
                    let context =
                        with_tool(context, key, available).ok_or(NoComparison::NoTools)?;
                    let source = Source::Sample { context, target };
                    Ok(PreviewRequest::new(draft.clone(), source, picked.clone()))
                };
                (side(false)?, side(true)?)
            }
        };
        let left = self.preview_ticket(Some(Side::Left), left);
        let right = self.preview_ticket(Some(Side::Right), right);
        self.previews.pending = Some(Pending::Pair {
            dimension,
            left: SideSlot {
                number: left.number,
                landed: None,
            },
            right: SideSlot {
                number: right.number,
                landed: None,
            },
        });
        Ok(PairTickets { left, right })
    }

    /// Stops waiting for the issuance asked for last: its answers are
    /// dropped when they come. What is shown stays.
    pub fn cancel_preview(&mut self) {
        self.previews.pending = None;
    }

    /// Gives `ticket`'s answer, read by [`preview_reply`] against the
    /// ticket's own request.
    ///
    /// Only a ticket of the newest issuance, asked under the current
    /// freshness on this opening, computer and connection, is heard, and
    /// each side of a pair once. A single's answer shows as it is, a
    /// refusal or a malformed reply included. A pair shows when both its
    /// sides have answered.
    pub fn preview_landed(
        &mut self,
        ticket: &PreviewTicket,
        reply: Result<&[u8], &CallError>,
    ) -> PreviewLanded {
        let bound = ticket.opening == self.token
            && ticket.computer == self.computer
            && ticket.generation == self.generation
            && ticket.freshness == self.previews.freshness;
        if !bound {
            return PreviewLanded::Stale;
        }
        match (&mut self.previews.pending, ticket.side) {
            (Some(Pending::Single(number)), None) if *number == ticket.number => {
                let read = preview_reply(&ticket.request, reply);
                self.previews.pending = None;
                self.previews.shown = Some(ShownPreview::Single(Box::new(read)));
                PreviewLanded::Shown
            }
            (Some(Pending::Pair { left, right, .. }), Some(side)) => {
                let slot = match side {
                    Side::Left => left,
                    Side::Right => right,
                };
                if slot.number != ticket.number || slot.landed.is_some() {
                    return PreviewLanded::Stale;
                }
                slot.landed = Some(Box::new(preview_reply(&ticket.request, reply)));
                self.complete_pair()
            }
            _ => PreviewLanded::Stale,
        }
    }

    /// Shows the waiting pair once both its sides have answered.
    fn complete_pair(&mut self) -> PreviewLanded {
        let Some(Pending::Pair {
            dimension,
            left,
            right,
        }) = self.previews.pending.take()
        else {
            return PreviewLanded::Stale;
        };
        match (left.landed, right.landed) {
            (Some(left), Some(right)) => {
                let (left, right) = (*left, *right);
                let compared = compare(&dimension, &left, &right);
                self.previews.shown = Some(ShownPreview::Pair(Box::new(PairShown {
                    dimension,
                    left,
                    right,
                    compared,
                })));
                PreviewLanded::Shown
            }
            (left_landed, right_landed) => {
                self.previews.pending = Some(Pending::Pair {
                    dimension,
                    left: SideSlot {
                        number: left.number,
                        landed: left_landed,
                    },
                    right: SideSlot {
                        number: right.number,
                        landed: right_landed,
                    },
                });
                PreviewLanded::Waiting
            }
        }
    }

    /// The inputs, when there are some and their draft was built from the
    /// installed selection held now, if it used one.
    fn fresh_inputs(&self) -> Result<&PreviewInputs, NoPreview> {
        let inputs = self.previews.inputs.as_ref().ok_or(NoPreview::NoInputs)?;
        let held = self.installed().map(|selection| selection.revision);
        match inputs.draft.selection_revision() {
            Some(revision) if held != Some(revision) => Err(NoPreview::StaleSelection),
            _ => Ok(inputs),
        }
    }

    fn preview_ticket(&mut self, side: Option<Side>, request: PreviewRequest) -> PreviewTicket {
        self.tickets += 1;
        PreviewTicket {
            opening: self.token,
            computer: self.computer.clone(),
            generation: self.generation,
            number: self.tickets,
            freshness: self.previews.freshness,
            side,
            request,
        }
    }
}

/// `picked` with the option `id` set to `value`, or with no value for it
/// when `value` is `None`. Nothing picked and nothing set stays unsent.
fn with_value(
    picked: Option<BTreeMap<String, String>>,
    id: &str,
    value: Option<String>,
) -> Option<BTreeMap<String, String>> {
    match (picked, value) {
        (None, None) => None,
        (picked, value) => {
            let mut values = picked.unwrap_or_default();
            values.remove(id);
            if let Some(value) = value {
                values.insert(id.to_owned(), value);
            }
            Some(values)
        }
    }
}

/// `context` with the tool `key` set to `available` in its `tools` object,
/// every other member as it was; `None` when the key is empty or the
/// context has no `tools` object.
fn with_tool(context: &SampleContext, key: &str, available: bool) -> Option<SampleContext> {
    if key.is_empty() {
        return None;
    }
    let mut members = context.members().clone();
    let Some(Value::Object(tools)) = members.get_mut("tools") else {
        return None;
    };
    tools.insert(key.to_owned(), Value::Bool(available));
    SampleContext::new(Value::Object(members))
}

/// Whether the two answers of a pair over `dimension` may be set side by
/// side: both rendered, against the same target, context source, context
/// keys and compiled options, and for a tool, with the tool reported as a
/// boolean context key on both sides.
fn compare(
    dimension: &Dimension,
    left: &Result<Preview, Failure>,
    right: &Result<Preview, Failure>,
) -> Result<(), NotCompared> {
    let (Ok(left), Ok(right)) = (left, right) else {
        return Err(NotCompared::Failed);
    };
    let rendered = |preview: &Preview| matches!(preview.outcome(), Outcome::Rendered { .. });
    if !rendered(left) || !rendered(right) {
        return Err(NotCompared::Diagnosed);
    }
    if left.target() != right.target() {
        return Err(NotCompared::OtherTarget);
    }
    if left.context_source() != right.context_source() {
        return Err(NotCompared::OtherContextSource);
    }
    if left.context_keys() != right.context_keys() {
        return Err(NotCompared::OtherContextKeys);
    }
    if left.options() != right.options() {
        return Err(NotCompared::OtherOptions);
    }
    if let Dimension::Tool { key } = dimension {
        let boolean = |preview: &Preview| {
            preview
                .context_keys()
                .0
                .get("tools")
                .and_then(|tools| tools.0.get(key))
                .is_some_and(|kind| kind == "boolean")
        };
        if !boolean(left) || !boolean(right) {
            return Err(NotCompared::ToolNotBoolean);
        }
    }
    Ok(())
}
