//! Offline examples of code and shell calls.

use alfonso_core::{
    panes::{
        call_dialog::page::Tree,
        call_view::{Head, Icon, Part, View},
    },
    wire::tool_display::{self, Template},
};
use serde_json::{Value, json};

use super::{Opened, built};
use crate::dialog::call::parts::file::Face;

pub(in crate::dialog::call) const PICTURE_OUTPUT: &str =
    "Read image attachment (image/png, 640×160).";

pub(in crate::dialog::call) fn picture_page(path: &str) -> Tree {
    let reply: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/phone-reader-aft-read-side-v1/04-template-read-page-1.json"
    ))
    .unwrap();
    let template: Template = serde_json::from_value(reply["result"]["template"].clone()).unwrap();
    tool_display::evaluate(
        &template,
        json!({"path":path}),
        json!({"record":{
            "readKind":"picture", "outcome":"success", "widthPx":640, "heightPx":160
        }, "output":PICTURE_OUTPUT}),
        Vec::new(),
        0,
        "UTC",
    )
    .expect("the recorded read template draws the picture result as text")
}

pub(super) fn scene(name: &str) -> Option<Opened> {
    if name != "aft-numbered-sparse" {
        // The same read, after the reader pressed something on its card.
        let (read, face) = match name {
            "aft-read-markdown-source" => ("aft-read-markdown", Some(Face::on_source())),
            "aft-read-markdown-whole" => ("aft-read-markdown", Some(Face::unfolded())),
            name => (name, None),
        };
        let call = sample(read)?;
        let mut opened = built::make(
            call.tool,
            call.tool,
            call.input,
            call.answer.as_deref(),
            call.status,
        );
        opened.file_faces.extend(face.map(|face| (vec![0], face)));
        return Some(opened);
    }
    let mut opened = built::make(
        "example",
        "station.rs",
        serde_json::json!({}),
        None,
        "completed",
    );
    opened.scene_view = Some(View {
        head: Some(Head {
            icon: Icon::File,
            title: "station.rs".into(),
            beside: Some("src".into()),
            outcome: None,
        }),
        parts: vec![Part::LinesAt {
            path: "src/station.rs".into(),
            label: "Outline · 3 symbols".into(),
            rows: vec![
                (4, "struct Station".into()),
                (32, "impl Station".into()),
                (120_008, "fn record(&mut self, reading: Observation)".into()),
            ],
            more: None,
        }],
        action: None,
    });
    Some(opened)
}

const TASK: &str = "bash-0123456789abcdef";
const REMINDER: &str = "A completion reminder will be delivered automatically; don't poll.";
const STATION: &str = "src/observations/station.rs";
const RAIN_REPORT: &str = "src/observations/overnight_rainfall_for_regional_weather_stations.py";
const RECORD: &str = "src/observations/station.rs:42-44 [method record]\n\n41: \n42: fn record(&mut self, reading: Observation) {\n43:     self.readings.push(reading);\n44: }\n45: ";
const AVERAGE: &str = "src/observations/station.rs:83-85 [method average]\n\n83: fn average(&self) -> Wind {\n84:     Wind::mean(&self.readings)\n85: }";
const LATEST: &str = "src/observations/station.rs:101-103 [method latest]\n\n101: fn latest(&self) -> Option<&Observation> {\n102:     self.readings.last()\n103: }";
const OVERNIGHT: &str = "overnight_rainfall_by_regional_weather_station";

pub(in crate::dialog::call) struct Sample {
    pub tool: &'static str,
    pub input: Value,
    pub answer: Option<String>,
    pub status: &'static str,
}

impl Sample {
    fn done(tool: &'static str, input: Value, answer: impl Into<String>) -> Self {
        Self {
            tool,
            input,
            answer: Some(answer.into()),
            status: "completed",
        }
    }
}

