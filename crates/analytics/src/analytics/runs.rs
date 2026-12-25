//! The Runs tab's rules, without a window: the words of each row, its
//! detail and the totals, the filters and their choices, and how Explore's
//! choices carry over. Everything here is worked out from the typed replies
//! of Spending Tracker's Runs reads ([`crate::wire::runs::v2`]); nothing
//! reads raw JSON or adds figures the service already totals.

pub mod cost;
pub mod detail;
pub mod filters;
pub mod groups;
pub mod list;
pub mod live;
pub mod transfer;
pub mod words;

#[cfg(test)]
mod tests;
