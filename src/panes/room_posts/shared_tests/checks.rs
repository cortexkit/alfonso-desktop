//! Repair, and Dismiss, Delete and Edit under a write the hub refused,
//! when the press may not be the person's own: what asks the computer
//! check, what passes the input gate and when, what goes out, and which
//! changes end a check still waiting.

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::panes::room::shared as rules;
use alfonso_core::wire::rooms::{self as wire, Dismissal};
use alfonso_core::wire::{Link, Op, request};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::{AppConfirmScreenReaderOutcome as Outcome, CallError};

use super::{DISMISS, REPAIR, ROOM, result, vector};
use crate::panes::room_posts::send;
use crate::screen_tests::{assert_put_back, click, let_pass, look, rect_of, settle, window_of};
use crate::shared_room_scenes as scenes;
use crate::source::Data;
use crate::source::connection::testing::LinkControl;
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::{App, WindowId};
use crate::views::Component;

const CANCELLED: &str = "Action cancelled.";
const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
/// The damaged room of the repair sample.
const DAMAGED: &str = "rm_damaged_owner";
/// The room whose invitation and leave the hub refused.
const REFUSING: &str = "<forged-room-id>";
/// The room whose creation the hub refused.
const UNMADE: &str = "<refused-room-id>";
const MEMBERSHIP: &str = include_str!(
    "../../../../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/read-lifecycle-rejected.json"
);
const CREATE_REFUSED: &str = include_str!(
    "../../../../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/list-create-rejected.json"
);
const DAMAGED_LIST: &str =
    include_str!("../../../../fixtures/shared-rooms-replies-v1/room-repair-v1/gapped-list.json");
/// The words of the refused post, which Edit puts back.
const REFUSED_WORDS: &str = "Rate-limited operator post";
/// What the person had written in the refused post's room.
const DRAFT: &str = "Keep this draft";

/// Each final press of a write a shared room's status lines offer, where
/// it is offered.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Write {
    /// Repair in its question, in the Room pane.
    Repair,
    /// Delete under a refused post in the Room pane.
    Delete,
    /// Edit under a refused post in the Room pane.
    Edit,
    /// Dismiss under a refused invitation, under the Room pane's posts.
    RoomDismiss,
    /// Dismiss under a refused invitation, in Members with no Room pane.
    MembersDismiss,
    /// Dismiss under a refused creation, in the room list.
    ListDismiss,
    /// Dismiss under a refused creation that the Room pane holds.
    CreationDismiss,
    /// Delete under a refused post, in the room dialog.
    DialogDelete,
    /// Edit under a refused post, in the room dialog.
    DialogEdit,
}

use Write::{
    CreationDismiss, Delete, DialogDelete, DialogEdit, Edit, ListDismiss, MembersDismiss, Repair,
    RoomDismiss,
};

const WRITES: [Write; 9] = [
    Repair,
    Delete,
    Edit,
    RoomDismiss,
    MembersDismiss,
    ListDismiss,
    CreationDismiss,
    DialogDelete,
    DialogEdit,
];

/// What a write's notice or question belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Family {
    Repair,
    Post,
    Membership,
    Creation,
}

impl Write {
    fn family(self) -> Family {
        match self {
            Repair => Family::Repair,
            Delete | Edit | DialogDelete | DialogEdit => Family::Post,
            RoomDismiss | MembersDismiss => Family::Membership,
            ListDismiss | CreationDismiss => Family::Creation,
        }
    }

