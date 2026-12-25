use alfonso_core::panes::doctor::talk::{self as rules, Card, Control};
use rune::{El, col, el, row, text};
use rune_kit::TextInput;

use super::{Style, bound, button, face, fields, key_for, plain};
use crate::state::{App, InWindow};
use crate::ui::scale::{S2, S6, S8, S10, S12};
use crate::ui::{MEDIUM, REGULAR, pressable};

pub(super) fn draw(s: &InWindow, card: &Card) -> El {
    let p = &s.palette;
    let body = col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(14.)
        .py(S12)
        .radius(12.)
        .fill(p.paper)
        .role("group")
        .label(card.title())
        .child(plain(card.title(), 13., MEDIUM, p.ink).role("heading"))
        .children(
            card.sentences()
                .iter()
                .map(|line| plain(*line, 12., REGULAR, p.ink_2)),
        );
    match card {
        Card::Setup { size, progress } => {
            let body = body.children(
                size.as_deref()
                    .map(|size| plain(size, 12., REGULAR, p.ink_3)),
            );
            if let Some(progress) = progress {
                body.children(progress.fraction.map(|(done, total)| {
                    let fraction = (done as f32 / total as f32).clamp(0., 1.);
                    row()
                        .w_full()
                        .h(3.)
                        .radius(1.5)
                        .fill(p.idle)
                        .a11y_hidden()
                        .child(el().grow(fraction).h_full().radius(1.5).fill(p.picked_mark))
                        .child(el().grow(1. - fraction))
                }))
                .child(plain(&progress.words, 12., REGULAR, p.ink_2))
            } else {
                body.child(
                    bound(s, Control::Setup, Control::Setup.label(), Style::Main).self_start(),
                )
            }
        }
        Card::Signin {
            command,
            providers,
            refusal,
        } => {
            let body = body.child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .child(plain(rules::TERMINAL, 12., MEDIUM, p.ink))
                    .child(command_box(s, command)),
            );
            if providers.is_empty() {
                return body;
            }
            body.child(signin(s, providers, refusal.as_deref()))
        }
        Card::Consent { destination, .. } => {
            body.child(plain(destination, 12., REGULAR, p.ink_2)).child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .flex_wrap()
                    .pt(S2)
                    .child(bound(
                        s,
                        Control::Start,
                        Control::Start.label(),
                        Style::Main,
                    ))
                    .child(bound(
                        s,
                        Control::Decline,
                        Control::Decline.label(),
                        Style::Quiet,
                    ))
                    .child(bound(
                        s,
                        Control::Preview,
                        Control::Preview.label(),
                        Style::Link,
                    )),
            )
        }
        Card::Ended { .. } => body.child(
            bound(
                s,
                Control::Restart,
                card.label(Control::Restart),
                Style::Quiet,
            )
            .self_start(),
        ),
    }
}

fn command_box(s: &App, command: &str) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S8)
        .pl(S10)
        .pr(S6)
        .py(S6)
        .radius(6.)
        .fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .child(
            text(command)
                .font(face(11., REGULAR).mono())
                .color(p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .nowrap()
                .truncate_middle(),
        )
        .child(
            bound(s, Control::Copy, Control::Copy.label(), Style::Link)
                .h(24.)
                .px(S6),
        )
}

fn signin(s: &InWindow, providers: &[rules::Provider], refusal: Option<&str>) -> El {
    let window = s.id();
    let p = &s.palette;
    let Some(state) = fields::active(s, window) else {
        return el();
    };
    let picked = state
        .provider
        .as_ref()
        .and_then(|id| providers.iter().position(|p| &p.id == id));
    let title = if let [one] = providers {
        format!("Or give it an API key for {}:", one.name)
    } else {
        rules::KEY_LEAD.into()
    };
    let input = TextInput::new(&state.key)
        .secure()
        .height(28.)
        .width(None)
        .autofill(rune::Autofill::Off)
        .label(Control::Key.spoken())
        .placeholder(rules::KEY_PLACEHOLDER)
        .on_edit(move |s: &mut App| fields::field_editor(s, window, |fields| &mut fields.key))
        .on_submit(move |s: &mut App, tx| {
            if !tx.key_repeat() {
                fields::act(s, Control::UseKey, tx);
            }
        })
        .build(&s.kit)
        .key(key_for(Control::Key))
        .min_w(0.)
        .grow(1.)
        .shrink();
    let disabled = if providers.len() > 1 && picked.is_none() {
        Some("Choose the provider first")
    } else if state.key.text.is_empty() {
        Some("Paste the key first")
    } else {
        None
    };
    let send = button(
        s,
        Control::UseKey,
        Control::UseKey.label(),
        Style::Quiet,
        disabled,
    );
    let send = if disabled.is_none() {
        pressable(send, |s, tx| fields::act(s, Control::UseKey, tx))
    } else {
        send
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(plain(title, 12., MEDIUM, p.ink))
        .children((providers.len() > 1).then(|| {
            row()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .flex_wrap()
                .role("radiogroup")
                .label(Control::Provider(0).spoken())
                .children(providers.iter().enumerate().map(|(i, provider)| {
                    bound(
                        s,
                        Control::Provider(i),
                        &provider.name,
                        Style::Radio(picked == Some(i)),
                    )
                    .on_focus_change(fields::provider_focus)
                }))
        }))
        .children(refusal.map(|sentence| plain(sentence, 12., REGULAR, p.danger)))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .shrink()
                .center_y()
                .gap(S8)
                .child(input)
                .child(send),
        )
}
