use serde_json::json;

use super::*;

const BROWSE_ICONS: &str =
    include_str!("../../../../fixtures/catalog-browse-v1.1/browse-icon.json");
const PNG: &[u8] = include_bytes!("../../../../fixtures/catalog-browse-v1.1/icon.png");
const WRONG: &[u8] =
    include_bytes!("../../../../fixtures/catalog-browse-v1.1/icon-wrong-bytes.png");
const DIGEST: &str = "f68d581ed440b1aae9ecccd7e7696c3d3157c81fae0e39e9eccd073af648c73e";
const ART: &str = "@vendor/skill-logo-display-sample-art";
const PLAIN: &str = "@vendor/skill-logo-display-sample-plain";
const MALFORMED: &str = "@vendor/skill-malformed-logo";
const LINEAR: &str = "@cortexkit/plugin-linear";

fn host_for_logo(bytes: &[u8]) -> Host {
    Host {
        browse_sample: Some(BROWSE_ICONS),
        icon_replies: HashMap::from([(icon_path(DIGEST), bytes.to_vec())]),
        ..Host::default()
    }
}

fn icon_path(digest: &str) -> String {
    format!("/v1/connectors/icons/{digest}")
}

fn row_bounds(rt: &Runtime<App>, name: &str) -> Option<[f32; 4]> {
    rect_of(rt, &row_key(list_pane(rt), &Pick::Package(name.into())))
}

fn inside([x, y, w, h]: [f32; 4], bounds: [f32; 4]) -> bool {
    (x..x + w).contains(&bounds[0]) && (y..y + h).contains(&bounds[1])
}

fn mark_in(rt: &Runtime<App>, area: [f32; 4], photo: bool) -> Option<[f32; 4]> {
    let id = if photo {
        "catalog-package-logo"
    } else {
        "catalog-package-glyph"
    };
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.test_id.as_deref() == Some(id) && inside(area, e.rect))
        .map(|e| e.rect)
}

fn row_words(rt: &Runtime<App>, area: [f32; 4]) -> Vec<(String, [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && inside(area, e.rect))
        .filter_map(|e| e.text.map(|text| (text.to_string(), e.rect)))
        .collect()
}

fn logo_window(host: &Host) -> Runtime<App> {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        host.install(s);
        s.show_view_keyed(rules::TITLE);
    });
    rt
}

#[test]
fn package_logo_arrives_once_without_moving_the_row_text() {
    let host = host_for_logo(PNG);
    let mut rt = logo_window(&host);
    until(&mut rt, |rt| {
        row_bounds(rt, ART).is_some_and(|area| mark_in(rt, area, false).is_some())
    });
    let before = row_bounds(&rt, ART).unwrap();
    let glyph = mark_in(&rt, before, false).unwrap();
    let words = row_words(&rt, before);
    assert!(words.iter().any(|(text, _)| text == "Ink stamp"));
    assert_eq!(glyph[2..], [24., 24.]);

    until(&mut rt, |rt| mark_in(rt, before, true).is_some());
    assert!(matches!(
        rt.state.data.cloud_catalog.icons.get(DIGEST),
        Some(Icon::Ready(_))
    ));
    assert_eq!(mark_in(&rt, before, true), Some(glyph));
    assert_eq!(row_bounds(&rt, ART), Some(before));
    assert_eq!(row_words(&rt, before), words);

    let key = row_key(list_pane(&rt), &Pick::Package(ART.into()));
    press(&mut rt, &key);
    until(&mut rt, |rt| side_names(rt, ART));
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.test_id.as_deref() == Some("catalog-package-logo")
            && e.rect[2..] == [32., 32.]
    }));
    assert_eq!(host.asked(&icon_path(DIGEST)), 1);
}

#[test]
fn a_card_about_a_package_shows_its_logo_with_no_catalog_in_sight() {
    use crate::panes::ask_dialog::more_access_scenes as cards;
    let host = host_for_logo(PNG);
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        host.install(s);
        let mut record = cards::gmail();
        record["target"]["id"] = json!(ART);
        cards::install(s, &record);
    });
    let logo = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.test_id.as_deref() == Some("package-logo"))
            .map(|e| [e.rect[2], e.rect[3]])
    };
    assert_eq!(logo(&rt), None);
    until(&mut rt, |rt| logo(rt).is_some());
    assert_eq!(logo(&rt), Some([16., 16.]));
    assert_eq!(host.asked(&icon_path(DIGEST)), 1);
}

