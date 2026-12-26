//! Made-up archive, program, reminder, search and control calls seen through their adapters.

use alfonso_core::{
    panes::{
        call_dialog::{self, CallId, Tab},
        call_view::{self, Body},
    },
    wire::{media, transcript::Message},
};
use serde_json::{Value, json};

use super::{Heading, Opened};
use crate::state::App;

pub(super) fn scene(s: &mut App, name: &str) -> Option<Opened> {
    let sample = sample(name)?;
    let message = sample.message("sample-call");
    let part = message.parts.into_iter().next().unwrap();
    let mut heading = Heading::of(&part);
    heading.mark.tokens = 218;
    let mut opened = Opened::new(
        None,
        CallId {
            message: "sample-call".into(),
            part: 0,
        },
        part,
        heading,
    );
    opened.agent = s.model.agents.first().map(|agent| agent.id.clone());
    opened.author = "FINCH".into();
    opened.reads.offline = true;
    opened.scene_step = Some((5, 16));
    opened.tab = Some(Tab::View);
    let raw = call_dialog::raw(&opened.id, &opened.part, None)?;
    let call = call_view::Call {
        part: &opened.part,
        author: Some(opened.author.as_str()),
        raw: &raw,
        record: None,
        detail: None,
        runs: super::runs(&opened.part),
        now: START + 60_000,
        zone: s.zone(),
        reading_whole: false,
        counted: false,
        page_reading: false,
        name_of: &|_| None,
    };
    let Body::Built(view) = call_view::choose(&call, || None) else {
        panic!("a scene must use its adapter");
    };
    assert!(view.head.is_some(), "{name} fell through to the plain view");
    opened.scene_view = Some(view);
    if name == "browser-picture-shown" {
        let digest = "a".repeat(64);
        super::picture_reply(
            s,
            &digest,
            Ok(media::Thumb {
                mime: "image/png".into(),
                width: 320,
                height: 240,
                bytes: crate::chat::scenes::map_png(320, 240, 2),
            }),
        );
        opened.chat = Some(("opencode2".into(), "sample-pictures".into()));
    }
    Some(opened)
}

const START: u64 = (17 * 60 + 18) * 60_000;

pub(in crate::dialog::call) struct Sample {
    tool: &'static str,
    input: Value,
    reply: Option<String>,
    status: &'static str,
    elapsed: u64,
    media: Value,
}

impl Sample {
    pub(in crate::dialog::call) fn message(&self, id: &str) -> Message {
        serde_json::from_value(json!({"messageId":id, "ordinal":7, "role":"assistant", "parts":[{
            "type":"tool", "tool":self.tool, "input":self.input, "content":self.reply,
            "status":self.status, "startedAtMs":START, "finishedAtMs":START + self.elapsed, "media":self.media,
        }]})).expect("a made-up call should have the transcript shape")
    }
}

pub(in crate::dialog::call) fn sample(name: &str) -> Option<Sample> {
    let (tool, input, reply) = match name {
        "mc-search" => ("ctx_search", json!({"query":"why does the last reading stay visible"}), Some(archive_search())),
        "mc-expand" => ("ctx_expand", json!({"start":1201,"end":1293}), Some(archive_expand())),
        "mc-memory" => ("ctx_memory", json!({"action":"write","category":"PROJECT_RULES","content":MEMORY}), Some("Saved memory [ID: 42182] in PROJECT_RULES.".into())),
        "mc-note" => ("ctx_note", json!({"action":"write","content":"Compare the chart with the station clock before the next export.","note_ids":[]}), Some("Saved session note #16. 3 active, oldest 2w.".into())),
        "note" => ("ctx_note", json!({"action":"write","content":NOTE_WORDS,"note_ids":[]}), Some("Saved session note #16. 3 active, oldest 2w.".into())),
        "mc-reduce" => ("ctx_reduce", json!({"drop":"1201-1210,1212-1222"}), Some("21 tags stamped.".into())),
        "program-return" => ("codemode", json!({"description":"Compare the three station readings","code":PROGRAM}), Some(PROGRAM_OUTPUT.into())),
        "program-long" => ("codemode", json!({"description":"Summarize the temperature report from the river stations","code":long_program()}), Some("3 stations reported readings.".into())),
        "flow-reminder" => ("flow", json!({"action":"instantiate","template":"remind-at","params":{"at":"2026-06-19T11:00:00Z","note":"Check whether the north station sent a reading; if it did, update the chart."},"expires_in":"3d"}), Some("Instance remind-at_1234abcdeeff5678 created from remind-at v8; expires 2026-06-20T17:35:20.000Z.".into())),
        "web-results" => ("web_search", json!({"query":"when to read a rain gauge","recency":"year"}), Some(WEB_OUTPUT.into())),
        "code-results" => ("code_search", json!({"query":"fn station_clock(","language":["Rust"]}), Some(CODE_OUTPUT.into())),
        "browser-page" => ("browser_use", json!({"action":"snapshot","url":"https://weather.example"}), Some((1..=36).map(|row| format!("Station observation {row}: no gaps\n")).collect())),
        "browser-picture" | "browser-picture-shown" => ("browser_use", json!({"action":"screenshot","url":"https://weather.example"}), None),
        "desktop-screen" => ("computer_use", json!({"action":"read_screen","description":"Read the screen","app":"Station viewer","scope":"Windows only"}), None),
        "desktop-refused" => ("computer_use", json!({"action":"click","app":"Station viewer"}), Some("Refused: the screen is locked".into())),
        "rest-long" => {
            let word = "StationReaderWithAnUnbrokenName".repeat(15);
            ("computer_use", json!({"action":"click","app":word,"description":word}), Some(format!("Refused: {word}")))
        }
        _ => return None,
    };
    let status = if matches!(name, "desktop-refused" | "rest-long") {
        "refused"
    } else {
        "completed"
    };
    let elapsed = match name {
        "desktop-screen" => 4_500,
        "desktop-refused" => 38,
        _ => 61,
    };
    let media = if matches!(name, "browser-picture" | "browser-picture-shown") {
        json!([{"type":"file","mime":"image/png","sha256":"a".repeat(64),"byteCount":641,"width":320,"height":240}])
    } else {
        json!([])
    };
    Some(Sample {
        tool,
        input,
        reply,
        status,
        elapsed,
        media,
    })
}

