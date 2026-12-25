use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rune::{Image, ImageCache};

use super::{DecodeClock, KEEP_BYTES, KEEP_FOR, KEEP_PICTURES, Pictures};
use crate::pictures::FULL_SIDE;

/// The size of a full-screen screenshot on a 16-inch MacBook Pro.
const SCREEN: (u32, u32) = (3456, 2160);

/// A PNG of `width` by `height` drawn like a screenshot: a sidebar and a
/// page on flat fills, rules between panels, and lines of short dark marks
/// where text would be, each line in one ink with its words laid out alike
/// on every row of it, as a line of text is, varied by `seed`. It
/// compresses and decodes as a screenshot does, where a flat fill or noise
/// would not: a 3440 by 15850 one, a long web page captured whole, comes
/// to about 2 MB, as such a capture does.
pub(crate) fn screenshot(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    let sidebar = w / 5;
    for (y, row) in rgba.chunks_exact_mut(w * 4).enumerate() {
        let side = [236, 236, 240, 255];
        let page = [255, 255, 255, 255];
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = if x < sidebar { side } else { page };
        }
        // A rule under every 120 rows, as between a page's sections.
        if y % 120 == 119 {
            row.as_chunks_mut::<4>().0.fill([214, 214, 220, 255]);
            continue;
        }
        // Text: in each line of 36 rows, the middle 18 carry marks a few
        // pixels wide, with gaps between words.
        if (y % 36) < 9 || (y % 36) >= 27 {
            continue;
        }
        let line = y / 36;
        let mut state = (0x9e37_79b9u32 ^ seed.wrapping_mul(0x85eb_ca6b))
            .wrapping_add((line as u32).wrapping_mul(0x2545_f491))
            | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let ink = (40 + next() % 60) as u8;
        let mut x = if line % 2 == 0 { 24 } else { sidebar + 48 };
        let end = if x < sidebar { sidebar - 24 } else { w - 48 };
        while x < end {
            let word = 20 + (next() % 90) as usize;
            for mark in (x..(x + word).min(end)).step_by(9) {
                row[mark * 4..((mark + 5).min(end)) * 4]
                    .as_chunks_mut::<4>()
                    .0
                    .fill([ink, ink, ink.saturating_add(8), 255]);
            }
            x += word + 14;
        }
    }
    encode(&rgba, width, height)
}

/// A PNG of `width` by `height` in one colour, quick to make and decode,
/// differing by `seed`.
fn flat(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let colour = seed.to_le_bytes();
    let rgba: Vec<u8> = std::iter::repeat_n(
        [colour[0], colour[1], colour[2], 255],
        (width * height) as usize,
    )
    .flatten()
    .collect();
    encode(&rgba, width, height)
}

/// A JPEG of `width` by `height` drawn like a camera's photo: light that
/// changes smoothly across the frame, broad shapes, and fine grain, at the
/// quality a phone saves, 90. It decodes as a photo does, where a flat fill
/// would decode far faster.
pub(crate) fn photo(width: u32, height: u32, seed: u32) -> Vec<u8> {
    use image::ImageEncoder;
    let mut state = 0x2545_f491u32 ^ seed.wrapping_mul(0x9e37_79b9);
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        for x in 0..width {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let grain = (state % 24) as f32 - 12.;
            let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
            let sky = 200. - 120. * fy;
            let hill = if fy > 0.55 + 0.1 * (fx * 9.).sin() {
                60.
            } else {
                0.
            };
            let r = sky * 0.7 + hill + 30. * (fx * 13.).sin() + grain;
            let g = sky * 0.8 + hill * 1.4 + 20. * (fy * 17.).cos() + grain;
            let b = sky - hill * 0.5 + grain;
            rgb.extend([r, g, b].map(|v| v.clamp(0., 255.) as u8));
        }
    }
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
        .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .expect("encode a JPEG");
    jpeg
}

fn encode(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    use image::ImageEncoder;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .expect("encode a PNG");
    png
}

