//! The rules of Alfonso Desktop's pages, with no UI: what each pane shows of
//! what the modules said, in which words, for which size, and what a key or a
//! press asks for.
//!
//! An Alfonso is one of the person's long-lived agents, each with its own
//! sessions, board and creature; the fleet is all of them.
//!
//! The daemon connection, the replies' readers and the state kept from them
//! are the crate `alfonso-wire`, passed on here under the same paths. The
//! window draws from these types and runs the tasks that make the calls.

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

#[macro_use]
extern crate alfonso_wire;

pub use alfonso_analytics::analytics;
pub use alfonso_catalog::{connect, sign_ins, site_icons};
pub use alfonso_settings::{app_update, service_restart};
pub(crate) use alfonso_wire::snapshot;
pub use alfonso_wire::{
    account_login, anchor, appearance, approval_registration, approvals_under_way, attachments,
    autonomy_level, chat_levels, clock, computer_check, computer_labels, computer_permissions,
    context_parts, demand, details_calls, dnd, doctor, fleet_secret_card, gate, github_relay,
    grant_approval, grant_review, hold, input, instance, log, log_line, model, module_name,
    module_names, money, no_link, operator_review, paths, permission_card, permission_sign,
    permission_words, phrases, presence_approval, presence_system, provider_names, quick_sessions,
    reader_timing, recovery_transfer_card, references, saved_login_sign_in, second_key,
    setting_renewal, settings_card_approval, setup, sizes, spend_pause, spoken, stack, times,
    tool_label, typed_number, vault_access_view, vault_card_approval, vault_view, versions,
    visible_text, voice, wire,
};

pub mod add_computer;
pub mod artifacts_list;
#[cfg(test)]
mod below;
pub mod changes;
pub mod commands;
pub mod context_map;
pub mod drafts;
pub mod gate_words;
mod words {
    include!(concat!(env!("OUT_DIR"), "/words.rs"));
}
/// The places a window can go back and forward through.
pub mod history;
pub mod link_text;
pub mod links;
pub mod live;
pub mod live_context;
pub mod magic_context;
pub mod markdown_changes;
pub mod menus;
pub mod notify;
pub mod one_holder;
pub mod own_lines;
pub mod pane_keys;
pub mod panes;
pub mod picker;
pub mod placement;
pub mod rail_split;
pub mod room_refs;
pub mod saved_copies;
pub mod start_check;
pub mod status_page;
pub mod step_log;
pub mod step_speed;
pub mod unified_diff;
pub mod views;
pub mod window_keys;
