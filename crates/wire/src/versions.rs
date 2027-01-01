//! Released versions, compared.

/// `X.Y.Z` as three numbers. `None` for a version with more to it, such as an
/// alpha's.
pub fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| {
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// Whether `version` is newer than `than`, a version of its own before the
/// release it leads to: `1.0.0-alpha9`, then `1.0.0-beta.1`, then `1.0.0`.
/// Two versions that can't be compared aren't.
pub fn newer(version: &str, than: &str) -> bool {
    let read = |version| semver::Version::parse(version).ok();
    read(version)
        .zip(read(than))
        .is_some_and(|(version, than)| version.cmp_precedence(&than).is_gt())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_before_a_release_have_their_order_too() {
        let order = [
            "0.9.10",
            "1.0.0-alpha.7",
            "1.0.0-alpha.9",
            "1.0.0-alpha.10",
            "1.0.0-alpha8",
            "1.0.0-alpha9",
            "1.0.0-beta.1",
            "1.0.0",
            "1.0.10",
        ];
        for (at, version) in order.iter().enumerate() {
            for (than, other) in order.iter().enumerate() {
                assert_eq!(newer(version, other), at > than, "{version} {other}");
            }
        }
        for strange in ["", "1.0", "next", "v1.0.0"] {
            assert!(!newer(strange, "1.0.0") && !newer("1.0.0", strange));
        }
    }
}
