use std::sync::LazyLock;

use alfonso_core::panes::details_dialog::AvatarKind;

/// The avatar types a person can pick, as the avatar library lists them: its
/// order, its names for people, and the version a new avatar is written at.
/// Every CortexKit app reads the same list, so they offer the same names and
/// write a version the others can draw. The app adds nothing to it.
pub(crate) static AVATAR_KINDS: LazyLock<Vec<AvatarKind>> = LazyLock::new(|| {
    avatar::types()
        .iter()
        .map(|kind| AvatarKind {
            wire: kind.wire,
            current_version: kind.current_version,
            label: kind.label,
        })
        .collect()
});

pub(crate) fn avatar_kind(wire: &str) -> Option<&'static AvatarKind> {
    AVATAR_KINDS.iter().find(|kind| kind.wire == wire)
}

#[cfg(test)]
#[test]
fn every_avatar_kind_the_library_lists_draws_at_the_picker_size() {
    use std::sync::Arc;

    use alfonso_core::{panes::details_dialog::GENOME_BYTES, wire::agent_details::Avatar};

    assert!(!AVATAR_KINDS.is_empty());
    // The older kind is drawn for the avatars that still store it, but it is
    // never offered for a new one.
    assert!(avatar_kind(avatar::CLASSIC).is_none());
    let genome: Arc<[u8]> = vec![63; GENOME_BYTES].into();
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    for kind in AVATAR_KINDS.iter() {
        let one = Avatar {
            wire: kind.wire.into(),
            version: kind.current_version,
            genome: Arc::clone(&genome),
        };
        let picture = super::picker_picture(&one, super::PickerSize::Tile, 1., &cache).unwrap();
        assert!(picture.is_ready(), "{} was not prepared", kind.wire);
    }
}
