use std::path::Path;

use super::{fixture_rows as fixtures, *};

fn ready<'a>(creatures: &'a Creatures, agent: &Agent, mood: Mood, points: f32) -> &'a Image {
    let Drawn::Picture(picture) = creatures.of(agent, mood, Source::Live, points) else {
        panic!(
            "{} has no picture for {mood:?} at {points} points",
            agent.id
        );
    };
    picture
}

fn cache(wait: bool) -> Creatures {
    let mut creatures = Creatures::default();
    creatures.start(Arc::new(|| {}), wait);
    creatures
}

#[test]
fn blocked_faces_match_the_recordings_and_the_desktop_render_options() {
    use avatar::{Alpha, GroundShadow, ImageOptions};
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(serde::Deserialize)]
    struct Manifest {
        entries: Vec<fixtures::Entry>,
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/avatar-blocked-face-v1");
    let manifest: Manifest =
        serde_json::from_slice(&std::fs::read(root.join("manifest.json")).unwrap()).unwrap();
    let mut families = BTreeMap::<_, BTreeSet<_>>::new();
    for row in manifest.entries {
        if row.mood != "blocked"
            || row.size_px != 256
            || row.ground_shadow != "keep"
            || row.alpha != "premultiplied"
        {
            continue;
        }
        let kind = row.avatar_type.as_str();
        let version = if kind == avatar::WILD { 5 } else { 3 };
        if row.version != version {
            continue;
        }
        let genome = std::fs::read_to_string(root.join(format!("{}.hex", row.genome))).unwrap();
        let bytes = hex::decode(genome.trim()).unwrap();
        let recorded = image::open(root.join(&row.file)).unwrap().into_rgba8();
        let render = |ground_shadow, alpha| {
            avatar::render_image(
                &bytes,
                kind,
                version,
                avatar::Mood::Blocked,
                256,
                &ImageOptions {
                    ground_shadow,
                    alpha,
                },
            )
            .unwrap()
        };
        let original = render(GroundShadow::Keep, Alpha::Premultiplied);
        assert_eq!(recorded.dimensions(), (256, 256));
        assert!(
            original.pixels == *recorded.as_raw(),
            "{} differs from the original",
            row.file
        );
        let prepared = Prepared::read(&fixtures::stored(&genome, kind, version)).unwrap();
        let shown = prepared.image(Mood::Blocked, 256).unwrap();
        assert!(
            shown.pixels == render(GroundShadow::Drop, Alpha::Straight).pixels,
            "{} has the wrong mood or transparency",
            row.file
        );
        assert!(
            shown.pixels != prepared.image(Mood::Neutral, 256).unwrap().pixels,
            "{} is neutral",
            row.file
        );
        assert!(
            families
                .entry(row.avatar_type)
                .or_default()
                .insert(row.genome)
        );
    }
    assert_eq!(families.len(), 7);
    for kind in [
        avatar::WILD,
        avatar::WILD_PLUS,
        avatar::SPROUTS,
        avatar::SMALL_ROBOTS,
        avatar::DRAWN_HEADS,
        avatar::KNITTED_TOYS,
        avatar::PIXEL_CRITTERS,
    ] {
        assert_eq!(families[kind].len(), 4, "{kind}");
    }
}

/// New avatars have the richest version of every type. A Fonso that has the one
/// before it keeps its look.
#[test]
fn the_version_before_the_offered_one_keeps_its_look() {
    for kind in [
        avatar::WILD,
        avatar::WILD_PLUS,
        avatar::SPROUTS,
        avatar::SMALL_ROBOTS,
        avatar::DRAWN_HEADS,
        avatar::KNITTED_TOYS,
        avatar::PIXEL_CRITTERS,
    ] {
        let before = if kind == avatar::WILD { 5 } else { 3 };
        let genome = &fixtures::entries()[0].stored().genome;
        let drawn = |version| {
            Prepared::read(&fixtures::stored(genome, kind, version))
                .unwrap()
                .image(Mood::Neutral, 256)
                .unwrap()
                .pixels
        };
        let offered = avatar_kind(kind).unwrap().current_version;
        assert_eq!(offered, before + 1, "{kind}");
        assert!(
            drawn(before) != drawn(offered),
            "{kind} draws the offered look"
        );
    }
}