    fn room(self) -> &'static str {
        match self.family() {
            Family::Repair => DAMAGED,
            Family::Post => ROOM,
            Family::Membership => REFUSING,
            Family::Creation => UNMADE,
        }
    }

    fn send_id(self) -> &'static str {
        match self.family() {
            Family::Repair => unreachable!("Repair puts nothing away"),
            Family::Post => "refused-post",
            Family::Membership => "invite-refused",
            Family::Creation => "create-refused",
        }
    }

    fn key(self) -> Dismissal {
        Dismissal::new(self.room(), Some(self.send_id())).unwrap()
    }

    fn edits(self) -> bool {
        matches!(self, Edit | DialogEdit)
    }

    fn dialog(self) -> bool {
        matches!(self, DialogDelete | DialogEdit)
    }

    /// The words the computer check is given.
    fn summary(self) -> String {
        match self {
            Repair => "Repair the selected room",
            Delete | DialogDelete => "Remove the rejected room post",
            Edit | DialogEdit => "Edit the rejected room post",
            _ => "Dismiss the selected room notice",
        }
        .to_owned()
    }

    fn op(self) -> Op {
        match self {
            Repair => Op::CoreRoomRepair,
            _ => Op::CoreRoomDismissRejected,
        }
    }

    /// The operation the gate passes for the write.
    fn operation(self) -> Operation {
        match self {
            Repair => Operation {
                kind: Op::CoreRoomRepair.name(),
                target: DAMAGED.into(),
                choice: "Repair".into(),
            },
            _ => rules::dismiss(&self.key()),
        }
    }

    /// The exact request the write sends.
    fn payload(self) -> Vec<u8> {
        let params = match self {
            Repair => wire::repair_params(DAMAGED),
            _ => self.key().params(),
        };
        request(self.op(), &params).2
    }

    fn component(self) -> Component {
        match self {
            MembersDismiss => Component::RoomMembers,
            ListDismiss => Component::RoomList,
            _ => Component::Room,
        }
    }

    /// The pane the write's control is drawn in.
    fn pane(self, rt: &Runtime<App>) -> u64 {
        if self.dialog() {
            return crate::dialog::room::PANE;
        }
        rt.state
            .view_of(crate::state::FIRST)
            .root
            .panes()
            .into_iter()
            .find(|&(_, shown)| shown == self.component())
            .unwrap_or_else(|| panic!("{self:?}: no pane"))
            .0
    }

    /// The key of the write's final control.
    fn control(self, rt: &Runtime<App>) -> String {
        let pane = self.pane(rt);
        let scope = match self {
            Repair => return format!("room-confirm-repair-{pane}"),
            Delete | Edit | DialogDelete | DialogEdit => "room-post",
            RoomDismiss => "room-write",
            MembersDismiss => "member-write",
            ListDismiss => "list-create",
            CreationDismiss => "room-create",
        };
        let action = if self.edits() { "edit" } else { "remove" };
        format!("{scope}-{action}-{pane}-{}", self.send_id())
    }
}

/// The scene each write is offered in.
fn scene(write: Write, s: &mut App) {
    match write {
        Repair => scenes::damaged(s),
        Delete | Edit => scenes::rejected(s),
        RoomDismiss => scenes::membership_refused(s),
        MembersDismiss => {
            scenes::membership_refused(s);
            crate::pane_alone(s, Component::RoomMembers);
        }
        ListDismiss => scenes::creation_refused(s),
        CreationDismiss => {
            scenes::creation_refused(s);
            s.windows.first_mut().panes.room_list.pick(UNMADE.into());
        }
        DialogDelete | DialogEdit => {
            scenes::rejected(s);
            crate::dialog::room::scenes::stage(s, ROOM, None, None, None);
        }
    }
}

/// The answer each write gets from the room's module.
fn reply(op: Op) -> Result<Vec<u8>, CallError> {
    match op {
        Op::CoreRoomRepair => Ok(result(&vector(REPAIR)["reply"])),
        Op::CoreRoomDismissRejected => Ok(vector(DISMISS)["reply"].to_string().into_bytes()),
        _ => Ok(json!({ "result": {} }).to_string().into_bytes()),
    }
}

/// The scene for `write`, with its checks going to a recorded connection:
/// linked, and on transport epoch 8 (the number of the connection the
/// checks belong to) for both the window and the recording. The room's
/// draft holds [`DRAFT`] for a post's controls, and Repair's question is
/// open. The gate's records start empty.
fn checked(write: Write) -> Runtime<App> {
    let mut rt = window_of((1280., 820.));
    checked_in(&mut rt, write);
    rt
}

fn checked_in(rt: &mut Runtime<App>, write: Write) {
    rt.update(move |s, _| {
        scene(write, s);
        s.model.source = alfonso_core::model::Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.room_calls = Some(send::Calls {
            sent: Vec::new(),
            reply: Box::new(reply),
            post_authorizations: Vec::new(),
        });
    });
    settle(rt, 4);
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    if write.family() == Family::Post {
        rt.update(|s, _| send::edit(s, ROOM, |draft| draft.replace_text(DRAFT)));
    }
    settle(rt, 3);
    if write == Repair {
        ask_repair(rt);
    }
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    assert!(
        rect_of(rt, &write.control(rt)).is_some(),
        "{write:?} is not offered"
    );
}

