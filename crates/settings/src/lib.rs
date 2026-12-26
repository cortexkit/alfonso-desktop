//! Alfonso Desktop's page rules, with no UI: the rules of Settings, its budgets, and updates of the app.
//!
//! One of the crates between `alfonso-wire`, which reads what the modules say,
//! and `alfonso-core`, which passes these modules on under the same paths. A
//! page of its own crate is built and tested without the other pages.

/// A test vector from the repository's `fixtures` folder, by its path there.
#[cfg(test)]
macro_rules! fixture {
    ($path:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $path
        ))
    };
}

/// [`fixture!`] as bytes.
#[cfg(any(test, feature = "test-support"))]
#[allow(unused_macros)]
macro_rules! fixture_bytes {
    ($path:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $path
        ))
    };
}

#[allow(unused_imports)]
use alfonso_analytics::analytics;
#[allow(unused_imports)]
use alfonso_wire::{
    appearance, approval_registration, chat_levels, clock, computer_labels, computer_permissions,
    context_parts, gate, input, log_line, model, module_names, money, phrases,
    settings_card_approval, setup, spend_pause, stack, times, typed_number, vault_card_approval,
    versions, visible_text, wire,
};

pub mod app_update;
pub mod service_restart;

/// The rules of single pages, under the path `alfonso-core` gives them.
pub mod panes {
    #[allow(unused_imports)]
    pub(crate) use alfonso_analytics::panes::runs;
    #[allow(unused_imports)]
    pub(crate) use alfonso_wire::{autonomy_level, computer_check};
    pub mod settings;
    pub mod spending;
}
