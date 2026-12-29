//! Pages at rest while what they show is read again, held to it by
//! [`crate::test_support::still`]. The same over every place, Backup & Restore
//! among them, stands in `crates/program`.

use super::settle;
use crate::test_support::still::{Look, Still, differs, look, nothing_moved, on_each, scene};

mod live;
mod updates;

/// A refresh that lost its value is found, and so are a control that dims,
/// another key and a list that jumps back; the same frame again is not.
#[test]
fn a_change_of_any_kind_is_seen() {
    let mut rt = scene("settings-updates-mixed");
    let still = Still::at_rest(&mut rt, "Updates");
    assert!(still.shows("Updates"));
    assert_eq!(differs(&still.rest, &look(&rt), &[]), None);
    let one = still.rest.keys().next().unwrap().clone();
    let changes: [fn(&mut Look, &str); 4] = [
        |look, path| drop(look.remove(path)),
        |look, path| look.get_mut(path).unwrap().disabled ^= true,
        |look, path| look.get_mut(path).unwrap().rect[1] += 1.,
        |look, path| {
            let seen = look.remove(path).unwrap();
            look.insert(format!("{path}-2"), seen);
        },
    ];
    for change in changes {
        let mut now = still.rest.clone();
        change(&mut now, &one);
        assert!(differs(&still.rest, &now, &[]).is_some());
    }
}
