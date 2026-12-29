//! The review of a whole budget list in Budgets' review dialog: this
//! computer's copy of the shared list made with the person's change, a
//! change to the copy it already keeps, or the switch back to the shared
//! list. A copy or a switch back alone in the draft takes the dialog's own
//! words and controls; any other draft shows each list as one part of the
//! longer review. Only that review's Apply, or its own word for Apply,
//! saves, for the plan the dialog was drawn with.
//!
//! When the shared list changed after the review was shown, the settings
//! set the review aside and the dialog says what changed instead. Its one
//! way on is Review again, which asks for a new review and approves
//! nothing.

use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::panes::settings::review::PlanId;
use alfonso_core::panes::settings::words as settings_words;
use alfonso_core::panes::spending::Named;
use alfonso_core::panes::spending::named_maps::{Category, Kind};
use alfonso_core::panes::spending::review as review_words;
use alfonso_core::panes::spending::review::named::words::{self, Labels, Note, Said, Table};
use alfonso_core::panes::spending::review::named::{self as list, Comparison, page};
use rune::{El, GrowthSpec, col, el, row};

use super::super::{Foot, Frame, Ground, Head, Weight, foot_action, form_button};
use super::{APPLY, BACK, saving, words_in};
use crate::icons;
use crate::palette::Palette;
use crate::panes::analytics::{budget_edit, budget_named, budgets};
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, BUDGETS_DIALOG, HEADING, RADIUS_CARD, S2, S4, S8, S10, S12, S16, TEXT, TITLE,
};

/// A review this dialog opened with more to say than the draft holds.
pub struct Form {
    pub(crate) plan: PlanId,
    pub(crate) pane: u64,
    /// The list this dialog's own control switched back to the shared one.
    /// The switch goes again when the dialog closes before it is applied.
    pub(crate) restore: Option<Category>,
    /// What the shared list changed since the stale review this one
    /// replaced, which the copy's words name.
    pub(crate) since: Option<(Category, Comparison)>,
}

/// The stale review's control that asks for a new review.
pub(crate) const AGAIN: &str = "budget-review-again";

/// From this many lines on, a comparison builds only the lines near sight.
const VIRTUAL_AT: usize = 16;
/// About how tall one line of a comparison is before it is measured.
const LINE_ESTIMATE: f32 = 40.;

/// What the page names a category's things by.
pub(in crate::dialog) fn named(s: &App, category: Category) -> Vec<Named> {
    crate::panes::settings::with_spending_inputs(s, |inputs| match category {
        Category::Project => inputs.projects.to_vec(),
        Category::Alfonso => inputs.agents.to_vec(),
        Category::SignIn => inputs
            .sign_ins
            .iter()
            .chain(inputs.every_sign_in)
            .cloned()
            .collect(),
    })
}

/// The names a review gives `category`'s entries, over every entry the
/// comparisons and `more` mention.
pub(crate) fn labels<'a>(
    s: &App,
    category: Category,
    comparisons: impl IntoIterator<Item = &'a Comparison>,
    more: impl IntoIterator<Item = &'a str>,
) -> Labels {
    let ids: Vec<&str> = comparisons
        .into_iter()
        .flat_map(|comparison| comparison.rows.iter().map(|row| row.id.as_str()))
        .chain(more)
        .collect();
    Labels::new(category, &named(s, category), ids)
}

/// One list of the draft as a review shows it.
pub(crate) struct Listed {
    pub(crate) category: Category,
    pub(crate) kind: Kind,
    /// Its words and comparison, or why the current read can't show it.
    /// A list that can't be shown can't be approved.
    pub(crate) said: Result<Said, &'static str>,
}

