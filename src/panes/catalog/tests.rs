use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alfonso_core::chat_levels::Level;
use alfonso_core::wire::cloud_catalog::{Failure, Get, Reply};
use alfonso_core::wire::profile::{Reply as ProfileReply, Savviness};
use rune::Runtime;
use serde_json::Value;

use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

tests_in! { catalog: mod marks; }

#[test]
fn a_required_package_lists_its_parents_without_offering_removal() {
    let mut rt = window_of((1400., 900.));
    let name = "@cortexkit/persona-base";
    rt.update(|s, _| {
        scenes::story(s, rules::Chip::Personas, Some(Pick::Package(name.into())));
        let row = s
            .data
            .cloud_catalog
            .packages
            .iter_mut()
            .flatten()
            .find(|p| p.name == "@cortexkit/persona-cto")
            .unwrap();
        row.name = name.into();
        row.title = Some("Fonso base".into());
        row.summary = "The shared instructions for Fonso personas.".into();
        lifecycle_scenes::installed(s, |rows| {
            rows.clear();
            let mut parents = vec![];
            for (slug, title) in [
                ("assistant", "Assistant"),
                ("chief", "Chief of Staff"),
                ("cto", "Chief Technology Officer"),
                ("ops", "Operations"),
                ("swe-head", "Software Head"),
            ] {
                let id = format!("@cortexkit/persona-{slug}");
                let mut row = installed_row(&id, "persona", false, None);
                row["here"] = "active".into();
                row["selected"] = true.into();
                row["title"] = title.into();
                rows.push(row);
                parents.push(id);
            }
            let mut row = installed_row(name, "persona", false, None);
            row["here"] = "active".into();
            row["required_by"] = serde_json::json!(parents);
            row["version"] = "1.3.5".into();
            rows.push(row);
        });
        lifecycle_scenes::used_by(s, name, &[], "prefrontal");
    });
    settle(&mut rt, 6);
    if let Some(path) = std::env::var_os("ALFONSO_REQUIRED_PICTURE") {
        let mut renderer = crate::screen_tests::gpu::Pictures::sized(1400, 900);
        renderer.capture(&mut rt);
        rune::render::write_png(
            std::path::Path::new(&path),
            1400,
            900,
            &renderer.capture(&mut rt),
        )
        .unwrap();
    }
    assert!(top_of(&rt, "Software Head").is_some());
    assert!(top_of(&rt, "Nothing uses it.").is_none());
    assert!(rect_of(&rt, &manage::remove_key(package_pane(&rt))).is_none());
}

const BROWSE: &str = include_str!("../../../fixtures/catalog-browse-v1/browse.json");
const DIRECTORY: &str = include_str!("../../../fixtures/connectors-directory-v1/replies.json");
const INSTALLED: &str = include_str!("../../../fixtures/catalog-installed-v1/mixed.json");

fn recorded(file: &str, name: &str) -> Reply {
    let all: Value = serde_json::from_str(file).unwrap();
    let record = &all[name];
    let body = match record.get("body_hex") {
        Some(hex) => hex::decode(hex.as_str().unwrap()).unwrap(),
        None => record["body"].as_str().unwrap().as_bytes().to_vec(),
    };
    Reply {
        status: record["status"].as_u64().unwrap() as u16,
        etag: record["headers"]["etag"].as_str().map(str::to_owned),
        body,
    }
}

/// The catalog's host as the recorded replies have it, keeping every path
/// asked for. Packages in `extra` are listed after the recorded ones.
#[derive(Clone, Default)]
pub(super) struct Host {
    asked: Arc<Mutex<Vec<String>>>,
    down: Arc<Mutex<bool>>,
    pub(super) extra: Arc<Mutex<Vec<Value>>>,
    browse_sample: Option<&'static str>,
    icon_replies: HashMap<String, Vec<u8>>,
}

impl Host {
    pub(super) fn install(&self, s: &mut App) {
        let host = self.clone();
        Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |get: Get| {
            host.asked.lock().unwrap().push(get.url());
            if *host.down.lock().unwrap() {
                return Err::<Reply, Failure>("the catalog is out of reach".into());
            }
            Ok(match get.path() {
                "/v1/browse" => host.browse(),
                "/v1/connectors/snapshot" => recorded(DIRECTORY, "snapshot"),
                path if path.starts_with("/v1/connectors/icons/") => {
                    host.icon_replies.get(path).map_or_else(
                        || recorded(DIRECTORY, "icon"),
                        |body| Reply {
                            status: 200,
                            etag: None,
                            body: body.clone(),
                        },
                    )
                }
                other => panic!("no recorded reply for {other}"),
            })
        }));
    }

    /// The recorded package list, with the extra packages after it.
    fn browse(&self) -> Reply {
        let mut reply = recorded(self.browse_sample.unwrap_or(BROWSE), "complete");
        let extra = self.extra.lock().unwrap().clone();
        if !extra.is_empty() {
            let mut body: Value = serde_json::from_slice(&reply.body).unwrap();
            body["packages"].as_array_mut().unwrap().extend(extra);
            reply.body = serde_json::to_vec(&body).unwrap();
            reply.etag = None;
        }
        reply
    }

    fn asked(&self, path: &str) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|url| url.ends_with(path))
            .count()
    }
}

#[track_caller]
pub(super) fn until(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    // Long enough for a server that runs thousands of tests at once.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(rt) {
        assert!(
            Instant::now() < deadline,
            "the Catalog window did not draw the expected state"
        );
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn level(s: &mut App, savviness: Option<Savviness>) {
    s.data.profile.apply(Some(ProfileReply::Updated {
        token: "test".into(),
        level: Level::Activity,
        savviness,
    }));
}

fn catalog(host: &Host) -> Runtime<App> {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        host.install(s);
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| top_of(rt, "@cortexkit/memory-swe").is_some());
    rt
}

/// A full name in the list alone is not evidence that the side opened it.
pub(super) fn side_names(rt: &Runtime<App>, name: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.key.as_deref() == Some("catalog-side-name")
            && e.text.as_deref() == Some(name)
    })
}

#[test]
fn catalog_titles_leave_the_publisher_visible_and_the_pick_bound_to_the_full_name() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_of(size);
        rt.update(|s, _| scenes::titles(s));
        let selected = "@vendor/skill-title-third-party";
        until(&mut rt, |rt| side_names(rt, selected));
        let pane = list_pane(&rt);
        let first = "@cortexkit/skill-title-first-party";
        let last = "@vendor/skill-title-untitled";
        for (name, title, publisher) in [
            (first, "Code and web", "CortexKit"),
            (selected, "Board tidy", "@vendor"),
            (last, last, "@vendor"),
        ] {
            let key = row_key(pane, &Pick::Package(name.into()));
            let row = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
                .unwrap();
            assert!(
                row.label
                    .unwrap()
                    .starts_with(&format!("{title}. {publisher}.")),
                "{size:?}: {name}"
            );
            assert!(top_of(&rt, title).is_some());
            assert!(top_of(&rt, publisher).is_some());
        }
        assert!(top_of(&rt, first).is_none());
        assert!(rect_of(&rt, "catalog-warning").is_some());
        // Make the two publishers use the same title without changing either id.
        rt.update(|s, _| {
            s.data.cloud_catalog.packages.as_mut().unwrap()[0].title = Some("Board tidy".into())
        });
        settle(&mut rt, 3);
        for name in [first, selected] {
            press(&mut rt, &row_key(pane, &Pick::Package(name.into())));
            until(&mut rt, |rt| side_names(rt, name));
            assert_eq!(rect_of(&rt, "catalog-warning").is_some(), name == selected);
        }
    }
}

