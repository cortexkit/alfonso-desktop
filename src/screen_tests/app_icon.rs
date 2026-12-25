//! The App icon row of Settings, Appearance & input: the color behind
//! Alfonso in the app's icon, picked by pointer and by keys.

use alfonso_core::appearance::AppIcon;
use alfonso_core::panes::settings::app_icon as words;
use rune::accesskit::{Role, Toggled};
use rune::{Key, Runtime};

use super::*;

/// A tile's side, and how far apart two tiles start.
const TILE: f32 = 44.;
const PITCH: f32 = 52.;

const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];

/// The Appearance page with the row shown, and `picked` picked.
fn page(size: (f32, f32), picked: AppIcon) -> (Runtime<App>, u64) {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        crate::panes::settings::scene(s, crate::panes::settings::Scene::Appearance);
        s.panes.settings.icon_offered = true;
        s.pick_icon(picked);
    });
    settle(&mut rt, 8);
    let pane = settings_pane(&rt);
    (rt, pane)
}

fn settings_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Settings)
        .expect("Settings is drawn")
        .0
}

fn tile(pane: u64, icon: AppIcon) -> String {
    format!("app-icon-{pane}-{}", icon.word())
}

/// The tile that holds the keyboard.
fn reached(rt: &Runtime<App>, pane: u64) -> Option<AppIcon> {
    let at = keyboard_at(rt)?;
    AppIcon::ALL
        .into_iter()
        .find(|icon| tile(pane, *icon) == at)
}

fn picked(rt: &Runtime<App>) -> AppIcon {
    rt.state.appearance.icon.pick()
}

/// Where every tile stands, in order.
fn tiles(rt: &Runtime<App>, pane: u64) -> Vec<[f32; 4]> {
    AppIcon::ALL
        .into_iter()
        .map(|icon| rect_of(rt, &tile(pane, icon)).unwrap_or_else(|| panic!("no {icon:?} tile")))
        .collect()
}

fn reach(rt: &mut Runtime<App>, pane: u64, icon: AppIcon) {
    rt.update(|_, tx| tx.focus(tile(pane, icon), true));
    rt.frame(0.);
    assert_eq!(reached(rt, pane), Some(icon));
}

#[test]
fn the_row_shows_only_where_settings_offers_it() {
    let (mut rt, pane) = page((1280., 800.), AppIcon::Butter);
    assert!(rect_of(&rt, "settings-app-icon").is_some());
    let texts = |rt: &Runtime<App>, word: &str| {
        rt.elements()
            .iter()
            .filter(|el| !el.exiting && el.text.as_deref() == Some(word))
            .count()
    };
    assert_eq!(texts(&rt, words::LABEL), 1);
    assert_eq!(texts(&rt, words::DESCRIPTION), 1);
    assert_eq!(
        texts(&rt, "Butter"),
        1,
        "the pick's name stands by the title"
    );

    rt.update(|s, _| s.panes.settings.icon_offered = false);
    settle(&mut rt, 4);
    assert!(rect_of(&rt, "settings-app-icon").is_none());
    assert!(rect_of(&rt, &tile(pane, AppIcon::Automatic)).is_none());
    assert_eq!(texts(&rt, words::LABEL), 0);
    // Tab goes from the accents straight to the Input section.
    rt.update(|s, tx| {
        let accent = alfonso_core::panes::settings::accent_name(s.appearance.accent);
        tx.focus(format!("accent-choices-{pane}-{accent}"), true);
    });
    rt.frame(0.);
    press_key(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt), Some(format!("settings-input-{pane}-0")));
}

/// A window as it opens shows what this system's Settings offers.
#[test]
fn a_window_opens_with_the_row_as_this_system_offers_it() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        crate::panes::settings::scene(s, crate::panes::settings::Scene::Appearance);
    });
    settle(&mut rt, 8);
    assert!(rect_of(&rt, "settings-accent").is_some());
    assert_eq!(
        rect_of(&rt, "settings-app-icon").is_some(),
        words::offered()
    );
}

