//! The samples the Connect rows' pictures and window tests are drawn from:
//! Basal's served card for a new flow, carrying the vault's connect
//! statements as Basal files them; the vault's recorded `connect.describe`
//! answer, with Notion and Linear added in its shape; and the Sign-ins &
//! keys list with the token key row the vault recorded. For a review naming
//! two addresses on one MCP server, the vault's recorded replies about
//! generic server sign-ins, moved to the review's addresses. Nothing here is
//! sent: the sign-in of the signing picture is run in core with the replies
//! given here, and every request it builds is dropped.

use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::state::Input;
use alfonso_core::wire::consent::{self, Card};
use serde_json::{Value, json};

use super::super::scenes as place;
use crate::state::App;

/// Which state of the rows a picture or test shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// Nothing connected yet but Linear.
    Rest,
    /// The person pressed Sign in… on Notion; the browser is open.
    Signing,
    /// Everything connected.
    Done,
}

/// The card's reference, as Basal names it in each connect statement.
pub(crate) const REFERENCE: &str = "install-card:01";
/// The services the sample card needs, in its order.
pub(crate) const PROVIDERS: [&str; 3] = ["appstoreconnect", "notion", "linear"];

const SERVED: &str = include_str!(
    "../../../../fixtures/basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
);
const DESCRIBE: &str = include_str!("../../../../fixtures/connect-flow-v1/connect-describe.json");
const TOKEN_KEY: &str = include_str!("../../../../fixtures/token-key-v1/desktop-key.json");
const SAFETY: &str =
    include_str!("../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json");
/// The vault's recorded replies about generic MCP server sign-ins.
const SIGNIN: &str = include_str!("../../../../fixtures/desktop-mcp-signin-v1/cases.json");

/// The made-up accounts of the two-address review: who team A's server
/// and Notion are signed in as. Made up, as every account in these samples is.
const SERVER_ACCOUNT: &str = "Alex";
const NOTION_ACCOUNT: &str = "alex@example.com";

/// The services of the voice-and-media samples, in the card's order:
/// OpenAI, whose single key the vault's own step takes and whose key row
/// asks whether a new key also serves voice and media while the vault is
/// set to ask, and App Store Connect, whose key row never asks it.
pub(crate) const MEDIA_PROVIDERS: [&str; 2] = ["openai", "appstoreconnect"];

/// Basal's served card for a new flow, with one connect statement per
/// provider of `providers`, each request lapsing at `expires_at_ms`.
pub(crate) fn flow_card(providers: &[&str], expires_at_ms: i64) -> Card {
    flow_card_under(providers, REFERENCE, expires_at_ms)
}

/// [`flow_card`] with its statements under the card reference `reference`.
pub(crate) fn flow_card_under(providers: &[&str], reference: &str, expires_at_ms: i64) -> Card {
    let served: Value = serde_json::from_str(SERVED).expect("the pinned card reads");
    let mut card = served["result"].clone();
    let install = &mut card["flowInstall"];
    // Keys in sorted order: the statement's bytes are its canonical form.
    let flow = json!({
        "code_hash": install["code_hash"],
        "flow_id": install["flow_id"],
        "install_id": "00000000000000000000000000000003",
        "version": install["version"],
    });
    let secrets: Vec<Value> = providers
        .iter()
        .enumerate()
        .map(|(at, provider)| {
            let request_id = format!("01HF7YAT0000000000000000C{at}");
            let statement = json!({
                "connect": {"connect_ref": reference, "name": "key", "provider": provider},
                "durations": ["version"],
                "flow": flow,
                "member_id": "fed-computer:22222222222222222222222222222222",
                "request_expires_at_ms": expires_at_ms,
                "request_id": request_id,
                "use": {"host": "api.example.com", "location": "authorization_bearer",
                        "methods": ["GET"], "path_prefix": "/v1"},
                "v": "ck-secret-flow-connect-statement/v1",
            });
            let bytes = serde_json::to_vec(&canonical(&statement)).expect("a statement encodes");
            json!({"request_id": request_id, "statement_b64url": base64url(&bytes)})
        })
        .collect();
    install["flow_identity"] = flow;
    install["secrets"] = json!(secrets);
    card["expiresAtMs"] = json!(expires_at_ms);
    consent::card(&card).expect("the sample card reads")
}

