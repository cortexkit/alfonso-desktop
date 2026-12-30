use alfonso_core::sign_ins::secrets as rules;
use alfonso_core::wire::secrets::{self, DeleteStatement, Entry, Failure, Kind};
use alfonso_core::wire::sync::Synced;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Page, Question, form::Form};
use crate::state::App;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preview {
    Rest,
    Opened,
    AddKey,
    AddLogin,
    AddSudo,
    Delete,
    Elsewhere,
    Empty,
    Long,
    /// A fleet-mode list, drawn at the window's width.
    Fleet,
    /// A fleet-mode list in a pane narrow enough for its rows to stack.
    FleetNarrow,
    Reports,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("story-rest", |s| show(s, Preview::Rest)),
    ("story-opened", |s| show(s, Preview::Opened)),
    ("secrets-edit-opened", super::edit_scenes::opened),
    ("secrets-edit-websites", super::edit_scenes::websites),
    ("secrets-edit-replace", super::edit_scenes::replacement),
    ("secrets-edit-awaits", super::edit_scenes::awaits),
    ("secrets-edit-behind", super::edit_scenes::behind),
    ("secrets-edit-refused", super::edit_scenes::refused),
    ("secrets-edit-long", super::edit_scenes::long),
    ("story-add-key", |s| show(s, Preview::AddKey)),
    ("secrets-service-key-too-short", key_too_short_scene),
    ("secrets-service-key-unusable-refused", key_refused_scene),
    ("secrets-key-ports", ports_scene),
    ("secrets-key-ports-opened", |s| {
        ports_scene(s);
        s.panes.sign_ins.secrets.opened = Some("mixed".into());
    }),
    ("secrets-key-port-refused", |s| {
        show(s, Preview::AddKey);
        if let Some(form) = &mut s.panes.sign_ins.secrets.add {
            form.hosts[0].host = TextEdit::new("nas.home.example:8443/v1");
            let refused = form.put(false).expect_err("this vault takes no port");
            form.show(refused);
        }
    }),
    ("story-add-login", |s| show(s, Preview::AddLogin)),
    ("story-add-sudo", |s| show(s, Preview::AddSudo)),
    ("story-delete", |s| show(s, Preview::Delete)),
    ("story-delete-all-computers", |s| synced_delete(s, 1)),
    ("story-delete-all-computers-copies", |s| synced_delete(s, 3)),
    ("story-delete-changed", |s| {
        show(s, Preview::Rest);
        refused_in_scene(s, "atlas-api", "not_found");
    }),
    ("story-elsewhere", |s| show(s, Preview::Elsewhere)),
    ("story-empty", |s| show(s, Preview::Empty)),
    ("secrets-long-labels", |s| show(s, Preview::Long)),
    ("secrets-site-icons", site_icons),
    ("secrets-fleet-own", |s| super::fleet_scenes::own(s, false)),
    ("secrets-fleet-own-states", |s| {
        super::fleet_scenes::own(s, true)
    }),
    ("secrets-fleet-copies", |s| {
        super::fleet_scenes::copies(s, Preview::Fleet, false)
    }),
    ("secrets-fleet-copies-narrow", |s| {
        super::fleet_scenes::copies(s, Preview::FleetNarrow, false)
    }),
    ("secrets-fleet-copies-long", |s| {
        super::fleet_scenes::copies(s, Preview::Fleet, true)
    }),
    ("secrets-fleet-elsewhere", super::fleet_scenes::elsewhere),
    ("secrets-fleet-removing", super::fleet_scenes::removing),
    ("secrets-reported", super::reported_scenes::list),
    (
        "secrets-reported-question",
        super::reported_scenes::question,
    ),
    ("secrets-reported-waiting", super::reported_scenes::waiting),
    (
        "secrets-reported-incomplete",
        super::reported_scenes::incomplete,
    ),
    (
        "secrets-fleet-catching-up",
        super::fleet_scenes::catching_up,
    ),
    ("secrets-there", |s| super::there_scenes::list(s, false)),
    ("secrets-there-opened", |s| {
        super::there_scenes::list(s, true)
    }),
    ("secrets-there-long", super::there_scenes::long),
    ("secrets-there-narrow", super::there_scenes::narrow),
    ("secrets-other-computer", super::there_scenes::restored),
];

fn show(s: &mut App, preview: Preview) {
    show_rows(s, preview, |_| {});
}

/// The vault's own replies about keys for a port or an IP address.
const PORTS: &str = include_str!("../../../../fixtures/secret-rule-port-vault-v1/list.json");

