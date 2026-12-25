//! The Linux app's handle to a page. No GTK or WebKit code is linked here.
#![cfg(target_os = "linux")]

mod client;
pub mod protocol;

#[cfg(feature = "measure")]
pub use client::{Measurement, measure};
pub use client::{NativeView, make_child};
pub use protocol::Rect;