/// Unpadded base64url, as the vault writes a statement's bytes on a card.
pub(crate) fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (at, byte)| n | u32::from(*byte) << (16 - 8 * at));
        for at in 0..=chunk.len() {
            out.push(char::from(ALPHABET[(n >> (18 - 6 * at) & 63) as usize]));
        }
    }
    out
}

/// `value` with every object's keys in sorted order, whatever order the
/// map keeps them in.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut pairs: Vec<_> = map.iter().collect();
            pairs.sort_by_key(|(key, _)| *key);
            let mut sorted = serde_json::Map::new();
            for (key, value) in pairs {
                sorted.insert(key.clone(), canonical(value));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// The vault's recorded desktop answer, with Notion and Linear as browser
/// sign-ins in the shape it gives a known provider.
pub(crate) fn describe_body(look: Look) -> Vec<u8> {
    describe_named(look, "Notion")
}

fn describe_named(look: Look, notion: &str) -> Vec<u8> {
    let samples: Value = serde_json::from_str(DESCRIBE).expect("the pinned answers read");
    let mut body = samples["cases"]["desktop_disconnected"]["body"].clone();
    let done = look == Look::Done;
    let providers = &mut body["result"]["providers"];
    providers["appstoreconnect"]["connected"] = json!(done);
    providers["notion"] = json!({"connected": done, "display_name": notion, "mode": "browser"});
    providers["linear"] = json!({"connected": true, "display_name": "Linear", "mode": "browser"});
    serde_json::to_vec(&body).expect("an answer encodes")
}

fn account(id: &str, provider: &str, identity: &str) -> Value {
    json!({"id": id, "incarnation": "one", "kind": "account", "name": id,
           "provider": provider, "identity": identity,
           "status": {"state": "ok"}, "setup": [], "permissions": []})
}

/// The Sign-ins & keys list for `look`: Linear signed in, and when all is
/// connected, App Store Connect's key under its label and Notion signed in.
pub(crate) fn inventory(look: Look) -> Vec<Value> {
    let mut rows = vec![account("oauth:linear", "linear", "ada@example.com")];
    if look == Look::Done {
        let samples: Value = serde_json::from_str(TOKEN_KEY).expect("the pinned rows read");
        let mut key = samples["connectors.list_row"].clone();
        key["id"] = json!("tokenkey:appstoreconnect:testflight");
        rows.push(key);
        rows.push(account("oauth:notion", "notion", "ada@example.com"));
    }
    rows
}

/// The vault's `login.providers` entries for the sample's services: App
/// Store Connect's as recorded, with its fields.
pub(crate) fn providers() -> Vec<Value> {
    let samples: Value = serde_json::from_str(TOKEN_KEY).expect("the pinned rows read");
    vec![
        samples["login.providers_row"].clone(),
        json!({"id": "oauth:notion", "provider": "notion", "display_name": "Notion",
               "mode": "browser", "device_option": false, "account_id": "none"}),
        json!({"id": "oauth:linear", "provider": "linear", "display_name": "Linear",
               "mode": "browser", "device_option": false, "account_id": "none"}),
    ]
}

/// Gives the Sign-ins & keys state the list, the vault's answer about the
/// sample's providers and, for the signing picture, Notion's sign-in as the
/// vault answered it, as if the rows had read and pressed them.
pub(crate) fn rows(s: &mut App, look: Look) {
    rows_with(s, look, inventory(look), &describe_body(look));
}

/// The rest picture's rows with `long` in every place a name goes: the
/// service's name and the account a sign-in is for.
pub(crate) fn lengthen(s: &mut App, long: &str) {
    let mut rows = inventory(Look::Rest);
    rows[0]["identity"] = json!(format!("{long}@example.com"));
    rows_with(s, Look::Rest, rows, &describe_named(Look::Rest, long));
}

/// Opens App Store Connect's key form under its row, as Add key… does.
pub(crate) fn open_key_form(s: &mut App) {
    let need = alfonso_core::connect::Need {
        provider: PROVIDERS[0].into(),
        connect_ref: REFERENCE.into(),
        resource: None,
    };
    let fields = match super::rows(s, s.windows.first_id(), std::slice::from_ref(&need))
        .rows
        .first()
    {
        Some(alfonso_core::connect::Row {
            end: alfonso_core::connect::End::AddKey { fields, .. },
            ..
        }) => fields.clone(),
        _ => return,
    };
    let form = super::KeyForm::new(&fields);
    s.panes.sign_ins.connect.forms.push((need, form));
}

/// Which saved Google Workspace accounts a picture of a widened plugin
/// update shows under its connected row, and what is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Accounts {
    /// Two accounts, nothing picked.
    Two,
    /// Two accounts, the second picked.
    Picked,
    /// One account, not picked.
    One,
    /// The second account was picked, then the list renamed it: the pick
    /// is gone.
    Changed,
    /// Two accounts with long words wherever an account's name goes.
    Long,
    /// The second account was picked and took the new permissions.
    Added,
    /// The second account was picked, and the person signed in with another
    /// one: the row asks whether that one may replace it.
    Other,
}

