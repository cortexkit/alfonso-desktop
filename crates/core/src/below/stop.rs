//! Tests of `crate::wire::stop` that need a page: its words, rows or controls.

use crate::gate::Operation;
use crate::wire::stop::*;

#[test]
fn an_interrupt_press_names_the_stop_and_the_message_in_one_operation() {
    let send = crate::panes::chat_files::send_operation("session", "Look at this", &[]);
    let interrupt = interrupt_operation("run", send);
    assert_eq!(
        interrupt,
        Operation {
            kind: "session.stop+session.enqueue_user_message",
            target: "session".into(),
            choice: r#"["run","Look at this"]"#.into(),
        }
    );
    // Neither change on its own is the operation the press authorized.
    assert_ne!(interrupt, operation("session", "run"));
    assert_ne!(
        interrupt,
        crate::panes::chat_files::send_operation("session", "Look at this", &[])
    );
    let woken = crate::panes::chat_files::send_with_wake(interrupt, "agent");
    assert_eq!(
        woken.kind,
        "dnd.clear+session.stop+session.enqueue_user_message"
    );
    assert_eq!(woken.choice, r#"["agent","[\"run\",\"Look at this\"]"]"#);
    assert_eq!(
        interrupt_hold_key(&("host".into(), "session".into()), "run"),
        "interrupt:host/session/run"
    );
}
