//! Reads Subconscious's settings as the Settings place does, through the same
//! decoders, and prints what each page would show: every module's row, each
//! project's row where Subconscious serves them, and for each module
//! Subconscious manages, how many settings its page holds and which features
//! the setup wizard offers. For checking the place against a
//! live daemon without its window:
//!
//! ```text
//! cargo run --example settings_probe
//! ```
//!
//! It only reads: the daemon's description, the first full list on
//! `config.watch`, and each managed module's schema and approved values.

use alfonso_core::wire::connect_daemon;
use alfonso_core::wire::settings::{Field, WatchEvent, schema_of, show_of, watch_of};

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a tokio runtime");
    runtime.block_on(probe());
}

async fn probe() {
    // The app's own connection: settings answer only an owner-user
    // connection, which a plain discovery client isn't.
    let consumer = connect_daemon().await.expect("connect to the daemon");
    let described = consumer.server_describe().await.expect("server.describe");
    let served = described
        .capabilities
        .iter()
        .any(|capability| capability == "config.settings/v1");
    println!("serves config.settings/v1: {served}");
    let projects = described
        .capabilities
        .iter()
        .any(|capability| capability == "config.settings.projects/v1");
    println!("serves config.settings.projects/v1: {projects}");
    // As the app's driver does: projects' rows only where they are served.
    let mut watch = if projects {
        consumer.config_watch_projects(None).await
    } else {
        consumer.config_watch(None).await
    }
    .expect("config.watch");
    let event = watch
        .next()
        .await
        .expect("the watch's first event")
        .expect("the watch ended before its first event");
    let modules = match watch_of(event) {
        Ok(Some(WatchEvent::Resync(modules))) => modules,
        Ok(other) => panic!("the first event isn't a full list: {other:?}"),
        Err(error) => panic!("the first event doesn't decode: {error}"),
    };
    println!(
        "{} modules, settings protected: {}",
        modules.modules.len(),
        modules.stamped
    );
    for row in &modules.modules {
        println!(
            "  {} gated={} status={:?}{}{}",
            row.module_id,
            row.gated,
            row.status,
            row.status_reason
                .as_deref()
                .map(|why| format!(" ({why})"))
                .unwrap_or_default(),
            row.file_error
                .as_ref()
                .map(|error| format!(" file error: {error:?}"))
                .unwrap_or_default(),
        );
    }
    println!("{} project rows", modules.projects.len());
    for row in &modules.projects {
        println!(
            "  {} project={} workspace={} status={:?}{}",
            row.module_id,
            row.project_id.as_deref().unwrap_or("-"),
            row.workspace_id.as_deref().unwrap_or("-"),
            row.status,
            row.file_error
                .as_ref()
                .map(|error| format!(" file error: {error:?}"))
                .unwrap_or_default(),
        );
    }
    for row in modules.modules.iter().filter(|row| row.gated) {
        let id = row.module_id.clone();
        let schema = match consumer.config_schema(id.clone()).await {
            Ok(reply) => schema_of(reply).map_err(|error| format!("unreadable: {error}")),
            Err(error) => Err(format!("refused: {error}")),
        };
        let show = match consumer.config_show(id.clone(), None, None).await {
            Ok(reply) => show_of(reply).map_err(|error| format!("unreadable: {error}")),
            Err(error) => Err(format!("refused: {error}")),
        };
        match (&schema, &show) {
            (Ok(schema), Ok(show)) => {
                let mut settings = 0;
                let mut features = Vec::new();
                count(&schema.fields, &mut settings, &mut features);
                println!(
                    "{id}: {settings} settings, generation {}, {} values with a source; features: {}",
                    show.base_generation,
                    show.sources.len(),
                    if features.is_empty() {
                        "none".to_string()
                    } else {
                        features.join(", ")
                    }
                );
            }
            _ => println!(
                "{id}: schema {}, values {}",
                schema.as_ref().map_or_else(Clone::clone, |_| "ok".into()),
                show.as_ref().map_or_else(Clone::clone, |_| "ok".into()),
            ),
        }
    }
}

/// Counts the settings a page draws, and names each section the wizard
/// offers as a feature.
fn count(fields: &[Field], settings: &mut usize, features: &mut Vec<String>) {
    for field in fields {
        if field.setup.is_some() {
            features.push(field.title.clone().unwrap_or(field.pointer.clone()));
        }
        if field.children.is_empty() {
            *settings += 1;
        } else {
            count(&field.children, settings, features);
        }
    }
}