/// The made-up saved Google Workspace accounts of the pictures: the id,
/// whom each is signed in as, and its label.
const WORKSPACE: [(&str, &str, Option<&str>); 2] = [
    ("oauth:google-workspace", "ada@example.com", None),
    (
        "oauth:google-workspace:work",
        "ada@work.example",
        Some("work"),
    ),
];

fn workspace_rows(accounts: &[(&str, &str, Option<&str>)]) -> Vec<Value> {
    accounts
        .iter()
        .map(|(id, identity, label)| {
            let mut row = account(id, "google-workspace", identity);
            row["label"] = json!(label);
            row
        })
        .collect()
}

/// The Sign-ins & keys list holding the saved Google Workspace accounts
/// `look` names, Google Workspace connected, and the pick `look` names,
/// as if the review's rows had read them and the person had pressed the
/// account. Nothing is sent.
pub(crate) fn workspace_accounts(s: &mut App, look: Accounts) {
    let long = (
        "oauth:google-workspace:shared",
        "ada.example.for.every.shared.delegated.and.archived.mailbox@workspace-of-the-whole-company.example",
        Some("Shared mailboxes of every team, delegated calendars and the archive kept for years"),
    );
    let listed: Vec<_> = match look {
        Accounts::One => WORKSPACE[..1].to_vec(),
        Accounts::Long => vec![WORKSPACE[0], long],
        Accounts::Two
        | Accounts::Picked
        | Accounts::Changed
        | Accounts::Added
        | Accounts::Other => WORKSPACE.to_vec(),
    };
    let (vault, _) = place::inventory_and_watch(workspace_rows(&listed), false, providers());
    s.panes.sign_ins.vault = vault;
    workspace_row(s, true);
    if matches!(
        look,
        Accounts::Picked | Accounts::Changed | Accounts::Added | Accounts::Other
    ) {
        let needs = super::open_needs(s);
        let picked = alfonso_core::panes::catalog::review::rescope::Account {
            id: WORKSPACE[1].0.into(),
            title: WORKSPACE[1].1.into(),
            subtitle: WORKSPACE[1].2.map(str::to_owned),
        };
        s.panes.sign_ins.connect.picks = needs
            .into_iter()
            .map(|need| (need, picked.clone()))
            .collect();
    }
    if look == Accounts::Changed {
        // The vault's list changes under the pick: the picked account is
        // now signed in as someone else, and the rows' poll drops the pick.
        relist_workspace(s, "ada@new-work.example");
        let needs = super::open_needs(s);
        super::rescope::forget_stale(s, &needs);
    }
    if look == Accounts::Added {
        added(s);
    }
    if look == Accounts::Other {
        let (need, offer) = workspace_offer(s).expect("the row offers its accounts");
        place::other_account::ask(&mut s.panes.sign_ins.vault, |vault, input| {
            vault.start_rescope(
                &need,
                "Google Workspace",
                WORKSPACE[1].0,
                offer.scopes,
                input,
            )
        });
    }
}

