//! Sends one operation to a module on this computer's daemon, as the app
//! would, and prints the raw reply. For finding out what a module answers a
//! plain local app before wiring a pane to it:
//!
//! ```text
//! cargo run --example op_probe -- prefrontal agent.fleet_residence '{}'
//! ```
//!
//! A module's internal service is named after a slash, as
//! `magic-context/mc-app-read`.
//!
//! The daemon treats it as a plain local process, as it does the app, so a
//! refusal here is a refusal the app would get. Use it for reads only.

use std::time::Duration;

use subc_client_rs::{CallOptions, ConsumerOptions, SubcConsumer, SubscribeOptions};
use subc_protocol::{BindIdentity, RouteTarget};

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a tokio runtime");
    runtime.block_on(probe());
}

async fn probe() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `--app` connects as the app does, on its own connection, so a module
    // that shows the app more than a plain local program answers as it would
    // the app.
    let as_app = args.first().is_some_and(|arg| arg == "--app");
    if as_app {
        args.remove(0);
    }
    // `--watch <seconds>` subscribes instead, printing each notice on its own
    // line after the UTC time it arrived, until the seconds pass.
    let watch_for = match args.first().map(String::as_str) {
        Some("--watch") if args.len() > 1 => {
            let seconds: u64 = args[1].parse().expect("--watch takes seconds");
            args.drain(..2);
            Some(Duration::from_secs(seconds))
        }
        _ => None,
    };
    let [module, op, params] = args.as_slice() else {
        eprintln!("usage: op_probe [--app] [--watch <seconds>] <module-id> <op> <json-params>");
        std::process::exit(2);
    };
    let params: serde_json::Value = serde_json::from_str(params).expect("params are JSON");
    let consumer = if as_app {
        alfonso_core::wire::connect_daemon().await
    } else {
        SubcConsumer::connect_default(ConsumerOptions::default()).await
    }
    .expect("connect to the daemon");
    // `tool:<module>` names a module's tool provider, which takes a tool
    // call, `{name, arguments}`, rather than `{method, params}`.
    let tool = module.strip_prefix("tool:");
    let target = match (tool, module.split_once('/')) {
        (Some(module_id), _) => RouteTarget::ToolProvider {
            module_id: module_id.into(),
        },
        (None, Some((module_id, service_id))) => RouteTarget::InternalService {
            module_id: module_id.into(),
            service_id: service_id.into(),
        },
        (None, None) => RouteTarget::ManagementSurface {
            module_id: module.clone(),
        },
    };
    let identity = BindIdentity::new(
        "alfonso-desktop-probe",
        format!("alfonso-desktop-probe-{}", std::process::id()),
    );
    let body = if tool.is_some() {
        serde_json::json!({ "name": op, "arguments": params })
    } else {
        serde_json::json!({ "method": op, "params": params })
    };
    let body = serde_json::to_vec(&body).expect("encode");
    if let Some(watch_for) = watch_for {
        let mut watch = consumer
            .subscribe(target, identity, body, SubscribeOptions::default())
            .await
            .expect("subscribe");
        let until = tokio::time::Instant::now() + watch_for;
        while let Ok(Some(notice)) = tokio::time::timeout_at(until, watch.events().recv()).await {
            let at = chrono::Utc::now().format("%H:%M:%S%.3fZ");
            println!("{at} {}", String::from_utf8_lossy(&notice));
        }
        return;
    }
    let options = CallOptions {
        timeout: Duration::from_secs(20),
        ..Default::default()
    };
    match consumer.call(target, identity, body, options).await {
        Ok(reply) => println!("{}", String::from_utf8_lossy(&reply)),
        Err(error) => {
            eprintln!("refused or failed: {error}");
            std::process::exit(1);
        }
    }
}
