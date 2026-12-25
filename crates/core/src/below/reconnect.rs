//! Tests of `crate::wire::reconnect` that need a page: its words, rows or controls.

use crate::model::Source;
use crate::wire::Link;
use crate::wire::recognition::{Cdhash, Recovery};
use crate::wire::reconnect::*;

/// Subconscious answered, so nothing that offers to start it or to set
/// CortexKit up may follow, whatever was read of this computer before.
#[test]
fn a_copy_subconscious_does_not_recognise_has_no_notice_and_no_welcome() {
    use crate::{panes::welcome::welcome, stack::Here};
    let cdhash = Cdhash::read(&"0a".repeat(20)).unwrap();
    for state in [
        Recovery::Untrusted {
            cdhash: cdhash.clone(),
            can_ask: false,
        },
        Recovery::Installed,
        Recovery::Unchecked { cdhash: None },
        Recovery::Unchecked {
            cdhash: Some(cdhash),
        },
    ] {
        let link = Link::Recovery(state);
        assert!(!link.is_connected());
        assert_eq!(link.no_link_reason(), Some(NO_LINK));
        let unlinked = unlinked(Source::Live, true, &link);
        assert!(unlinked.is_none(), "{link:?}");
        for here in [Here::NotSetUp, Here::NotInstalled] {
            assert_eq!(welcome(unlinked, here, here), None, "{link:?}");
        }
    }
}
