//! What a person looks at stays as it is while the data under it is read
//! again. A page is drawn until it rests; then one source of its data goes
//! through what a source goes through in a day: a read starts, it takes a
//! while, the same answer comes, a read fails once, a watch ends and opens
//! again, a link goes and comes back. Every frame drawn meanwhile is compared
//! with the page at rest: which elements stand where, in which words and
//! colours, what is picked, open, scrolled and where the keyboard is. None of
//! these changes the data, so none may change the page.
//!
//! [`Still`] does the comparing, for any window. Its scenes of dialogs are
//! looked at above every area, in `crates/program`. The tests use it on pages of
//! the busy sample fleet (`pages.rs`), on the panes and dialogs of a Fonso
//! read over a connection that a recorder answers (`rig.rs` and those that use
//! it).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rune::Runtime;

use crate::state::App;
use crate::test_support::rested::{FRAME, panes};
pub(super) use crate::test_support::rested::{Still, assert_still};

mod pages;
mod rig;
