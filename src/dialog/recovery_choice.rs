//! Choosing and saving a way to keep a new recovery key, or making a
//! password file for a kept one, or choosing which file a copy of a kept
//! key goes in. The dialog owns the secrets, so closing it drops them even
//! when a native window or a vault answer is still pending.

mod actions;

pub(crate) use actions::{Reply, checked, take_reply, update};
pub(super) use actions::{prepare, resume};

use alfonso_core::sign_ins::passkey_file::{self as passkey, words as passkey_words};
use alfonso_core::sign_ins::recovery::words as key_words;
use alfonso_core::sign_ins::recovery_choice::{self as rules, Flow, Scope, Step, Way, words};
use alfonso_core::wire::recovery::Words;
use alfonso_core::wire::recovery::import::FileBytes;
use rune::{Cursor, El, TextEdit, Tx, col, text};

use super::passkey_file::named_file;
use super::recovery_import::{masked_field, passkey_offered, radio_cards};
use super::recovery_key::{
    CONTINUE, DONE, NOTICE, RESTART, START_AGAIN, WIDTH, button, notice, para,
};
use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{S12, S16, TEXT};

pub(crate) const PASSKEY: &str = "recovery-way-passkey";
pub(crate) const PASSWORD: &str = "recovery-way-password";
pub(crate) const PAPER: &str = "recovery-way-paper";
pub(crate) const FIRST: &str = "recovery-password-first";
pub(crate) const AGAIN: &str = "recovery-password-again";
pub(crate) const BACK: &str = "recovery-password-back";
pub(crate) const MAKE: &str = "recovery-make-file";
pub(crate) const SAVE: &str = "recovery-save-file";
pub(crate) const SHOW_WORDS: &str = "recovery-show-words";
const SHOW_FILE: &str = "recovery-show-file";
const FILE: &str = "recovery-named-file";

pub struct Opened {
    pub(crate) flow: Flow,
    check_line: Option<String>,
    pub(crate) words: Option<Words>,
    pub(crate) password: [TextEdit; 2],
    pub(crate) file: Option<FileBytes>,
    /// The page and the current attempt must both match a late answer.
    view: String,
    attempt: u64,
    /// The path and line left by a Show in folder press that failed.
    pub(crate) open_failure: crate::ui::open_failure::Slot,
}

impl Opened {
    /// Whether a password is typed that no file is made with yet.
    pub(super) fn holds_changes(&self) -> bool {
        matches!(
            self.flow.step,
            Step::Password {
                checking: false,
                ..
            }
        ) && self.password.iter().any(|edit| !edit.text.is_empty())
    }
}

impl Opened {
    fn wipe_password(&mut self) {
        for field in &mut self.password {
            crate::ui::secret_words::wipe(field);
        }
    }

    fn abandon(&mut self, line: Option<&'static str>) {
        self.flow.abandon(line);
        self.words = None;
        self.file = None;
        self.check_line = None;
        self.wipe_password();
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.wipe_password();
    }
}

pub(crate) fn create(s: &mut App, which: impl Which) {
    open(s, which, Flow::create(passkey_offered(s)));
}

pub(crate) fn open(s: &mut App, which: impl Which, flow: Flow) {
    let view = s.view_of(which).id.clone();
    s.open_dialog(
        which,
        Dialog::RecoveryChoice(Box::new(Opened {
            flow,
            check_line: None,
            words: None,
            password: std::array::from_fn(|_| TextEdit::default().secure()),
            file: None,
            view,
            attempt: 0,
            open_failure: Default::default(),
        })),
    );
}

pub(crate) fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::RecoveryChoice(opened) => Some(opened),
        _ => None,
    }
}

pub(crate) fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::RecoveryChoice(opened) => Some(opened),
        _ => None,
    }
}

fn way_key(way: Way) -> &'static str {
    match way {
        Way::Passkey => PASSKEY,
        Way::Password => PASSWORD,
        Way::Paper => PAPER,
    }
}