/// The review's Google Workspace need and the accounts its row offers.
fn workspace_offer(
    s: &App,
) -> Option<(
    alfonso_core::connect::Need,
    alfonso_core::panes::catalog::review::rescope::Offer,
)> {
    let window = s.windows.ids().first().copied()?;
    let need = super::window_needs(s, window)
        .into_iter()
        .find(|need| need.provider == "google-workspace")?;
    let row = super::row_of(s, window, &need)?;
    let offer = super::rescope::offer(s, window, &row)?;
    Some((need, offer))
}

/// The picked account's sign-in for the review's new permissions, run in
/// core as Continue would start it and answered as the vault answers a
/// finished one. A gate of its own, settled a moment ago, lets the sample
/// press through; the request it builds goes nowhere.
fn added(s: &mut App) {
    let Some((need, offer)) = workspace_offer(s) else {
        return;
    };
    let done = done(WORKSPACE[1]);
    let _ = ended(&mut s.panes.sign_ins.vault, &done, |vault, input| {
        vault.start_rescope(
            &need,
            "Google Workspace",
            WORKSPACE[1].0,
            offer.scopes,
            input,
        )
    });
}

/// The vault's word that a sign-in to `account` ended well.
fn done((id, identity, _): (&str, &str, Option<&str>)) -> Value {
    json!({"event": "done", "id": id, "identity": {"email": identity}, "notes": []})
}

/// Runs the sign-in `start` begins in `vault` to the vault's last word on
/// it, `event`. Every request it builds goes nowhere; the read that follows,
/// if one does, is given back.
fn ended(
    vault: &mut alfonso_core::sign_ins::state::State,
    event: &Value,
    start: impl FnOnce(
        &mut alfonso_core::sign_ins::state::State,
        Input<'_>,
    ) -> Option<alfonso_core::sign_ins::state::Effect>,
) -> Option<alfonso_core::sign_ins::state::Effect> {
    let began = std::time::Instant::now();
    let mut gate = Gate::default();
    gate.set_active(0, true, began);
    let input = Input {
        gate: &mut gate,
        press: Press::Direct,
        now: began + std::time::Duration::from_secs(5),
    };
    let Some(alfonso_core::sign_ins::state::Effect::Write { id, .. }) = start(vault, input) else {
        panic!("the sample sign-in starts");
    };
    let session = json!({"result": {"session": "sample", "mode": "loopback",
                                    "url": "https://accounts.example/sign-in"}});
    let watch = vault
        .start_reply(
            id,
            Ok(&serde_json::to_vec(&session).expect("a session encodes")),
        )
        .into_iter()
        .find_map(|effect| match effect {
            alfonso_core::sign_ins::state::Effect::WatchSession(watch) => Some(watch),
            _ => None,
        })
        .expect("the sample sign-in is watched");
    vault.session_reply(
        &watch,
        Ok(&serde_json::to_vec(event).expect("an event encodes")),
    )
}

