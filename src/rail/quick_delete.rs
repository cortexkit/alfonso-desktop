//! Deleting a quick session: the session's actions, a small menu under the
//! button in its chat's header, and the sheet that asks before it deletes.
//!
//! The sheet is one of the app's dialogs. It names the session, its
//! computer, folder and persona, says what deleting it does, and asks once.
//! Its red button acts for the review it was drawn with and no other
//! ([`crate::source::quick_sessions::deletes`]), which also says how the
//! delete ended: the sheet then shows that, with Try again where the same
//! request may go again. Escape, Cancel and the cross close the sheet and
//! send nothing; a request already sent goes on.
//!
//! A session without a project may have a folder of its own, which goes with
//! it. The sheet then says so, and on the computer that folder is on it offers
//! to show it first, so that the person can take what they want to keep. A
//! folder the person picked for such a session is never touched, which the
//! sheet says as well.

use std::path::PathBuf;

use rune::{El, TextStyle, Tx, col, row, spacer, text};

use crate::dialog::{self, Chrome, Dialog, Ground, Surface};
use crate::icons;
use crate::source::quick_sessions::area;
use crate::source::quick_sessions::chats;
use crate::source::quick_sessions::deletes::{self, Asked, CONFIRM, Stage};
use crate::state::{App, InWindow};
use crate::ui::SEMIBOLD;
use crate::ui::action::{self, Size, Weight};
use crate::ui::open_failure::{self, Action, Slot, Target};
use crate::ui::scale::{ACTION_LABEL, ACTION_ROW_INSET, BODY, S10, TEXT};

/// The menu's line that opens the sheet.
pub(crate) const DELETE_WORDS: &str = "Delete session\u{2026}";

/// The sheet's own keys; its red button's is [`CONFIRM`].
pub(crate) const CANCEL: &str = "quick-delete-cancel";
pub(crate) const OUTCOME: &str = "quick-delete-outcome";
pub(crate) const SHOW_FOLDER: &str = "quick-delete-show-folder";
const NOT_SHOWN: &str = "quick-delete-folder-not-shown";

/// What the sheet says.
pub(crate) const SHEET: &str = "Quick session";
pub(crate) const QUESTION: &str = "Delete this session?";
pub(crate) const EXPLAINS: &str = "The chat will disappear from all your devices. This won\u{2019}t undo changes made to your files. You can\u{2019}t undo this deletion.";
/// Under that, for a session with a folder of its own.
pub(crate) const FOLDER_TOO: &str = "Its own folder and the files in it are deleted, too.";
/// The same for a session without a project in a folder the person picked,
/// named `folder`.
pub(crate) fn folder_stays(folder: &str) -> String {
    format!("The folder {folder} stays as it is.")
}
pub(crate) const SHOW_WORDS: &str = "Show folder";
pub(crate) const DELETE: &str = "Delete session";
pub(crate) const DELETING: &str = "Deleting\u{2026}";
pub(crate) const TRY_AGAIN: &str = "Try again";
/// Said once the session's computer finishes the delete by itself.
pub(crate) const CONTINUES: &str = "The program that runs this chat doesn\u{2019}t answer. The session is deleted as soon as it does. You don\u{2019}t need to delete it again.";
const CANCEL_WORDS: &str = "Cancel";
const CLOSE_WORDS: &str = "Close";

