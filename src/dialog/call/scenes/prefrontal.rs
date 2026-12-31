//! Made-up calls passed to the same adapter selector as the live dialog.

use alfonso_core::{
    model::ClosedAsk,
    panes::{
        call_dialog::{self, CallId},
        call_view::{self, Body},
    },
    wire::{tool_display::Record, transcript::Part},
};
use serde_json::{Value, json};

use super::{Heading, Opened};
use crate::state::App;

const ASK: &str = "ask_1234567890abcdef";
const WORK: &str = "wi_aabbccdd";
const WORK_TITLE: &str = "Review the station reader before the next export";
const RAIN: &str = "Close the lid on the coastal gauge.";
const BRIEF: &str = "The station reader needs to keep the last good observation while it waits for the next one.\n\n**Why**\n\nAn interrupted read can leave a whole gap in the chart. Show the gap once, beside the two times it lies between, so the reader can tell a quiet station from a missing file. Check the example with a late report and the example where no fresh reading comes at all.\n\nKeep the labels short enough to fit beside the time. Compare the narrow window with the wide one, and leave the existing export alone.";
const ANSWER: &str = "**1. Read the station clock first**\n\nThe time on each reading comes from the station. The file’s own date is only used to name the export.\n\n**2. Keep the last good reading**\n\nThe reader skips a damaged entry but does not blank the chart. It keeps the last good reading and marks the period where the file was incomplete.";

pub(super) fn scene(s: &mut App, name: &str) -> Option<Opened> {
    let agent = s.model.agents.first();
    let agent_id = agent.map(|agent| agent.id.clone());
    let from = agent.map_or("FINCH", |agent| agent.name.as_str());
    let to = s
        .model
        .agents
        .get(1)
        .map_or("WREN", |agent| agent.name.as_str());
    let author = if name == "prefrontal-long" {
        "WeatherObserver".repeat(16)
    } else {
        from.into()
    };
    let (part, record) = fixture(name, &author, to)?;
    let mut heading = Heading::of(&part);
    heading.mark.tokens = 218;
    let id = CallId {
        message: "sample-call".into(),
        part: 0,
    };
    let raw = call_dialog::raw(&id, &part, None).expect("a sample tool call");
    let Body::Built(view) = call_view::choose(
        &call_view::Call {
            part: &part,
            author: Some(&author),
            raw: &raw,
            record: record.as_ref(),
            detail: None,
            runs: super::runs(&part),
            now: (17 * 60 + 22) * 60_000,
            zone: s.zone(),
            reading_whole: false,
            counted: false,
            page_reading: false,
            name_of: &|id| s.agent(id).map(|agent| agent.name.clone()),
        },
        || None,
    ) else {
        panic!("{name}: no call view")
    };
    assert!(
        view.head.is_some(),
        "{name}: the sample fell through to the plain view"
    );
    if let Some(id) = &agent_id {
        seed_destination(s, id, view.action.as_ref());
    }
    let mut opened = Opened::new(None, id, part, heading);
    opened.author = author;
    opened.agent = agent_id;
    opened.reads.offline = true;
    opened.scene_step = Some((5, 16));
    opened.scene_view = Some(view);
    Some(opened)
}

fn seed_destination(s: &mut App, agent: &str, action: Option<&call_view::Action>) {
    match action.map(|action| &action.opens) {
        Some(call_view::Opens::Work(id)) if id == WORK => {
            let item = serde_json::from_value(json!({
                "id":WORK,"type":"Mason","title":WORK_TITLE,"state":"done","session":{"runner":"broca","harness":"broca","session":"station-reader-review"}
            })).expect("sample delegated work");
            s.model.work.entry(agent.into()).or_default().push(item);
        }
        Some(call_view::Opens::Ask(id)) if id == ASK => {
            s.model
                .closed_asks
                .entry(agent.into())
                .or_default()
                .push(ClosedAsk {
                    id: ASK.into(),
                    question: "Which gauge should we check first?".into(),
                    outcome: "answered".into(),
                    answer: Some("The coastal gauge".into()),
                    closed_at: 60_000,
                    ..ClosedAsk::default()
                });
        }
        _ => {}
    }
}