/// How the step after an installation stands in a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Installed {
    /// One saved account, nothing pressed.
    One,
    /// Two saved accounts, none picked.
    Two,
    /// The one account's sign-in runs in the browser.
    Signing,
    /// The one account took the permissions, and the vault lists them.
    Added,
    /// Its sign-in ended well, but the vault doesn't list permissions yet.
    SignedIn,
    /// Its sign-in ended well, but the vault lists all but the permission
    /// `0`.
    StillMissing(&'static str),
    /// The person left the permission `0` unticked on the service's page.
    Refused(&'static str),
    /// The person signed in with another account than the saved one.
    Other,
    /// Two accounts with long words wherever an account's name goes.
    Long,
}

/// The saved Google Workspace accounts of `look` for the installation the
/// scene's dialog shows saved, and its sign-in as far as `look` says.
/// Nothing is sent. An app that doesn't offer to add permissions yet
/// (`alfonso_core::sign_ins::add_permission::offered`) shows the saved
/// installation as it is.
pub(crate) fn workspace_after_install(s: &mut App, look: Installed) {
    if super::open_needs(s).is_empty() {
        return;
    }
    workspace_accounts(
        s,
        match look {
            Installed::Two => Accounts::Two,
            Installed::Long => Accounts::Long,
            _ => Accounts::One,
        },
    );
    let window = s.windows.ids()[0];
    let need = super::window_needs(s, window)
        .into_iter()
        .next()
        .expect("the installation needs a sign-in");
    let ask = super::after_install::step(s, window, &need)
        .expect("the installation asks for permissions")
        .ask;
    let scopes = ask.scopes.clone();
    let start = move |vault: &mut alfonso_core::sign_ins::state::State, input: Input<'_>| {
        vault.start_add_permission(&need, "Google Workspace", WORKSPACE[0].0, ask.scopes, input)
    };
    let vault = &mut s.panes.sign_ins.vault;
    match look {
        Installed::One | Installed::Two | Installed::Long => {}
        Installed::Signing => {
            let _ = ended(vault, &json!({"event": "waiting"}), start);
        }
        Installed::Added | Installed::SignedIn | Installed::StillMissing(_) => {
            let read = ended(vault, &done(WORKSPACE[0]), start);
            let Some(alfonso_core::sign_ins::state::Effect::Read(read)) = read else {
                panic!("the vault's list is read again");
            };
            let mut rows = workspace_rows(&WORKSPACE[..1]);
            if look != Installed::SignedIn {
                rows[0]["scopes"] = scopes
                    .iter()
                    .map(|scope| scope.scope.as_str())
                    .filter(|scope| !matches!(look, Installed::StillMissing(one) if one == *scope))
                    .collect();
            }
            let body = json!({"result": {"rows": rows}});
            vault.read_reply(
                &read,
                Ok(&serde_json::to_vec(&body).expect("a list encodes")),
            );
        }
        Installed::Refused(missing) => {
            let _ = ended(
                vault,
                &json!({"event": "failed", "reason": "scope_not_granted",
                        "missing_scopes": [missing]}),
                start,
            );
        }
        Installed::Other => place::other_account::ask(vault, start),
    }
}

/// The two saved Google Workspace accounts again, the vault now saying which
/// permissions each has, or not saying (`None`).
#[cfg(test)]
pub(crate) fn workspace_granted(s: &mut App, granted: &[Option<Vec<&str>>]) {
    let mut rows = workspace_rows(&WORKSPACE[..granted.len()]);
    for (row, granted) in rows.iter_mut().zip(granted) {
        if let Some(granted) = granted {
            row["scopes"] = json!(granted);
        }
    }
    let (vault, _) = place::inventory_and_watch(rows, false, providers());
    s.panes.sign_ins.vault = vault;
    workspace_row(s, true);
}

/// The Sign-ins & keys list read again with the second saved Google
/// Workspace account signed in as `identity`, as after a change the
/// vault reported.
pub(crate) fn relist_workspace(s: &mut App, identity: &str) {
    let mut listed = WORKSPACE;
    listed[1].1 = identity;
    let (vault, _) = place::inventory_and_watch(workspace_rows(&listed), false, providers());
    s.panes.sign_ins.vault = vault;
    workspace_row(s, true);
}

/// The needs of every open window's card, as the rows key them.
#[cfg(test)]
pub(crate) fn open_review_needs(s: &App) -> Vec<alfonso_core::connect::Need> {
    super::open_needs(s)
}

/// Answer the plugin review's own read, not the separate Google provider
/// used by the review of a flow. This says nothing about granted scopes.
pub(crate) fn workspace_row(s: &mut App, connected: bool) {
    let needs = super::open_needs(s);
    let state = &mut *s.panes.sign_ins;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    let read = state
        .connect
        .describe
        .want(&needs, notices, true)
        .expect("the plugin needs a sign-in");
    let body = json!({"result": {"providers": {"google-workspace": {
        "connected": connected, "display_name": "Google Workspace", "mode": "browser"
    }}}});
    let bytes = serde_json::to_vec(&body).expect("an answer encodes");
    state.connect.describe.reply(read.id, Ok(&bytes));
}

/// Gives the rows of `needs` the vault's describe answer `body`, asked
/// afresh, as if the rows had read it.
pub(crate) fn described_as(s: &mut App, needs: &[alfonso_core::connect::Need], body: &[u8]) {
    let state = &mut *s.panes.sign_ins;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    if let Some(read) = state.connect.describe.want(needs, notices, true) {
        state.connect.describe.reply(read.id, Ok(body));
    }
}