#[test]
fn every_pinned_avatar_matches_its_decoded_golden() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/avatar-image-v1");
    let entries = fixtures::entries();
    assert_eq!(entries.len(), 7);
    for row in entries {
        assert_eq!(
            (
                row.mood.as_str(),
                row.size_px,
                row.ground_shadow.as_str(),
                row.alpha.as_str()
            ),
            ("neutral", 256, "drop", "straight")
        );
        let native = Prepared::read(&row.stored())
            .unwrap()
            .image(Mood::Neutral, row.size_px)
            .unwrap();
        let golden = image::open(root.join(&row.file)).unwrap().into_rgba8();
        assert_eq!(
            golden.dimensions(),
            (native.size_px, native.size_px),
            "{}",
            row.file
        );
        assert!(
            golden.as_raw() == &native.pixels,
            "{}: decoded RGBA pixels differ",
            row.file
        );
    }
}

#[test]
fn wait_takes_every_size_of_each_pinned_type_at_once() {
    let (model, genomes) = fixtures::fleet(
        fixtures::entries()
            .iter()
            .map(fixtures::Entry::stored)
            .collect(),
    );
    let mut creatures = cache(true);
    assert!(creatures.ensure(&model, &genomes, None, None));
    assert!(!creatures.ensure(&model, &genomes, None, None));
    for agent in &model.agents {
        for points in POINT_SIZES {
            assert_eq!(
                ready(&creatures, agent, model.mood(agent), points.into())
                    .pixels()
                    .size(),
                (u32::from(points) * 2, u32::from(points) * 2)
            );
        }
    }
}

#[test]
fn a_folded_paper_creature_is_offered_last_and_drawn_without_a_shadow() {
    let kind = "creature.folded-paper";
    let offered = avatar::types();
    assert_eq!(offered.len(), 8);
    assert_eq!(offered.last().unwrap().wire, kind);
    let saved = fixtures::stored(fixtures::GENOME_B, kind, 1);
    let prepared = Prepared::read(&saved).unwrap();
    let genome = hex::decode(saved.genome.trim()).unwrap();
    for size in [24, 92] {
        let image = prepared.image(Mood::Neutral, size).unwrap();
        assert!(
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0)
        );
        let expected = avatar::render_image(
            &genome,
            kind,
            1,
            avatar::Mood::Neutral,
            size,
            &avatar::ImageOptions {
                ground_shadow: avatar::GroundShadow::Keep,
                alpha: avatar::Alpha::Straight,
            },
        )
        .unwrap();
        assert!(
            image.pixels == expected.pixels,
            "paper animals have no ground shadow"
        );
    }
}

/// It is drawn before it is offered, so that every app can show it by then. Its
/// pattern has no face: only the outline says how the Fonso is.
#[test]
fn an_abstract_avatar_is_drawn_but_not_offered_and_its_outline_shows_the_mood() {
    let kind = "creature.abstract";
    assert!(avatar::types().iter().all(|offered| offered.wire != kind));
    let saved = fixtures::stored(fixtures::GENOME_B, kind, 1);
    let prepared = Prepared::read(&saved).unwrap();
    for size in [24, 92] {
        let at = |mood| prepared.image(mood, size).unwrap().pixels;
        assert!(at(Mood::Neutral) != at(Mood::Sleepy), "at {size}");
    }
}

#[test]
fn a_creature_stored_as_version_2_is_drawn_as_that_version() {
    let render = |version| {
        Prepared::read(&fixtures::stored(fixtures::GENOME_B, avatar::WILD, version))
            .unwrap()
            .image(Mood::Sleepy, 92)
            .unwrap()
    };
    assert!(
        render(1).pixels != render(2).pixels,
        "v2 draws sleepy eyelids on the stretched eyes"
    );
}

