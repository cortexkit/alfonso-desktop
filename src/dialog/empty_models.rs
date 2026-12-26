use alfonso_core::panes::empty_models::{Notice, Open};
use rune::{El, Tx, text};

use crate::state::App;
use crate::ui::scale::TEXT;

pub(crate) fn words(s: &App, notice: Notice) -> El {
    text(notice.words)
        .font(TEXT)
        .color(s.palette.ink_2)
        .role("status")
        .min_w(0.)
        .shrink()
        .wrap()
}

pub(crate) fn open(s: &mut App, page: Open, tx: &mut Tx) {
    match page {
        Open::SignIns => s.press_view(crate::panes::sign_ins::TITLE, tx),
        Open::Routing => crate::panes::settings::open(
            s,
            alfonso_core::panes::settings::Page::Module(
                alfonso_core::wire::Op::RoutingSettingsPage.module().into(),
            ),
            tx,
        ),
    }
    tx.instant();
}
