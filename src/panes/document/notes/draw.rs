//! The notes margin, its cards and its selection bar.

use alfonso_core::panes::document::{
    self,
    notes::{
        self as rules, Card, Flavor, Standing,
        sending::{self, Tone},
    },
};
use alfonso_core::panes::review_send;
use alfonso_core::spoken;
use alfonso_core::wire::notes::Item;
use alfonso_core::wire::reviews::ReplyDraft;
use rune::{Color, El, TextStyle, Tx, auto_grow, col, row, text_input};
use rune_kit::markdown::Highlight;

use super::super::MarkdownCache;
use super::super::draw::button;
use super::quote::Quotes;
use super::{
    DrawnSend, Editing, Origin, REPLY_FIELD, Replying, SEND, View, add_reply, close_reply, edit,
    edit_reply, edited, keep, key, mark, open_reply, remove, remove_reply, selected, shown_mut,
    start, unmark,
};
use crate::state::InWindow;
use crate::ui::scale::{RADIUS_CONTROL, S2, S4, S6, S8, S10, S12};
use crate::{
    dialog::{Foot, FootAction, Weight, foot_action, line_width},
    palette::Palette,
    panes::{LINE_HEIGHT, reader::words},
    state::App,
    ui::{REGULAR, SEMIBOLD, label},
};

const PAD: f32 = 14.;
const MARGIN: &str = "notes-margin";
const SCROLL: &str = "reader-markdown";

fn colour(flavor: &Flavor, p: &Palette) -> Color {
    match flavor {
        Flavor::Comment => p.ink,
        Flavor::Question => p.warn,
        Flavor::Change => p.ok,
        Flavor::Other(_) => p.ink_3,
    }
}

fn highlight_key(view: &View, tag: u64) -> String {
    format!("{}-passage-{tag}", view.root)
}

fn card_key(card: &Card) -> String {
    format!("note-{}", card.id)
}

pub(in crate::panes::document) fn panels(
    s: &InWindow,
    view: &View,
    (source, formatted, cache): (&str, &str, &MarkdownCache),
    width: f32,
    scroll: El,
    foot: Option<&mut Option<sending::Footer>>,
    markdown: impl FnOnce(Vec<(std::ops::Range<usize>, Highlight)>, String) -> El,
) -> El {
    let notes = view
        .sample_notes
        .as_ref()
        .or_else(|| s.drafts.notes(&view.key));
    let activity = &s.documents.notes.activity;
    let sending = activity.sending(&view.key);
    let review = view.review(activity);
    let detail = review.and_then(|id| s.data.reviews.by_id.get(id)?.detail.as_ref());
    let cards = rules::cards(&view.subject, source, notes, sending, detail);
    let p = &s.palette;
    let mut marks: Vec<_> = cards
        .iter()
        .filter_map(|card| {
            let range = card.found.clone()?;
            let ink = colour(&card.flavor, p);
            let mark = Highlight::new().key(highlight_key(view, card.tag));
            let mut mark = if card.is_draft() {
                mark.underline_dashed(ink)
            } else {
                mark.underline(ink)
            };
            if view.lit == Some(card.tag) {
                mark = mark.bg(ink.alpha(0.12));
            }
            Some((range, mark))
        })
        .collect();
    if let Some(range) = view.sample_selection.clone() {
        marks.push((
            range,
            Highlight::new()
                .bg(p.ink.alpha(0.25))
                .pad(0.)
                .radius(0.)
                .key("sample-note-selection"),
        ));
    }
    let md = markdown(marks, view.root.clone())
        .on_selection_change(selected)
        .on_pointer_move_local(move |s: &mut App, point, tx| {
            if let Some(view) = shown_mut(s, tx.window_key()) {
                view.pointer = Some([point.window_x, point.window_y]);
            }
            tx.live_only();
        });
    let beside = document::notes_beside(width);
    let margin = margin(s, view, &cards, beside, formatted, cache);
    let panels = if beside {
        row()
            .w_full()
            .min_w(0.)
            .min_h(rune::memo::layout_size(SCROLL).map_or(0., |size| size[1]))
            .child(md.grow(1.).shrink())
            .child(margin.w(document::NOTES_MARGIN))
    } else {
        col()
            .w_full()
            .min_w(0.)
            .child(md.w_full())
            .child(margin.w_full())
    };
    let footer = sending::footer(
        notes,
        review,
        cards.is_empty(),
        sending,
        activity.last(&view.key, notes),
        &view.addressee,
        s.zone(),
    );
    let footer = if let Some(foot) = foot {
        *foot = Some(footer);
        None
    } else {
        Some(draw_footer(
            s,
            footer,
            drawn_send(s, view),
            view.selection_error,
            width,
        ))
    };
    let scroll = if view.sample_scroll {
        scroll.on_mount(|_: &mut App, tx| {
            tx.instant();
            tx.scroll_into_view("note-d:d3");
        })
    } else {
        scroll
    };
    col()
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .child(scroll.child(panels))
        .children(footer)
        .children(
            view.bar
                .or_else(|| {
                    view.sample_selection.as_ref()?;
                    rune::memo::window_layout("sample-note-selection")
                        .map(|[x, y, w, h]| [x + w / 2., y + h])
                })
                .map(|at| toolbar(s, at, width)),
        )
}

