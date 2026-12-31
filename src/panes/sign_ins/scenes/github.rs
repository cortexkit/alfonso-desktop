use alfonso_core::sign_ins::connect_github::{KEY, NAME, State as Connection};
use serde_json::json;

use super::{App, Preview, State};

pub(crate) const GITHUB_CONNECTION_SCENES: &[crate::Scene] = &[
    ("sign-ins-github-closed", |s| {
        show(s, Connection::NotConnected, false, false)
    }),
    ("sign-ins-github-open", |s| {
        show(s, Connection::NotConnected, true, false)
    }),
    ("sign-ins-github-waiting", |s| {
        show(s, Connection::Waiting, true, false)
    }),
    ("sign-ins-github-connected", |s| {
        show(
            s,
            Connection::Connected {
                repositories: 12,
                by_other: false,
            },
            true,
            false,
        )
    }),
    ("sign-ins-github-asks", |s| {
        show(
            s,
            Connection::Connected {
                repositories: 12,
                by_other: false,
            },
            true,
            false,
        );
        let open = &mut s.windows.scene_mut().panes.github_connection;
        **open = open.map(|(pane, _)| (pane, true));
    }),
    ("sign-ins-github-disconnected", |s| {
        show(s, Connection::Disconnected, true, false)
    }),
    ("sign-ins-github-disconnected-narrow", |s| {
        show(s, Connection::Disconnected, true, true)
    }),
    ("sign-ins-github-refused", |s| {
        show(
            s,
            crate::source::connect_github::missing_sign_in(),
            true,
            false,
        )
    }),
    ("sign-ins-github-choosing", |s| {
        show(s, Connection::Choosing, true, false)
    }),
    ("sign-ins-github-not-working", |s| {
        show(
            s,
            Connection::NotWorking {
                sentence: "The GitHub credential isn’t in the vault any more.".into(),
            },
            true,
            false,
        )
    }),
    ("sign-ins-github-not-disconnected", |s| {
        show(
            s,
            Connection::NotDisconnected {
                sentence: "The account service couldn’t be reached.".into(),
            },
            true,
            false,
        )
    }),
    ("sign-ins-github-narrow", |s| {
        show(s, Connection::NotConnected, true, true)
    }),
];

fn show(s: &mut App, connection: Connection, opened: bool, narrow: bool) {
    super::show(s, Preview::Rest);
    let mut rows = super::rows(Preview::Rest, 0);
    rows.truncate(if narrow { 1 } else { 2 });
    if narrow {
        rows[0]["name"] = json!("AResearchAndDevelopmentSignInWithAnUnusuallyLongName");
        rows[0]["label"] = json!("BakehouseDocumentationAndDevelopmentOnThisComputer");
    }
    let mut github = super::connector(KEY, NAME, "communication", "ok", None, true);
    github["groups"] = json!(["connector"]);
    github["label"] = json!(if narrow {
        "BakeryOrdersAndGardenProjectAutomationWithALongName"
    } else {
        "bakery-orders"
    });
    rows.push(github);
    let mut providers = super::providers();
    providers.push(json!({"id": KEY, "provider": "github", "display_name": NAME, "mode": "key", "account_id": "none", "device_option": false}));
    *s.panes.sign_ins = State {
        vault: super::inventory_with(rows, false, providers),
        preview: narrow.then_some(Preview::Narrow),
        ..State::default()
    };
    s.data.github_connection.state = connection;
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::SignIns)
        .expect("the scene shows Sign-ins & keys")
        .0;
    *s.windows.scene_mut().panes.github_connection = opened.then_some((pane, false));
}
