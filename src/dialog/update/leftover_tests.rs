use super::super::scenes::updated_with_leftover;
use super::*;

const AUTOMATIC: &str = "CortexKit does this by itself.";
const AUTOMATIC_STATUS: &str = "The extension for your own Chrome isn’t up to date yet.";
const SETUP_STATUS: &str =
    "The extension for your own Chrome couldn’t be checked or was changed by hand.";

#[test]
fn automatic_leftover_at_the_end_of_an_update_is_quiet_and_has_no_button() {
    for (result, title) in [("updated", rules::UPDATED), ("partly", rules::PARTLY)] {
        let mut rt = with(move |s| {
            updated_with_leftover(s, result, false);
            s.update_run.script = Some(Script::default());
        });
        admit(&mut rt);
        assert!(shows(&rt, title));
        assert!(rect_of(&rt, &draw::part_key(9)).is_some());
        assert!(rect_of(&rt, draw::LEFTOVERS).is_some());
        for expected in [AUTOMATIC_STATUS, AUTOMATIC] {
            assert!(shows(&rt, expected));
            let leftovers = rt
                .elements()
                .into_iter()
                .filter(|el| el.text.as_deref() == Some(expected));
            assert!(
                leftovers.count() <= 2,
                "the row is not repeated in the notes"
            );
        }
        assert!(rect_of(&rt, START).is_none());
        assert!(rect_of(&rt, OPEN_SETUP).is_none());
        press(&mut rt, Key::Enter);
        assert!(authorized().is_empty());
        assert!(asked(&rt).is_empty());
    }
}

#[test]
fn setup_leftover_at_the_end_uses_the_run_setup_gate_from_return() {
    let mut rt = with(|s| {
        updated_with_leftover(s, "updated", true);
        s.update_run.script = Some(Script::default());
    });
    admit(&mut rt);
    assert!(shows(&rt, SETUP_STATUS));
    assert!(!shows(&rt, AUTOMATIC));
    assert!(rect_of(&rt, OPEN_SETUP).is_some());
    press(&mut rt, Key::Enter);
    let wants =
        alfonso_core::panes::setup::operation::start(alfonso_core::setup::inputs::Entry::RunAgain);
    assert_eq!(crate::gate::take_authorized(), [wants]);
    assert!(asked(&rt).is_empty());
}
