//! Messages that installed modules changed before the model got them, in a real
//! window over the recorded chat of `fixtures/chat-list-changed-by-v1`.

use alfonso_chat::list::shared::Answer;

use alfonso_core::wire::health::ModuleNames;

use super::listed::{Played, Plays, at_every_level};
use super::*;
use crate::screen_tests::gpu::Pictures;

fn told() -> Answer {
    let path = "/fixtures/chat-list-changed-by-v1/full.json";
    let told = std::fs::read(format!("{}{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&told).unwrap()
}

/// The names of modules that this computer has.
fn installed(modules: &[(&str, &str)]) -> ModuleNames {
    let row = |(id, name): &(&str, &str)| {
        json!({
            "module_id": id, "display_name": name, "nonce_verified": true, "ready": true,
            "roles": [], "control_ops": [],
            "capabilities": {"provides": [], "requires": [], "must_never_reach": []},
        })
    };
    let rows: Vec<_> = modules.iter().map(row).collect();
    let list = json!({"generation": 1, "modules": rows});
    ModuleNames::from_catalog(&serde_json::from_value(list).unwrap())
}

/// What the lines under the person's messages say, from the top, and that each
/// is under its bubble, at the right, over nothing else.
fn lines(rt: &Runtime<App>) -> Vec<String> {
    let all = rt.elements();
    let shown = |element: &&rune::ElementInfo| !element.exiting && element.text.is_some();
    let mut found: Vec<_> = all
        .iter()
        .filter(|element| element.path.contains("changed-by-"))
        .filter(shown)
        .collect();
    found.sort_by(|one, other| one.rect[1].total_cmp(&other.rect[1]));
    for line in &found {
        let row = line.path.split("/changed-by-").next().unwrap();
        let bubble = all
            .iter()
            .find(|element| element.path == format!("{row}/message-bubble"))
            .expect("its bubble");
        let [x, y, w, h] = line.rect;
        let [left, top, width, height] = bubble.rect;
        assert!(y >= top + height - 0.5, "under its bubble");
        assert!((x + w - (left + width)).abs() < 1.5, "at its right edge");
        let over = all.iter().filter(shown).find(|element| {
            let [ox, oy, ow, oh] = element.rect;
            element.path != line.path && ox < x + w && x < ox + ow && oy < y + h && y < oy + oh
        });
        assert_eq!(over.map(|element| &element.text), None, "over another text");
    }
    found
        .iter()
        .map(|line| line.text.clone().unwrap())
        .collect()
}

#[test]
fn each_changed_message_says_by_which_modules() {
    at_every_level(|level| {
        // High enough for the whole chat: only rows near sight are drawn.
        let mut played = Played::sized(&told(), level, (1280., 860.));
        played.rests();
        // A module that this computer doesn't have goes by words made of its id.
        let made = "Changed by Hide phones and Translate";
        assert_eq!(lines(&played.rt), ["Changed by Hide phones", made]);
        played.rt.update(|s, _| {
            let modules = [("hide-phones", "Number shield"), ("translate", "Translate")];
            s.data.apply_module_names(installed(&modules));
        });
        played.rests();
        let names = "Changed by Number shield and Translate";
        assert_eq!(lines(&played.rt), ["Changed by Number shield", names]);
        if let Some(folder) = std::env::var_os("CHANGED_BY_PICTURES") {
            let mut whole = Played::sized(&told(), level, (1280., 860.));
            whole.rt.update(|s, _| {
                let modules = [("hide-phones", "Hide phones"), ("translate", "Translate")];
                s.data.apply_module_names(installed(&modules));
            });
            whole.rests();
            let rgba = Pictures::sized(1280, 860).capture(&mut whole.rt);
            let path = std::path::Path::new(&folder).join(format!("{level:?}.png"));
            rune::render::write_png(&path, 1280, 860, &rgba).unwrap();
        }
    });
}
