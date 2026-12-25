//! A paired computer's own permission schedule, read and revoked over its
//! link. Both computers are recorders standing in for their daemons
//! (`fake::Recorder`); this computer's answers nothing about permissions,
//! which is how a test sees that nothing was asked of it.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;
use alfonso_core::wire::connection_rules::email::Reviewed;
use alfonso_core::wire::connection_rules::email::{EmailAdded, EmailRule};
use alfonso_core::wire::permissions::REREAD;
use rune::Runtime;
use serde_json::Value;

use super::*;
use crate::screen_tests::window_of;
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;

const WORKSHOP: &str = "workshop-fingerprint";
/// The computer the pinned email lists name.
const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
const SHED: &str = "shed-fingerprint";
const SHED_BOX: &str = "fedcba9876543210fedcba9876543210";
/// This computer, as the directory names it.
const HERE: &str = "abcdefabcdefabcdefabcdefabcdef01";
const LIST: &str = "permissions.list_all";
const REVOKE: &str = "permissions.revoke";
/// Every email operation a paired computer can share.
const EMAIL: [Op; 6] = [
    Op::ConnectionsEmailSenders,
    Op::ConnectionsOverview,
    Op::ConnectionsWatch,
    Op::ConnectionRuleAdd,
    Op::PermissionsList,
    Op::PermissionsRevoke,
];
/// What reading and revoking existing rows need, and no more.
const ROWS: [Op; 2] = [Op::PermissionsList, Op::PermissionsRevoke];

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// `reply` in the management surface's success body, as a computer's
/// Approvals sends it.
fn success(reply: &Value) -> Vec<u8> {
    bytes(&json!({ "result": reply }))
}

/// The request of the recorded list `list`, with the lists of modules that
/// can't be reached asked for too: the recording is older than those.
fn list_request(list: &Value) -> Value {
    let mut asks = list["request"].clone();
    asks["clientFeatures"].as_array_mut().unwrap().extend([
        json!("email-scope-replies"),
        json!("last-read-permissions"),
        json!("incomplete-permissions"),
    ]);
    asks
}

fn recorded(name: &str) -> Value {
    serde_json::from_str(match name {
        "list" => include_str!(
            "../../../../fixtures/permissions-email-scope-v1/served-list-new-reader.json"
        ),
        "revoke" => include_str!(
            "../../../../fixtures/permissions-email-scope-v1/served-revoke-one-mail-account.json"
        ),
        "calls" => include_str!("../../../../fixtures/email-send-v1.2/calls.json"),
        "action rules" => {
            include_str!("../../../../fixtures/person-action-rules-v1.10/permissions-list.json")
        }
        other => panic!("no pinned case {other}"),
    })
    .unwrap()
}

/// The pinned email list as `machine`'s own: each scope names that
/// computer, and each Gmail connection id ends in `tag`, so two computers'
/// rows can share ids but never connections.
fn listed_on(machine: &str, tag: &str) -> Value {
    let mut reply = recorded("list")["reply"].clone();
    for module in reply["modules"].as_array_mut().unwrap() {
        for grant in module["grants"].as_array_mut().unwrap() {
            let Some(scope) = grant.get_mut("email_scope") else {
                continue;
            };
            scope["computer"] = machine.into();
            if let Some(connection) = scope.get_mut("connection_id") {
                *connection = format!("{}-{tag}", connection.as_str().unwrap()).into();
            }
        }
    }
    reply
}

/// The list Approvals gives for Plexus's `grants` alone.
fn plexus_list(version: &str, grants: &Value) -> Value {
    json!({
        "version": version,
        "modules": [{"module": "plexus", "status": "ok", "grants": grants}],
    })
}

/// The window, with this computer's recorder and its link's control.
struct Rig {
    rt: Box<Runtime<App>>,
    here: Arc<Recorder>,
    _link: LinkControl,
}

/// A paired computer: its pairing's fingerprint, its box id and its link.
type Paired<'a> = (&'a str, &'a str, &'a Arc<Recorder>);

/// Pairs this computer with exactly `computers`.
fn pair(s: &mut App, computers: &[(String, String, Arc<Recorder>)]) {
    let entries: Vec<(&str, &str)> = computers
        .iter()
        .map(|(fingerprint, machine, _)| (fingerprint.as_str(), machine.as_str()))
        .collect();
    let links = computers
        .iter()
        .map(|(fingerprint, _, link)| (fingerprint.clone(), Some(link.link())));
    s.data.links.stand_in(&entries, links);
}