pub(in crate::dialog::call) fn fixture(
    name: &str,
    from: &str,
    to: &str,
) -> Option<(Part, Option<Record>)> {
    let mut record = None;
    let mut error = false;
    let (tool, input, text) = match name {
        "prefrontal-board-show" => ("board", json!({"verb":"show", "lane":"station"}), concat!(
            "[The station board] (ln_aabbccdd) Checks on the station readings.\n",
            "  ✓ Check the clocks — Compare the fixtures with the station\n",
            "  ✓ Read the settings\n",
            "  ▶ Draw the first chart — Start with the ten-minute sample\n",
            "  ⏸ Review the export — Waiting for a second reading\n",
            "  ⏸ Share a raw sample — It contains an account name\n",
            "  ▶ Write the summary").into()),
        "prefrontal-board-update" => {
            record = Some(kept(json!({"opsApplied":4,"opsRefused":0}), None));
            ("board", board_update(), "The board applied all four changes.".into())
        }
        "prefrontal-board-refused" => {
            error = true;
            ("board", json!({"verb":"update", "ops":[{"op":"lane","lane":{"title":"One more station"}}]}),
                "Error: no ops applied\nop 0 refused: All the lanes are in use.".into())
        }
        "prefrontal-work-run" => {
            record = Some(kept(json!({"workId":WORK,"state":"delivered","iq":40,"model":"sample/forecast:xhigh"}), None));
            ("work", json!({"action":"run","title":WORK_TITLE,"prompt":long_words(BRIEF, 9),"iq":40,"base":"sample"}),
                format!("Created work {WORK}: {WORK_TITLE}\nBackground task launched.\n\nAgent: mason\nModel: sample/forecast:xhigh\nStatus: running"))
        }
        "prefrontal-work-settle" => ("work", json!({"action":"settle","title":WORK_TITLE,"id":WORK,"score":"91","merged_ref":"123abcd","notes":"The export now uses the observation clock."}), format!(
            "acceptedRef: refs/alfonso/accepted/bg_aabbccdd\naffectedItemIds: {WORK}\nintegration: partially integrated at 123abcd\nnotes: The export now uses the observation clock.")),
        "prefrontal-work-list" => ("work", json!({"action":"list","waiting":true}), format!(
            "settle {WORK} (bg_aabbccdd) · age 13m · delivery: merged · ready to settle · delivered\n1 shown.")),
        "prefrontal-submit-result" => ("submit_result", result_report(true), "The result was recorded.".into()),
        "prefrontal-work-transcript" => {
            let body = format!("T: submit_result\ninput: {}\noutput: The result was recorded.", result_report(false));
            ("work", json!({"action":"show","id":WORK,"transcript_message":24}),
                format!("[24] assistant · characters 0-{0} of {0}\n{body}", body.chars().count()))
        }
        "prefrontal-sidekick" => ("sidekick", json!({"title":"What makes a station skip a reading?","tasks":[{"explore":long_words(BRIEF, 2)},{"map":"Show what happens after a station skips one reading."}]}),
            format!("## 1. explore\n\n{}", long_words(ANSWER, 12))),
        "prefrontal-ask-create" => {
            record = Some(kept(json!({"askId":ASK}), Some(json!({"state":"answered","option":0}))));
            ("ask", json!({"action":"create","question":"Which gauge should we check first?","options":["The coastal gauge","The hilltop gauge"],"why_it_matters":"Only one can be checked before the storm.","attachments":[{"path":"coast.png","title":"Coastal gauge"}],"urgency":"low"}),
                format!("{ASK} · this one blocks; do NOT act on this thread until they answer. Keep working other threads."))
        }
        "prefrontal-ask-form" => {
            record = Some(kept(json!({"askId":ASK}), Some(json!({"state":"answered","answered":2}))));
            ("ask", json!({"action":"create","title":"Plan the next gauge visit","questions":[
                {"id":"place","kind":"choice","title":"Which station?","options":[{"id":"coast","label":"The coastal gauge","detail":"Soonest to flood"},{"id":"hill","label":"The hilltop gauge"}],"recommended":"coast"},
                {"id":"time","kind":"choice","title":"When should we go?","options":[{"id":"dawn","label":"At sunrise"}]}]}),
                format!("{ASK} · this one blocks; do NOT act on this thread until they answer. Keep working other threads."))
        }
        "prefrontal-notify" => ("notify", json!({"action":"send","title":"Rain near the coast","severity":"attention","key":"gauge-lid","body":RAIN}), "Notice 27 sent as attention.".into()),
        "prefrontal-athena" => ("athena", json!({"title":"Ask the panel about the station gauges","prompt":"Which readings need another look?","evidence":["rain.md","wind.md"]}), "The panel is gathering evidence.".into()),
        "prefrontal-athena-view" => ("athena_view", json!({"id":"coastal-gauges"}), "The panel is comparing station records.".into()),
        "prefrontal-review" => ("review", json!({"path":"weather.md","id":"Second note","action":"reply","text":"Use the observation clock."}), "Marked the note done.".into()),
        "prefrontal-peer-send" => ("peer_send", json!({"agent":to,"urgency":"low","message":format!(
            "{from} → {to}: the first set of test readings is ready. The time column now uses the clock the station reports, and empty periods no longer show a zero.\n\nThe example with a station that reports on a fifteen-minute boundary is a useful one to check. It displays one reading on each side of the break, and the caption says where the readings stopped. I put the notes in `observations.md`.")}),
            "queued pmid=pm_1234567890abcdef".into()),
        "prefrontal-peer-inbox" => ("peer_inbox", json!({"action":"list","state":"read","limit":3}), concat!(
            "Inbox read\nPMID\tFROM\tURGENCY\tAGE\tSTATE\tMSG\n",
            "pm_1234567890abcdef\tWREN\tlow\t3m ago\tread\tSnow on the hill\n",
            "Authoritative for peer messages accepted after 2026-08-28; system notices, room invites, and wake digests are not listed here.").into()),
        "prefrontal-peer-list" => ("peer_list", json!({"query":"WREN"}), "you: name=FINCH agent_id=agent_aabbccdd\nNo registry agents in your workspace matching 'WREN'. Widen the search with peer_list(scope: \"all\").".into()),
        "prefrontal-inbox" => ("inbox", json!({"limit":3}), "Read the latest station notices.".into()),
        "prefrontal-room-post" => ("room", json!({"action":"post","room_id":"rm_weather","reply_to_seq":801,"text":
            "FINCH → WREN: I checked the observation examples, and the three files agree. The list uses the observed clock for a reading, not the time when the file was imported.\n\nThe summary takes a different approach when a whole window is missing: it describes the gap once, so the table does not repeat it on every line. I will add the last examples when the station has sent its next report.\n\nFor the next comparison, try two periods for the same station:\n\n- A ten-minute window with observations at both ends.\n- An hour with an interrupted read and one late observation.\n- A window that ends before the station clock reports the hour.\n\nThe test files and the notes use only made-up readings, so either example can be shared."}), room_receipt()),
        "prefrontal-room-wait" => ("room_wait", json!({"room_id":"rm_weather","ack_through":801,"budget_ms":200}), "room rm_weather · #weather-notes · channel · active\nyou: FINCH · role=chair\nserved_seq: 802\ntranscript:\n[802] WREN: Rain in five minutes.".into()),
        "prefrontal-knowhow-search" => ("knowhow", json!({"query":"how do I clean a rain gauge"}), "Use the station maintenance guide for the gauge and its filter.".into()),
        "prefrontal-knowhow-skill" => ("knowhow", json!({"id":"station-maintenance"}), long_words(ANSWER, 6)),
        "prefrontal-long" => {
            error = true;
            let long = "WeatherStationIdentifier".repeat(14);
            ("ask", json!({"action":"create","title":long,"question":format!("Which {long} should record the observations?"),"options":[long,"The northern station"],"why_it_matters":long,"attachments":[{"path":long,"title":long}]}),
                format!("The gauge refused the request because {long} is not a station it knows."))
        }
        _ => return additional_fixture(name),
    };
    Some((make_part(tool, input, Some(&text), error), record))
}