/// One window that the cases about one write use in turn, each starting as
/// in a new one ([`checked`]).
struct InTurn {
    write: Write,
    rt: Runtime<App>,
    /// What the window showed as the first case began; none before that.
    new: Option<Vec<String>>,
}

impl InTurn {
    fn new(write: Write) -> Self {
        Self {
            write,
            rt: window_of((1280., 820.)),
            new: None,
        }
    }

    /// The window for the case `what`. Everything the case before it did to
    /// the rooms, their writes and the check is dropped and made anew, as
    /// [`checked_in`] makes it, and the window must then show what it showed
    /// when it was new.
    fn checked(&mut self, what: &str) -> &mut Runtime<App> {
        self.again();
        self.as_new(what)
    }

    /// The same with a connection that takes queued changes ([`go_live`]).
    fn live(&mut self, what: &str) -> (&mut Runtime<App>, LinkControl) {
        self.again();
        let link = go_live(&mut self.rt);
        (self.as_new(what), link)
    }

    fn again(&mut self) {
        let rt = &mut self.rt;
        if self.new.is_some() {
            rt.update(|s, tx| {
                tx.blur();
                s.close_dialog(s.windows.first_id());
                *s.live = None;
                *s.panes.room_posts = Default::default();
                s.windows.first_mut().boxes.rooms = Default::default();
                *s.data.rooms = Default::default();
                *s.data.room_writes = Default::default();
                *s.data.room_dismissals = Default::default();
                *s.data.room_creations = Default::default();
                s.screen_reader = Default::default();
                // What the check that ended said, which goes by itself.
                *s.windows.first_mut().page_toast = None;
            });
            rt.pointer_move(-1., -1.);
            // Long enough that the next click is no second one of a pair.
            let_pass(rt, 1.);
        }
        checked_in(rt, self.write);
    }

    fn as_new(&mut self, what: &str) -> &mut Runtime<App> {
        let rt = &mut self.rt;
        let new = self.new.get_or_insert_with(|| look(rt));
        assert_put_back(rt, new, what);
        assert_nothing_done(rt, self.write, what);
        rt
    }
}

/// Opens Repair's question with a click, which sends and asks nothing.
fn ask_repair(rt: &mut Runtime<App>) {
    let pane = Repair.pane(rt);
    press(rt, &format!("room-ask-repair-{pane}"));
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing control {key}"));
    click(rt, rect);
    settle(rt, 3);
}

fn focus(rt: &mut Runtime<App>, key: String) {
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// Return with its physical key behind it, down and then up, as the
/// person's own keyboard sends it.
fn physical_return(rt: &mut Runtime<App>) {
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Enter,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            },
            None,
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

fn assistive(rt: &mut Runtime<App>, control: &str) {
    assert!(
        rt.accessibility_action(control, Action::Click, None),
        "no {control} to press"
    );
    rt.frame(0.);
    settle(rt, 2);
}

/// The kinds of press that reach a final control.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Pointer,
    /// Return with its physical key behind it.
    PhysicalKey,
    /// Return with no physical key behind it.
    LogicalKey,
    /// A screen reader's press.
    Assistive,
}

const KINDS: [Kind; 4] = [
    Kind::Pointer,
    Kind::PhysicalKey,
    Kind::LogicalKey,
    Kind::Assistive,
];

impl Kind {
    fn hardware(self) -> bool {
        matches!(self, Kind::Pointer | Kind::PhysicalKey)
    }
}

