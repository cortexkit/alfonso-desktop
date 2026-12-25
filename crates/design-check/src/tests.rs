use image::{Rgb, RgbImage};

use super::*;

fn solid(width: u32, height: u32, rgb: [u8; 3]) -> RgbImage {
    RgbImage::from_pixel(width, height, Rgb(rgb))
}

fn element(id: &str, x: f64, y: f64, w: f64, h: f64) -> Element {
    Element {
        id: id.into(),
        rect: Rect { x, y, w, h },
        text: false,
    }
}

fn capture(picture: RgbImage, scale: f64, boxes: Vec<Element>) -> Capture {
    let frame = Frame {
        board: "settings".into(),
        state: "long-values".into(),
        width: f64::from(picture.width()) / scale,
        height: f64::from(picture.height()) / scale,
        scale,
        boxes,
    };
    Capture::new(frame, picture).unwrap()
}

fn both(reference: &Capture, native: &Capture, tolerances: Tolerances) -> Comparison {
    compare(StatePictures::Both { reference, native }, tolerances)
}

#[test]
fn a_two_pixel_move_names_the_box_and_direction_but_one_pixel_matches() {
    let capture_with_box = |y| {
        capture(
            solid(16, 16, [255; 3]),
            1.0,
            vec![element("label:/keep_tokens", 2.0, y, 8.5, 4.0)],
        )
    };
    let reference = capture_with_box(4.0);
    let one = both(&reference, &capture_with_box(5.0), Tolerances::default());
    assert!(one.report.matched, "{:?}", one.report.findings);
    let two = both(&reference, &capture_with_box(6.0), Tolerances::default());
    assert!(!two.report.matched);
    assert_eq!(
        two.report.findings,
        ["label:/keep_tokens is 2 px lower (reference 2,4 8.5×4; app 2,6 8.5×4)"]
    );
    assert_eq!(two.report.boxes[0].delta.unwrap().y, 2.0);
    assert_eq!(*two.difference.unwrap().get_pixel(2, 6), Rgb([0, 93, 220]));
}

#[test]
fn a_missing_box_is_a_finding_and_an_extra_box_is_only_a_note() {
    let capture_with_box = |id| {
        capture(
            solid(16, 16, [255; 3]),
            1.0,
            vec![element(id, 2.0, 2.0, 5.0, 3.0)],
        )
    };
    let reference = capture_with_box("label");
    let native = capture_with_box("extra");
    let result = both(&reference, &native, Tolerances::default()).report;
    assert_eq!(result.findings, ["label is missing from the app"]);
    assert_eq!(result.notes, ["extra in the app has no reference box"]);
    assert!(!result.matched);
    let reference = capture(solid(16, 16, [255; 3]), 1.0, vec![]);
    assert!(
        both(&reference, &native, Tolerances::default())
            .report
            .matched
    );
}

#[test]
fn the_background_uses_the_mode_and_allows_a_difference_at_the_tolerance() {
    let capture_with_background = |red| {
        let mut picture = solid(16, 16, [200, 210, 220]);
        for y in 4..8 {
            for x in 4..8 {
                picture.put_pixel(x, y, Rgb([red, 90, 100]));
            }
        }
        picture.put_pixel(4, 4, Rgb([0; 3]));
        capture(picture, 1.0, vec![element("row", 4.0, 4.0, 4.0, 4.0)])
    };
    let reference = capture_with_background(80);
    let near = both(
        &reference,
        &capture_with_background(92),
        Tolerances::default(),
    )
    .report;
    assert!(near.matched, "{:?}", near.findings);
    let changed = both(
        &reference,
        &capture_with_background(93),
        Tolerances::default(),
    )
    .report;
    assert_eq!(
        changed.findings,
        ["row background is #505a64 in the reference and #5d5a64 in the app"]
    );
    assert!(!changed.matched);
}

fn soft_text(ink: Option<[u8; 3]>, fringe: u16, is_text: bool) -> Capture {
    let mut picture = solid(10, 10, [255; 3]);
    if let Some(ink) = ink {
        for (x, coverage) in (2..7).zip([fringe, 65, 100, 65, fringe]) {
            let mixed = ink.map(|c| (255 - (255 - u16::from(c)) * coverage / 100) as u8);
            picture.put_pixel(x, 4, Rgb(mixed));
        }
    }
    let mut label = element("label", 1.0, 1.0, 8.0, 8.0);
    label.text = is_text;
    capture(picture, 1.0, vec![label])
}