/// Each list the draft changes, as the review of the draft shows it.
/// `alone` when the draft changes nothing else.
pub(crate) fn listed(s: &App, form: Option<&Form>, alone: bool) -> Vec<Listed> {
    let state = &s.data.settings;
    let reads = Driver::level_reads(&s.data);
    let Some(draft) = state
        .drafts
        .get(&alfonso_core::panes::spending::settings::key())
    else {
        return Vec::new();
    };
    page::lists(draft)
        .into_iter()
        .filter_map(|category| {
            let review = list::review(state, reads, category)?;
            let sides = page::sides(state, category);
            let said = match &review.comparison {
                Err(refusal) => Err(page::refusal_words(*refusal)),
                Ok(comparison) => Ok(match review.kind {
                    Kind::SharedCopy => {
                        let since = form
                            .and_then(|form| form.since.as_ref())
                            .filter(|(of, _)| *of == category)
                            .map(|(_, since)| since);
                        let labels = labels(
                            s,
                            category,
                            [Some(comparison), since].into_iter().flatten(),
                            [],
                        );
                        words::copy(category, &labels, comparison, sides, since)
                    }
                    Kind::LocalEdit => {
                        let labels = labels(s, category, [comparison], []);
                        words::local(category, &labels, comparison, sides)
                    }
                    Kind::Restore => {
                        let whole = page::whole_restore(state, reads, category);
                        let labels = labels(
                            s,
                            category,
                            [Some(comparison), whole.as_ref()].into_iter().flatten(),
                            [],
                        );
                        words::restore(category, &labels, comparison, whole.as_ref(), sides, alone)
                    }
                }),
            };
            Some(Listed {
                category,
                kind: review.kind,
                said,
            })
        })
        .collect()
}

/// A comparison's heads and one of its lines: the entry's name, then the
/// two amounts at their columns' right edges.
fn cells(label: El, left: El, right: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .gap(S8)
        .center_y()
        .child(col().grow(1.35).min_w(0.).child(label))
        .child(col().grow(1.).min_w(0.).items_end().child(left))
        .child(col().grow(1.).min_w(0.).items_end().child(right))
}

/// Line `at` of a comparison, under a hairline, its parts keyed from
/// `key`. An amount the person changed, or that changes, is set strong.
fn line(p: &Palette, table: &Table, key: &str, at: usize) -> El {
    let Some(line) = table.lines.get(at) else {
        return el();
    };
    let amount = |words: &str, strong: bool, part: &str| {
        words_in(words, if strong { TITLE } else { BODY }, p.ink)
            .key(format!("{key}-{at}-{part}"))
            .min_w(0.)
            .wrap()
    };
    col()
        .w_full()
        .min_w(0.)
        .child(el().w_full().h(1.).fill(p.rule))
        .child(
            cells(
                words_in(line.label.clone(), BODY, p.ink)
                    .key(format!("{key}-{at}-name"))
                    .min_w(0.)
                    .wrap(),
                amount(&line.cells[0], false, "before"),
                amount(&line.cells[1], line.strong, "after"),
            )
            .role("text")
            .label(table.spoken(at)),
        )
}

/// A comparison in its card: the heads over the lines. A long one builds
/// only the lines near sight.
fn comparison(s: &App, table: &Table, key: String) -> El {
    let p = &s.palette;
    let head = |words: &str| words_in(words, TEXT, p.ink_3).min_w(0.).wrap();
    let heads = cells(
        head(&table.head[0]),
        head(&table.head[1]),
        head(&table.head[2]),
    )
    .py(S8)
    .fill(p.table_head)
    .a11y_hidden();
    let card = col()
        .key(key.clone())
        .w_full()
        .min_w(0.)
        .fill(p.raised)
        .radius(RADIUS_CARD)
        .clip_corners([RADIUS_CARD; 4])
        .border(1., p.rule)
        .border_layout()
        .child(heads);
    let count = table.lines.len();
    let rows = format!("{key}-lines");
    if count < VIRTUAL_AT {
        return card.children((0..count).map(|at| line(p, table, &rows, at)));
    }
    let table = Rc::new(table.clone());
    card.child(
        col()
            .key(rows.clone())
            .w_full()
            .min_w(0.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                LINE_ESTIMATE,
                {
                    let rows = rows.clone();
                    move |_: &App, at| Cow::Owned(format!("{rows}-{at}"))
                },
                move |s: &App, at| line(&s.palette, &table, &rows, at),
            ),
    )
}

/// The amber note under a copy: what making it means.
fn note(p: &Palette, note: &Note) -> El {
    let words = note.words();
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .role("text")
        .label(words.clone())
        .child(
            icon(&icons::TRIANGLE_ALERT, 14., p.warn)
                .mt(S2)
                .a11y_hidden(),
        )
        .child(
            rune::text(words)
                .font(TEXT)
                .color(p.ask_ink)
                .spans(vec![
                    rune::Span::new(0, note.lead.len()).weight(crate::ui::SEMIBOLD),
                ])
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap(),
        )
}