fn plain(
    s: &App,
    key: &'static str,
    label: &'static str,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(s, key, label, Weight::Plain).bind(|el| {
        el.focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(press)
    })
}

fn file_box(s: &App, file: &rules::File) -> El {
    named_file(s, FILE, &file.name, &words::file_line(file.way, file.size))
}

fn save_title(way: Way) -> &'static str {
    match way {
        Way::Passkey => passkey_words::SAVE_TITLE,
        _ => words::PASSWORD_SAVE_TITLE,
    }
}

fn save_body(
    s: &InWindow,
    opened: &Opened,
    file: &rules::File,
    body: &mut Vec<El>,
) -> &'static str {
    match file.way {
        Way::Passkey => {
            if let Some(ids) = &opened.flow.prepared {
                body.push(para(
                    s,
                    &words::passkey_save_body(&passkey_words::passkey_name(&ids.recovery_key_id)),
                ));
            }
        }
        _ => {
            body.push(para(s, words::PASSWORD_SAVE_BODY));
        }
    }
    body.push(file_box(s, file));
    save_title(file.way)
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let mut foot = Foot::new([]);
    let mut body = Vec::new();
    let notice_of = |line: &str| notice(s, line, false).key(NOTICE);
    let create = matches!(opened.flow.scope, Scope::Create);
    let title = match &opened.flow.step {
        Step::Choose { checking, notice } => {
            // From Manage's Make a copy…, the same choice makes another
            // file for the kept key, and its Continue sends nothing.
            let copy = !create;
            body.push(para(
                s,
                if copy {
                    words::COPY_BODY
                } else {
                    words::CHOOSE_BODY
                },
            ));
            body.push(radio_cards(
                s,
                actions::ways(s, &opened.flow.scope),
                opened.flow.way,
                |way| (way_key(way).into(), words::card(way)),
                actions::pick,
            ));
            body.extend(opened.check_line.as_deref().or(*notice).map(notice_of));
            foot.cancel = true;
            foot.note = checking.then(|| key_words::CHECKING.into());
            foot.actions.push(button(
                s,
                CONTINUE,
                key_words::CONTINUE,
                !checking && (copy || check_ready(s)),
                actions::continue_pressed,
            ));
            if copy {
                words::COPY_TITLE
            } else {
                words::CHOOSE_TITLE
            }
        }
        Step::Password { checking, notice } => {
            body.push(para(s, words::PASSWORD_BODY));
            let window = s.id();
            for (at, (key, label)) in [(FIRST, words::PASSWORD), (AGAIN, words::AGAIN)]
                .into_iter()
                .enumerate()
            {
                body.push(masked_field(
                    s,
                    key,
                    label,
                    &opened.password[at],
                    !checking,
                    move |s| {
                        s.editor_or_spare(|s| {
                            opened_mut(s, window).map(|opened| &mut opened.password[at])
                        })
                    },
                ));
            }
            body.push(text(words::MINIMUM).font(TEXT).color(s.palette.ink_3));
            let [first, second] = &opened.password;
            let validation = rules::password_notice(&first.text, &second.text);
            body.extend(
                validation
                    .or(opened.check_line.as_deref())
                    .or(*notice)
                    .map(notice_of),
            );
            foot.cancel = true;
            foot.note = checking.then(|| {
                if create {
                    words::MAKING
                } else {
                    key_words::CHECKING
                }
                .into()
            });
            if create && !checking {
                foot.actions
                    .push(plain(s, BACK, words::BACK, actions::back));
            }
            // The first field can be finished before typing in the second.
            // A press never sends unless both fields are valid and equal.
            foot.actions.push(button(
                s,
                MAKE,
                words::MAKE,
                !checking && validation.is_none() && (create || check_ready(s)),
                actions::make_pressed,
            ));
            words::PASSWORD_TITLE
        }
        Step::Passkey(step) => {
            let name = opened
                .flow
                .prepared
                .as_ref()
                .map(|ids| passkey_words::passkey_name(&ids.recovery_key_id))
                .unwrap_or_default();
            body.push(para(s, &words::passkey_body(&name)));
            foot.cancel = true;
            foot.note = Some(
                match step {
                    passkey::Step::Passkey { .. } => passkey_words::IN_PASSKEY_WINDOW,
                    _ => words::MAKING,
                }
                .into(),
            );
            foot.actions.push(button(
                s,
                SAVE,
                passkey_words::SAVE,
                false,
                actions::save_pressed,
            ));
            words::PASSKEY_TITLE
        }
        Step::Save {
            file,
            choosing,
            notice,
        } => {
            let title = save_body(s, opened, file, &mut body);
            body.extend(notice.as_deref().map(notice_of));
            foot.cancel = true;
            foot.note = opened.flow.prepared.as_ref().map(|ids| {
                words::deadline(&alfonso_core::model::clock(ids.expires_at_ms, s.zone()))
            });
            foot.actions.push(button(
                s,
                SAVE,
                passkey_words::SAVE,
                !choosing,
                actions::save_pressed,
            ));
            title
        }
        Step::Confirming { saved, .. } => {
            body.push(para(s, &words::kept_file(&saved.folder, &saved.file.name)));
            body.push(file_box(s, &saved.file));
            foot.note = Some(words::KEEPING.into());
            foot.actions.push(button(
                s,
                SAVE,
                passkey_words::SAVE,
                false,
                actions::save_pressed,
            ));
            save_title(saved.file.way)
        }
        Step::Saved {
            saved,
            showing_words,
        } => {
            let title = if create {
                body.push(para(s, &words::kept_file(&saved.folder, &saved.file.name)));
                body.push(para(s, words::kept_opens(saved.file.way)));
                if *showing_words && let Some(words) = &opened.words {
                    body.push(para(s, self::words::WORDS_NOTE));
                    body.push(crate::ui::secret_words::shown_grid(
                        s,
                        super::recovery_key::GRID,
                        key_words::WORDS_LABEL,
                        words.each(),
                    ));
                }
                foot.actions.push(plain(
                    s,
                    SHOW_WORDS,
                    if *showing_words {
                        words::HIDE_WORDS
                    } else {
                        words::SHOW_WORDS
                    },
                    actions::toggle_words,
                ));
                words::KEPT_TITLE
            } else {
                body.push(para(s, &passkey_words::saved_in(&saved.folder)));
                body.push(file_box(s, &saved.file));
                body.push(para(s, words::PASSWORD_RECOVER));
                words::PASSWORD_SAVED_TITLE
            };
            foot.actions.push(plain(
                s,
                SHOW_FILE,
                passkey_words::SHOW_IN_FOLDER,
                actions::reveal,
            ));
            if let Some(failure) = opened.open_failure.failure() {
                body.push(crate::ui::open_failure::draw(
                    s,
                    failure,
                    "recovery-open-failure",
                    BODY_TAB,
                ));
            }
            foot.actions
                .push(button(s, DONE, key_words::DONE, true, super::close));
            title
        }
        Step::Verify {
            restarting,
            refusal,
            notice: line,
            ..
        } => {
            body.push(para(s, words::UNSURE_BODY));
            body.push(notice(s, words::UNSURE_NOTICE, true));
            body.extend((*line).or(*refusal).map(notice_of));
            foot.note = restarting.then(|| key_words::RESTARTING.into());
            foot.actions.push(button(
                s,
                RESTART,
                key_words::RESTART,
                !restarting,
                actions::restart,
            ));
            words::UNSURE_TITLE
        }
        Step::NotKept { refusal } => {
            body.push(para(s, words::NOT_KEPT_BODY));
            body.extend(refusal.map(notice_of));
            foot.cancel = true;
            foot.actions.push(button(
                s,
                START_AGAIN,
                key_words::START_AGAIN,
                true,
                actions::back,
            ));
            words::NOT_KEPT_TITLE
        }
    };
    Frame {
        width: WIDTH,
        label: title.into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .children(body),
        foot,
    }
}

fn check_ready(s: &App) -> bool {
    use crate::panes::sign_ins::recovery as page;
    page::check_ready(s, page::shown_now(s))
}