#[test]
fn stored_colour_versions_draw_at_the_saved_version() {
    let pairs = [
        (avatar::WILD, 4),
        (avatar::WILD_PLUS, 2),
        (avatar::SPROUTS, 2),
        (avatar::PIXEL_CRITTERS, 2),
        (avatar::KNITTED_TOYS, 2),
        (avatar::SMALL_ROBOTS, 2),
        (avatar::DRAWN_HEADS, 2),
    ];
    let mut bytes = hex::decode(fixtures::GENOME_B.trim()).unwrap();
    // Turn the new colours on so a fallback to the previous version is visible.
    bytes[16_002] |= 1;
    let genome = hex::encode(bytes);
    for (kind, version) in pairs {
        let render = |version| {
            Prepared::read(&fixtures::stored(&genome, kind, version))
                .unwrap()
                .image(Mood::Neutral, 92)
                .unwrap_or_else(|error| panic!("{kind} version {version} did not draw: {error}"))
                .pixels
        };
        let pixels = render(version);
        assert!(
            pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0),
            "{kind} version {version} drew no visible pixels"
        );
        assert!(
            pixels != render(version - 1),
            "{kind} version {version} did not draw in the new colours"
        );
    }
}

fn rejection(kind: &str, version: u32) -> Vec<String> {
    let row = || fixtures::stored(fixtures::GENOME_B, kind, version);
    let (mut model, mut genomes) = fixtures::fleet(vec![row(), row()]);
    let fingerprint = model.agents[0].creature.clone().unwrap();
    model.agents[1].creature = Some(fingerprint.clone());
    genomes.by_agent.get_mut(&model.agents[1].id).unwrap().0 = fingerprint;
    let mut creatures = cache(false);
    let mut queued = Vec::new();
    assert!(!creatures.ensure_with(&model, &genomes, None, Some(|job| queued.push(job))));
    assert_eq!(queued.len(), 2);
    let mut logs = Vec::new();
    for job in queued.drain(..) {
        creatures.take_logged(job.draw(), &model, None, |_, reason| {
            logs.push(reason.to_string())
        });
    }
    for agent in &model.agents {
        assert!(
            matches!(
                creatures.of(agent, Mood::Neutral, Source::Live, 24.),
                Drawn::Cannot
            ),
            "an unsupported avatar must draw nothing"
        );
    }
    assert!(!creatures.ensure_with(&model, &genomes, None, Some(|job| queued.push(job))));
    assert!(queued.is_empty(), "a refused row must not be queued again");
    assert_eq!(logs.len(), 1, "log one refusal per avatar");
    logs
}

#[test]
fn an_unknown_avatar_type_draws_nothing_and_logs_once() {
    assert!(rejection("creature.unknown", 2)[0].contains("unsupported avatar type"));
}

#[test]
fn an_unknown_avatar_version_draws_nothing_and_logs_once() {
    assert!(rejection(avatar::WILD, 99)[0].contains("unsupported avatar version 99"));
}

#[test]
fn a_new_creature_that_cant_be_drawn_doesnt_leave_the_old_one_standing() {
    let (mut model, mut genomes) =
        fixtures::fleet(vec![fixtures::stored(fixtures::GENOME_B, avatar::WILD, 2)]);
    let mut creatures = cache(true);
    assert!(creatures.ensure(&model, &genomes, None, None));
    let drawn = |creatures: &Creatures, model: &Model| {
        matches!(
            creatures.of(&model.agents[0], Mood::Neutral, Source::Live, 24.),
            Drawn::Picture(_)
        )
    };
    assert!(drawn(&creatures, &model));

    model.agents[0].creature = Some("next".into());
    assert!(
        drawn(&creatures, &model),
        "the old one stays while the new one is made"
    );
    genomes.by_agent.insert(
        model.agents[0].id.clone(),
        (
            "next".into(),
            fixtures::stored(fixtures::GENOME_B, "creature.unknown", 2),
        ),
    );
    creatures.ensure(&model, &genomes, None, None);
    assert!(matches!(
        creatures.of(&model.agents[0], Mood::Neutral, Source::Live, 24.),
        Drawn::Cannot
    ));
}