#[test]
fn package_logo_wrong_bytes_are_refused_and_missing_or_bad_pins_keep_glyphs() {
    assert!(
        image::load_from_memory(WRONG).is_ok(),
        "a decodable PNG must reach the digest check"
    );
    let host = host_for_logo(WRONG);
    host.extra.lock().unwrap().push(json!({
        "name": MALFORMED, "kind": "skill", "latest_version": "1.0.0",
        "summary": "A row whose picture reference is unreadable.", "first_party": false,
        "published_at": "2030-10-08T09:00:00Z", "icon": {"sha256": 123}
    }));
    let mut rt = logo_window(&host);
    until(&mut rt, |rt| {
        rt.state
            .data
            .cloud_catalog
            .icons
            .get(DIGEST)
            .is_some_and(|icon| !matches!(icon, Icon::Out))
    });
    assert!(
        matches!(
            rt.state.data.cloud_catalog.icons.get(DIGEST),
            Some(Icon::Unusable)
        ),
        "a valid PNG with the wrong digest must not be used"
    );
    for name in [ART, PLAIN, MALFORMED] {
        let area = row_bounds(&rt, name).expect("the package must stay listed");
        assert!(mark_in(&rt, area, false).is_some(), "{name} lost its glyph");
        assert!(mark_in(&rt, area, true).is_none(), "{name} drew a logo");
    }
    let asks = host.asked.lock().unwrap();
    assert_eq!(
        asks.iter()
            .filter(|url| url.contains("/v1/connectors/icons/"))
            .count(),
        1
    );
    assert!(asks.contains(&format!(
        "https://catalog.cortexkit.io{}",
        icon_path(DIGEST)
    )));
}

fn listing(name: &str, title: Option<&str>, summary: &str, digest: Option<&str>) -> Value {
    json!({
        "name": name, "title": title, "kind": "plugin", "latest_version": "1.0.1",
        "summary": summary, "first_party": name.starts_with("@cortexkit/"),
        "published_at": "2030-10-08T09:00:00Z",
        "icon": digest.map(|sha256| json!({"sha256": sha256, "url": "https://example.test/do-not-follow"})),
    })
}

#[test]
fn a_package_far_out_of_sight_asks_for_a_logo_only_when_picked() {
    const FAR: &str = "@cortexkit/plugin-far-away";
    let host = Host {
        icon_replies: HashMap::from([(icon_path(DIGEST), PNG.to_vec())]),
        ..Host::default()
    };
    host.extra.lock().unwrap().extend(
        (0..100)
            .map(|n| {
                listing(
                    &format!("@vendor/plugin-{n}"),
                    None,
                    "A package with no logo.",
                    None,
                )
            })
            .chain(std::iter::once(listing(
                FAR,
                None,
                "A selectable package.",
                Some(DIGEST),
            ))),
    );
    let mut rt = catalog(&host);
    settle(&mut rt, 3);
    assert!(
        rt.state
            .data
            .cloud_catalog
            .packages
            .as_ref()
            .unwrap()
            .iter()
            .any(|p| p.name == FAR)
    );
    assert!(row_bounds(&rt, FAR).is_none());
    assert_eq!(host.asked(&icon_path(DIGEST)), 0);

    rt.update(|s, _| s.windows.first_mut().panes.catalog.pick = Some(Pick::Package(FAR.into())));
    until(&mut rt, |rt| {
        side_names(rt, FAR)
            && matches!(
                rt.state.data.cloud_catalog.icons.get(DIGEST),
                Some(Icon::Ready(_))
            )
    });
    assert!(row_bounds(&rt, FAR).is_none());
    assert_eq!(host.asked(&icon_path(DIGEST)), 1);
}

