//! A plugin's connection bound to a new sign-in while the Catalog shows it,
//! replayed as Service Connections reports it: the overview names the
//! connection as needing a sign-in with no credential, a frame names the
//! digest of the bind (the connection working, through the new
//! credential), and right after it a second frame names the digest of the
//! discovered tools being stored. The side must say the connection works
//! and count the tools after the second frame, with nothing else asking.

use super::*;

/// The digest once the new sign-in is bound.
const BOUND: &str = "sha256:2222222222222222222222222222222222222222222222222222222222222222";
/// The digest once the server's discovered tools are stored.
const STORED: &str = "sha256:3333333333333333333333333333333333333333333333333333333333333333";
/// How many tools the server lists once they are stored.
const DISCOVERED: usize = 64;

/// The Connection section's words while the connection needs a sign-in
/// and names no credential, so no vault row names its service.
const NEEDS_SIGN_IN: &str = "Linear needs a sign-in. Until then, Fonsos can’t use it.";
const WORKING: &str = "Working";
const SIGNED_IN: &str = "Signed in as person@example.com.";

/// Linear's connection before the bind: it needs a sign-in and uses none.
fn unbound() -> Value {
    overview(|body| {
        for connection in body["connections"].as_array_mut().unwrap() {
            if connection["plugin"] == LINEAR {
                connection["state"] = json!("auth_required");
                connection["credential"] = Value::Null;
                connection["account"] = Value::Null;
            }
        }
    })
}

/// Linear's connection working through the vault's Linear sign-in, under
/// `digest`.
fn bound(digest: &str) -> Value {
    overview(|body| body["digest"] = json!(digest))
}

/// The tools the server lists once discovery stored them.
fn discovered() -> Value {
    let tools: Vec<Value> = (0..DISCOVERED)
        .map(|at| {
            tool(
                &format!("tool_{at}"),
                &format!("Tool {at}"),
                "active",
                Value::Null,
                "read",
                "server",
            )
        })
        .collect();
    json!({ "listing": "listed", "tools": tools })
}

/// A window on Linear before the bind, its server listing no tools yet.
fn before_the_bind() -> Runtime<App> {
    let (mut rt, _) = window(
        |plexus| {
            plexus.overview = unbound();
            plexus.tools = json!({ "tools": [] });
        },
        |_| {},
    );
    wait(&mut rt, "the connection needs a sign-in", |rt| {
        shows(rt, NEEDS_SIGN_IN) && shows(rt, NO_TOOLS)
    });
    assert!(!shows(&rt, CHECKING) && !shows(&rt, LISTED_NONE));
    rt
}

/// The tools are read only after the sign-in, so nothing is being checked
/// while the page asks for it.
#[test]
fn no_tools_are_said_to_be_checked_before_the_sign_in() {
    let (mut rt, _) = window(
        |plexus| {
            plexus.overview = unbound();
            plexus.tools = json!({ "listing": "pending", "tools": [] });
        },
        |_| {},
    );
    wait(&mut rt, "the tools were read", |rt| {
        shows(rt, NEEDS_SIGN_IN)
            && target(rt).is_some_and(|target| {
                let tools = &rt.state.data.connection_tools.shared;
                tools
                    .view(&target)
                    .is_some_and(|view| view.list().is_some())
            })
    });
    rt.frame(0.);
    assert!(!shows(&rt, CHECKING) && !shows(&rt, TITLE));
}

/// A completed empty listing changes only the digest. The plugin and the
/// connection are the same, and both tool arrays are empty.
#[test]
fn the_first_listing_finishes_even_when_the_server_has_no_tools() {
    let (mut rt, _) = window(
        |p| {
            p.overview = bound(BOUND);
            p.tools = json!({"listing":"pending", "tools":[]});
        },
        |_| {},
    );
    wait(&mut rt, "checking the signed-in server", |rt| {
        shows(rt, WORKING) && shows(rt, CHECKING)
    });
    assert!(!shows(&rt, LISTED_NONE) && !shows(&rt, NO_TOOLS));
    assert_eq!(number_beside_heading(&rt), None);
    plexus(|p| {
        p.overview = bound(STORED);
        p.tools = json!({"listing":"listed", "tools":[]});
    });
    update(&mut rt, |s| frame_for_test(s, STORED));
    wait(&mut rt, "the server finished and found none", |rt| {
        shows(rt, LISTED_NONE)
    });
    assert!(!shows(&rt, CHECKING) && !shows(&rt, NO_TOOLS));
    assert!(shows(&rt, WORKING));
}

#[test]
fn a_failed_first_listing_leaves_the_connection_reason_in_view() {
    let (mut rt, _) = window(
        |p| {
            p.overview = unbound();
            p.tools = json!({"listing":"failed", "tools":[]});
        },
        |_| {},
    );
    wait(&mut rt, "the failed list arrived", |rt| {
        let Some(target) = target(rt) else {
            return false;
        };
        rt.state
            .data
            .connection_tools
            .shared
            .view(&target)
            .and_then(|view| view.list())
            .is_some()
            && shows(rt, NEEDS_SIGN_IN)
    });
    assert!(!shows(&rt, CHECKING) && !shows(&rt, NO_TOOLS) && !shows(&rt, LISTED_NONE));
    assert!(number_beside_heading(&rt).is_none());
}