#[test]
fn previous_mood_stands_in_until_the_next_complete_set_arrives() {
    let (mut model, genomes) =
        fixtures::fleet(vec![fixtures::stored(fixtures::GENOME_B, avatar::WILD, 2)]);
    let mut creatures = cache(true);
    assert!(creatures.ensure(&model, &genomes, None, None));
    let image = |creatures: &Creatures, model: &Model, mood| {
        ready(creatures, &model.agents[0], mood, 32.).id()
    };
    let marked = |job: Job, pixel: [u8; 4]| {
        // A renderer can draw some moods with identical pixels. Distinct
        // images let the cache assertions distinguish these completed sets.
        let cache = Arc::clone(&job.cache);
        let mut finished = job.draw();
        let replacement = cache.rgba(64, 64, pixel.repeat(64 * 64));
        replacement.wait().unwrap();
        finished.result.as_mut().unwrap().pictures[point_index(32.)] = replacement;
        finished
    };
    let neutral = image(&creatures, &model, Mood::Neutral);
    creatures.wait = false;
    model.agents[0].since = -2 * 86_400_000;
    assert_eq!(model.mood(&model.agents[0]), Mood::Sleepy);
    let mut queue = Vec::new();
    assert!(!creatures.ensure_with(&model, &genomes, None, Some(|job| queue.push(job))));
    assert_eq!(image(&creatures, &model, Mood::Sleepy), neutral);
    assert!(creatures.take(marked(queue.pop().unwrap(), [1, 0, 0, 255]), &model, None));
    let sleepy = image(&creatures, &model, Mood::Sleepy);
    assert!(
        sleepy != neutral,
        "the completed set replaced the neutral set"
    );

    model.agents[0].pending = Some(1);
    assert_eq!(model.mood(&model.agents[0]), Mood::Waiting);
    assert!(!creatures.ensure_with(&model, &genomes, None, Some(|job| queue.push(job))));
    assert_eq!(image(&creatures, &model, Mood::Waiting), sleepy);
    assert!(creatures.take(marked(queue.pop().unwrap(), [2, 0, 0, 255]), &model, None));
    let waiting = image(&creatures, &model, Mood::Waiting);
    assert!(waiting != sleepy);
    assert_eq!(
        image(&creatures, &model, Mood::Neutral),
        waiting,
        "the older mood was dropped"
    );
    assert_eq!(creatures.live.len(), 1);
}

#[test]
fn scale_change_keeps_old_pixels_until_new_fractional_sizes_arrive() {
    let (model, genomes) =
        fixtures::fleet(vec![fixtures::stored(fixtures::GENOME_B, avatar::WILD, 2)]);
    let agent = &model.agents[0];
    let mut creatures = cache(true);
    assert!(creatures.ensure(&model, &genomes, None, None));
    let size = |creatures: &Creatures| ready(creatures, agent, Mood::Neutral, 19.).pixels().size();
    assert_eq!(size(&creatures), (38, 38));
    assert!(creatures.saw_scale(1.25));
    assert!(!creatures.saw_scale(1.25));
    assert!(creatures.scale_changed());
    creatures.wait = false;
    let mut queue = Vec::new();
    assert!(!creatures.ensure_with(&model, &genomes, None, Some(|job| queue.push(job))));
    assert_eq!(size(&creatures), (38, 38));
    assert!(creatures.take(queue.pop().unwrap().draw(), &model, None));
    assert_eq!(
        size(&creatures),
        (24, 24),
        "round fractional device pixels up"
    );
    assert!(!creatures.scale_changed());
}