/// Every form of such a key, one that a paired computer doesn't hold yet and
/// one whose address isn't allowed any more: the rows of three of the vault's
/// recorded lists, as one.
fn ports_scene(s: &mut App) {
    let cases: Value = serde_json::from_str(PORTS).expect("the pinned sample reads");
    let mut rows = Vec::new();
    let named = |case: usize, name: &str| {
        let mut row = cases[case]["reply"]["secrets"][0].clone();
        row["name"] = name.into();
        row
    };
    rows.extend(cases[0]["reply"]["secrets"].as_array().cloned().unwrap());
    rows.push(named(2, "backup-box"));
    rows.push(named(3, "old-router"));
    s.data.computers.read = Some(Ok(alfonso_core::wire::computers::Candidates {
        registry: "synced".into(),
        devices: vec![alfonso_core::wire::computers::Candidate {
            fingerprint: "33333333333333333333333333333333".into(),
            name: "studio".into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        }],
        automatic_shares: None,
    }));
    let list = json!({"rule_ports": true, "secrets": rows});
    show_listing(s, Preview::Rest, &list, None);
}

/// The Add form's service-key field after the person typed ten bytes and
/// left it: the length line stands under the form, and nothing was sent.
fn key_too_short_scene(s: &mut App) {
    show(s, Preview::AddKey);
    if let Some(form) = &mut s.panes.sign_ins.secrets.add {
        form.value = TextEdit::new("xxxxxxxxxx").secure();
        form.key_left();
    }
}

/// The Add form after the vault refused a service key as not a real key:
/// the vault's own reason is drawn under the form, with the field empty.
fn key_refused_scene(s: &mut App) {
    show(s, Preview::AddKey);
    let file: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/secret-key-unusable-v1/operator.placeholder_text.json"
    ))
    .expect("pinned refusal sample");
    let body = serde_json::to_vec(&file["reply"]).expect("recorded reply encodes");
    let failure = secrets::decode_put(&body).expect_err("recorded refusal is a refusal");
    let words = rules::put_refusal(Kind::AgentApiKey, &failure).into_owned();
    if let Some(form) = &mut s.panes.sign_ins.secrets.add {
        form.refused(words);
    }
}

/// The resting list with two websites' icons saved: the `github` key's and
/// the docs login's rows show them, and `atlas-api`, whose website has
/// none, keeps the generic key. The icons are invented drawings standing in
/// for what the websites would send; the picture reads no cache folder.
fn site_icons(s: &mut App) {
    show(s, Preview::Rest);
    let saved = [
        (
            "api.github.com",
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="#223"/><circle cx="16" cy="16" r="9" fill="none" stroke="#fff" stroke-width="3"/><circle cx="16" cy="16" r="3" fill="#fff"/></svg>"##,
        ),
        (
            "docs.example.com",
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="#e85"/><path d="M9 7h10l5 5v13H9z" fill="#fff"/><path d="M12 15h9M12 19h9M12 23h6" stroke="#e85" stroke-width="2"/></svg>"##,
        ),
    ];
    for (host, svg) in saved {
        let png = crate::source::site_icons::icon_png(
            alfonso_core::site_icons::body::Format::Svg,
            svg.as_bytes(),
        )
        .expect("the scene's icon draws");
        crate::source::site_icons::show_saved(s, host, png);
    }
}

/// The question before deleting `atlas-api`, saved with the same value on
/// `copies` of the person's computers, as the vault's statement for a
/// synced secret asks it.
fn synced_delete(s: &mut App, copies: u32) {
    let now = s.fleet_model().now;
    let items: Vec<Value> = (1..=copies)
        .map(|n| {
            json!({"item_id": n.to_string().repeat(32), "version": 1,
                "owner": format!("{n:032x}"), "created_at_ms": now})
        })
        .collect();
    show_rows(s, Preview::Delete, |rows| {
        for row in rows.iter_mut().filter(|row| row["name"] == "atlas-api") {
            row["sync"] = json!({ "items": items });
        }
    });
    let page = &mut s.panes.sign_ins.secrets;
    let entry = page
        .book
        .entry("atlas-api")
        .cloned()
        .expect("the scene lists atlas-api");
    let home = page
        .book
        .local()
        .expect("the scene's computer keeps the secrets");
    let statement = DeleteStatement::decode(&synced_statement(&entry), &entry, home)
        .expect("the scene's statement reads");
    page.question = Some(Question::Delete { entry, statement });
}

