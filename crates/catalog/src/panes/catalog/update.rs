//! An update of an installed package, as the Catalog side offers it: the
//! release this computer's Fonsos and Projects offers (`service`), which can
//! be older than the public list's latest when another package's range holds
//! it back. "Review update…" opens the review of that exact release
//! (`review`), the same review an install has, and nothing else.

use crate::wire::cloud_catalog::browse::Package;

pub mod auto_updates;
pub mod automatic;
pub mod service;

/// The button that opens the review of the update.
pub const REVIEW: &str = "Review update\u{2026}";

/// The side's update line for `choice`, the service's offer to update
/// `package`: "1.1.0 is out, published 6 Dec." The version is always the
/// offered one. The day comes from the public list, so it is said only when
/// the list's row is that same release; for an older release the service
/// chose, the line says the version alone.
pub fn offer(package: &Package, choice: &service::Choice, this_year: i32) -> String {
    if package.name != choice.package || package.version != choice.to {
        return format!("{} is out.", choice.to);
    }
    // `version` says "1.1.0, published 6 Dec", or the version alone when
    // the catalog gave no day.
    let version = super::version(package, this_year);
    match version.split_once(", published ") {
        Some((version, day)) => format!("{version} is out, published {day}."),
        None => format!("{version} is out."),
    }
}

#[cfg(test)]
mod tests;
