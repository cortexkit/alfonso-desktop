//! Alfonso Desktop's page rules, with no UI: the Analytics place's rules: spending and use by day, model and Fonso, the
//! runs, quotas and scores.
//!
//! One of the crates between `alfonso-wire`, which reads what the modules say,
//! and `alfonso-core`, which passes these modules on under the same paths. A
//! page of its own crate is built and tested without the other pages.

/// A test vector from the repository's `fixtures` folder, by its path there.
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

#[macro_use]
extern crate alfonso_wire;

#[allow(unused_imports)]
use alfonso_wire::{
    clock, computer_labels, model, module_name, module_names, phrases, provider_names, times, wire,
};

pub mod analytics;

/// The rules of single pages, under the path `alfonso-core` gives them.
pub mod panes {
    pub mod runs;
}
