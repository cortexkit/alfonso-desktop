//! The service's own names for a review, one of its scripts and the exact
//! content the person read. The app keeps each as it came and sends it back
//! unchanged; it never reads meaning into one, so any text within the length
//! bound is accepted, including a recording's `<review-1>`.

use std::fmt;

use serde::Deserialize;

/// The longest handle the app keeps. The service's handles are tens of
/// bytes (a script handle is 36, a digest 64); a reply naming a longer one
/// is refused before the app keeps it or sends it back.
pub const MAX_HANDLE_BYTES: usize = 256;

fn bounded(what: &str, text: String) -> Result<String, String> {
    if text.is_empty() {
        return Err(format!("an empty {what}"));
    }
    if text.len() > MAX_HANDLE_BYTES {
        return Err(format!(
            "a {what} of {} bytes, over {MAX_HANDLE_BYTES}",
            text.len()
        ));
    }
    Ok(text)
}

macro_rules! handle {
    ($(#[$doc:meta])* $name:ident, $what:literal) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
        #[serde(try_from = "String")]
        pub struct $name(String);

        impl $name {
            /// The handle as text, as it is sent back.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> Result<Self, String> {
                bounded($what, text).map(Self)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

handle!(
    /// One prepared review, as the service names it.
    ReviewId,
    "review id"
);

handle!(
    /// One script a review names, valid only within that review.
    SourceRef,
    "source handle"
);

handle!(
    /// The handle a connection made from a review is kept under, for one
    /// package's need.
    ConnectRef,
    "connection handle"
);

handle!(
    /// The digest of exactly what a review shows. An apply names it, so the
    /// service applies what the person read or refuses.
    ReviewDigest,
    "review digest"
);