/// The tiles are 44 points, 8 apart, and wrap within the row, whose words
/// they stand under.
#[test]
fn the_tiles_wrap_over_the_rows_whole_width() {
    let mut lines = Vec::new();
    for size in SIZES {
        let (rt, pane) = page(size, AppIcon::Automatic);
        let drawn = tiles(&rt, pane);
        let row = rect_of(&rt, "settings-app-icon").unwrap();
        let first = drawn[0];
        let columns = drawn.iter().filter(|tile| tile[1] == first[1]).count();
        for (at, tile) in drawn.iter().enumerate() {
            let [across, down] = [(at % columns) as f32, (at / columns) as f32];
            assert_eq!([tile[2], tile[3]], [TILE; 2], "{size:?}, tile {at}");
            assert!(
                (tile[0] - first[0] - across * PITCH).abs() < 0.6
                    && (tile[1] - first[1] - down * PITCH).abs() < 0.6,
                "{size:?}, tile {at}: {tile:?}"
            );
            assert!(tile[0] + tile[2] <= row[0] + row[2], "{size:?}, tile {at}");
        }
        assert!(columns < AppIcon::ALL.len(), "{size:?}");
        lines.push(columns);
    }
    assert_ne!(lines[0], lines[1], "the two sizes wrap in different places");
}

#[test]
fn tab_stops_once_on_the_pick_and_arrows_move_without_picking() {
    for size in SIZES {
        let (mut rt, pane) = page(size, AppIcon::Butter);
        rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
        rt.frame(0.);
        for _ in 0..2 {
            press_key(&mut rt, Key::Tab);
            assert_eq!(reached(&rt, pane), None);
        }
        press_key(&mut rt, Key::Tab);
        assert_eq!(reached(&rt, pane), Some(AppIcon::Butter), "{size:?}");
        let says = |rt: &Runtime<App>, word: &str| {
            rt.elements()
                .iter()
                .any(|el| el.text.as_deref() == Some(word))
        };
        assert!(says(&rt, "Pick it"), "the status bar names the row's keys");
        assert!(!says(&rt, "Change accent"));
        press_key(&mut rt, Key::Right);
        assert_eq!(reached(&rt, pane), Some(AppIcon::Yellow));
        assert_eq!(picked(&rt), AppIcon::Butter, "an arrow only moves");
        press_key(&mut rt, Key::Tab);
        assert_eq!(
            keyboard_at(&rt),
            Some(format!("settings-input-{pane}-0")),
            "one more Tab leaves the row"
        );
        press_with(&mut rt, Key::Tab, REVERSE_TAB);
        assert_eq!(
            reached(&rt, pane),
            Some(AppIcon::Butter),
            "back on the pick"
        );
        press_with(&mut rt, Key::Tab, REVERSE_TAB);
        let accent = keyboard_at(&rt).unwrap();
        assert!(accent.starts_with("accent-choices-"), "{accent}");
    }
}

/// From every tile, each arrow goes where the drawn lines say.
#[test]
fn the_arrows_follow_the_lines_as_they_are_wrapped() {
    for size in SIZES {
        let (mut rt, pane) = page(size, AppIcon::Automatic);
        let drawn = tiles(&rt, pane);
        let last = drawn.len() - 1;
        // The tile right under or over, else the last tile where the last
        // line is too short, else the same one.
        let beside = |at: usize, by: f32| {
            let [x, y, ..] = drawn[at];
            let near = |a: f32, b: f32| (a - b).abs() < 1.;
            if let Some(to) = drawn
                .iter()
                .position(|tile| near(tile[0], x) && near(tile[1], y + by))
            {
                to
            } else if by > 0. && !near(drawn[last][1], y) {
                last
            } else {
                at
            }
        };
        for at in 0..=last {
            for (key, to) in [
                (Key::Right, (at + 1) % (last + 1)),
                (Key::Left, (at + last) % (last + 1)),
                (Key::Down, beside(at, PITCH)),
                (Key::Up, beside(at, -PITCH)),
                (Key::Home, 0),
                (Key::End, last),
            ] {
                reach(&mut rt, pane, AppIcon::ALL[at]);
                press_key(&mut rt, key.clone());
                settle(&mut rt, 1);
                assert_eq!(
                    reached(&rt, pane),
                    Some(AppIcon::ALL[to]),
                    "{size:?}: {key:?} from {:?}",
                    AppIcon::ALL[at]
                );
            }
        }
        assert_eq!(picked(&rt), AppIcon::Automatic);
        // The tile reached is scrolled into sight.
        reach(&mut rt, pane, AppIcon::Automatic);
        press_key(&mut rt, Key::End);
        settle(&mut rt, 4);
        let end = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(tile(pane, AppIcon::Plum).as_str()))
            .unwrap();
        assert!(
            end.visible[2] >= TILE - 0.5 && end.visible[3] >= TILE - 0.5,
            "{size:?}: only {:?} of {:?} is in sight",
            end.visible,
            end.rect
        );
    }
}

