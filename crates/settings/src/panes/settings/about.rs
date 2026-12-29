//! The About page and the CortexKit pages it shares with the sign-in card.

use super::navigation::Anchor;

pub const TITLE: &str = "About";

pub const LICENSES_HEADING: &str = "Open-source licenses";

/// Words that help people find the page without lengthening its title.
pub const SEARCH_WORDS: &str =
    "version support help contact bug problem privacy terms legal licenses open source";

#[derive(Clone, Copy)]
pub enum SitePage {
    Support,
    Privacy,
    Terms,
}

impl SitePage {
    pub const ALL: [Self; 3] = [Self::Support, Self::Privacy, Self::Terms];

    pub fn title(self) -> &'static str {
        match self {
            Self::Support => "Support",
            Self::Privacy => "Privacy",
            Self::Terms => "Terms",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Support => "Ask a question or report a problem.",
            Self::Privacy => {
                "What CortexKit\u{2019}s online services keep, and what stays on your computers."
            }
            Self::Terms => "The terms for CortexKit\u{2019}s online services.",
        }
    }

    pub fn address(self) -> &'static str {
        match self {
            Self::Support => "https://cortexkit.io/support",
            Self::Privacy => "https://cortexkit.io/privacy",
            Self::Terms => "https://cortexkit.io/terms",
        }
    }

    pub fn tooltip(self) -> &'static str {
        self.address().trim_start_matches("https://")
    }

    pub fn spoken(self) -> String {
        format!("{}, opens in your browser", self.title())
    }

    pub fn anchor(self) -> Anchor {
        Anchor {
            module: String::new(),
            path: format!("#about/{}", self.title()),
        }
    }
}
