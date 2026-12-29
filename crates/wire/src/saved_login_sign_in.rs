//! A yes to a saved login (a website's name and password in the person's
//! Credential Vault) that also covers pressing the website's sign-in button,
//! so that the person isn't asked a second time. An older yes covers only
//! filling the login in.
//!
//! What is signed says it in one of two forms: `"sign_in": true` in the
//! vault's statement, and the action `sign_in` in place of `use` in a
//! permission that lasts. Both the permission and the statement must describe
//! the same action before an answer can be sent.

/// Approvals takes only Decline from a client that does not name this feature.
pub const FEATURE: &str = "secret-sign-in";

/// What such a yes lets `who` do: sign in to the sites at `origins` with the
/// saved login `name`. It is the sentence that Approvals and every other app
/// say for a permission like it, so the words and their order stay the same.
pub(crate) fn sentence(who: &str, origins: &[String], name: &str) -> String {
    let sites = match origins {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => origins.concat(),
    };
    format!("{who} may sign in to {sites} with the secret {name}.")
}

#[cfg(test)]
pub(crate) mod tests;