/// The vault's statement reply for deleting the synced secret `entry` on
/// all the person's computers: the recorded statement reply
/// (`desktop-secrets-v1`) carrying the tagged v2 statement
/// (`sync-change-sets-v1`'s `phone.json`), named for `entry` and the values
/// its row lists. The tagged statement's computer is the one the recorded
/// `home.confirm` answer names.
pub(super) fn synced_statement(entry: &Entry) -> Vec<u8> {
    let recorded: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/desktop-secrets-v1/delete.statement.json"
    ))
    .expect("recorded statement sample");
    let phone: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/sync-change-sets-v1/phone.json"
    ))
    .expect("tagged statement sample");
    let mut reply = recorded["reply"].clone();
    let mut statement = phone["v2_statement"].clone();
    statement["request_id"] = reply["result"]["request_id"].clone();
    statement["request_expires_at_ms"] = reply["result"]["expires_at_ms"].clone();
    statement["secret"] = json!({
        "name": entry.name, "kind": entry.kind.wire_name(), "incarnation": entry.incarnation,
    });
    statement["items"] = json!(
        entry
            .sync
            .as_ref()
            .and_then(Synced::set)
            .unwrap_or_default()
    );
    reply["result"]["statement_b64url"] =
        super::super::connect::samples::base64url(&serde_json::to_vec(&statement).unwrap()).into();
    serde_json::to_vec(&reply).unwrap()
}

/// The line the page shows after the vault refused deleting the secret
/// `name` with `code`, as the page words it.
pub(in crate::panes::sign_ins) fn refused_in_scene(s: &mut App, name: &str, code: &str) {
    let error = Failure::Refused {
        code: code.into(),
        remedy_member: None,
        key_unusable: None,
    };
    s.panes.sign_ins.secrets.notice =
        rules::delete_refused(name, &error, true).map(|(words, _)| words);
}

/// The page as the computer that keeps the secrets answered `list`, a
/// `secret.list` reply, with the secret `opened` open.
pub(super) fn show_listing(s: &mut App, preview: Preview, list: &Value, opened: Option<&str>) {
    s.windows.scene_mut().gate.look_only();
    if matches!(preview, Preview::Fleet | Preview::FleetNarrow) {
        // The recorded fleet grants use their own ids. Model entries under
        // those ids let the pictures show known holders beside unknown ones.
        s.model.source = alfonso_core::model::Source::Live;
        let base = s.model.agents.first().cloned().expect("a sample Fonso");
        for id in ["agent_build", "agent_head", "agent_lead", "agent_quick"] {
            if !s.model.agents.iter().any(|agent| agent.id == id) {
                let mut agent = base.clone();
                agent.id = id.into();
                agent.name = "A Fonso".into();
                s.model.agents.push(agent);
            }
        }
    }
    s.show_view_keyed(super::super::TITLE);
    *s.windows.scene_mut().rail_open = false;
    let home: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/secret-home-desktop-v1/home.confirm.json"
    ))
    .expect("recorded home sample");
    let mut page = Page {
        selected: true,
        preview: Some(preview),
        opened: opened.map(str::to_owned),
        ..Page::default()
    };
    page.book.set_home(secrets::decode_home(
        &serde_json::to_vec(&home["reply"]).unwrap(),
    ));
    page.book
        .set_list(secrets::decode_list(&serde_json::to_vec(list).unwrap()));
    *s.panes.sign_ins = super::super::State {
        secrets: page,
        ..Default::default()
    };
}

/// The resting page as the computer that keeps the secrets answered `list`,
/// a `secret.list` reply, with the secret `opened` open.
pub(in crate::panes::sign_ins) fn show_marked(s: &mut App, list: &Value, opened: &str) {
    show_listing(s, Preview::Rest, list, Some(opened));
}

/// The resting page, with the secret `name`'s computers disagreeing as
/// `conflict` (the vault's `sync_conflict`) says.
pub(in crate::panes::sign_ins) fn show_with_conflict(s: &mut App, name: &str, conflict: Value) {
    show_rows(s, Preview::Rest, |rows| {
        for row in rows.iter_mut().filter(|row| row["name"] == name) {
            row["sync_conflict"] = conflict.clone();
        }
    });
}

