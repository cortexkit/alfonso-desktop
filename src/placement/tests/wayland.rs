use std::cell::Cell;

use rune::{Env, Runtime};

use super::*;

fn logical(plan: &Opening) -> Option<(f32, f32)> {
    assert_eq!(plan.options.position, None);
    assert_eq!(plan.options.physical_size, None);
    assert_eq!(plan.display, None);
    plan.logical_size
}

fn started(dir: &Config, saved_main: Option<(f32, f32)>) -> Runtime<App> {
    let _ = crate::state::OPTIONS.set(crate::state::Options {
        sample: true,
        ..Default::default()
    });
    let mut file = dir.open(false, false);
    file.view_only = true;
    let app = start_with(file, &[], false, |size| {
        assert_eq!(size, saved_main);
        crate::app_with_size(size.unwrap_or(DEFAULT_SIZE), MIN_SIZE)
    });
    // The headless runtime takes its viewport explicitly rather than using
    // the native builder's size. Secondary windows still take their spec.
    let mut rt = app.headless_runtime(saved_main.unwrap_or(DEFAULT_SIZE), Env::new(false, 1.));
    rt.frame(0.);
    rt
}

#[test]
fn wayland_close_saves_the_drawn_logical_size_for_next_start() {
    let dir = Config::new("wayland-close");
    let mut rt = started(&dir, None);
    let size = (1430., 910.);
    rt.set_viewport(size, 1.5);
    rt.frame(0.);
    rt.update(|s, tx| {
        assert!(matches!(close_requested(s, tx), rune::CloseResponse::Close));
    });

    let saved = dir.read();
    assert_eq!(saved.windows.len(), 1);
    let record = &saved.windows[0];
    assert_eq!(record.wayland_size, WaylandSize::new(size, false));
    assert_eq!(record.place, None);
    assert_eq!(logical(&opening(Some(record), &[], true)), Some(size));
    started(&dir, Some(size));
}

#[test]
fn wayland_quit_reopens_two_windows_at_their_own_logical_sizes() {
    let dir = Config::holding(
        "wayland-quit",
        vec![record(None, "Focus"), record(None, "Fleet")],
    );
    let mut rt = started(&dir, None);
    let main = (1450., 915.);
    let second = (1135., 765.);
    let key = shared_key(2);
    rt.set_viewport(main, 1.);
    rt.frame(0.);
    rt.with_window(&key, |window| {
        window.set_viewport(second, 2.);
        window.frame(0.);
    })
    .unwrap();
    rt.update(quit);

    let saved = dir.read();
    assert_eq!(saved.windows.len(), 2);
    for (record, size) in saved.windows.iter().zip([main, second]) {
        assert_eq!(record.wayland_size, WaylandSize::new(size, false));
        assert_eq!(logical(&opening(Some(record), &[], true)), Some(size));
    }
    let mut reopened = started(&dir, Some(main));
    reopened
        .with_window(&key, |window| window.frame(0.))
        .unwrap();
    assert_eq!(
        reopened
            .state
            .windows
            .get(Some(key.as_str()))
            .wayland
            .get()
            .saved(None),
        WaylandSize::new(second, false),
        "the second window's spec used its own saved logical size",
    );
}

#[test]
fn wayland_maximized_keeps_the_earlier_windowed_size() {
    let dir = Config::new("wayland-maximized");
    let mut rt = started(&dir, None);
    let windowed = (1235., 875.);
    rt.set_viewport(windowed, 1.);
    rt.frame(0.);
    rt.set_maximized(true);
    rt.set_viewport((1920., 1080.), 1.);
    rt.frame(0.);
    rt.update(|s, tx| {
        close_requested(s, tx);
    });
    let saved = dir.read();
    let plan = opening(saved.windows.first(), &[], true);
    assert!(plan.maximized);
    assert_eq!(logical(&plan), Some(windowed));
}