/// The rows of the Catalog review's connect sample: Google to sign in to,
/// Notion signed in.
pub(crate) fn review_rows(s: &mut App) {
    let samples: Value = serde_json::from_str(DESCRIBE).expect("the pinned answers read");
    let mut body = samples["cases"]["desktop_disconnected"]["body"].clone();
    body["result"]["providers"] = json!({
        "google": {"connected": false, "display_name": "Google", "mode": "browser"},
        "notion": {"connected": true, "display_name": "Notion", "mode": "browser"},
    });
    let (vault, _) = place::inventory_and_watch(
        vec![account("oauth:notion", "notion", "ada@example.com")],
        false,
        providers(),
    );
    let needs: Vec<_> = ["google", "notion"]
        .iter()
        .map(|provider| alfonso_core::connect::Need {
            provider: (*provider).into(),
            connect_ref: "00000000000000000000000000000001".into(),
            resource: None,
        })
        .collect();
    let state = &mut *s.panes.sign_ins;
    state.vault = vault;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    if let Some(read) = state.connect.describe.want(&needs, notices, true) {
        let bytes = serde_json::to_vec(&body).expect("an answer encodes");
        state.connect.describe.reply(read.id, Ok(&bytes));
    }
}

fn rows_with(s: &mut App, look: Look, inventory: Vec<Value>, described: &[u8]) {
    let (vault, _) = place::inventory_and_watch(inventory, false, providers());
    let needs: Vec<_> = PROVIDERS
        .iter()
        .map(|provider| alfonso_core::connect::Need {
            provider: (*provider).into(),
            connect_ref: REFERENCE.into(),
            resource: None,
        })
        .collect();
    let state = &mut *s.panes.sign_ins;
    state.vault = vault;
    let notices = state.vault.inventory_notices();
    // Asked afresh, so a picture that sets its rows twice shows the second.
    state.connect.describe.forget();
    let read = state
        .connect
        .describe
        .want(&needs, notices, true)
        .expect("the providers are asked about");
    state.connect.describe.reply(read.id, Ok(described));
    if look == Look::Signing {
        // A gate of its own, settled a moment ago, lets the sample press
        // through; the request it builds goes nowhere.
        let start = std::time::Instant::now();
        let mut gate = Gate::default();
        gate.set_active(0, true, start);
        let later = start + std::time::Duration::from_secs(5);
        let Some(alfonso_core::sign_ins::state::Effect::Write { id, .. }) =
            state.vault.start_connect(
                &needs[1],
                "Notion",
                alfonso_core::sign_ins::state::ConnectMethod::SignIn,
                Input {
                    gate: &mut gate,
                    press: Press::Direct,
                    now: later,
                },
            )
        else {
            panic!("the sample sign-in starts");
        };
        let session = json!({"result": {"session": "sample", "mode": "loopback",
                                        "url": "https://notion.example/sign-in"}});
        let _ = state.vault.start_reply(
            id,
            Ok(&serde_json::to_vec(&session).expect("a session encodes")),
        );
    }
}

/// The vault's recorded `login.providers` reply with its
/// `media_keys_for_new_keys` setting at `setting` ("ask" or "automatic").
pub(crate) fn safety_catalog(setting: &str) -> Value {
    let samples: Value = serde_json::from_str(SAFETY).expect("the pinned catalog reads");
    samples["login.providers"][setting]["reply"]["body"].clone()
}

