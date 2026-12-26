use std::hash::{DefaultHasher, Hash, Hasher};

use alfonso_core::panes::catalog::{
    Pick,
    ask_for_access::{self as rules, Change, SignIn},
};
use alfonso_core::panes::connections;
use alfonso_core::wire::connections::Connection;
use rune::{El, Tx, col, row, text};

use crate::dialog::one_holder::By;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{LABEL, S4, S8, TEXT};

pub(in crate::panes::catalog) fn row_for(
    s: &InWindow,
    pane: u64,
    package: &str,
    connection: &Connection,
) -> Option<El> {
    let reported = connection.ask_for_access?;
    let p = &s.palette;
    let sign_in = SignIn::of(connection);
    let mut stamp = DefaultHasher::new();
    sign_in.hash(&mut stamp);
    let stamp = stamp.finish();
    let held = &s.data.connections;
    let change = held.access_preferences.get(&sign_in);
    let on = change.map_or(reported, |change| change.shown(reported));
    let enabled = !held.failed && !change.is_some_and(Change::pending);
    let control = format!("catalog-{pane}-ask-for-access");
    let pressed = control.clone();
    let package = package.to_owned();
    let card_package = package.clone();
    let card_sign_in = sign_in.clone();
    let window = s.id();
    let switch = crate::ui::kit::switch(s, rules::LABEL, on, enabled, move |s, tx| {
        if window != s.windows.id_of(tx.window_key()) {
            return;
        }
        let Some(current) = selected(s, tx, &package, &sign_in) else {
            return;
        };
        let Some(reported) = current.ask_for_access else {
            return;
        };
        let held = &s.data.connections;
        let change = held.access_preferences.get(&sign_in);
        if held.failed
            || change.is_some_and(Change::pending)
            || change.map_or(reported, |change| change.shown(reported)) != on
        {
            return;
        }
        if s.allows(&pressed, &sign_in.operation(!on), tx) {
            crate::source::connections::set_access_preference(s, sign_in.clone(), !on);
        }
    })
    .key(control);
    let refusal = match change {
        Some(Change::Refused(words)) => Some(
            text(words.clone())
                .font(TEXT)
                .color(p.page_warning)
                .role("status")
                .min_w(0.)
                .wrap_anywhere(),
        ),
        _ => None,
    };
    let waiting = connection.needs_access.as_ref().map(|need| {
        let card = need.card_id.clone();
        let asked_at = need.asked_at_ms;
        let open = known(s, &card).then(|| {
            action::button(p, rules::OPEN, Weight::Plain, Size::Compact, true)
                .key(format!("catalog-{pane}-open-access-card"))
                .min_w(0.)
                .shrink()
                .focus_on_press()
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    if window == s.windows.id_of(tx.window_key())
                        && selected(s, tx, &card_package, &card_sign_in).is_some_and(|row| {
                            row.ask_for_access.is_some()
                                && row.needs_access.as_ref().is_some_and(|need| {
                                    need.card_id == card && need.asked_at_ms == asked_at
                                })
                        })
                        && known(s, &card)
                    {
                        crate::panes::ask_dialog::open(s, By::Press(tx), &card);
                    }
                })
        });
        col()
            .min_w(0.)
            .gap(S4)
            .child(
                text(rules::waits(need))
                    .font(TEXT)
                    .color(p.ink_2)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .children(open.map(|button| {
                row()
                    .key(format!(
                        "catalog-{pane}-access-card-{}-{asked_at}",
                        need.card_id
                    ))
                    .min_w(0.)
                    .child(button)
            }))
    });
    Some(
        col()
            // A press begun on one sign-in must not land on its replacement.
            .key(format!("catalog-{pane}-access-sign-in-{stamp}"))
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .child(
                        text(rules::LABEL)
                            .font(LABEL)
                            .color(p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .wrap(),
                    )
                    .child(switch),
            )
            .children((!on).then(|| text(rules::OFF).font(TEXT).color(p.ink_2).min_w(0.).wrap()))
            .children(refusal)
            .children(waiting),
    )
}

fn selected<'a>(s: &'a App, tx: &Tx, package: &str, sign_in: &SignIn) -> Option<&'a Connection> {
    if !matches!(&s.windows.get(tx.window_key()).panes.catalog.pick, Some(Pick::Package(name)) if name == package)
    {
        return None;
    }
    let matched = connections::plugin(s.data.connections.overview.as_ref()?, package)?;
    (SignIn::of(matched.connection) == *sign_in).then_some(matched.connection)
}

fn known(s: &App, id: &str) -> bool {
    s.data.asks.computer_of(id).is_none()
        && s.data.approvals.computer_of(id).is_none()
        && s.data
            .approvals
            .cards
            .get(id)
            .is_some_and(|card| card.state == "pending")
        && s.model.asks.iter().any(|ask| ask.id == id)
}
