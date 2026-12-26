//! The media rule dialog: whom a rule is for, which media it covers, what
//! it does and, for an allowance, its amount, with a line under them that
//! says what the rule would do. Its choices are the shared record's
//! (`spending::media::editor`); this window keeps only the amount field's
//! text, the kind of target picked before its name, and why the last Done
//! held nothing. Done stages the rule and opens Review; Remove… stages its
//! removal; Cancel, Escape and the close button leave the draft as it was.
//! The Review blocks of media changes are drawn here too.

use alfonso_core::panes::spending::editors::Ticket;
use alfonso_core::panes::spending::media::editor::ModeChoice;
use alfonso_core::panes::spending::media::review::RuleReview;
use alfonso_core::panes::spending::media::view::{self, MODES, Who};
use alfonso_core::panes::spending::media::{COLLIDES, Covers, MediaKind, what, who};
use alfonso_core::panes::spending::{self as rules, review as words};
use rune::{El, TextEdit, Tx, col, el, row, text_input};

use super::super::{BODY_TAB, Foot, Frame, Ground, Head, Weight, form_button};
use crate::icons;
use crate::panes::analytics::budget_media;
use crate::panes::analytics::budget_media_edit as edit;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, BUDGETS_DIALOG, CONTROL_REGULAR, HEADING, PAGE, RADIUS_CARD, RADIUS_CONTROL, S4, S6, S8,
    S10, S12, S16, TEXT,
};

/// What window keeps of the media rule dialog it shows.
pub struct Form {
    /// The dialog the shared record opened, which every press names.
    pub(crate) ticket: Ticket,
    pub(crate) pane: u64,
    /// The kind of target Who's first menu shows, which an Alfonso, a
    /// project or a workspace keeps while its name isn't picked yet.
    pub(crate) who: Option<Who>,
    pub(crate) amount: TextEdit,
    /// Why the last Done or Remove… changed nothing.
    pub(crate) refused: Option<String>,
}

/// The dialog's controls.
pub(crate) const WHO_KIND: &str = "budget-media-who";
pub(crate) const WHO_NAME: &str = "budget-media-name";
pub(crate) const KIND: &str = "budget-media-kind";
pub(crate) const MODE: &str = "budget-media-mode";
pub(crate) const AMOUNT: &str = "budget-media-amount";
pub(crate) const DONE: &str = "budget-media-done";
pub(crate) const CANCEL: &str = "budget-media-cancel";
pub(crate) const REMOVE: &str = "budget-media-remove";

/// The width of a choice's label, beside it.
const LABEL_WIDTH: f32 = 100.;

fn words_in(value: impl Into<String>, style: rune::TextStyle, ink: rune::Color) -> El {
    rune::text(value.into()).font(style).color(ink)
}

/// A menu button's face: the choice in force, or that none is, and a
/// chevron.
fn face(s: &App, words: &str, chosen: bool) -> El {
    let p = &s.palette;
    row()
        .grow(1.)
        .min_w(0.)
        .h(CONTROL_REGULAR)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .child(
            words_in(words, BODY, if chosen { p.ink } else { p.ink_3 })
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 13., p.ink_3).a11y_hidden())
}

/// A menu button keyed `key`, spoken as its label and choice, whose press,
/// Return or Space opens its menu.
fn dropdown(
    s: &InWindow,
    key: &'static str,
    label: &str,
    shown: Option<String>,
    open: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(key));
    let spoken = format!("{label}: {}", shown.as_deref().unwrap_or(view::CHOOSE));
    crate::menu::trigger(
        face(s, shown.as_deref().unwrap_or(view::CHOOSE), shown.is_some())
            .key(key)
            .role("button")
            .label(spoken)
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| open(s, tx)),
        menu_open,
    )
}

/// One choice's line: its label, then its controls.
fn field(s: &App, label: &str, controls: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            words_in(label, TEXT, s.palette.ink_2)
                .w(LABEL_WIDTH)
                .a11y_hidden(),
        )
        .child(controls.grow(1.).min_w(0.))
}

/// Constrain the media allowance explanation to the space inside the
/// padding, so a long sentence wraps instead of running past the dialog.
fn info(s: &App, words: String) -> El {
    let p = &s.palette;
    el().w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .role("status")
        .label(words.clone())
        .child(
            col()
                .w_full()
                .min_w(0.)
                .child(words_in(words, TEXT, p.ink_2).min_w(0.).wrap()),
        )
}

