//! The logos built into the app, by the id the vault gives the service a
//! sign-in or a key is for. Every page that shows a service takes its logo
//! from here, so a service has one picture everywhere.

use alfonso_core::sign_ins::{GITHUB, GOOGLE_WORKSPACE};
use rune::Icon;

use crate::{icons, provider_marks};

/// The logo of service `id`; none where the app has none, and its row then
/// shows the first letter of its name.
pub(crate) fn mark(id: &str) -> Option<&'static Icon> {
    match id {
        GITHUB => Some(&icons::GITHUB),
        GOOGLE_WORKSPACE => Some(&crate::panes::computers::desktop::GOOGLE),
        id => provider_marks::mark(id),
    }
}

#[cfg(test)]
mod tests {
    use alfonso_core::sign_ins::{SERVICES, Tile, provider_tile};

    /// A row's tile is decided without the window, by the ids alone, so every
    /// id named there must have its logo here.
    #[test]
    fn every_service_that_is_said_to_have_a_logo_has_one() {
        for id in SERVICES {
            assert_eq!(provider_tile(Some(id), "Name"), Tile::Logo(id));
            assert!(super::mark(id).is_some(), "{id}");
        }
        assert_eq!(
            provider_tile(Some("a-service-with-no-logo"), "Name"),
            Tile::Initial(Some('N'))
        );
    }
}