#[test]
fn wayland_full_screen_or_no_drawable_size_keeps_the_saved_member() {
    let held = WaylandSize::new((1310., 845.), true);
    // On Wayland a minimized window supplies no native minimized flag.
    // Without a usable frame there is no new size to store.
    let view = Cell::new(WaylandView::default());
    assert_eq!(view.get().saved(held), held);
    WaylandView::draw(&view, (0., 0.), false, false);
    assert_eq!(view.get().saved(held), held);

    let dir = Config::holding(
        "wayland-full-screen",
        vec![WindowRecord {
            wayland_size: held,
            ..record(None, "Fleet")
        }],
    );
    let mut rt = started(&dir, Some((1310., 845.)));
    rt.set_full_screen(true);
    rt.set_viewport((1920., 1080.), 1.);
    rt.frame(0.);
    rt.update(|s, tx| {
        close_requested(s, tx);
    });
    assert_eq!(dir.read().windows[0].wayland_size, held);
}

#[test]
fn wayland_size_is_capped_by_the_largest_display_in_points() {
    let mut screens = displays();
    screens[0].size = (1400, 900);
    screens[1].size = (3200, 2000);
    let mut record = record(None, "Fleet");
    record.wayland_size = WaylandSize::new((2048., 1350.), false);
    assert_eq!(
        logical(&opening(Some(&record), &screens, true)),
        Some((1600., 1000.))
    );
    assert_eq!(
        logical(&opening(Some(&record), &[], true)),
        Some((2048., 1350.))
    );
}

#[test]
fn wayland_leaves_the_x11_place_for_a_later_x11_run() {
    let displays = displays();
    let x11 = window(&displays[0], (100, 100), (1300, 840));
    let place = here(x11);
    let dir = Config::holding("x11-wayland-x11", vec![record(place.clone(), "Fleet")]);
    let mut file = dir.open(false, false);
    file.view_only = true;
    let opened = file.take_opening().remove(0);
    let plan = opening(Some(&opened), &displays, true);
    assert_eq!(
        logical(&plan),
        None,
        "an older record uses the Wayland default"
    );
    assert!(!plan.maximized);
    let mut shown = Shows::new("Fleet", "x");
    shown.choices.for_page("Fleet").picks.insert(1, "y".into());
    file.register(1, opened);
    let view = Cell::new(WaylandView::default());
    WaylandView::draw(&view, (1490., 970.), false, false);
    let showing = Showing {
        wayland: view.get(),
        ..shown.showing()
    };
    file.save_with([(1, showing)], Save::Minute, unmeasured, write);
    file.finish_writes();
    let wayland_size = WaylandSize::new((1490., 970.), false);
    assert_eq!(
        dir.read().windows,
        [WindowRecord {
            wayland_size,
            ..shown.at(place)
        }]
    );

    let mut x11_run = dir.open(false, false);
    let opened = x11_run.take_opening().remove(0);
    let plan = opening(Some(&opened), &displays, false);
    assert_eq!(plan.logical_size, None);
    assert_eq!(plan.options.position, Some((100, 100)));
    assert_eq!(plan.options.physical_size, Some((1300, 840)));
    x11_run.register(1, opened);
    x11_run.save_with([(1, shown.showing())], Save::Minute, |_| Some(x11), write);
    x11_run.finish_writes();
    assert_eq!(dir.read().windows[0].wayland_size, wayland_size);
}

#[test]
fn other_systems_do_not_create_the_wayland_member() {
    let displays = displays();
    let place = window(&displays[0], (100, 100), (1300, 840));
    let dir = Config::new("no-wayland-member");
    let mut file = dir.open(false, false);
    let shown = Shows::new("Fleet", "x");
    file.register(1, shown.at(None));
    let view = Cell::new(WaylandView::default());
    WaylandView::draw(&view, (1490., 970.), false, false);
    let showing = Showing {
        wayland: view.get(),
        ..shown.showing()
    };
    file.save_with([(1, showing)], Save::Minute, |_| Some(place), write);
    file.finish_writes();
    let saved = dir.read();
    assert_eq!(saved.windows[0], shown.at(here(place)));
    let json: serde_json::Value = serde_json::from_slice(&dir.bytes()).unwrap();
    assert!(json["windows"][0].get("wayland_size").is_none());
}