/// Opens one of the dialog's menus under `key`: `choices` in order, the
/// one `checked` ticked, each picked through `pick`.
fn menu<T: Clone + 'static>(
    s: &mut App,
    tx: &mut Tx,
    key: &'static str,
    label: &'static str,
    choices: Vec<(T, String)>,
    checked: Option<usize>,
    pick: impl Fn(&mut App, T, &Tx) + Clone + 'static,
) {
    let items = choices
        .into_iter()
        .map(|(choice, words)| {
            let pick = pick.clone();
            crate::menu::Item::action(words, move |s, tx| {
                pick(s, choice, tx);
                tx.instant();
            })
        })
        .collect();
    crate::menu::Opened::new(key.into(), label, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// The choices the dialog opened with `ticket` shows now.
fn choices(
    s: &App,
    ticket: Ticket,
) -> Option<alfonso_core::panes::spending::media::editor::Choices> {
    edit_dialog(s, ticket).map(|dialog| dialog.choices.clone())
}

fn edit_dialog(
    s: &App,
    ticket: Ticket,
) -> Option<
    &alfonso_core::panes::spending::media::editor::MediaDialog<
        alfonso_core::panes::settings::review::Owner,
    >,
> {
    crate::panes::analytics::budget_edit::editors(s)
        .media()
        .filter(|dialog| dialog.ticket == ticket)
}

fn open_who(s: &mut App, ticket: Ticket, tx: &mut Tx) {
    let Some(form) = edit::form(s, tx.window_key(), ticket) else {
        return;
    };
    let checked = form
        .who
        .and_then(|who| Who::ALL.iter().position(|each| *each == who));
    let choices = Who::ALL
        .iter()
        .map(|who| (*who, who.words().to_owned()))
        .collect();
    menu(
        s,
        tx,
        WHO_KIND,
        view::WHO,
        choices,
        checked,
        move |s, who, tx| edit::pick_who(s, ticket, who, tx),
    );
}

fn open_name(s: &mut App, ticket: Ticket, tx: &mut Tx) {
    let Some(kind) = edit::form(s, tx.window_key(), ticket).and_then(|form| form.who) else {
        return;
    };
    let Some(current) = choices(s, ticket) else {
        return;
    };
    let people = budget_media::people(s);
    let roster = people.roster();
    let choices: Vec<_> = kind
        .listed(&roster)
        .iter()
        .map(|named| {
            let target = kind.target(&named.id);
            let name = who(&target, &roster);
            (target, name)
        })
        .collect();
    let checked = choices
        .iter()
        .position(|(target, _)| current.target.as_ref() == Some(target));
    menu(
        s,
        tx,
        WHO_NAME,
        view::WHO,
        choices,
        checked,
        move |s, target, tx| edit::pick(s, ticket, tx, |choices| choices.target = Some(target)),
    );
}

fn open_kind(s: &mut App, ticket: Ticket, tx: &mut Tx) {
    let Some(current) = choices(s, ticket) else {
        return;
    };
    let kinds: Vec<Covers> = std::iter::once(Covers::AllMedia)
        .chain(MediaKind::ALL.into_iter().map(Covers::Only))
        .collect();
    let checked = kinds
        .iter()
        .position(|covers| current.covers == Some(*covers));
    let choices = kinds
        .into_iter()
        .map(|covers| (covers, what(covers).to_owned()))
        .collect();
    menu(
        s,
        tx,
        KIND,
        view::MEDIA,
        choices,
        checked,
        move |s, covers, tx| edit::pick(s, ticket, tx, |choices| choices.covers = Some(covers)),
    );
}

fn open_mode(s: &mut App, ticket: Ticket, tx: &mut Tx) {
    let Some(current) = choices(s, ticket) else {
        return;
    };
    let checked = MODES.iter().position(|mode| current.mode == Some(*mode));
    let choices = MODES
        .iter()
        .map(|mode| (*mode, view::mode_words(*mode).to_owned()))
        .collect();
    menu(
        s,
        tx,
        MODE,
        view::RULE,
        choices,
        checked,
        move |s, mode, tx| edit::pick(s, ticket, tx, |choices| choices.mode = Some(mode)),
    );
}

/// The amount field, for an allowance.
fn amount_field(s: &InWindow, form: &Form) -> El {
    let p = &s.palette;
    let window = s.id();
    let ticket = form.ticket;
    let input = text_input(&form.amount, BODY)
        .key(AMOUNT)
        .label(view::AMOUNT_SPOKEN)
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| match &mut *s.windows.get_mut(window).dialog {
                Some(crate::dialog::Dialog::Budget(opened)) => match &mut **opened {
                    super::Opened::Media(form) if form.ticket == ticket => Some(&mut form.amount),
                    _ => None,
                },
                _ => None,
            })
        })
        .on_input_change(move |s: &mut App, _| {
            let text = match &*s.windows.get(window).dialog {
                Some(crate::dialog::Dialog::Budget(opened)) => match &**opened {
                    super::Opened::Media(form) if form.ticket == ticket => form.amount.text.clone(),
                    _ => return,
                },
                _ => return,
            };
            edit::typed(s, window, ticket, text);
        })
        .on_submit(move |s: &mut App, tx| edit::done(s, ticket, tx));
    row()
        .w_full()
        .min_w(0.)
        .h(CONTROL_REGULAR)
        .px(S8)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(input)
}