fn result_report(with_commit: bool) -> Value {
    let mut report = json!({
        "status":"completed", "confidence":95, "commit_sha":"", "changed_files":[],
        "notes":["1. High — The chart keeps the last good reading in `observations.md`.",
                 "The missing hour is marked without inventing a measurement."],
        "least_confident":[], "mutation_evidence":[],
        "verified":["The interrupted-read example passed."]
    });
    if with_commit {
        report["commit_sha"] = json!("83241ade576967a69c3d6c3eaa2383614adeb764");
        report["changed_files"] = json!([format!(
            "observations/archive/{}.md",
            "CoastalStationObservations".repeat(5)
        )]);
        report["least_confident"] =
            json!(["**Archive export:** Only one coastal station was checked."]);
        report["mutation_evidence"] =
            json!([{"control":"Drop the last reading", "outcome":"reddened"}]);
    }
    report
}

fn additional_fixture(name: &str) -> Option<(Part, Option<Record>)> {
    let (tool, input, text) = if let Some(verb) = name.strip_prefix("prefrontal-work-") {
        let (extra, text) = match verb {
            "prompt" => (
                json!({"prompt":"Compare the two coastal gauges."}),
                "Prompt delivery accepted.".into(),
            ),
            "show" => (
                json!({"delivery":"full","transcript":0}),
                format!(
                    "{WORK} · {WORK_TITLE} · open for 14m\nfile fence: none (any path in the checkout)\nThe gauge prints observations at quarter past."
                ),
            ),
            "wait" => (
                json!({}),
                "The station review has not delivered yet.".into(),
            ),
            "cancel" => (json!({}), "Stopped the station review.".into()),
            "pause" => (json!({}), "Paused the station review.".into()),
            "resume" => (json!({}), "Resumed the station review.".into()),
            "reject" => (
                json!({"score":"24","notes":"The review included readings from the wrong gauge."}),
                "Returned the review without merging.".into(),
            ),
            "discard" => (
                json!({"notes":"The gauge has been replaced."}),
                "Discarded the coastal review.".into(),
            ),
            _ => return None,
        };
        (
            "work",
            with_fields(json!({"action":verb,"id":WORK}), extra),
            text,
        )
    } else if let Some(verb) = name.strip_prefix("prefrontal-ask-") {
        let (extra, text) = match verb {
            "append" => (
                json!({"text":"The road to the hilltop closes at dusk."}),
                format!("{ASK} · clarification appended (2 thread entries)."),
            ),
            "update" => (
                json!({"question":"Which gauge should we check before nightfall?","options":["Coast", "Hill"]}),
                format!("{ASK} · updated in place (revision 2); same id"),
            ),
            "dismiss" => (
                json!({"resolution":"A second gauge answered."}),
                format!("{ASK} · dismissed · no longer waiting on the user."),
            ),
            "read" => (
                json!({}),
                format!("{ASK} · open\nQuestion: Which gauge should we check first?"),
            ),
            "list" => (
                json!({"state":"open"}),
                "The question about which gauge to check is still open.".into(),
            ),
            _ => return None,
        };
        let mut input = json!({"action":verb});
        if verb != "list" {
            input["id"] = json!(ASK);
        }
        ("ask", with_fields(input, extra), text)
    } else if let Some(verb) = name.strip_prefix("prefrontal-room-") {
        let (extra, text) = match verb {
            "create" => (json!({"title":"Weather notes"}), "Created Weather notes."),
            "invite" => (
                json!({"room_id":"rm_weather","agent":"WREN"}),
                "WREN was invited.",
            ),
            "join" => (json!({"room_id":"rm_weather"}), "Joined Weather notes."),
            "leave" => (json!({"room_id":"rm_weather"}), "Left Weather notes."),
            "mute" => (json!({"room_id":"rm_weather"}), "Muted Weather notes."),
            "list" => (json!({}), "Weather notes; Station exports."),
            _ => return None,
        };
        (
            "room",
            with_fields(json!({"action":verb}), extra),
            text.into(),
        )
    } else {
        match name {
            "prefrontal-peer-inbox-read" => ("peer_inbox", json!({"action":"read","pmid":"pm_1234567890abcdef"}),
                "pmid=pm_1234567890abcdef from=WREN · external session_id=ses_weather urgency=medium sent=4m ago state=already-read\n\nSnow on the hill.".into()),
            "prefrontal-sidekick-pending" => return Some((make_part("sidekick", json!({"title":"Check for snow","tasks":[{"explore":"Where did the hilltop gauge record snow?"}]}), None, false), None)),
            _ => return None,
        }
    };
    Some((make_part(tool, input, Some(&text), false), None))
}