/// The key of list `category`'s comparison in a review.
pub(crate) fn table_key(category: Category) -> String {
    format!(
        "budget-review-list-{}",
        category.path().rsplit('/').next().unwrap_or("")
    )
}

/// Why a list can't be shown, in place of its comparison.
fn refused(p: &Palette, why: &str) -> El {
    words_in(why, TEXT, p.danger)
        .role("status")
        .label(why)
        .min_w(0.)
        .wrap()
}

/// A list's part of a longer review: its section's name, what the change
/// does, its comparison, and the note under a copy.
pub(crate) fn block(s: &App, listed: &Listed) -> El {
    let p = &s.palette;
    let title = words::nouns(listed.category).section;
    let part = col().w_full().min_w(0.).gap(S8).child(
        words_in(title, HEADING, p.ink)
            .role("heading")
            .min_w(0.)
            .wrap(),
    );
    match &listed.said {
        Err(why) => part.child(refused(p, why)),
        Ok(said) => {
            let about = if said.about.is_empty() {
                &said.headline
            } else {
                &said.about
            };
            part.child(words_in(about.clone(), TEXT, p.ink_3).min_w(0.).wrap())
                .child(comparison(s, &said.table, table_key(listed.category)))
                .children(said.note.as_ref().map(|words| note(p, words)))
                .children(
                    said.footnote
                        .as_ref()
                        .map(|words| words_in(words.clone(), TEXT, p.ink_3).min_w(0.).wrap()),
                )
        }
    }
}

/// The review's line about saving, from the daemon's plan: a list is
/// worded as a media rule is, so the line says only whether saving asks for
/// this computer's check, never that a raise does.
fn status(s: &App, plan: &PlanId) -> (Option<El>, bool) {
    let p = &s.palette;
    let (saving, can_apply) = saving(s, plan);
    let line = review_words::note(&saving, &[], 1).map(|words| {
        words_in(words.clone(), TEXT, p.ink_3)
            .role("status")
            .label(words)
            .min_w(0.)
            .wrap()
    });
    (line, can_apply)
}

/// The dialog for a draft that is one copy of the shared list or one
/// switch back to it, and nothing else; none for any other draft, which
/// the longer review shows.
pub(super) fn sole(s: &InWindow, plan: &PlanId, pane: u64, form: Option<&Form>) -> Option<Frame> {
    let p = &s.palette;
    let draft = s.data.settings.drafts.get(&plan.key)?;
    let category = page::sole(draft)?;
    let listed = listed(s, form, true)
        .into_iter()
        .find(|listed| listed.category == category)?;
    if listed.kind == Kind::LocalEdit {
        return None;
    }
    let title = words::title(category, listed.kind);
    let (line, can_apply) = status(s, plan);
    let mut body = col().w_full().min_w(0.).padding(S16).gap(S12);
    body = match &listed.said {
        Err(why) => body.child(refused(p, why)),
        Ok(said) => body
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .child(
                        words_in(said.headline.clone(), HEADING, p.ink)
                            .role("heading")
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(words_in(said.about.clone(), TEXT, p.ink_3).min_w(0.).wrap()),
            )
            .child(comparison(s, &said.table, table_key(category)))
            .children(said.note.as_ref().map(|words| note(p, words)))
            .children(
                said.footnote
                    .as_ref()
                    .map(|words| words_in(words.clone(), TEXT, p.ink_3).min_w(0.).wrap()),
            ),
    };
    body = body.children(line);
    let [back_words, primary_words] = words::controls(listed.kind);
    let restore = listed.kind == Kind::Restore;
    let mut foot = Foot::new([]);
    let back = plan.clone();
    foot.actions.push(form_button(
        s,
        BACK,
        back_words,
        Weight::Plain,
        move |s, tx| {
            // A press from this review while another dialog covers it
            // closes nothing.
            if budget_edit::review_on_top(s, tx.window_key(), &back) {
                crate::dialog::close(s, tx);
                let to = if restore {
                    budget_named::restore_key(pane, category)
                } else {
                    budgets::review_key(pane)
                };
                crate::ui::focus_when_shown(tx, to);
            }
        },
    ));
    foot.actions.push(if can_apply && listed.said.is_ok() {
        let plan = plan.clone();
        form_button(s, APPLY, primary_words, Weight::Primary, move |s, tx| {
            budget_edit::apply(s, &plan, APPLY, tx)
        })
    } else {
        foot_action(s, APPLY, primary_words, Weight::Preparing)
            .bind(|button| button.disabled(true).focusable(false))
    });
    Some(Frame {
        width: BUDGETS_DIALOG,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    })
}

