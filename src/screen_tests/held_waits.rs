//! A message that Chat Views holds without an end, in the window: what it waits for
//! stands under it, whichever device it was sent from, and nothing is offered that
//! would send it again.

use super::*;

fn scene(name: &str) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        show(s);
    });
    settle(&mut rt, 5);
    rt
}

/// The words of every element whose key begins like this, from the top.
fn words(rt: &Runtime<App>, key: &str) -> Vec<(String, String)> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let of = e.key?.strip_prefix(key)?.to_owned();
            Some((of, e.text?))
        })
        .collect()
}

#[test]
fn a_held_message_says_what_ends_its_wait_and_offers_nothing_to_send() {
    let recorded = include_bytes!("../../fixtures/chat-list-holds-v1/from-the-backup.json");
    let recorded: serde_json::Value = serde_json::from_slice(recorded).unwrap();
    let folder = &recorded["entries"][0]["content"]["awaits"]["path"];
    let its_folder = format!(
        "This chat comes back once its folder is chosen on this computer. It was {}.",
        folder.as_str().unwrap()
    );
    for (name, id, line, reason) in [
        (
            "chat-held-from-the-backup",
            "c-1",
            "Waiting for this chat to come back",
            &*its_folder,
        ),
        (
            "chat-held-by-a-pause",
            "c-1",
            "Waiting for the reply before it",
            "This Fonso\u{2019}s last reply is paused until its sign-in or key works again.",
        ),
        // Two wait for the same, so only the second says for what.
        (
            "chat-held-by-the-vault",
            "c-2",
            "Waiting for the Credential Vault",
            "It\u{2019}s locked or still starting on the Fonso\u{2019}s computer. Your message goes \
             out by itself once it opens.",
        ),
    ] {
        let rt = scene(name);
        let says = |words: &str| vec![(id.to_owned(), words.to_owned())];
        assert_eq!(words(&rt, "sent-state-"), says(line), "{name}");
        assert_eq!(words(&rt, "sent-reason-"), says(reason), "{name}");
        for does in ["retry", "send-now"] {
            let key = format!("sent-{does}-");
            assert_eq!(words(&rt, &key), [], "{name}");
        }
        // A screen reader hears it with the words of each message.
        let heard = rt.elements().into_iter().filter(|e| {
            let label = e.label.as_deref();
            label.is_some_and(|label| label.ends_with(line))
        });
        let messages = if id == "c-1" { 1 } else { 2 };
        assert_eq!(heard.count(), messages, "{name}");
    }
}