const MEMORY: &str = "The scripted station pictures use the made-up sample, whose clock only moves when a new reading is staged. Start the sample directly when working on the capture so the live window can stay open beside it.";

const NOTE_WORDS: &str = concat!(
    "The north station stopped reporting just before the afternoon handover. Use the reading from the station clock, not the timestamp on the file: the brief outage delayed the export, so those two times no longer agree. We kept the last complete observation on the chart and marked the missing interval once, next to the times it falls between. Make sure the mark is legible.\n\n",
    "In the morning, compare the new gauge against the manual reading in the old notebook at the west gate. If they differ, keep both numbers in the log and note which one was used for the chart. The replacement sensor is still in its box by the door. There is no need to fit it until the next report confirms that the fault is at the station.\n\n",
    "The next shift should be able to tell from the chart whether a station was quiet or the file was missing. Leave a space where the two readings do not meet. Use the same example when checking the printed report from the Friday handover, so the gap and the note beside it can be compared easily. Leave the last reading on the chart.",
);

fn archive_search() -> String {
    concat!(
        "Found 4 results for \"why does the last reading stay visible\":\n\n",
        "[1] [memory] score=0.8 id=42182 category=PROJECT_RULES match=fts\nThe station keeps its last good reading while it waits for a new one. The reader leaves a gap in the chart when the file contains an incomplete measurement. An example covers the west station at the end of the hour, when a report arrives after the next window has already opened.\n\n",
        "[2] [message] score=0.6 compartment_id=5 range=301-301 match=semantic title=Station report\nThe list now keeps its place when the next reading lands. The last complete sample stays visible until the station supplies a better one.\n\n",
        "[3] [git_commit] score=0.4 sha=bfe243d 6d ago match=semantic\nDo not replace a real reading with a placeholder. This keeps the last reading visible while the reader checks the next file.\n\n",
        "[4] [note] score=0.2 id=16 match=fts\nReview the picture at both window widths. Check how the last reading sits beside the note that says the next one is not yet available.",
    ).into()
}

fn archive_expand() -> String {
    let body = (1..=93)
        .map(|i| {
            format!(
                "**[{}]** A: {}",
                1200 + i,
                match i % 3 {
                    0 => "The last reading is only a fallback. A new one always replaces it.",
                    1 => "I checked the sample from the afternoon. The clock and the log agree.",
                    _ => "The sample window now holds both readings around the break in the file.",
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    format!("Messages 1201-1293 (93 messages, ~7000 tokens):\n\n{body}")
}

const PROGRAM: &str = "const readings = [];\nfor (const station of ['north', 'east', 'west']) {\n  const reading = await tools.read({path: `sample/${station}.txt`});\n  readings.push(reading);\n}\nreturn readings;";

fn long_program() -> String {
    let rows = (1..=24)
        .map(|hour| {
            format!(
                "  {{ hour: {hour}, north: {}, east: {}, west: {} }},\n",
                14 + hour % 6,
                16 + hour % 5,
                13 + hour % 4
            )
        })
        .collect::<String>();
    format!(
        "// Temperatures in degrees Celsius, by hour.\n\
         const readings = [\n{rows}];\n\n\
         const stations = ['north', 'east', 'west'];\n\
         const report = stations.map((station) => {{\n  \
           const temperatures = readings.map((reading) => reading[station]);\n  \
           return `${{station}}: ${{Math.min(...temperatures)}}–${{Math.max(...temperatures)}} °C`;\n\
         }});\n\n\
         return report.join('\\n');"
    )
}

const PROGRAM_OUTPUT: &str = "completed · 373 ms · 3 calls · person wait 0 ms\n\nReturn value:\n\nnorth: 16°C\neast: 18°C\nwest: 15°C\n\nTool | Outcome | Waited on person | Duration (ms)\n--- | --- | --- | ---\nread | ok | false | 101\nread | ok | false | 105\nread | ok | false | 112\n";
const WEB_OUTPUT: &str = "1. Read a rain gauge each morning — weather.example\nRead at the same time each morning, then reset the tube.\n\n2. Siting a gauge — observing.example\nKeep the rim level and away from overhangs.";
const CODE_OUTPUT: &str = "example/weather — src/station.rs\n17: fn station_clock() -> Clock {\n\nexample/observations — src/daily.rs\n82: fn station_clock() -> Option<Clock> {";