pub(in crate::dialog::call) fn sample(name: &str) -> Option<Sample> {
    let sample = match name {
        "aft-bash-status" => Sample::done(
            "bash_status",
            json!({"taskId":TASK}),
            format!(
                "Task {TASK}: running · remote job 01234567-0123-0123-0123-012345678901 · queued on the runner (9 s, position 2)\n{REMINDER}"
            ),
        ),
        "aft-bash-watch" => Sample::done(
            "bash_watch",
            json!({"taskId":TASK,"timeoutMs":30000}),
            format!(
                "Task {TASK}: completed (exit 0) 40s\nWaited 7200ms (limit 30000ms); task exited (completed, exit 0).\nWeather archive is ready."
            ),
        ),
        "aft-bash-waiting" => Sample::done(
            "bash_watch",
            json!({"taskId":TASK,"timeoutMs":30000,"pattern":"Weather archive is ready"}),
            format!(
                "Task {TASK}: running\nWaited 30000ms (limit 30000ms); timeout reached without match. The command is still running; this is not a failure. Watch again, do other work, or end your turn: the completion reminder wakes you.\nAFT kills this task at 2026-12-01 17:22:00.000Z, when it has run 90s (the `timeout` you passed); about 1 minute remain."
            ),
        ),
        "aft-bash-kill" => Sample::done(
            "bash_kill",
            json!({"taskId":TASK}),
            format!("Task {TASK}: killed"),
        ),
        "aft-bash-write" => Sample::done(
            "bash_write",
            json!({"taskId":TASK,"input":["rain gauge",{"key":"enter"}]}),
            "Rain gauge selected.",
        ),
        "aft-read" => read(),
        "aft-read-python" => extra_read(
            "observations.py",
            "# Summarize the latest reading.\ndef describe(count: int) -> str:\n    if count == 0:\n        return \"No observations\"\n    return f\"{count} observations\"",
        ),
        "aft-read-json" => extra_read(
            "observations.json",
            "{\n  \"station\": \"Eastern Ridge\",\n  \"observations\": [12, 17, 22],\n  \"active\": true,\n  \"last_error\": null\n}",
        ),
        "aft-read-unknown" => extra_read(
            "observations.unregistered-format",
            "fn describe(count: usize) -> &'static str {\n    // This file has no known language.\n    if count == 0 { \"Empty\" } else { \"Ready\" }\n}",
        ),
        "aft-read-markdown" => numbered_read(
            json!({"path":"~/sample/docs/station-handbook.md"}),
            1,
            &handbook(),
            Some(LONG_FILE),
        ),
        "aft-read-markdown-range" => handbook_lines(57, 81),
        // These lines begin with the end of a code block.
        "aft-read-markdown-in-code" => handbook_lines(41, 59),
        "aft-read-long-code" => numbered_read(
            json!({"path":"~/sample/src/observations/feed.rs"}),
            1,
            LONG_CODE,
            Some(LONG_FILE),
        ),
        "aft-read-folder" => Sample::done(
            "read",
            json!({"path":"~/sample/src/"}),
            "archive/\nobservations/\nstation.rs\nweather.rs",
        ),
        "aft-read-picture" => Sample::done(
            "read",
            json!({"path":"~/sample/captures/station.bmp"}),
            "An image of 600x540.",
        ),
        "aft-read-refused" => Sample {
            status: "error",
            ..Sample::done(
                "read",
                json!({"path":"~/sample/src/observations/station.rs"}),
                "The station’s file could not be opened.",
            )
        },
        "aft-read-running" => Sample {
            tool: "read",
            input: json!({"path":"~/sample/src/observations/station.rs"}),
            status: "running",
            answer: None,
        },
        "aft-grep" => grep(),
        "aft-grep-languages" => Sample::done(
            "grep",
            json!({"pattern":"return","path":"~/sample"}),
            "src/station.rs\n8:     return observations.len();\n15:     let note = \"return if no readings\";\n27:     // Do not return until the readings arrive.\n\nobservations.py\n11:     return \"No observations\"\n\nFound 4 matches across 2 files",
        ),
        "aft-search" => Sample::done(
            "aft_search",
            json!({"pattern":"wind","path":"~/sample/src","topK":1}),
            "src/station.rs\n14: let wind = readings.wind();\n\n3 files match (7 matching lines); one result per file, definitions first.\n[interpreted_as: regex]\ntrigram: ready\nsemantic: ready\n\nshown 1 of 3 results (cap) · narrow: offset, topK, path, includeTests",
        ),
        "aft-ast-search" => Sample::done(
            "ast_grep_search",
            json!({"pattern":"struct $NAME { $$$ }","lang":"rust","paths":["src/"]}),
            "src/station.rs:14: struct Station { id: String }",
        ),
        "aft-glob" => Sample::done(
            "glob",
            json!({"path":"~/sample/src","pattern":"**/*_tests.rs"}),
            "3 files matching **/*_tests.rs\n\nsrc/forecast/daily_tests.rs\nsrc/stations/wind_tests.rs\nsrc/stations/rain_tests.rs",
        ),
        "aft-outline" => Sample::done(
            "aft_outline",
            json!({"target":"src/observations/station.rs"}),
            "station.rs\n  struct Station 10:18\n  impl Station 21:202\n    .fn record(&mut self, reading: Observation) 42:48\n    .fn average(&self) -> Wind 83:120",
        ),
        "aft-zoom" => Sample::done(
            "aft_zoom",
            json!({"batch":[{"target":"src/observations/station.rs","symbols":"record"}]}),
            "src/observations/station.rs:42-46 [function record]\n\n41: \n42: fn record(&mut self, reading: Observation) {\n43:     if reading.is_valid() {\n44:         self.readings.push(reading);\n45:     }\n46: }\n47: ",
        ),
        "aft-zoom-two-files" => Sample::done(
            "aft_zoom",
            json!({"batch":[{"target":STATION,"symbols":["record","average"]},{"target":RAIN_REPORT,"symbols":OVERNIGHT}],"contextLines":1}),
            format!(
                "{RECORD}\n\n{AVERAGE}\n\n{RAIN_REPORT}:21-23 [function {OVERNIGHT}]\n\n21: def {OVERNIGHT}(readings):\n22:     # Only use readings taken after dusk.\n23:     return sum(r.rainfall for r in readings if r.after_dusk)"
            ),
        ),
        "aft-zoom-one-file" => Sample::done(
            "aft_zoom",
            json!({"batch":[{"target":STATION,"symbols":["record","average","latest"]}]}),
            format!("{RECORD}\n\n{AVERAGE}\n\n{LATEST}"),
        ),
        "aft-zoom-incomplete" => Sample::done(
            "aft_zoom",
            json!({"batch":[{"target":STATION,"symbols":["record","median_rainfall_for_pre_dawn_observations","latest"]}]}),
            format!(
                "Incomplete zoom results: one or more symbols failed.\n\n{RECORD}\n\nSymbol \"median_rainfall_for_pre_dawn_observations\" not found in {STATION}\n\n{LATEST}"
            ),
        ),
        "aft-zoom-calls" => Sample::done(
            "aft_zoom",
            json!({"batch":[{"target":STATION,"symbols":["record","average"]}],"callgraph":true}),
            format!(
                "{RECORD}\n\n──── calls_out\n  push (line 43)\n\n──── called_by (this file)\n  update (line 29)\n\n{AVERAGE}\n\n──── calls_out\n  Wind::mean (line 84)"
            ),
        ),
        "aft-callgraph" => Sample::done(
            "aft_callgraph",
            json!({"op":"callers","path":"src/observations/station.rs","symbol":"record","depth":1}),
            "record  src/observations/station.rs:42\n└─ double_check  src/observations/feed.rs:81",
        ),
        "aft-inspect" => Sample::done(
            "aft_inspect",
            json!({"scope":"src/observations","sections":["diagnostics","todos"]}),
            "FRESH · 3 files\nDiagnostics: 0 errors, 2 warnings\nTo-dos: 1",
        ),
        "aft-conflicts" => Sample::done(
            "aft_conflicts",
            json!({"path":"~/sample"}),
            "1 file, 1 conflict\nChecked repo root: /home/ada/weather\n\n── src/station.rs [1 conflict] ──\n  42: <<<<<<< HEAD\n  43: readings.rain()\n  44: =======\n  45: readings.wind()\n  46: >>>>>>> report",
        ),
        "aft-import" => Sample::done(
            "aft_import",
            json!({"op":"add","path":"src/station.rs","module":"observations","names":["Wind"]}),
            "Added the Wind import.",
        ),
        "aft-safety" => Sample::done(
            "aft_safety",
            json!({"op":"checkpoint","name":"daily-readings","files":["src/station.rs"]}),
            "Daily readings checkpoint saved.",
        ),
        "aft-delete" => Sample::done(
            "aft_delete",
            json!({"files":["archive/duplicates.csv"],"recursive":false}),
            "Deleted archive/duplicates.csv",
        ),
        "aft-move" => Sample::done(
            "aft_move",
            json!({"path":"src/daily.rs","destination":"src/weather/daily.rs"}),
            "Moved src/daily.rs to src/weather/daily.rs.",
        ),
        "aft-long" => long(),
        _ => return None,
    };
    Some(sample)
}

