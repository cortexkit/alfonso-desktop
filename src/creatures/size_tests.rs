use super::POINT_SIZES;

#[test]
fn avatar_picker_renders_the_exact_on_demand_sizes() {
    use std::sync::Arc;

    use alfonso_core::{panes::details_dialog::GENOME_BYTES, wire::agent_details::Avatar};

    use super::{AVATAR_KINDS, PickerSize, picker_picture};

    let kind = AVATAR_KINDS[3];
    let candidate = Avatar {
        wire: kind.wire.into(),
        version: kind.current_version,
        genome: vec![93; GENOME_BYTES].into(),
    };
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    assert!(
        !POINT_SIZES.contains(&104),
        "the picker preview is not a fleet slot"
    );
    for (slot, points) in [
        (PickerSize::Rest, 46),
        (PickerSize::Preview, 104),
        (PickerSize::Tile, 40),
        (PickerSize::Earlier, 28),
    ] {
        assert_eq!(slot.points(), points);
        for scale in [1., 1.25, 2.] {
            let image = picker_picture(&candidate, slot, scale, &cache).unwrap();
            let side = (f32::from(points) * scale).ceil() as u32;
            assert_eq!(
                image.size(),
                Some([side, side]),
                "{slot:?} at {scale}× needs its own raster"
            );
            let native = avatar::render_image(
                &candidate.genome,
                &candidate.wire,
                candidate.version,
                avatar::Mood::Neutral,
                side,
                &avatar::ImageOptions {
                    ground_shadow: avatar::GroundShadow::Drop,
                    alpha: avatar::Alpha::Straight,
                },
            )
            .unwrap();
            let expected = cache.rgba(side, side, native.pixels);
            expected.wait().unwrap();
            assert!(
                image.pixels().to_rgba().unwrap() == expected.pixels().to_rgba().unwrap(),
                "{slot:?} at {scale}× differs from the native raster"
            );
        }
    }
}
