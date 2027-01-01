use std::fmt::Write;

use alfonso_core::panes::approval_key::first_allow::TWICE;
use alfonso_core::panes::ask_dialog::approval::{
    ComparisonTone,
    grants::ALSO_WORKERS,
    media,
    sheet::{self, ChoiceState, Effect, Section},
};
use alfonso_core::panes::computer_check;
use alfonso_core::vault_view::{AgentLine, ItemView};
use alfonso_core::wire::consent::{DryRun, Source};
use rune::{Cursor, El, Span, Spring, TextStyle, col, row, text, text_input};
use rune_kit::syntax::{self, Highlighter};

use super::*;
use crate::state::{InWindow, Which};
use crate::ui::scale::{self, BODY, CLEAR, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12};
use crate::ui::tick::tick_box;

// A stationary loading ring leaves the window at rest while the reply is out.
pub(in crate::panes) static SENDING_RING: rune::Icon = rune::Icon {
    name: "approval-sending-ring",
    view: 16.,
    body: r#"<circle cx="8" cy="8" r="6.25" stroke="currentColor" stroke-opacity=".22" stroke-width="1.5" fill="none"/><path d="M8 1.75a6.25 6.25 0 0 1 5.41 9.38" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};

/// The Connect rows' place in the card's Tab order: after a typed secret's
/// field and before the durations, as they stand on the card.
pub(super) const CONNECT_TAB: i32 = 5;
/// The rows of a settings plan, before the card's details.
const SETTINGS_TAB: i32 = DETAILS_TAB - 1;

// Selecting a duration changes the label's weight, not its size.
const CONTROL_LABEL_SIZE: f32 = 12.;

/// What a card will send, as the card shows it.
pub(in crate::panes) const PREVIEW_TEXT: &str = "approval-preview-text";
/// An automation install's key uses, under their caption.
pub(in crate::panes) const KEY_ACCESS: &str = "approval-key-access";
/// The box that has lasting access cover the Fonso's workers, too.
pub(in crate::panes) const ALSO_WORKERS_BOX: &str = "vault-also-workers";

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    index: usize,
    section: Section<'_>,
    width: f32,
) -> El {
    let window = s.id();
    let p = &s.palette;
    match section {
        Section::Comparison {
            caption: title,
            rows,
            note,
            otherwise,
        } => block(s, title, || {
            card(
                col()
                    .gap(S8)
                    .children(rows.into_iter().enumerate().map(|(i, line)| {
                        let mut text = String::new();
                        let mut spans = Vec::new();
                        let mut strikes = Vec::new();
                        for (part, tone) in line.parts {
                            let start = text.len();
                            text.push_str(&part);
                            let end = text.len();
                            let span = Span::new(start, end);
                            spans.push(match tone {
                                ComparisonTone::Label => span.weight(SEMIBOLD),
                                ComparisonTone::Plain => continue,
                                ComparisonTone::Quiet => span.color(p.ink_3),
                                ComparisonTone::Replaced => {
                                    strikes.push((start, end, Some(p.ink_3)));
                                    span.color(p.ink_3)
                                }
                            });
                        }
                        words(s, &text, BODY, p.ink)
                            .spans(spans)
                            .strikes(strikes)
                            .key(format!("ask-compared-{i}"))
                            .role("label")
                            .label(line.spoken)
                    }))
                    .children(note.map(|note| words(s, note, BODY, p.ink)))
                    .child(words(s, &otherwise, SMALL, p.ink_3)),
                p,
            )
        }),
        Section::Capabilities(title, rows) => block(s, title, || {
            card(facts(s, "approval-capability", rows.iter()), p)
        }),
        Section::Text {
            caption: title,
            text,
            fold,
        } => {
            super::spoken::line(title);
            super::spoken::line(text);
            let key = format!("ask-author-{index}");
            let prose = || super::spoken::without(|| words(s, text, BODY, p.ink));
            let foldable = fold.is_some();
            let fold = fold.filter(|_| {
                opened.explanation_height.is_none_or(|height| {
                    height > sheet::EXPLANATION_PREVIEW_LINES as f32 * BODY_LINE
                })
            });
            let paragraph = if foldable {
                let id = opened.id.clone();
                crate::ui::measured_paragraph(
                    key,
                    prose,
                    fold.as_ref().and_then(|fold| fold.limit),
                    move |s, [_, _, _, height], tx| report_explanation_height(s, &id, height, tx),
                )
            } else {
                prose().key(key)
            };
            block_after_caption(
                s,
                title,
                card(
                    col().gap(S6).child(paragraph).children(fold.map(|fold| {
                        row()
                            .key("approval-show-all")
                            .self_start()
                            .role("button")
                            .label_static(fold.label)
                            .focusable(true)
                            .tab_index(DETAILS_TAB + 3)
                            .cursor(Cursor::Pointer)
                            .child(label(fold.label, CONTROL_LABEL_SIZE, MEDIUM, p.ink))
                            .on_press(move |s: &mut App| {
                                on_press(s, window, |opened| {
                                    opened.approval_folds.explanation =
                                        !opened.approval_folds.explanation;
                                })
                            })
                    })),
                    p,
                ),
            )
        }
        Section::Unreadable(problem) => {
            card(words(s, problem, BODY, p.danger), p).key("approval-unreadable")
        }
        Section::Preview {
            caption: title,
            text,
        } => block(s, title, || {
            card(words(s, text, BODY, p.ink).key(PREVIEW_TEXT), p)
        }),
        Section::Request {
            caption: title,
            index,
            item,
            expired,
            switch,
        } => {
            if let Some(title) = &title {
                super::spoken::line(title);
            }
            let request = card(
                row()
                    .items_start()
                    .gap(S12)
                    .min_w(0.)
                    .child(
                        vault_item(s, opened, index, item, title.is_none())
                            .min_w(0.)
                            .grow(1.)
                            .shrink()
                            .children(expired.then(|| words(s, "Expired.", SMALL, p.ink_2))),
                    )
                    .children(switch.map(|on| include_switch(s, index, on, expired))),
                p,
            )
            .key(format!("vault-item-{index}"));
            let request = if expired {
                request.opacity(0.5)
            } else {
                request
            };
            if let Some(title) = title {
                block_after_caption(s, &title, request)
            } else {
                request
            }
        }
        Section::KeyAccess { caption, uses } => block(s, caption, || {
            col()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .children(uses.into_iter().map(|one| {
                    draw(
                        s,
                        opened,
                        one.index,
                        Section::Request {
                            caption: None,
                            index: one.index,
                            item: one.item,
                            expired: one.expired,
                            switch: None,
                        },
                        width,
                    )
                }))
        })
        .key(KEY_ACCESS),
        // Keyed by this opening and the card's revision, so a press held
        // on a row's control ends when either changes, even if the same
        // need is shown again.
        Section::Connect(needs) => col()
            .key(format!(
                "approval-connect-{}-{}",
                opened.serial,
                opened.approval_revision.get()
            ))
            .w_full()
            .min_w(0.)
            .child(crate::panes::sign_ins::connect_noted_section(
                s,
                &needs,
                CONNECT_TAB,
                crate::panes::sign_ins::ConnectLook::Card,
                opened
                    .approval_card
                    .borrow()
                    .as_ref()
                    .is_none_or(alfonso_core::connect::card_note),
            )),
        Section::DryRun {
            caption,
            content,
            fold,
        } => {
            super::spoken::line(caption);
            let id = opened.id.clone();
            // Offer Show all until the first measurement says the dry
            // run fits, as the explanation does.
            let fold = opened
                .dry_run_height
                .is_none_or(|height| height > sheet::EXPLANATION_PREVIEW_LINES as f32 * BODY_LINE)
                .then_some(fold);
            let visible = std::cell::Cell::new(true);
            let paragraph = crate::ui::measured_paragraph(
                DRY_RUN_TEXT.into(),
                || {
                    // The natural-height copy is hidden; read only the
                    // paragraph this card shows to the person.
                    if visible.replace(false) {
                        dry_run_text(s, content)
                    } else {
                        super::spoken::without(|| dry_run_text(s, content))
                    }
                },
                fold.as_ref().and_then(|fold| fold.limit),
                move |s, [_, _, _, height], tx| report_dry_run_height(s, &id, height, tx),
            );
            block_after_caption(
                s,
                caption,
                card(
                    col().gap(S6).child(paragraph).children(fold.map(|fold| {
                        row()
                            .key(DRY_RUN_MORE)
                            .self_start()
                            .role("button")
                            .label_static(fold.label)
                            .expanded(fold.limit.is_none())
                            .focusable(true)
                            .tab_index(DETAILS_TAB + 5)
                            .cursor(Cursor::Pointer)
                            .child(label(fold.label, CONTROL_LABEL_SIZE, MEDIUM, p.ink))
                            .on_press(move |s: &mut App| {
                                on_press(s, window, |opened| {
                                    opened.approval_folds.dry_run_all =
                                        !opened.approval_folds.dry_run_all;
                                })
                            })
                    })),
                    p,
                ),
            )
        }
        Section::Settings(fields, said, plan) => {
            use crate::source::approval_key::settings::{project_name, workspace_name};
            let project = |id: &str| project_name(&s.data, &opened.id, id);
            let behind = crate::panes::settings::file_change::Behind {
                open: &opened.approval_folds.exact_settings,
                tab: SETTINGS_TAB,
                toggle: toggle_exact,
            };
            let more = plan.map(|plan| {
                alfonso_core::panes::settings::plan_parts::told(
                    plan.parts(),
                    computer_name(s, &opened.id).as_deref(),
                    &s.data.settings,
                    &s.data.module_names,
                    &project,
                    &|id| workspace_name(&s.data, &opened.id, id),
                )
            });
            col()
                .key("approval-settings-plan")
                .w_full()
                .min_w(0.)
                .gap(INSET)
                .children(
                    more.iter()
                        .flat_map(|more| crate::panes::settings::plan_parts::cards(s, more)),
                )
                .children(
                    alfonso_core::panes::settings::file_change::plan_groups(
                        fields,
                        said,
                        plan,
                        &s.data.settings,
                        &s.data.module_names,
                        &project,
                        opened.card_computer().is_none()
                            && s.data.approvals.computer_of(&opened.id).is_none(),
                    )
                    .iter()
                    .map(|group| {
                        crate::panes::settings::file_change::worded_card(s, group, behind, width)
                    }),
                )
        }
        Section::Picks(shown) => super::picks::draw(s, opened, shown),
    }
}

