//! The health page's anatomy, brain motion, rows, what a row and its card
//! say, its heading's counts and totals, what a module's details say,
//! figures and log sessions, and what the app can fix itself in place of a
//! module's reported command.

mod anatomy;
pub mod brain_motion;
pub mod card;
pub mod demand;
pub mod details;
pub mod figures;
pub mod fixes;
pub mod header;
pub mod log_buffer;
pub mod log_watch;
pub mod logins;
mod rows;
pub mod supervisor_reads;

pub use anatomy::{ANATOMY, Anatomy, Anchor, Group, anatomy};
pub use rows::{AttentionLine, HealthWord, Row, StatusPage};
