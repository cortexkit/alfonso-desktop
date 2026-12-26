use alfonso_core::{
    magic_context::{
        CHOOSE_CATEGORY, KEEP_WITHOUT_CATEGORY, category_words,
        place::{Action, NOTICED, pending_observations},
    },
    wire::{
        commands::{AppPreviewRequest, Commands},
        memories::Observation,
    },
};
use rune::{El, GrowthSpec, ScrollSpec, col, el, row};

use crate::{
    shown::Shown,
    state::{App, magic_context::Slot},
    ui::action::{self, Size, Weight},
};

use super::{bind_command, memories, selector};
use crate::state::InWindow;
use crate::ui::scale::{
    BODY, CONTROL_CHIP, META, RADIUS_CHIP, S2, S4, S8, S10, S12, S16, S24, TEXT, TITLE,
};

pub(super) const LIST: &str = "mc-observations";
/// A first guess at one noticed memory's height before the list measures
/// it; three of them are as tall as the list stands before it scrolls.
const ROW: f32 = 100.;
/// The room between the column's sides and the noticed memories.
const SIDE: f32 = 20.;
/// The narrowest list of noticed memories that keeps a memory's category
/// picker on one line with its Dismiss and Keep; a narrower one puts the
/// buttons on a line of their own under the picker.
const ONE_LINE_FROM: f32 = 285.;

fn category_key(id: u64) -> String {
    format!("mc-keep-in-{id}")
}

fn action_key(action: Action, id: u64) -> String {
    format!("mc-observation-{}-{id}", action.words())
}

/// The order a noticed memory's actions stand in, and take the keyboard
/// in: Dismiss, then Keep at the end.
fn actions() -> impl Iterator<Item = Action> {
    Action::OBSERVATION.into_iter().rev()
}

fn request(s: &InWindow, observation: &Observation, action: Action) -> Option<AppPreviewRequest> {
    match action {
        Action::Keep => Commands::observation_promote(
            observation.id,
            s.magic().view.keep_category(observation)?,
        )
        .ok(),
        Action::Dismiss => Commands::observation_dismiss(observation.id).ok(),
        _ => None,
    }
}

/// Keep needs a category. Dismiss does not, so it remains available while
/// the person is choosing one.
fn decide(s: &InWindow, observation: &Observation, action: Action, picked: bool) -> El {
    let id = observation.id;
    let key = action_key(action, id);
    let words = action.words();
    let weight = if action == Action::Keep {
        Weight::Primary
    } else {
        Weight::Plain
    };
    let unavailable = (action == Action::Keep && !picked).then_some(KEEP_WITHOUT_CATEGORY);
    bind_command(
        s,
        Slot::Observation(id),
        &key,
        words,
        request(s, observation, action),
        unavailable,
        |ready, words| {
            action::pointer_focus(&s.palette, words, weight, Size::Form, None, ready)
                .key(key.clone())
                .min_w(0.)
                .shrink()
        },
    )
}

/// The noticed memory `at`: its words, where it came from, and the
/// category to keep it in beside Dismiss and Keep. Where the list is
/// `narrow` the picker takes a line of its own over the buttons.
fn card(s: &InWindow, at: usize, narrow: bool) -> El {
    let held = s.magic();
    let Some(observation) = held
        .held
        .observations
        .as_deref()
        .and_then(|rows| rows.get(at))
    else {
        return el();
    };
    let p = &s.palette;
    let picked = held.view.keep_category(observation);
    let category = picked
        .map(category_words)
        .unwrap_or_else(|| CHOOSE_CATEGORY.into());
    let id = observation.id;
    let age = memories::date(s, Some(observation.created_at));
    let from = s
        .model
        .agents
        .iter()
        .find(|agent| {
            s.data
                .chat_of(&agent.id)
                .is_some_and(|(_, session)| session == observation.session)
        })
        .map_or_else(
            || format!("From a chat · {age}"),
            |agent| format!("From {}’s chat · {age}", agent.name),
        );
    let picker =
        memories::regular_field(selector(s, &category_key(id), &category, "Category")).min_w(0.);
    let buttons = row()
        .gap(S10)
        .items_start()
        .children(actions().map(|action| decide(s, observation, action, picked.is_some())));
    let choose = if narrow {
        col()
            .w_full()
            .min_w(0.)
            .gap(S12 + S2)
            .child(picker.w_full())
            .child(row().w_full().min_w(0.).justify_end().child(buttons))
    } else {
        row()
            .w_full()
            .min_w(0.)
            .gap(S16 + S2)
            .items_start()
            .child(picker.w(0.).grow(1.))
            .child(buttons)
    };
    // The list keys each row by its slot, so the memory's own key goes on
    // the box inside it.
    col()
        .w_full()
        .min_w(0.)
        .pt(if at == 0 { 0. } else { S16 })
        .pb(S8)
        .child(
            col()
                .key(format!("mc-noticed-{id}"))
                .w_full()
                .min_w(0.)
                .child(
                    rune::text(observation.content.clone())
                        .font(BODY)
                        .color(p.ink)
                        .wrap()
                        .wrap_anywhere()
                        .min_w(0.),
                )
                .child(
                    memories::styled(from, META, p.ink_3)
                        .min_w(0.)
                        .truncate()
                        .mt(S4),
                )
                .child(choose.mt(S8)),
        )
}