/// Shows or hides what the settings file holds for the change at `at` of the
/// plan on the open card.
fn toggle_exact(s: &mut App, at: usize, tx: &mut Tx) {
    with_opened(s, tx.window_key(), |opened| opened.toggle_exact_setting(at));
}

fn report_explanation_height(s: &mut App, id: &str, height: f32, tx: &mut Tx) {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if opened.id == id && opened.explanation_height != Some(height))
    {
        with_opened(s, tx.window_key(), |opened| {
            opened.explanation_height = Some(height)
        });
    } else {
        tx.live_only();
    }
}

/// Records the natural height of the dry run on card `id`, which says
/// whether it is long enough to fold, once it changes.
fn report_dry_run_height(s: &mut App, id: &str, height: f32, tx: &mut Tx) {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if opened.id == id && opened.dry_run_height != Some(height))
    {
        with_opened(s, tx.window_key(), |opened| {
            opened.dry_run_height = Some(height)
        });
    } else {
        tx.live_only();
    }
}

fn with_opened(s: &mut App, which: impl Which, f: impl FnOnce(&mut Opened)) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        f(opened);
    }
}

/// [`with_opened`], for a press of the person's.
fn on_press(s: &mut App, which: impl Which, f: impl FnOnce(&mut Opened)) {
    replaced::pressed(s, which);
    with_opened(s, which, f);
}

pub(super) fn block(s: &App, title: &str, draw: impl FnOnce() -> El) -> El {
    super::spoken::line(title);
    block_after_caption(s, title, draw())
}

fn block_after_caption(s: &App, title: &str, body: El) -> El {
    // The caption keeps clear of the card's edge under it.
    col()
        .w_full()
        .min_w(0.)
        .gap(CLEAR)
        .child(super::spoken::without(|| caption(s, title)))
        .child(body)
}

fn facts<'a>(s: &App, key: &str, rows: impl IntoIterator<Item = &'a (String, String)>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children(rows.into_iter().enumerate().map(|(i, fact)| {
            let name = &fact.0;
            let style = if name == sheet::COMMAND || name == "Code hash" {
                scale::CODE_SMALL
            } else {
                BODY
            };
            let value = sheet::fact_value(fact);
            super::spoken::fact(name, &value);
            fact_row(s, name, || words(s, &value, style, p.ink)).key(format!("{key}-{i}"))
        }))
}

