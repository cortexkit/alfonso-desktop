//! What the app says while macOS refuses CortexKit's Connected Devices service
//! the local network.
//!
//! macOS asks the person once whether the service may use it, and nothing
//! says so later: computers on the same network are then reached over the
//! internet, more slowly, and nobody knows why. The Computers page says it
//! under this computer's row, and Settings' Computer permissions page has a
//! row for it. The fact comes with Connected Devices' own list of paired
//! computers (`wire::computers::Inventory`), never from the check
//! that the page's other rows come from.
//!
//! Nothing is broken meanwhile, so neither place gives it a warning's colour.

use super::{Feature, Row, State, Tone};

/// The program's name, as macOS's list of Local Network names it. It is drawn
/// heavier than the words around it, since it is what the person looks for.
pub fn program(name: Option<&str>) -> &str {
    name.unwrap_or("ck-callosum")
}

/// The whole of what is said, in both places. It names the list because the
/// button can open only the page above it
/// ([`LOCAL_NETWORK`](crate::permission_card::LOCAL_NETWORK)).
pub fn sentence(name: Option<&str>) -> String {
    LEGACY_SENTENCE.replace(program(None), program(name))
}

pub(super) const LEGACY_SENTENCE: &str = concat!(
    "macOS doesn\u{2019}t let ",
    crate::module_name!(CALLOSUM),
    " use the local network, so other computers on the same network are reached over the internet. ",
    "Turn on ck-callosum in System Settings, under Local Network."
);

/// The name of macOS's list, in the button's spoken label.
pub const LIST: &str = "Local Network";

/// The key that presses the button on the Computers page, where Tab goes on to
/// the next pane and every button has a letter beside it.
pub const KEY: &str = "o";

/// The row of the Computer permissions page. It has none of the page's
/// permission lines, since it is about a program that the check doesn't list.
pub fn row() -> Row {
    Row {
        feature: Feature::LocalNetwork,
        words: State::Off.words().to_owned(),
        tone: Tone::Neutral,
        needs: true,
        lines: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_says_what_is_off_without_a_warning() {
        let row = row();
        assert_eq!(row.spoken(), "Local network, Off");
        assert_eq!(row.tone, Tone::Neutral);
        assert_eq!(
            row.feature.about(),
            "macOS doesn\u{2019}t let Connected Devices use the local network, so other computers on the same network are reached over the internet. Turn on ck-callosum in System Settings, under Local Network."
        );
        assert_eq!(sentence(None), row.feature.about());
        assert!(
            sentence(Some("Connected Devices"))
                .ends_with("Turn on Connected Devices in System Settings, under Local Network.")
        );
    }
}
