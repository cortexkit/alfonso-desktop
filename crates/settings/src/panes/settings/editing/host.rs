//! Whether a text names a website exactly as a host name, with nothing
//! around it.
//!
//! The text is judged as it stands and never rewritten: no trimming, no
//! lowercasing and no stripping of a scheme, port or path. Anything that
//! isn't already a plain host name is refused, so the person corrects it
//! and sees exactly what will be saved.
//!
//! This is its own rule. The sign-in secrets form has a host check of its
//! own, but that one trims the text and takes `*.` wildcards, which a
//! website an automation may reach without asking must never be.

/// Said for a website that isn't a plain lowercase host name.
pub const INVALID_HOST: &str =
    "Enter a lowercase host name, such as api.example.com. Leave out https://, ports and paths.";

/// The longest host name, in bytes, a name server takes.
const MAX_NAME: usize = 253;
/// The longest single dot-separated part of a host name, in bytes.
const MAX_LABEL: usize = 63;

/// Whether `name` is a host name: 1 to 253 ASCII bytes of dot-separated
/// labels, each 1 to 63 of `a-z`, `0-9` and `-`, never starting or ending
/// with `-`. A single label such as `localhost` counts. The last label is
/// neither all digits nor starts with `0x`, so an IP address, written in
/// any of its forms, is never taken for a name.
pub fn is_host(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_NAME {
        return false;
    }
    if !name.split('.').all(is_label) {
        return false;
    }
    // Splitting a non-empty text always yields a last part.
    let last = name.rsplit('.').next().unwrap_or_default();
    !last.bytes().all(|byte| byte.is_ascii_digit()) && !last.starts_with("0x")
}

fn is_label(label: &str) -> bool {
    (1..=MAX_LABEL).contains(&label.len())
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}
