//! The rules of preparing a private persona for the Catalog and publishing
//! it, which hold without a window. The dialogs that show them are in
//! `src/dialog/persona_publish/`.
//!
//! - [`prepare`]: choosing a verified publisher, the release's details,
//!   the one `persona.publish_prepare` a press sends, and what its answer
//!   shows, the release's manifest among it.
//! - [`release`]: the Catalog's final review of the prepared folder, and
//!   the one `catalog.publish_release` the final press sends, quoting the
//!   digest that review gave.

pub mod prepare;
pub mod release;
#[cfg(test)]
mod tests;

/// The title of the dialog that prepares a release of the private persona
/// `title`.
pub fn prepare_title(title: &str) -> String {
    format!("Prepare {title} for publication")
}