/// The final press of `write`, of the kind `kind`.
fn final_press(rt: &mut Runtime<App>, write: Write, kind: Kind) {
    let control = write.control(rt);
    match kind {
        Kind::Pointer => press(rt, &control),
        Kind::PhysicalKey => {
            focus(rt, control);
            physical_return(rt);
        }
        Kind::LogicalKey => {
            focus(rt, control);
            key(rt, Key::Enter);
        }
        Kind::Assistive => assistive(rt, &control),
    }
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

fn asks(rt: &mut Runtime<App>) -> &mut Vec<Asked> {
    &mut recorder(rt).asks
}

/// Each check's words and whether its answer could stand for a later
/// action, as the connection was given them.
fn prompts(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    asks(rt)
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

/// The kind of each press that passed the gate for a write since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

/// What went to the room's module, leaving out read marks.
fn writes(rt: &Runtime<App>) -> Vec<(Op, Vec<u8>)> {
    rt.state
        .room_calls
        .as_ref()
        .unwrap()
        .sent
        .iter()
        .filter(|(op, _)| *op != Op::CoreRoomMarkRead)
        .cloned()
        .collect()
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    asks(rt)[at].answer(outcome, now)
}

fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

fn declined() -> Outcome {
    Outcome::Declined {
        reason: "person".into(),
        retry_after_ms: None,
    }
}

/// What the room's message box holds, as every window shows it.
fn draft(rt: &Runtime<App>) -> String {
    rt.state
        .panes
        .room_posts
        .drafts
        .of(ROOM)
        .map(|draft| draft.text.clone())
        .unwrap_or_default()
}

/// Asserts that nothing passed the gate or went out.
fn assert_nothing_sent(rt: &mut Runtime<App>, case: &str) {
    assert_eq!(crate::gate::take_attempted(), [], "{case}: attempted");
    assert_eq!(crate::gate::take_authorized(), [], "{case}: authorized");
    assert_eq!(admitted(rt), [], "{case}: admitted");
    assert_eq!(writes(rt), [], "{case}: written");
}

/// Asserts that nothing passed the gate or went out, and that nothing
/// shows the write done: the notice is still offered and not being put
/// away, Repair's question is still open with no repair under way, and the
/// room's draft is as it was.
fn assert_nothing_done(rt: &mut Runtime<App>, write: Write, case: &str) {
    assert_nothing_sent(rt, case);
    match write {
        Repair => {
            assert_eq!(
                rt.state.data.room_writes.repair_status(DAMAGED),
                None,
                "{case}: a repair shows as under way"
            );
            assert!(
                rt.state.panes.room_posts.repair.asking(DAMAGED).is_some(),
                "{case}: the question closed"
            );
        }
        _ => assert!(
            !rt.state.data.room_dismissals.hidden(&write.key()),
            "{case}: the notice shows as put away"
        ),
    }
    if write.family() == Family::Post {
        assert_eq!(draft(rt), DRAFT, "{case}: the draft changed");
    }
}

/// Asserts that `write` went out once, exactly, after passing the gate
/// once with a press of the kind `press`, and that later frames send
/// nothing more.
fn assert_wrote_once(rt: &mut Runtime<App>, write: Write, press: Press, case: &str) {
    assert_eq!(
        crate::gate::take_authorized(),
        [write.operation()],
        "{case}: authorized"
    );
    assert_eq!(admitted(rt), [press], "{case}: admitted");
    assert_eq!(
        writes(rt),
        [(write.op(), write.payload())],
        "{case}: written"
    );
    settle(rt, 6);
    rt.frame(1.);
    assert_eq!(writes(rt).len(), 1, "{case}: sent again");
    assert_eq!(admitted(rt), [], "{case}: admitted again");
    match write {
        Repair => assert!(
            rt.state.panes.room_posts.repair.asking(DAMAGED).is_none(),
            "{case}: the question stayed open after the repair went"
        ),
        Edit | DialogEdit => assert_eq!(
            draft(rt),
            format!("{DRAFT}\n{REFUSED_WORDS}"),
            "{case}: Edit's words were not put back after the draft"
        ),
        Delete | DialogDelete => assert!(
            !draft(rt).contains(REFUSED_WORDS),
            "{case}: Delete put the post's words back"
        ),
        _ => {}
    }
}

/// Asks one check for `write` by a screen reader's press, with nothing
/// done before its answer.
fn open_check(rt: &mut Runtime<App>, write: Write) {
    let before = asks(rt).len();
    let control = write.control(rt);
    assistive(rt, &control);
    assert_eq!(asks(rt).len(), before + 1, "{write:?} asked no check");
    assert_eq!(
        prompts(rt)[before],
        (write.summary(), false),
        "{write:?}: the check's words"
    );
    assert_nothing_done(rt, write, &format!("{write:?} before the answer"));
}

/// Confirms check `at` and asserts that `write` went out once, as a screen
/// reader's press.
fn confirm_writes(rt: &mut Runtime<App>, at: usize, write: Write, case: &str) {
    assert!(answer(rt, at, confirmed()), "{case}: the check had ended");
    rt.frame(0.);
    assert_wrote_once(rt, write, Press::Assistive, case);
}

/// One final press of the write of `window`, of the kind `kind`: the person's own click
/// or Return writes at once, and any other press asks one computer check,
/// passes nothing at the gate, writes nothing and shows nothing done until
/// it is confirmed. Either way the write goes once, as the same request.
fn final_press_case(window: &mut InTurn, kind: Kind) {
    let write = window.write;
    let case = format!("{write:?} by {kind:?}");
    let rt = window.checked(&case);
    final_press(rt, write, kind);
    if kind.hardware() {
        assert_eq!(prompts(rt), [], "{case}: asked");
        assert_wrote_once(rt, write, Press::Direct, &case);
    } else {
        assert_eq!(prompts(rt), [(write.summary(), false)], "{case}: asked");
        settle(rt, 4);
        assert_nothing_done(rt, write, &format!("{case} before the answer"));
        confirm_writes(rt, 0, write, &case);
    }
    assert_eq!(
        prompts(rt).len(),
        usize::from(!kind.hardware()),
        "{case}: asked again"
    );
    assert_eq!(spoken(rt), [], "{case}: spoke");
}

// A click or the person's own Return writes at once. A screen reader's
// press, and Return with no physical key behind it, ask one computer check
// first ([`final_press_case`]), in every place the writes are offered.
#[test]
fn each_kind_of_final_press_writes_at_once_or_asks_one_check_first() {
    for write in WRITES {
        let mut window = InTurn::new(write);
        for kind in KINDS {
            final_press_case(&mut window, kind);
        }
    }
}

// A check that is declined, whose answer is lost, that the person's own
// click on the same control supersedes, or that ends as a script starts
// driving the window, passes nothing at the gate, writes nothing and takes
// no late answer. The direct click writes once itself; a window a script
// drives takes no press of any kind after. After the others, a fresh press
// asks again and writes once.
#[test]
fn an_ended_check_writes_nothing_and_a_fresh_press_writes_once() {
    for write in WRITES {
        let mut window = InTurn::new(write);
        for case in ["declined", "lost", "direct press", "scripted"] {
            let label = format!("{write:?}, {case}");
            let rt = window.checked(&label);
            open_check(rt, write);
            let mut said = Vec::new();
            match case {
                "declined" => {
                    assert!(answer(rt, 0, declined()), "{label}");
                    rt.frame(0.);
                    said.push((first(rt), CANCELLED));
                }
                "lost" => {
                    asks(rt)[0].lose();
                    rt.frame(0.);
                    said.push((first(rt), UNAVAILABLE));
                }
                "direct press" => final_press(rt, write, Kind::Pointer),
                _ => {
                    rt.update(|s, _| s.windows.first_mut().gate.look_only());
                    rt.frame(0.);
                }
            }
            assert!(asks(rt)[0].closed(), "{label}: the check still waits");
            if !matches!(case, "declined" | "lost") {
                assert!(
                    !answer(rt, 0, confirmed()),
                    "{label}: the window still took the answer"
                );
            }
            settle(rt, 4);
            assert_eq!(spoken(rt), said, "{label}");
            if case == "direct press" {
                assert_eq!(asks(rt).len(), 1, "{label}: asked again");
                assert_wrote_once(rt, write, Press::Direct, &label);
                continue;
            }
            assert_nothing_done(rt, write, &label);
            if case == "scripted" {
                for kind in KINDS {
                    final_press(rt, write, kind);
                }
                assert_eq!(asks(rt).len(), 1, "{label}: asked again");
                assert_nothing_done(rt, write, &format!("{label}, pressed again"));
                continue;
            }
            open_check(rt, write);
            confirm_writes(rt, 1, write, &format!("{label}, a fresh press"));
        }
    }
}

// Opening Repair's question, cancelling it and moving the keyboard about
// it ask the computer nothing and send nothing, whatever kind of press
// does it. Cancelling the question, or cancelling and asking it again for
// the same room before the window polls, ends a check waiting on the
// question's Repair: its late answer writes nothing. A fresh press on the
// question then open asks again and repairs once.
#[test]
fn repair_question_moves_ask_nothing_and_a_new_asking_ends_an_older_check() {
    let mut rt = checked(Repair);
    let pane = Repair.pane(&rt);
    let ask = format!("room-ask-repair-{pane}");
    let cancel = format!("room-cancel-repair-{pane}");
    let open = |rt: &Runtime<App>| rt.state.panes.room_posts.repair.asking(DAMAGED);
    assistive(&mut rt, &cancel);
    assert_eq!(open(&rt), None, "a screen reader's Cancel");
    focus(&mut rt, ask.clone());
    key(&mut rt, Key::Enter);
    assert!(open(&rt).is_some(), "Return on Repair with no physical key");
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Tab);
    focus(&mut rt, cancel.clone());
    key(&mut rt, Key::Enter);
    assert_eq!(open(&rt), None, "Return on Cancel with no physical key");
    assistive(&mut rt, &ask);
    assert!(open(&rt).is_some(), "a screen reader's Repair");
    assert_eq!(prompts(&mut rt), [], "opening, cancelling and moving asked");
    assert_nothing_done(&mut rt, Repair, "opening, cancelling and moving");
    for case in ["cancelled", "cancelled and asked again"] {
        open_check(&mut rt, Repair);
        let at = asks(&mut rt).len() - 1;
        let asking = open(&rt);
        match case {
            "cancelled" => press(&mut rt, &cancel),
            _ => {
                rt.update(|s, _| {
                    s.panes.room_posts.repair.cancel();
                    s.panes.room_posts.repair.ask(DAMAGED);
                });
                assert_ne!(open(&rt), asking, "{case}: the same asking");
                rt.frame(0.);
            }
        }
        assert!(
            asks(&mut rt)[at].cancelled(),
            "{case}: the check still waits"
        );
        assert!(
            !answer(&mut rt, at, confirmed()),
            "{case}: the window still took the answer"
        );
        settle(&mut rt, 4);
        assert_nothing_sent(&mut rt, case);
        assert_eq!(rt.state.data.room_writes.repair_status(DAMAGED), None);
        if case == "cancelled" {
            ask_repair(&mut rt);
        }
    }
    assert_eq!(spoken(&mut rt), []);
    open_check(&mut rt, Repair);
    confirm_writes(&mut rt, 2, Repair, "a fresh press");
}

/// Lands a read of a room's posts recorded in `saved`, its body changed by
/// `edit`, as a read of the room lands.
fn land_read(data: &mut Data, saved: &str, edit: impl FnOnce(&mut Value)) {
    let mut exchange: Value = serde_json::from_str(saved).unwrap();
    let body = reply_body(&mut exchange);
    edit(body);
    let id = body["snapshot"]["room"]["roomId"]
        .as_str()
        .unwrap()
        .to_owned();
    let (feed, writes) = data.sample_room_feed(&id);
    feed.apply_detail(
        writes,
        &id,
        Ok(wire::decode_detail(&result(body)).unwrap()),
        None,
    );
    *data.room_rows_version += 1;
}

/// Lands a read of the room list recorded in `saved`, its body changed by
/// `edit`.
fn land_list(data: &mut Data, saved: &str, edit: impl FnOnce(&mut Value)) {
    let mut exchange: Value = serde_json::from_str(saved).unwrap();
    let body = reply_body(&mut exchange);
    edit(body);
    data.apply_room_list(wire::decode_list(&result(body)).unwrap());
}

/// A recorded reply's body, whether the reply is bare or wrapped in
/// `result`.
fn reply_body(exchange: &mut Value) -> &mut Value {
    if exchange["reply"].get("result").is_some() {
        &mut exchange["reply"]["result"]
    } else {
        &mut exchange["reply"]
    }
}

/// Lands the read that shows `write`'s notice or room, changed by `edit`.
fn land(data: &mut Data, write: Write, edit: impl FnOnce(&mut Value)) {
    match write.family() {
        Family::Repair => land_list(data, DAMAGED_LIST, edit),
        Family::Post => land_read(data, scenes::REJECTED, edit),
        Family::Membership => land_read(data, MEMBERSHIP, edit),
        Family::Creation => land_list(data, CREATE_REFUSED, edit),
    }
}

/// Makes the change `case` to what the connection says of `write`'s
/// notice or room.
fn alter(data: &mut Data, write: Write, case: &str) {
    let room = write.room();
    match case {
        "notice gone" => land(data, write, |body| {
            body["pending"].as_array_mut().unwrap().remove(0);
        }),
        "reason changed" => land(data, write, |body| {
            body["pending"][0]["reason"] = json!("forbidden");
        }),
        "words changed" => land(data, write, |body| {
            body["pending"][0]["text"] = json!("Other words");
        }),
        "creation retitled" => land(data, write, |body| {
            body["pending"][0]["title"] = json!("Another title");
        }),
        "an identical reply" => land(data, write, |_| {}),
        "another room changed" => land(data, write, |body| {
            body["rooms"][0]["room"]["title"] = json!("A renamed room");
        }),
        "put away elsewhere" => {
            assert!(data.room_dismissals.begin(&write.key()));
        }
        "another notice put away" => {
            let leave = Dismissal::new(REFUSING, Some("leave-refused")).unwrap();
            assert!(data.room_dismissals.begin(&leave));
        }
        "room retitled" => data.rooms.rows.get_mut(room).unwrap().title = "Renamed room".into(),
        "an unread count" => data.apply_room_counts(room, 3, 1),
        "repair under way" => {
            assert!(data.update_room_feed(DAMAGED, |feed, writes| {
                writes.begin_repair(feed, DAMAGED)
            }));
        }
        _ => panic!("no change {case}"),
    }
}

/// The changes that end a check on `write`, and those that leave it.
fn changes(write: Write) -> (Vec<&'static str>, Vec<&'static str>) {
    let (mut ending, mut holding) = match write.family() {
        Family::Repair => (
            vec!["repair under way", "room retitled"],
            vec!["an identical reply", "an unread count"],
        ),
        Family::Post => (
            vec![
                "notice gone",
                "reason changed",
                "words changed",
                "put away elsewhere",
                "room retitled",
            ],
            vec!["an identical reply", "an unread count"],
        ),
        Family::Membership => (
            vec![
                "notice gone",
                "reason changed",
                "put away elsewhere",
                "room retitled",
            ],
            vec![
                "an identical reply",
                "an unread count",
                "another notice put away",
            ],
        ),
        Family::Creation => (
            vec![
                "notice gone",
                "reason changed",
                "creation retitled",
                "put away elsewhere",
            ],
            vec!["an identical reply", "another room changed"],
        ),
    };
    if write.edits() {
        ending.push("draft edited");
    } else if write.family() == Family::Post {
        holding.push("draft edited");
    }
    if write.dialog() {
        ending.push("dialog closed");
    }
    (ending, holding)
}

// A check ends, silently and writing nothing, once the window no longer
// offers what was pressed: the notice gone, changed or put away from
// elsewhere, the room retitled, a creation retitled, a repair already
// under way, the room dialog closed, or for Edit the room's draft edited
// while it waited, which keeps the words written. Its late answer is not
// taken. An identical reply, an unread count, another room changing and
// another notice put away leave it to write once.
#[test]
fn a_change_to_what_was_pressed_ends_its_check_but_other_changes_do_not() {
    for write in WRITES {
        let mut window = InTurn::new(write);
        let (ending, holding) = changes(write);
        for case in ending.iter().chain(&holding).copied() {
            let label = format!("{write:?}, {case}");
            let holds = holding.contains(&case);
            let rt = window.checked(&label);
            open_check(rt, write);
            match case {
                "draft edited" => {
                    rt.update(|s, _| send::edit(s, ROOM, |draft| draft.insert(" and more")));
                }
                "dialog closed" => rt.update(crate::dialog::close),
                _ => rt.update(move |s, _| alter(&mut s.data, write, case)),
            }
            rt.frame(0.);
            assert_eq!(
                asks(rt)[0].cancelled(),
                !holds,
                "{label}: whether the check ended"
            );
            assert_eq!(answer(rt, 0, confirmed()), holds, "{label}");
            rt.frame(0.);
            settle(rt, 4);
            if holds {
                assert_wrote_once(rt, write, Press::Assistive, &label);
            } else {
                assert_nothing_sent(rt, &label);
            }
            if case == "draft edited" {
                let kept = format!("{DRAFT} and more");
                assert!(
                    draft(rt).starts_with(&kept),
                    "{label}: the words written while it waited were lost: {:?}",
                    draft(rt)
                );
            }
            assert_eq!(spoken(rt), [], "{label}");
        }
    }
}

/// Gives the window a connection that takes queued changes, as a live
/// window's does.
fn go_live(rt: &mut Runtime<App>) -> LinkControl {
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| *s.live = Some(live));
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    settle(rt, 4);
    assert!(rt.state.data.link.is_connected());
    link
}