pub(super) fn show_rows(s: &mut App, preview: Preview, change: impl FnOnce(&mut Vec<Value>)) {
    s.windows.scene_mut().gate.look_only();
    s.show_view_keyed(super::super::TITLE);
    *s.windows.scene_mut().rail_open = false;
    let remote = preview == Preview::Elsewhere;
    let local = if remote {
        include_bytes!("../../../../fixtures/secret-home-desktop-v1/home.remote.named.json")
            .as_slice()
    } else {
        include_bytes!("../../../../fixtures/secret-home-desktop-v1/home.confirm.json").as_slice()
    };
    let mut page = Page {
        selected: true,
        preview: Some(preview),
        ..Page::default()
    };
    let home: Value = serde_json::from_slice(local).expect("recorded home sample");
    page.book.set_home(secrets::decode_home(
        &serde_json::to_vec(&home["reply"]).unwrap(),
    ));
    if !remote {
        let rows = if preview == Preview::Empty {
            Vec::new()
        } else {
            let mut rows = rows(s.fleet_model().now, preview == Preview::Long);
            change(&mut rows);
            // The holders are Fonsos of the sample fleet, so that each has
            // its name and its creature, as on the live page.
            let agents = &s.model.agents;
            let id = |name: &str| {
                let agent = agents.iter().find(|agent| agent.name == name);
                agent.expect("a sample Fonso").id.clone()
            };
            let holders = [("holder-1", id("Mae")), ("holder-2", id("Celia"))];
            for row in &mut rows {
                for grant in row["grants"].as_array_mut().expect("grant list") {
                    for (holder, agent) in &holders {
                        if grant["agent_id"] == *holder {
                            grant["agent_id"] = json!(agent);
                        }
                    }
                }
            }
            rows
        };
        page.book.set_list(secrets::decode_list(
            &serde_json::to_vec(&json!({"secrets": rows})).unwrap(),
        ));
    }
    page.opened = match preview {
        Preview::Opened => Some("github".into()),
        Preview::Long => Some(long_label("github")),
        Preview::Delete => Some("atlas-api".into()),
        _ => None,
    };
    let edit = |words| TextEdit::new(words);
    if matches!(
        preview,
        Preview::AddKey | Preview::AddLogin | Preview::AddSudo
    ) {
        let mut form = Form::default();
        // The dots in the picture stand for invented characters only.
        form.value = TextEdit::new(if preview == Preview::AddKey {
            "xxxxxxxxxxxxxxxxxxxxxxxx"
        } else {
            "xxxxxxxxxxxx"
        })
        .secure();
        match preview {
            Preview::AddKey => {
                form.name = edit("stripe");
                form.hosts[0].host = edit("api.example.com");
            }
            Preview::AddLogin => {
                form.kind = Kind::SiteLogin;
                form.name = edit("manual-login");
                form.site = edit("https://docs.example.com");
                form.user = edit("person@example.com");
            }
            Preview::AddSudo => {
                form.kind = Kind::LocalProgram;
                form.name = edit("maintenance-sudo");
            }
            _ => {}
        }
        if matches!(preview, Preview::AddLogin | Preview::AddSudo) {
            page.question = Some(Question::Store(form.put(false).expect("valid scene form")));
        }
        page.add = Some(form);
    }
    *s.panes.sign_ins = super::super::State {
        secrets: page,
        ..Default::default()
    };
}

fn long_label(word: &str) -> String {
    format!("{word}ExtremelyLongUnbrokenLabelToCheckThatEveryControlStillHasRoom")
}

fn rows(now: i64, long: bool) -> Vec<Value> {
    let name = |word: &str| if long { long_label(word) } else { word.into() };
    let flow = |id, version, suffix| {
        json!({
            "grant_id": format!("01HF7YAT00000000000000000{suffix}"), "flow": {"flow_id": name(id), "version":version,"install_id":"sample"},
            "duration":"version", "methods":["GET"],
        })
    };
    let agent = |id, kind, expiry, coverage, suffix| {
        json!({
            "grant_id": format!("01HF7YAT00000000000000000{suffix}"), "agent_id": id,
            "scope":{"kind":kind,"owner":"reserved:aft","ref":"sample"}, "coverage":coverage,
            "duration": if expiry == 0 { "permanent" } else { "hour" },
            "expires_at_ms": (expiry != 0).then_some(expiry),
            "last_use_ms": (expiry == 0).then_some(now - 300_000),
        })
    };
    let mut all = vec![
        json!({"name":name("atlas-api"),"kind":"agent_api_key","state":"active","host":name("api.example.com"),
            "path_prefix":"/v1/maps","location":"authorization_bearer","grants":[],"flow_grants":[flow("daily-maps",1,1)]}),
        json!({"name":name("github"),"kind":"agent_api_key","state":"active","host":name("api.github.com"),
            "location":"authorization_bearer","grants":[agent("holder-1","head",0,"agent_and_workers",2),agent("holder-2","worker",now + 2_400_000,"scope",3)],"flow_grants":[flow("nightly-ci",3,4)]}),
        json!({"name":name("docs-login"),"kind":"site_login","state":"active","origin":name("https://docs.example.com"),
            "grants":[agent("holder-2","worker",now + 2_400_000,"scope",5)],"flow_grants":[]}),
        json!({"name":name("ops-sudo"),"kind":"local_program","state":"active","targets":[{"user":name("root")}],"grants":[],"flow_grants":[]}),
        json!({"name":name("old-deploy"),"kind":"local_program","state":"corrupt","targets":[{"user":"root"}],"grants":[],"flow_grants":[]}),
    ];
    for (i, entry) in all.iter_mut().enumerate() {
        entry["incarnation"] = json!(format!("{i:032x}"));
    }
    all
}
