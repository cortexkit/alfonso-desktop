//! Pictures of the standing email rule dialog over the Permissions list,
//! one for each state of the dialog: one Apple Mail address to anyone
//! (`email-rule-one`), every Gmail address (`-all`), anyone at a domain
//! (`-domain`), one exact address (`-exact`), nothing chosen yet
//! (`-blank`), and two Gmail connections that send from the same address,
//! with the From menu open (`-shared`). The list behind is the one the
//! `permission-results-*` scenes land, its first card reached by the
//! arrow key so its Revoke… shows.
//!
//! What the form offers is made up here: the Fonsos, computers, ways of
//! sending, addresses, accounts and connections are sample words and IDs,
//! read from no module. Apple Mail is drawn only here: the app offers no
//! way of sending but Gmail. Each Gmail address is its own sign-in through
//! its own connection, as the service lists them. The window only looks,
//! and the dialog is a picture that can't send or save.

use alfonso_core::panes::email_rule::{
    Computer, Field, Fonso, Form, Method, MethodKind, Offer, Sender, Senders, ToPick,
};
use alfonso_core::wire::permissions::EmailAccount;
use rune::{Key, KeyEvent, Mods, Tx};
use serde_json::json;

use super::scenes::{MODULE, NOW, PANE, both_applied, land, reply, website};
use crate::dialog::{Dialog, email_rule};
use crate::state::App;
use crate::views::Component;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("email-rule-one", one),
    ("email-rule-all", all),
    ("email-rule-domain", domain),
    ("email-rule-exact", exact),
    ("email-rule-blank", blank),
    ("email-rule-shared", shared),
];

/// The address both ways of sending on Studio send from first.
const WORK: &str = "ana@work.example";
/// The Fonsos' agent IDs, made up.
const ADA: &str = "7c41e2b90d354f68";
const MIKA: &str = "2f9d6b13c8e04a75";
/// The computers' machine IDs, made up.
const STUDIO: &str = "f358a05c4d1e9b27a6c3e8f0b5d2a7c1";
const PORTABLE: &str = "75bc40e39a2f6d18c4b7e0a3d5f1c8b2";

/// A Gmail address, signed in as `account` through `connection`, which
/// may have a name of its own.
fn gmail(address: &str, connection: &str, account: &str, name: Option<&str>) -> Sender {
    Sender {
        account: EmailAccount::Gmail {
            connection_id: connection.into(),
            address: address.into(),
            credential_id: format!("oauth:{account}"),
            account_id: account.into(),
        },
        name: name.map(Into::into),
    }
}

/// Two Gmail addresses, each its own sign-in through its own connection,
/// both connections named Work Gmail. No address repeats, so neither
/// name is drawn.
fn one_connection() -> Vec<Sender> {
    vec![
        gmail(
            WORK,
            "gmail-conn-2b8e",
            "google-subject-41d7",
            Some("Work Gmail"),
        ),
        gmail(
            "ana@studio.example",
            "gmail-conn-5c90",
            "google-subject-8e23",
            Some("Work Gmail"),
        ),
    ]
}

/// Two Gmail connections over one sign-in, so with the same address:
/// Work Gmail and one with no name.
fn two_connections() -> Vec<Sender> {
    vec![
        gmail(
            WORK,
            "gmail-conn-2b8e",
            "google-subject-41d7",
            Some("Work Gmail"),
        ),
        gmail(WORK, "gmail-conn-7f3a", "google-subject-41d7", None),
    ]
}

/// A computer that can save, going by `name`. Both computers are paired
/// ones, so each is drawn by its own name.
fn computer(machine_id: &str, name: &str, methods: Vec<Method>) -> Computer {
    Computer {
        machine_id: machine_id.into(),
        here: false,
        name: Some(name.into()),
        can_save: true,
        methods,
    }
}

fn method(kind: MethodKind, senders: Vec<Sender>) -> Method {
    Method {
        kind,
        senders: Senders::read(senders),
    }
}