/// Queues a change from the connection; the window's next poll takes it.
fn queue(rt: &Runtime<App>, change: impl FnOnce(&mut Data) + Send + 'static) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
}

// Two changes from the connection taken in one poll, the first changing
// the notice, what it belongs to or the room pressed for and the second
// putting it back, still end the check. The same reply arriving again and
// a change that leaves the pressed write as it was leave it to write once.
#[test]
fn a_change_put_back_within_one_batch_of_arrivals_ends_its_check() {
    for write in WRITES {
        let mut window = InTurn::new(write);
        let (ending, holding) = changes(write);
        let ending = ending.into_iter().filter(|case| {
            matches!(
                *case,
                "notice gone" | "reason changed" | "words changed" | "room retitled"
            )
        });
        let holding = holding
            .into_iter()
            .filter(|case| !matches!(*case, "draft edited"));
        for (case, holds) in ending
            .map(|case| (case, false))
            .chain(holding.map(|case| (case, true)))
        {
            let label = format!("{write:?}, {case}");
            let (rt, _link) = window.live(&label);
            open_check(rt, write);
            queue(rt, move |data| alter(data, write, case));
            if !holds {
                let room = rt.state.data.rooms.rows.get(write.room()).cloned();
                queue(rt, move |data| {
                    if case == "room retitled" {
                        let room = room.unwrap();
                        data.rooms.rows.insert(room.id.clone(), room);
                    } else {
                        alter(data, write, "an identical reply");
                    }
                });
            }
            rt.frame(0.);
            assert_eq!(
                asks(rt)[0].cancelled(),
                !holds,
                "{label}: whether the check ended"
            );
            assert_eq!(answer(rt, 0, confirmed()), holds, "{label}");
            settle(rt, 4);
            if holds {
                assert_wrote_once(rt, write, Press::Assistive, &label);
            } else {
                assert_nothing_done(rt, write, &label);
            }
            assert_eq!(spoken(rt), [], "{label}");
        }
    }
}