fn owned(computers: &[Paired<'_>]) -> Vec<(String, String, Arc<Recorder>)> {
    computers
        .iter()
        .map(|(fingerprint, machine, link)| {
            (
                (*fingerprint).to_owned(),
                (*machine).to_owned(),
                (*link).clone(),
            )
        })
        .collect()
}

/// A live window paired with `computers`, whose directory names this
/// computer [`HERE`].
fn rig(computers: &[Paired<'_>]) -> Rig {
    let mut rt = Box::new(window_of((900., 700.)));
    let (live, link) = LinkControl::start();
    let here = Recorder::new();
    live.stand_in_here(here.conn("this-computer"));
    let computers = owned(computers);
    rt.update(move |s, _| {
        pair(s, &computers);
        Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(|_| {
            Ok(bytes(&json!({"result": {
                "generation": 1,
                "projects": [],
                "workspaces": [],
                "thisComputer": HERE,
            }})))
        }));
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    Rig {
        rt,
        here,
        _link: link,
    }
}

impl Rig {
    /// Draws frames until `ready` holds, for at most ten seconds: the reads
    /// run on the connection's own threads.
    fn until(&mut self, what: &str, ready: impl Fn(&App) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt.state) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Draws frames for a while, so a read that would go has gone.
    fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn pair(&mut self, computers: &[Paired<'_>]) {
        let computers = owned(computers);
        self.rt.update(move |s, _| pair(s, &computers));
    }

    /// Opening `opening` of the window wants `machine`'s list.
    fn want(&mut self, machine: &str, opening: u64) {
        let machine = machine.to_owned();
        self.rt.update(move |s, _| {
            let window = s.windows.first_id();
            assert!(
                s.data
                    .want_paired_permissions(&machine, Interest { window, opening })
            );
        });
    }

    fn withdraw(&mut self, machine: &str, opening: u64) {
        let machine = machine.to_owned();
        self.rt.update(move |s, _| {
            let window = s.windows.first_id();
            s.data
                .withdraw_paired_permissions(&machine, Interest { window, opening });
        });
    }

    /// `machine`'s row `id`, as held now.
    fn row(&self, machine: &str, id: &str) -> Grant {
        rows(&self.rt.state, machine)
            .into_iter()
            .find(|grant| grant.id == id)
            .unwrap_or_else(|| panic!("{machine} lists {id}"))
    }

    /// A press in the settled window on a paired row's revoke, for `grant`
    /// of `machine`'s list. Whether the revoke went.
    fn revoke(&mut self, machine: &str, grant: &Grant) -> bool {
        let sent = Rc::new(Cell::new(false));
        let (machine, grant, out) = (machine.to_owned(), grant.clone(), sent.clone());
        self.rt.update(move |s, tx| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            out.set(s.revoke_paired_email(&machine, &grant, tx));
        });
        self.rt.frame(0.);
        sent.get()
    }
}

/// Every row of `machine`'s list held now.
fn rows(s: &App, machine: &str) -> Vec<Grant> {
    s.data
        .paired_permissions(machine)
        .and_then(|rows| rows.held.inventory.clone())
        .map(|inventory| inventory.grants)
        .unwrap_or_default()
}

fn current(s: &App, machine: &str) -> bool {
    s.data
        .paired_permissions(machine)
        .is_some_and(|rows| rows.current)
}

fn outcome(s: &App, machine: &str, grant: &Grant) -> Option<Revoke> {
    s.data
        .paired_permissions(machine)
        .and_then(|rows| rows.held.revoke_of(grant).cloned())
}

/// The parameters of each list read `recorder` was asked.
fn lists(recorder: &Recorder) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| !asked.write && asked.method == LIST)
        .map(|asked| asked.params)
        .collect()
}

/// The parameters of each `method` `recorder` was sent as a change.
fn writes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.write && asked.method == method)
        .map(|asked| asked.params)
        .collect()
}

/// A cold start: a paired computer that shares only its list and the
/// revoke, with nothing held, no form and nothing owed. Nothing is read
/// until a window wants the list; then that computer alone is read, with
/// the pinned email request, saving stays unavailable, and one press passes
/// the gate for exactly that computer and row and sends the pinned revoke
/// once.
#[test]
fn a_computer_sharing_only_its_list_and_revoke_is_listed_and_revoked_through_the_gate() {
    let list = recorded("list");
    let revoke = recorded("revoke");
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&list["reply"]))
        .reply(REVOKE, success(&revoke["reply"]));
    workshop.offer(&ROWS);
    let shed = Recorder::new();
    shed.reply(LIST, success(&listed_on(SHED_BOX, "shed")));
    shed.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)]);
    rig.idle();
    assert!(lists(&workshop).is_empty(), "nothing is read unwanted");
    rig.want(WORKSHOP_BOX, 1);
    rig.until("the workshop's rows", |s| current(s, WORKSHOP_BOX));
    assert_eq!(lists(&workshop), [list_request(&list)]);
    assert_eq!(
        rig.rt.state.data.paired_email_offers(WORKSHOP_BOX),
        Some(EmailOffers {
            save: false,
            list: true,
            revoke: true,
        })
    );
    let row = rig.row(WORKSHOP_BOX, "gmail-exact");
    crate::gate::take_authorized();
    assert!(rig.revoke(WORKSHOP_BOX, &row));
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "permissions.revoke");
    assert_eq!(
        serde_json::from_str::<Value>(&passed[0].target).unwrap(),
        json!(["paired", WORKSHOP_BOX, "plexus", "gmail-exact"])
    );
    assert_eq!(passed[0].choice.len(), 64, "a digest of the whole row");
    assert!(
        !rig.revoke(WORKSHOP_BOX, &row),
        "a row whose revoke is on its way takes no second press"
    );
    rig.until("the revoke's outcome and the read owed for it", |s| {
        outcome(s, WORKSHOP_BOX, &row) == Some(Revoke::Revoked)
            && s.data.permission_reads.paired.0[WORKSHOP_BOX].out.is_none()
            && lists(&workshop).len() == 2
    });
    assert_eq!(
        writes(&workshop, REVOKE),
        [json!({"id": "gmail-exact", "module": "plexus"})],
        "the pinned revoke's shape, once"
    );
    rig.idle();
    assert!(lists(&shed).is_empty(), "no other computer is read");
    assert!(
        rig.here
            .asked()
            .iter()
            .all(|asked| !asked.method.starts_with("permissions.")),
        "nor this one"
    );
    assert!(
        rig.rt.state.data.permissions.inventory.is_none(),
        "this computer's own list holds none of another's rows"
    );
}