/// The sheet's measures: its width; its head's room and title; the room in its
/// body, the question, the session's name and what stands under it; and its foot. A
/// hairline around the sheet that takes a point at each edge, which the outer room
/// holds here.
const WIDTH: f32 = 482.;
const HEAD_X: f32 = 20.;
const HEAD_HEIGHT: f32 = 52.;
const TITLE_SIZE: f32 = 14.;
const TITLE: TextStyle = TextStyle::new(TITLE_SIZE, SEMIBOLD).lh(TITLE_LINE);
const TITLE_LINE: f32 = 20.;
/// The cross stands in a button wider than it, whose edge is this near the
/// sheet's.
const CROSS_ROOM: f32 = 14.;
const BODY_X: f32 = 21.;
const BODY_TOP: f32 = 18.;
const BODY_BOTTOM: f32 = 21.;
const QUESTION_SIZE: f32 = 18.;
const QUESTION_STYLE: TextStyle = TextStyle::new(QUESTION_SIZE, SEMIBOLD).lh(QUESTION_LINE);
const QUESTION_LINE: f32 = 26.;
const QUESTION_BELOW: f32 = 13.;
const NAME_SIZE: f32 = 13.;
const NAME: TextStyle = TextStyle::new(NAME_SIZE, SEMIBOLD).lh(LINE);
const LINE: f32 = 19.;
const ABOUT: TextStyle = TEXT.lh(ABOUT_LINE);
const ABOUT_LINE: f32 = 18.;
const EXPLAINS_STYLE: TextStyle = BODY.lh(LINE);
const EXPLAINS_ABOVE: f32 = 15.;
const FOLDER_TOO_ABOVE: f32 = 8.;
const NOT_SHOWN_ABOVE: f32 = 12.;
const FOOT_X: f32 = 19.;
const FOOT_TOP: f32 = 13.;
const FOOT_BOTTOM: f32 = 14.;
/// The foot's buttons, each wider only if its words need it.
const CANCEL_WIDTH: f32 = 63.;
const CONFIRM_WIDTH: f32 = 106.;
const SHOW_WIDTH: f32 = 93.;

/// The icon of the menu's line, from the bundled Lucide set, which the
/// app's fixed marks don't include.
pub(crate) fn delete_icon() -> &'static rune::Icon {
    icons::module_icon(Some("trash-2"))
}

/// A delete sheet opened from a session's chat or list row.
pub struct Opened {
    /// The session and what keeps the sheet open.
    pub(crate) asked: Asked,
    /// The session's name, and the computer, folder and persona under it, as
    /// its row gave them when the sheet opened.
    title: String,
    about: String,
    last_used: String,
    /// The computer as a sentence names it.
    owner: String,
    /// What becomes of the folder of a session without a project.
    folder_words: Option<String>,
    /// That folder, where it is on this computer and can be shown.
    folder: Option<PathBuf>,
    /// What the last press of Show folder left, where it couldn't be shown.
    pub(crate) open_failure: Slot,
    /// Where the delete stands, and the review the red button acts for.
    /// Both are the pass's to change ([`deletes::sync`]).
    pub(crate) stage: Stage,
    pub(crate) review: Option<u64>,
}

impl Opened {
    /// What Escape, and the button that leaves things as they are, do: end
    /// the question, or, once the computer refused or goes on by itself, close
    /// what the sheet says of that.
    pub(crate) fn leaves(&self) -> &'static str {
        if matches!(self.stage, Stage::Refused | Stage::Continues) {
            CLOSE_WORDS
        } else {
            CANCEL_WORDS
        }
    }

    pub(crate) fn return_focus(&self) -> Option<String> {
        self.asked
            .is_list_request()
            .then(|| super::sessions::row_key(&self.asked.shown.row))
    }
}

/// `dialog`'s delete sheet, if it is one.
pub(crate) fn opened(dialog: &Dialog) -> Option<&Opened> {
    match dialog {
        Dialog::QuickDelete(opened) => Some(opened),
        _ => None,
    }
}