#[test]
fn an_arrival_for_a_scale_no_longer_drawn_does_not_replace_the_set() {
    let (model, genomes) =
        fixtures::fleet(vec![fixtures::stored(fixtures::GENOME_B, avatar::WILD, 2)]);
    let agent = &model.agents[0];
    let mut creatures = cache(true);
    creatures.ensure(&model, &genomes, None, None);
    creatures.wait = false;
    let mut queue = Vec::new();
    creatures.saw_scale(1.);
    creatures.ensure_with(&model, &genomes, None, Some(|job| queue.push(job)));
    creatures.saw_scale(1.5);
    assert!(!creatures.take(queue.pop().unwrap().draw(), &model, None));
    assert_eq!(
        ready(&creatures, agent, Mood::Neutral, 20.).pixels().size(),
        (40, 40)
    );
    creatures.ensure_with(&model, &genomes, None, Some(|job| queue.push(job)));
    assert!(creatures.take(queue.pop().unwrap().draw(), &model, None));
    assert_eq!(
        ready(&creatures, agent, Mood::Neutral, 20.).pixels().size(),
        (30, 30)
    );
}

#[test]
fn the_first_requested_mood_still_supplies_colour_when_its_picture_is_superseded() {
    let (mut model, genomes) =
        fixtures::fleet(vec![fixtures::stored(fixtures::GENOME_B, avatar::WILD, 2)]);
    let mut creatures = cache(false);
    let mut queue = Vec::new();
    creatures.ensure_with(&model, &genomes, None, Some(|job| queue.push(job)));
    model.agents[0].pending = Some(1);
    assert_eq!(model.mood(&model.agents[0]), Mood::Waiting);
    creatures.ensure_with(&model, &genomes, None, Some(|job| queue.push(job)));
    assert!(creatures.take(queue.pop().unwrap().draw(), &model, None));
    assert!(!creatures.take(queue.pop().unwrap().draw(), &model, None));
    creatures.colour(&mut model, |_| {});
    // The two moods' pixels differ a little in hue. The accent takes its hue
    // from the creature's background, which is the same in every mood, so
    // the colour kept is compared whole.
    let prepared = Prepared::read(&fixtures::stored(fixtures::GENOME_B, avatar::WILD, 2)).unwrap();
    let [neutral, waiting] =
        [Mood::Neutral, Mood::Waiting].map(|mood| prepared.hue(mood).unwrap().unwrap());
    assert_ne!(neutral, waiting);
    assert!(
        matches!(
            creatures.hues.get("00000000"),
            Some(Colour::Known(Some(kept))) if *kept == neutral
        ),
        "the neutral request's colour must win, not the waiting request's"
    );
    assert_eq!(model.agents[0].accent, "#745f99");
}