/// A press passes nothing past a window that hasn't settled, and reaches
/// only a revocable ordinary Plexus email row that no other row of the
/// whole list shares its id with: never an Apple Mail row, a Plexus action
/// rule, or an email row whose id an action rule also has.
#[test]
fn a_paired_revoke_reaches_only_one_current_ordinary_email_row() {
    let mut reply = listed_on(WORKSHOP_BOX, "w");
    let mut action = recorded("action rules")["result"]["grants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["scope"] == "action_rule")
        .unwrap()
        .clone();
    action["id"] = "gmail-domain".into();
    let plexus = reply["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|module| module["module"] == "plexus")
        .unwrap();
    plexus["grants"].as_array_mut().unwrap().push(action);
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&reply))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    workshop.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.until("the rows", |s| current(s, WORKSHOP_BOX));
    let exact = rig.row(WORKSHOP_BOX, "gmail-exact");
    let rule = rows(&rig.rt.state, WORKSHOP_BOX)
        .into_iter()
        .find(|grant| {
            grant.id == "gmail-domain" && !matches!(grant.scope_kind, Some(ScopeKind::Email(_)))
        })
        .expect("the action rule");
    for (what, grant) in [
        (
            "an Apple Mail row",
            rig.row(WORKSHOP_BOX, "apple-mail-work"),
        ),
        ("an action rule", rule),
        (
            "an email row sharing its id",
            rows(&rig.rt.state, WORKSHOP_BOX)
                .into_iter()
                .find(|grant| {
                    grant.id == "gmail-domain"
                        && matches!(grant.scope_kind, Some(ScopeKind::Email(_)))
                })
                .unwrap(),
        ),
    ] {
        crate::gate::take_attempted();
        assert!(!rig.revoke(WORKSHOP_BOX, &grant), "{what}");
        assert!(
            crate::gate::take_attempted().is_empty(),
            "{what} asked the gate"
        );
    }
    // A window that hasn't settled refuses the press at the gate.
    let sent = Rc::new(Cell::new(true));
    let (row, out) = (exact.clone(), sent.clone());
    rig.rt.update(move |s, tx| {
        *s.windows.first_mut().gate = Gate::default();
        out.set(s.revoke_paired_email(WORKSHOP_BOX, &row, tx));
    });
    assert!(!sent.get(), "an unsettled window");
    rig.idle();
    assert!(writes(&workshop, REVOKE).is_empty());
    assert!(rig.revoke(WORKSHOP_BOX, &exact));
    rig.until("the one revoke", |_| writes(&workshop, REVOKE).len() == 1);
    assert_eq!(
        writes(&workshop, REVOKE),
        [json!({"id": "gmail-exact", "module": "plexus"})]
    );
}

/// The same machine proved again over a new link: its first list there
/// fails, so the rows held from the old link can't be revoked; a fresh list
/// over the new link then shows another row under the same id, which a
/// press made on the old row never revokes.
#[test]
fn a_row_cached_from_an_earlier_link_sends_nothing_until_a_fresh_list_on_the_new_one() {
    let workshop = Recorder::new();
    workshop.reply(LIST, success(&listed_on(WORKSHOP_BOX, "first")));
    workshop.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.until("the rows", |s| current(s, WORKSHOP_BOX));
    let cached = rig.row(WORKSHOP_BOX, "gmail-exact");

    // The same computer pairs again: a new link, whose first list fails.
    let again = Recorder::new();
    again.offer(&ROWS);
    again.reply(REVOKE, success(&json!({"outcome": "revoked"})));
    rig.pair(&[(WORKSHOP, WORKSHOP_BOX, &again)]);
    rig.until("the failed first list over the new link", |s| {
        s.data
            .paired_permissions(WORKSHOP_BOX)
            .is_some_and(|rows| rows.held.failed.is_some())
    });
    assert_eq!(lists(&again).len(), 1);
    assert_eq!(
        lists(&again)[0],
        json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]}),
        "a new link's read asks for the whole list"
    );
    assert!(!current(&rig.rt.state, WORKSHOP_BOX));
    assert!(
        !rig.revoke(WORKSHOP_BOX, &cached),
        "rows of an earlier link"
    );

    // A fresh list over the new link, which another opening asks for.
    again.reply(LIST, success(&listed_on(WORKSHOP_BOX, "replaced")));
    rig.want(WORKSHOP_BOX, 2);
    rig.until("the fresh list", |s| current(s, WORKSHOP_BOX));
    let replacement = rig.row(WORKSHOP_BOX, "gmail-exact");
    assert_ne!(replacement, cached, "another row under the same id");
    assert!(!rig.revoke(WORKSHOP_BOX, &cached), "the cached row");
    rig.idle();
    assert!(writes(&again, REVOKE).is_empty());
    assert!(writes(&workshop, REVOKE).is_empty());
    assert_eq!(outcome(&rig.rt.state, WORKSHOP_BOX, &replacement), None);
    assert!(rows(&rig.rt.state, WORKSHOP_BOX).contains(&replacement));
}