#[test]
fn catalog_review_shows_the_reviewed_releases_title_and_says_its_exact_name() {
    for (case, title, name) in [
        ("titled", "Alpha", "@cortexkit/alpha-skill"),
        (
            "third-party-titled",
            "Engineering lead",
            "@example/persona-cto",
        ),
        ("untitled", "@example/hello-skill", "@example/hello-skill"),
    ] {
        let mut rt = window_of((980., 640.));
        rt.update(move |s, _| review_scenes::titled(s, case));
        until(&mut rt, |rt| {
            rect_of(rt, "catalog-review-identity").is_some()
        });
        let [x, y, w, h] = rect_of(&rt, "catalog-review-identity").unwrap();
        let shown = |text: &str| {
            rt.elements()
                .into_iter()
                .filter(|e| {
                    !e.exiting
                        && e.text.as_deref() == Some(text)
                        && e.rect[0] >= x
                        && e.rect[0] < x + w
                        && e.rect[1] >= y
                        && e.rect[1] < y + h
                })
                .count()
        };
        for words in [title, "Version 1.0.0"] {
            assert_eq!(shown(words), 1, "{case}: {words}");
        }
        // Behind a title the exact name is only spoken, with the version.
        if title != name {
            assert_eq!(shown(name), 0, "{case}: {name}");
            assert!(
                rt.elements().iter().any(|e| !e.exiting
                    && e.key.as_deref() == Some(super::review::META)
                    && e.label.as_deref().is_some_and(|said| said.contains(name))),
                "{case}: nothing says {name}"
            );
        }
    }
}

/// Presses the control keyed `control` once it is drawn.
pub(super) fn press(rt: &mut Runtime<App>, control: &str) {
    until(rt, |rt| rect_of(rt, control).is_some());
    let at = rect_of(rt, control).unwrap();
    click(rt, at);
}

pub(super) fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

pub(super) fn list_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Catalog)
        .unwrap()
        .0
}

#[test]
fn tools_from_server_are_explained_in_the_list_and_on_the_selected_plugin() {
    let page = recorded(
        include_str!("../../../fixtures/catalog-browse-v1/browse-plugin-tools.json"),
        "filtered",
    );
    let mut rt = window_of((980., 640.));
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |_| Ok(page.clone())));
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| {
        top_of(rt, "@cortexkit/plugin-browse-counted").is_some()
    });
    assert!(top_of(&rt, "Reads 2 · Changes 0").is_some());
    assert!(top_of(&rt, "@vendor/plugin-browse-bundle").is_some());
    let pane = list_pane(&rt);
    let row = format!("catalog-{pane}-package-@cortexkit/plugin-browse-mcp");
    assert!(
        rect_of(&rt, &row).is_some(),
        "the plugin was dropped from the list"
    );
    let line = "Tools are listed after you connect";
    assert!(top_of(&rt, line).is_some());
    press(&mut rt, &row);
    until(&mut rt, |rt| top_of(rt, &line.to_uppercase()).is_some());
}

/// A redraw while Catalog stays in sight is not a new visit or a due
/// Updates check. A visit back within the minute the catalog's web servers
/// cache the package list reads nothing either.
#[test]
fn catalog_reads_once_a_visit_and_not_on_redraws_while_it_stays_in_sight() {
    let host = Host::default();
    let mut rt = catalog(&host);
    assert_eq!(host.asked("/v1/browse"), 1);
    assert!(
        host.asked
            .lock()
            .unwrap()
            .iter()
            .all(|url| url.starts_with("https://catalog.cortexkit.io/v1/"))
    );
    settle(&mut rt, 5);
    assert_eq!(host.asked("/v1/browse"), 1);
    rt.update(|s, _| s.show_view_keyed("Flows"));
    settle(&mut rt, 2);
    rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    settle(&mut rt, 3);
    assert_eq!(host.asked("/v1/browse"), 1);
}

#[test]
fn catalog_updates_due_round_reads_the_visible_catalog_once_for_two_windows() {
    use std::sync::atomic::Ordering;

    use crate::source::catalog_reads::{
        CheckState, Reading, WakeEvent, fire_check_wake, poll_at, request,
    };
    use crate::state::window::{Opening, WindowState};
    use alfonso_core::wire::Op;
    use serde_json::json;

    let run = crate::instance::Run::classify(false, false, false, false, false);
    let mut s = App::with_clock(Default::default(), None, run, run.clock_with(true, || 0));
    let host = Host::default();
    host.install(&mut s);
    s.show_view_keyed(rules::TITLE);
    let other = WindowState::new(Opening {
        view: (*s.windows.first().view).clone(),
        rail_open: false,
        rail_place_rows: None,
        rail_list: Default::default(),
        focus: String::new(),
        alone: None,
        looks_only: false,
    });
    s.windows.register("secondary", other);
    let calls = Arc::new(Mutex::new(0));
    let installed = calls.clone();
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.check_eligible = true;
    held.check_wakes = Some(Vec::new());
    held.calls = Some(Arc::new(move |request| {
        assert_eq!(request.op(), Op::CatalogInstalled);
        assert_eq!(request.params(), &json!({}));
        *installed.lock().unwrap() += 1;
        Ok(br#"{"result":{"packages":[]}}"#.to_vec())
    }));
    let start = Instant::now();
    let step = |s: &mut App, elapsed| {
        let wanted = wanted(s);
        poll_at(
            s,
            wanted,
            Vec::new(),
            &[],
            start + Duration::from_secs(elapsed),
        );
    };
    step(&mut s, 0);
    step(&mut s, 0);
    assert!(wanted(&s).catalog);
    assert!(crate::source::catalog_reads::review_facts(&s.data.cloud_catalog).1);
    let [WakeEvent::Arm(_, token)] = s.data.cloud_catalog.check_wakes.as_deref().unwrap() else {
        panic!("the two windows share one wake");
    };
    let token = token.clone();
    step(&mut s, 599);
    assert_eq!((host.asked("/v1/browse"), *calls.lock().unwrap()), (1, 1));
    request(&mut s, true, true);
    request(&mut s, true, true);
    assert!(fire_check_wake(&mut s, &token));
    step(&mut s, 600);
    assert_eq!((host.asked("/v1/browse"), *calls.lock().unwrap()), (2, 2));
    assert_eq!(
        s.data.cloud_catalog.list,
        Reading::Idle,
        "the due round is silent"
    );
    step(&mut s, 600);
    assert_eq!(s.data.cloud_catalog.public_check.state, CheckState::Checked);
    assert_eq!((host.asked("/v1/browse"), *calls.lock().unwrap()), (2, 2));
    assert!(crate::source::catalog_reads::review_facts(&s.data.cloud_catalog).1);

    let Some(WakeEvent::Arm(armed, token)) =
        s.data.cloud_catalog.check_wakes.as_ref().unwrap().last()
    else {
        panic!("the completed round arms another wake");
    };
    assert_eq!(*armed, start + Duration::from_secs(1200));
    let token = token.clone();
    let woke = s.window_place.wake_flag();
    s.test_poll_waker = Some(Arc::new(move || woke.store(true, Ordering::Release)));
    s.windows.remove(crate::state::FIRST);
    assert!(wanted(&s).catalog, "the other window still shows Catalog");
    assert!(fire_check_wake(&mut s, &token));
    // The hidden main window still forwards the wake. Only the remaining
    // window may send reads or apply replies.
    let mut main = window_of((900., 650.));
    main.update(|_, tx| assert!(crate::windows::poll(&mut s, 0., tx)));
    assert_eq!((host.asked("/v1/browse"), *calls.lock().unwrap()), (2, 2));
    step(&mut s, 1200);
    assert_eq!((host.asked("/v1/browse"), *calls.lock().unwrap()), (3, 3));
    step(&mut s, 1200);

    // The installed read finished before the last window left Catalog,
    // so leaving starts no replacement read.
    s.show_view_in(Some("secondary"), crate::views::place_key("Flows"));
    assert!(!wanted(&s).catalog);
    step(&mut s, 1201);
    assert_eq!((host.asked("/v1/browse"), *calls.lock().unwrap()), (3, 3));
    assert_eq!(
        crate::source::catalog_reads::review_facts(&s.data.cloud_catalog).0,
        None
    );
}

/// A summary is the publisher's plain text: the sample's `**skill**` is
/// drawn as written, never turned into bold words.
#[test]
fn catalog_draws_a_summary_as_plain_text() {
    let host = Host::default();
    let mut rt = catalog(&host);
    until(&mut rt, |rt| {
        top_of(rt, "A plain **skill** for developers.").is_some()
    });
    assert!(top_of(&rt, "A plain skill for developers.").is_none());
}

/// A read that fails keeps the list read before, and says the catalog
/// can't be reached, with the button that reads it again.
#[test]
fn catalog_keeps_the_last_good_list_when_a_read_fails() {
    let host = Host::default();
    let mut rt = catalog(&host);
    *host.down.lock().unwrap() = true;
    rt.update(|s, _| try_again(s));
    until(&mut rt, |rt| top_of(rt, rules::OFFLINE).is_some());
    assert!(top_of(&rt, "@cortexkit/memory-swe").is_some());
    assert!(rect_of(&rt, "catalog-try-again").is_some());
    *host.down.lock().unwrap() = false;
    // The note comes in above the rows in sight, which keep their place:
    // the list is scrolled back to its top to reach its button.
    let pane = list_pane(&rt);
    rt.update(move |_, tx| tx.scroll_to_y(super::list_key(pane), 0.));
    settle(&mut rt, 2);
    press(&mut rt, "catalog-try-again");
    until(&mut rt, |rt| top_of(rt, rules::OFFLINE).is_none());
    assert_eq!(host.asked("/v1/browse"), 3);
}

/// The open directory's switch is offered from the comfortable level on;
/// turned on, the directory is read from the catalog's host and its
/// entries listed under the MCP servers.
#[test]
fn catalog_offers_the_directory_only_from_the_comfortable_level() {
    let host = Host::default();
    let mut rt = catalog(&host);
    let pane = list_pane(&rt);
    rt.update(|s, _| level(s, Some(Savviness::Starting)));
    press(&mut rt, &format!("catalog-{pane}-chip-MCP servers"));
    until(&mut rt, |rt| {
        rt.state.windows.get(crate::state::FIRST).panes.catalog.chip == Chip::McpServers
    });
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "catalog-more").is_none());
    rt.update(|s, _| level(s, None));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "catalog-more").is_none());
    rt.update(|s, _| level(s, Some(Savviness::Comfortable)));
    until(&mut rt, |rt| rect_of(rt, "catalog-more").is_some());
    assert_eq!(host.asked("/v1/connectors/snapshot"), 0);
    press(&mut rt, "catalog-more");
    until(&mut rt, |rt| top_of(rt, "Synthetic Paper").is_some());
    assert_eq!(host.asked("/v1/connectors/snapshot"), 1);
    // The row's icon comes from the catalog's host, by its digest.
    until(&mut rt, |rt| {
        matches!(
            rt.state.data.cloud_catalog.icons.values().next(),
            Some(Icon::Ready(_) | Icon::Unusable)
        )
    });
    assert_eq!(
        host.asked(
            "/v1/connectors/icons/f253a6d4e073e942e13f6c7f21e6d7d49f39121f65002e007400d71c48806755"
        ),
        1
    );
}