#[test]
fn pinned_classic_and_wild_accent_and_wash_equal_the_svg_paths() {
    const MOODS: [Mood; 5] = [
        Mood::Neutral,
        Mood::Working,
        Mood::Waiting,
        Mood::Sleepy,
        Mood::Blocked,
    ];
    // Measured with the old renderer before replacing the SVG path.
    let classic = [("#3a8799", "#dbf5fb"); 5];
    let wild_a = [
        ("#7e993e", "#f1fbdb"),
        ("#7e993e", "#f1fbdb"),
        ("#7e993e", "#f1fbdb"),
        ("#7e993e", "#f2fbdb"),
        ("#7e993e", "#f1fbdb"),
    ];
    let wild_b_v2 = [
        ("#84995f", "#effbdb"),
        ("#84995f", "#effbdb"),
        ("#83995f", "#effbdb"),
        ("#84995f", "#effbdb"),
        ("#83995f", "#effbdb"),
    ];
    let mut wild_b_v1 = wild_b_v2;
    wild_b_v1[1] = ("#84995f", "#f0fbdb");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let rows = [
        (
            "avatar-vectors/cover_point_count_5.hex",
            avatar::CLASSIC,
            2,
            classic,
        ),
        ("avatar-vectors/wild-port-0005.hex", avatar::WILD, 1, wild_a),
        (
            "avatar-vectors/wild-port-0022.hex",
            avatar::WILD,
            1,
            wild_b_v1,
        ),
        (
            "avatar-vectors/wild-port-0022.hex",
            avatar::WILD,
            2,
            wild_b_v2,
        ),
        (
            "avatar-image-v1/wild-port-0005.hex",
            avatar::WILD,
            1,
            wild_a,
        ),
        (
            "avatar-image-v1/wild-port-0022.hex",
            avatar::WILD,
            2,
            wild_b_v2,
        ),
    ];
    for (name, kind, version, expected) in rows {
        let genome = std::fs::read_to_string(root.join(name)).unwrap();
        let prepared = Prepared::read(&fixtures::stored(&genome, kind, version)).unwrap();
        let ground = avatar::background_colour(&hex::decode(genome.trim()).unwrap(), kind, version)
            .ok()
            .map(|colour| [colour.r, colour.g, colour.b]);
        assert_eq!(
            ground.is_some(),
            kind != avatar::CLASSIC,
            "only classic has no background"
        );
        for (mood, expected) in MOODS.into_iter().zip(expected) {
            let hue = prepared.hue(mood).unwrap().unwrap();
            assert_eq!(hue.ground, ground, "{name} v{version} in {mood:?}");
            // The SVG path measured only the pixels. A creature with a
            // background takes its accent from the background's hue and its
            // identity colour's saturation instead (tested beside), so only
            // its wash still comes from the pixels.
            if ground.is_none() {
                assert_eq!(hue.accent(), expected.0, "{name} v{version} in {mood:?}");
            }
            assert_eq!(hue.wash(), expected.1, "{name} v{version} in {mood:?}");
        }
    }
}

// The pixels here are cyan and the background pink, so an accent that took
// its hue from the wrong one shows.
#[test]
fn the_accent_takes_the_backgrounds_hue_and_the_pixels_saturation_held_in_range() {
    let creature = |saturation| Hue {
        hue: 0.5,
        saturation,
        ground: Some([255, 204, 204]),
    };
    assert_eq!(
        creature(0.1).accent(),
        "#995f5f",
        "a dull creature's saturation is lifted to 0.38"
    );
    assert_eq!(
        creature(0.9).accent(),
        "#993a3a",
        "a vivid creature's saturation is held to 0.62"
    );
    assert_eq!(creature(0.4).accent(), "#995c5c");
    assert_eq!(creature(0.4).ground_hex().as_deref(), Some("#ffcccc"));
}

#[test]
fn a_grey_background_leaves_the_accent_the_pixels_hue_and_is_still_the_wash() {
    let creature = Hue {
        hue: 0.5,
        saturation: 0.4,
        ground: Some([240, 240, 240]),
    };
    assert_eq!(creature.accent(), "#5c9999", "the pixels' cyan");
    assert_eq!(creature.ground_hex().as_deref(), Some("#f0f0f0"));
}

#[test]
fn a_type_without_a_background_keeps_the_colours_of_its_pixels() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/avatar-vectors");
    let read = |name| std::fs::read_to_string(root.join(name)).unwrap();
    let (classic, wild) = (read("cover_point_count_5.hex"), read("wild-port-0022.hex"));
    let (mut model, genomes) = fixtures::fleet(vec![
        fixtures::stored(&classic, avatar::CLASSIC, 2),
        fixtures::stored(&wild, avatar::WILD, 2),
    ]);
    let mut creatures = cache(true);
    assert!(creatures.ensure(&model, &genomes, None, None));
    creatures.colour(&mut model, |_| {});
    let colours = |agent: &Agent| {
        (
            agent.accent.clone(),
            agent.tint.clone(),
            agent.ground.clone(),
        )
    };
    assert_eq!(
        colours(&model.agents[0]),
        ("#3a8799".into(), "#dbf5fb".into(), None),
        "classic keeps the accent and wash of its pixels"
    );
    let bytes = hex::decode(wild.trim()).unwrap();
    let ground = avatar::background_colour(&bytes, avatar::WILD, 2).expect("wild has a background");
    assert_eq!(
        model.agents[1].ground.as_deref(),
        Some(format!("#{:02x}{:02x}{:02x}", ground.r, ground.g, ground.b).as_str())
    );
    // Its accent's saturation is its identity colour's, as on the phone, not
    // its pixels'.
    let identity = avatar::identity_colour(&bytes, avatar::WILD, 2).unwrap();
    let [r, g, b] = [identity.r, identity.g, identity.b].map(|v| f64::from(v) / 255.);
    let top = r.max(g).max(b);
    let saturation = ((top - r.min(g).min(b)) / top) as f32;
    let prepared = Prepared::read(&fixtures::stored(&wild, avatar::WILD, 2)).unwrap();
    let hue = prepared.hue(Mood::Neutral).unwrap().unwrap();
    assert!(
        (hue.saturation - saturation).abs() < 1e-6,
        "accent saturation {} is not the identity colour's {saturation}",
        hue.saturation
    );
}