/// Two computers list a row with the same id on different connections:
/// each stays in its own computer's list, a press for one computer's row
/// never reaches the other, and revoking one leaves the other alone. A
/// reply that comes back once its computer is no longer paired counts for
/// nothing; that computer's rows come back only from a fresh read over the
/// link that pairs it again.
#[test]
fn two_computers_with_coincident_ids_stay_apart() {
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&listed_on(WORKSHOP_BOX, "workshop")))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    workshop.offer(&ROWS);
    let shed = Recorder::new();
    shed.reply(LIST, success(&listed_on(SHED_BOX, "shed")))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    shed.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.want(SHED_BOX, 1);
    rig.until("both lists", |s| {
        current(s, WORKSHOP_BOX) && current(s, SHED_BOX)
    });
    let there = rig.row(WORKSHOP_BOX, "gmail-exact");
    let shed_row = rig.row(SHED_BOX, "gmail-exact");
    assert_eq!(there.id, shed_row.id);
    assert_ne!(there, shed_row);
    assert!(!rig.revoke(SHED_BOX, &there), "a row from another computer");
    assert!(!rig.revoke(WORKSHOP_BOX, &shed_row));
    assert!(rig.revoke(WORKSHOP_BOX, &there));
    rig.until("the workshop's revoke", |s| {
        outcome(s, WORKSHOP_BOX, &there) == Some(Revoke::Revoked)
    });
    rig.idle();
    assert!(writes(&shed, REVOKE).is_empty());
    assert_eq!(outcome(&rig.rt.state, SHED_BOX, &shed_row), None);

    // The shed's next list is on its way when the shed is unpaired.
    let resume = shed.pause_reply(LIST);
    rig.want(SHED_BOX, 2);
    rig.until("the shed's held list", |_| lists(&shed).len() == 2);
    rig.pair(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.idle();
    resume.send(()).unwrap();
    rig.until("the reply over the gone link", |s| {
        s.data
            .paired_permissions(SHED_BOX)
            .is_some_and(|rows| rows.held.failed.is_some())
    });
    assert!(!current(&rig.rt.state, SHED_BOX));
    assert!(!rig.revoke(SHED_BOX, &shed_row));

    // The shed pairs again over a new link: only a read there restores it.
    let again = Recorder::new();
    again
        .reply(LIST, success(&listed_on(SHED_BOX, "shed")))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    again.offer(&ROWS);
    rig.pair(&[
        (WORKSHOP, WORKSHOP_BOX, &workshop),
        (SHED, SHED_BOX, &again),
    ]);
    rig.until("the shed's fresh list", |s| current(s, SHED_BOX));
    assert_eq!(
        lists(&again),
        [
            json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]})
        ]
    );
    assert!(rig.revoke(SHED_BOX, &shed_row));
    rig.until("the shed's revoke", |_| writes(&again, REVOKE).len() == 1);
    assert!(writes(&shed, REVOKE).is_empty());
}

