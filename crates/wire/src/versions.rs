//! Released versions, compared.

/// `X.Y.Z` as three numbers, the only form a released version has.
pub fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| {
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// Whether `version` is newer than `than`. Two versions that can't be
/// compared aren't.
pub fn newer(version: &str, than: &str) -> bool {
    numbers(version)
        .zip(numbers(than))
        .is_some_and(|(version, than)| version > than)
}