fn with_fields(mut input: Value, extra: Value) -> Value {
    input
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    input
}

fn make_part(tool: &str, input: Value, result: Option<&str>, error: bool) -> Part {
    let start = (17 * 60 + 18) * 60_000u64;
    serde_json::from_value(json!({
        "type":"tool", "tool":tool, "arguments":input, "content":result, "isError":error,
        "status": if result.is_some() { "completed" } else { "running" },
        "startedAtMs":start, "finishedAtMs":result.map(|_| start + 61),
    }))
    .expect("a sample call part")
}

fn board_update() -> Value {
    json!({"verb":"update", "ops":[
        {"op":"status","status":"All station samples are ready for a second look before tomorrow morning."},
        {"op":"item","item":"Release","lane":"ln_aabbccdd","state":"done","follow_up":"The station summary now compares observed times with exported times."},
        {"op":"item","item":"Review the late station readings","lane":"ln_aabbccdd","state":"blocked","follow_up":"Review the late station readings alongside the original files to confirm which timestamps belong to the missing intervals on the chart."},
        {"op":"lane","lane":{"title":"The station review is now listed with work that is ready to be checked.","status":"Ready"}}
    ]})
}

fn room_receipt() -> String {
    concat!(
        "room rm_weather · #weather-notes · channel · active\n",
        "you: FINCH · role=chair · rsvp=accepted · ack_cursor=801 · signal_watermark=801\n",
        "posted seq 802\nack next: room_wait(room_id=\"rm_weather\", ack_through=802)\n",
        "ack folded through: 802 when that wait runs\nmechanics: see room tool help"
    )
    .into()
}

fn kept(record: Value, completion: Option<Value>) -> Record {
    Record {
        record: Some(record),
        completion,
        detail: false,
    }
}

fn long_words(start: &str, cycles: usize) -> String {
    let mut text = start.to_owned();
    for i in 0..cycles {
        text.push_str(&format!("\n\n**Example {}**\n\n{}", i + 1, match i % 3 {
            0 => "For the station in the field, compare the time on each observation with the time in the export. The sample file covers one hour, but two observations arrived after the expected interval. The chart shows the actual times and leaves the missing interval open, even when the next report is accepted.",
            1 => "The station near the coast sends a reading every quarter hour. Record the clock before reading the next row, then open the output in the narrow window. Check that the last valid reading remains visible, and that the sample notes explain why a row was skipped without hiding the rest of the file.",
            _ => "Review the two exported files and the final chart. The report should describe the late reading, the missing interval and the timestamp it used. The high and low readings should match the sample, and the text should not display a missing measurement as zero.",
        }));
    }
    text
}
