//! Saved pages and places, what their panes show, and how the person arranges them.

mod component;
mod geometry;
mod interaction;
mod kinds;
mod layout_history;
mod minimum;
mod numbered;
mod page_commands;
mod page_lock;
mod pages;
mod retired;
mod saved;
pub mod session;
mod templates;
mod tree;
mod window_pages;
mod window_rules;

#[cfg(test)]
mod numbered_tests;

pub use component::{Component, LEAST_PLAIN, LEAST_WITH_MESSAGE_BOX, PANE_HEADER, STRIP, Scope};
pub use geometry::*;
pub use interaction::*;
pub use kinds::*;
pub use layout_history::*;
pub use minimum::*;
pub use numbered::*;
pub use page_commands::PageAction;
pub use page_lock::{
    NEW_PAGE_TEMPLATE, PickHome, every_page_locked_notice, locked_notice, pick_home,
};
pub use pages::*;
pub use retired::move_off_runs_place;
pub use saved::*;
pub use templates::*;
pub use tree::*;
pub use window_pages::*;
pub use window_rules::{apply_window_identity_update, group_candidates};