/// The first `found` returns, asked again until it gives one or 30
/// seconds pass.
fn within<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(value) = found() {
            return value;
        }
        assert!(Instant::now() < deadline, "waited 30 s for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The decoders' waker stamps a picture when they reach it and when it
/// finishes, before any poll, and the next poll as the first after it.
#[test]
fn a_picture_s_decode_is_stamped_as_the_decoders_reach_it_and_as_it_finishes() {
    let clock = DecodeClock::default();
    let woken = Arc::new(AtomicUsize::new(0));
    let wakes = woken.clone();
    let cache = ImageCache::new(clock.waker(Arc::new(move || {
        wakes.fetch_add(1, Ordering::SeqCst);
    })));
    let png = screenshot(SCREEN.0, SCREEN.1, 0);
    let asked = Instant::now();
    let (picture, watch) = clock.load(&cache, Arc::from(png.as_slice()), FULL_SIDE, asked);
    assert_eq!(picture.wait(), Ok([SCREEN.0, SCREEN.1]));
    let span = within("the waker to stamp the decode", || {
        Some(watch.span()).filter(|span| span.decoded.is_some() && span.started.is_some())
    });
    assert!(woken.load(Ordering::SeqCst) >= 1, "the window was woken");
    let (started, decoded) = (span.started.unwrap(), span.decoded.unwrap());
    assert!(asked <= started && started <= decoded, "{span:?}");
    assert_eq!(span.framed, None, "no poll has run yet");
    let polled = Instant::now();
    clock.polled(polled);
    assert_eq!(watch.span().framed, Some(polled));
    clock.polled(polled + Duration::from_secs(1));
    assert_eq!(
        watch.span().framed,
        Some(polled),
        "only the first poll after the decode counts"
    );
}

/// Rune's decoders serve every image cache from one queue, in the order the
/// images were asked for: a picture asked for after a cache's other images
/// waits for them, whatever cache asked.
#[test]
fn a_picture_waits_behind_the_images_any_cache_asked_for_before_it() {
    let others = DecodeClock::default();
    let other_cache = ImageCache::new(others.waker(Arc::new(|| {})));
    let clock = DecodeClock::default();
    let cache = ImageCache::new(clock.waker(Arc::new(|| {})));
    let pngs: Vec<Vec<u8>> = (1..=8).map(|seed| flat(SCREEN.0, SCREEN.1, seed)).collect();
    let picture = flat(SCREEN.0, SCREEN.1, 9);
    let ahead: Vec<_> = pngs
        .iter()
        .map(|png| {
            others.load(
                &other_cache,
                Arc::from(png.as_slice()),
                FULL_SIDE,
                Instant::now(),
            )
        })
        .collect();
    let (image, watch) = clock.load(
        &cache,
        Arc::from(picture.as_slice()),
        FULL_SIDE,
        Instant::now(),
    );
    image.wait().ok();
    let started = within("the decoders to reach the picture", || watch.span().started);
    let finished: Vec<Instant> = ahead
        .iter()
        .map(|(image, watch)| {
            image.wait().ok();
            within("the waker to stamp an image ahead", || watch.span().decoded)
        })
        .collect();
    // At most four decoders run, each holding one image; so by the time
    // one took the probe, at least five of the eight ahead had finished.
    let before = finished.iter().filter(|done| **done <= started).count();
    assert!(
        before >= 5,
        "only {before} of the 8 images asked for first had finished when the decoders reached the picture"
    );
}

/// A picture read ahead waits while one in sight decodes, so that one
/// goes first, and while two of the reader's pictures decode; and it is
/// not decoded when the pictures wanted would pass the bounds with it.
#[test]
fn decoding_ahead_waits_for_the_picture_in_sight_and_goes_two_at_a_time() {
    use super::may_decode_ahead;

    // A 2560 by 1600 preview with its smaller copies.
    let preview = 20 << 20;
    assert!(may_decode_ahead(false, 0, 1, 2 * preview));
    assert!(
        !may_decode_ahead(true, 1, 1, 2 * preview),
        "the picture in sight decodes first"
    );
    assert!(may_decode_ahead(false, 1, 2, 3 * preview));
    assert!(
        !may_decode_ahead(false, 2, 2, 3 * preview),
        "two decode at a time at most"
    );
    assert!(!may_decode_ahead(false, 0, KEEP_PICTURES, 0));
    assert!(
        !may_decode_ahead(false, 0, 3, 4 * preview),
        "four previews are past the bound on decoded bytes"
    );
    assert!(4 * preview > KEEP_BYTES && 3 * preview <= KEEP_BYTES);
}

/// Shows `png` as `artifact` at `now`, decoded on `cache` and waited for.
fn show(
    pictures: &Pictures,
    cache: &ImageCache,
    artifact: &str,
    png: &[u8],
    now: Instant,
) -> Image {
    pictures
        .picture(artifact, png, FULL_SIDE, cache, true, now)
        .0
}

/// Going back to a file whose picture is kept shows the same decoded
/// picture, with nothing decoded again; the reader keeps five pictures at
/// most, letting go of the least recently shown first.
#[test]
fn the_reader_keeps_the_last_five_pictures_shown() {
    let pictures = Pictures::default();
    let cache = ImageCache::new(pictures.clock().waker(Arc::new(|| {})));
    let pngs: Vec<Vec<u8>> = (0..7).map(|seed| flat(320, 200, seed)).collect();
    let at = Instant::now();
    let mut asked = Vec::new();
    for (index, png) in pngs.iter().enumerate() {
        let now = at + Duration::from_secs(index as u64);
        let id = format!("art_{index}");
        let (_, watch) = pictures.picture(&id, png, FULL_SIDE, &cache, true, now);
        asked.push(watch.span().asked);
        pictures.keep(&[id], now);
    }
    assert_eq!(
        pictures.kept(),
        ["art_2", "art_3", "art_4", "art_5", "art_6"]
    );
    assert_eq!(KEEP_PICTURES, 5);
    // Back to the third: the kept picture, its decode asked for when it
    // first showed.
    let back = at + Duration::from_secs(10);
    let (_, watch) = pictures.picture("art_2", &pngs[2], FULL_SIDE, &cache, true, back);
    assert_eq!(watch.span().asked, asked[2], "going back decoded it again");
    pictures.keep(&["art_2".into()], back);
    assert_eq!(
        pictures.kept(),
        ["art_3", "art_4", "art_5", "art_6", "art_2"]
    );
    // The first was let go, so it decodes again.
    let (_, watch) = pictures.picture("art_0", &pngs[0], FULL_SIDE, &cache, true, back);
    assert_eq!(watch.span().asked, back);
}

/// The pictures out of sight hold at most 64 MB of decoded pixels
/// together, three 2560 by 1600 previews; those in sight are kept whatever
/// they take.
#[test]
fn the_reader_keeps_at_most_64_mb_of_decoded_pictures() {
    let pictures = Pictures::default();
    let cache = ImageCache::new(pictures.clock().waker(Arc::new(|| {})));
    let at = Instant::now();
    let ids: Vec<String> = (0..4).map(|index| format!("art_{index}")).collect();
    let pngs: Vec<Vec<u8>> = (0..4).map(|seed| flat(2560, 1600, seed)).collect();
    for (index, (id, png)) in ids.iter().zip(&pngs).enumerate() {
        let now = at + Duration::from_secs(index as u64);
        show(&pictures, &cache, id, png, now);
    }
    // All four in sight, in four readers: all kept.
    pictures.keep(&ids, at + Duration::from_secs(4));
    assert_eq!(pictures.kept().len(), 4);
    let one = pictures.kept_bytes() / 4;
    // Only the last in sight: the least recently shown goes.
    pictures.keep(&ids[3..], at + Duration::from_secs(5));
    assert_eq!(pictures.kept(), ["art_1", "art_2", "art_3"]);
    assert!(
        pictures.kept_bytes() <= KEEP_BYTES,
        "{}",
        pictures.kept_bytes()
    );
    // Each takes over a quarter of the bound, so four were past it.
    assert!(one > KEEP_BYTES / 4, "a preview decodes to {one} bytes");
}

/// A picture no reader has shown for a minute is let go, with its decoded
/// pixels: showing it again decodes it afresh.
#[test]
fn a_picture_out_of_sight_for_a_minute_is_let_go() {
    let pictures = Pictures::default();
    // A waker that stamps nothing: only the test's own polls take the
    // clock's hold on the picture, so no decoder thread holds it late.
    let cache = ImageCache::new(Arc::new(|| {}));
    let png = flat(SCREEN.0, SCREEN.1, 1);
    let at = Instant::now();
    drop(show(&pictures, &cache, "art", &png, at));
    pictures.clock().polled(at);
    let id = vec!["art".to_owned()];
    assert_eq!(pictures.keep(&id, at), None, "nothing out of sight");
    let left = at + Duration::from_secs(1);
    assert_eq!(
        pictures.keep(&[], left),
        Some(KEEP_FOR - Duration::from_secs(1))
    );
    let almost = at + KEEP_FOR - Duration::from_millis(1);
    assert_eq!(
        pictures.keep(&[], almost),
        Some(Duration::from_millis(1)),
        "still kept a moment before the minute is up"
    );
    assert_eq!(pictures.kept(), ["art"]);
    assert_eq!(pictures.keep(&[], at + KEEP_FOR), None);
    assert!(pictures.kept().is_empty());
    // Rune's cache hands back a picture something still holds, decoded.
    // Released, it decodes again: a 3456 by 2160 picture cannot have
    // finished by the time `load` returns. A decoder that has just
    // finished may hold it for a moment more, so this asks again.
    within("the decoded picture to be released", || {
        let again = cache.load(Arc::<[u8]>::from(png.as_slice()));
        (!again.is_ready()).then_some(())
    });
}

/// How long a screenshot takes from the bytes to the window, step by step,
/// on Rune's real decoders: alone, behind the creature pictures of twelve
/// Alfonsos changing mood together, and behind three other screenshots.
/// Prints its findings; run it by name with `--ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_a_screenshot_s_decode() {
    let clock = DecodeClock::default();
    let cache = ImageCache::new(clock.waker(Arc::new(|| {})));
    let others = ImageCache::new(Arc::new(|| {}));
    let shots: Vec<Vec<u8>> = (0..8)
        .map(|seed| screenshot(SCREEN.0, SCREEN.1, seed))
        .collect();
    eprintln!(
        "a {}x{} screenshot: {} KB as PNG",
        SCREEN.0,
        SCREEN.1,
        shots[0].len() / 1024
    );
    let measure = |label: &str, png: &[u8], ahead: &dyn Fn() -> Vec<Image>| {
        let held = ahead();
        let asked = Instant::now();
        let (picture, watch) = clock.load(&cache, Arc::from(png), FULL_SIDE, asked);
        picture.wait().ok();
        let span = within("the decode's stamps", || {
            Some(watch.span()).filter(|span| span.decoded.is_some() && span.started.is_some())
        });
        let ms =
            |from: Instant, to: Instant| to.saturating_duration_since(from).as_secs_f64() * 1e3;
        eprintln!(
            "{label}: {:.1} ms waiting for a decoder, {:.1} ms decoding, {} MB decoded",
            ms(asked, span.started.unwrap()),
            ms(span.started.unwrap(), span.decoded.unwrap()),
            picture.decoded_bytes() >> 20,
        );
        drop(held);
    };
    for (round, shot) in shots.iter().take(3).enumerate() {
        measure(&format!("alone, round {round}"), shot, &|| Vec::new());
    }
    let creatures = |seed: u8| {
        let others = &others;
        move || {
            // Each live creature set is fifteen sizes at twice their points;
            // those over 64 by 64 pixels wait in the decoders' queue.
            let mut images = Vec::new();
            for agent in 0..12u8 {
                for points in crate::creatures::POINT_SIZES {
                    let side = u32::from(points) * 2;
                    let mut pixels = vec![agent; (side * side * 4) as usize];
                    pixels[0] = seed;
                    images.push(others.rgba(side, side, pixels));
                }
            }
            images
        }
    };
    measure("behind 12 creature sets", &shots[3], &creatures(1));
    measure("behind 12 creature sets again", &shots[4], &creatures(2));
    measure("behind three screenshots", &shots[5], &|| {
        shots[6..8]
            .iter()
            .chain(&shots[0..1])
            .map(|png| others.load(Arc::<[u8]>::from(png.as_slice())))
            .collect()
    });
    // The same screenshot as a JPEG, as a photo or a design export is.
    let jpeg = {
        let rgba = image::load_from_memory(&shots[7]).unwrap().into_rgb8();
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode(&rgba, SCREEN.0, SCREEN.1, image::ExtendedColorType::Rgb8)
            .unwrap();
        jpeg
    };
    eprintln!("the same as JPEG at quality 90: {} KB", jpeg.len() / 1024);
    for round in 0..3 {
        measure(&format!("a JPEG alone, round {round}"), &jpeg, &|| {
            Vec::new()
        });
    }
    // The decoders Rune's path calls, with nothing else: the `image` crate
    // (the `png` crate for a PNG, zune-jpeg for a JPEG) to 8-bit RGBA.
    for (label, bytes) in [("PNG", &shots[1]), ("JPEG", &jpeg)] {
        for round in 0..3 {
            let at = Instant::now();
            let rgba = image::load_from_memory(bytes).unwrap().into_rgba8();
            eprintln!(
                "{label} decoded to RGBA by the image crate alone, round {round}: {:.1} ms ({}x{})",
                at.elapsed().as_secs_f64() * 1e3,
                rgba.width(),
                rgba.height()
            );
        }
    }
}
