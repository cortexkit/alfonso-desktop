use alfonso_core::panes::computers::desktop::Mark;
use rune::{El, Phase, TextStyle, Tx, col, row, text};

use super::*;
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head};
use crate::icons::CHEVRON_DOWN;
use crate::ui::action::{self, Weight};
use crate::ui::scale::{
    BORDER_LINE, CONTROL_REGULAR, CONTROL_SMALL, DEVICE_REMOVAL_WIDTH, FOOT_ACTION_MAX,
    RADIUS_CARD, RADIUS_CONTROL, S2, S8, S10, S12, S16, TITLE,
};

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let body = col().w_full().min_w(0.).padding(S16).gap(S12);
    let flow = followed(s, opened.device());
    let (title, body, buttons) = if opened.unpair_phone {
        let target = opened.device().to_owned();
        let epoch = s.data.sign_ins_transport_epoch;
        let cancel = fixed(
            s,
            "Cancel",
            "device-removal-unpair-cancel",
            Weight::Plain,
            |s, tx| {
                let window = s.windows.id_of(tx.window_key());
                if let Some(o) = opened_mut(s, window) {
                    o.unpair_phone = false;
                }
                crate::ui::focus_when_shown(tx, "device-removal-unpair");
                tx.instant();
            },
        );
        let unpair = fixed(
            s,
            "Unpair",
            "device-removal-unpair-confirm",
            Weight::Danger,
            move |s, tx| send_unpair_phone(s, &target, epoch, tx),
        );
        (
            format!("Unpair {}?", opened.device.name),
            body.child(paragraph("It can’t reach this computer any more.", p.ink_2)),
            vec![cancel, unpair],
        )
    } else if let Some(id) = opened.checklist.as_deref() {
        let label = if flow.is_some() { "Back" } else { "Done" };
        let (_, width) = action::draw(p, label, Weight::Plain, Size::Form, None, FOOT_ACTION_MAX);
        let back = pressable(
            action::button(p, label, Weight::Plain, Size::Form, true)
                .key("account-removal-checklist-back")
                .tab_index(BODY_TAB),
            super::checklist::back,
        );
        (
            alfonso_core::panes::computers::removal::flow::checklist::TITLE.into(),
            body.children(super::checklist::contents(s, id)),
            vec![FootAction::fixed(back, width)],
        )
    } else if opened.asks {
        let messages = if opened.sample_messages.is_empty() {
            lost_messages(s, opened.device())
        } else {
            opened.sample_messages.clone()
        };
        let question = words::question(
            &opened.device,
            source::check_id(s, opened.device()).is_some(),
            &messages,
            opened.leaves_backup,
        );
        let notice = flow.and_then(|flow| {
            let command = format!("ck app open {}", alfonso_core::setup::open_app::APP);
            words::start_error(flow, rules::way_words(opened.way), &command, s.zone())
        });
        let notice = if opened.save_failed {
            Some("Something went wrong, and nothing was removed. Start again.".into())
        } else {
            notice
        };
        let lost = (!question.lost.is_empty()).then(|| {
            warning(
                s,
                col()
                    .min_w(0.)
                    .gap(S4)
                    .child(heading("Lost if you remove it", p))
                    .children(question.lost.into_iter().map(|line| {
                        text(line)
                            .font(QUESTION)
                            .color(p.ink_2)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    })),
            )
        });
        let body = body
            .child(paragraph(question.lead, p.ink_2))
            .child(points("What it loses", question.loses.into_iter().map(str::to_owned), p))
            .child(points("What stays on it", question.stays, p))
            .children(lost)
            .child(sign_in(s, opened.way))
            .children(notice.map(|notice| paragraph(notice, p.page_warning)))
            .children(can_offer_unpair(s, opened.device()).then(|| inline(s, "Unpair", "device-removal-unpair", unpair_question)))
            .children(refused(s, opened.device(), &alfonso_core::panes::computers::removal::flow::StartFailure::NotAuthorized).then(|| {
                let target = opened.device().to_owned();
                let label = alfonso_core::wire::recognition::Button::OpenAgain.label();
                inline(s, label, "device-removal-open-alfonso", move |s, tx| {
                    if refused(s, &target, &alfonso_core::panes::computers::removal::flow::StartFailure::NotAuthorized) {
                        crate::module_health::recovery::reopen::for_refused_device_removal(s, "device-removal-open-alfonso", tx);
                    }
                })
            }));
        let buttons = vec![
            foot_button(
                s,
                rules::CANCEL,
                CANCEL,
                Some(Action::Cancel),
                Some(Move::Close),
                Weight::Plain,
                true,
            ),
            foot_button(
                s,
                "Continue in your browser",
                START,
                None,
                s.data.device_removal.offered_on.map(|epoch| Move::Start {
                    epoch,
                    way: opened.way,
                }),
                Weight::Primary,
                false,
            ),
        ];
        (question.title, body, buttons)
    } else if let Some(page) = flow.and_then(|flow| words::page(flow, s.zone())) {
        let parts = page.lines.into_iter().map(|line| match line {
            words::Line::Text(words) => paragraph(words, p.ink_2),
            words::Line::Quiet(words) => paragraph(words, p.ink_3),
            words::Line::Warning(words) => warning(s, paragraph(words, p.page_warning)),
            words::Line::Point(words) => point(words, p),
            words::Line::Comparison(phrase) => super::super::desktop::large(phrase.expose(), p),
            words::Line::Keys => {
                super::checklist::card(s, flow.map_or("", |flow| flow.saved.id.as_str()))
            }
        });
        let actions = page
            .actions
            .into_iter()
            .map(|action| {
                let (key, weight) = match action {
                    Action::Confirm => (CONFIRM, Weight::Danger),
                    Action::Cancel | Action::Keep => (CANCEL, Weight::Plain),
                    Action::RetryStart | Action::RetryBrowser | Action::StartAgain => {
                        (START, Weight::Primary)
                    }
                    Action::Done => (CLOSE, Weight::Primary),
                    Action::Close => (CLOSE, Weight::Plain),
                };
                foot_button(
                    s,
                    action.label(),
                    key,
                    Some(action),
                    movement(s, opened, action),
                    weight,
                    false,
                )
            })
            .collect();
        (page.title, body.children(parts), actions)
    } else {
        (opened.device.name.clone(), body, Vec::new())
    };
    let mut foot = Foot::new([]);
    foot.escape_action(if opened.asks || opened.unpair_phone {
        rules::CANCEL
    } else {
        "Close"
    });
    foot.actions.extend(buttons);
    let two = rune::text::measure(&title, &[], TITLE, None).0
        > DEVICE_REMOVAL_WIDTH - S16 - S10 - S12 - CONTROL_REGULAR;
    Frame {
        width: DEVICE_REMOVAL_WIDTH,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: !opened.asks,
        scroll: true,
        head: Head::new(s, title).wrap_title().title_on_two_lines(two),
        body,
        foot,
    }
}