/// Gives the Sign-ins & keys state the vault's `catalog` and its recorded
/// answer about OpenAI and App Store Connect, neither connected, as if the
/// rows of a card needing both under `reference` had read them.
pub(crate) fn media_rows(s: &mut App, reference: &str, catalog: Value) {
    let samples: Value = serde_json::from_str(DESCRIBE).expect("the pinned answers read");
    let mut body = samples["cases"]["desktop_disconnected"]["body"].clone();
    let recorded = body["result"]["providers"].clone();
    body["result"]["providers"] = MEDIA_PROVIDERS
        .iter()
        .map(|provider| ((*provider).to_owned(), recorded[*provider].clone()))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let (vault, _) = place::inventory_with_catalog(Vec::new(), catalog);
    let needs: Vec<_> = MEDIA_PROVIDERS
        .iter()
        .map(|provider| alfonso_core::connect::Need {
            provider: (*provider).into(),
            connect_ref: reference.into(),
            resource: None,
        })
        .collect();
    let state = &mut *s.panes.sign_ins;
    state.vault = vault;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    let read = state
        .connect
        .describe
        .want(&needs, notices, true)
        .expect("the providers are asked about");
    let bytes = serde_json::to_vec(&body).expect("an answer encodes");
    state.connect.describe.reply(read.id, Ok(&bytes));
}

/// Opens the voice-and-media question under OpenAI's row, as Add key…
/// does while the vault asks it, with the switch off.
pub(crate) fn open_media_step(s: &mut App) {
    let need = alfonso_core::connect::Need {
        provider: MEDIA_PROVIDERS[0].into(),
        connect_ref: REFERENCE.into(),
        resource: None,
    };
    s.panes.sign_ins.connect.steps.push((need, false));
}

/// The vault's recorded reply of the generic MCP sign-in case `case`, as
/// JSON.
fn recorded(case: &str) -> Value {
    let cases: Value = serde_json::from_str(SIGNIN).expect("the pinned replies read");
    let body = cases["cases"][case]["replies"][0]["body_utf8"]
        .as_str()
        .expect("the case has its reply");
    serde_json::from_str(body).expect("the reply reads")
}

/// The vault's answer about the one server a browser add put at `need`'s
/// address, as if Sign in to ‹name› had asked it: the recorded answer
/// about an address that isn't signed in, moved to this address, with the
/// vault's catalog and the Sign-ins & keys list `rows`.
pub(crate) fn added_server_row(s: &mut App, need: &alfonso_core::connect::Need, rows: Vec<Value>) {
    let Some(address) = need.resource.as_deref() else {
        return;
    };
    let mut body = recorded("describe_stored_resources");
    let entry = body["result"]["resources"]["https://mcp.example.test/other/mcp"].clone();
    let mut resources = serde_json::Map::new();
    resources.insert(address.to_owned(), entry);
    body["result"]["resources"] = resources.into();
    let (vault, _) = place::inventory_and_watch(rows, false, providers());
    let state = &mut *s.panes.sign_ins;
    state.vault = vault;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    if let Some(read) = state
        .connect
        .describe
        .want(std::slice::from_ref(need), notices, true)
    {
        let bytes = serde_json::to_vec(&body).expect("an answer encodes");
        state.connect.describe.reply(read.id, Ok(&bytes));
    }
}

/// The vault's answers for a Catalog review whose `needs` name two
/// addresses on one MCP server and Notion, as if its rows had read them.
/// The describe answer is the recorded one about two paths on one host,
/// its entries moved to the review's addresses in order (the first
/// connected, the second not), with Notion connected in a known provider's
/// shape. The Sign-ins & keys list holds the first address's record, in
/// the recorded generic row's shape under the id a sign-in to it is kept
/// under, and a Notion sign-in, each signed in as one of those made-up
/// accounts.
pub(crate) fn server_rows(s: &mut App, needs: &[alfonso_core::connect::Need]) {
    use alfonso_core::wire::login::server;

    let addresses: Vec<&str> = needs
        .iter()
        .filter_map(|need| need.resource.as_deref())
        .collect();
    let mut body = recorded("describe_stored_resources");
    let entries = [
        "https://mcp.example.test/team/mcp",
        "https://mcp.example.test/other/mcp",
    ]
    .map(|address| body["result"]["resources"][address].clone());
    let result = &mut body["result"];
    result["resources"] = addresses
        .iter()
        .zip(entries)
        .map(|(address, entry)| ((*address).to_owned(), entry))
        .collect::<serde_json::Map<_, _>>()
        .into();
    result["providers"]["notion"] =
        json!({"connected": true, "display_name": "Notion", "mode": "browser"});
    let mut rows = vec![account("oauth:notion", "notion", NOTION_ACCOUNT)];
    if let Some(first) = addresses.first() {
        let mut row = recorded("list_connectors_after_notice")["result"]["rows"][1].clone();
        row["id"] = json!(server::new_id(first).expect("the sample's address is admissible"));
        row["resource"] = json!(first);
        row["identity"] = json!(SERVER_ACCOUNT);
        rows.insert(0, row);
    }
    let (vault, _) = place::inventory_and_watch(rows, false, providers());
    let state = &mut *s.panes.sign_ins;
    state.vault = vault;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    if let Some(read) = state.connect.describe.want(needs, notices, true) {
        let bytes = serde_json::to_vec(&body).expect("an answer encodes");
        state.connect.describe.reply(read.id, Ok(&bytes));
    }
}

