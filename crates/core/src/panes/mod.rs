//! What each pane of an Alfonso's page shows, without a window.
//!
//! A pane is drawn by a front end, but what it shows is not the front end's
//! to decide: which form it takes at which size, which rows there are and in
//! what order, what each line and figure says, what its screen-reader label
//! is, where a key moves its cursor. Those rules are here, one file per
//! pane, as plain functions and values with their tests, so that every front
//! end draws the same pane from the same answers.
//!
//! A front end keeps what needs its own UI framework: elements, sizes,
//! colours, scrolling, focus, and the state it holds between frames. Sizes
//! here are the pane's own measured width and height in points.

pub use alfonso_chat::{opens, words};

pub mod alfonso;
pub mod approval_key;
pub mod approvals_panel;
pub mod archive;
pub mod ask_dialog;
pub mod asks;
pub mod backup;
pub mod board;
pub mod breakdown;
pub mod cache;
pub mod call_dialog;
pub mod call_view;
pub mod change_move;
pub mod changes_view;
pub mod chat_detail;
pub mod chat_files;
pub mod chat_notice;
pub mod chat_ring;
pub mod chat_speed;
pub mod chat_start;
pub mod chat_working;
pub mod command_sheet;
pub mod computers;
pub mod context;
pub mod context_map;
pub mod conversation;
pub mod details_dialog;
pub mod device_approvals;
pub mod discard;
pub mod doctor;
pub mod document;
pub mod empty_models;
pub mod fleet;
pub mod flows;
pub mod folder;
pub mod harness_install;
pub mod heads;
pub mod hire;
pub mod import049;
pub mod keys_withheld;
pub mod lasting;
pub mod message_box;
pub mod model_dialog;
pub mod model_gone;
pub mod moved_away;
pub mod needs;
pub mod new_alfonso;
pub mod newest;
pub mod notes;
pub mod notices_panel;
pub mod own_bot;
pub mod page_view;
pub mod paid_fold;
pub mod pdf;
pub mod permissions;
pub mod persona_authoring;
pub mod persona_config;
pub mod persona_editor;
pub mod persona_for_fonso;
pub mod persona_publish;
pub mod persona_template;
pub mod picker;
pub mod plan_change;
pub mod private_personas;
pub mod project_transfer;
pub mod projects;
pub mod quotas;
pub mod rail;
pub mod reader;
pub mod reply_text;
pub mod review_send;
pub mod revisit;
pub mod room;
pub mod rooms;
pub mod run_map;
pub mod run_tree;
pub mod say_media;
pub mod setup;
pub mod shells;
pub mod speech_model;
pub mod start;
pub mod stats;
pub mod stop_all;
pub mod stopped_by_error;
pub mod timeline;
pub mod update;
pub mod viewport;
pub mod welcome;
pub mod work;
pub mod work_side;
pub use crate::autonomy_level;
pub use crate::computer_check;
pub use crate::quick_sessions;
pub use crate::reader_timing;
pub use alfonso_analytics::panes::runs;
pub use alfonso_catalog::panes::{card_picks, catalog, connection_rules, connections};
pub use alfonso_settings::panes::{settings, spending};
pub use alfonso_wire::empty;