/// Withdrawing any of the operations only saving needs leaves listing and
/// revoking existing rows as they were. Withdrawing the revoke stops
/// revokes, and withdrawing the list stops reads.
#[test]
fn withdrawing_offers_stops_only_what_needs_them() {
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&listed_on(WORKSHOP_BOX, "w")))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    workshop.offer(&EMAIL);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.until("the rows", |s| current(s, WORKSHOP_BOX));
    let offers = |rig: &Rig| rig.rt.state.data.paired_email_offers(WORKSHOP_BOX);
    assert_eq!(
        offers(&rig),
        Some(EmailOffers {
            save: true,
            list: true,
            revoke: true,
        })
    );
    for withdrawn in [
        Op::ConnectionsEmailSenders,
        Op::ConnectionsWatch,
        Op::ConnectionRuleAdd,
    ] {
        let kept: Vec<Op> = EMAIL.into_iter().filter(|op| *op != withdrawn).collect();
        workshop.offer(&kept);
        rig.until("the withdrawal", |s| {
            s.data
                .paired_email_offers(WORKSHOP_BOX)
                .is_some_and(|offers| !offers.save)
        });
        assert_eq!(
            offers(&rig),
            Some(EmailOffers {
                save: false,
                list: true,
                revoke: true,
            }),
            "{withdrawn:?}"
        );
        assert!(current(&rig.rt.state, WORKSHOP_BOX), "{withdrawn:?}");
        workshop.offer(&EMAIL);
        rig.until("the offer back", |s| {
            s.data
                .paired_email_offers(WORKSHOP_BOX)
                .is_some_and(|offers| offers.save)
        });
    }
    workshop.offer(&ROWS);
    rig.until("only rows shared", |s| {
        s.data
            .paired_email_offers(WORKSHOP_BOX)
            .is_some_and(|offers| !offers.save)
    });
    let exact = rig.row(WORKSHOP_BOX, "gmail-exact");
    assert!(rig.revoke(WORKSHOP_BOX, &exact));
    rig.until("the revoke", |_| writes(&workshop, REVOKE).len() == 1);

    workshop.offer(&[Op::PermissionsList]);
    rig.until("no revoke shared", |s| {
        s.data
            .paired_email_offers(WORKSHOP_BOX)
            .is_some_and(|offers| offers.list && !offers.revoke)
    });
    let domain = rig.row(WORKSHOP_BOX, "gmail-domain");
    assert!(!rig.revoke(WORKSHOP_BOX, &domain));

    workshop.offer(&[Op::PermissionsRevoke]);
    rig.until("no list shared", |s| {
        s.data
            .paired_email_offers(WORKSHOP_BOX)
            .is_some_and(|offers| !offers.list)
    });
    assert_eq!(
        offers(&rig),
        Some(EmailOffers {
            save: false,
            list: false,
            revoke: false,
        }),
        "a revoke needs the list it is made over"
    );
    let read = lists(&workshop).len();
    rig.want(WORKSHOP_BOX, 2);
    rig.idle();
    assert_eq!(lists(&workshop).len(), read, "no list is read");
    assert!(!rig.revoke(WORKSHOP_BOX, &domain));
    assert_eq!(writes(&workshop, REVOKE).len(), 1);
}

/// Each opening's interest is its own: one withdrawing leaves another's,
/// and with none left the computer's offers are no longer needed.
#[test]
fn one_opening_letting_go_leaves_another_s_interest() {
    let workshop = Recorder::new();
    workshop.reply(LIST, success(&listed_on(WORKSHOP_BOX, "w")));
    workshop.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.want(WORKSHOP_BOX, 2);
    rig.until("the rows", |s| current(s, WORKSHOP_BOX));
    rig.withdraw(WORKSHOP_BOX, 1);
    let needed = |rig: &Rig| offers_needed(&rig.rt.state.data).collect::<Vec<_>>();
    assert_eq!(needed(&rig), [WORKSHOP]);
    assert!(rig.rt.state.data.permission_reads.paired.interested());
    rig.withdraw(WORKSHOP_BOX, 2);
    assert_eq!(needed(&rig), Vec::<String>::new());
    assert!(!rig.rt.state.data.permission_reads.paired.wanted());
    let mut data = Data::new(Link::Connecting);
    let window = rig.rt.state.windows.first_id();
    assert!(
        !data.want_paired_permissions("Workshop", Interest { window, opening: 3 }),
        "a name is no machine id"
    );
}

