//! What uses an updated package, under the review: each Fonso with its
//! avatar and name, in order, in columns.

use super::*;

use crate::creatures::POINT_SIZES;
use crate::screen_tests::window_at_scale;

const CARD: &str = "catalog-review-used-by";

/// The review of an update that `users` use, over a window `size`.
fn used_by(size: (f32, f32), scale: f32, users: impl FnOnce(&App) -> Vec<Value>) -> Runtime<App> {
    let mut rt = window_at_scale(size, scale);
    rt.update(move |s, _| {
        let users = users(s);
        scenes::reading_edited(s, scenes::IN_USE, "app-prepare-two-users", |body| {
            let update = &mut body["result"]["update"];
            update["used_by_total"] = json!(users.len());
            update["used_by"] = users.into();
        });
    });
    settle(&mut rt, 3);
    crate::panes::catalog::tests::press(&mut rt, "catalog-update-details");
    settle(&mut rt, 3);
    rt.update(|_, tx| tx.scroll_page("dialog-content", 100_000));
    settle(&mut rt, 3);
    rt
}

fn user(kind: &str, id: &str) -> Value {
    json!({
        "detach": "auto",
        "owner": "basal",
        "package": "@example/flow-board-tidy",
        "user": {"kind": kind, "id": id},
    })
}

/// Each user the card names, with its box, in the order it reads.
fn cells(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "listitem" && e.path.contains(CARD))
        .map(|e| (e.label.map(|l| l.to_string()).unwrap_or_default(), e.rect))
        .collect()
}

#[test]
fn an_update_shows_who_uses_it_by_name_in_even_columns() {
    assert!(POINT_SIZES.contains(&(crate::ui::scale::USED_BY_AVATAR as u8)));
    for (size, columns) in [((1280., 800.), 4), ((980., 640.), 3)] {
        let rt = used_by(size, 1., |s| {
            let mut users: Vec<Value> = s
                .model
                .agents
                .iter()
                .map(|agent| user("agent", &agent.id))
                .collect();
            users.reverse();
            users
        });
        let mut names: Vec<String> = rt
            .state
            .model
            .agents
            .iter()
            .map(|a| a.name.clone())
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        let cells = cells(&rt);
        assert_eq!(
            cells
                .iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>(),
            names
        );
        for (at, (name, [x, _, w, _])) in cells.iter().enumerate() {
            let [first, _, width, _] = cells[at % columns].1;
            assert!(
                (x - first).abs() < 0.5 && (w - width).abs() < 0.5,
                "{name} stands outside its column at {size:?}"
            );
        }
        let heading = alfonso_core::panes::catalog::review::present::USED_BY;
        let heading = format!("{heading} {} Fonsos", names.len()).to_uppercase();
        assert!(
            rt.elements().iter().any(|e| e
                .text
                .as_deref()
                .is_some_and(|t| t.to_uppercase() == heading)),
            "no heading counts the Fonsos"
        );
    }
}
