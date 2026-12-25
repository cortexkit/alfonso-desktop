use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rune::ImageCache;

use super::*;

/// A PNG of `width` by `height` pixels, each row a shade of its own, so a
/// part cut from it says where it came from.
fn rows_png(width: u32, height: u32) -> Vec<u8> {
    use image::ImageEncoder;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let shade = (y % 251) as u8;
        for x in 0..width {
            rgba.extend_from_slice(&[shade, (x % 241) as u8, 90, 255]);
        }
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
        .unwrap();
    png
}

/// A picture taller than Rune decodes whole, which left its frame empty,
/// shows scaled to its frame, its shape kept.
#[test]
fn a_picture_past_rune_s_whole_load_side_shows_scaled_to_its_frame() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let tall: Arc<[u8]> = Arc::from(rows_png(800, 9000));
    assert!(
        cache.load(tall.clone()).wait().is_err(),
        "Rune decodes no picture whole past 8192 pixels a side"
    );
    let shown = preview(&cache, tall, 2048);
    let [w, h] = shown.wait().expect("the preview decodes");
    assert_eq!(h, 2048, "fitted to the frame's square");
    assert!(
        (w as f32 / h as f32 - 800. / 9000.).abs() < 0.01,
        "{w} x {h}"
    );
}

/// A picture no larger than its frame, or one that may move, decodes
/// whole, as Rune always decoded them.
#[test]
fn a_picture_that_fits_its_frame_decodes_whole() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let small: Arc<[u8]> = Arc::from(rows_png(300, 200));
    assert_eq!(preview(&cache, small, 512).wait(), Ok([300, 200]));
    let large: Arc<[u8]> = Arc::from(rows_png(1200, 900));
    assert_eq!(preview(&cache, large, 512).wait(), Ok([512, 384]));
    let mut moving = rows_png(1200, 900);
    // An animation chunk before the image data marks an APNG.
    let at = moving
        .windows(4)
        .position(|chunk| chunk == b"IDAT")
        .unwrap()
        - 4;
    moving.splice(at..at, *b"\0\0\0\x08acTL\0\0\0\x01\0\0\0\0\0\0\0\0");
    assert!(may_move(&moving));
    assert!(!may_move(&rows_png(30, 20)));
}

/// A frame's side rounds up to the next of a few sizes, so a frame resized
/// a little keeps its preview.
#[test]
fn a_frame_s_side_rounds_up_to_the_next_preview_size() {
    assert_eq!(box_side(600., 2.), 1536);
    assert_eq!(box_side(512., 1.), 512);
    assert_eq!(box_side(513., 1.), 768);
    assert_eq!(box_side(5000., 2.), FULL_SIDE);
}

/// A file that isn't a picture, and one past the largest the app shows,
/// say why, each logged once however often it is drawn, with its size and
/// the limit.
#[test]
fn a_picture_that_can_t_be_shown_says_why() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let corrupt: Arc<[u8]> = Arc::from(&b"\x89PNG\r\n\x1a\nnot a picture"[..]);
    let image = preview(&cache, corrupt.clone(), 1024);
    image.wait().expect_err("a corrupt file fails");
    let wide = rows_png(70_000, 1);
    assert_eq!(
        failure(Some(&wide), "image exceeds pixel budget"),
        Failure::TooLarge
    );
    let failures = Decodes::default();
    let logs = alfonso_core::log::capture(|| {
        for _ in 0..3 {
            assert_eq!(
                failed(&failures, &image, Some(&corrupt), "the reader"),
                Some(Failure::Unreadable)
            );
        }
        log_failure("the reader", Some(&wide), "too large", Failure::TooLarge);
    });
    assert_eq!(logs.len(), 2, "{logs:?}");
    assert!(logs[0].contains("picture: the reader:"), "{logs:?}");
    assert!(
        logs[1].contains("a picture 70000 x 1") && logs[1].contains("65536 pixels a side"),
        "{logs:?}"
    );
    let fine = preview(&cache, Arc::from(rows_png(20, 20)), 1024);
    fine.wait().unwrap();
    assert_eq!(failed(&failures, &fine, None, "the reader"), None);
}

