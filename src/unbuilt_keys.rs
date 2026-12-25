//! Pane keys the status bar leaves out because this app does not answer them.

use crate::views::Component;

// Remove a key from this list when the pane answers the whole hint.
const UNBUILT: &[(Component, &[&str])] = &[];

/// Layout hints for the actions this window does not have.
pub const UNBUILT_LAYOUT: &[&str] = &["n"];

/// The key labels the bar leaves out for `pane`.
pub fn unbuilt_keys(pane: Component) -> &'static [&'static str] {
    UNBUILT
        .iter()
        .find_map(|&(component, keys)| (component == pane).then_some(keys))
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unbuilt_key_is_a_hint_core_names_for_that_pane() {
        for &(pane, keys) in UNBUILT {
            for key in keys {
                assert!(
                    pane.pane_keys().iter().any(|(named, _)| named == key),
                    "{pane:?} no longer names {key}"
                );
            }
        }
    }
}