fn read() -> Sample {
    let Part::Lines {
        path, first, lines, ..
    } = built::file_lines(false)
    else {
        unreachable!()
    };
    let end = first + lines.len() as u64 - 1;
    let answer = lines
        .iter()
        .enumerate()
        .map(|(i, line)| format!("{}: {line}", first + i as u64))
        .collect::<Vec<_>>()
        .join("\n");
    Sample::done(
        "read",
        json!({"path":path,"startLine":first,"endLine":end}),
        answer,
    )
}

fn extra_read(path: &str, source: &str) -> Sample {
    numbered_read(json!({"path":path}), 1, source, None)
}

/// A read as the tool answers it: a number before every line, and what it
/// says of a long file below them.
fn numbered_read(input: Value, first: usize, source: &str, footer: Option<&str>) -> Sample {
    let mut answer = source
        .lines()
        .enumerate()
        .map(|(i, line)| format!("{}: {line}", first + i))
        .collect::<Vec<_>>()
        .join("\n");
    if let Some(footer) = footer {
        answer.push_str("\n\n");
        answer.push_str(footer);
    }
    Sample::done("read", input, answer)
}

fn handbook_lines(first: usize, last: usize) -> Sample {
    let handbook = handbook();
    let lines: Vec<_> = handbook
        .lines()
        .skip(first - 1)
        .take(last + 1 - first)
        .collect();
    let input =
        json!({"path":"~/sample/docs/station-handbook.md","startLine":first,"endLine":last});
    numbered_read(input, first, &lines.join("\n"), None)
}