/// Opens the sheet only while its visit or listed row can still be deleted.
/// Nothing is sent.
pub(crate) fn open(s: &mut App, asked: &Asked, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let shown = &asked.shown;
    if let Some(at) = asked.visit_at() {
        if area::visit(s, which).is_none_or(|visit| visit.at() != at)
            || !deletes::offered(s, which, shown)
        {
            return;
        }
    } else if !asked.stands(s, which) || deletes::blocked(s, &shown.row).is_some() {
        return;
    }
    let Some(head) = chats::head(s, shown) else {
        return;
    };
    let computer = head.computer(s);
    let owner = deletes::owner_name(s, &shown.row.owner, &computer);
    let here = s.data.project_computers.this_computer() == Some(shown.row.owner.as_str());
    let Some(at) = deletes::last_used(s, &shown.row) else {
        return;
    };
    let (stage, review) = deletes::standing(s, shown);
    s.open_dialog(
        which,
        Dialog::QuickDelete(Box::new(Opened {
            asked: asked.clone(),
            about: format!(
                "{} \u{b7} {} \u{b7} {}",
                computer,
                head.place_name(),
                head.persona
            ),
            last_used: format!("Last used {at}"),
            folder_words: if head.own_folder {
                Some(FOLDER_TOO.to_owned())
            } else {
                (!head.in_project).then(|| folder_stays(head.place_name()))
            },
            folder: (head.own_folder && here).then(|| PathBuf::from(&head.folder)),
            open_failure: Slot::default(),
            title: head.title,
            owner,
            stage,
            review,
        })),
    );
    tx.instant();
}

/// What the sheet says of how its delete stands, under what it explains.
/// `away` says the computer can't be reached. A session whose row isn't
/// proved can't be deleted either, though its computer may well answer:
/// its list is being read again, or two of its sessions claim this chat.
fn outcome(opened: &Opened, away: bool) -> Option<String> {
    let owner = &opened.owner;
    match opened.stage {
        Stage::Asking if opened.review.is_some() => None,
        Stage::Asking if away => Some(format!("{owner} can\u{2019}t be reached.")),
        Stage::Asking => Some(format!(
            "Alfonso can\u{2019}t confirm this session on {} right now.",
            inside(owner)
        )),
        Stage::Deleting => None,
        Stage::NotSent => Some(format!(
            "The request didn\u{2019}t reach {}. Nothing was deleted.",
            inside(owner)
        )),
        Stage::Ambiguous => Some(format!(
            "{owner} didn\u{2019}t answer. The session may already be deleted."
        )),
        Stage::Continues => Some(CONTINUES.to_owned()),
        Stage::Refused => Some(format!("{owner} didn\u{2019}t delete this session.")),
    }
}

/// `owner` inside a sentence: this computer's words lose their capital.
fn inside(owner: &str) -> &str {
    if owner == "This computer" {
        "this computer"
    } else {
        owner
    }
}

/// Show folder: the session's own folder in the system's file manager. It
/// answers nothing, and the sheet stays as it is.
fn show_folder(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let folder = s.windows.get(window).dialog.as_ref();
    let Some(folder) = folder
        .and_then(opened)
        .and_then(|opened| opened.folder.clone())
    else {
        return;
    };
    open_failure::start(
        s,
        window,
        Target::QuickFolder,
        Action::OpenFolder,
        folder,
        "quick session: show its folder",
    );
}