/// An icon whose bytes aren't the ones its name promises is never drawn.
#[test]
fn catalog_never_draws_an_icon_whose_bytes_do_not_match_its_name() {
    let host = Host::default();
    let mut rt = catalog(&host);
    rt.update(|s, _| {
        let mut reply = recorded(DIRECTORY, "icon");
        reply.body[20] ^= 1;
        Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |_| Ok(reply.clone())));
        crate::source::catalog_reads::poll(
            s,
            Wanted {
                names: false,
                visible: true,
                catalog: true,
                directory: false,
                results: false,
            },
            vec!["f253a6d4e073e942e13f6c7f21e6d7d49f39121f65002e007400d71c48806755".into()],
            &[],
        );
    });
    until(&mut rt, |rt| {
        !matches!(
            rt.state.data.cloud_catalog.icons.values().next(),
            Some(Icon::Out) | None
        )
    });
    assert!(matches!(
        rt.state.data.cloud_catalog.icons.values().next(),
        Some(Icon::Unusable)
    ));
}

#[test]
fn every_catalog_kind_fits_and_the_last_one_takes_a_click() {
    for (width, height) in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let host = Host::default();
        let mut rt = window_of((width, height));
        rt.update(|s, _| {
            host.install(s);
            s.show_view_keyed(rules::TITLE);
        });
        until(&mut rt, |rt| top_of(rt, "@cortexkit/memory-swe").is_some());
        settle(&mut rt, 3);
        let pane = list_pane(&rt);
        // The text field inside Search excludes its magnifier and clear
        // button. The list below spans the full width of the same pane.
        let [left, top, room, _] = rect_of(&rt, &list_key(pane)).unwrap();
        let [_, search_y, _, search_h] = rect_of(&rt, &search_key(pane)).unwrap();
        for chip in Chip::ALL.into_iter().rev() {
            let key = format!("catalog-{pane}-chip-{}", chip.label());
            let [x, y, w, h] =
                rect_of(&rt, &key).unwrap_or_else(|| panic!("{key} missing at {width}"));
            assert!(
                w > 0.
                    && h > 0.
                    && x >= left
                    && x + w <= left + room
                    && y >= search_y + search_h
                    && y + h <= top,
                "{key} at {width}: {x}..{}, bottom {}, list {left}..{} starts at {top}",
                x + w,
                y + h,
                left + room
            );
        }
        press(&mut rt, &format!("catalog-{pane}-chip-Abilities"));
        until(&mut rt, |rt| {
            rt.state.windows.first().panes.catalog.chip == Chip::Abilities
        });
    }
}

/// The arrows pick the rows in turn and the side shows the row picked;
/// left and right move between the kind chips.
#[test]
fn catalog_is_worked_from_the_keyboard() {
    let host = Host::default();
    let mut rt = catalog(&host);
    let pane = list_pane(&rt);
    rt.update(|_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
    rt.frame(0.);
    key(&mut rt, Key::Down);
    until(&mut rt, |rt| side_names(rt, "@cortexkit/memory-swe"));
    key(&mut rt, Key::Down);
    until(&mut rt, |rt| side_names(rt, "@cortexkit/plugin-sample"));
    // All, Plugins, MCP servers, then Skills.
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Right);
    until(&mut rt, |rt| {
        rt.state.windows.get(crate::state::FIRST).panes.catalog.chip == Chip::Skills
    });
    assert!(top_of(&rt, "@cortexkit/memory-swe").is_none());
    assert!(top_of(&rt, "@cortexkit/skill-sample").is_some());
}

/// When Fonsos and Projects has no `catalog.installed` , it says so in
/// plain words, and the rows say neither installed nor not installed.
#[test]
fn catalog_says_plainly_when_this_computer_does_not_report_what_is_installed() {
    let host = Host::default();
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        host.install(s);
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(|_| {
            Err(subc_client_rs::CallError::Module(
                serde_json::from_value(serde_json::json!({"code":"unknown_op","message":"no"}))
                    .unwrap(),
            ))
        }));
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| {
        top_of(rt, "@cortexkit/skill-sample").is_some()
    });
    let pane = list_pane(&rt);
    press(
        &mut rt,
        &format!("catalog-{pane}-package-@cortexkit/skill-sample"),
    );
    until(&mut rt, |rt| top_of(rt, rules::NOT_YET).is_some());
    assert!(top_of(&rt, "Skill \u{00b7} 1.0.0").is_some());
    assert!(top_of(&rt, "Skill \u{00b7} 1.0.0 \u{00b7} Not installed").is_none());
}

#[test]
fn catalog_says_what_uses_an_installed_package() {
    let host = Host::default();
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        host.install(s);
        let all: Value = serde_json::from_str(INSTALLED).unwrap();
        let mut reply = all[0]["reply"].clone();
        reply["result"]["packages"][0]["name"] = "@cortexkit/skill-sample".into();
        let bytes = serde_json::to_vec(&reply).unwrap();
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |_| Ok(bytes.clone())));
        s.show_view_keyed(rules::TITLE);
    });
    until(&mut rt, |rt| {
        top_of(rt, "Skill \u{00b7} Used by 2 Fonsos").is_some()
    });
    assert!(top_of(&rt, "Skill \u{00b7} 1.0.0 \u{00b7} Not installed").is_some());
}