/// Ada and Mika, who hold the permissions listed behind; Studio with
/// Apple Mail and Gmail (`gmail` its addresses); and Portable with Gmail
/// alone.
fn offer(gmail_senders: Vec<Sender>) -> Offer {
    Offer {
        fonsos: vec![
            Fonso {
                agent_id: ADA.into(),
                name: "Ada".into(),
            },
            Fonso {
                agent_id: MIKA.into(),
                name: "Mika".into(),
            },
        ],
        computers: vec![
            computer(
                STUDIO,
                "Studio",
                vec![
                    method(
                        MethodKind::AppleMail,
                        vec![Sender {
                            account: EmailAccount::AppleMail {
                                address: WORK.into(),
                                mail_account_id: "mail-account-3e7a".into(),
                            },
                            name: None,
                        }],
                    ),
                    method(MethodKind::Gmail, gmail_senders),
                ],
            ),
            computer(
                PORTABLE,
                "Portable",
                vec![method(
                    MethodKind::Gmail,
                    vec![gmail(
                        "ana@portable.example",
                        "gmail-conn-9c1d",
                        "google-subject-c3a1",
                        Some("Travel Gmail"),
                    )],
                )],
            ),
        ],
    }
}

/// The ways of sending on Studio, in the offer's order.
const APPLE_MAIL: usize = 0;
const GMAIL: usize = 1;

/// Chooses row `at` of `field`'s menu as it is drawn now, the way a press
/// on that row hands it back.
fn pick_row(form: &mut Form, field: Field, at: usize) {
    let choice = form
        .choices(field)
        .get(at)
        .cloned()
        .unwrap_or_else(|| panic!("the {field:?} menu has a row {at}"));
    form.pick(&choice);
}

/// Ada on Studio, sending with the way at `method` from row `from` of the
/// From menu, to `to`: picked as the menus pick them.
fn picked(gmail_senders: Vec<Sender>, method: usize, from: usize, to: ToPick) -> Form {
    let mut form = Form::new(offer(gmail_senders));
    pick_row(&mut form, Field::Fonso, 0);
    pick_row(&mut form, Field::Computer, 0);
    pick_row(&mut form, Field::Method, method);
    pick_row(&mut form, Field::From, from);
    let at = ToPick::ALL
        .iter()
        .position(|each| *each == to)
        .expect("every To choice is offered");
    pick_row(&mut form, Field::To, at);
    form
}

/// The Permissions pane alone over the sample list at the scenes' time, its
/// first card reached by the arrow, in a window that only looks. False outside
/// the sample, which draws nothing more.
fn backdrop(s: &mut App) -> bool {
    crate::pane_outside(s, Component::Permissions);
    if !s.sample() {
        return false;
    }
    s.pin_sample_time(NOW);
    s.data
        .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
            &serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
                {"module_id":MODULE,"display_name":"GitHub","roles":[],"control_ops":[]}
            ]}))
            .expect("the scene's module name"),
        ));
    land(s, &reply(website(both_applied())));
    s.windows.scene_mut().gate.look_only();
    *s.windows.scene_mut().focused_pane = Some(PANE);
    let down = KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    };
    super::key(s, PANE, &down, &mut Tx::default());
    true
}

/// The dialog, a picture over `form` with `typed` under To, over the list.
fn open(s: &mut App, form: Form, typed: &str) -> bool {
    if !backdrop(s) {
        return false;
    }
    let window = s.windows.first_id();
    s.open_dialog(
        window,
        Dialog::EmailRule(Box::new(email_rule::Opened::picture(form, typed))),
    );
    true
}

fn one(s: &mut App) {
    open(
        s,
        picked(one_connection(), APPLE_MAIL, 0, ToPick::Anyone),
        "",
    );
}

/// From's last row, All enabled addresses.
fn all(s: &mut App) {
    open(s, picked(one_connection(), GMAIL, 2, ToPick::Anyone), "");
}

fn domain(s: &mut App) {
    open(
        s,
        picked(one_connection(), GMAIL, 0, ToPick::Domain),
        "supplier.example",
    );
}

fn exact(s: &mut App) {
    open(
        s,
        picked(one_connection(), GMAIL, 0, ToPick::Exact),
        "zoe@example.com",
    );
}

fn blank(s: &mut App) {
    open(s, Form::new(offer(one_connection())), "");
}

/// Work Gmail's address chosen, and the From menu open over both
/// connections' rows and All enabled addresses, as a press on From opens
/// it.
fn shared(s: &mut App) {
    if open(s, picked(two_connections(), GMAIL, 0, ToPick::Anyone), "") {
        email_rule::open_menu(s, Field::From, &mut Tx::default());
    }
}
