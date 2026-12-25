//! Pictures of approving a release on a paired computer, for `crates/design-check`:
//! each state of a Catalog review on a paired computer, at three window sizes, from
//! the same stand-ins and recordings the window tests use. Run by hand, on a
//! computer with a graphics device:
//!
//! `APPROVAL_PICTURES_OUT=<folder> cargo test --bin alfonso-desktop -- \
//!  --ignored approving::remote_pictures`
//!
//! It writes `<folder>/catalog-review/<state>-<width>.png` and `.json`, the dialog
//! cropped with six points round it, and the boxes `design-check` compares, under
//! their box names: `dialog`, `title`, `name`, `foot`, `close`, `primary`, `row-N`
//! with its `-name`, `-line`, `-status` and `-review`, `note`, `lead`, `banner`,
//! `flow`, `release`, `caption-N`, and `point` with its `-label`, `-aside` and
//! `-act`.

use alfonso_core::panes::catalog::approval;
use alfonso_core::panes::catalog::review::words;
use rune::ElementInfo;
use serde_json::json;

use super::remote::{Fleet, OFFICE, WORKSHOP, computer_rows, needs_approval, review_on};
use super::*;
use crate::panes::catalog::review::results::{review_key, row_key};
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL};

/// A third paired computer that never connects.
const LAPTOP: (&str, &str, &str) = (
    "test-device-laptop",
    "1a1a1a1a00000000000000000000000c",
    "Laptop",
);

/// The second flow the recorded Install of the persona brings.
const REMINDER: &str = "@example/flow-remind-at";

/// The three window sizes drawn.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// Room left round the dialog in its picture, in points.
const MARGIN: f32 = 6.;

/// The recorded list in which neither the persona nor the flow needs
/// approval, every release ready, with the second flow beside them.
fn all_ready() -> Value {
    let mut list = transition(NEITHER);
    for row in rows(&mut list).iter_mut() {
        row["here"] = json!("active");
    }
    let mut reminder = rows(&mut list)
        .iter()
        .find(|row| row["name"] == FLOW)
        .unwrap()
        .clone();
    reminder["name"] = json!(REMINDER);
    rows(&mut list).push(reminder);
    list
}

/// What a computer that still has to approve the flow lists: the persona
/// and the second flow ready, the flow marked.
fn flow_marked() -> Value {
    let mut list = all_ready();
    let flow = row_of(&mut list, FLOW);
    flow["approval_here"] = json!("needed");
    flow["required_by"] = json!([PERSONA, SECOND]);
    list
}

/// What Workshop lists once it approved the flow: the flow waits for
/// Automations.
fn flow_waiting() -> Value {
    let mut list = all_ready();
    let flow = row_of(&mut list, FLOW);
    flow["here"] = json!("waiting");
    flow["waiting_for"] = json!(["automations"]);
    list
}

/// Catalog with the persona installed as recorded, Office and Workshop
/// paired and still to approve the flow, Laptop paired and offline: the
/// Install's result.
fn persona_result(size: (f32, f32), fleet: &Fleet) -> (Runtime<App>, Here) {
    let here = Here::new(list(Vec::new()));
    let mut rt = window(size, &here, vec![public(PERSONA, "persona", "1.0.0")]);
    pick(&mut rt, PERSONA, Pick::Package(PERSONA.into()));
    let action = format!("catalog-{}-action", pane_of(&rt, Component::Package));
    until(&mut rt, "Install", |rt| {
        super::super::control(rt, &action).is_some_and(|e| !e.disabled)
    });
    press(&mut rt, &action);
    until(&mut rt, "Install ready", |rt| approve(rt) == Some(true));
    here.queue_then(
        Op::CatalogReviewApply,
        super::super::recorded(scenes::CTO, "apply"),
        all_ready(),
    );
    press(&mut rt, INSTALL);
    until(&mut rt, "the Install's result", |rt| {
        computer_rows(rt)
            .first()
            .is_some_and(|row| row.ends_with(": Ready to use"))
    });
    fleet.list(OFFICE.0, flow_marked());
    fleet.list(WORKSHOP.0, flow_marked());
    let paired = fleet.clone();
    rt.update(move |s, _| paired.pair_all(s, &[OFFICE, WORKSHOP, LAPTOP]));
    settle(&mut rt, 3);
    let connected = fleet.clone();
    rt.update(move |s, _| connected.connect(s, &[OFFICE.0, WORKSHOP.0], &[]));
    until(&mut rt, "every computer's row", |rt| {
        computer_rows(rt).len() == 4 && super::remote::review_ready(rt, 2)
    });
    (rt, here)
}

/// Workshop's review of approving the persona's flow, ready to approve.
fn persona_review(size: (f32, f32), fleet: &Fleet) -> Runtime<App> {
    let (mut rt, _) = persona_result(size, fleet);
    fleet.queue(
        WORKSHOP.0,
        Op::CatalogReviewPrepare,
        answer("phone-prepare"),
    );
    review_on(&mut rt, 2, "Workshop");
    rt
}

