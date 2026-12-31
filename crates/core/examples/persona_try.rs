//! Makes, edits, copies and deletes private personas through this computer's
//! daemon with the requests the persona pages build, and checks that each
//! comes back as it was saved: for trying the pages' requests on a real
//! service before a person presses them.
//!
//! ```text
//! cargo run -p alfonso-core --example persona_try -- write
//! ```
//!
//! It writes. Every persona it makes is named `example-try-…`; it deletes
//! each version it made, also when a step fails, and refuses to start while
//! such a persona is there already. It touches no other persona.

use std::time::{SystemTime, UNIX_EPOCH};

use alfonso_core::panes::persona_editor::Start;
use alfonso_core::panes::persona_editor::lists::{Inputs, Kind, Lists};
use alfonso_core::panes::persona_editor::served::inputs;
use alfonso_core::wire::agent_configuration::{for_new_reply, read_for_new};
use alfonso_core::wire::persona_authoring::private::{
    Confirmed, Create, Delete, Edit, EditDraft, FlatDraft, Fork, ForkedFrom, Installed,
    InstalledSelection, KeptVersion, PackageKind, PersonaList, Receipt, RequestKey, Write,
    list_params, list_reply, read_original_params, read_original_reply, read_params, read_reply,
    write_reply,
};
use alfonso_core::wire::persona_authoring::{Base, Digest, ExactVersion, PackageName, Slug};
use alfonso_core::wire::projects::kinds::{installed, installed_reply};
use alfonso_core::wire::{Op, call, call_options, connect_daemon, request};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

const PREFIX: &str = "example-try-";
const BASE: &str = "@cortexkit/persona-base";
const SOURCE: &str = "@cortexkit/persona-swe-head";

type Step<T> = Result<T, String>;

