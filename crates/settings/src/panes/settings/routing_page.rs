//! AI Model Routing's own settings page, without a window: its draft and
//! how a change travels, how the draft is saved, and what each tab shows,
//! as plain data with every sentence the page says.
//!
//! The page replaces the module's list of settings while routing serves it
//! ([`ModuleNames::routing_page`]). What travels to and from routing is in
//! [`crate::wire::routing_page`], and everything here uses its types. The
//! one rule holds in every file: the app sends what the person did, and
//! routing works out what it means. A value routing leaves out is absent
//! here too, never zero and never guessed.
//!
//! [`ModuleNames::routing_page`]: crate::wire::health::ModuleNames::routing_page

pub mod check;
pub mod draft;
pub mod models;
pub mod paid_choice;
pub mod plans;
pub mod save;
pub mod simulation;
pub mod tasks;
pub mod words;