#[test]
#[ignore = "measures the cost of retaining a native set for each Fonso in the sample fleet"]
fn native_avatar_budget() {
    let (model, genomes) = fixtures::wild_fleet();
    let mut creatures = cache(true);
    let started = std::time::Instant::now();
    assert!(creatures.ensure(&model, &genomes, None, None));
    let elapsed = started.elapsed();
    let mut bytes = 0;
    for agent in &model.agents {
        for points in POINT_SIZES {
            let (width, height) = ready(&creatures, agent, model.mood(agent), points.into())
                .pixels()
                .size();
            bytes += u64::from(width) * u64::from(height) * 4;
        }
    }
    assert_eq!(creatures.live.len(), 43);
    println!("Native avatar budget: {bytes} bytes, {elapsed:?}");
    assert!(bytes <= 25_000_000);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "avatar size 21 points is not rendered natively")]
fn an_unlisted_live_size_explains_the_bad_slot_in_debug() {
    point_index(21.);
}

#[cfg(not(debug_assertions))]
#[test]
fn an_unlisted_live_size_uses_the_next_larger_one_in_release() {
    assert_eq!(POINT_SIZES[point_index(21.)], 22);
}

#[test]
#[ignore = "measures the window thread while its real inbox takes 43 native sets"]
fn native_avatar_inbox_budget() {
    use std::time::{Duration, Instant};

    use crate::state::{App, Options};

    const SIZE: (f32, f32) = (1400., 1000.);
    let spec = rune::AppSpec {
        setup: Some(|app: &mut App, wake| {
            app.setup(Arc::clone(&wake));
            app.creatures.start(Arc::clone(&wake), false);
            *app.live = Some(Live::for_avatar_benchmark(wake));
        }),
        poll: Some(|app: &mut App, _, tx| app.poll(tx)),
        families: ("System Font, Segoe UI, Inter", "ui-monospace"),
        ..rune::AppSpec::new(
            "Avatar timing",
            SIZE,
            || {
                App::with_config(
                    Options {
                        sample: true,
                        ..Options::default()
                    },
                    None,
                    true,
                )
            },
            crate::view,
        )
    };
    let mut rt = rune::App::new(spec).headless_runtime(SIZE, rune::Env::new(false, 2.));
    rt.frame(0.);
    let (model, genomes) = fixtures::wild_fleet();
    let started = Instant::now();
    rt.update(|app, _| {
        *app.model = model;
        *app.data.genomes = genomes;
        assert!(
            !app.creatures
                .ensure(&app.model, &app.data.genomes, None, app.live.as_ref())
        );
        assert!(
            app.creatures.live.is_empty(),
            "the window must not wait for an avatar render"
        );
    });
    let submission = started.elapsed();
    let mut longest = Duration::ZERO;
    while rt.state.creatures.live.len() != 43 {
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "did not receive all 43 sets through the inbox"
        );
        let frame = Instant::now();
        rt.frame(1. / 60.);
        longest = longest.max(frame.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
    println!(
        "Native avatar inbox: last set at {:?}; longest frame {longest:?}; initial submission {submission:?}",
        started.elapsed()
    );
}
