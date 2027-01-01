//! Pictures of the field and the shared question and completion pages. The
//! short sample does not form a usable code, and none of these scenes sends.

use alfonso_core::appearance::Theme;
use alfonso_core::computer_labels::{Known, Names};
use alfonso_core::panes::computers::add_computer::{Attempt, Now, Zeroizing};
use alfonso_core::wire::computer_add::{Adds, Refusal, RefusalKind, Reply, Row, Step};
use serde_json::json;

use super::{Dialog, Opened, code::Code};
use crate::panes::computers::{Storyboard, storyboard};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("add-computer-code", |s| {
        show(s, Attempt::default(), "1837 426")
    }),
    ("add-computer-same", |s| question(s, false, false)),
    ("add-computer-namesakes", namesakes),
    ("add-computer-same-dark", |s| {
        question(s, false, false);
        s.pick_theme(Theme::Dark);
    }),
    ("add-computer-other", |s| question(s, true, false)),
    ("add-computer-other-dark", |s| {
        question(s, true, false);
        s.pick_theme(Theme::Dark);
    }),
    ("add-computer-other-ready", |s| question(s, true, true)),
    ("add-computer-other-ready-dark", |s| {
        question(s, true, true);
        s.pick_theme(Theme::Dark);
    }),
    ("add-computer-long-words", long_words),
    ("add-computer-adding", |s| progress(s, false, false)),
    ("add-computer-done", |s| progress(s, true, false)),
    ("add-computer-offline", |s| progress(s, true, true)),
    ("add-computer-wrong-code", wrong),
    ("add-computer-list", |s| list(s, false)),
    ("add-computer-list-narrow", |s| list(s, false)),
    ("add-computer-news", |s| list(s, true)),
];

pub(crate) fn sample_row(wall: i64, other: bool) -> Row {
    let network = if other { "other" } else { "same" };
    serde_json::from_value(json!({
        "request": "01J00000000000000000000002", "name": "Test Mac", "step": "asking",
        "fingerprint": "44444444444444444444444444444444", "platform": "macos",
        "approved_by": {"name": "Test Studio", "this_computer": true},
        "ends_at_ms": wall + 600_000, "network": {"kind": network, "city": "Pine Lake", "country": "CA"},
        "computers": [
            {"fingerprint": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "name": "Test Workshop", "connected": true},
            {"fingerprint": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "name": "Test Loft", "connected": false}
        ]
    })).expect("an invented addition row")
}

pub(super) fn show(s: &mut App, attempt: Attempt, typed: &str) {
    storyboard(s, Storyboard::Rest);
    let id = s.data.computer_add.still(
        attempt,
        Adds {
            offered: true,
            adds: Vec::new(),
        },
    );
    let mut code = Code::default();
    code.paste(typed);
    s.place_dialog(
        s.windows.first_id(),
        Dialog::AddComputer(Box::new(Opened { id, code })),
    );
}

pub(super) fn question(s: &mut App, other: bool, armed: bool) {
    let now = Now {
        wall: s.model.now,
        steady: 0,
    };
    let mut attempt = Attempt::from_asking(sample_row(now.wall, other), now);
    if armed {
        let key = attempt.key(attempt.page().main.expect("an addition question"));
        attempt.press(
            Now {
                steady: 1000,
                ..now
            },
            key,
        );
    }
    show(s, attempt, "");
}

fn long_words(s: &mut App) {
    let now = Now {
        wall: s.model.now,
        steady: 0,
    };
    let mut row = sample_row(now.wall, true);
    row.name = "TestStudioWithARidiculouslyLongComputerNameForOurSharedWorkshop".into();
    row.network.as_mut().expect("another network").city =
        Some("TestVillageWithAnUnusuallyLongNameOnTheOtherSideOfTheMountains".into());
    for (number, computer) in row.computers.iter_mut().enumerate() {
        computer.name = format!("TestComputerNumber{number}WithAnUnbrokenNameLongerThanTheRow");
    }
    show(s, Attempt::from_asking(row, now), "");
}

fn namesakes(s: &mut App) {
    let now = Now {
        wall: s.model.now,
        steady: 0,
    };
    let mut row = sample_row(now.wall, false);
    for one in &mut row.computers {
        one.name = "Studio".into();
    }
    let names = Names::new(
        None,
        row.computers.iter().map(|one| Known {
            id: &one.fingerprint,
            name: Some(&one.name),
            live: true,
        }),
    );
    show(s, Attempt::named(names).with_question(row, now), "");
}

fn progress(s: &mut App, finished: bool, offline: bool) {
    let now = Now {
        wall: s.model.now,
        steady: 0,
    };
    let mut row = sample_row(now.wall, false);
    let mut attempt = Attempt::from_asking(row.clone(), now);
    let yes = attempt.key(attempt.page().main.expect("an addition question"));
    attempt.press(
        Now {
            steady: 1000,
            ..now
        },
        yes,
    );
    row.step = Step::Deciding;
    attempt.confirmed(
        Now {
            steady: 2000,
            ..now
        },
        Ok(Reply::Row(Box::new(row.clone()))),
    );
    if finished {
        row.step = Step::Added;
        row.waiting_there = !offline;
        row.can_take_back = !offline;
        row.computers[0].link = Some("connected".into());
        row.computers[1].link = Some("waiting".into());
        if offline {
            row.computers[1].link = Some("connected".into());
        }
        attempt.observe(
            Now {
                steady: 3000,
                ..now
            },
            &Adds {
                offered: true,
                adds: vec![row],
            },
            false,
        );
    }
    show(s, attempt, "");
}

fn wrong(s: &mut App) {
    let now = Now {
        wall: s.model.now,
        steady: 0,
    };
    let mut attempt = Attempt::default();
    attempt.submit(now, Zeroizing::new("0000 0000 0000".into()));
    let guess = Refusal {
        kind: RefusalKind::Add,
        reason: Some("wrong_code".into()),
        ..Refusal::unanswered()
    };
    attempt.opened(
        Now {
            steady: 2000,
            ..now
        },
        Err(guess),
    );
    show(s, attempt, "");
}

fn list(s: &mut App, news: bool) {
    storyboard(s, Storyboard::Rest);
    let mut waiting = sample_row(s.model.now, false);
    waiting.step = Step::Added;
    waiting.waiting_there = true;
    waiting.can_take_back = true;
    if news && let Some(by) = waiting.approved_by.as_mut() {
        by.this_computer = false;
        by.name = "Test Phone".into();
    }
    let mut failed = sample_row(s.model.now, false);
    failed.request = "01J00000000000000000000003".into();
    failed.fingerprint = Some("55555555555555555555555555555555".into());
    failed.name = "A Very Long Name for the Test Computer from the Workshop".into();
    failed.step = Step::Failed;
    failed.reason = Some("ended".into());
    let mut adding = sample_row(s.model.now, false);
    adding.request = "01J00000000000000000000004".into();
    adding.fingerprint = Some("66666666666666666666666666666666".into());
    adding.name = "Test Mini".into();
    adding.step = Step::Approving;
    s.data.computer_add.picture_adds(Adds {
        offered: true,
        adds: vec![waiting, adding, failed],
    });
}
