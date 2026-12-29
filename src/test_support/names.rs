//! What a page calls a computer, for the tests that its name reads the same on
//! every page: two computers of one name each carry their id, and a rename shows
//! with the next draw.

use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};
use rune::Runtime;

use super::{settle, window_of};
use crate::state::App;

pub const HERE: &str = "a94e3b17c0d258f671ab9e04d3c5620f";
pub const ROOMY: (f32, f32) = (1440., 900.);

pub fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    let mut rt = window_of(size);
    rt.update(|s, _| show(s));
    settle(&mut rt, 8);
    rt
}

/// All the window says, in its text and its spoken labels.
pub fn said(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .flat_map(|e| [e.text, e.label].into_iter().flatten())
        .map(|words| words.replace(['\u{2066}', '\u{2069}'], ""))
        .collect()
}

pub fn says(rt: &Runtime<App>, words: &str) -> bool {
    said(rt).iter().any(|said| said.contains(words))
}

/// Connected Devices names this computer and `ids`, each with `name`, as its
/// watch does after a rename.
pub fn name_all(s: &mut App, ids: &[String], name: &str) {
    let device = |id: &String| Device {
        fingerprint: id.clone(),
        name: Some(name.into()),
        class: "computer".into(),
        trust: Some("verified".into()),
        tunnel: "established".into(),
        ..Device::default()
    };
    s.data
        .apply_computer_devices(DeviceEvent::Snapshot(Inventory {
            fingerprint: Some(HERE.into()),
            name: Some(name.into()),
            devices: ids.iter().map(device).collect(),
            ..Inventory::default()
        }));
}

/// The page of `scene` calls each of the computers `ids` finds in it by the
/// label with its id, and by another name once each has that.
pub fn follows(scene_name: &str, ids: impl Fn(&mut App) -> Vec<String>) {
    let mut rt = scene(scene_name, ROOMY);
    let mut found = Vec::new();
    rt.update(|s, _| found = ids(s));
    let ids = found;
    assert!(!ids.is_empty(), "{scene_name} names a computer");
    for name in ["Twin", "Renamed twin"] {
        rt.update(|s, _| name_all(s, &ids, name));
        settle(&mut rt, 2);
        for id in &ids {
            let label = rt.state.data.computer_label(id).expect("a name").to_owned();
            assert!(label.starts_with(&format!("{name} \u{b7} ")), "{label}");
            assert!(
                says(&rt, &label),
                "{scene_name} doesn't say {label}: {:#?}",
                said(&rt)
                    .iter()
                    .filter(|said| said.contains("win"))
                    .collect::<Vec<_>>()
            );
        }
    }
}

/// What the computer `id` is called now.
pub fn label_of(rt: &Runtime<App>, id: &str) -> String {
    let label = rt.state.data.computer_label(id);
    label.expect("a name").to_owned()
}
