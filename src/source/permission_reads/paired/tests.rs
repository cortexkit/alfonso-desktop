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
/// What reading and revoking a paired computer's rows need.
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
        json!("permissions-catalog-state"),
        json!("permissions-went-back"),
        json!("permissions-sign"),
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
            out.set(press(s, &machine, &grant, tx));
        });
        self.rt.frame(0.);
        sent.get()
    }
}

/// A press for revoking `grant` of `machine`'s list, as a dialog's button
/// makes it: the window's input gate must let exactly that pass, and what it
/// passed goes once. Nothing is asked of the gate for a row that can't be
/// revoked.
fn press(s: &mut App, machine: &str, grant: &Grant, tx: &mut rune::Tx) -> bool {
    revoke_link(&s.data, machine, grant).is_some()
        && s.allows(
            "paired-permission-revoke",
            &revoke_operation(machine, grant),
            tx,
        )
        && s.revoke_paired_permission(machine, grant)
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
/// the pinned email request. One press passes the gate for exactly that
/// computer and row and sends the ordinary revoke once.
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
        rig.rt.state.data.paired_permission_offers(WORKSHOP_BOX),
        Some(Offers {
            list: true,
            revoke: true,
        })
    );
    let row = rig.row(WORKSHOP_BOX, "gmail-exact");
    assert!(row.shared.is_none() && !row.waiting);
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
            && s.data.permission_reads.paired.machines[WORKSHOP_BOX]
                .out
                .is_none()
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
/// only a row that no other row of its module in the whole list shares its
/// id with: neither of an action rule and an email rule with one id. Any
/// other kind of row can be revoked, such as an Apple Mail rule.
#[test]
fn a_paired_revoke_reaches_only_a_row_with_an_id_of_its_own() {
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
        ("an action rule sharing its id", rule),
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
        out.set(press(s, WORKSHOP_BOX, &row, tx));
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
    let mail = rig.row(WORKSHOP_BOX, "apple-mail-work");
    assert!(rig.revoke(WORKSHOP_BOX, &mail), "an Apple Mail rule");
    rig.until("its revoke", |_| writes(&workshop, REVOKE).len() == 2);
    assert_eq!(
        writes(&workshop, REVOKE)[1],
        json!({"id": "apple-mail-work", "module": mail.module})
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
        json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"]}),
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
            json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"]})
        ]
    );
    assert!(rig.revoke(SHED_BOX, &shed_row));
    rig.until("the shed's revoke", |_| writes(&again, REVOKE).len() == 1);
    assert!(writes(&shed, REVOKE).is_empty());
}

/// Withdrawing the revoke stops revokes, and withdrawing the list stops
/// reads.
#[test]
fn withdrawing_offers_stops_only_what_needs_them() {
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&listed_on(WORKSHOP_BOX, "w")))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    workshop.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.until("the rows", |s| current(s, WORKSHOP_BOX));
    let offers = |rig: &Rig| rig.rt.state.data.paired_permission_offers(WORKSHOP_BOX);
    assert_eq!(
        offers(&rig),
        Some(Offers {
            list: true,
            revoke: true,
        })
    );
    let exact = rig.row(WORKSHOP_BOX, "gmail-exact");
    assert!(rig.revoke(WORKSHOP_BOX, &exact));
    rig.until("the revoke", |_| writes(&workshop, REVOKE).len() == 1);

    workshop.offer(&[Op::PermissionsList]);
    rig.until("no revoke shared", |s| {
        s.data
            .paired_permission_offers(WORKSHOP_BOX)
            .is_some_and(|offers| offers.list && !offers.revoke)
    });
    let domain = rig.row(WORKSHOP_BOX, "gmail-domain");
    assert!(!rig.revoke(WORKSHOP_BOX, &domain));

    workshop.offer(&[Op::PermissionsRevoke]);
    rig.until("no list shared", |s| {
        s.data
            .paired_permission_offers(WORKSHOP_BOX)
            .is_some_and(|offers| !offers.list)
    });
    assert_eq!(
        offers(&rig),
        Some(Offers {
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

/// Two connections that share one Google sign-in have a row each: revoking
/// the work connection's leaves the personal one.
#[test]
fn a_shared_sign_in_is_revoked_one_connection_at_a_time() {
    let calls = recorded("calls");
    let shared = &calls["shared_sign_in"];
    let before = &shared["permissions_list_before"]["reply"]["result"]["grants"];
    let after = &shared["permissions_list_after"]["reply"]["result"]["grants"];
    let workshop = Recorder::new();
    workshop
        .reply(LIST, success(&plexus_list("before", before)))
        .reply(REVOKE, success(&json!({"outcome": "revoked"})));
    workshop.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.want(WORKSHOP_BOX, 1);
    rig.until("both rows", |s| current(s, WORKSHOP_BOX));
    let work = rig.row(WORKSHOP_BOX, "plxe_fixture_gmail-work");
    let personal = rig.row(WORKSHOP_BOX, "plxe_fixture_gmail-personal");
    workshop.replace_reply_when(LIST, json!({}), &success(&plexus_list("after", after)));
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
}

/// A list that comes back over a link that was replaced meanwhile shows
/// nothing: the computer is read again over the link it has now.
#[test]
fn a_list_answered_over_a_replaced_link_is_read_again_over_the_new_one() {
    let workshop = Recorder::new();
    workshop.reply(LIST, success(&listed_on(WORKSHOP_BOX, "old")));
    workshop.offer(&ROWS);
    let mut rig = rig(&[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    let resume = workshop.pause_reply(LIST);
    rig.want(WORKSHOP_BOX, 1);
    rig.until("a read on its way", |_| lists(&workshop).len() == 1);
    let again = Recorder::new();
    again.reply(LIST, success(&listed_on(WORKSHOP_BOX, "new")));
    again.offer(&ROWS);
    let answer = again.pause_reply(LIST);
    rig.pair(&[(WORKSHOP, WORKSHOP_BOX, &again)]);
    rig.idle();
    resume.send(()).unwrap();
    rig.until("a read over the new link", |_| lists(&again).len() == 1);
    assert!(rows(&rig.rt.state, WORKSHOP_BOX).is_empty());
    answer.send(()).unwrap();
    rig.until("the rows", |s| current(s, WORKSHOP_BOX));
    assert_eq!(lists(&workshop).len(), 1);
}

mod page;