/// The window at `size` drawing `state`.
fn draw(state: &str, size: (f32, f32)) -> Runtime<App> {
    let fleet = Fleet::default();
    match state {
        "computers" => persona_result(size, &fleet).0,
        "review" => persona_review(size, &fleet),
        "standalone" => {
            let here = Here::new(list(Vec::new()));
            let mut rt = window(size, &here, vec![public(SKILL, "skill", "1.0.0")]);
            super::remote::install_with(&mut rt, &here, &fleet, needs_approval(), needs_approval());
            fleet.queue(
                WORKSHOP.0,
                Op::CatalogReviewPrepare,
                answer("remote-desktop-prepare"),
            );
            review_on(&mut rt, 2, "Workshop");
            rt
        }
        "changed" => {
            // Workshop's list, read again, no longer offers the version
            // reviewed.
            let mut rt = persona_review(size, &fleet);
            fleet.list(WORKSHOP.0, all_ready());
            rt.update(|s, _| {
                Shown::apply(&mut s.data.cloud_catalog, |held| {
                    held.reviews.forget_computer(WORKSHOP.0);
                    true
                })
            });
            until(&mut rt, "the review out of date", |rt| {
                shows(rt, words::APPROVAL_CHANGED)
            });
            rt
        }
        "unknown" => {
            let mut rt = persona_review(size, &fleet);
            fleet.queue(WORKSHOP.0, Op::CatalogReviewApply, lost());
            press(&mut rt, INSTALL);
            until(&mut rt, "Check status", check_status_shown);
            rt
        }
        "saved" => {
            let mut rt = persona_review(size, &fleet);
            fleet.queue(WORKSHOP.0, Op::CatalogReviewApply, answer("phone-apply"));
            fleet.list(WORKSHOP.0, flow_waiting());
            press(&mut rt, INSTALL);
            until(&mut rt, "Workshop waiting for Automations", |rt| {
                shows(rt, "Waiting for Automations.")
            });
            rt
        }
        other => panic!("no state {other}"),
    }
}

/// The first element not leaving that `is` picks, in the window's order:
/// the open dialog's before any it covers.
fn find(elements: &[ElementInfo], is: impl Fn(&ElementInfo) -> bool) -> Option<&ElementInfo> {
    elements.iter().find(|e| !e.exiting && is(e))
}

/// The box of the words `e` draws: where its text starts, inside its
/// padding, and the size Rune laid the text out at.
fn words_box(e: &ElementInfo) -> [f32; 4] {
    let [w, h] = e.text_size.unwrap_or([e.rect[2], e.rect[3]]);
    [e.rect[0] + e.inset[0], e.rect[1] + e.inset[1], w, h]
}

/// Whether `inner` lies within `outer`.
fn inside([x, y, w, h]: [f32; 4], [ox, oy, ow, oh]: [f32; 4]) -> bool {
    x >= ox - 0.5 && y >= oy - 0.5 && x + w <= ox + ow + 0.5 && y + h <= oy + oh + 0.5
}

