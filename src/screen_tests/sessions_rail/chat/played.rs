//! Whole recorded chats in a quick session's pane, told notice by notice by the
//! watch on its computer. They are the recordings that a Fonso's pane is held to
//! (`screen_tests::chat_still::listed`), and the pane is held to the same: no
//! row passes another, goes or moves by itself, and whoever leaves the chat and
//! comes back finds it as it was. So does whoever loses the computer's link.

use std::sync::atomic::Ordering;
use std::time::Duration;

use alfonso_chat::list::shared::{Answer, View};
use alfonso_core::wire::transcript::Key as Pair;

use super::*;
use crate::chat::levels::Level;
use crate::screen_tests::chat_still::listed::{
    Plays, every, play_list, plays_to_the_turns_end, recorded, same_place,
};
use crate::source::quick_sessions::chats::set_level;

struct Session {
    rig: Rig,
    a: Arc<Recorder>,
    chat: QuickChatKey,
    listed: Pair,
    /// What the watch told last.
    last: Answer,
    /// The window came back to the session, whose watch opens again then.
    is_back: bool,
}

impl Session {
    /// Studio's session, whose watch opens with `opened`.
    fn new(opened: &Answer, level: Level) -> Self {
        let mut rig = connected((1280., 560.));
        crate::chat::pane::ARRIVALS_GLIDE.set(true);
        rig.rt.set_system_reduced_motion(false);
        rig.rt.state.test_reveal_at = Some(std::time::Instant::now());
        let a = rig.pair("fa", A);
        let row = row_of(Runner::ModelRunner.receipt(), A, "Studio", "qs_a");
        a.script.set_rows(vec![row]);
        rig.until("Studio's row listed", |rig| rig.rows(1, A) == ["qs_a"]);
        rig.ready_paired(A, &a);
        rig.until("the list notes a ready computer", |rig| {
            rig.rail(1).is_some_and(|rail| rail.ready)
        });
        a.script
            .queue_made_watch("session.chat_watch", vec![json!(opened)]);
        queue_details(&a);
        click_row(&mut rig.rt, A, "qs_a");
        let chat = shown(&rig).expect("the row's chat shows");
        let listed = chat.listed();
        rig.rt.update(|s, _| {
            set_level(s, FIRST, &chat, level);
        });
        rig.until("the chat drawn", |rig| {
            let list = rig.rt.state.data.held_chat_list(&listed);
            list.is_some_and(|list| list.held().chat().is_some())
                && rig.host().chats.details(&chat).is_some()
        });
        let mut own = Self {
            rig,
            a,
            chat,
            listed,
            last: opened.clone(),
            is_back: false,
        };
        settle(&mut own.rig.rt, 6);
        assert_eq!(own.rig.host().chats.level_of(&own.chat), level);
        own
    }

    /// The link to the session's computer goes, and another takes its place.
    /// The chat's watch opens there with nothing new.
    fn changes_its_link(&mut self) {
        self.rig.link("fa", None);
        settle(&mut self.rig.rt, 4);
        self.queue_watch();
        self.a.take_captured();
        self.rig.link("fa", Some(&self.a));
        self.rig.ready_again(A, &self.a);
        self.until_watched();
    }

    /// The next watch of the chat opens with nothing that the last one hadn't told.
    fn queue_watch(&self) {
        let last = &self.last;
        let nothing_new = Answer::told(&last.log, View::Full, last.as_of, last.as_of);
        let script = &self.a.script;
        script.queue_made_watch("session.chat_watch", vec![json!(nothing_new)]);
        queue_details(&self.a);
    }

    fn until_watched(&mut self) {
        let a = self.a.clone();
        self.rig.until("the chat watched again", |_| {
            let asked = super::chat_requests(&a);
            asked.iter().any(|method| method == "session.chat_watch")
        });
        self.rig.settle();
    }
}

fn queue_details(a: &Recorder) {
    a.script
        .queue_reply(Archive::ChatV2, &Runner::ModelRunner.sample("02-details"));
}

impl Plays for Session {
    fn rt(&mut self) -> &mut Runtime<App> {
        &mut self.rig.rt
    }

    fn drawn(&self) -> &Runtime<App> {
        &self.rig.rt
    }

    fn chat(&self) -> &Pair {
        &self.listed
    }

    fn keys(&self) -> Vec<String> {
        let subject = crate::chat::subject::Subject::quick(&self.chat);
        let rt = &self.rig.rt;
        let reader = rt.state.chat_reader(FIRST, pane(rt), subject.key());
        reader.expect("the pane shows the chat").row_keys()
    }

    /// No frame is drawn before the notice has come, so that the next one shows
    /// what it does.
    fn hears(&mut self, notice: &Answer) {
        if std::mem::take(&mut self.is_back) {
            self.until_watched();
        }
        self.last = notice.clone();
        let before = self.rig.wakes.load(Ordering::SeqCst);
        self.a.frame("session.chat_watch", &json!(notice));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while self.rig.wakes.load(Ordering::SeqCst) == before {
            assert!(
                std::time::Instant::now() < deadline,
                "the notice never came"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn leaves(&mut self) {
        self.rig.rt.update(crate::rail::quick_area::back);
        assert_eq!(shown(&self.rig), None);
    }

    fn returns(&mut self) {
        self.queue_watch();
        self.a.take_captured();
        self.is_back = true;
        self.rig.rt.update(|s, _| {
            assert!(area::open_chat(s, FIRST, &row_key(A, "qs_a")));
        });
    }
}

#[test]
fn a_played_session_keeps_its_order_and_is_found_as_it_was_left_at_its_end() {
    every(|name, level| play_list(Session::new, name, level, false));
}

#[test]
fn a_played_session_keeps_its_order_and_is_found_as_it_was_left_scrolled_up() {
    every(|name, level| play_list(Session::new, name, level, true));
}

#[test]
fn nothing_goes_or_changes_its_place_when_a_sessions_turn_ends() {
    every(|name, level| plays_to_the_turns_end(Session::new, name, level));
}

#[test]
fn a_session_stands_as_it_did_when_another_link_takes_the_place_of_its_own() {
    every(|name, level| {
        let (opened, notices) = recorded(name);
        for up in [false, true] {
            let mut played = Session::new(&opened, level);
            for notice in &notices {
                played.hears(notice);
                settle(played.rt(), 2);
            }
            played.rests();
            if up {
                played.scrolls_up();
            }
            let before = played.in_sight();
            assert!(before.len() > 3, "{name}: {before:?}");
            played.changes_its_link();
            played.rests();
            let what = format!("{name}, scrolled up: {up}");
            same_place(&before, &played.in_sight(), &what);
        }
    });
}
