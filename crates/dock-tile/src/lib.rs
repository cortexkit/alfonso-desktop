//! Keeps the picked icon color in the macOS Dock while Alfonso is closed.
//!
//! The Dock loads this library for the app's tile, whether the app runs or
//! not. It runs in a process of the system, which it may share with the
//! plug-ins of other apps. So it opens no connection, starts no thread and writes
//! nothing, and no panic may leave it.

#[cfg(target_os = "macos")]
mod plug_in;