/// The stale review of `plan`, as each list it changes says it: what the
/// shared list changed since, from the read the review was shown with and
/// a current one, and what the draft still holds.
struct Stale {
    category: Category,
    said: words::StaleSaid,
    /// What the shared list changed, from a current read; none when no
    /// current read matches.
    shared: Option<Comparison>,
}

fn stale_lists(s: &App, plan: &PlanId) -> Option<Vec<Stale>> {
    let review = Driver::level_review(&s.data);
    let state = &s.data.settings;
    let reads = Driver::level_reads(&s.data);
    let key = &plan.key;
    // Only a review the settings set aside because they changed under it.
    if review.locked(key)
        || review.set_aside(key) != Some(settings_words::PLAN_BASE_CHANGED)
        || review
            .card(state, reads, key, plan.owner)
            .is_some_and(|card| card.id == *plan)
    {
        return None;
    }
    let draft = state.drafts.get(key)?;
    let lists: Vec<Stale> = page::lists(draft)
        .into_iter()
        .filter_map(|category| {
            let intent = draft.named_map_intent(category)?;
            let shared = review
                .stale_named_comparison(state, reads, category, plan.owner)
                .and_then(|stale| stale.shared.ok());
            let labels = labels(
                s,
                category,
                shared.as_ref(),
                intent.rows().iter().map(|(id, _)| id.as_str()),
            );
            let said = words::stale(
                category,
                &labels,
                shared.as_ref(),
                intent,
                page::sides(state, category),
            );
            Some(Stale {
                category,
                said,
                shared,
            })
        })
        .collect();
    // A current read that shows no shared list changed: the review says the
    // settings changed, as any other does.
    let quiet = lists.iter().all(|list| {
        list.shared
            .as_ref()
            .is_some_and(|shared| words::changed(shared).is_empty())
    });
    (!lists.is_empty() && !quiet).then_some(lists)
}

/// What the shared list changed since the stale review of `plan`, for the
/// words of the review Review again opens: the first list a current read
/// shows changed.
pub(crate) fn since(s: &App, plan: &PlanId) -> Option<(Category, Comparison)> {
    stale_lists(s, plan)?
        .into_iter()
        .find_map(|list| Some((list.category, list.shared?)))
        .filter(|(_, shared)| !words::changed(shared).is_empty())
}

/// The dialog for a review the shared list changed under; none for any
/// other review.
pub(super) fn stale(s: &InWindow, plan: &PlanId, pane: u64) -> Option<Frame> {
    let p = &s.palette;
    let lists = stale_lists(s, plan)?;
    let title = lists.first()?.said.title.clone();
    let again = lists.iter().all(|list| list.said.again)
        && budget_named::review_again_blocked(s, s.id(), plan).is_none();
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S16)
        .children(lists.iter().map(|list| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .key(format!("{}-stale", table_key(list.category)))
                .child(
                    words_in(list.said.headline.clone(), HEADING, p.ink)
                        .role("heading")
                        .min_w(0.)
                        .wrap(),
                )
                .child(
                    words_in(list.said.about.clone(), TEXT, p.ink_3)
                        .role("status")
                        .label(list.said.about.clone())
                        .min_w(0.)
                        .wrap(),
                )
        }));
    let mut foot = Foot::new([]);
    let back = plan.clone();
    foot.actions.push(form_button(
        s,
        BACK,
        review_words::BACK,
        Weight::Plain,
        move |s, tx| {
            if budget_edit::review_on_top(s, tx.window_key(), &back) {
                crate::dialog::close(s, tx);
                crate::ui::focus_when_shown(tx, budgets::review_key(pane));
            }
        },
    ));
    foot.actions.push(if again {
        let plan = plan.clone();
        form_button(
            s,
            AGAIN,
            words::REVIEW_AGAIN,
            Weight::Primary,
            move |s, tx| budget_named::review_again(s, pane, &plan, tx),
        )
    } else {
        foot_action(s, AGAIN, words::REVIEW_AGAIN, Weight::Preparing)
            .bind(|button| button.disabled(true).focusable(false))
    });
    Some(Frame {
        width: BUDGETS_DIALOG,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    })
}
