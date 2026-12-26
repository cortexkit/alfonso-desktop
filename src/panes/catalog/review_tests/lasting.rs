//! Installing Linear with two Fonsos ticked: what Install signs stands
//! under their list, and Install waits, by its button and by Return, while
//! that is being prepared.

use alfonso_core::panes::computer_check;
use rune::{ElementInfo, Runtime};

use crate::panes::ask_dialog::approval_view::signs;
use crate::panes::catalog::review::INSTALL;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::{click, press_return, settle};
use crate::state::App;

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The ticks' boxes of the list of Fonsos, in order.
fn ticks(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut ticks: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("approval-pick-"))
        })
        .collect();
    ticks.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    ticks
}

fn words(rt: &Runtime<App>, end: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.ends_with(end)))
}

/// The end of the sentence that Install signs.
const SIGNED: &str = " may use Linear \u{b7} on studio and laptop \u{b7} Until you revoke it";

/// The words of the sign that this computer checks it's the person.
fn check(rt: &Runtime<App>) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(computer_check::badge()))
}

#[test]
fn install_waits_while_what_the_ticks_sign_is_prepared() {
    for size in [(1440., 900.), (980., 640.)] {
        let mut rt = scene("catalog-review-lasting", size);
        assert!(words(&rt, SIGNED));
        assert!(element(&rt, signs::SIGNS).is_some());
        let install = element(&rt, INSTALL).expect("Install");
        assert!(install.focusable);
        assert_eq!(
            install.label.as_deref(),
            Some("Install, then verify it\u{2019}s you")
        );
        // The check's sign stands on the button's line, to its left.
        let sign = check(&rt).expect("the check's sign");
        assert!(sign.rect[0] + sign.rect[2] <= install.rect[0], "{size:?}");
        assert!(sign.rect[1] >= install.rect[1]);
        let _ = crate::gate::take_attempted();

        // Another tick: the last words stay, and Install waits.
        let third = ticks(&rt)[2].rect;
        click(&mut rt, third);
        settle(&mut rt, 3);
        assert!(words(&rt, SIGNED));
        assert!(!element(&rt, INSTALL).expect("Install").focusable);
        press_return(&mut rt, false);
        settle(&mut rt, 2);
        assert!(crate::gate::take_attempted().is_empty(), "{size:?}");

        // Without any tick the block is gone and Install is free again.
        for at in 0..3 {
            let rect = ticks(&rt)[at].rect;
            click(&mut rt, rect);
            settle(&mut rt, 2);
        }
        assert!(element(&rt, signs::SIGNS).is_none());
        let install = element(&rt, INSTALL).expect("Install");
        assert!(install.focusable);
        assert_eq!(install.label.as_deref(), Some("Install"));
        assert!(check(&rt).is_none(), "nothing is signed");
    }
}