#[test]
fn return_and_space_pick_the_tile_the_keyboard_is_on() {
    let (mut rt, pane) = page((1280., 800.), AppIcon::Automatic);
    crate::gate::take_attempted();
    reach(&mut rt, pane, AppIcon::Mint);
    press_key(&mut rt, Key::Enter);
    assert_eq!(picked(&rt), AppIcon::Mint);
    assert_eq!(
        reached(&rt, pane),
        Some(AppIcon::Mint),
        "the keyboard stays"
    );
    press_key(&mut rt, Key::Left);
    assert_eq!(picked(&rt), AppIcon::Mint);
    press_text(&mut rt, " ");
    assert_eq!(picked(&rt), AppIcon::Sky);
    assert_eq!(reached(&rt, pane), Some(AppIcon::Sky));
    assert!(
        crate::gate::take_attempted().is_empty(),
        "a pick asks for no approval"
    );
}

#[test]
fn a_screen_reader_hears_one_radio_group_of_the_colors_names() {
    let (mut rt, pane) = page((1280., 800.), AppIcon::Butter);
    reach(&mut rt, pane, AppIcon::Butter);
    let tree = rt.accessibility_tree();
    let groups: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::RadioGroup && node.label() == Some(words::LABEL))
        .collect();
    assert_eq!(groups.len(), 1);
    let group = &groups[0].1;
    assert_eq!(group.description(), Some(words::DESCRIPTION));
    assert_eq!(group.size_of_set(), Some(AppIcon::ALL.len()));
    let radios: Vec<_> = group
        .children()
        .iter()
        .map(|id| &tree.nodes.iter().find(|(at, _)| at == id).unwrap().1)
        .collect();
    assert_eq!(radios.len(), AppIcon::ALL.len());
    for (radio, icon) in radios.iter().zip(AppIcon::ALL) {
        assert_eq!(radio.role(), Role::RadioButton);
        assert_eq!(radio.label(), Some(words::name(icon)));
        assert_eq!(radio.description(), None, "the name is said once");
        assert_eq!(
            radio.toggled(),
            Some(if icon == AppIcon::Butter {
                Toggled::True
            } else {
                Toggled::False
            }),
            "{icon:?}"
        );
    }
    assert!(group.children().contains(&tree.focus));
}

#[test]
fn a_press_picks_at_once_and_a_hover_shows_the_name() {
    let (mut rt, pane) = page((1280., 800.), AppIcon::Automatic);
    let coral = rect_of(&rt, &tile(pane, AppIcon::Coral)).unwrap();
    rt.pointer_move(coral[0] + 22., coral[1] + 22.);
    rt.frame(0.);
    for _ in 0..20 {
        rt.frame(0.1);
    }
    assert_eq!(
        rt.help_tooltip().map(|(name, _)| name.to_string()),
        Some("Coral".into())
    );
    click(&mut rt, coral);
    assert_eq!(picked(&rt), AppIcon::Coral);
    let ringed: Vec<_> = AppIcon::ALL
        .into_iter()
        .filter(|icon| {
            let key = tile(pane, *icon);
            rt.elements().into_iter().any(|el| {
                el.key.as_deref() == Some(key.as_str())
                    && el.border_color == Some(rt.state.palette.picked_rule)
            })
        })
        .collect();
    assert_eq!(ringed, [AppIcon::Coral], "only the pick has Accent's ring");
    assert_eq!(
        keyboard_at(&rt),
        Some(crate::holder::pane_key(pane)),
        "a press leaves the keyboard with the pane, as on the accents"
    );
}

/// The icon is the app's, not a window's: a pick in one window is the pick
/// every other window draws next.
#[test]
fn every_window_follows_a_pick_at_once() {
    const B: &str = "b";
    let (mut rt, _) = page((1280., 800.), AppIcon::Automatic);
    rt.update(|s, _| s.open_test_window(B));
    let checked = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some("app-icon-picked"))
            .and_then(|el| el.text)
    };
    rt.set_window_key(Some(B));
    settle(&mut rt, 4);
    assert_eq!(checked(&rt).as_deref(), Some("Automatic"));
    rt.set_window_key(None);
    settle(&mut rt, 4);
    let pane = settings_pane(&rt);
    let lime = rect_of(&rt, &tile(pane, AppIcon::Lime)).unwrap();
    click(&mut rt, lime);
    assert_eq!(checked(&rt).as_deref(), Some("Lime"));
    rt.set_window_key(Some(B));
    rt.frame(0.);
    assert_eq!(checked(&rt).as_deref(), Some("Lime"));
}