/// The vault's answer for a Catalog review whose `needs` name generic MCP
/// server addresses, every one of them signed in, as if the review's rows
/// had read it: the recorded answer about a signed-in address, moved to
/// each address the needs name. The Sign-ins & keys list is left unread,
/// so no row names whom it is signed in as.
pub(crate) fn servers_connected(s: &mut App, needs: &[alfonso_core::connect::Need]) {
    let mut body = recorded("describe_stored_resources");
    let entry = body["result"]["resources"]["https://mcp.example.test/team/mcp"].clone();
    body["result"]["resources"] = needs
        .iter()
        .filter_map(|need| need.resource.clone())
        .map(|address| (address, entry.clone()))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let state = &mut *s.panes.sign_ins;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    if let Some(read) = state.connect.describe.want(needs, notices, true) {
        let bytes = serde_json::to_vec(&body).expect("an answer encodes");
        state.connect.describe.reply(read.id, Ok(&bytes));
    }
}

/// The recorded review of the Linear plugin, which needs its one generic
/// MCP server address signed in.
pub(crate) const SERVER_PLUGIN_REVIEW: &str =
    include_str!("../../../../fixtures/catalog-review-v2/agent-plugin-server.json");

/// Gives the open dialog's generic server rows a disconnected describe
/// answer and starts the first server's sign-in in core only, ending it
/// with a `discovery_unusable` refusal in the vault's shape. The window's
/// gate is left look-only, no route or effect runner is installed, and
/// every effect core returns is dropped, so a picture sends nothing.
pub(crate) fn server_sign_in_refused(s: &mut App) {
    use alfonso_core::sign_ins::state::{ConnectMethod, Effect};
    use alfonso_core::wire::login::server;

    let needs: Vec<alfonso_core::connect::Need> = super::open_needs(s)
        .into_iter()
        .filter(|need| need.provider == server::PROVIDER)
        .collect();
    let Some(first) = needs.first() else {
        return;
    };
    let mut body = recorded("describe_stored_resources");
    let entry = body["result"]["resources"]["https://mcp.example.test/other/mcp"].clone();
    let mut resources = serde_json::Map::new();
    for need in &needs {
        if let Some(resource) = &need.resource {
            resources.insert(resource.clone(), entry.clone());
        }
    }
    body["result"]["resources"] = resources.into();
    let vault = place::inventory_with(Vec::new(), false, providers());
    s.panes.sign_ins.vault = vault;
    described_as(
        s,
        &needs,
        &serde_json::to_vec(&body).expect("a describe body encodes"),
    );

    let name = super::row_of(s, s.windows.first_id(), first)
        .map(|row| row.name)
        .unwrap_or_default();
    let start = std::time::Instant::now();
    let mut gate = Gate::default();
    gate.set_active(0, true, start);
    let now = start + std::time::Duration::from_secs(5);
    let state = &mut *s.panes.sign_ins;
    let Some(Effect::Write { id, .. }) = state.vault.start_connect(
        first,
        &name,
        ConnectMethod::SignIn,
        Input {
            gate: &mut gate,
            press: Press::Direct,
            now,
        },
    ) else {
        return;
    };
    let refusal = json!({"result": {"error": {
        "class": "permanent", "code": "discovery_failed", "message": "discovery failed"
    }}});
    let reply = serde_json::to_vec(&refusal).expect("a refusal encodes");
    let effects = state.vault.start_reply(id, Ok(&reply));
    drop(effects);
}