#[test]
fn soft_text_checks_ink_not_fringe_and_reports_no_text() {
    let reference = soft_text(Some([32, 38, 44]), 25, true);
    let same = both(
        &reference,
        &soft_text(Some([32, 38, 44]), 40, false),
        Tolerances::default(),
    )
    .report;
    assert!(same.matched, "{:?}", same.findings);
    let within = both(
        &reference,
        &soft_text(Some([56, 62, 68]), 25, false),
        Tolerances::default(),
    )
    .report;
    assert!(within.matched, "{:?}", within.findings);
    let changed = both(
        &reference,
        &soft_text(Some([57, 38, 44]), 25, false),
        Tolerances::default(),
    )
    .report;
    assert_eq!(
        changed.findings,
        ["label ink is #20262c in the reference and #39262c in the app"]
    );
    let empty = both(
        &reference,
        &soft_text(None, 25, false),
        Tolerances {
            picture_limit: 1.0,
            ..Tolerances::default()
        },
    )
    .report;
    assert_eq!(empty.findings, ["label has no text drawn in the app"]);
    assert!(!empty.matched);
}

#[test]
fn picture_comparison_finds_a_missing_block_but_not_a_thin_shifted_line() {
    let blank = solid(64, 32, [255; 3]);
    let mut block = blank.clone();
    for y in 10..20 {
        for x in 10..20 {
            block.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    let block = capture(block, 1.0, vec![]);
    let identical = both(&block, &block, Tolerances::default());
    assert!(identical.report.matched);
    assert_eq!(identical.report.picture_share, Some(0.0));
    let missing = both(
        &block,
        &capture(blank.clone(), 1.0, vec![]),
        Tolerances::default(),
    );
    assert!(missing.report.picture_share.unwrap() > 0.02);
    assert_eq!(missing.report.findings.len(), 1);
    assert_eq!(
        *missing.difference.unwrap().get_pixel(14, 14),
        Rgb([255, 0, 0])
    );
    let line = |row| {
        let mut picture = blank.clone();
        // Two such lines occupy more than 2% of the picture without the blur.
        for x in 8..56 {
            picture.put_pixel(x, row, Rgb([165; 3]));
        }
        capture(picture, 1.0, vec![])
    };
    let shifted = both(&line(14), &line(15), Tolerances::default()).report;
    assert!(shifted.matched, "{:?}", shifted.findings);
    assert!(shifted.picture_share.unwrap() < 0.02);
}

#[test]
fn scales_two_and_one_match_including_their_box_samples() {
    let pictured_box = || vec![element("square", 2.0, 3.0, 4.0, 3.0)];
    let small = RgbImage::from_fn(12, 12, |x, y| {
        Rgb(if (2..6).contains(&x) && (3..6).contains(&y) {
            [0, 10, 20]
        } else {
            [255; 3]
        })
    });
    let large = RgbImage::from_fn(24, 24, |x, y| *small.get_pixel(x / 2, y / 2));
    let result = both(
        &capture(large, 2.0, pictured_box()),
        &capture(small, 1.0, pictured_box()),
        Tolerances::default(),
    )
    .report;
    assert!(result.matched, "{:?}", result.findings);
    assert_eq!(result.picture_share, Some(0.0));
    assert_eq!(result.boxes[0].picture_share, Some(0.0));
}

#[test]
fn a_ten_pixel_frame_height_change_is_a_finding_even_when_the_pictures_match() {
    let reference = capture(solid(16, 16, [255; 3]), 1.0, vec![]);
    let mut native = capture(solid(16, 16, [255; 3]), 1.0, vec![]);
    native.frame.height += 10.0;
    let result = both(&reference, &native, Tolerances::default()).report;
    assert_eq!(result.picture_share, Some(0.0));
    assert_eq!(
        result.findings,
        ["The frame is 10 px taller in the app (reference height 16 px; app height 26 px)"]
    );
    assert!(!result.matched);
}

#[test]
fn unpaired_states_distinguish_a_missing_app_from_an_extra_app() {
    let capture = capture(
        solid(8, 8, [255; 3]),
        1.0,
        vec![element("row", 0.0, 0.0, 4.0, 4.0)],
    );
    let missing = compare(
        StatePictures::ReferenceOnly(&capture),
        Tolerances::default(),
    );
    assert_eq!(missing.report.findings, ["The app picture is missing"]);
    assert!(!missing.report.matched);
    assert!(missing.difference.is_none());
    let extra = compare(StatePictures::NativeOnly(&capture), Tolerances::default());
    assert_eq!(extra.report.notes, ["This app picture has no reference"]);
    assert!(extra.report.matched);
    assert!(extra.report.picture_share.is_none());
    assert_eq!(extra.report.boxes[0].native.len(), 1);
}

#[test]
fn duplicate_boxes_are_reported_on_both_sides_without_inventing_a_pair() {
    let duplicated = || {
        capture(
            solid(10, 10, [255; 3]),
            1.0,
            vec![
                element("row", 0.0, 0.0, 4.0, 4.0),
                element("row", 0.0, 4.0, 4.0, 4.0),
            ],
        )
    };
    let found = both(&duplicated(), &duplicated(), Tolerances::default()).report;
    assert_eq!(
        found.findings,
        [
            "row appears 2 times in the reference",
            "row appears 2 times in the app"
        ]
    );
    let row = &found.boxes[0];
    assert_eq!((row.reference.len(), row.native.len()), (2, 2));
    assert!(row.delta.is_none());
    assert!(row.picture_share.is_none());
}

#[test]
fn picture_sizes_count_both_uncovered_edges_but_not_the_empty_corner() {
    let wide = capture(solid(2, 1, [255; 3]), 1.0, vec![]);
    let tall = capture(solid(1, 2, [255; 3]), 1.0, vec![]);
    let result = both(
        &wide,
        &tall,
        Tolerances {
            picture_limit: 2.0 / 3.0,
            ..Tolerances::default()
        },
    );
    assert_eq!(result.report.picture_share, Some(2.0 / 3.0));
    assert!(result.report.matched, "{:?}", result.report.findings);
    let image = result.difference.unwrap();
    assert_eq!(*image.get_pixel(1, 0), Rgb([255, 0, 0]));
    assert_eq!(*image.get_pixel(0, 1), Rgb([255, 0, 0]));
    assert_eq!(*image.get_pixel(1, 1), Rgb([255, 255, 255]));
}

#[test]
fn moved_box_share_uses_the_union_and_never_adds_a_finding() {
    let base = solid(8, 1, [255; 3]);
    let mut changed = base.clone();
    changed.put_pixel(4, 0, Rgb([0; 3]));
    let a = capture(base, 1.0, vec![element("label", 0.0, 0.0, 2.0, 1.0)]);
    let b = capture(changed, 1.0, vec![element("label", 2.0, 0.0, 2.0, 1.0)]);
    let report = both(
        &a,
        &b,
        Tolerances {
            picture_limit: 1.0,
            box_tolerance: 2.0,
            ..Tolerances::default()
        },
    )
    .report;
    assert_eq!(report.boxes[0].picture_share, Some(1.0 / 4.0));
    assert!(report.matched, "{:?}", report.findings);
}

#[test]
fn fractional_box_edges_sample_pixel_centres_and_report_empty_samples() {
    let reference = capture(
        solid(2, 1, [128; 3]),
        1.0,
        vec![element("row", 0.5, 0.0, 1.0, 1.0)],
    );
    let mut row = RgbImage::from_fn(2, 1, |x, _| Rgb([if x == 0 { 128 } else { 0 }; 3]));
    let native = capture(row.clone(), 1.0, vec![element("row", 0.5, 0.0, 1.0, 1.0)]);
    let tolerances = Tolerances {
        picture_limit: 1.0,
        ..Tolerances::default()
    };
    assert!(both(&reference, &native, tolerances).report.matched);
    row.put_pixel(1, 0, Rgb([128; 3]));
    let empty = capture(row, 1.0, vec![element("row", 0.6, 0.0, 0.4, 1.0)]);
    let report = both(&reference, &empty, tolerances).report;
    assert_eq!(report.findings, ["row covers no picture pixels in the app"]);
}

#[test]
fn shrinking_weights_the_source_pixels_by_area() {
    let high = RgbImage::from_fn(2, 2, |x, _| Rgb([if x == 0 { 0 } else { 255 }; 3]));
    let reference = capture(high, 2.0, vec![]);
    let native = capture(solid(1, 1, [128; 3]), 1.0, vec![]);
    let report = both(
        &reference,
        &native,
        Tolerances {
            pixel_threshold: 0,
            ..Tolerances::default()
        },
    )
    .report;
    assert_eq!(report.picture_share, Some(0.0));
    assert!(report.matched);
}

#[test]
fn omitted_text_flag_is_false() {
    let element: Element =
        serde_json::from_str(r#"{"id":"row","x":1.0,"y":2.0,"w":3.0,"h":4.0}"#).unwrap();
    assert!(!element.text);
    assert_eq!(element.rect.h, 4.0);
}