#[test]
fn a_review_can_ask_for_its_logo_without_visiting_the_catalog() {
    for update in [false, true] {
        let host = host_for_logo(PNG);
        let mut rt = window_of((980., 640.));
        rt.update(|s, _| {
            review_scenes::linear_update::checked(s, update, None);
            s.show_view_keyed("Flows");
            host.install(s);
            hold_list(
                s,
                &[listing(
                    LINEAR,
                    Some("Linear"),
                    "Track issues.",
                    Some(DIGEST),
                )],
            );
        });
        until(&mut rt, |rt| {
            rect_of(rt, "catalog-review-identity")
                .is_some_and(|area| mark_in(rt, area, true).is_some())
        });
        assert_eq!(host.asked("/v1/browse"), 0);
        assert_eq!(host.asked(&icon_path(DIGEST)), 1);
    }
}

fn hold_list(s: &mut App, rows: &[Value]) {
    let body = json!({"schema": "ck-catalog-browse/v1", "packages": rows}).to_string();
    s.data.cloud_catalog.packages = Some(
        alfonso_core::wire::cloud_catalog::browse::decode(body.as_bytes())
            .unwrap()
            .packages,
    );
}

fn transparent_ink() -> Vec<u8> {
    let pixels = image::RgbaImage::from_fn(64, 64, |x, y| {
        // A dark diamond with a transparent centre and corners shows the
        // logo ground both inside and around the mark.
        let distance = x.abs_diff(32) + y.abs_diff(32);
        image::Rgba([
            24,
            28,
            37,
            if (16..=25).contains(&distance) {
                255
            } else {
                0
            },
        ])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

#[test]
#[ignore = "writes design pictures; requires a headless graphics adapter"]
fn picture_package_logos() {
    use crate::screen_tests::{gpu::Pictures, questions_design::darken, window_at_scale};
    use sha2::{Digest, Sha256};

    let ink = transparent_ink();
    let ink_digest = hex::encode(Sha256::digest(&ink));
    let rows = [
        listing(
            LINEAR,
            Some("Linear"),
            "Track issues and projects in Linear.",
            Some(&ink_digest),
        ),
        listing(
            "@example/ink-stamp",
            Some("Ink Stamp"),
            "Organize reference images for a project.",
            Some(DIGEST),
        ),
        listing(
            "@example/plain-notes",
            Some("Plain Notes"),
            "Find and read notes.",
            None,
        ),
        listing(
            "@example/a-very-long-plugin-name-with-no-natural-place-to-break-in-a-narrow-catalog",
            None,
            "AnUnbrokenSummaryWordLongEnoughToWrapAtBothWidths without moving the mark's column.",
            None,
        ),
    ];
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("out/package-logos");
    std::fs::create_dir_all(&dir).unwrap();
    for (width, height) in [(980, 640), (1280, 800)] {
        for theme in ["light", "dark"] {
            let mut rt = window_at_scale((width as f32, height as f32), 2.);
            if theme == "dark" {
                rt.update(|s, _| darken(s));
            }
            let mut pictures = Pictures::sized(width * 2, height * 2);
            for scene in ["list", "package", "review"] {
                rt.update(|s, _| {
                    if scene == "review" {
                        review_scenes::linear_update::show(s);
                    } else {
                        s.show_view_keyed(rules::TITLE);
                    }
                    let catalog = &mut s.windows.scene_mut().panes.catalog;
                    catalog.chip = Chip::Plugins;
                    catalog.pick = (scene != "list").then(|| Pick::Package(LINEAR.into()));
                    hold_list(s, &rows);
                    for (digest, png) in [(DIGEST, PNG), (&ink_digest, ink.as_slice())] {
                        let logo = s
                            .creatures
                            .picture(png.into())
                            .expect("design logo decodes");
                        s.data
                            .cloud_catalog
                            .icons
                            .insert(digest.into(), Icon::Ready(logo));
                    }
                });
                until(&mut rt, |rt| match scene {
                    "review" => rect_of(rt, "catalog-review-identity")
                        .is_some_and(|area| mark_in(rt, area, true).is_some()),
                    "package" => side_names(rt, LINEAR),
                    _ => {
                        row_bounds(rt, LINEAR).is_some_and(|area| mark_in(rt, area, true).is_some())
                    }
                });
                settle(&mut rt, 3);
                rune::render::write_png(
                    &dir.join(format!("{scene}-{width}x{height}-{theme}.png")),
                    width * 2,
                    height * 2,
                    &pictures.capture(&mut rt),
                )
                .unwrap();
            }
        }
    }
}