/// One fact: its name in a column of its own, then its value, which wraps.
pub(super) fn fact_row(s: &App, name: &str, value: impl FnOnce() -> El) -> El {
    super::spoken::without(|| {
        row()
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(S12)
            .child(words(s, name, SMALL, s.palette.ink_3).w(92.))
            .child(col().min_w(0.).grow(1.).shrink().child(value()))
    })
}

pub(super) fn media_facts(s: &App, quote: &media::Quote) -> El {
    let p = &s.palette;
    let price = TextStyle {
        weight: SEMIBOLD,
        ..BODY
    };
    panel(p)
        .key(FACTS)
        .px(INSET)
        .py(S12)
        .gap(S8)
        .children(quote.project.as_deref().map(|project| {
            super::spoken::fact("Project", project);
            fact_row(s, "Project", || words(s, project, BODY, p.ink))
        }))
        .child({
            super::spoken::fact("Model", &quote.model);
            fact_row(s, "Model", || words(s, &quote.model, BODY, p.ink))
        })
        .child({
            super::spoken::fact("Cost", &quote.cost);
            if let Some(reserve) = &quote.reserve {
                super::spoken::line(reserve);
            }
            fact_row(s, "Cost", || {
                col()
                    .min_w(0.)
                    .child(words(s, &quote.cost, price, p.ink))
                    .children(
                        quote
                            .reserve
                            .as_deref()
                            .map(|line| words(s, line, SMALL, p.ink_3)),
                    )
            })
        })
}

pub(super) fn media_crossings(s: &App, crossings: &media::Crossings) -> El {
    let p = &s.palette;
    let strong = TextStyle {
        weight: SEMIBOLD,
        ..SMALL
    };
    super::spoken::warning(crossings.heading);
    for line in &crossings.lines {
        super::spoken::warning(line);
    }
    super::spoken::without(|| {
        col()
            .key("approval-media-crossings")
            .w_full()
            .min_w(0.)
            .px(INSET)
            .py(S10)
            .radius(RADIUS)
            .fill(p.ask_wash)
            .child(words(s, crossings.heading, strong, p.ask_ink))
            .children(
                crossings
                    .lines
                    .iter()
                    .map(|line| words(s, line, SMALL, p.ask_ink)),
            )
    })
}

/// What the answer turns on, in sight, and under it, folded, what only names
/// the card, with its source.
pub(super) fn details(s: &InWindow, details: sheet::Details<'_>) -> El {
    let p = &s.palette;
    let in_sight = (!details.in_sight.is_empty()).then(|| {
        let rows = facts(s, "ask-fact", details.in_sight.iter().copied());
        panel(p).child(col().key(FACTS).px(INSET).py(S12).child(rows))
    });
    let folded = !details.facts.is_empty()
        || details.target.is_some()
        || details.module.is_some()
        || details.preview.is_some()
        || details.dry_run.is_some()
        || details.source.is_some();
    col()
        .w_full()
        .min_w(0.)
        .gap(INSET)
        .children(in_sight)
        .children(folded.then(|| fold(s, details)))
}

/// The facts of a card that stand in sight.
pub(in crate::panes) const FACTS: &str = "approval-facts";

fn fold(s: &InWindow, details: sheet::Details<'_>) -> El {
    let window = s.id();
    let p = &s.palette;
    let open = details.open;
    let mut box_ = panel(p).child(disclosure(
        s,
        "approval-details",
        sheet::DETAILS,
        open,
        true,
        DETAILS_TAB,
        move |s| {
            on_press(s, window, |opened| {
                opened.approval_folds.details = Some(!open)
            })
        },
    ));
    if !open {
        return box_;
    }
    let about = about(s, details.target, details.module.as_deref(), None);
    if !details.facts.is_empty() || about.is_some() {
        box_ = box_.child(divide(
            col()
                .px(INSET)
                .py(S12)
                .gap(S8)
                .children(
                    (!details.facts.is_empty()).then(|| facts(s, "ask-folded-fact", details.facts)),
                )
                .children(about),
            p,
        ));
    }
    if let Some(preview) = details.preview {
        box_ = box_.child(divide(
            col()
                .key("approval-details-preview")
                .w_full()
                .min_w(0.)
                .px(INSET)
                .py(S12)
                .gap(S4)
                .child(words(s, &preview.label, SMALL, p.ink_3))
                .child(words(s, &preview.text, BODY, p.ink).key(PREVIEW_TEXT)),
            p,
        ));
    }
    if let Some(run) = details.dry_run {
        box_ = box_.child(divide(
            disclosure(
                s,
                "approval-dry-run",
                &run.label,
                run.open,
                false,
                DETAILS_TAB + 1,
                move |s| {
                    on_press(s, window, |opened| {
                        opened.approval_folds.dry_run = !opened.approval_folds.dry_run
                    })
                },
            ),
            p,
        ));
        if run.open {
            box_ = box_.child(dry_run(s, run.content).px(INSET).pb(S12));
        }
    }
    if let Some(source) = details.source {
        box_ = box_.child(divide(
            disclosure(
                s,
                "approval-source",
                &source.label,
                source.open,
                false,
                DETAILS_TAB + 2,
                move |s| {
                    on_press(s, window, |opened| {
                        opened.approval_folds.source = !opened.approval_folds.source
                    })
                },
            ),
            p,
        ));
        if source.open {
            box_ = box_.child(code(s, source.content));
        }
    }
    box_
}

pub(in crate::panes) fn divide(el: El, p: &Palette) -> El {
    el.border_sides([1., 0., 0., 0.], p.rule).border_layout()
}

/// What a dry run found: its summary, what the action would do, and each
/// problem in the warning colour. The same lines stand inside the folded
/// Dry run of a flow or package card's Details.
fn dry_run(s: &App, run: &DryRun) -> El {
    let p = &s.palette;
    match run {
        DryRun::Text(text) => col().child(words(s, text, BODY, p.ink)),
        DryRun::Structured {
            summary,
            would,
            problems,
        } => col()
            .gap(S8)
            .child(words(s, summary, BODY, p.ink))
            .children(would.iter().map(|line| words(s, line, BODY, p.ink)))
            .children(
                problems
                    .iter()
                    .map(|line| words(s, line, BODY, p.page_warning)),
            ),
    }
    .key("approval-dry-run-text")
}