fn main() {
    if std::env::args().nth(1).as_deref() != Some("write") {
        eprintln!("usage: persona_try write   (makes and deletes personas named {PREFIX}…)");
        std::process::exit(2);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a tokio runtime");
    if let Err(stopped) = runtime.block_on(run()) {
        println!("STOPPED: {stopped}");
        std::process::exit(1);
    }
    println!("ALL PASSED");
}

/// One call to the service that serves `op`, as the app makes it.
async fn send(consumer: &SubcConsumer, op: Op, params: &Value) -> Result<Vec<u8>, CallError> {
    let (target, identity, body) = request(op, params);
    call(consumer, target, identity, body, call_options()).await
}

fn check(holds: bool, what: &str) -> Step<()> {
    println!("{} {what}", if holds { "ok  " } else { "FAIL" });
    if holds { Ok(()) } else { Err(what.to_owned()) }
}

struct Try {
    consumer: SubcConsumer,
    selection: InstalledSelection,
    /// The versions made and not deleted yet.
    made: Vec<Digest>,
    keys: u32,
    started: u128,
}

impl Try {
    async fn call(&self, op: Op, params: &Value) -> Result<Vec<u8>, CallError> {
        send(&self.consumer, op, params).await
    }

    fn key(&mut self) -> RequestKey {
        self.keys += 1;
        RequestKey::new(&format!("{PREFIX}{}-{}", self.started, self.keys)).expect("a key")
    }

    async fn list(&self) -> Step<(PersonaList, Value)> {
        let reply = self.call(Op::CorePersonaList, &list_params()).await;
        let raw = reply
            .as_ref()
            .ok()
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .unwrap_or_default();
        let list = list_reply(reply.as_ref().map(Vec::as_slice))
            .map_err(|error| format!("persona.list: {error:?}"))?;
        Ok((list, raw))
    }

    async fn write(&mut self, write: Write) -> Step<Confirmed> {
        let reply = self.call(write.op(), &write.params()).await;
        write_reply(&write, reply.as_ref().map(Vec::as_slice))
            .map_err(|error| format!("{}: {error:?}", write.op().name()))
    }

    async fn save(&mut self, write: Write) -> Step<Receipt> {
        match self.write(write).await? {
            Confirmed::Saved(receipt) => {
                self.made.push(receipt.slot().digest.clone());
                Ok(receipt)
            }
            Confirmed::Deleted(_) => Err("a save answered as a deletion".into()),
        }
    }

    async fn read(&self, digest: &Digest) -> Step<KeptVersion> {
        let reply = self.call(Op::CorePersonaRead, &read_params(digest)).await;
        read_reply(digest, reply.as_ref().map(Vec::as_slice))
            .map_err(|error| format!("persona.read: {error:?}"))
    }

    /// What the pages offer a persona on `base`.
    async fn offered(&self, base: Option<&Base>) -> Step<Inputs> {
        let request = read_for_new(base);
        let reply = self.call(request.op(), request.params()).await;
        let inputs = inputs(&for_new_reply(reply)?);
        println!(
            "     offered: {} tools, {} skills, {} flows",
            inputs.offered.of(Kind::Tools).len(),
            inputs.offered.of(Kind::Skills).len(),
            inputs.offered.of(Kind::Flows).len()
        );
        Ok(inputs)
    }

    async fn clear(&mut self) -> Step<()> {
        let mut failed = Vec::new();
        for digest in std::mem::take(&mut self.made) {
            let key = self.key();
            let delete = Write::Delete(Delete::new(digest.clone(), key));
            if let Err(error) = self.write(delete).await {
                failed.push(format!("{}: {error}", digest.as_str()));
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(format!("not deleted: {}", failed.join("; ")))
        }
    }
}

/// Adds the first `count` entries the picker of `kind` offers `lists`.
fn add(lists: &mut Lists, kind: Kind, inputs: &Inputs, count: usize) -> usize {
    let ids: Vec<String> = lists
        .offered(kind, &inputs.offered)
        .iter()
        .take(count)
        .map(|served| served.id.clone())
        .collect();
    if !ids.is_empty() {
        lists.add(kind, &ids, &inputs.offered);
    }
    ids.len()
}

fn slug(name: &str) -> Slug {
    Slug::parse(&format!("{PREFIX}{name}")).expect("a slug")
}

/// `draft` with the lists the tabs hold.
fn with_lists(mut draft: EditDraft, lists: &Lists) -> EditDraft {
    draft.capabilities = lists.capabilities().expect("known lists").to_vec();
    draft.skills = lists.skills().expect("known lists").to_vec();
    draft.flows = lists.flows().expect("known lists").to_vec();
    draft
}

/// Whether `read` has exactly what `draft` saved.
fn same(read: &KeptVersion, draft: &EditDraft) -> bool {
    EditDraft::of(read.base()) == *draft
}

async fn run() -> Step<()> {
    let consumer = connect_daemon()
        .await
        .map_err(|error| format!("the daemon can’t be reached: {error}"))?;
    let asked = installed();
    let reply = send(&consumer, asked.op(), asked.params())
        .await
        .map_err(|error| format!("catalog.installed: {error}"))?;
    let installed = installed_reply(&reply)
        .map_err(|error| format!("catalog.installed: {error}"))?
        .into_iter()
        .filter_map(|row| {
            Some(Installed {
                name: PackageName::parse(&row.name)?,
                kind: match row.kind.as_str() {
                    "persona" => PackageKind::Persona,
                    "skill" => PackageKind::Skill,
                    "flow" => PackageKind::Flow,
                    _ => return None,
                },
                version: row.version,
            })
        })
        .collect();
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let mut it = Try {
        consumer,
        selection: InstalledSelection {
            revision: 1,
            installed,
        },
        made: Vec::new(),
        keys: 0,
        started,
    };
    let (before, raw_before) = it.list().await?;
    println!("     private personas before: {}", before.rows().len());
    check(
        !before
            .rows()
            .iter()
            .any(|row| row.slot().slug.as_str().starts_with(PREFIX)),
        "no persona of an earlier try is left",
    )?;
    let tried = steps(&mut it).await;
    let cleared = it.clear().await;
    check(cleared.is_ok(), "every version made was deleted")?;
    let (_, raw_after) = it.list().await?;
    check(
        raw_after == raw_before,
        "the list is as it was before the try",
    )?;
    tried
}

async fn steps(it: &mut Try) -> Step<()> {
    println!("New persona");
    let base = Base::Catalog(PackageName::parse(BASE).expect("a package"));
    let inputs = it.offered(Some(&base)).await?;
    let mut lists = Lists::new(&Start::New);
    let added = [Kind::Tools, Kind::Skills, Kind::Flows].map(|kind| {
        add(
            &mut lists,
            kind,
            &inputs,
            if kind == Kind::Tools { 1 } else { 2 },
        )
    });
    println!("     added: {added:?}");
    let first = FlatDraft {
        capabilities: lists.capabilities().expect("known lists").to_vec(),
        extends: Some(base.clone()),
        flows: lists.flows().expect("known lists").to_vec(),
        options: Vec::new(),
        prompt: "Keep the garden’s records in order.".into(),
        skills: lists.skills().expect("known lists").to_vec(),
        slug: slug("new"),
        summary: "Keeps the garden’s records.".into(),
        title: "Clio try".into(),
    };
    let key = it.key();
    let create = Create::new(first.clone(), Some(&it.selection), key)
        .map_err(|blocked| format!("the new persona builds no request: {blocked:?}"))?;
    let saved = it.save(Write::Create(create)).await?;
    check(saved.version() == 1, "the new persona is version 1")?;
    let kept = it.read(&saved.slot().digest).await?;
    let wanted = EditDraft {
        capabilities: first.capabilities,
        extends: first.extends,
        base_version: None,
        flows: first.flows,
        options: first.options,
        prompt: first.prompt,
        skills: first.skills,
        summary: first.summary,
        title: first.title,
    };
    check(same(&kept, &wanted), "it reads back as it was written")?;

    println!("Edit");
    let mut lists = Lists::new(&Start::Edit {
        slot: kept.base().slot(),
        title: "Clio try".into(),
    });
    check(lists.load(kept.base().body()), "the tabs take its lists")?;
    let more = [Kind::Skills, Kind::Flows].map(|kind| add(&mut lists, kind, &inputs, usize::MAX));
    println!("     added: {more:?}");
    if let Some(flow) = lists.ids(Kind::Flows).first().cloned() {
        lists.remove(Kind::Flows, &flow);
    }
    let mut draft = with_lists(EditDraft::of(kept.base()), &lists);
    draft.title = "Clio try, changed".into();
    draft.summary = "Keeps the garden’s records and its calendar.".into();
    draft.prompt.push_str("\n\nWrite dates in full.");
    let key = it.key();
    let edit = Edit::new(kept.base(), &draft, Some(&it.selection), key)
        .map_err(|blocked| format!("the edit builds no request: {blocked:?}"))?;
    let saved = it.save(Write::Edit(edit)).await?;
    check(saved.version() == 2, "the edit is version 2")?;
    let second = it.read(&saved.slot().digest).await?;
    check(same(&second, &draft), "it reads back as it was changed")?;

    println!("Fork of an installed persona, with changes");
    let name = PackageName::parse(SOURCE).expect("a package");
    let version = it
        .selection
        .pin(&name, PackageKind::Persona)
        .map_err(|blocked| format!("{SOURCE}: {blocked:?}"))?;
    let release = ForkedFrom {
        name: name.clone(),
        version: ExactVersion::parse(version.as_str()).expect("an exact version"),
    };
    let reply = it
        .call(Op::CorePersonaRead, &read_original_params(&name, &version))
        .await;
    let source = read_original_reply(&name, &version, reply.as_ref().map(Vec::as_slice))
        .map_err(|error| format!("persona.read of {SOURCE}: {error:?}"))?;
    let inputs = it.offered(source.body().extends.as_ref()).await?;
    let mut lists = Lists::new(&Start::ForkCatalog {
        release,
        title: source.title().into(),
    });
    check(lists.load(source.body()), "the tabs take its lists")?;
    let more = [Kind::Skills, Kind::Flows].map(|kind| add(&mut lists, kind, &inputs, 1));
    println!("     added: {more:?}");
    let mut draft = with_lists(EditDraft::of(&source), &lists);
    draft.title = "Clio try, copied".into();
    draft.summary = "A copy with one thing more.".into();
    let key = it.key();
    let fork = Fork::catalog(
        slug("copy"),
        name,
        version,
        &it.selection,
        Some(draft.title.clone()),
        key,
    )
    .and_then(|fork| fork.changed(&source, &draft, Some(&it.selection)))
    .map_err(|blocked| format!("the copy builds no request: {blocked:?}"))?;
    let saved = it.save(Write::Fork(fork)).await?;
    let copy = it.read(&saved.slot().digest).await?;
    check(same(&copy, &draft), "it reads back as it was changed")?;
    check(
        copy.base().body().unshown == source.body().unshown,
        "and keeps what the pages don’t show",
    )?;

    println!("Fork of a private persona, as it is");
    let key = it.key();
    let fork = Fork::private(
        slug("again"),
        second.base().slot().digest,
        Some("Clio try, again".into()),
        key,
    );
    let saved = it.save(Write::Fork(fork)).await?;
    let again = it.read(&saved.slot().digest).await?;
    let mut wanted = EditDraft::of(second.base());
    wanted.title = "Clio try, again".into();
    check(same(&again, &wanted), "it has everything its source has")?;

    let (list, _) = it.list().await?;
    let ours = list
        .rows()
        .iter()
        .filter(|row| row.slot().slug.as_str().starts_with(PREFIX))
        .count();
    println!("     listed while they were there: {ours}");
    check(ours > 0, "the list shows them")
}