// Releases this computer must still approve here, in the list and on the
// side, read from the recorded installed lists in
// `fixtures/catalog-installed-v1/approval-here.json`.

const APPROVAL_HERE: &str =
    include_str!("../../../fixtures/catalog-installed-v1/approval-here.json");
const APPROVE_REVIEW: &str = include_str!("../../../fixtures/catalog-review-v2/approve-here.json");
pub(super) const PERSONA: &str = "@example/persona-cto";
pub(super) const SECOND: &str = "@example/persona-second-root";
pub(super) const FLOW: &str = "@example/flow-board-tidy";
/// This computer's machine id, as the directory gives it.
pub(super) const STUDIO: &str = "1234567890abcdef1234567890abcdef";

/// The installed-list reply for the recorded `case`.
pub(super) fn transition(case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(APPROVAL_HERE).unwrap();
    all.into_iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no case {case}"))["reply"]
        .clone()
}

/// The recorded exchange `case` of approving a release here.
pub(super) fn approve_record(case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(APPROVE_REVIEW).unwrap();
    all.into_iter()
        .find(|record| record["case"] == case)
        .unwrap_or_else(|| panic!("no case {case}"))
}

/// A selected row at 1.0.0 in an installed list, as the recordings write
/// one, marked or not, with the parents given.
pub(super) fn installed_row(
    name: &str,
    kind: &str,
    marked: bool,
    parents: Option<&[&str]>,
) -> Value {
    let mut row = serde_json::json!({
        "name": name, "version": "1.0.0", "kind": kind, "pinned": true,
        "here": "unknown", "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "projects": []}
    });
    if marked {
        row["approval_here"] = "needed".into();
    }
    if let Some(parents) = parents {
        row["required_by"] = serde_json::json!(parents);
    }
    row
}

pub(super) fn installed_list(rows: Vec<Value>) -> Value {
    serde_json::json!({"result": {"packages": rows}})
}

/// A public listing of `name` at `version`, as the catalog's host lists one.
pub(super) fn public(name: &str, kind: &str, version: &str) -> Value {
    serde_json::json!({
        "name": name, "kind": kind, "latest_version": version,
        "summary": "Listed publicly.", "first_party": false,
        "published_at": "2030-10-08T09:00:00Z"
    })
}

/// This computer's Fonsos and Projects for these tests: the installed list
/// it holds now, the recorded review it prepares, and every request it got.
#[derive(Clone, Default)]
pub(super) struct Here {
    pub(super) installed: Arc<Mutex<Value>>,
    pub(super) sent: Arc<Mutex<Vec<(alfonso_core::wire::Op, Value)>>>,
}

impl Here {
    pub(super) fn new(installed: Value) -> Self {
        let here = Self::default();
        *here.installed.lock().unwrap() = installed;
        here
    }

    pub(super) fn install(&self, s: &mut App) {
        use alfonso_core::wire::Op;

        let here = self.clone();
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            here.sent
                .lock()
                .unwrap()
                .push((request.op(), request.params().clone()));
            match request.op() {
                Op::CatalogInstalled => {
                    Ok(serde_json::to_vec(&*here.installed.lock().unwrap()).unwrap())
                }
                Op::CatalogReviewPrepare => {
                    Ok(approve_record("prepare-dependency-only")["reply_bytes"]
                        .as_str()
                        .unwrap()
                        .as_bytes()
                        .to_vec())
                }
                Op::CatalogUsedBy => Ok(serde_json::to_vec(&serde_json::json!({
                    "result": {"package": request.params()["package"], "users": []}
                }))
                .unwrap()),
                _ => Err(subc_client_rs::CallError::Module(
                    serde_json::from_value(
                        serde_json::json!({"code": "unknown_method", "message": "not here"}),
                    )
                    .unwrap(),
                )),
            }
        }));
    }

    fn set(&self, installed: Value) {
        *self.installed.lock().unwrap() = installed;
    }

    pub(super) fn sent(&self, op: alfonso_core::wire::Op) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, params)| params.clone())
            .collect()
    }
}

/// The directory of this computer's projects, naming this computer Studio.
fn directory() -> crate::source::projects::Calls {
    Arc::new(|_| {
        Ok(serde_json::to_vec(&serde_json::json!({"result": {
            "generation": 1, "thisComputer": STUDIO, "projects": [],
            "workspaces": [{"workspaceId": "ws-studio",
                "computers": [{"machine": STUDIO, "name": "Studio"}]}]
        }}))
        .unwrap())
    })
}

/// Catalog in a window, with the catalog's host and this computer's Fonsos
/// and Projects standing by. With `ready` , Fonsos and Projects is also a
/// verified running service on the current connection, its watch of what's
/// installed has delivered a cursor, and the directory names this computer
/// Studio: everything an approval here needs before it opens.
pub(super) fn approval_window(host: &Host, here: &Here, ready: bool) -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    let (host, here) = (host.clone(), here.clone());
    rt.update(move |s, _| {
        // The window has been in front long enough for a press to count.
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        host.install(s);
        here.install(s);
        if ready {
            s.data.sign_ins_transport_epoch = Some(1);
            *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(|| {})));
            Shown::quiet(&mut s.data.project_computers).calls = Some(directory());
        }
        s.show_view_keyed(rules::TITLE);
    });
    settle(&mut rt, 2);
    if ready {
        rt.update(|s, _| crate::source::catalog_reads::approval_ready_for_test(s));
    }
    rt
}

fn local_pick(name: &str) -> Pick {
    Pick::LocalOnly {
        name: name.into(),
        version: "1.0.0".into(),
    }
}

pub(super) fn local_key(rt: &Runtime<App>, name: &str) -> String {
    row_key(list_pane(rt), &local_pick(name))
}

fn package_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Package)
        .unwrap()
        .0
}

fn release(name: &str) -> alfonso_core::wire::projects::review::PackageRef {
    alfonso_core::wire::projects::review::PackageRef {
        package: name.into(),
        version: "1.0.0".into(),
    }
}

/// The side's "Review and approve here" for `name` at 1.0.0, and whether it
/// can be pressed, while it is drawn.
pub(super) fn approve_button(rt: &Runtime<App>, name: &str) -> Option<(String, bool)> {
    let key = approve_key(package_pane(rt), &release(name));
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .map(|e| (key, !e.disabled))
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

fn picked_now(rt: &Runtime<App>) -> Option<Pick> {
    rt.state.windows.first().panes.catalog.pick.clone()
}

pub(super) fn reviewing(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::CatalogReview(_))
    )
}

/// Reads the installed list again, as a change notice from Fonsos and
/// Projects asks: by leaving Catalog and coming back.
fn read_again(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.show_view_keyed("Flows"));
    settle(rt, 2);
    rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    settle(rt, 2);
}