/// An ordinary card's dry run.
pub(in crate::panes) const DRY_RUN_TEXT: &str = "approval-dry-run-lines";
/// The control that shows all of an ordinary card's dry run, or only its
/// first lines again.
pub(in crate::panes) const DRY_RUN_MORE: &str = "approval-dry-run-show-all";

/// An ordinary card's dry run as one text, a line each for its summary, what
/// the action would do and each problem, in the warning colour, so it folds
/// after its first lines as the author's explanation does.
fn dry_run_text(s: &App, run: &DryRun) -> El {
    let p = &s.palette;
    match run {
        DryRun::Text(text) => words(s, text, BODY, p.ink),
        DryRun::Structured {
            summary,
            would,
            problems,
        } => {
            let mut text = summary.clone();
            for line in would {
                text.push('\n');
                text.push_str(line);
            }
            let mut spans = Vec::new();
            for line in problems {
                text.push('\n');
                let start = text.len();
                text.push_str(line);
                spans.push(Span::new(start, text.len()).color(p.page_warning));
            }
            words(s, &text, BODY, p.ink).spans(spans)
        }
    }
}

pub(in crate::panes) fn disclosure(
    s: &App,
    key: &'static str,
    title: &str,
    open: bool,
    main: bool,
    tab: i32,
    toggle: impl Fn(&mut App) + Clone + 'static,
) -> El {
    disclosure_at(s, key, title, open, main, tab, INSET, toggle)
}

/// [`disclosure`] whose activation also gets the press's `Tx`, for a caller
/// that tells a pointer's press from the keyboard's or a screen reader's.
/// It is activated exactly as [`disclosure`] is.
pub(in crate::panes) fn disclosure_pressed(
    s: &App,
    key: &'static str,
    title: &str,
    open: bool,
    main: bool,
    tab: i32,
    toggle: impl Fn(&mut App, &mut rune::Tx) + Clone + 'static,
) -> El {
    crate::ui::pressable(
        disclosure_control(s, key, title, open, main, tab, INSET),
        toggle,
    )
}

/// [`disclosure`] with its words `inset` from the card's edges, for a
/// card whose other words keep another inset than an approval card's. Its
/// title carries the review's content test id, for a test that measures
/// where each card's words start.
#[allow(
    clippy::too_many_arguments,
    reason = "the disclosure’s own inputs and its inset, named once"
)]
pub(in crate::panes) fn disclosure_at(
    s: &App,
    key: &'static str,
    title: &str,
    open: bool,
    main: bool,
    tab: i32,
    inset: f32,
    toggle: impl Fn(&mut App) + Clone + 'static,
) -> El {
    let control = disclosure_control(s, key, title, open, main, tab, inset);
    crate::ui::pressable(control, move |s, _| toggle(s))
}

/// The row a disclosure is drawn as, before it takes a press.
fn disclosure_control(
    s: &App,
    key: &'static str,
    title: &str,
    open: bool,
    main: bool,
    tab: i32,
    inset: f32,
) -> El {
    let p = &s.palette;
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .px(inset)
        .min_h(if main { 40. } else { 36. })
        .role("button")
        .label(format!("{title}, {}", if open { "open" } else { "folded" }))
        .focusable(true)
        .tab_index(tab)
        .expanded(open)
        .cursor(Cursor::Pointer)
        .child(
            label(
                title.to_owned(),
                13.,
                if main { SEMIBOLD } else { REGULAR },
                p.ink,
            )
            .min_w(0.)
            .grow(1.)
            .shrink()
            .truncate()
            .test_id(super::CONTENT_TEST),
        )
        .child(icon(
            if open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            if main { 16. } else { 14. },
            p.ink_3,
        ))
}

pub(in crate::panes) fn code(s: &App, source: &Source) -> El {
    super::spoken::line(&source.text);
    let p = &s.palette;
    let spans = source
        .language
        .as_deref()
        .filter(|language| syntax::known(language))
        .map_or_else(Vec::new, |language| {
            crate::palette::syntax_theme(&s.kit).spans(
                &Highlighter::builtin().highlight(Some(language), &source.text),
                0,
            )
        });
    col()
        .key("approval-source-scroll")
        .w_full()
        .min_w(0.)
        .scroll_x()
        .px(INSET)
        .pb(S12)
        .child(
            text(source.text.clone())
                .key("approval-source-text")
                .font(scale::CODE)
                .color(p.ink)
                .spans(spans)
                .selectable(true)
                .selection_color(s.kit.selection()),
        )
}

fn include_switch(s: &InWindow, index: usize, on: bool, expired: bool) -> El {
    let window = s.id();
    let p = &s.palette;
    let track = row()
        .size(34., 20.)
        .radius(10.)
        .fill(if on { p.picked_mark } else { p.rule_2 })
        .px(S2)
        .center_y()
        .child(row().size(16., 16.).radius(8.).fill(p.sheet));
    row()
        .key(format!("vault-include-{index}"))
        .center_y()
        .role("switch")
        .checked(on)
        .label(format!(
            "{} {}{}",
            approval::INCLUDE_REQUEST,
            index + 1,
            if expired { ", expired" } else { "" }
        ))
        .focusable(!expired)
        .tab_index(SWITCH_TAB + i32::try_from(index).unwrap_or(0))
        .disabled(expired)
        .child(if on { track.justify_end() } else { track })
        .on_press(move |s: &mut App| send::vault_switch(s, window, Some(index)))
}

fn vault_agent(s: &App, agent: &AgentLine) -> El {
    let p = &s.palette;
    let who = agent.note.as_ref().map_or_else(
        || agent.text.clone(),
        |note| format!("{} · {note}", agent.text),
    );
    row()
        .min_w(0.)
        .center_y()
        .gap(S6)
        .children(
            agent
                .agent
                .as_deref()
                .and_then(|id| s.model.agent(id))
                .map(|agent| avatar(s, agent, 20.)),
        )
        .child(words(s, &who, SMALL, p.ink_3))
}

