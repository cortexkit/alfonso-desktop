//! Alfonso Desktop's daemon side, with no pages and no UI: every operation it
//! calls, how a reply is read, the state kept from it, and the rules by which
//! a press is admitted and a request may be sent again.
//!
//! `alfonso-core` builds the pages' rules on top of it and passes these
//! modules on under the same paths. Nothing here may use a page: what a
//! reply means is decided here, how it reads and looks is decided there.

/// A test vector from the repository's `fixtures` folder, by its path there.
#[cfg(any(test, feature = "test-support"))]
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

/// What every part of the app says that needs CortexKit while there is no
/// connection to it, as a literal for messages built with `concat!`: whole,
/// or as the `reason` inside another sentence. Elsewhere use
/// [`wire::reconnect::THERE_IS_NO_LINK`] and [`wire::reconnect::NO_LINK_REASON`].
#[macro_export]
macro_rules! no_link {
    () => {
        "There is no link to CortexKit."
    };
    (reason) => {
        "there is no link to CortexKit"
    };
}

pub use alfonso_chat::{chat_levels, paths, provider_names, spoken, tool_label};
mod english;
pub mod module_names;
pub use english::{clock, money, phrases, sizes, spend_pause, typed_number};

// First, so every module after it can use `log_line!` unqualified.
#[macro_use]
pub mod log;
pub mod account_login;
pub mod add_computer;
pub mod anchor;
pub mod appearance;
pub mod approval_registration;
pub mod approvals_under_way;
pub mod attachments;
pub mod autonomy_level;
pub mod checkbox;
pub mod code_text;
pub mod computer_check;
pub mod computer_labels;
/// What macOS lets CortexKit's programs do on this Mac, and the hint that a
/// Fonso needs a permission that is missing.
pub mod computer_permissions;
pub mod context_parts;
pub mod demand;
pub mod details_calls;
pub mod dnd;
pub mod doctor;
pub mod empty;
pub mod fleet_secret_card;
pub mod gate;
pub mod github_relay;
pub mod grant_approval;
pub mod grant_review;
pub mod hold;
pub mod input;
pub mod instance;
pub mod model;
pub mod model_options;
pub mod operator_review;
pub mod permission_card;
pub mod permission_sign;
pub mod permission_words;
pub mod presence_approval;
pub mod presence_system;
pub mod quick_sessions;
pub mod reader_timing;
pub mod recovery_transfer_card;
pub mod references;
pub mod saved_login_sign_in;
pub mod second_key;
pub mod setting_renewal;
pub mod settings_card_approval;
pub mod setup;
pub mod signable;
pub mod snapshot;
pub mod stack;
pub mod times;
pub mod vault_access_view;
pub mod vault_card_approval;
pub mod vault_view;
pub mod versions;
pub mod visible_text;
pub mod voice;
pub mod wire;
pub use alfonso_chat::work_phase;