/// With no public listing of either, the persona and the flow the first
/// recording marks each have a row of their own after the public packages,
/// by full name, with the exact name, kind, version and "Needs approval",
/// spoken too. A recording that marks neither, an unmarked release, and a
/// marked version no longer selected have none.
#[test]
fn a_marked_release_the_public_list_does_not_show_has_a_row_of_its_own() {
    let host = Host::default();
    let here = Here::new(transition("release-and-dependency-need-approval"));
    let mut rt = approval_window(&host, &here, false);
    let (flow, persona) = (local_key(&rt, FLOW), local_key(&rt, PERSONA));
    until(&mut rt, |rt| {
        rect_of(rt, &flow).is_some() && rect_of(rt, &persona).is_some()
    });
    let pane = list_pane(&rt);
    let last_public = rect_of(
        &rt,
        &row_key(pane, &Pick::Package("@vendor/skill-tool".into())),
    )
    .expect("the last public package is drawn");
    let [_, flow_y, ..] = rect_of(&rt, &flow).unwrap();
    let [_, persona_y, ..] = rect_of(&rt, &persona).unwrap();
    assert!(last_public[1] < flow_y && flow_y < persona_y);
    assert_eq!(
        label_of(&rt, &flow).as_deref(),
        Some("@example/flow-board-tidy. Automation \u{00b7} 1.0.0 \u{00b7} Needs approval")
    );
    assert_eq!(
        label_of(&rt, &persona).as_deref(),
        Some("@example/persona-cto. Persona \u{00b7} 1.0.0 \u{00b7} Needs approval")
    );
    assert!(top_of(&rt, FLOW).is_some());
    // Nothing of a public package stands in for what wasn't listed.
    assert!(top_of(&rt, "@example").is_none());
    assert!(top_of(&rt, "Listed publicly.").is_none());

    here.set(transition("release-and-dependency-approved"));
    read_again(&mut rt);
    until(&mut rt, |rt| {
        rt.state.data.cloud_catalog.installed_check.state
            == crate::source::catalog_reads::CheckState::Checked
            && rect_of(rt, &flow).is_none()
            && rect_of(rt, &persona).is_none()
    });
    settle(&mut rt, 3);
    assert!(shown_local(&rt.state, crate::state::FIRST).is_empty());

    here.set(transition("later-version-needs-approval-again"));
    read_again(&mut rt);
    let later = row_key(
        pane,
        &Pick::LocalOnly {
            name: PERSONA.into(),
            version: "2.0.0".into(),
        },
    );
    until(&mut rt, |rt| rect_of(rt, &later).is_some());
    assert!(rect_of(&rt, &flow).is_none());

    let mut previous = installed_row(FLOW, "flow", true, None);
    previous["pinned"] = false.into();
    previous["here"] = "active".into();
    here.set(installed_list(vec![
        previous,
        installed_row("@example/hello-skill", "skill", false, None),
    ]));
    read_again(&mut rt);
    until(&mut rt, |rt| {
        rt.state.data.cloud_catalog.installed_check.state
            == crate::source::catalog_reads::CheckState::Checked
            && rect_of(rt, &later).is_none()
    });
    settle(&mut rt, 3);
    assert!(shown_local(&rt.state, crate::state::FIRST).is_empty());
}

#[test]
fn the_approval_warning_is_readable_on_the_package_sheet() {
    use crate::palette::{Palette, Theme};

    for theme in [Theme::DEFAULT_LIGHT, Theme::WARM_LIGHT] {
        let host = Host::default();
        let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
        let mut rt = approval_window(&host, &here, false);
        rt.update(move |s, _| *s.palette = Palette::of(&theme));
        let flow = local_key(&rt, FLOW);
        until(&mut rt, |rt| rect_of(rt, &flow).is_some());
        press(&mut rt, &flow);
        let warning = "Approval needed on this computer";
        until(&mut rt, |rt| top_of(rt, warning).is_some());
        let ink = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(warning))
            .and_then(|e| e.text_color)
            .expect("the warning is drawn")
            .luminance();
        let ground = rt.state.palette.sheet.luminance();
        let ratio = (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
        assert!(ratio >= 4.5, "{warning} has contrast {ratio:.2}:1");
    }
}