/// One request of a card. The only request of a card is drawn above its
/// question (`alone`), so its block holds just the facts.
fn vault_item(s: &App, opened: &Opened, index: usize, item: &ItemView, alone: bool) -> El {
    let p = &s.palette;
    if let Some(program) = &item.program_input {
        return super::secret::program_facts(s, index, item, program);
    }
    if let Some(path) = super::secret::path(s, index, item) {
        return col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .children((!alone).then_some(path))
            .child(super::secret::facts(s, opened, item));
    }
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .children(item.agent.as_ref().map(|agent| vault_agent(s, agent)))
        .children(
            item.asked_from
                .as_deref()
                .map(|line| words(s, line, SMALL, p.ink_3)),
        )
        .children(item.secret.as_ref().map(|(name, kind)| {
            // A long name takes a line of its own, and what kind of secret
            // it is the next one.
            row()
                .min_w(0.)
                .flex_wrap()
                .items_start()
                .child(
                    words(s, name, TextStyle::new(13., SEMIBOLD).lh(18.), p.ink)
                        .pr(S8)
                        .key(format!("vault-secret-{index}")),
                )
                .child(words(s, kind, SMALL, p.ink_3))
        }))
        .children(item.rows.iter().map(|(title, value)| {
            row()
                .min_w(0.)
                .gap(S4)
                .items_start()
                .child(
                    words(s, &format!("{title}:"), SMALL, p.ink_3)
                        .nowrap()
                        .shrink_by(0.),
                )
                .child(words(
                    s,
                    value,
                    if title == "Command" {
                        SMALL.mono()
                    } else {
                        SMALL
                    },
                    p.ink,
                ))
        }))
        .children(
            item.use_lines
                .iter()
                .map(|line| words(s, line, SMALL, p.ink_2)),
        )
        .children(
            item.claims
                .iter()
                .map(|line| words(s, line, SMALL, p.ink_3)),
        )
        .children(
            item.coverage
                .as_deref()
                .map(|line| words(s, line, SMALL, p.ink_2)),
        )
}

pub(super) fn footer_shell() -> El {
    col()
        .key(FOOT)
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(S12)
        .pb(INSET)
        .gap(S8)
}

/// A single status at the foot of the card. Wrap the full line even before
/// the press to reserve the same room at the card's current width.
pub(super) fn check_slot(s: &App, line: Option<&str>, status: &'static str) -> El {
    let style = |line: &str| {
        rune::text(line.to_owned())
            .font(SMALL)
            .color(s.palette.ink_2)
            .min_w(0.)
            .w_full()
            .wrap_anywhere()
    };
    let slot = col()
        .key("approval-computer-check")
        .w_full()
        .min_w(0.)
        .px(S4);
    match line {
        Some(line) if line == computer_check::WAITING => slot.child(
            style(line)
                .key(status)
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .label(line.to_owned()),
        ),
        _ => slot.child(
            col()
                .min_w(0.)
                .w_full()
                .child(style(computer_check::WAITING).opacity(0.).a11y_hidden())
                .children(line.map(|line| {
                    style(line)
                        .absolute(0., 0.)
                        .key(status)
                        .role("status")
                        .live_region(rune::LiveRegion::Polite)
                        .label(line.to_owned())
                })),
        ),
    }
}

pub(super) fn silence_line(s: &App, line: &str) -> El {
    words(s, line, SMALL, s.palette.ink_3)
        .key("approval-no-answer")
        .label(line.to_owned())
        .w_full()
        .px(S4)
}

/// The durations a secret can be allowed for, with the box beside the longest
/// that has it cover the Fonso's workers; nothing where there are none.
pub(super) fn durations(
    s: &InWindow,
    chips: Vec<sheet::DurationChip>,
    workers: Option<bool>,
) -> Option<El> {
    let window = s.id();
    let p = &s.palette;
    (!chips.is_empty()).then(|| {
        block(s, sheet::HOW_LONG, || {
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(row().key("vault-durations").flex_wrap().gap(S4).children(
                    chips.into_iter().enumerate().map(|(index, chip)| {
                        row()
                            .key(format!("vault-duration-{}", chip.label))
                            .role("button")
                            .label_static(chip.label)
                            .focusable(true)
                            .tab_index(10 + i32::try_from(index).unwrap_or(0))
                            .checked(chip.picked)
                            .px(S10)
                            .py(S4)
                            .radius(RADIUS_CONTROL)
                            .center_y()
                            .cursor(Cursor::Pointer)
                            // Allow can be pressed right after a pick. A fade
                            // would still mark the duration picked before.
                            .motion(Spring::NONE)
                            .fill(if chip.picked { p.sheet } else { p.paper })
                            .border(1., if chip.picked { p.rule_2 } else { p.paper })
                            .border_layout()
                            .child(
                                label(
                                    chip.label,
                                    CONTROL_LABEL_SIZE,
                                    if chip.picked { MEDIUM } else { REGULAR },
                                    p.ink,
                                )
                                .min_w(duration_label_width(chip.label)),
                            )
                            .on_press(move |s: &mut App| {
                                send::pick_duration(s, window, Some(chip.duration))
                            })
                    }),
                ))
                .children(workers.map(|ticked| workers_box(s, ticked)))
        })
        // Two labels follow each other here; the answers are a part of
        // their own.
        .mb(S8)
    })
}

/// A choice boldens when picked, without shifting the other durations.
fn duration_label_width(label: &str) -> f32 {
    [REGULAR, MEDIUM]
        .map(|weight| {
            rune::text::measure(label, &[], TextStyle::new(CONTROL_LABEL_SIZE, weight), None).0
        })
        .into_iter()
        .fold(0., f32::max)
        .ceil()
}

/// The box under the durations. A press, or Space while it holds the
/// keyboard, ticks or unticks it, and sends nothing.
fn workers_box(s: &InWindow, ticked: bool) -> El {
    let which = s.id();
    let p = &s.palette;
    let enabled = !send::picks_locked(s, which);
    let line = row()
        .key(ALSO_WORKERS_BOX)
        .min_h(24.)
        .self_start()
        .min_w(0.)
        .px(S4)
        .gap(S8)
        .center_y()
        .role("checkbox")
        .label_static(ALSO_WORKERS)
        .checked(ticked)
        .focusable(enabled)
        .disabled(!enabled)
        .keyboard_focus_only()
        .tab_index(20)
        .cursor(crate::ui::hand_if(enabled))
        .child(tick_box(p, ticked, true))
        .child(answer_words(s, ALSO_WORKERS, BODY, p.ink));
    if enabled {
        line.on_press(move |s: &mut App| send::workers_toggled(s, which))
    } else {
        line.opacity(0.4)
    }
}

