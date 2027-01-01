use alfonso_core::panes::computer_check;
use alfonso_core::panes::details_dialog::mail::{
    ALLOW_ALL_MAIL, CHECK_AGAIN, WiderAccess, lift_assigned_words,
};
use alfonso_core::wire::mail::{APPLE_MAIL, GMAIL, Permission};
use rune::{El, col, row, text};

use super::{FINAL, Question, Step};
use crate::area::{AreaDialog, DialogKey, Kind};
use crate::dialog::forms::OnClosing;
use crate::dialog::permission_review::plain;
use crate::dialog::{self, Drawing, Foot, FootAction, Frame, Ground, Head, Weight};
use crate::icons;
use crate::panes::catalog::mark;
use crate::source::mail;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CARD, S4, S8, S10, S12, S16, TEXT};

impl AreaDialog for Question {
    fn draw(&self, s: &InWindow, _: [f32; 2]) -> Drawing {
        let p = &s.palette;
        let mut foot = Foot::new([]);
        foot.cancel = true;
        foot.hide_escape_hint();
        foot.leading = Some(dialog::form_button(
            s,
            "mail-limit-cancel",
            "Cancel",
            Weight::Plain,
            dialog::close,
        ));
        let name = &self.name;
        let title = format!("Let {name} use all your mail again?");
        let (title, body) = match &self.step {
            Step::Review(review) => {
                let check = computer_check::badge();
                foot.actions
                    .push(shield(s, check).bind(|note| note.a11y_hidden()));
                let main = ALLOW_ALL_MAIL;
                let spoken = format!("{main}, {}", computer_check::badge_spoken(check));
                let drawn = review.clone();
                let drawn_name = name.clone();
                foot.actions.push(
                    dialog::form_button(s, FINAL, main, Weight::Primary, move |s, tx| {
                        super::allow(s, &drawn, &drawn_name, tx);
                    })
                    .bind(|button| button.label(spoken)),
                );
                let access = review
                    .prepared
                    .wider_access
                    .as_ref()
                    .expect("a wider access review names the local tools");
                (title, col().gap(S12)
                    .child(plain(&format!("On this computer, {name} can then use again what you allowed before:"), p.ink_2))
                    .child(if access.gmail == Permission::None && access.apple_mail == Permission::None {
                        plain("The limit ends, but no mail tool is allowed on this computer.", p.ink_2)
                    } else {
                        tools(s, access)
                    })
                    .child(plain(&format!("The same counts on your other computers, wherever Gmail or Apple Mail is allowed for {name}."), p.ink_2)))
            }
            Step::Assigned(addresses) => {
                let agent = self.agent.clone();
                foot.actions.push(dialog::form_button(
                    s,
                    FINAL,
                    "Open Mail",
                    Weight::Primary,
                    move |s, tx| {
                        super::open_mail(s, &agent, tx);
                    },
                ));
                let (title, instruction) = lift_assigned_words(name, addresses);
                (
                    title,
                    col()
                        .gap(S4)
                        .child(plain(instruction, p.ink_2))
                        .child(plain("Then you can allow all mail.", p.ink_2)),
                )
            }
            Step::Refused(refusal) => (title, plain(&refusal.words(), p.ink_2)),
            Step::Sent(id) => {
                let status = s
                    .data
                    .mail
                    .inbox(&self.agent)
                    .and_then(|inbox| inbox.sent.as_ref())
                    .filter(|sent| sent.for_request(id));
                if let Some((id, enabled)) = status.and_then(mail::Sent::check_action) {
                    let id = id.to_owned();
                    let action = dialog::form_button(
                        s,
                        "mail-limit-check-result",
                        CHECK_AGAIN,
                        Weight::Plain,
                        move |s, tx| mail::check_again(s, &id, tx),
                    );
                    foot.actions.push(if enabled {
                        action
                    } else {
                        action.bind(crate::ui::action::dim_waiting)
                    });
                }
                let words = status
                    .and_then(mail::Sent::result_words)
                    .unwrap_or("Waiting for confirmation…");
                (title, plain(words, p.ink_2))
            }
            _ => (title, plain("Checking what was allowed…", p.ink_2)),
        };
        Frame {
            width: 500.,
            label: title.clone(),
            ground: Ground::Flat(p.sheet_2),
            focus_surface: true,
            scroll: true,
            head: Head::new(s, title),
            body: col()
                .w_full()
                .min_w(0.)
                .padding(S16)
                .child(body.w_full().min_w(0.)),
            foot,
        }
        .into()
    }

    fn on_key(&self) -> Option<DialogKey> {
        None
    }
    fn kind(&self) -> Kind {
        Kind::Question
    }
    fn on_closing(&self, _: &App) -> OnClosing {
        OnClosing::Nothing
    }
    fn in_front(&self, _: &App) -> bool {
        false
    }
    fn held(&self) -> Option<dialog::one_holder::Held> {
        Some(dialog::one_holder::Held::MailLimit(self.agent.clone()))
    }
    fn return_focus(&self, _: &App) -> Option<String> {
        None
    }
    fn gone(&self, s: &App) -> bool {
        !s.data.mail.available()
            || !mail::held_here(s, &self.agent)
            || s.agent(&self.agent).is_none()
    }
    fn document(&self) -> Option<&crate::panes::document::Opened> {
        None
    }
}

fn tools(s: &InWindow, access: &WiderAccess) -> El {
    const LOGO: f32 = 18.;
    let p = &s.palette;
    let tool = |words: &str, unknown: bool, picture: El| {
        row()
            .role("listitem")
            .w_full()
            .min_w(0.)
            .px(S12)
            .py(S8)
            .gap(S10)
            .center_y()
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .child(plain(words, p.ink))
                    .children(unknown.then(|| plain("It can’t be checked right now.", p.ink_2))),
            )
            .child(picture)
    };
    let gmail = (access.gmail != Permission::None).then(|| {
        let words = if access.gmail == Permission::Granted {
            access
                .gmail_account
                .as_ref()
                .map_or_else(|| "Gmail".into(), |address| format!("Gmail · {address}"))
        } else {
            "Gmail".into()
        };
        let line = tool(
            &words,
            access.gmail == Permission::Unknown,
            mark::service(s, GMAIL, LOGO),
        );
        if access.apple_mail == Permission::None {
            line
        } else {
            line.border_sides([0., 0., 1., 0.], p.rule).border_layout()
        }
    });
    let apple = (access.apple_mail != Permission::None).then(|| {
        tool(
            "Apple Mail",
            access.apple_mail == Permission::Unknown,
            mark::package(s, APPLE_MAIL, LOGO)
                .unwrap_or_else(|| icon(&icons::MAIL, LOGO, p.ink_2).a11y_hidden()),
        )
    });
    col()
        .role("list")
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .children(gmail)
        .children(apple)
}

fn shield(s: &App, words: &'static str) -> FootAction {
    const MARK: f32 = 14.;
    let ink = s.palette.ink_3;
    let width = dialog::line_width(words, TEXT.size, TEXT.line_height, TEXT.weight) + MARK + S4;
    FootAction::fixed(
        row()
            .min_w(0.)
            .shrink()
            .gap(S4)
            .center_y()
            .child(icon(&icons::SHIELD, MARK, ink).a11y_hidden())
            .child(
                text(words)
                    .font(TEXT)
                    .color(ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
        width,
    )
}