/// The boxes of the dialog on top, by their names, measured from the picture's
/// corner at `origin`.
fn boxes(rt: &Runtime<App>, origin: [f32; 2]) -> Vec<Value> {
    // Only the open dialog's elements: a result it covers stands in the
    // same place, under it.
    let level = format!(
        "dialog-level-{}/",
        rt.state.windows.first().covered_dialogs.len()
    );
    let elements: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.contains(&level))
        .collect();
    let mut out = Vec::new();
    let mut add = |id: String, rect: [f32; 4], text: bool| {
        let [x, y, w, h] = rect;
        out.push(
            json!({"id": id, "x": x - origin[0], "y": y - origin[1], "w": w, "h": h, "text": text}),
        );
    };
    let key = |key: &str| find(&elements, |e| e.key.as_deref() == Some(key));
    let text = |words: &str| find(&elements, |e| e.text.as_deref() == Some(words));
    let dialog = key(crate::dialog::SURFACE).expect("a dialog");
    let within = |e: &ElementInfo| inside(e.rect, dialog.rect);
    add("dialog".into(), dialog.rect, false);
    let opened = opened(rt).expect("a review");
    let (view, _, _) = crate::panes::catalog::review::shown(&rt.state, opened);
    if let Some(title) = text(&view.heading) {
        add("title".into(), words_box(title), true);
    }
    if let Some(name) = text(&view.package) {
        add("name".into(), words_box(name), true);
    }
    for (id, at) in [
        ("foot", "dialog-foot"),
        ("close", CANCEL),
        ("primary", INSTALL),
    ] {
        if let Some(e) = key(at) {
            add(id.into(), e.rect, false);
        }
    }
    for at in 0.. {
        let Some(row) = key(&row_key(at)).filter(|row| within(row)) else {
            break;
        };
        add(format!("row-{at}"), row.rect, false);
        // The row says "Office: Needs approval": its name, then its status.
        let said = row.label.clone().unwrap_or_default();
        let (name, status) = said.split_once(": ").unwrap_or((&said, ""));
        let texts: Vec<&ElementInfo> = elements
            .iter()
            .filter(|e| !e.exiting && e.text.is_some() && inside(e.rect, row.rect))
            .collect();
        let named = |words: &str| {
            texts
                .iter()
                .copied()
                .find(|e| e.text.as_deref() == Some(words))
        };
        let review = crate::panes::catalog::review::results::REVIEW;
        let line = texts.iter().copied().find(|e| {
            !matches!(e.text.as_deref(), Some(words) if words == name || words == status || words == review)
        });
        for (part, e) in [
            ("name", named(name)),
            ("line", line),
            ("status", named(status)),
        ] {
            if let Some(e) = e {
                add(format!("row-{at}-{part}"), words_box(e), true);
            }
        }
        if let Some(review) = key(&review_key(at)) {
            add(format!("row-{at}-review"), review.rect, false);
        }
    }
    let notes = [
        approval::EACH_COMPUTER.to_owned(),
        approval::covers_flow("1.0.0", "Workshop"),
        approval::covers_listed("Workshop", false),
    ];
    if let Some(note) = notes.iter().find_map(|words| text(words)) {
        add("note".into(), words_box(note), true);
    }
    let lead = view.saved.clone().or_else(|| {
        let shown = opened.dialog.reviewed()?;
        let summary = &shown.review().subject.summary;
        Some(if text(summary).is_some() {
            summary.clone()
        } else {
            approval::ALREADY_SELECTED.into()
        })
    });
    if let Some(lead) = lead.and_then(|lead| text(&lead)) {
        add("lead".into(), words_box(lead), true);
    }
    if let Some(banner) = find(&elements, |e| {
        within(e)
            && e.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Not published by CortexKit"))
    }) {
        add("banner".into(), banner.rect, false);
    }
    for (id, prefix) in [
        ("flow", "catalog-review-flow-"),
        ("release", "catalog-review-release-"),
    ] {
        if let Some(e) = find(&elements, |e| {
            within(e) && e.key.as_deref().is_some_and(|key| key.starts_with(prefix))
        }) {
            add(id.into(), e.rect, false);
        }
    }
    let captions = [
        results_caption(),
        approval::no_approval_needed("Workshop").to_uppercase(),
        approval::needs_approval("Workshop").to_uppercase(),
    ];
    let mut at = 0;
    for caption in captions {
        if let Some(e) = text(&caption).filter(|e| within(e)) {
            add(format!("caption-{at}"), words_box(e), true);
            at += 1;
        }
    }
    if let Some(point) = key("catalog-review-point") {
        add("point".into(), point.rect, false);
        if let Some(said) = &view.point {
            if let Some(e) = text(&said.label) {
                add("point-label".into(), words_box(e), true);
            }
            if let Some(e) = said.aside.as_deref().and_then(text) {
                add("point-aside".into(), words_box(e), true);
            }
        }
        if let Some(act) = key(ACT) {
            add("point-act".into(), act.rect, false);
        }
    }
    out
}

/// The computers' caption as drawn.
fn results_caption() -> String {
    crate::panes::catalog::review::results::COMPUTERS.to_uppercase()
}

/// Draws each state at each size and writes its picture and frame under
/// `$APPROVAL_PICTURES_OUT/catalog-review`.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_approval_state_for_design_check() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("APPROVAL_PICTURES_OUT").expect("APPROVAL_PICTURES_OUT names a folder"),
    )
    .join("catalog-review");
    std::fs::create_dir_all(&dir).unwrap();
    for size in SIZES {
        let mut pictures = crate::screen_tests::gpu::Pictures::sized(size.0 as u32, size.1 as u32);
        for state in [
            "computers",
            "review",
            "standalone",
            "changed",
            "unknown",
            "saved",
        ] {
            let mut rt = draw(state, size);
            settle(&mut rt, 10);
            let rgba = pictures.capture(&mut rt);
            let dialog = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(crate::dialog::SURFACE))
                .expect("a dialog");
            let [x, y, w, h] = dialog.rect;
            let left = (x - MARGIN).floor().max(0.);
            let top = (y - MARGIN).floor().max(0.);
            let right = (x + w + MARGIN).ceil().min(size.0);
            let bottom = (y + h + MARGIN).ceil().min(size.1);
            let room = [(right - left) as usize, (bottom - top) as usize];
            let mut cropped = Vec::with_capacity(room[0] * room[1] * 4);
            for row in top as usize..bottom as usize {
                let start = (row * size.0 as usize + left as usize) * 4;
                cropped.extend_from_slice(&rgba[start..start + room[0] * 4]);
            }
            let name = format!("{state}-{}", size.0 as u32);
            rune::render::write_png(
                &dir.join(format!("{name}.png")),
                room[0] as u32,
                room[1] as u32,
                &cropped,
            )
            .unwrap();
            let frame = json!({
                "board": "catalog-review",
                "state": name,
                "width": room[0],
                "height": room[1],
                "scale": 1,
                "boxes": boxes(&rt, [left, top]),
            });
            std::fs::write(
                dir.join(format!("{name}.json")),
                serde_json::to_vec_pretty(&frame).unwrap(),
            )
            .unwrap();
        }
    }
}