/// The sheet over window `s`.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Surface {
    let p = &s.palette;
    let away = !opened.asked.is_list_request()
        && s.window().quick_look.as_ref().is_some_and(|look| look.away);
    let head = row()
        .key(dialog::HEAD)
        .w_full()
        .h(HEAD_HEIGHT)
        .pl(HEAD_X)
        .pr(CROSS_ROOM)
        .gap(S10)
        .center_y()
        .justify_between()
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .child(
            text(SHEET)
                .font(TITLE)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(dialog::head_icon_button(
            s,
            dialog::CLOSE_BUTTON,
            CLOSE_WORDS,
            &icons::X,
            false,
            dialog::close_pressed,
        ));
    let body = col()
        .w_full()
        .min_w(0.)
        .px(BODY_X)
        .pt(BODY_TOP)
        .pb(BODY_BOTTOM)
        .child(
            text(QUESTION)
                .font(QUESTION_STYLE)
                .color(p.ink)
                .role("heading")
                .label(QUESTION)
                .mb(QUESTION_BELOW),
        )
        .child(
            text(opened.title.clone())
                .font(NAME)
                .color(p.ink)
                .wrap()
                .max_lines(2)
                .w_full()
                .min_w(0.),
        )
        .child(
            text(opened.about.clone())
                .font(ABOUT)
                .color(p.ink_3)
                .w_full()
                .min_w(0.)
                .truncate(),
        )
        .child(
            text(opened.last_used.clone())
                .font(ABOUT)
                .color(p.ink_3)
                .w_full()
                .min_w(0.)
                .wrap(),
        )
        .child(
            text(EXPLAINS)
                .font(EXPLAINS_STYLE)
                .color(p.ink_2)
                .wrap()
                .w_full()
                .min_w(0.)
                .mt(EXPLAINS_ABOVE),
        )
        .children(opened.folder_words.clone().map(|words| {
            text(words)
                .font(EXPLAINS_STYLE)
                .color(p.ink_2)
                .wrap()
                .w_full()
                .min_w(0.)
                .mt(FOLDER_TOO_ABOVE)
        }))
        .children(
            opened
                .open_failure
                .failure()
                .map(|failure| open_failure::draw(s, failure, NOT_SHOWN, 0).mt(NOT_SHOWN_ABOVE)),
        )
        .children(
            outcome(opened, away)
                .map(|words| crate::chat::quick_deleted::notice(p, words).key(OUTCOME)),
        );
    Surface {
        width: WIDTH,
        label: QUESTION.to_owned(),
        ground: Ground::Flat(p.raised),
        chrome: Chrome {
            padding: 0.,
            scroll: true,
            focus_surface: true,
        },
        body: col()
            .w_full()
            .child(head)
            .child(body)
            .child(foot(s, opened)),
    }
}

/// Cancel, which only closes the sheet, and the red button, which deletes.
/// Once the computer refused, or goes on by itself, there is nothing left to
/// press but Close. Show
/// folder stands apart from both, at the other end.
fn foot(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let button = |words: &'static str, weight, enabled, least: f32| {
        let wide = rune::text::measure(words, &[], ACTION_LABEL, None).0.ceil();
        action::button(p, words, weight, Size::Form, enabled)
            .w(least.max(wide + 2. * ACTION_ROW_INSET + 2.))
            .px(ACTION_ROW_INSET)
            .press_on_return()
    };
    let close = button(opened.leaves(), Weight::Plain, true, CANCEL_WIDTH)
        .key(CANCEL)
        .on_press(dialog::close_pressed);
    let foot = row()
        .key(dialog::FOOT)
        .w_full()
        .px(FOOT_X)
        .pt(FOOT_TOP)
        .pb(FOOT_BOTTOM)
        .gap(S10)
        .justify_end()
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout();
    if matches!(opened.stage, Stage::Refused | Stage::Continues) {
        return foot.child(close);
    }
    let words = match opened.stage {
        Stage::Deleting => DELETING,
        Stage::NotSent | Stage::Ambiguous => TRY_AGAIN,
        Stage::Asking | Stage::Refused | Stage::Continues => DELETE,
    };
    let confirm = button(
        words,
        Weight::Danger,
        opened.review.is_some(),
        CONFIRM_WIDTH,
    )
    .key(CONFIRM);
    let confirm = match opened.review {
        Some(review) => {
            let asked = opened.asked.clone();
            confirm.on_press(move |s: &mut App, tx: &mut Tx| {
                if deletes::press(s, &asked, review, tx) {
                    // The button takes no press until the answer comes, so
                    // the sheet itself holds the keyboard meanwhile.
                    crate::ui::focus(tx, dialog::SURFACE);
                }
            })
        }
        None => confirm,
    };
    let show = opened.folder.is_some().then(|| {
        button(SHOW_WORDS, Weight::Plain, true, SHOW_WIDTH)
            .key(SHOW_FOLDER)
            .on_press(show_folder)
    });
    let foot = match show {
        Some(show) => foot.child(show).child(spacer()),
        None => foot,
    };
    foot.child(close).child(
        // A button drawn for another review is another element, so a press
        // begun on one never ends on the other.
        row()
            .key(format!("quick-delete-review-{:?}", opened.review))
            .child(confirm),
    )
}