/// The save of a rule for two connections that share one Google sign-in:
/// the press's authorization survives the reads before the save, the one
/// `rules.add` confirms both rows, and the computer's owed read, begun
/// after that and with no window wanting the list, pays the debt behind
/// the read already on its way. Revoking the work connection's row then
/// leaves the personal one.
#[test]
fn a_shared_sign_in_is_saved_once_and_revoked_one_connection_at_a_time() {
    let calls = recorded("calls");
    let shared = &calls["shared_sign_in"];
    let before = shared["permissions_list_before"]["reply"]["result"]["grants"].clone();
    let after = shared["permissions_list_after"]["reply"]["result"]["grants"].clone();
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&plexus_list("empty", &json!([]))))
        .reply("rules.add", success(&shared["rules_add"]["reply"]))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    workshop.offer(&EMAIL);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.until("the empty list", |s| current(s, WORKSHOP_BOX));

    let params = &shared["rules_add"]["request"]["params"];
    let accounts = params["email"]["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|account| EmailAccount::Gmail {
            connection_id: account["connection_id"].as_str().unwrap().into(),
            address: account["address"].as_str().unwrap().into(),
            credential_id: account["credential_id"].as_str().unwrap().into(),
            account_id: account["account_id"].as_str().unwrap().into(),
        })
        .collect();
    let rule = EmailRule::new(&Reviewed {
        agent_id: params["holder"]["agent_id"].as_str().unwrap().into(),
        computer: WORKSHOP_BOX.into(),
        accounts,
        recipients: EmailRecipients::Exact(
            params["email"]["recipients"]["value"]
                .as_str()
                .unwrap()
                .into(),
        ),
    })
    .expect("the pinned rule");
    let agent = params["holder"]["agent_id"].as_str().unwrap().to_owned();

    // The press authorizes the rule; the reads that follow use none of it.
    let operation = rule.operation();
    let held = Rc::new(Cell::new(false));
    let (authorized, out) = (operation.clone(), held.clone());
    rig.rt.update(move |s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        out.set(s.authorizes("email-rule-allow", &authorized, tx));
    });
    assert!(held.get());
    let resume = workshop.pause_reply(LIST);
    rig.want(WORKSHOP_BOX, 2);
    rig.until("a read on its way", |_| lists(&workshop).len() == 2);
    let consumed = Rc::new(Cell::new(false));
    let out = consumed.clone();
    rig.rt.update(move |s, _| {
        let window = s.windows.first_id();
        out.set(s.consumes(window, &operation));
    });
    assert!(consumed.get(), "reads used none of the authorization");

    let ticket = rig
        .rt
        .state
        .data
        .reserve_email_pair(PermissionsAt::Paired(WORKSHOP_BOX.into()), &agent)
        .unwrap();
    let route = route_now(&rig.rt.state.data, WORKSHOP_BOX).unwrap();
    let (sent, reply) = std::sync::mpsc::channel();
    let saved = rule.clone();
    rig.rt
        .state
        .live
        .as_ref()
        .unwrap()
        .runtime
        .spawn(async move {
            let cancel = CancelWrite::default();
            let answer = match route.email(WORKSHOP_BOX) {
                Ok(email) => email.add(&saved, &cancel).await,
                Err(error) => Err(error),
            };
            sent.send(answer).unwrap();
        });
    let added = rule.outcome(reply.recv_timeout(Duration::from_secs(10)).unwrap());
    assert_eq!(
        added,
        EmailAdded::Confirmed(vec![
            "plxe_fixture_gmail-work".into(),
            "plxe_fixture_gmail-personal".into()
        ]),
        "both rows, in the reviewed order"
    );
    assert_eq!(
        writes(&workshop, "rules.add"),
        std::slice::from_ref(params),
        "one call"
    );
    workshop.replace_reply_when(LIST, json!({}), &success(&plexus_list("saved", &before)));
    rig.withdraw(WORKSHOP_BOX, 1);
    rig.withdraw(WORKSHOP_BOX, 2);
    rig.rt
        .update(move |s, _| s.data.email_add_settled(ticket, added.owes_read()));
    let at = PermissionsAt::Paired(WORKSHOP_BOX.into());
    rig.idle();
    assert_eq!(lists(&workshop).len(), 2, "the owed read waits behind");
    resume.send(()).unwrap();
    rig.until("the owed read", |_| lists(&workshop).len() == 3);
    assert_eq!(
        lists(&workshop)[2],
        json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]})
    );
    rig.until("the debt paid", |s| {
        !s.data.email_pair_reserved(&at, &agent)
    });
    let work = rig.row(WORKSHOP_BOX, "plxe_fixture_gmail-work");
    let personal = rig.row(WORKSHOP_BOX, "plxe_fixture_gmail-personal");

    // A window wants the list again, and its fresh read lands, before the
    // computer is told to show what revoking the work row leaves.
    rig.want(WORKSHOP_BOX, 3);
    rig.until("the list wanted again", |s| {
        lists(&workshop).len() == 4
            && current(s, WORKSHOP_BOX)
            && s.data.permission_reads.paired.0[WORKSHOP_BOX].out.is_none()
    });
    workshop.replace_reply_when(LIST, json!({}), &success(&plexus_list("after", &after)));
    assert!(rig.revoke(WORKSHOP_BOX, &work));
    rig.until("the work row gone", |s| {
        !rows(s, WORKSHOP_BOX).contains(&work) && current(s, WORKSHOP_BOX)
    });
    assert_eq!(
        writes(&workshop, REVOKE),
        [json!({"id": "plxe_fixture_gmail-work", "module": "plexus"})]
    );
    assert_eq!(
        rows(&rig.rt.state, WORKSHOP_BOX),
        std::slice::from_ref(&personal)
    );
    assert_eq!(outcome(&rig.rt.state, WORKSHOP_BOX, &personal), None);
    assert_eq!(writes(&workshop, "rules.add").len(), 1, "never saved again");
}