/// Whether the side says the connection works, as the new sign-in, and
/// counts every discovered tool, on the side and on the plugin's row.
fn working_with_every_tool(rt: &Runtime<App>) -> bool {
    let count = DISCOVERED.to_string();
    let row = format!("Connected \u{b7} {DISCOVERED} tools on this computer");
    shows(rt, WORKING)
        && shows(rt, SIGNED_IN)
        && !shows(rt, NEEDS_SIGN_IN)
        && !shows(rt, NO_TOOLS)
        && !shows(rt, CHECKING)
        && !shows(rt, LISTED_NONE)
        && number_beside_heading(rt).as_deref() == Some(count.as_str())
        && rt
            .elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.ends_with(&row)))
}

/// The second frame comes while the overview read the first frame asked
/// for is still out, and that read answers with what it saw at the bind.
#[test]
fn a_bind_then_its_tools_while_the_first_read_is_out_shows_working_and_every_tool() {
    let mut rt = before_the_bind();
    plexus(|plexus| {
        plexus.overview = bound(BOUND);
        plexus.hold = vec!["connections.overview"];
    });
    update(&mut rt, |s| frame_for_test(s, BOUND));
    plexus(|plexus| {
        plexus.overview = bound(STORED);
        plexus.tools = discovered();
        plexus.hold.clear();
    });
    update(&mut rt, |s| frame_for_test(s, STORED));
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.overview",
            wrapped(&bound(BOUND))
        ));
    });
    wait(
        &mut rt,
        "the bind and its tools show",
        working_with_every_tool,
    );
}

/// The second frame comes while the tool list read after the bind is
/// still out, and that list answers with what the server listed then.
#[test]
fn a_bind_then_its_tools_while_the_first_list_is_out_shows_working_and_every_tool() {
    let mut rt = before_the_bind();
    plexus(|plexus| {
        plexus.overview = bound(BOUND);
        plexus.hold = vec!["connections.tools"];
    });
    update(&mut rt, |s| frame_for_test(s, BOUND));
    wait(&mut rt, "the bind shows", |rt| shows(rt, WORKING));
    plexus(|plexus| {
        plexus.overview = bound(STORED);
        plexus.tools = discovered();
        plexus.hold.clear();
    });
    update(&mut rt, |s| frame_for_test(s, STORED));
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools",
            wrapped(&json!({ "listing":"pending", "tools": [] }))
        ));
    });
    wait(&mut rt, "the tools show", working_with_every_tool);
}

/// An overview read failed just before the bind, so the next waits out a
/// pause of half a minute or more. The frames say Service Connections
/// answers and the overview changed: the overview is read at once.
#[test]
fn a_bind_during_the_pause_after_a_failed_read_is_read_at_once() {
    let mut rt = before_the_bind();
    plexus(|plexus| plexus.hold = vec!["connections.overview"]);
    let digest = unbound()["digest"].as_str().unwrap().to_owned();
    update(&mut rt, move |s| frame_for_test(s, &digest));
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.overview",
            Err(refused())
        ));
    });
    let failed = overview_reads();
    plexus(|plexus| {
        plexus.overview = bound(BOUND);
        plexus.hold.clear();
    });
    update(&mut rt, |s| frame_for_test(s, BOUND));
    plexus(|plexus| {
        plexus.overview = bound(STORED);
        plexus.tools = discovered();
    });
    update(&mut rt, |s| frame_for_test(s, STORED));
    wait(
        &mut rt,
        "the bind and its tools show",
        working_with_every_tool,
    );
    assert_eq!(
        overview_reads(),
        failed + 2,
        "one read for each frame, none for the paused one"
    );
}

/// The watch ends just as the bind's frame comes, so the overview read the
/// frame asked for answers while the watch is down. The connection keeps
/// its credential, so only its health tells the server lists other tools
/// now: they are read and shown at once, and counted once the watch works
/// again.
#[test]
fn a_bind_read_while_the_watch_is_down_reads_the_tools_again() {
    let (mut rt, _) = window(
        |plexus| {
            plexus.overview = overview(|body| {
                for connection in body["connections"].as_array_mut().unwrap() {
                    if connection["plugin"] == LINEAR {
                        connection["state"] = json!("auth_required");
                    }
                }
            });
            plexus.tools = json!({ "tools": [] });
        },
        |_| {},
    );
    wait(&mut rt, "the connection needs a sign-in", |rt| {
        shows(rt, NEEDS_SIGN_IN) && shows(rt, NO_TOOLS)
    });
    plexus(|plexus| {
        plexus.overview = bound(STORED);
        plexus.tools = discovered();
    });
    update(&mut rt, |s| {
        frame_for_test(s, STORED);
        watch_ends_for_test(s, Ok(()));
    });
    wait(
        &mut rt,
        "the tools are read while the watch is down",
        |rt| {
            shows(rt, WORKING)
                && shows(rt, "Tool 0")
                && !shows(rt, NO_TOOLS)
                && !shows(rt, LISTED_NONE)
        },
    );
    assert!(
        number_beside_heading(&rt).is_none(),
        "nothing is counted while the watch is down"
    );
    update(&mut rt, |s| frame_for_test(s, STORED));
    wait(&mut rt, "the watch works again", working_with_every_tool);
}