/// Two personas that require the same marked flow: the flow has one row of
/// its own, and a persona's public side offers the flow's approval, named
/// by its exact installed release, though the persona itself is marked
/// nowhere.
#[test]
fn two_roots_sharing_a_marked_flow_list_it_once_and_both_offer_it() {
    let host = Host::default();
    host.extra.lock().unwrap().extend([
        public(PERSONA, "persona", "1.0.0"),
        public(SECOND, "persona", "1.0.0"),
    ]);
    let here = Here::new(installed_list(vec![
        installed_row(PERSONA, "persona", false, None),
        installed_row(SECOND, "persona", false, None),
        installed_row(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
    ]));
    let mut rt = approval_window(&host, &here, false);
    let flow = local_key(&rt, FLOW);
    until(&mut rt, |rt| rect_of(rt, &flow).is_some());
    assert_eq!(
        shown_local(&rt.state, crate::state::FIRST)
            .iter()
            .map(|offer| offer.subject.package.as_str())
            .collect::<Vec<_>>(),
        [FLOW]
    );
    let pane = list_pane(&rt);
    for root in [PERSONA, SECOND] {
        press(&mut rt, &row_key(pane, &Pick::Package(root.into())));
        until(&mut rt, |rt| side_names(rt, root));
        until(&mut rt, |rt| {
            top_of(rt, "Approval needed on this computer").is_some()
                && top_of(rt, "@example/flow-board-tidy 1.0.0 needs approval.").is_some()
        });
        let (_, enabled) = approve_button(&rt, root).expect("the persona offers the flow's review");
        // No verified service, watch or directory here: nothing can open.
        assert!(!enabled);
    }
}

/// While the public list can't be read, a release this computer must
/// approve is still listed, under the honest failure, and counted. Once a
/// public listing of the same name returns, at a newer version, that row
/// takes the place of the one picked: the pick is retired, nothing opens,
/// and the public side offers the approval of the version selected here.
#[test]
fn a_public_listing_returning_takes_the_place_of_a_picked_row_of_its_own() {
    let host = Host::default();
    *host.down.lock().unwrap() = true;
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = approval_window(&host, &here, false);
    let flow = local_key(&rt, FLOW);
    until(&mut rt, |rt| {
        top_of(rt, rules::OFFLINE).is_some() && rect_of(rt, &flow).is_some()
    });
    let pane = list_pane(&rt);
    let count = pane_count(&rt);
    assert_eq!(count.as_deref(), Some("1"));
    press(&mut rt, &flow);
    until(&mut rt, |rt| side_names(rt, FLOW));
    until(&mut rt, |rt| {
        top_of(rt, "Approval needed on this computer").is_some()
    });
    assert!(top_of(&rt, "@example/flow-board-tidy 1.0.0 needs approval.").is_some());
    let (_, enabled) = approve_button(&rt, FLOW).unwrap();
    assert!(!enabled);
    // Only its kind and version stand beside it: no public package's facts
    // or actions.
    assert!(rect_of(&rt, "catalog-warning").is_none());
    assert!(top_of(&rt, "Publisher").is_none());

    *host.down.lock().unwrap() = false;
    host.extra
        .lock()
        .unwrap()
        .push(public(FLOW, "flow", "2.0.0"));
    let public_flow = row_key(pane, &Pick::Package(FLOW.into()));
    rt.update(|s, _| try_again(s));
    until(&mut rt, |rt| {
        rect_of(rt, &public_flow).is_some() && rect_of(rt, &flow).is_none()
    });
    settle(&mut rt, 3);
    assert_eq!(picked_now(&rt), None);
    assert!(top_of(&rt, rules::PICK).is_some());
    assert!(!reviewing(&rt));
    assert!(
        here.sent(alfonso_core::wire::Op::CatalogReviewPrepare)
            .is_empty()
    );

    press(&mut rt, &public_flow);
    until(&mut rt, |rt| side_names(rt, FLOW));
    until(&mut rt, |rt| {
        top_of(rt, "@example/flow-board-tidy 1.0.0 needs approval.").is_some()
    });
    assert!(approve_button(&rt, FLOW).is_some());
    assert!(top_of(&rt, "@example/flow-board-tidy 2.0.0 needs approval.").is_none());
}

/// The list's count, as its pane's heading shows it.
pub(super) fn pane_count(rt: &Runtime<App>) -> Option<String> {
    count(&items(&rt.state, crate::state::FIRST))
}

/// The chips and the words typed narrow the rows of their own by kind,
/// full name and version, and the arrows step onto them after the public
/// packages.
#[test]
fn rows_of_their_own_narrow_by_chip_and_search_and_take_the_arrows() {
    let host = Host::default();
    let here = Here::new(transition("release-and-dependency-need-approval"));
    let mut rt = approval_window(&host, &here, false);
    let (flow, persona) = (local_key(&rt, FLOW), local_key(&rt, PERSONA));
    until(&mut rt, |rt| {
        rect_of(rt, &flow).is_some() && rect_of(rt, &persona).is_some()
    });
    let pane = list_pane(&rt);
    assert_eq!(pane_count(&rt).as_deref(), Some("9"));
    press(&mut rt, &format!("catalog-{pane}-chip-Automations"));
    until(&mut rt, |rt| {
        rect_of(rt, &flow).is_some() && rect_of(rt, &persona).is_none()
    });
    // A chip with no public package but a release to approve says nothing
    // of an empty catalog.
    assert!(top_of(&rt, &rules::nothing(Chip::Flows, "")).is_none());
    assert_eq!(pane_count(&rt).as_deref(), Some("1"));
    press(&mut rt, &format!("catalog-{pane}-chip-All"));
    rt.update(|s, _| s.windows.first_mut().panes.catalog.query = TextEdit::new("persona-CTO"));
    until(&mut rt, |rt| {
        rect_of(rt, &persona).is_some() && rect_of(rt, &flow).is_none()
    });
    assert!(top_of(&rt, "@cortexkit/memory-swe").is_none());
    assert!(top_of(&rt, &rules::nothing(Chip::All, "persona-CTO")).is_none());
    rt.update(|s, _| s.windows.first_mut().panes.catalog.query = TextEdit::new("1.0.0"));
    until(&mut rt, |rt| {
        rect_of(rt, &persona).is_some() && rect_of(rt, &flow).is_some()
    });
    rt.update(|s, _| s.windows.first_mut().panes.catalog.query = TextEdit::new(""));
    rt.update(|_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
    rt.frame(0.);
    key(&mut rt, Key::End);
    until(&mut rt, |rt| side_names(rt, PERSONA));
    assert_eq!(picked_now(&rt), Some(local_pick(PERSONA)));
    key(&mut rt, Key::Up);
    until(&mut rt, |rt| side_names(rt, FLOW));
    key(&mut rt, Key::Up);
    until(&mut rt, |rt| side_names(rt, "@vendor/skill-tool"));
}

/// From the keyboard alone: the arrows pick the flow's row of its own, and
/// Return on its "Review and approve here" opens the review over this
/// window with exactly one prepare, of the exact release, and nothing else.
#[test]
fn a_row_of_its_own_opens_its_review_from_the_keyboard_with_one_prepare() {
    use alfonso_core::wire::Op;

    let host = Host::default();
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = approval_window(&host, &here, true);
    let flow = local_key(&rt, FLOW);
    until(&mut rt, |rt| rect_of(rt, &flow).is_some());
    let pane = list_pane(&rt);
    rt.update(|_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
    rt.frame(0.);
    key(&mut rt, Key::End);
    until(&mut rt, |rt| side_names(rt, FLOW));
    until(&mut rt, |rt| {
        approve_button(rt, FLOW).is_some_and(|(_, enabled)| enabled)
    });
    assert!(top_of(&rt, "Approval needed on Studio").is_some());
    assert!(top_of(&rt, "@example/flow-board-tidy 1.0.0 needs approval.").is_some());
    assert!(here.sent(Op::CatalogReviewPrepare).is_empty());
    let (button, _) = approve_button(&rt, FLOW).unwrap();
    let focus = button.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, focus));
    until(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && !e.exiting && e.key.as_deref() == Some(button.as_str()))
    });
    rt.frame(1.);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        reviewing(rt) && here.sent(Op::CatalogReviewPrepare).len() == 1
    });
    settle(&mut rt, 5);
    let prepared = here.sent(Op::CatalogReviewPrepare);
    let recorded: Value = serde_json::from_str(
        approve_record("prepare-dependency-only")["request_bytes"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(prepared, [recorded["params"].clone()]);
    assert!(here.sent(Op::CatalogReviewApply).is_empty());
    let Some(crate::dialog::Dialog::CatalogReview(opened)) = &*rt.state.windows.first().dialog
    else {
        panic!("the review is open over this window");
    };
    let opening = opened.dialog.opening();
    assert_eq!(
        (
            opening.operation,
            opening.package.as_str(),
            opening.version.as_str()
        ),
        (
            alfonso_core::panes::catalog::review::Operation::ApproveHere,
            FLOW,
            "1.0.0"
        )
    );
}

/// Waits until the side's "Review and approve here" for `name` can be
/// pressed, or fails naming the facts it waits for.
pub(super) fn until_enabled(rt: &mut Runtime<App>, name: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !approve_button(rt, name).is_some_and(|(_, enabled)| enabled) {
        if Instant::now() >= deadline {
            let s = &rt.state;
            let held = &s.data.cloud_catalog;
            panic!(
                "the approval can't be pressed: offers current {}, pin {:?}, stamp {}, \
                 directory {}, origin {:?}, picked {:?}, button {:?}",
                s.windows.first().panes.catalog.offers.current(),
                held.approval_pin(),
                held.approval_read_stamp().is_some(),
                s.data.project_computers.current_directory().is_some(),
                crate::source::project_computers::approval_origin(&s.data),
                picked_now(rt),
                approve_button(rt, name),
            );
        }
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A press held down on "Review and approve here" while the release stops
/// needing approval lands on nothing: the row, its pick and the button
/// retire, and letting go opens nothing and prepares nothing.
#[test]
fn a_press_held_while_the_need_clears_opens_nothing() {
    use alfonso_core::wire::Op;

    let host = Host::default();
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = approval_window(&host, &here, true);
    let flow = local_key(&rt, FLOW);
    press(&mut rt, &flow);
    until_enabled(&mut rt, FLOW);
    let (button, _) = approve_button(&rt, FLOW).unwrap();
    rt.frame(1.);
    let [x, y, w, h] = rect_of(&rt, &button).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    here.set(transition("release-and-dependency-approved"));
    // Fonsos and Projects says what's installed changed: the list is read again
    // over the same service.
    rt.update(|s, _| crate::source::catalog_reads::approval_ready_for_test(s));
    until(&mut rt, |rt| {
        rect_of(rt, &flow).is_none() && approve_button(rt, FLOW).is_none()
    });
    assert_eq!(picked_now(&rt), None);
    rt.pointer_up(x, y);
    settle(&mut rt, 5);
    assert!(!reviewing(&rt));
    assert!(here.sent(Op::CatalogReviewPrepare).is_empty());
}

type InstalledAnswer = alfonso_core::wire::projects::kinds::Answer<
    Vec<alfonso_core::wire::projects::kinds::Installed>,
>;

fn answer_of(installed: &Value) -> InstalledAnswer {
    alfonso_core::wire::projects::kinds::Answer::Read(
        alfonso_core::wire::projects::kinds::installed_reply(
            &serde_json::to_vec(installed).unwrap(),
        )
        .unwrap(),
    )
}

/// The one uninterrupted local service these tests read over.
fn service_here() -> alfonso_core::panes::catalog::review::AttemptOrigin {
    alfonso_core::panes::catalog::review::AttemptOrigin {
        connection: 1,
        epoch: 1,
        service: Some(alfonso_core::panes::catalog::review::ServiceContinuity {
            incarnation: "0123456789abcdef".into(),
            watch: 1,
        }),
        computer: None,
    }
}

/// The installed list `answer` at `revision` over `here`: current, or
/// being read again.
fn facts<'a>(
    answer: &'a InstalledAnswer,
    here: &'a alfonso_core::panes::catalog::review::AttemptOrigin,
    revision: u64,
    rereading: bool,
) -> local_only::Facts<'a> {
    local_only::Facts {
        inventory: rules::review::Inventory {
            answer: Some(answer),
            current: !rereading,
            revision,
        },
        origin: Some(here),
        rereading,
    }
}

/// An app whose windows hold the offers a complete, current read of
/// `installed` establishes over one uninterrupted service, kept, but no
/// longer current, while `rereading`.
fn holding(installed: &Value, rereading: bool) -> App {
    let answer = answer_of(installed);
    let here = service_here();
    let mut s = App::new();
    assert!(sync_offers(
        &mut s.windows,
        None,
        &facts(&answer, &here, 1, false)
    ));
    if rereading {
        assert!(sync_offers(
            &mut s.windows,
            None,
            &facts(&answer, &here, 2, true)
        ));
    }
    s
}

/// Every window shares one snapshot of the offers. Polls that find
/// nothing changed copy no row; a window opened during a reread takes the
/// kept snapshot; a changed release replaces the old row and retires its
/// pick, in every window.
#[test]
fn the_windows_share_one_snapshot_through_polls_rereads_and_a_new_window() {
    use crate::state::window::{Opening, WindowState};

    let marked = answer_of(&transition("parent-approved-but-dependency-needs-approval"));
    let here = service_here();
    let mut s = App::new();
    assert!(sync_offers(
        &mut s.windows,
        None,
        &facts(&marked, &here, 1, false)
    ));
    s.windows.first_mut().panes.catalog.pick = Some(local_pick(FLOW));
    let first = s.windows.first().panes.catalog.offers.clone();
    let row = |s: &App| {
        s.windows
            .first()
            .panes
            .catalog
            .offers
            .unlisted_row(None, FLOW, "1.0.0")
            .map(|offer| offer as *const Offer)
    };
    let before = row(&s).expect("the flow's row");
    for _ in 0..2 {
        assert!(!sync_offers(
            &mut s.windows,
            None,
            &facts(&marked, &here, 1, false)
        ));
    }
    assert!(s.windows.first().panes.catalog.offers.same(&first));
    assert_eq!(row(&s), Some(before), "the same row, not a copy");

    assert!(sync_offers(
        &mut s.windows,
        None,
        &facts(&marked, &here, 2, true)
    ));
    let other = WindowState::new(Opening {
        view: (*s.windows.first().view).clone(),
        rail_open: false,
        rail_place_rows: None,
        rail_list: Default::default(),
        focus: String::new(),
        alone: None,
        looks_only: false,
    });
    s.windows.register("secondary", other);
    assert!(sync_offers(
        &mut s.windows,
        None,
        &facts(&marked, &here, 2, true)
    ));
    let kept = s.windows.first().panes.catalog.offers.clone();
    assert!(!kept.current());
    for window in s.windows.ids() {
        let held = &s.windows.get(window).panes.catalog.offers;
        assert!(held.same(&kept));
        assert!(held.unlisted_row(None, FLOW, "1.0.0").is_some());
    }
    assert_eq!(row(&s), Some(before), "kept through the reread");
    assert_eq!(s.windows.first().panes.catalog.pick, Some(local_pick(FLOW)));
    assert!(!sync_offers(
        &mut s.windows,
        None,
        &facts(&marked, &here, 2, true)
    ));

    let mut later = installed_row(FLOW, "flow", true, None);
    later["version"] = "2.0.0".into();
    let later = answer_of(&installed_list(vec![later]));
    assert!(sync_offers(
        &mut s.windows,
        None,
        &facts(&later, &here, 3, false)
    ));
    assert_eq!(s.windows.first().panes.catalog.pick, None);
    for window in s.windows.ids() {
        let held = &s.windows.get(window).panes.catalog.offers;
        assert!(held.current());
        assert!(held.unlisted_row(None, FLOW, "1.0.0").is_none());
        assert_eq!(
            held.unlisted_row(None, FLOW, "2.0.0")
                .map(|offer| offer.subject.clone()),
            Some(alfonso_core::wire::projects::review::PackageRef {
                package: FLOW.into(),
                version: "2.0.0".into(),
            })
        );
    }
}

/// While the installed list is read again over the same connection and
/// service, the row of its own and its pick stay, with nothing to press.
#[test]
fn a_reread_on_the_same_service_keeps_the_row_with_its_action_held() {
    let mut s = holding(
        &transition("parent-approved-but-dependency-needs-approval"),
        true,
    );
    s.windows.first_mut().panes.catalog.pick = Some(local_pick(FLOW));
    assert!(!s.windows.first().panes.catalog.offers.current());
    assert_eq!(
        picked_offer(&s, crate::state::FIRST).map(|offer| offer.subject.clone()),
        Some(release(FLOW))
    );
    assert!(!approval_enabled(&s, crate::state::FIRST));
}

/// Before the public list answers, the releases to approve are listed under
/// "Reading the catalog…" and counted; once it fails, under the failure.
#[test]
fn rows_of_their_own_count_and_stand_under_a_list_still_being_read() {
    let mut s = holding(&transition("release-and-dependency-need-approval"), false);
    let rows = |items: &[Item]| {
        items
            .iter()
            .filter_map(|item| match item {
                Item::Row(pick) => Some(pick.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let reading = items(&s, crate::state::FIRST);
    assert!(matches!(&reading[0], Item::Note(words) if words == rules::READING));
    assert_eq!(rows(&reading), [local_pick(FLOW), local_pick(PERSONA)]);
    assert_eq!(count(&reading).as_deref(), Some("2"));
    s.data.cloud_catalog.list = Reading::Failed;
    let failed = items(&s, crate::state::FIRST);
    assert!(matches!(&failed[0], Item::Offline));
    assert_eq!(rows(&failed), [local_pick(FLOW), local_pick(PERSONA)]);
    assert_eq!(count(&failed).as_deref(), Some("2"));
}

#[test]
fn answered_rail_catalog_keeps_its_package_list_during_the_next_read() {
    let mut s = App::new();
    super::scenes::story(&mut s, Chip::All, None);
    let before = items(&s, crate::state::FIRST);
    assert!(before.iter().any(|item| matches!(item, Item::Row(_))));
    s.data.cloud_catalog.list = Reading::Out;
    assert!(before == items(&s, crate::state::FIRST));
}

/// The MCP servers tab waits for Service Connections, and says so once it
/// can't be reached instead of going on reading.
#[test]
fn the_servers_tab_says_that_service_connections_is_away() {
    use crate::state::FIRST;
    let mut s = App::new();
    s.windows.first_mut().panes.catalog.chip = Chip::McpServers;
    let note = |s: &App| match &items(s, FIRST)[0] {
        Item::Note(words) => words.clone(),
        _ => panic!("the tab starts with a sentence"),
    };
    assert_eq!(note(&s), rules::READING);
    s.data.connections.failed = true;
    assert_eq!(note(&s), rules::CONNECTIONS_OFFLINE);
    // The other tabs show the catalog's packages, which it doesn't keep.
    s.windows.first_mut().panes.catalog.chip = Chip::All;
    assert_eq!(note(&s), rules::READING);
}

#[test]
fn a_saved_server_never_inherits_a_local_package_approval() {
    use crate::state::FIRST;
    let mut s = holding(&transition("release-and-dependency-need-approval"), false);
    let mut body: Value = serde_json::from_str(include_str!(
        "../../../fixtures/connections-app-v1.17/overview.json"
    ))
    .unwrap();
    let server: Value = serde_json::from_str(include_str!(
        "../../../fixtures/connections-app-v1.17/mcp-overview-row.json"
    ))
    .unwrap();
    let pick = Pick::Server(server["connection_id"].as_str().unwrap().into());
    body["connections"] = Value::Array(vec![server]);
    let (overview, targets) = alfonso_core::wire::connections::overview_and_targets(Ok(
        serde_json::to_vec(&body).unwrap(),
    ))
    .unwrap();
    s.data.connections.overview = Some(overview);
    s.data.connections.targets = targets;
    s.data.cloud_catalog.packages = Some(vec![]);
    let listed = items(&s, FIRST);
    assert_eq!(count(&listed).as_deref(), Some("3"));
    assert!(
        matches!(listed.as_slice(), [Item::Row(first), Item::Row(second), Item::Row(last)]
        if first == &pick && second == &local_pick(FLOW) && last == &local_pick(PERSONA))
    );
    s.windows.first_mut().panes.catalog.pick = Some(local_pick(FLOW));
    assert!(picked_offer(&s, FIRST).is_some());
    s.windows.first_mut().panes.catalog.pick = Some(pick);
    assert!(picked_offer(&s, FIRST).is_none());
}

/// From a saved installation's result, this computer's Review… opens the
/// review of approving the saved release on this computer over that
/// result: the window holds the approval on top, with exactly one prepare,
/// the result stays under it, and the saved installation stays saved.
/// Closing the review shows the result again.
#[test]
fn a_saved_installation_gives_its_window_over_to_the_approval_here() {
    saved_installation_to_approval(false);
}

#[test]
fn the_saved_installation_offers_a_review_without_approving_it() {
    saved_installation_to_approval(true);
}

fn saved_installation_to_approval(from_button: bool) {
    use alfonso_core::panes::catalog::review::{Operation, ReviewKey};
    use alfonso_core::wire::Op;

    const SKILL: &str = "@cortexkit/skill-sample";
    let plain = |case: &str| -> Vec<u8> {
        let all: Vec<Value> = serde_json::from_str(include_str!(
            "../../../fixtures/catalog-review-v2/plain-skill.json"
        ))
        .unwrap();
        let record = all.iter().find(|record| record["case"] == case).unwrap();
        record["reply_bytes"]
            .as_str()
            .unwrap()
            .replace("@example/hello-skill", SKILL)
            .into_bytes()
    };
    let host = Host::default();
    let here = Here::new(installed_list(Vec::new()));
    let mut rt = approval_window(&host, &here, true);
    // This computer answers the installation as recorded; once it is saved
    // the skill is selected here and still needs approval.
    let (sent, installed) = (here.sent.clone(), here.installed.clone());
    let (prepare, apply) = (plain("phone-prepare-skill"), plain("phone-apply"));
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            sent.lock()
                .unwrap()
                .push((request.op(), request.params().clone()));
            match request.op() {
                Op::CatalogInstalled => {
                    Ok(serde_json::to_vec(&*installed.lock().unwrap()).unwrap())
                }
                Op::CatalogReviewPrepare if request.params()["change"].get("add").is_some() => {
                    Ok(prepare.clone())
                }
                Op::CatalogReviewPrepare => {
                    Ok(approve_record("prepare-dependency-only")["reply_bytes"]
                        .as_str()
                        .unwrap()
                        .as_bytes()
                        .to_vec())
                }
                Op::CatalogReviewApply => {
                    let mut skill = installed_row(SKILL, "skill", true, None);
                    skill["publisher"] =
                        serde_json::json!({"scope": "@cortexkit", "first_party": true});
                    *installed.lock().unwrap() = installed_list(vec![skill]);
                    Ok(apply.clone())
                }
                _ => Err(subc_client_rs::CallError::Module(
                    serde_json::from_value(
                        serde_json::json!({"code": "unknown_method", "message": "not here"}),
                    )
                    .unwrap(),
                )),
            }
        }));
    });
    let pane = list_pane(&rt);
    press(&mut rt, &row_key(pane, &Pick::Package(SKILL.into())));
    until(&mut rt, |rt| side_names(rt, SKILL));
    rt.frame(1.);
    let action = install::button_key(package_pane(&rt));
    press(&mut rt, &action);
    until(&mut rt, reviewing);
    let confirm = review::INSTALL;
    until(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(confirm) && !e.disabled)
    });
    rt.frame(1.);
    press(&mut rt, confirm);
    let saved = |rt: &Runtime<App>| {
        let Some(crate::dialog::Dialog::CatalogReview(opened)) = &*rt.state.windows.first().dialog
        else {
            return None;
        };
        let key = opened.dialog.attempt_key()?;
        let catalog = &rt.state.data.cloud_catalog;
        let attempt = catalog.reviews.attempts.get(key)?;
        let (_, current, revision) = crate::source::catalog_reads::review_facts(catalog);
        let subject = attempt.approval_subject(&rules::review::Inventory {
            answer: catalog.installed.as_ref(),
            current,
            revision,
        })?;
        Some((
            key.to_owned(),
            subject,
            opened.pane,
            opened.return_focus.clone(),
        ))
    };
    until(&mut rt, |rt| {
        saved(rt).is_some() && approval_enabled(&rt.state, crate::state::FIRST)
    });
    let (key, subject, side, control) = saved(&rt).unwrap();
    assert_eq!(subject, release(SKILL));
    assert_eq!(here.sent(Op::CatalogReviewPrepare).len(), 1);
    let held_install = rt
        .state
        .windows
        .first()
        .dialog
        .as_ref()
        .and_then(crate::dialog::Dialog::held);
    assert!(matches!(
        held_install,
        Some(crate::dialog::one_holder::Held::CatalogReview {
            review: ReviewKey::Fleet { .. },
            ..
        })
    ));

    if from_button {
        rt.frame(1.);
        let button = review::results::review_key(0);
        assert!(rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some(button.as_str())
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Review for "))
                && !e.disabled
        }));
        assert!(
            top_of(
                &rt,
                "Each approval covers one computer. You verify it\u{2019}s you on this device."
            )
            .is_some()
        );
        press(&mut rt, &button);
    } else {
        let (opened_key, opened_subject) = (key.clone(), subject.clone());
        rt.update(move |s, tx| {
            review::open_approval(s, side, control, &opened_subject, Some(&opened_key), tx)
        });
    }
    settle(&mut rt, 3);
    let Some(crate::dialog::Dialog::CatalogReview(opened)) = &*rt.state.windows.first().dialog
    else {
        panic!("a review is open over the window");
    };
    let opening = opened.dialog.opening();
    assert_eq!(
        (opening.operation, opening.package.as_str()),
        (Operation::ApproveHere, SKILL)
    );
    assert!(matches!(
        opened.held(),
        Some(crate::dialog::one_holder::Held::CatalogReview {
            review: ReviewKey::ApproveHere { ref subject, .. },
            attempt: None,
        }) if *subject == release(SKILL)
    ));
    until(&mut rt, |_| here.sent(Op::CatalogReviewPrepare).len() == 2);
    settle(&mut rt, 3);
    let prepared = here.sent(Op::CatalogReviewPrepare);
    assert_eq!(prepared.len(), 2);
    assert_eq!(
        prepared[1],
        serde_json::json!({"change": {"approve_here": {"name": SKILL, "version": "1.0.0"}}, "review": "v2"})
    );
    assert!(
        rt.state
            .data
            .cloud_catalog
            .reviews
            .attempts
            .get(&key)
            .is_some_and(|attempt| attempt.is_saved())
    );
    assert_eq!(here.sent(Op::CatalogReviewApply).len(), 1);
    // The result waits under the review, and comes back once it closes.
    let covered = |rt: &Runtime<App>| {
        matches!(
            rt.state.windows.first().covered_dialogs.last(),
            Some((crate::dialog::Dialog::CatalogReview(under), _))
                if under.dialog.attempt_key() == Some(key.as_str())
        )
    };
    assert!(covered(&rt));
    rt.update(crate::dialog::close);
    settle(&mut rt, 3);
    assert!(!covered(&rt));
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::CatalogReview(result))
            if result.dialog.attempt_key() == Some(key.as_str())
    ));
}
#[test]
fn catalog_mcp_servers_refused_as_damaged_keep_the_header() {
    let mut rt = crate::screen_tests::window_of((1280., 800.));
    rt.update(|s, _| {
        s.show_view_keyed("Catalog");
        s.windows.scene_mut().panes.catalog.chip = Chip::McpServers;
        s.data.connections.overview = None;
        s.data.connections.failed = true;
        let body: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/plexus-0.1.23-pretag/damaged-store-v1/list-of-removed-permissions.json"
        )).unwrap();
        let refusal = subc_client_rs::CallError::Module(serde_json::from_value(body["refused_call"].clone()).unwrap());
        s.data.connections.damage = alfonso_core::wire::DamagedRead::from_call("plexus", &refusal);
    });
    crate::screen_tests::settle(&mut rt, 4);
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Catalog)
        .unwrap()
        .0;
    assert!(top_of(&rt, "MCP servers").is_some());
    assert!(
        top_of(
            &rt,
            "A list of removed permissions is damaged, so Service Connections can't start."
        )
        .is_some()
    );
    assert!(rect_of(&rt, &crate::panes::damaged_doctor_key(pane)).is_some());
}