pub(super) fn foot(
    s: &InWindow,
    opened: &Opened,
    foot: sheet::Foot<'_>,
    stop: Option<&alfonso_core::wire::vault_answer::Stopped>,
    connect_hint: bool,
    returned: Option<&str>,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let has_answers = !foot.ordinary.is_empty() || foot.danger.is_some();
    let check = if cfg!(target_os = "linux") {
        let mut reserve = false;
        let mut waiting = false;
        for choice in foot
            .ordinary
            .iter()
            .chain(foot.danger.iter().flat_map(|group| &group.choices))
        {
            let paired_check = choice.option.grant
                && opened.paired_target.borrow().as_ref().is_some_and(|there| {
                    matches!(there.stage, CardStage::Ready | CardStage::Waiting)
                });
            reserve |= choice.check.is_some() || paired_check;
            waiting |= choice.label == computer_check::SHORT_WAITING
                || matches!(choice.state, ChoiceState::Sending) && asks_here(s, opened, choice);
        }
        (reserve || waiting).then(|| {
            check_slot(
                s,
                waiting.then_some(computer_check::LOOK_BEHIND),
                "approval-computer-check-status",
            )
        })
    } else {
        None
    };
    // The sign-in that gives a service more access is the first answer of its
    // card. The others all say no, in quiet ink, and are numbered after it.
    let access = crate::panes::sign_ins::more_access_answer(s, opened);
    let after_access = access.is_some();
    let after = usize::from(crate::panes::sign_ins::more_access_first(s, opened));
    // That row says so itself, in its own place.
    let access_added = after_access && s.data.approvals.access_added(&opened.id);
    // An approval that stopped says why above its own button. The same words
    // don't stand a second time under the answers.
    let said = stop.map(|stopped| stopped.message());
    let foot_notice = foot
        .notice
        .filter(|notice| !access_added && said.as_deref() != Some(notice.words()));
    let field = foot.field.zip(opened.secret.as_ref()).map(|(title, edit)| {
        col()
            .w_full()
            .gap(S4)
            .child(words(s, title, SMALL, p.ink_2).px(S4))
            .child(
                text_input(edit, BODY)
                    .single_line()
                    .secure()
                    .key(SECRET_FIELD)
                    .label(title.to_owned())
                    .color(p.ink)
                    .w_full()
                    .h(36.)
                    .align_y(rune::Align::Center)
                    .px(S12)
                    .radius(RADIUS)
                    .fill(p.sheet)
                    .border(1., p.rule)
                    .border_layout()
                    .focus_border(p.item_ring)
                    .tab_index(1)
                    .autofocus()
                    .on_edit(move |s: &mut App| {
                        s.editor_or_spare(|s| match &mut *s.windows.get_mut(window).dialog {
                            Some(Dialog::Ask(opened)) => {
                                opened.secret_revision = opened.secret_revision.wrapping_add(1);
                                opened.secret.as_mut()
                            }
                            _ => None,
                        })
                    })
                    .on_submit(send::typed_return),
            )
    });
    let durations = durations(s, foot.durations, foot.workers);
    let stopped = stop.map(|stopped| {
        use alfonso_core::wire::vault_answer::Stopped;
        let ink = if matches!(stopped, Stopped::NothingAllowed(reason) | Stopped::Unanswered(reason)
            if alfonso_core::wire::busy_write(reason))
        {
            p.page_warning
        } else {
            p.ink
        };
        col()
            .key("vault-stopped")
            .gap(S6)
            .child(words(s, &stopped.message(), SMALL, ink).key("vault-stopped-message"))
            .children(foot.retry.map(|title| {
                let wait = opened.vault_retry_wait;
                let shown = wait.words(title, "Sending…");
                let retry = row()
                    .key(VAULT_RETRY)
                    .role("button")
                    .label_static(shown)
                    .focusable(true)
                    .preserve_focus_on_press(true)
                    .tab_index(80)
                    .center_y()
                    .px(9.)
                    .py(S6)
                    .radius(RADIUS_CONTROL)
                    .fill(p.neutral_wash)
                    .border(1., p.neutral_rule)
                    .border_layout()
                    .cursor(Cursor::Pointer)
                    .child(label(shown, CONTROL_LABEL_SIZE, SEMIBOLD, p.ink).truncate());
                // It goes on with an Allow, so it waits as one does.
                if wait.busy() {
                    crate::ui::action::dim_waiting(retry)
                } else if opened.sight.waits() {
                    sight::quiet(retry, title).opacity(0.4)
                } else {
                    retry.on_press(send::retry_vault)
                }
            }))
    });
    let danger = foot.danger.map(|danger| {
        let open = danger.open;
        let ink = if open { p.danger } else { p.ink_3 };
        let fold = row()
            .key("danger-zone")
            .self_start()
            .gap(S4)
            .center_y()
            .px(S4)
            .pt(S4)
            .role("button")
            .label_static(approval::danger_label(open))
            .expanded(open)
            .focusable(true)
            .tab_index(500)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::TRIANGLE_ALERT, 14., ink))
            .child(label(
                approval::DANGER_LABEL,
                CONTROL_LABEL_SIZE,
                MEDIUM,
                ink,
            ))
            .children((!open).then(|| icon(&icons::CHEVRON_RIGHT, 12., p.ink_4)))
            .child(number(approval::DANGER_KEY, p))
            .on_press(|s: &mut App, tx: &mut Tx| send::toggle_danger(s, tx));
        col()
            .gap(S6)
            .child(fold)
            .children(
                danger
                    .choices
                    .into_iter()
                    .map(|choice| answer(s, opened, choice, 0, false)),
            )
            .children(open.then(|| words(s, approval::DANGER_FOOTER, SMALL, p.ink_3).px(S4)))
    });
    let elsewhere = match foot_notice {
        Some(sheet::Notice::Elsewhere(line)) => Some(elsewhere(s, line)),
        _ => None,
    };
    let only_decline = elsewhere.is_some() && foot.ordinary.len() == 1;
    let notice = foot_notice.filter(|_| elsewhere.is_none()).map(|notice| {
        let reason = notice.words();
        let ink = if matches!(
            notice,
            sheet::Notice::Uncertain | sheet::Notice::Guidance(_)
        ) {
            p.ink_2
        } else {
            p.write_failure(reason)
        };
        // The line can quote a command to run on another computer.
        crate::ui::refusal_text(reason, true, |plain| words(s, plain, SMALL, ink))
            .px(S4)
            .key("approval-status")
            .role("status")
    });
    // Keep what a first Approve says in the same room below the answers
    // when the words change from the offer to the step it runs.
    let first = opened
        .paired_target
        .borrow()
        .as_ref()
        .is_some_and(|there| matches!(there.stage, CardStage::First(_)));
    let notice = notice.map(|line| {
        if !first {
            return line;
        }
        let row = foot.ordinary.first().map(|row| send::option_key(row.index));
        let room = row.and_then(|key| rune::memo::layout_size(&key));
        match room {
            Some([room, _]) if room > 2. * S4 => {
                let tall = rune::text::measure(TWICE, &[], SMALL, Some(room - 2. * S4)).1;
                line.min_h(tall)
            }
            _ => line,
        }
    });
    let no_foot = field.is_none()
        && durations.is_none()
        && stopped.is_none()
        && access.is_none()
        && !has_answers
        && elsewhere.is_none()
        && notice.is_none()
        && returned.is_none();
    if no_foot {
        return col().key(FOOT);
    }
    divide(footer_shell(), p)
        .children(field)
        .children(durations)
        .children(stopped)
        .children(
            (connect_hint && has_answers)
                .then(|| crate::dialog::hint_line(s, CONNECT_HINT).key("connect-hint")),
        )
        .children(elsewhere)
        .children((has_answers && !only_decline).then(|| caption(s, sheet::YOUR_ANSWER)))
        .children(
            foot.answer_note
                .filter(|_| {
                    foot.ordinary
                        .iter()
                        .any(|choice| matches!(choice.effect, Effect::Decline))
                })
                .map(|note| {
                    col()
                        .key("settings-decline-note")
                        .w_full()
                        .min_w(0.)
                        .px(S8)
                        .py(S6)
                        .radius(RADIUS_CONTROL)
                        .fill(p.ask_wash)
                        .child(words(s, note, BODY, p.ink_2))
                }),
        )
        .children(returned.map(|line| {
            words(s, line, SMALL, p.ink_2)
                .px(S4)
                .key("settings-approval-returned")
        }))
        .children(access)
        .children(
            foot.ordinary
                .into_iter()
                .map(|choice| answer(s, opened, choice, after, after_access)),
        )
        .children(foot.no_answer.as_deref().map(|line| {
            let line = silence_line(s, line);
            // The line no longer applies once the access was added. It keeps
            // its room, so the card stands still while it says that it's done.
            if access_added {
                line.opacity(0.).a11y_hidden()
            } else {
                line
            }
        }))
        .children(notice)
        .children(danger)
        .children(check)
}

