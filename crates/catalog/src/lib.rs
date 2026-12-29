//! Alfonso Desktop's page rules, with no UI: the rules of the Catalog and its reviews, of connected services and
//! their tools, and of Sign-ins & keys.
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
use alfonso_settings::app_update;
#[allow(unused_imports)]
use alfonso_wire::{
    approval_registration, clock, code_text, gate, github_relay, hold, log, log_line, model,
    module_name, module_names, permission_sign, permission_words, phrases, provider_names, times,
    vault_view, wire,
};

pub mod connect;
pub mod sign_ins;
pub mod site_icons;

/// The rules of single pages, under the path `alfonso-core` gives them.
pub mod panes {
    #[allow(unused_imports)]
    pub(crate) use alfonso_analytics::panes::runs;
    #[allow(unused_imports)]
    pub(crate) use alfonso_settings::panes::{settings, spending};
    #[allow(unused_imports)]
    pub(crate) use alfonso_wire::{computer_check, empty};
    pub mod card_picks;
    pub mod catalog;
    pub mod connection_rules;
    pub mod connections;
}