const LONG_FILE: &str = "(File is large; use startLine/endLine or offset/limit to read a section.)";

const HANDBOOK: &str = "# Station handbook

How the **weather stations** report, and what to do when one falls silent.
The words used here are in [the glossary](glossary.md).

## The stations

| Station | Height | Reports every |
| --- | ---: | --- |
| Eastern Ridge | 1,240 m | 10 minutes |
| North Harbour | 4 m | hour |

- Read the clock first.
- Keep the last good reading.
  - Mark the gap after it.

## Read one station

Ask for the newest reading, and check its time before you use it:

```sh
station read --name north-harbour --last 1
```

A reading has three parts:

1. The time, by the station’s own clock.
2. The values, with `null` where a gauge gave none.
3. The state of the battery.
";

/// The handbook with a page on each month, so that it is a long file.
fn handbook() -> String {
    let months = ["January", "February", "March", "April", "May", "June"];
    let pages = months.iter().map(|month| {
        format!(
            "\n## {month}\n\nThe readings of {month}, as they were checked at its end.\n\n\
             | Station | Rain | Gaps |\n| --- | ---: | ---: |\n\
             | Eastern Ridge | 41 mm | 2 |\n| North Harbour | 63 mm | 0 |\n\n\
             ```rust\nlet rain = readings.month(\"{month}\").rain();\n```\n"
        )
    });
    std::iter::once(HANDBOOK.to_owned()).chain(pages).collect()
}

const LONG_CODE: &str = "use crate::{clock::Clock, station::Station};

/// The readings of every station, in the order in which they came.
pub struct Feed {
    stations: Vec<Station>,
    clock: Clock,
    seen: u64,
}

impl Feed {
    /// Takes one reading and says whether it was new.
    pub fn take(&mut self, name: &str, reading: Reading) -> bool {
        let Some(station) = self.stations.iter_mut().find(|it| it.name == name) else {
            return false;
        };
        // A late reading is kept, but it doesn’t move the clock back.
        self.clock.at_least(reading.time);
        self.seen += 1;
        station.record(reading)
    }

    pub fn silent(&self, minutes: u64) -> impl Iterator<Item = &Station> {
        let limit = self.clock.now() - minutes * 60;
        self.stations.iter().filter(move |it| it.last < limit)
    }
}";

fn grep() -> Sample {
    let Part::Matches(files) = built::search_hits(false) else {
        unreachable!()
    };
    let answer = files
        .iter()
        .map(|file| {
            std::iter::once(file.path.clone())
                .chain(
                    file.lines
                        .iter()
                        .map(|line| format!("{}: {}", line.number, line.text)),
                )
                .collect::<Vec<_>>()
                .join("\n")
        })
        .chain(["Found 20 matches across 4 files".into()])
        .collect::<Vec<_>>()
        .join("\n\n");
    Sample::done(
        "grep",
        json!({"pattern":"observation_limit","include":"*.rs","path":"~/sample/src"}),
        answer,
    )
}

fn long() -> Sample {
    let long = "UninterruptedWeatherObservation".repeat(12);
    Sample {
        status: "error",
        ..Sample::done(
            "read",
            json!({"description":format!("Read {long}"),"path":format!("~/sample/{long}/{long}.rs")}),
            format!("The file could not be opened: {long}"),
        )
    }
}