/// The tiles a view shows are those under it and one round them, and each
/// is cut from where it sits in the picture.
#[test]
fn zoom_shows_the_tiles_in_view_and_one_round_them() {
    // 2000 by 1500: four columns and three rows of 512-pixel tiles.
    assert_eq!(
        tiles_in_view(2000, 1500, [600., 600., 900., 900.]),
        [
            (0, 0),
            (1, 0),
            (2, 0),
            (0, 1),
            (1, 1),
            (2, 1),
            (0, 2),
            (1, 2),
            (2, 2),
        ]
    );
    assert_eq!(
        tiles_in_view(2000, 1500, [1900., 1400., 1999., 1499.]).len(),
        4
    );
    let cache = ImageCache::new(Arc::new(|| {}));
    let full = rune::image::decode_full_rgba(&rows_png(700, 9000), limits()).unwrap();
    let (image, [left, top, width, height]) = tile(&cache, &full, (1, 3));
    assert_eq!([left, top, width, height], [512, 1536, 188, 512]);
    assert_eq!(image.wait(), Ok([188, 512]));
    // The tile's first pixel is the picture's at 512, 1536.
    let first = &full.rgba[(1536 * 700 + 512) * 4..][..4];
    assert_eq!(first, [(1536 % 251) as u8, (512 % 241) as u8, 90, 255]);
}

/// A picture past Rune's whole-load side decodes at its full size on a
/// thread of its own, which wakes the window; one within it, whole on
/// Rune's decoders. Both are kept for the next zoom within 256 MB, the
/// one shown last whatever it takes, and let go a minute after they last
/// showed.
#[test]
fn pictures_at_full_size_are_kept_for_a_while_within_their_bound() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let woken = Arc::new(AtomicUsize::new(0));
    let wakes = woken.clone();
    let wake: rune::Waker = Arc::new(move || {
        wakes.fetch_add(1, Ordering::SeqCst);
    });
    let full = FullPictures::default();
    let at = Instant::now();
    let tall: Arc<[u8]> = Arc::from(rows_png(64, 9000));
    let Full::Tiled(done) = full.get(&tall, &cache, &wake, at) else {
        panic!("past 8192 a side it is decoded apart")
    };
    let decoded = done.wait().as_ref().expect("decoded in full");
    assert_eq!((decoded.width, decoded.height), (64, 9000));
    // The thread wakes the window just after it hands the pixels over.
    let deadline = Instant::now() + Duration::from_secs(30);
    while woken.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline, "the window was never woken");
        std::thread::yield_now();
    }
    let small: Arc<[u8]> = Arc::from(rows_png(640, 480));
    let Full::Whole(image) = full.get(&small, &cache, &wake, at) else {
        panic!("within 8192 Rune decodes it whole")
    };
    assert_eq!(image.wait(), Ok([640, 480]));
    // Shown again: the same decode, not a new one.
    assert!(
        matches!(full.get(&tall, &cache, &wake, at), Full::Tiled(again) if Arc::ptr_eq(&again, &done))
    );
    assert_eq!(full.count(), 2);
    assert_eq!(
        full.keep(at + Duration::from_secs(1)),
        Some(KEEP_FOR - Duration::from_secs(1))
    );
    assert_eq!(full.keep(at + KEEP_FOR), None);
    assert_eq!(full.count(), 0, "let go a minute after they last showed");
}

/// Past 256 MB together, the least recently shown go first, and the one
/// shown last stays whatever it takes.
#[test]
fn pictures_at_full_size_stay_within_256_mb() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let wake: rune::Waker = Arc::new(|| {});
    let full = FullPictures::default();
    let at = Instant::now();
    // Each 3584 by 3584: 51 MB of pixels, 68 MB with Rune's smaller copies.
    let png = rows_png(3584, 3584);
    let pngs: Vec<Arc<[u8]>> = (0..4u8)
        .map(|seed| {
            // Different bytes for each, all decoding alike: a PNG decoder
            // reads nothing after its end.
            let mut png = png.clone();
            png.push(seed);
            Arc::from(png)
        })
        .collect();
    for (index, png) in pngs.iter().enumerate() {
        let now = at + Duration::from_secs(index as u64);
        if let Full::Whole(image) = full.get(png, &cache, &wake, now) {
            image.wait().ok();
        }
        full.keep(now);
    }
    assert_eq!(full.count(), 3, "four are past the bound");
    assert_eq!(FULL_BYTES, 256 << 20);
}
