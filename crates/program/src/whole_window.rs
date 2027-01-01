//! Tests of the whole window with the page of every area in it, as people get
//! it: those over every scene there is, and those that need the page of an area
//! beside others. A test of one area alone stands in that area's crate, and one
//! that needs none in the library.

use alfonso_desktop::area;
use alfonso_desktop::state::App;
use alfonso_desktop::test_support::{self as support, picture_scenes};
use rune::Runtime;

mod computer_names;
mod dialogs_still;
mod headings;
mod open_failure;
mod places;
mod pointer_cursor;
mod return_press;
mod spacing;
mod spoken_names;
mod start;
mod start_still;

/// Has the windows of these tests draw what the program's own do. Each test
/// calls it before it asks for a window or a scene.
fn set_areas() {
    area::set_for_tests(&super::AREAS);
}

/// The library's window of the sample fleet.
fn window_of(size: (f32, f32)) -> Runtime<App> {
    set_areas();
    support::window_of(size)
}

/// Sets the scene `name` up.
fn show(s: &mut App, name: &str) {
    let (_, scene) = picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    scene(s);
}