/// A computer's debt outlives a change of its link. A reply that comes
/// back over the old link pays nothing and holds the owed read back for the
/// usual wait; a computer that owes a read while no link reaches it is read
/// over the link that reaches it next, and only that whole list pays.
#[test]
fn a_paired_debt_outlives_its_link_and_is_paid_only_over_the_current_one() {
    let workshop = Recorder::new();
    workshop.reply(LIST, success(&listed_on(WORKSHOP_BOX, "w")));
    workshop.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    let at = PermissionsAt::Paired(WORKSHOP_BOX.into());
    let ticket = rig
        .rt
        .state
        .data
        .reserve_email_pair(at.clone(), "agent-alf")
        .unwrap();
    let resume = workshop.pause_reply(LIST);
    rig.rt
        .update(move |s, _| s.data.email_add_settled(ticket, true));
    rig.until("the owed read, with no window wanting the list", |_| {
        lists(&workshop).len() == 1
    });
    assert_eq!(
        lists(&workshop)[0],
        json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]})
    );
    let again = Recorder::new();
    again.reply(LIST, success(&listed_on(WORKSHOP_BOX, "w")));
    again.offer(&ROWS);
    rig.pair(&[(WORKSHOP, WORKSHOP_BOX, &again)]);
    rig.idle();
    // The schedule's time stands at the moment the reply over the old link
    // lands, and moves only when the test moves it.
    let failed_at = std::time::Instant::now();
    rig.rt
        .update(move |s, _| s.data.permission_reads.clock = Some(failed_at));
    resume.send(()).unwrap();
    rig.until("the reply over the old link", |s| {
        s.data.permission_reads.paired.0[WORKSHOP_BOX].out.is_none()
    });
    rig.idle();
    assert!(
        rig.rt.state.data.email_pair_reserved(&at, "agent-alf"),
        "a reply over the old link pays nothing"
    );
    assert!(lists(&again).is_empty(), "the owed read waits");
    let data = &rig.rt.state.data;
    assert_eq!(
        data.owed_read_wake(failed_at),
        Some(failed_at + REREAD),
        "the owed read may go again the usual wait after the failure"
    );
    assert_eq!(data.owed_read_wake(failed_at + REREAD), None);
    let almost = failed_at + REREAD - Duration::from_millis(1);
    rig.rt
        .update(move |s, _| s.data.permission_reads.clock = Some(almost));
    rig.idle();
    assert!(lists(&again).is_empty(), "not before the wait ends");
    rig.rt
        .update(move |s, _| s.data.permission_reads.clock = Some(failed_at + REREAD));
    rig.until("the debt paid over the new link", |s| {
        !s.data.email_pair_reserved(&at, "agent-alf")
    });
    assert_eq!(
        lists(&again),
        [
            json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]})
        ]
    );

    // Another computer owes a read while no link reaches it: it goes over
    // the link that pairs it next.
    drop(rig);
    let unlinked = Recorder::new();
    let mut rig = self::rig(&[(SHED, SHED_BOX, &unlinked)]);
    let at = PermissionsAt::Paired(SHED_BOX.into());
    let ticket = rig
        .rt
        .state
        .data
        .reserve_email_pair(at.clone(), "agent-alf")
        .unwrap();
    rig.rt
        .update(move |s, _| s.data.email_add_settled(ticket, true));
    rig.idle();
    assert!(lists(&unlinked).is_empty(), "a link without offers");
    let linked = Recorder::new();
    linked.reply(LIST, success(&listed_on(SHED_BOX, "s")));
    linked.offer(&ROWS);
    rig.pair(&[(SHED, SHED_BOX, &linked)]);
    rig.until("the debt paid over the new link", |s| {
        !s.data.email_pair_reserved(&at, "agent-alf")
    });
    assert_eq!(
        lists(&linked),
        [
            json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]})
        ]
    );
    assert!(lists(&unlinked).is_empty());
}

/// The wake for owed reads goes by one time for every computer. A wait
/// that has already ended, as this computer's has once its owed read is on
/// its way again, never hides a paired computer's wait still to come, and
/// with no wait still to come nothing wakes.
#[test]
fn an_ended_wait_never_hides_another_computers_owed_read() {
    let start = std::time::Instant::now();
    let mut data = Data::new(Link::Connecting);
    data.permission_reads.clock = Some(start);
    let here = data
        .reserve_email_pair(PermissionsAt::Here, "agent-alf")
        .unwrap();
    data.email_add_settled(here, true);
    let (owed, _) = data.begin_permission_read(false).unwrap();
    data.permission_reply_landed(owed, Err("Approvals didn\u{2019}t answer.".into()));
    assert_eq!(data.owed_read_wake(start), Some(start + REREAD));

    // The shed's owed read fails half a wait later.
    let failed = start + REREAD / 2;
    let shed = data
        .reserve_email_pair(PermissionsAt::Paired(SHED_BOX.into()), "agent-alf")
        .unwrap();
    data.email_add_settled(shed, true);
    let schedule = data.permission_reads.paired.0.get_mut(SHED_BOX).unwrap();
    let begun = schedule.held.read_sequence() + 1;
    assert!(!schedule.debt.as_mut().unwrap().landed(begun, false, failed));
    assert_eq!(
        data.owed_read_wake(start),
        Some(start + REREAD),
        "the earliest wait still to come"
    );

    // This computer's wait ends, and its owed read is on its way again.
    let ended = start + REREAD;
    data.permission_reads.clock = Some(ended);
    data.begin_permission_read(false)
        .expect("this computer's owed read goes once its wait ends");
    assert_eq!(
        data.owed_read_wake(ended),
        Some(failed + REREAD),
        "the shed's wait isn't hidden by one that has ended"
    );
    assert_eq!(
        data.owed_read_wake(failed + REREAD),
        None,
        "no wait still to come"
    );
}