pub(super) fn draw(s: &InWindow, form: &Form) -> Frame {
    let p = &s.palette;
    let ticket = form.ticket;
    let dialog = edit_dialog(s, ticket);
    let editing = dialog.is_some_and(|dialog| dialog.rule.is_some());
    let title = if editing {
        view::EDIT_TITLE
    } else {
        view::ADD_TITLE
    };
    let mut body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .child(words_in(view::THIS_COMPUTER, TEXT, p.ink_3));
    if let Some(dialog) = dialog {
        let choices = &dialog.choices;
        let people = budget_media::people(s);
        let roster = people.roster();
        let kind = form.who.or(choices.target.as_ref().map(Who::of));
        let name = match (kind, &choices.target) {
            (Some(Who::Everyone) | None, _) => None,
            (Some(_), target) => Some(dropdown(
                s,
                WHO_NAME,
                view::WHO,
                target.as_ref().map(|target| who(target, &roster)),
                move |s, tx| open_name(s, ticket, tx),
            )),
        };
        let mode = choices.mode;
        body = body
            .child(field(
                s,
                view::WHO,
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(dropdown(
                        s,
                        WHO_KIND,
                        view::WHO,
                        kind.map(|kind| kind.words().to_owned()),
                        move |s, tx| open_who(s, ticket, tx),
                    ))
                    .children(name),
            ))
            .child(field(
                s,
                view::MEDIA,
                dropdown(
                    s,
                    KIND,
                    view::MEDIA,
                    choices.covers.map(|covers| what(covers).to_owned()),
                    move |s, tx| open_kind(s, ticket, tx),
                ),
            ))
            .child(field(
                s,
                view::RULE,
                dropdown(
                    s,
                    MODE,
                    view::RULE,
                    mode.map(|mode| view::mode_words(mode).to_owned()),
                    move |s, tx| open_mode(s, ticket, tx),
                ),
            ))
            .children(
                mode.filter(|mode| *mode != ModeChoice::Ask)
                    .map(|_| field(s, view::AMOUNT, amount_field(s, form))),
            );
        let collides =
            crate::panes::analytics::budget_edit::editors(s).media_collides(&s.data.settings);
        let note = if collides {
            Some(COLLIDES.to_owned())
        } else {
            view::note(
                choices,
                dialog.rule.as_deref(),
                budget_media::saved(s).as_ref(),
                budget_media::reported(s),
                &roster,
            )
        };
        body = body.children(note.map(|note| info(s, note)));
    }
    body = body.children(form.refused.as_deref().map(|why| {
        words_in(why, TEXT, p.danger)
            .role("status")
            .label(why)
            .min_w(0.)
            .wrap()
    }));
    let mut foot = Foot::new([]);
    foot.cancel = true;
    if editing {
        foot.leading = Some(form_button(
            s,
            REMOVE,
            view::REMOVE,
            Weight::PlainDanger,
            move |s, tx| edit::remove(s, ticket, tx),
        ));
    }
    foot.actions.push(form_button(
        s,
        CANCEL,
        words::CANCEL,
        Weight::Plain,
        move |s, tx| {
            // A press from this dialog while another covers it closes
            // nothing.
            if edit::form(s, tx.window_key(), ticket).is_some() {
                crate::dialog::close(s, tx);
            }
        },
    ));
    foot.actions.push(form_button(
        s,
        DONE,
        rules::DONE,
        Weight::Primary,
        move |s, tx| edit::done(s, ticket, tx),
    ));
    Frame {
        width: BUDGETS_DIALOG,
        label: title.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

/// One media rule a review changes: where it sits, whom and what it is
/// for, its Current and New terms side by side, and what the change means.
pub(super) fn review_block(s: &App, rule: &RuleReview) -> El {
    let p = &s.palette;
    let side = |label: &str, value: &str| {
        col()
            .grow(1.)
            .min_w(0.)
            .gap(S4)
            .child(words_in(label, TEXT, p.ink_3))
            .child(words_in(value, PAGE, p.ink).min_w(0.).wrap())
    };
    let place = format!("{} \u{b7} {}", view::SECTION, view::THIS_COMPUTER);
    let effect = rule.consequences.join(" ");
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .role("text")
                .label(format!(
                    "{place}. {}. {}: {}. {}: {}.",
                    rule.title,
                    words::CURRENT,
                    rule.current,
                    words::NEW,
                    rule.new
                ))
                .child(
                    words_in(place, TEXT, p.ink_3)
                        .min_w(0.)
                        .wrap()
                        .a11y_hidden(),
                )
                .child(
                    words_in(&rule.title, HEADING, p.ink)
                        .role("heading")
                        .min_w(0.)
                        .wrap(),
                )
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S16)
                        .a11y_hidden()
                        .child(side(words::CURRENT, &rule.current))
                        .child(side(words::NEW, &rule.new)),
                ),
        )
        .children((!effect.is_empty()).then(|| info(s, effect)))
}