/// Opens a second window, which stays inactive, and gives its key.
fn second_window(rt: &mut Runtime<App>) -> String {
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(rt, 2);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1);
    keys[0].to_owned()
}

// With a second window open, a check waiting on Edit in the first ends
// once the room's draft changes in the second, though the second never
// became active: the late answer writes nothing and the words written
// there stay. With the draft left alone, only the first window takes the
// answer and Edit goes once. A check on Delete ends once the person makes
// the second window active.
#[test]
fn a_draft_edited_or_a_window_activated_elsewhere_ends_a_check_in_the_first() {
    for (write, case) in [
        (Edit, "draft edited there"),
        (Edit, "left alone"),
        (Delete, "the other window activated"),
    ] {
        let label = format!("{write:?}, {case}");
        let mut rt = checked(write);
        let second = second_window(&mut rt);
        settle(&mut rt, 2);
        crate::gate::take_attempted();
        open_check(&mut rt, write);
        let in_second = |rt: &mut Runtime<App>, act: fn(&mut App, &mut rune::Tx)| {
            crate::screen_tests::window_draws::in_window(rt, &second, act);
        };
        match case {
            "draft edited there" => in_second(&mut rt, |s, tx| {
                let which = tx.window_key();
                send::editor(s, which, ROOM)
                    .after
                    .insert(" from the second window");
                send::keep_draft(s, which, ROOM);
            }),
            "the other window activated" => {
                in_second(&mut rt, |s, tx| crate::gate::focus(s, true, tx));
            }
            _ => {}
        }
        rt.frame(0.);
        let holds = case == "left alone";
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{label}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{label}");
        rt.frame(0.);
        settle(&mut rt, 4);
        if holds {
            assert_wrote_once(&mut rt, write, Press::Assistive, &label);
        } else {
            assert_nothing_done_but_the_draft(&mut rt, write, &label);
        }
        if case == "draft edited there" {
            assert_eq!(
                draft(&rt),
                format!("{DRAFT} from the second window"),
                "{label}: the words written there"
            );
        }
        assert_eq!(spoken(&mut rt), [], "{label}");
    }
}

/// [`assert_nothing_done`], but for a draft another window may have
/// changed.
fn assert_nothing_done_but_the_draft(rt: &mut Runtime<App>, write: Write, case: &str) {
    assert_nothing_sent(rt, case);
    assert!(
        !rt.state.data.room_dismissals.hidden(&write.key()),
        "{case}: the notice shows as put away"
    );
    assert!(
        !draft(rt).contains(REFUSED_WORDS),
        "{case}: Edit's words were put back"
    );
}