fn inline(
    s: &InWindow,
    label: &str,
    key: &'static str,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        action::button(&s.palette, label, Weight::Plain, Size::Compact, true)
            .key(key)
            .tab_index(BODY_TAB),
        press,
    )
}

fn fixed(
    s: &InWindow,
    label: &str,
    key: &'static str,
    weight: Weight,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> FootAction {
    let (_, width) = action::draw(&s.palette, label, weight, Size::Form, None, FOOT_ACTION_MAX);
    let control = action::button(&s.palette, label, weight, Size::Form, true)
        .key(key)
        .tab_index(BODY_TAB);
    FootAction::fixed(pressable(control, press), width)
}

fn foot_button(
    s: &App,
    label: &'static str,
    key: &'static str,
    action: Option<Action>,
    move_: Option<Move>,
    weight: Weight,
    autofocus: bool,
) -> FootAction {
    let (_, width) = action::draw(&s.palette, label, weight, Size::Form, None, FOOT_ACTION_MAX);
    let mut control = action::button(&s.palette, label, weight, Size::Form, move_.is_some())
        .key(key)
        .tab_index(BODY_TAB);
    if autofocus {
        control = control.autofocus();
    }
    if let Some(drawn) = move_ {
        let begin = drawn.clone();
        control = pressable(control, move |s, tx| press(s, key, action, &drawn, tx)).on_drag(
            move |s: &mut App, drag, tx| {
                if drag.phase == Phase::Down {
                    begin_press(s, key, begin.clone(), tx);
                }
            },
        );
    }
    FootAction::fixed(control, width)
}

fn styled(words: impl Into<String>, style: TextStyle, ink: rune::Color) -> El {
    text(words.into())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

pub(super) fn paragraph(words: impl Into<String>, ink: rune::Color) -> El {
    styled(words, QUESTION, ink)
}

pub(super) fn heading(words: &str, p: &Palette) -> El {
    styled(words, TITLE, p.ink).role("heading")
}

fn points(heading_words: &str, words: impl IntoIterator<Item = String>, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(heading(heading_words, p))
        .children(words.into_iter().map(|words| point(words, p)))
}

fn point(words: String, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(
            text("·")
                .font(QUESTION)
                .color(p.ink_3)
                .nowrap()
                .a11y_hidden(),
        )
        .child(paragraph(words, p.ink_2).shrink())
}

pub(super) fn warning(s: &InWindow, child: El) -> El {
    col()
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .padding(S8)
        .fill(s.palette.sheet_2)
        .border(BORDER_LINE, s.palette.warn)
        .border_layout()
        .child(child)
}

fn sign_in(s: &InWindow, way: Way) -> El {
    let p = &s.palette;
    let (before, after) = rules::SIGN_IN;
    let name = rules::way_words(way);
    if ways(s).len() == 1 {
        return paragraph(format!("{before} {name} {after}"), p.ink_2);
    }
    let expanded = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(WAY));
    let menu = row()
        .key(WAY)
        .role("button")
        .label(format!("{}, {name}", rules::WAY_MENU))
        .h(CONTROL_SMALL)
        .px(S8)
        .gap(S4)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .hover_fill(p.sheet_2)
        .border(BORDER_LINE, p.control_rule)
        .border_layout()
        .focusable(true)
        .keyboard_focus_only()
        .tab_index(BODY_TAB)
        .cursor(rune::Cursor::Pointer)
        .child(
            crate::ui::icon(
                super::super::desktop::copy_glyph(Mark::Way(way)),
                S12,
                p.ink,
            )
            .a11y_hidden(),
        )
        .child(
            text(name)
                .font(QUESTION)
                .color(p.ink)
                .nowrap()
                .a11y_hidden(),
        )
        .child(crate::ui::icon(&CHEVRON_DOWN, S12, p.ink_3).a11y_hidden());
    let words = |part: &'static str| {
        part.split(' ')
            .map(|word| paragraph(word, p.ink_2).nowrap().a11y_hidden())
    };
    row()
        .role("group")
        .label(format!("{before} {name} {after}"))
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S4)
        .children(words(before))
        .child(crate::menu::trigger(pressable(menu, open_ways), expanded))
        .children(words(after))
}

fn open_ways(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(picked) = opened(s, window).filter(|o| o.asks).map(|o| o.way) else {
        return;
    };
    let ways = ways(s);
    let at = ways.iter().position(|way| *way == picked);
    let items = ways
        .into_iter()
        .map(|way| {
            crate::menu::Item::action(rules::way_words(way), move |s: &mut App, tx: &mut Tx| {
                let window = s.windows.id_of(tx.window_key());
                if let Some(opened) = opened_mut(s, window).filter(|opened| opened.asks) {
                    opened.way = way;
                }
            })
        })
        .collect();
    crate::menu::Opened::new(WAY.into(), rules::WAY_MENU, items)
        .align_start()
        .checked(at)
        .highlight_checked()
        .show(s, tx);
}
