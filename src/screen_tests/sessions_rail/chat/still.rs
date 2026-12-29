//! A quick session's list and page while the stream that tells the app of
//! changes to its computer's sessions ends and opens again, and while the link
//! to that computer is lost and found.

use super::super::super::refresh_still::{Still, assert_still};
use super::readers::{beside, every_reader};
use super::*;
use crate::rail::sessions::LIST;

/// The words that weren't drawn again yet, said when the test gives up.
#[derive(Default)]
struct NotBack(std::cell::RefCell<Vec<String>>);

impl Drop for NotBack {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("not back: {:?}", self.0.borrow());
        }
    }
}

#[test]
fn a_session_stays_as_it_is_while_its_watch_and_its_link_come_back() {
    let Chat { mut rig, a, .. } = beside(every_reader(), |_| ());
    for _ in 0..5 {
        rig.settle();
    }
    let drawn = |rt: &Runtime<App>| {
        let texts = drawn_texts(rt);
        texts.into_iter().collect::<std::collections::BTreeSet<_>>()
    };
    let before = drawn(&rig.rt);
    // While its computer can't prove the session is still the one listed, the
    // name is marked and no file is attached.
    let marked = |text: &str| text == "Attach files" || text.ends_with("\u{b7} Chat");
    let list = [LIST.to_owned()];
    let mut still = Still::of(&mut rig.rt, "the sessions", &list);
    let mut gone = Vec::new();
    let mut a_while = |rig: &mut Rig, still: &mut Still, what: &str| {
        let mut frames = 0;
        still.until(&mut rig.rt, what, |_| {
            frames += 1;
            frames > 60
        });
        let now = drawn(&rig.rt);
        let went = before.difference(&now).filter(|text| !marked(text));
        gone.extend(went.map(|text| format!("{what}: {text}")));
    };
    // The details are read again over each new route, and once more whenever
    // the session's proof went meanwhile. So is the chat's own list watched.
    a.script
        .serve_reply(Archive::ChatV2, "model-runner-02-details");
    a.script.serve_list();
    a.end_watch();
    a_while(&mut rig, &mut still, "the watch ends and opens again");
    rig.link("fa", None);
    a_while(&mut rig, &mut still, "the link is lost");
    rig.link("fa", Some(&a));
    rig.ready_again(A, &a);
    a_while(&mut rig, &mut still, "the link is back");
    // The reads that prove the session again take their own time.
    let missing = NotBack::default();
    still.until(&mut rig.rt, "every word is back", |rt| {
        let now = drawn(rt);
        *missing.0.borrow_mut() = before.difference(&now).cloned().collect();
        missing.0.borrow().is_empty()
    });
    assert_still(still.faults());
    assert_eq!(gone, [""; 0], "words that went");
}
