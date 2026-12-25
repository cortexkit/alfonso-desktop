//! Pictures of the Models tab's own states for review, beside those of the
//! whole page and drawn the same way ([`Album`]).

use super::super::super::tests::pictures::{Album, SMALL, WIDE};
use super::*;

/// Asks for Never on the delegated work's rule for GPT-6.2 Sol.
fn ask_for_never(rt: &mut Runtime<App>) {
    press(rt, &of_model(SOL, DELEGATED));
    pick(rt, RuleState::Never);
}

type Act = fn(&mut Runtime<App>);

/// Each picture's name, the page it shows and what is done before it.
fn scenes() -> [(&'static str, Value, Act); 9] {
    let withdrawn =
        include_str!("../../../../../../fixtures/route-settings-draft-3/page-withdrawn.reply.json");
    let saved = || sample(PAGE);
    [
        // The last model and the last column, reached by key.
        ("end", saved(), |rt| {
            bring(rt, &of_model(RETIRED, HEAD));
            keyboard_to(rt, &of_model(RETIRED, HEAD));
            push(rt, Key::End);
        }),
        ("menu", saved(), |rt| press(rt, &of_model(OPUS, DELEGATED))),
        ("chat-menu", saved(), |rt| press(rt, &of_model(TERRA, HEAD))),
        ("asked", saved(), ask_for_never),
        ("refused", saved(), |rt| {
            ask_for_never(rt);
            let (id, _) = one_change(rt);
            refuse(rt, id, Some(InvalidReason::ModelNotAvailableForTask));
        }),
        // With the bar of a draft under the tab.
        ("draft", saved(), |rt| {
            ask_for_never(rt);
            answer(rt, &sample(wire::PAGE_CHANGE));
        }),
        // The keyboard is on a cell that takes no press, by the arrows.
        ("fixed", saved(), |rt| {
            keyboard_to(rt, &of_model("openai/gpt-6-luna", DELEGATED));
            push(rt, Key::Down);
        }),
        ("many", with_models(40), |_| {}),
        ("withdrawn", sample(withdrawn), |_| {}),
    ]
}

#[test]
#[ignore = "draws the Models tab's pictures into the folder ALFONSO_ROUTING_PAGE_PICTURES names"]
fn routing_models_pictures() {
    let album = Album::open();
    for (name, page, act) in scenes() {
        let name = format!("models-{name}");
        if !album.wants(&name) {
            continue;
        }
        for (size, scale, said) in [WIDE, SMALL] {
            let mut rt = models_in(size, &page);
            rt.set_viewport(size, scale);
            settle(&mut rt, 10);
            act(&mut rt);
            album.draw(rt, &format!("{name}-{said}"), scale);
        }
    }
}