/// Why a card offers no Allow here, and where the person can allow it.
pub(in crate::panes) fn elsewhere(s: &App, line: &str) -> El {
    let p = &s.palette;
    row()
        .key("approval-status")
        .role("status")
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S10)
        .px(INSET)
        .py(S12)
        .radius(RADIUS)
        .fill(p.info_wash)
        .child(icon(&icons::MONITOR, 18., p.info).a11y_hidden())
        .child(words(s, line, BODY, p.ink).w(0.).grow(1.))
}

/// Names the key that reaches the card's Connect rows, while a row offers a
/// button.
const CONNECT_HINT: crate::dialog::Hint = (&["Tab"], "Connect");

/// The mark at the end of a choice whose press runs this computer's own
/// check, such as a fingerprint and "Touch ID". The choice's spoken label
/// says it, so the mark itself is silent.
pub(super) fn check_badge(check: &str, p: &Palette) -> El {
    row()
        .center_y()
        .gap(S4)
        .a11y_hidden()
        .children(
            computer_check::badge_has_fingerprint()
                .then(|| icon(&icons::FINGERPRINT, 13., p.ink_3)),
        )
        .child(label(
            check.to_owned(),
            CONTROL_LABEL_SIZE,
            REGULAR,
            p.ink_3,
        ))
}

/// "Recommended", beside the words of the answer that the Fonso recommends.
fn answer_note(s: &App, index: usize, note: &str) -> El {
    label(note, CONTROL_LABEL_SIZE, MEDIUM, s.palette.ink).key(format!("option-{}-note", index + 1))
}

pub(super) const ANSWER_GAP: f32 = S10;
pub(super) const ANSWER_SIGN: f32 = 16.;

/// The box every answer stands in, so that all of a card's look alike.
pub(in crate::panes) fn answer_box(p: &Palette, rule: Color) -> El {
    row()
        .w_full()
        .min_w(0.)
        .min_h(40.)
        .center_y()
        .gap(ANSWER_GAP)
        .px(INSET)
        .py(S8)
        .radius(RADIUS)
        .fill(p.sheet)
        .border(1., rule)
        .border_layout()
}

/// One answer as a row that is a button, whose press gives it.
pub(super) fn answer(
    s: &InWindow,
    opened: &Opened,
    choice: sheet::Choice<'_>,
    after: usize,
    subdued: bool,
) -> El {
    if let Some(folder) = super::folder::draw(s, opened, &choice, after) {
        return folder;
    }
    let index = choice.index;
    let active = matches!(choice.state, ChoiceState::Ready | ChoiceState::Readied);
    let is_decline = matches!(choice.effect, sheet::Effect::Decline);
    let decline = choice
        .option
        .id
        .as_deref()
        .filter(|_| is_decline)
        .and_then(|id| send::draw_decline(s, opened, id));
    let look = answer_look(s, opened, choice, after, subdued);
    if active {
        let look = if is_decline && decline.is_none() {
            look.description(send::DECLINE_CHECK_SPOKEN)
        } else {
            look
        };
        look.on_press(move |s: &mut App, tx: &mut Tx| {
            send::option_clicked_as_drawn(s, index, decline.as_ref(), tx)
        })
    } else {
        look
    }
}

/// What the pressed answer says until its outcome is known. While the
/// computer's own window asks the person, that is what it waits for: that
/// window can be hidden behind this one, and "Sending" would then leave the
/// person waiting for nothing.
fn asks_here(s: &App, opened: &Opened, choice: &sheet::Choice<'_>) -> bool {
    match s.data.approvals.computer_of(&opened.id) {
        // The program that takes the answer here asks before it replies.
        None => choice.check.is_some(),
        // For another computer's card this app asks, to sign the answer: it
        // holds the envelope until the person is done.
        Some(_) => {
            choice.option.grant
                && s.panes
                    .ask_dialog
                    .fleet_paired_issued
                    .iter()
                    .any(|(_, issued)| {
                        let review = issued.review();
                        review.card() == opened.id && review.owner().opening == opened.serial()
                    })
        }
    }
}