/// The Permissions page's own way to a paired computer's list, driven
/// through the window from a cold start: a paired computer that shares only
/// its list and the revoke, with nothing held, no form open and nothing
/// owed. A want is declared only by a computer's machine id, from a window
/// showing the pane, and nothing is read before the app tells that computer
/// apart; then that computer alone is read, saving stays unavailable, and a
/// person's click on a control in the window (a menu row standing in for
/// the page's own, which no page draws yet) passes the window's gate for
/// exactly that computer and row and sends the pinned revoke once.
/// Withdrawn, the want is gone.
#[test]
fn the_permissions_page_reads_a_paired_list_and_a_click_in_its_window_revokes_a_row() {
    use std::cell::RefCell;

    use rune::Tx;

    use crate::panes::permissions::{
        paired_rows, revoke_paired_row, want_paired_list, withdraw_paired_list,
    };
    use crate::screen_tests::{click, settle};

    let list = recorded("list");
    let revoke = recorded("revoke");
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&list["reply"]))
        .reply(REVOKE, success(&revoke["reply"]));
    workshop.offer(&ROWS);
    let shed = Recorder::new();
    shed.reply(LIST, success(&listed_on(SHED_BOX, "shed")));
    shed.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop), (SHED, SHED_BOX, &shed)]);
    rig.rt.update(|s, tx| {
        crate::pane_outside(s, crate::views::Component::Permissions);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(crate::holder::pane_key(2), false);
    });
    rig.idle();
    let window = rig.rt.state.windows.first_id();
    rig.rt.update(move |s, _| {
        for (pane, machine) in [(2, "Workshop"), (2, WORKSHOP), (9, WORKSHOP_BOX)] {
            assert!(
                want_paired_list(s, window, pane, machine).is_none(),
                "{machine} from pane {pane}"
            );
        }
    });
    rig.idle();
    assert!(lists(&workshop).is_empty(), "nothing is read unwanted");

    let wanted = Rc::new(RefCell::new(None));
    let out = wanted.clone();
    rig.rt.update(move |s, _| {
        *out.borrow_mut() = want_paired_list(s, window, 2, WORKSHOP_BOX);
    });
    let want = Rc::new(wanted.borrow_mut().take().expect("a want for the workshop"));
    assert_eq!(want.machine(), WORKSHOP_BOX);
    let reading = want.clone();
    rig.until("the workshop's rows", move |s| {
        paired_rows(s, &reading).is_some_and(|rows| rows.current)
    });
    assert_eq!(lists(&workshop), [list_request(&list)]);
    assert_eq!(
        rig.rt.state.data.paired_email_offers(WORKSHOP_BOX),
        Some(EmailOffers {
            save: false,
            list: true,
            revoke: true,
        })
    );
    assert!(
        !rig.rt.state.data.permission_reads.offers.wanted(),
        "no form"
    );

    let row = rig.row(WORKSHOP_BOX, "gmail-exact");
    crate::gate::take_authorized();
    let sent = Rc::new(Cell::new(false));
    let (out, pressed, grant) = (sent.clone(), want.clone(), row.clone());
    rig.rt.update(move |s, tx| {
        let item = crate::menu::Item::action("Revoke", move |s: &mut App, tx: &mut Tx| {
            out.set(revoke_paired_row(s, &pressed, &grant, tx));
        });
        // In the middle of the window: near its top, Windows draws its own
        // buttons over whatever is there.
        let mut item = Some(item);
        crate::menu::Opened::from_rows_at(
            [400., 300.],
            "Permission",
            [alfonso_core::menus::Row::Command(())],
            |()| item.take().expect("one row"),
        )
        .expect("a menu with a row")
        .show(s, tx);
    });
    settle(&mut rig.rt, 3);
    // It stands still before its row is looked up for the click.
    rig.rt.frame(1.);
    let elements = rig.rt.elements();
    let menu = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(crate::menu::SURFACE))
        .expect("the menu opened")
        .path
        .clone();
    let item = elements
        .iter()
        .find(|e| {
            !e.exiting
                && e.path.starts_with(&format!("{menu}/"))
                && e.text.as_deref() == Some("Revoke")
        })
        .expect("the menu's row")
        .rect;
    let hit: Vec<String> = rig
        .rt
        .elements_at(item[0] + item[2] / 2., item[1] + item[3] / 2.)
        .iter()
        .map(|hit| hit.path().to_owned())
        .collect();
    click(&mut rig.rt, item);
    settle(&mut rig.rt, 2);
    let still_open = rig
        .rt
        .elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(crate::menu::SURFACE));
    assert!(
        sent.get(),
        "the click at {item:?} revoked nothing; the menu is still open: {still_open}, under the \
         click: {hit:?}, asked of the gate: {:?}",
        crate::gate::take_attempted()
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "permissions.revoke");
    assert_eq!(
        serde_json::from_str::<Value>(&passed[0].target).unwrap(),
        json!(["paired", WORKSHOP_BOX, "plexus", "gmail-exact"])
    );
    rig.until("the revoke's outcome and the read owed for it", |s| {
        outcome(s, WORKSHOP_BOX, &row) == Some(Revoke::Revoked)
            && s.data.permission_reads.paired.0[WORKSHOP_BOX].out.is_none()
            && lists(&workshop).len() == 2
    });
    assert_eq!(
        writes(&workshop, REVOKE),
        [json!({"id": "gmail-exact", "module": "plexus"})],
        "the pinned revoke's shape, once"
    );
    rig.idle();
    assert!(lists(&shed).is_empty(), "no other computer is read");
    assert!(
        rig.rt
            .state
            .data
            .permissions
            .inventory
            .as_ref()
            .is_none_or(|inventory| inventory.grants.iter().all(|g| g.id != "gmail-exact")),
        "this computer's own list holds none of another's rows"
    );

    rig.rt.update(move |s, _| withdraw_paired_list(s, &want));
    assert!(
        !rig.rt.state.data.permission_reads.paired.interested(),
        "the want is gone"
    );
}