/// How many noticed memories wait for review, on a chip at the end of the
/// review's title; a dash while the count isn't known.
fn waiting(s: &App, count: Option<u64>) -> El {
    let p = &s.palette;
    row()
        .h(CONTROL_CHIP)
        .px(S8)
        .items_center()
        .radius(RADIUS_CHIP)
        .fill(p.picked_wash)
        .child(memories::styled(
            count.map_or_else(|| "—".to_owned(), |count| count.to_string()),
            TEXT,
            p.link_ink,
        ))
}

/// The memories about the person: the memories Magic Context noticed and
/// waits to have reviewed, above the list of those kept.
pub(super) fn draw(s: &InWindow) -> El {
    let window = s.id();
    let p = &s.palette;
    let held = &s.data.magic_context;
    let mut review = col()
        .w_full()
        .min_w(0.)
        .px(SIDE)
        .pt(S24)
        .pb(S8)
        .gap(S12)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .items_center()
                .child(
                    memories::styled(NOTICED, TITLE, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(el().grow(1.))
                .child(waiting(s, pending_observations(held.you.as_ref()))),
        );
    if let Some(rows) = &held.observations {
        if rows.is_empty() {
            review = review.child(memories::styled("Nothing to review", TEXT, p.ink_3));
        } else {
            // Whether the picker and the buttons share a line follows the
            // list's laid-out width; its rows are built again only when
            // that changes.
            let narrow =
                rune::memo::layout_with(LIST, |rect| rect[2] < ONE_LINE_FROM).unwrap_or(false);
            review = review.child(
                col()
                    .key(LIST)
                    .w_full()
                    .min_w(0.)
                    .mt(S2)
                    .max_h(ROW * 3.)
                    .scroll(ScrollSpec::default())
                    .child(
                        col()
                            .w_full()
                            .growth(GrowthSpec::default())
                            .virtual_rows(
                                rows.len(),
                                ROW,
                                move |s: &App, at| {
                                    format!(
                                        "slot-mc-noticed-{}",
                                        s.data
                                            .magic_context
                                            .observations
                                            .as_ref()
                                            .and_then(|rows| rows.get(at))
                                            .map_or(0, |row| row.id)
                                    )
                                    .into()
                                },
                                // Rune builds the rows in sight later, handing each the app.
                                move |s: &App, at| card(&InWindow::new(s, window), at, narrow),
                            )
                            .virtual_rows_version((
                                Shown::version(&s.data.magic_context),
                                Shown::version(&s.window().magic),
                                s.model.now,
                                narrow,
                            ))
                            .virtual_overscan(0., 0.)
                            .on_visible_rows(move |s: &mut App, range| {
                                if let Some(state) = s.windows.live_mut(window)
                                    && state.magic.observation_sight != range
                                {
                                    Shown::quiet(&mut state.magic).observation_sight = range;
                                    s.wake_for_poll();
                                }
                                false
                            }),
                    ),
            );
        }
    }
    let review = review.child(el().w_full().h(1.).fill(p.rule));
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .child(review)
        .child(memories::list(s, false))
}

pub(super) fn controls(s: &InWindow, controls: &mut Vec<(String, Option<&'static str>)>) {
    let held = &s.data.magic_context;
    let Some(rows) = &held.observations else {
        return;
    };
    for row in rows {
        controls.push((category_key(row.id), Some(LIST)));
        for action in actions() {
            if let Some(params) = request(s, row, action)
                && memories::ready(s, Slot::Observation(row.id), &params)
            {
                controls.push((action_key(action, row.id), Some(LIST)));
            }
        }
    }
}
