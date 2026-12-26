//! The fleet-wide reads and watches, run again under each page of a busy
//! fleet, over the queue the app takes its daemon's answers from.

use rune::Tx;

use super::super::arrivals::inputs::{agent_case, case_about, live_page, queue};
use super::{Still, differs, look, on_each, settle};
use crate::state::App;
use crate::{approvals_panel, module_health, notices_panel};

/// The pages about no one Fonso, and Settings.
const PAGES: &[&str] = &[
    "Fleet",
    "Rooms",
    "Usage",
    "Flows",
    "Computers",
    "Artifacts",
    "Analytics",
    "Settings",
    "Asks",
];

/// What was read once before the page came to rest.
const FIRST: &[&str] = &[
    "link answer",
    "approval card",
    "quota read",
    "module health read",
    "ask opens",
    "notice",
    "room list read",
    "account computers read",
    "computer inventory read",
    "permission inventory read",
    "fleet identity read",
    "genome read",
    "Magic Context meta",
];

/// The same sources again: the same answer, an answer that failed, a watch
/// that ended, a link that was gone for a moment. The status bar says how the
/// link and the modules are, so a change of either is news there.
const AGAIN: &[(&str, &[&str])] = &[
    ("same link answer", &[]),
    ("link try started", &[]),
    ("same approval card", &[]),
    ("approval read refused", &[]),
    ("same approval refusal", &[]),
    ("approval read recovered", &[]),
    ("same quota read", &[]),
    // Usage says under its figures that they are the last ones it got.
    ("quota read refused", &["quota-scroll-1"]),
    ("quota read recovered", &[]),
    ("same module health read", &[]),
    ("health read refused", &["status"]),
    ("module health read", &[]),
    ("same asks list", &[]),
    ("same notices list", &[]),
    ("same room list", &[]),
    ("same account computers read", &[]),
    ("computer inventory watch ended", &[]),
    ("same computer inventory read", &[]),
    ("same permission inventory read", &[]),
    ("same fleet identity read", &[]),
    ("same genome read", &[]),
    ("artifact watch ended", &[]),
    ("transport dropped", &["status"]),
    ("transport restored", &["status"]),
    ("link answer", &["status"]),
    ("same permission inventory read", &["status"]),
];

type Open = fn(&mut App, &mut Tx);

/// The panels that open over a page, and the page about the modules, which
/// opens from the status bar.
const PANELS: &[(&str, Open)] = &[
    ("Approvals", |s, tx| approvals_panel::toggle(s, true, tx)),
    ("Notices", notices_panel::toggle),
    ("The modules' page", module_health::open),
];

#[test]
fn fleet_reads_run_again_leave_every_page_standing() {
    let panels = PANELS.iter().map(|(name, _)| *name);
    on_each(PAGES.iter().copied().chain(panels), |name| {
        let panel = PANELS.iter().find(|(one, _)| *one == name);
        let page = PAGES.iter().find(|one| **one == name).unwrap_or(&"Fleet");
        let (mut rt, _link) = live_page(page);
        if rt.state.data.rooms.rows.is_empty() {
            rt.update(|s, _| crate::room_readings(s));
        }
        // One Fonso throughout: a new name puts another at the rail's top.
        let agent = agent_case(&rt);
        let run = |rt: &mut _, case: &str| {
            let change = case_about(rt, case, &agent);
            queue(rt, change);
        };
        for case in FIRST {
            run(&mut rt, case);
        }
        let mut still = match panel {
            Some(&(_, open)) => {
                settle(&mut rt, 4);
                let before = look(&rt);
                rt.update(open);
                settle(&mut rt, 4);
                let opened = differs(&before, &look(&rt), &[]);
                assert!(
                    opened.is_some(),
                    "{name} opens: {} approvals, panel {}",
                    approvals_panel::ordered(&rt.state).len(),
                    rt.state.windows.first().approvals_panel.is_some()
                );
                Still::as_it_is(&mut rt, name)
            }
            None => Still::at_rest(&mut rt, page),
        };
        for (case, news) in AGAIN {
            still.through(&mut rt, case, news, |rt| run(rt, case));
        }
        still.found()
    });
}