fn margin(
    s: &InWindow,
    view: &View,
    cards: &[Card],
    beside: bool,
    formatted: &str,
    cache: &MarkdownCache,
) -> El {
    let p = &s.palette;
    let mut margin = col()
        .key(MARGIN)
        .min_w(0.)
        .fill(p.sheet_2)
        .min_h(60.)
        .border_sides(
            if beside {
                [0., 0., 0., 1.]
            } else {
                [1., 0., 0., 0.]
            },
            p.rule,
        )
        .border_layout();
    if cards.is_empty() {
        return margin.padding(PAD).pt(18.).child(
            label(document::NOTES_HINT, 12., REGULAR, p.ink_3)
                .font(TextStyle::new(12., REGULAR).lh(18.))
                .wrap(),
        );
    }
    let quotes = cards
        .iter()
        .any(|card| card.found.is_some())
        .then(|| Quotes::new(formatted, cache.get(formatted)));
    let draw = |card: &Card| {
        let quote = quotes
            .as_ref()
            .and_then(|quotes| quotes.passage(card.found.as_ref()?));
        draw_card(s, view, card, quote.as_deref())
    };
    if !beside {
        return margin
            .padding(S12)
            .gap(rules::CARD_GAP)
            .children(cards.iter().map(|card| draw(card).w_full()));
    }
    let origin = rune::memo::layout(MARGIN).map(|[_, top, ..]| top);
    let mut next = rules::CARD_TOP;
    for card in cards {
        let anchor = rune::memo::layout(&highlight_key(view, card.tag))
            .zip(origin)
            .map(|([_, top, ..], origin)| top - origin);
        let top = rules::card_top(anchor, next);
        let height = rune::memo::layout_size(&card_key(card)).map(|size| size[1]);
        next = rules::next_card(top, height);
        margin = margin.child(draw(card).pin(Some(12.), Some(top), Some(12.), None));
    }
    margin.min_h(next + 60.)
}

fn toolbar(s: &App, at: [f32; 2], width: f32) -> El {
    let p = &s.palette;
    let [x, y, ..] = rune::memo::window_layout(SCROLL).unwrap_or([0.; 4]);
    let [left, top] = if at == [0., 0.] {
        [48., 6.]
    } else {
        [
            (at[0] - x - 150.).clamp(0., (width - 300.).max(0.)),
            (at[1] - y - 48.).max(0.),
        ]
    };
    row()
        .key("note-bar")
        .absolute(left, top)
        // Over the document and its footer, and under a dialog or menu
        // opened over the reader.
        .paint_order(1)
        .keeps_text_selection()
        .padding(3.)
        .radius(9.)
        .fill(p.ink)
        .children(rules::CHOICES.map(|choice| {
            row()
                .key(format!("bar-{}", choice.key))
                .role("button")
                .label(choice.label)
                .focusable(true)
                .keyboard_focus_only()
                .cursor(rune::Cursor::Pointer)
                .center_y()
                .gap(S4)
                .px(9.)
                .py(5.)
                .radius(7.)
                .hover_fill(p.sheet.alpha(0.14))
                .child(words(choice.label, 12., SEMIBOLD, p.sheet))
                .child(words(choice.key, 12., REGULAR, p.sheet.alpha(0.55)))
                .on_press(move |s: &mut App, tx: &mut Tx| start(s, choice.kind, tx))
        }))
}

