//! AI Model Routing's own settings page, as it travels: what the module
//! serves for it (`route.settings_page`), the pick it works out for one job
//! (`route.settings_simulate`), and the one change of the person's that a
//! request can carry.
//!
//! The app sends what the person did, and routing works out what it means:
//! nothing here computes a pick, a price, an inherited value or a settings
//! edit. The names on the wire are still a draft. They live in this module
//! alone, so the rest of the app doesn't change when they settle.
//!
//! Routing rates a job's difficulty and a model's strength on two scales:
//! `iq` is how much reasoning a job needs, and `eq` how much judgment. A
//! difficulty runs from 0 to 100.
//!
//! How a reply is read:
//! - A member the contract or a sample gives as null is an [`Option`], and
//!   one that is left out reads as null: absent, never zero. Where null says
//!   something of its own, such as "no model takes this job", a reply that
//!   leaves the member out is refused instead.
//! - A member this app doesn't know is ignored. One that the contract has
//!   and this version doesn't use is left to that rule: `quick_setup` on the
//!   page.
//! - A code this app doesn't know is kept, and logged once by its name.
//! - Anything else that doesn't fit fails the whole read, so the page never
//!   shows half a reply.

mod calls;
mod change;
mod changes;
mod codes;
mod page;
mod simulation;
mod values;

pub use calls::{
    AskedChange, Draft, Failure, Malformed, PageQuery, SimulationQuery, page_reply, read_choices,
    read_choices_by, read_page, read_page_by, read_simulation, read_simulation_by,
    simulation_reply,
};
pub use change::{Change, RuleState, SuggestedChange, Target, TaskChoice};
pub use changes::{
    Changes, ChatChange, Outcome, PanelChange, RuleChange, SettingChange, TaskChange, Warning,
};
pub use codes::{
    AccountState, AccountTrouble, BelowBar, Billing, CatalogState, CellState, ChoiceKind,
    EntryState, InvalidReason, LeftOutReason, Locked, NoPick, NoticeCode, PaidKey, QuotaReason,
    SeatMissing, SourceKind, Speed, Strategy, Unavailable, UnknownReason, Why,
};
pub use page::{
    Account, AccountOrder, Base, Catalog, Cell, Demand, Edits, Entry, Exception, Jobs, Mark, Model,
    Notice, NoticeAccount, OnlyFor, Order, Page, PaidChoice, Panel, Plan, QualityScale, Range,
    Reach, Refused, Scores, Seat, Setting, Share, Source, Suggestion, Task, UndecidedPlan,
};
pub use simulation::{
    Applies, Candidate, Check, Map, Next, Pick, PickAccount, Quota, Refusal, RunsOut, Simulation,
};
pub use values::{Added, Number};

/// The capability routing declares when it serves this page. The name is the
/// app's until the module's owner settles it.
pub const CAPABILITY: &str = "route-settings-page/v1";

#[cfg(test)]
mod tests;