/// How [`answer`] draws it, without its press: a row that is a button, numbered after the `after` answers
/// the card draws itself. `subdued` draws a decline in quiet ink in place of
/// the danger colour, below a card's own first answer.
pub(super) fn answer_look(
    s: &App,
    opened: &Opened,
    choice: sheet::Choice<'_>,
    after: usize,
    subdued: bool,
) -> El {
    let p = &s.palette;
    let option = choice.option;
    let index = choice.index;
    let danger = option.danger;
    let sending = matches!(choice.state, ChoiceState::Sending);
    let held = opened.approval_choice_feedback.filter(|_| sending);
    let under_way = if asks_here(s, opened, &choice) {
        computer_check::SHORT_WAITING
    } else {
        rules::SENDING_ANSWER
    };
    let named = held.is_some_and(|(wait, _)| !wait.words("", under_way).is_empty());
    let readied =
        matches!(choice.state, ChoiceState::Readied) || held.is_some_and(|(_, readied)| readied);
    let quiet = matches!(choice.state, ChoiceState::Quiet);
    let declined = matches!(choice.effect, Effect::Decline);
    let subdued = subdued && declined && !danger;
    let tone = match (subdued, danger || declined) {
        (true, _) => p.ink_2,
        (false, true) => p.danger,
        (false, false) => p.ink,
    };
    let sign = match choice.effect {
        _ if danger => &icons::TRIANGLE_ALERT,
        Effect::Grant => &icons::SHIELD_CHECK,
        Effect::Decline => &icons::CIRCLE_X,
        Effect::Other => &icons::CIRCLE_DASHED,
    };
    let place = if super::folds_choices(s, opened) {
        approval::place_of(&opened.taken, index)
    } else {
        index
    };
    let number = rules::option_number(place + after);
    let tag = rules::option_tag(option, readied);
    let note = rules::option_note(option);
    // A choice that waits says why in place of its detail. So does one that
    // gives a lasting permission: what gets signed stands there, never the
    // asking module's own words about it.
    let lasting = choice
        .lasting
        .as_ref()
        .filter(|under| under.reason || choice.wait.is_none());
    let under: Vec<&str> = match lasting {
        Some(under) => under.lines.iter().map(String::as_str).collect(),
        None => choice
            .wait
            .as_deref()
            .or(option.detail.as_deref())
            .into_iter()
            .collect(),
    };
    // Dimming the whole row would dim the reason it can't be pressed.
    let reason = quiet && lasting.is_some_and(|under| under.reason);
    // The check the press runs is said with the choice, before its key.
    let mut a11y = match choice.check {
        Some(check) => format!(
            "{}, {}, {number}",
            choice.label,
            computer_check::badge_spoken(check)
        ),
        None => format!("{}, {number}", choice.label),
    };
    for line in &under {
        let _ = write!(a11y, ", {line}");
    }
    if sending && (held.is_none() || named) {
        let _ = write!(a11y, ", {}", under_way);
    } else if quiet && !choice.unread {
        a11y.push_str(", unavailable");
    } else if let Some(tag) = tag.filter(|_| held.is_none()) {
        let _ = write!(a11y, ", {tag}");
    } else if option.grant
        && opened
            .secret
            .as_ref()
            .is_some_and(|field| field.text.is_empty())
    {
        a11y.push_str(", enter the requested text first");
    }
    let label_text = if sending && held.is_none() {
        under_way
    } else {
        &choice.label
    };
    let dimmed = |el: El| if reason { el.opacity(0.4) } else { el };
    let rule = if readied {
        if danger { p.ink } else { p.picked_rule_strong }
    } else if danger {
        p.danger.alpha(0.4)
    } else {
        p.rule
    };
    let title = answer_words(s, label_text, crate::ui::scale::ANSWER, tone)
        .key(format!("ask-option-{index}-label"));
    let title = if named {
        // A shorter status must not take away the room used by a wrapped
        // choice, or the next choice would move up while the answer is out.
        col()
            .min_w(0.)
            .child(title.opacity(0.).a11y_hidden())
            .child(
                answer_words(s, under_way, crate::ui::scale::ANSWER, tone)
                    .absolute(0., 0.)
                    .w_full()
                    .truncate(),
            )
    } else {
        title
    };
    let button = answer_box(p, rule)
        .key(send::option_key(index))
        .role("button")
        .label(a11y.clone())
        .focusable(!quiet && (!sending || held.is_some()))
        // Rune gives Return to a focused button only when it asks for it;
        // with the keyboard on an answer, Return answers as its number
        // key does.
        .press_on_return()
        .disabled(quiet || (sending && held.is_none()))
        .tab_index(if danger { 501 } else { 100 } + i32::try_from(index).unwrap_or(0))
        .hover_border(if readied {
            if danger { p.ink } else { p.picked_rule_strong }
        } else {
            p.rule_2
        })
        .cursor(crate::ui::hand_if(!(quiet || sending)))
        .child(if sending && held.is_none() {
            icon(&SENDING_RING, ANSWER_SIGN, p.ink_2)
        } else {
            dimmed(icon(
                sign,
                ANSWER_SIGN,
                if readied && !danger && !declined {
                    p.picked_mark
                } else if subdued {
                    p.ink_3
                } else if danger || declined {
                    p.danger
                } else {
                    p.ink_2
                },
            ))
        })
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .child(dimmed(title))
                .children(under.iter().enumerate().map(|(at, line)| {
                    let key = if at == 0 {
                        format!("ask-option-{index}-detail")
                    } else {
                        format!("ask-option-{index}-detail-{at}")
                    };
                    answer_words(s, line, SMALL, p.ink_2).key(key)
                })),
        )
        .children(
            choice
                .check
                .filter(|_| !sending || held.is_some())
                .map(|check| check_badge(check, p).key(format!("ask-option-{index}-check"))),
        )
        .children(
            note.filter(|_| !sending || held.is_some())
                .map(|note| answer_note(s, index, note)),
        )
        .children((note.is_none() && (!sending || held.is_some())).then(|| {
            let number = super::number(number, p);
            if quiet {
                number.opacity(0.).a11y_hidden()
            } else {
                number
            }
        }))
        // On the row's lower edge and outside its layout, as on a question's
        // options: beside the words it took their room, and a long answer
        // wrapped anew under the finger that was to press it again.
        .children(
            (readied && !sending)
                .then(|| parts::readied_edge(index, rules::readied_tag(option), danger, p)),
        );
    let button = if choice.unread {
        sight::quiet(button, &a11y)
    } else {
        button
    };
    if held.is_some() {
        crate::ui::action::dim_waiting(button)
    } else if quiet && !reason {
        button.opacity(0.4)
    } else {
        button
    }
}