fn draw_footer(
    s: &App,
    footer: sending::Footer,
    drawn: DrawnSend,
    selection_error: Option<&str>,
    width: f32,
) -> El {
    let p = &s.palette;
    let sending::Footer {
        count,
        line,
        tone,
        enabled,
        label,
    } = footer;
    let ink = result_ink(p, tone);
    let line = selection_error.map_or((&line[..], ink), |words| (words, p.danger));
    row()
        .key("notes-footer")
        .w_full()
        .px(PAD)
        .py(S10)
        .gap(S8)
        .center_y()
        .justify_between()
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(
            words(count, 12.5, REGULAR, p.ink_2)
                .key("notes-count")
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children((!line.0.is_empty()).then(|| {
            words(line.0, 12., REGULAR, line.1)
                .key("notes-result")
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate()
        }))
        .child({
            let most = (width * 0.55).max(250.);
            let parent = drawn.key(SEND);
            let button = button(s, SEND, &label, None)
                .min_w(0.)
                .shrink()
                .max_w(most)
                .fill(if enabled {
                    p.main_fill
                } else {
                    p.main_fill.alpha(0.3)
                })
                .hover_fill(p.main_fill)
                .disabled(!enabled)
                .cursor(crate::ui::hand_if(enabled))
                .child(
                    words(label, 12.5, SEMIBOLD, p.main_ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .on_press(move |s: &mut App, tx: &mut Tx| drawn.press(s, tx, SEND));
            row()
                .key(parent)
                .min_w(0.)
                .shrink()
                .max_w(most)
                .child(button)
        })
}

fn result_ink(p: &Palette, tone: Tone) -> Color {
    match tone {
        Tone::Plain => p.ink_3,
        Tone::Refused => p.danger,
        Tone::Unknown => p.page_warning,
    }
}

/// The margin's Send as drawn for `view`'s drafts now.
fn drawn_send(s: &App, view: &View) -> DrawnSend {
    let origin = Origin::Margin {
        serial: view.serial,
    };
    let review = s.documents.notes.activity.review(&view.key);
    DrawnSend::of(s, origin, &view.key, view.from.as_ref(), review)
}

pub(in crate::panes::document) fn frame_footer(
    s: &App,
    foot: &mut Foot,
    view: &View,
    footer: sending::Footer,
    width: f32,
) {
    let p = &s.palette;
    let sending::Footer {
        count,
        line,
        tone,
        enabled,
        label,
    } = footer;
    let (line, ink) = view
        .selection_error
        .map_or((line.as_str(), result_ink(p, tone)), |line| {
            (line, p.danger)
        });
    let count_width = line_width(&count, 12.5, 16., REGULAR);
    let result_width = if line.is_empty() {
        0.
    } else {
        line_width(line, 12., 16., REGULAR) + 8.
    };
    // Keep the count legible and let a long send result give way first.
    let status_limit = (width - 380.).max(width * 0.30);
    let status_width = (count_width + result_width).min(status_limit);
    let count_width = count_width.min(status_width);
    let status = row()
        .key("notes-footer")
        .w(status_width)
        .gap(S8)
        .center_y()
        .child(
            words(count, 12.5, REGULAR, p.ink_2)
                .key("notes-count")
                .w(count_width)
                .min_w(count_width)
                .truncate(),
        )
        .children((!line.is_empty()).then(|| {
            words(line, 12., REGULAR, ink)
                .key("notes-result")
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate()
        }));
    foot.actions.push(FootAction::fixed(status, status_width));
    let drawn = drawn_send(s, view);
    let parent = drawn.key(SEND);
    foot.actions.push(
        foot_action(s, SEND, &label, Weight::Primary).bind(|button| {
            let button = button
                .fill(if enabled {
                    p.main_fill
                } else {
                    p.main_fill.alpha(0.3)
                })
                .cursor(crate::ui::hand_if(enabled))
                .focusable(true)
                .keyboard_focus_only()
                .disabled(!enabled)
                .on_press(move |s: &mut App, tx: &mut Tx| drawn.press(s, tx, SEND));
            row().key(parent).child(button)
        }),
    );
}

fn draw_card(s: &InWindow, view: &View, card: &Card, rendered_quote: Option<&str>) -> El {
    let p = &s.palette;
    let ink = colour(&card.flavor, p);
    let tag = card.tag;
    let lit = view.lit == Some(tag);
    let editing = view
        .editing
        .as_ref()
        .filter(|editing| card.draft_actions() && card.client_id() == Some(editing.id.as_str()));
    let chip = words(
        card.flavor.label().to_uppercase(),
        10.5,
        SEMIBOLD,
        p.in_words(ink),
    )
    .nowrap()
    .px(S6)
    .py(S2)
    .radius(5.)
    .fill(ink.alpha(0.12));
    let quote = rendered_quote.or(card.quote.as_deref());
    let status = card.status();
    let whole_draft = status == "Draft";
    let state = words(status, 11., REGULAR, p.ink_3).min_w(0.);
    let head = row()
        .center_y()
        .min_w(0.)
        .w_full()
        .gap(S6)
        .mb(6.)
        .child(chip)
        .child(if whole_draft {
            state.nowrap().shrink_by(0.)
        } else {
            state.shrink().truncate()
        })
        .child(rune::el().grow(1.));
    let mut actions = row().gap(S6).shrink_by(0.);
    if card.draft_actions()
        && let Some(id) = card.client_id()
    {
        // The note's own words tell its buttons from the other notes'; one
        // that has none goes by the words it is about.
        let about = [Some(card.text.as_str()), quote]
            .into_iter()
            .flatten()
            .find(|words| !words.trim().is_empty())
            .unwrap_or_default();
        let owned = id.to_owned();
        if editing.is_none() {
            actions = actions.child(
                button(
                    s,
                    format!("edit-{}", card.id),
                    &spoken::about_text(rules::EDIT_DRAFT, about, sentences::Language::English),
                    Some(rules::EDIT_DRAFT),
                )
                .on_press(move |s: &mut App, tx: &mut Tx| edit(s, &owned, tx)),
            );
        }
        let owned = id.to_owned();
        actions = actions.child(
            button(
                s,
                format!("remove-{}", card.id),
                &spoken::about_text(rules::REMOVE_DRAFT, about, sentences::Language::English),
                Some(rules::REMOVE_DRAFT),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| remove(s, &owned, tx)),
        );
    }
    let head = if whole_draft {
        head.flex_wrap().justify_end()
    } else {
        head
    };
    col()
        .key(card_key(card))
        .min_w(0.)
        .padding(S10)
        .pt(9.)
        .radius(9.)
        .fill(p.sheet)
        .border(1., if lit { ink.alpha(0.5) } else { p.rule })
        .border_layout()
        .on_hover_change(move |s: &mut App, over, tx| {
            if let Some(view) = shown_mut(s, tx.window_key()) {
                let was = view.lit;
                if over {
                    view.lit = Some(tag);
                } else if was == Some(tag) {
                    view.lit = None;
                }
                if was == view.lit {
                    tx.live_only();
                }
            }
        })
        .child(head.child(actions))
        .children(card.shown_quote(editing.is_some()).map(|quoted| {
            let quote = words(rendered_quote.unwrap_or(quoted), 12., REGULAR, p.ink_2)
                .font(TextStyle::new(12., REGULAR).lh(17.))
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
                .max_lines(2)
                .mb(6.)
                .pl(7.);
            if card.quote.is_some() {
                quote.border_sides([0., 0., 0., 3.], p.rule).border_layout()
            } else {
                quote
            }
        }))
        .child(editing.map_or_else(
            || reading(s, view, card, quote),
            |editing| fields(s, card, editing),
        ))
}

fn fields(s: &InWindow, card: &Card, editing: &Editing) -> El {
    let window = s.id();
    let p = &s.palette;
    let Standing::Draft { .. } = card.standing else {
        return col();
    };
    let Some((view, _)) = super::shown(s, s.id()) else {
        return col();
    };
    let Some(draft) = s.drafts.notes(&view.key).and_then(|notes| {
        notes
            .drafts
            .iter()
            .find(|draft| draft.client_id == editing.id)
    }) else {
        return col();
    };
    // A voice message records in place of the note's words, and its
    // microphone stands beside Keep.
    let spot = super::voice_spot(s, view, editing);
    let keys = spot.clone();
    let spec = rules::fields(draft.kind);
    let caption = |words_shown| words(words_shown, 11., REGULAR, p.ink_3).mt(6.).mb(3.);
    let field =
        |edit: &rune::TextEdit, id: &'static str, label: &'static str, rows: (usize, usize)| {
            let input = text_input(edit, TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
                .key(id)
                .w_full()
                .min_w(0.)
                .label(label)
                .color(p.ink)
                .wrap_anywhere()
                .placeholder(if id == "note-text" { label } else { "" }, p.ink_3)
                .caret(p.ink, p.text_selection)
                .on_edit(move |s: &mut App| {
                    s.editor_or_spare(|s| {
                        let edit = shown_mut(s, window)?.editing.as_mut()?;
                        if id == "note-text" {
                            Some(&mut edit.text)
                        } else {
                            edit.replacement.as_mut()
                        }
                    })
                })
                .on_input_change(move |s: &mut App, tx| edited(s, tx.window_key()));
            col()
                .w_full()
                .min_w(0.)
                .padding(S6)
                .radius(RADIUS_CONTROL)
                .border(1., p.rule_2)
                .border_layout()
                .focus_visible_within_ring(2., 0., p.ink_4)
                .role("textbox")
                .child(auto_grow(input, rows.0, rows.1))
        };
    col()
        .key("note-fields")
        .w_full()
        .min_w(0.)
        .on_focus_within_change(move |s: &mut App, writing, tx| {
            if matches!(
                *s.windows.get(tx.window_key()).dialog,
                Some(crate::dialog::Dialog::Document(_))
            ) && super::shown(s, tx.window_key())
                .is_some_and(|(view, _)| view.writing != writing)
                && let Some(view) = shown_mut(s, tx.window_key())
            {
                view.writing = writing;
            } else {
                tx.live_only();
            }
        })
        // The strip's Return and Esc come before the note's own, and
        // ⌘⇧M records where the note offers a voice message.
        .on_key_preview(move |s: &mut App, ev, tx| {
            if crate::voice::strip_key(s, &keys.at, ev, tx) {
                return true;
            }
            if crate::voice::start_chord(ev) && crate::voice::offered(s, &keys) {
                if !tx.key_repeat() {
                    crate::voice::press(s, &keys, tx);
                }
                return true;
            }
            key(s, ev, tx)
        })
        .children(
            editing
                .replacement
                .as_ref()
                .zip(spec.replacement)
                .map(|(edit, spec)| {
                    col()
                        .w_full()
                        .min_w(0.)
                        .child(caption(spec.replacement))
                        .child(field(edit, "note-replacement", spec.replacement, (1, 6)))
                        .child(caption(spec.note))
                }),
        )
        .child(match crate::voice::strip(s, &spot) {
            Some(strip) => strip,
            None => field(&editing.text, "note-text", spec.placeholder, (2, 8)),
        })
        .child(
            row()
                .justify_end()
                .gap(S6)
                .center_y()
                .mt(7.)
                .children(crate::voice::microphone(s, &spot, 26.))
                .child(
                    button(
                        s,
                        format!("keep-{}", card.id),
                        rules::KEEP_DRAFT,
                        Some(rules::KEEP_DRAFT),
                    )
                    .on_press(keep),
                ),
        )
}

fn reading(s: &InWindow, view: &View, card: &Card, quote: Option<&str>) -> El {
    let p = &s.palette;
    let mut body = col().w_full().min_w(0.).gap(S4);
    if card.flavor == Flavor::Change {
        let small = TextStyle::new(12.5, REGULAR).lh(18.);
        body = body.child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .gap(S4)
                .children(quote.map(|quote| {
                    rune::text(quote.to_owned())
                        .font(small)
                        .color(p.ink_3)
                        .max_w(document::NOTES_MARGIN - 48.)
                        .wrap_anywhere()
                        .strike(0, quote.len(), None)
                }))
                .child(words("\u{2192}", 12.5, REGULAR, p.ink_3))
                .child(
                    words(
                        card.replacement.as_deref().unwrap_or_default(),
                        12.5,
                        REGULAR,
                        colour(&card.flavor, p),
                    )
                    .max_w(document::NOTES_MARGIN - 48.)
                    .wrap_anywhere(),
                ),
        );
    }
    if !card.text.trim().is_empty() {
        body = body.child(
            words(&card.text, 13., REGULAR, p.ink)
                .font(TextStyle::new(13., REGULAR).lh(19.))
                .wrap_anywhere(),
        );
    }
    if let Standing::Sent { review, note, .. } = &card.standing {
        for reply in &note.replies {
            body = body.child(
                col()
                    .w_full()
                    .min_w(0.)
                    .mt(3.)
                    .pt(7.)
                    .gap(S2)
                    .border_sides([1., 0., 0., 0.], p.rule)
                    .border_layout()
                    .child(
                        words(
                            rules::reply_author(reply.agent, &view.addressee),
                            12.5,
                            SEMIBOLD,
                            p.ink,
                        )
                        .wrap_anywhere(),
                    )
                    .child(
                        words(&reply.text, 12.5, REGULAR, p.ink_2)
                            .font(TextStyle::new(12.5, REGULAR).lh(18.))
                            .wrap_anywhere(),
                    ),
            );
        }
        let notes = view
            .sample_notes
            .as_ref()
            .or_else(|| s.drafts.notes(&view.key));
        let refused = notes.and_then(|notes| notes.refused(review));
        for reply in notes
            .into_iter()
            .flat_map(|notes| notes.replies_on(review, &note.id))
        {
            let locked = notes.is_some_and(|notes| notes.reply_in_flight(&reply.id));
            let removed = refused == Some(&Item::Removed(reply.id.clone()));
            body = body.child(draft_reply(s, reply, locked, removed));
        }
        if let Some(notes) = notes
            && let Some(Item::Mark(marked)) = refused
            && *marked == note.id
            && notes.mark_on(review, &note.id).is_some()
        {
            body = body
                .child(words(review_send::MARK_REFUSED, 12., REGULAR, p.danger).wrap_anywhere());
        }
        let replying = view
            .replying
            .as_ref()
            .filter(|replying| replying.review == *review && replying.note == note.id);
        body = match replying {
            Some(replying) => body.child(reply_field(s, replying)),
            None => {
                let mark = notes.and_then(|notes| {
                    Some((
                        notes.mark_on(review, &note.id)?,
                        notes.mark_in_flight(review, &note.id),
                    ))
                });
                body.child(sent_actions(s, review, note, mark))
            }
        };
    }
    body
}

/// A reply the person wrote in a sent note's thread that waits to be sent,
/// with Edit and Delete until its round is on its way, and why the last
/// round was refused for it.
fn draft_reply(s: &InWindow, reply: &ReplyDraft, locked: bool, removed: bool) -> El {
    let p = &s.palette;
    let mut head = row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .center_y()
        .child(words(review_send::YOU, 12.5, SEMIBOLD, p.ink).nowrap())
        .child(words(review_send::NOT_SENT, 11., REGULAR, p.ink_3).nowrap())
        .child(rune::el().grow(1.));
    if !locked {
        let (id, text) = (reply.id.clone(), reply.text.clone());
        head = head.child(
            button(
                s,
                format!("edit-{}", reply.id),
                &spoken::about_text(review_send::EDIT, &reply.text, sentences::Language::English),
                Some(review_send::EDIT),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| edit_reply(s, &id, &text, tx)),
        );
        let id = reply.id.clone();
        head = head.child(
            button(
                s,
                format!("delete-{}", reply.id),
                &spoken::about_text(
                    review_send::DELETE,
                    &reply.text,
                    sentences::Language::English,
                ),
                Some(review_send::DELETE),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| remove_reply(s, &id, tx)),
        );
    }
    col()
        .key(format!("draft-reply-{}", reply.id))
        .w_full()
        .min_w(0.)
        .mt(3.)
        .pt(7.)
        .gap(S2)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(head)
        .child(
            words(&reply.text, 12.5, REGULAR, p.ink_2)
                .font(TextStyle::new(12.5, REGULAR).lh(18.))
                .wrap_anywhere(),
        )
        .children(
            removed
                .then(|| words(review_send::REPLY_REMOVED, 12., REGULAR, p.danger).wrap_anywhere()),
        )
}

/// The field that writes a reply under a sent note, then Add reply and
/// Cancel. Escape cancels without adding it to the drafts.
fn reply_field(s: &InWindow, replying: &Replying) -> El {
    let window = s.id();
    let p = &s.palette;
    let input = text_input(
        &replying.text,
        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
    )
    .key(REPLY_FIELD)
    .w_full()
    .min_w(0.)
    .label(review_send::REPLY_PLACEHOLDER)
    .placeholder(review_send::REPLY_PLACEHOLDER, p.ink_3)
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .wrap_anywhere();
    let input = crate::chat::composer::message_input(
        input,
        move |s| {
            s.editor_or_spare(|s| {
                let replying = shown_mut(s, window)?.replying.as_mut()?;
                Some(&mut replying.text)
            })
        },
        |_, _| {},
        add_reply,
    );
    col()
        .w_full()
        .min_w(0.)
        .mt(7.)
        .gap(7.)
        .on_key_preview(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
            if matches!(ev.key, rune::Key::Escape) {
                close_reply(s, tx);
                return true;
            }
            false
        })
        .child(
            col()
                .w_full()
                .min_w(0.)
                .padding(S6)
                .radius(RADIUS_CONTROL)
                .border(1., p.rule_2)
                .border_layout()
                .focus_visible_within_ring(2., 0., p.ink_4)
                .role("textbox")
                .child(auto_grow(input, 1, 6)),
        )
        .child(
            row()
                .justify_end()
                .gap(S6)
                .child(
                    button(
                        s,
                        "reply-cancel",
                        review_send::CANCEL,
                        Some(review_send::CANCEL),
                    )
                    .on_press(close_reply),
                )
                .child(
                    button(
                        s,
                        "reply-add",
                        review_send::ADD_REPLY,
                        Some(review_send::ADD_REPLY),
                    )
                    .on_press(add_reply),
                ),
        )
        .child(
            row().gap(S6).flex_wrap().children(
                crate::chat::composer::message_hints(s, review_send::ADD_REPLY)
                    .map(|hint| crate::dialog::hint_line(s, hint)),
            ),
        )
}

/// A sent note's Reply, and its state control: Done or Open again, or Undo
/// while a state the person gave it waits to be sent.
fn sent_actions(
    s: &App,
    review: &str,
    note: &alfonso_core::wire::reviews::Note,
    waiting: Option<(&alfonso_core::wire::reviews::Mark, bool)>,
) -> El {
    // Every note has these buttons, so each says which note it is on.
    let named = |words: &str| spoken::about_text(words, &note.text, sentences::Language::English);
    let open = format!("reply-{}", note.id);
    let (reply_review, reply_note) = (review.to_owned(), note.id.clone());
    let control = format!("state-{}", note.id);
    let (state_review, state_note) = (review.to_owned(), note.id.clone());
    let state = match waiting {
        Some((_, true)) => None,
        Some((_, false)) => Some(
            button(
                s,
                control,
                &named(review_send::UNDO),
                Some(review_send::UNDO),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| unmark(s, &state_review, &state_note, tx)),
        ),
        None => {
            let (words, state) = rules::sent_action(note);
            Some(button(s, control, &named(words), Some(words)).on_press(
                move |s: &mut App, tx: &mut Tx| mark(s, &state_review, &state_note, state, tx),
            ))
        }
    };
    row()
        .w_full()
        .min_w(0.)
        .justify_end()
        .gap(S6)
        .mt(7.)
        .children(waiting.is_none().then(|| {
            button(s, open.clone(), &named(rules::REPLY), Some(rules::REPLY)).on_press(
                move |s: &mut App, tx: &mut Tx| {
                    if s.press_kind(&open, tx) != alfonso_core::gate::Press::Refused {
                        open_reply(s, &reply_review, &reply_note, tx);
                    }
                },
            )
        }))
        .children(state)
}
