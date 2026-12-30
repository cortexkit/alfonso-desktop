//! Made-up calls covering the shapes the call reader can arrange and paint.

use alfonso_core::{
    panes::{
        call_dialog::{self, CallId, Tab},
        call_view::{self, *},
    },
    unified_diff,
    wire::{media, tool_display::Record, transcript::Message},
};
use serde_json::{Value, json};

use super::{Heading, Opened};
use crate::state::App;

const TASK: &str = "bash-0123456789abcdef";
const NOW: u64 = (17 * 60 + 22) * 60_000;

pub(super) fn scene(s: &mut App, name: &str) -> Option<Opened> {
    let mut opened = match name {
        "command" | "command-failed" | "command-background" | "command-running" => {
            command(name, s.zone())
        }
        "read" => staged(
            head(
                Icon::File,
                "station.rs",
                Some("~/sample/src/observations"),
                "127 lines",
            ),
            vec![file_lines(false)],
        ),
        "read-picture" => staged(
            head(
                Icon::Image,
                "station.bmp",
                Some("~/sample/captures"),
                "600 × 540",
            ),
            vec![Part::Picture(sample_picture("station.bmp"))],
        ),
        "read-picture-reading" => referenced_picture_scene(s, 640, 160, None),
        "read-picture-wide" => referenced_picture_scene(
            s,
            640,
            160,
            Some(Ok(media::Thumb {
                mime: "image/png".into(),
                width: 640,
                height: 160,
                bytes: crate::chat::scenes::map_png(640, 160, 0),
            })),
        ),
        "read-picture-tall" => referenced_picture_scene(
            s,
            320,
            900,
            Some(Ok(media::Thumb {
                mime: "image/png".into(),
                width: 320,
                height: 900,
                bytes: crate::chat::scenes::map_png(320, 900, 1),
            })),
        ),
        "read-picture-refused" => referenced_picture_scene(
            s,
            640,
            160,
            Some(Err(media::Failed::Refused(media::Refused::UnknownMedia))),
        ),
        "search" => {
            let mut parts = vec![
                caption("Searched for", &[], Some("observation_limit")),
                Part::Facts(vec![
                    fact(None, None, "observation_limit"),
                    fact(Some(Icon::Folder), None, "~/sample/src"),
                    fact(Some(Icon::File), None, "Only *.rs"),
                ]),
                caption("Found", &["20 matches across 4 files"], None),
            ];
            parts.push(search_hits(false));
            staged(
                head(
                    Icon::Search,
                    "observation_limit",
                    Some("in src"),
                    "20 in 4 files",
                ),
                parts,
            )
        }
        "message" => message(s),
        "post" => staged(
            head(Icon::Room, "Weather notes", Some("post #802"), "Posted"),
            vec![
                Part::Parties {
                    from: "FINCH".into(),
                    to: vec!["#weather-notes".into()],
                    note: Some("answers #801".into()),
                },
                words(
                    "FINCH → WREN: I checked the observation examples, and the three files agree. The list uses the observed clock for a reading, not the time when the file was imported.\n\nThe summary takes a different approach when a whole window is missing: it describes the gap once, so the table does not repeat it on every line. I will add the last examples when the station has sent its next report.\n\nFor the next comparison, try two periods for the same station:\n\n- A ten-minute window with observations at both ends.\n- An hour with an interrupted read and one late observation.\n- A window that ends before the station clock reports the hour.\n\nThe test files and the notes use only made-up readings, so either example can be shared.",
                ),
            ],
        ),
        "worker" => {
            let brief = long_words(BRIEF, 9);
            let mut opened = staged(
                head(
                    Icon::Work,
                    "Review the station reader before the next export",
                    None,
                    "Started",
                ),
                vec![
                    Part::Facts(vec![
                        fact(Some(Icon::Work), None, "A worker, in its own checkout"),
                        fact(Some(Icon::Timer), None, "40 min"),
                        fact(Some(Icon::Folder), None, "Starts from sample"),
                    ]),
                    state(
                        StateKind::Ended(CompletionMark::Package),
                        "Delivered after 33 minutes. The changes wait to be reviewed.",
                        None,
                    ),
                    caption(
                        "Brief",
                        &[&format!("{} lines", brief.lines().count())],
                        Some(&brief),
                    ),
                    words(&brief),
                ],
            );
            seed_work(s);
            opened.scene_view.as_mut().unwrap().action =
                Action::from_ref("Open the work", "work", SAMPLE_WORK);
            opened
        }
        "worker-sidekick" => {
            let brief = long_words(BRIEF, 2);
            let answer = long_words(ANSWER, 12);
            staged(
                head(
                    Icon::Work,
                    "What makes a station skip a reading?",
                    None,
                    "Started",
                ),
                vec![
                    Part::Facts(vec![
                        fact(Some(Icon::Work), None, "A sidekick, which only reads"),
                        fact(None, None, "2 tasks"),
                    ]),
                    state(
                        StateKind::Accepted(CompletionMark::Check),
                        "Answered after 41 seconds.",
                        None,
                    ),
                    caption("Asked", &[], Some(&brief)),
                    words(&brief),
                    caption("Answer", &[], Some(&answer)),
                    words(&answer),
                ],
            )
        }
        "board" => staged(
            head(Icon::Rows, "The station board", None, "6 items"),
            vec![
                caption("Items", &[], None),
                Part::Rows(vec![
                    entry(
                        "Check the clocks",
                        Some("Compare the fixtures with the station"),
                        Some((Tone::Success, "Done")),
                    ),
                    entry("Read the settings", None, Some((Tone::Success, "Done"))),
                    entry(
                        "Draw the first chart",
                        Some("Start with the ten-minute sample"),
                        Some((Tone::Muted, "Active")),
                    ),
                    entry(
                        "Review the export",
                        Some("Waiting for a second reading"),
                        Some((Tone::Danger, "Blocked")),
                    ),
                    entry(
                        "Share a raw sample",
                        Some("It contains an account name"),
                        Some((Tone::Danger, "Refused")),
                    ),
                    entry("Write the summary", None, Some((Tone::Muted, "Active"))),
                ]),
            ],
        ),
        "archive-search" => staged(
            head(
                Icon::Archive,
                "why does the last reading stay visible",
                Some("the archive"),
                "8 results",
            ),
            vec![
                caption(
                    "Searched for",
                    &[],
                    Some("why does the last reading stay visible"),
                ),
                Part::Facts(vec![
                    fact(None, None, "why does the last reading stay visible"),
                    fact(
                        Some(Icon::Archive),
                        None,
                        "Memories, messages, commits and notes",
                    ),
                ]),
                caption("Found", &["8 results, the best 4 shown"], None),
                Part::SourceMatches(archive_sources()),
                hint("4 more results", HintStyle::Quiet),
            ],
        ),
        "archive-expand" => {
            let output = (1..=93).map(|i| format!("**[{}]** A: {}", 1200 + i, match i % 3 {
                0 => "The last reading is only a fallback. A new one always replaces it.",
                1 => "I checked the sample from the afternoon. The clock and the log agree.",
                _ => "The sample window now holds both readings around the break in the file.",
            })).collect::<Vec<_>>().join("\n\n");
            staged(
                head(
                    Icon::Archive,
                    "Opened earlier history",
                    Some("messages 1201 to 1293"),
                    "93 messages",
                ),
                vec![
                    Part::Facts(vec![
                        fact(Some(Icon::Timer), None, "24 Nov 2026"),
                        fact(Some(Icon::Message), None, "Messages 1201 to 1293"),
                    ]),
                    caption("What it got back", &["about 7,000 tokens"], Some(&output)),
                    words(&output),
                ],
            )
        }
        "archive-memory" => staged(
            head(
                Icon::Archive,
                "Saved a memory",
                Some("captures use the full sample"),
                "Memory saved",
            ),
            vec![
                Part::Facts(vec![
                    fact(Some(Icon::Folder), None, "Working notes"),
                    fact(Some(Icon::File), None, "This project"),
                ]),
                caption("The memory", &[], Some(MEMORY)),
                words(MEMORY),
            ],
        ),
        "control" | "control-refused" => control(name == "control-refused"),
        "inspect" | "board-update" => sample_table(name),
        "no-view" => make(
            "board",
            "Updated the board",
            json!({"verb":"update", "scope":"station", "brief":BRIEF}),
            Some("{\"updated\":true,\"items\":[\"weather notes\",\"station list\"]}"),
            "completed",
        ),
        "all-parts-long" => all_parts(),
        _ => return None,
    };
    opened.agent = s.model.agents.first().map(|agent| agent.id.clone());
    Some(opened)
}

const BRIEF: &str = "The station reader needs to keep the last good observation while it waits for the next one.\n\n**Why**\n\nAn interrupted read can leave a whole gap in the chart. Show the gap once, beside the two times it lies between, so the reader can tell a quiet station from a missing file. Check the example with a late report and the example where no fresh reading comes at all.\n\nKeep the labels short enough to fit beside the time. Compare the narrow window with the wide one, and leave the existing export alone.";
const ANSWER: &str = "**1. Read the station clock first**\n\nThe time on each reading comes from the station. The file's own date is only used to name the export.\n\n**2. Keep the last good reading**\n\nThe reader skips a damaged entry but does not blank the chart. It keeps the last good reading and marks the period where the file was incomplete.";
const MEMORY: &str = "The scripted station pictures use the made-up sample, whose clock only moves when a new reading is staged. Start the sample directly when working on the capture so the live window can stay open beside it.";

fn staged(head: Head, parts: Vec<Part>) -> Opened {
    let mut opened = make("example", &head.title, json!({}), None, "completed");
    opened.scene_view = Some(View {
        head: Some(head),
        action: None,
        parts,
    });
    opened
}

pub(in crate::dialog::call) fn make(
    tool: &str,
    title: &str,
    input: Value,
    result: Option<&str>,
    phase: &str,
) -> Opened {
    let start = (17 * 60 + 18) * 60_000;
    let message: Message = serde_json::from_value(
        json!({"messageId":"sample-call","role":"assistant","parts":[{
            "type":"tool", "tool":tool, "arguments":input, "content":result, "status":phase,
            "startedAtMs":start, "finishedAtMs":(phase != "running").then_some(start + 61),
        }]}),
    )
    .expect("sample call");
    let part = message.parts.into_iter().next().unwrap();
    let mut heading = Heading::of(&part);
    heading.title = title.into();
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
    opened.author = "FINCH".into();
    opened.reads.offline = true;
    opened.scene_step = Some((5, 16));
    opened.tab = Some(Tab::View);
    opened
}

fn head(icon: Icon, title: &str, beside: Option<&str>, outcome: &str) -> Head {
    Head {
        icon,
        title: title.into(),
        beside: beside.map(str::to_owned),
        outcome: Some(Outcome {
            label: outcome.to_owned().into(),
            tone: Tone::Muted,
            running: false,
        }),
    }
}

fn caption(label: &str, facts: &[&str], copy: Option<&str>) -> Part {
    Part::Caption {
        label: label.into(),
        facts: facts.iter().map(|text| (*text).into()).collect(),
        copies: copy.map(str::to_owned),
    }
}

fn fact(icon: Option<Icon>, label: Option<&str>, text: &str) -> Fact {
    Fact {
        icon,
        label: label.map(str::to_owned),
        text: text.into(),
        copies: None,
    }
}

fn words(text: &str) -> Part {
    Part::words(text)
}

fn state(kind: StateKind, words: &str, beside: Option<&str>) -> Part {
    Part::state(kind, words, beside.map(str::to_owned))
}

fn entry(label: &str, detail: Option<&str>, status: Option<(Tone, &str)>) -> Row {
    Row {
        label: label.into(),
        detail: detail.map(str::to_owned),
        state: status.map(|(tone, status)| (tone, status.into())),
    }
}

fn command(state: &str, zone: alfonso_core::clock::Zone) -> Opened {
    let background = matches!(state, "command-background" | "command-running");
    let launch = format!(
        "Background task started: {TASK}. A completion reminder will be delivered automatically; don't poll bash_status."
    );
    let ended = "Sample file accepted\nReading the recorded station clock\nExport: 52 observations\nChart: 3 series\nMissing periods: 1\nThe time labels agree\nStation check complete";
    let (title, command, result, phase) = match state {
        "command-failed" => (
            "Rebuild the forecast chart and check why the export is absent",
            "cd ~/sample/weather && ./scripts/forecast.sh --clean --period afternoon --station north && ./scripts/check-export.sh --source readings/weather-station-north.json --destination out/weekly-charts/north-station-forecast.html; ./scripts/review-source.sh --layout config/weather-north.toml --readings sample/readings/wednesday.json --template layouts/station/forecast-weekly.html --chart out/stations/north-pressure.svg; ./scripts/validate-bundle.sh --publish-dir out/weekly-charts/station-north/afternoon/ --expect forecast-weekly.html --expect stations/north-pressure.svg --report out/checks/afternoon-export.txt",
            format!("{}\n\n[exit code: 1]\n[task {TASK}]", ["reading station list", "checking station north", "the sample has 52 observations", "generating chart", "checking export", "reading out/weekly-charts/", "The chart directory exists.", "The expected export does not exist.", "No chart was written."].join("\n")),
            "error",
        ),
        "command-background" => (
            "Compare the three station exports with their source readings",
            "cd ~/sample/weather && ./scripts/compare-exports.sh --all-stations --complete",
            launch,
            "completed",
        ),
        "command-running" => (
            "Run the weather examples on the Linux build server and check the narrow report",
            "set -eo pipefail; ./scripts/prepare-fixtures.sh --sample skyfield --period afternoon; ./scripts/build-station-reader.sh --locked --include-weather --examples; ./scripts/run-examples.sh --forecast --observations --recent --compare-with fixtures/station-draft.json; ./scripts/draw-charts.sh --wide 1400x1000 --narrow 900x700 --output out/sample-weather; ./scripts/check-exports.sh --columns observed-at,pressure,temperature,station --config sample/settings/weather.toml; ./scripts/compare-weather-tables.sh --against fixtures/expected/north-station-afternoon.csv --range afternoon --check-every-row --check-station-clock --write-report out/reports/weather-station-comparison.md; ./scripts/check-empty-intervals.sh --sample fixtures/station-north-afternoon.json --limits config/observation-limits.toml --compare out/sample-weather/expected-gaps.json",
            launch,
            "running",
        ),
        _ => (
            "Read the station samples and compare their format with the forecast notes",
            "cd ~/sample/weather/observations && ls daily && wc -l daily/* && ./scripts/read-station.sh --station north --schema-version 2 --limit 194 --format observations/json && ./scripts/check-notes.sh notes/station-export.md --against config/north-station.toml --show-summary",
            format!("{}\n[task {TASK}]", (1..=194).map(|i| format!("{i:4} {}", match i {
                1..=6 => "looking for the daily station files",
                188..=194 => "the retained observation matches the station clock",
                12..=26 => "  \"temperature\": { \"recordedAt\": \"17:10\", \"units\": \"degrees Celsius\" },",
                _ => "observation recorded by the north station and accepted by the reader",
            })).collect::<Vec<_>>().join("\n")),
            "completed",
        ),
    };
    let mut input = json!({"description":title, "command":command, "background":background});
    if state == "command-running" {
        input["runon"] = json!("linux,8c");
        input["workdir"] = json!("/workspace/sample/weather");
        input["timeout"] = json!(3_000_000);
    } else if state == "command-background" {
        input["timeout"] = json!(5_400_000);
    }
    let mut opened = make("bash", title, input, Some(&result), phase);
    opened.heading.mark.stamped = matches!(state, "command-background" | "command-failed");
    let raw = call_dialog::raw(&opened.id, &opened.part, None).unwrap();
    let record = (state == "command-background").then(|| Record {
        record: None,
        completion: Some(
            json!({"exitCode":0,"outcome":"success","durationMs":1_080_000,"taskId":TASK}),
        ),
        detail: true,
    });
    let detail = record.as_ref().map(|_| json!({"output":ended}));
    let call = call_view::Call {
        part: &opened.part,
        author: None,
        raw: &raw,
        record: record.as_ref(),
        detail: detail.as_ref(),
        runs: super::runs(&opened.part),
        now: NOW,
        zone,
        reading_whole: false,
        counted: false,
        page_reading: false,
        name_of: &|_| None,
    };
    let Body::Built(view) = call_view::choose(&call, || None) else {
        panic!("a command scene must use the shell adapter");
    };
    opened.scene_view = Some(view);
    opened
}

pub(super) fn file_lines(long: bool) -> Part {
    let lines = [
        "  }",
        "}",
        "",
        "pub struct Station {",
        "    id: String,",
        "    records: Vec<Observation>,",
        "    last_good: Option<Observation>,",
        "    // Keep the last reading until a fresh one arrives.",
        "    active: bool,",
        "}",
        "",
        "impl Station {",
        "    fn update(&mut self, next: Observation) {",
        "        if next.is_valid() {",
        "            self.last_good = Some(next.clone());",
        "            self.records.push(next);",
        "        }",
        "    }",
        "}",
        "",
        "impl Observation {",
    ];
    Part::Lines {
        path: if long {
            format!("/workspace/{}/{}.rs", long_word(), long_word())
        } else {
            "~/sample/src/observations/station.rs".into()
        },
        first: 136,
        lines: lines
            .iter()
            .cycle()
            .take(if long { 4 } else { 127 })
            .map(|line| (*line).into())
            .collect(),
        some_of_file: true,
        more: long.then(|| format!("More lines from {}", long_word())),
    }
}

pub(super) fn search_hits(long: bool) -> Part {
    Part::Matches(
        [
            ("weather.rs", 7),
            ("observations.rs", 10),
            ("forecast.rs", 2),
            ("station.rs", 1),
        ]
        .into_iter()
        .take(if long { 1 } else { 4 })
        .map(|(name, count)| {
            let pattern = "observation_limit";
            FileMatches {
                path: if long {
                    format!("/workspace/{}/{}.rs", long_word(), long_word())
                } else {
                    format!("~/sample/src/{name}")
                },
                lines: (0..count)
                    .map(|i| {
                        let text = match i % 3 {
                            1 => format!("        let {pattern} = settings.{pattern};"),
                            2 => format!(
                                "        // Use {pattern} only after the station clock is known."
                            ),
                            _ => format!("    pub fn {pattern}(&self) -> usize {{"),
                        };
                        let spans = text
                            .match_indices(pattern)
                            .map(|(start, word)| start..start + word.len())
                            .collect();
                        MatchLine {
                            number: 15 + i,
                            text,
                            spans,
                        }
                    })
                    .collect(),
            }
        })
        .collect(),
    )
}

// The sample station.png is 5 KB. Its thumbnail is a separate image.
pub(super) const STATION_PNG: (&str, u64) = (
    "5e9f2a63a82f40d8b37be1d12688d8a1a4b7a39b94fbb67f31f3a4642ca70e18",
    4800,
);

fn referenced_picture_scene(
    s: &mut App,
    width: u32,
    height: u32,
    result: Option<Result<media::Thumb, media::Failed>>,
) -> Opened {
    let (digest, _) = STATION_PNG;
    if let Some(result) = result {
        super::picture_reply(s, digest, result);
    }
    let mut opened = staged(
        head(
            Icon::Image,
            "station.png",
            Some("~/sample/captures"),
            &format!("{width} × {height}"),
        ),
        vec![Part::Picture(StoredFile {
            name: "station.png".into(),
            detail: Some(format!("PNG · {width} × {height} · 5 KB")),
            bytes: None,
            sha256: Some(digest.into()),
            width: Some(width),
            height: Some(height),
        })],
    );
    // The made-up reference names a chat so its picture has the same opening
    // path as a real one; the scene itself remains offline and sends nothing.
    opened.chat = Some(("opencode2".into(), "sample-pictures".into()));
    opened
}

fn sample_picture(name: &str) -> StoredFile {
    // A made-up weather panel, not a capture of someone's window or files.
    let colour = |x: i32, y: i32| {
        let within_panel = (35..565).contains(&x) && (64..501).contains(&y);
        let within_chart = (85..525).contains(&x) && (220..431).contains(&y);
        let line = 300 + ((x as f32 / 47.).sin() * 24.) as i32 - x / 10;
        if within_chart && (y - line).unsigned_abs() <= 2 {
            [85, 116, 151]
        } else if within_chart && ((y - 220) % 42 == 0 || (x - 85) % 55 == 0) {
            [219, 224, 227]
        } else if within_panel
            && matches!(y, 95..=101 | 118..=121 | 142..=145 | 452..=454 | 471..=473)
            && x > 90
            && x < 408 - (y % 5) * 30
        {
            [156, 167, 172]
        } else if within_panel {
            [250, 250, 249]
        } else if y < 40 {
            [214, 223, 224]
        } else {
            [233, 237, 235]
        }
    };
    const WIDTH: i32 = 600;
    const HEIGHT: i32 = 540;
    const HEADER: u32 = 54;
    const DATA: u32 = 3 * WIDTH as u32 * HEIGHT as u32;
    let mut bytes = Vec::with_capacity((HEADER + DATA) as usize);
    bytes.extend(b"BM");
    for field in [HEADER + DATA, 0, HEADER, 40, WIDTH as u32, HEIGHT as u32] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.extend([1, 0, 24, 0]);
    for field in [0, DATA, 0, 0, 0, 0] {
        bytes.extend(field.to_le_bytes());
    }
    // Bitmap rows are stored bottom first in blue-green-red order. At this width each
    // row's bytes already align to a four-byte boundary.
    for y in (0..HEIGHT).rev() {
        for x in 0..WIDTH {
            let [r, g, b] = colour(x, y);
            bytes.extend([b, g, r]);
        }
    }
    StoredFile {
        name: name.into(),
        detail: Some("BMP · 600 × 540".into()),
        bytes: Some(bytes.into()),
        sha256: None,
        width: Some(WIDTH as u32),
        height: Some(HEIGHT as u32),
    }
}

fn control(refused: bool) -> Opened {
    let mut heading = if refused {
        head(
            Icon::Control,
            "Press a button",
            Some("Station viewer"),
            "Refused",
        )
    } else {
        head(
            Icon::Control,
            "Read the screen",
            Some("Station viewer"),
            "Done",
        )
    };
    if refused {
        heading.outcome.as_mut().unwrap().tone = Tone::Danger;
    }
    let mut rows = vec![
        field(
            "Did",
            if refused {
                "Press a button"
            } else {
                "Read what is on the screen"
            },
            None,
        ),
        field("In", "Station viewer", Some("example.station")),
    ];
    if !refused {
        rows.push(field("Kept to", "Windows only", None));
    }
    rows.push(if refused {
        field(
            "Ended",
            "Refused before anything was sent",
            Some("screen_locked"),
        )
    } else {
        field("Ended", "Done, after 4.5 s", None)
    });
    rows.push(field("Waited", "Not at all", None));
    staged(heading, vec![
        Part::Table { rows, refusal: refused.then(|| Refusal {
            title: "Refused: the screen is locked".into(),
            detail: Some("Nothing reached the app. Desktop control acts only while the screen is unlocked.".into()),
        }) },
        hint("The tool keeps what was done and how it ended, never what was on the screen. What the Fonso got back is under Raw.", HintStyle::Info),
    ])
}

fn long_word() -> String {
    "StationReaderWithAnUnbrokenName".repeat(8)
}

fn all_parts() -> Opened {
    let long = long_word();
    let diff = unified_diff::parse(
        "--- a/sample.rs\n+++ b/sample.rs\n@@ -1,2 +1,2 @@\n line one\n-line two\n+changed line two\n",
    );
    let changes = (0..2)
        .map(|i| Change {
            path: format!("/workspace/{long}/{long}{i}.rs"),
            hunks: diff.files[0]
                .hunks
                .iter()
                .cloned()
                .map(|hunk| PartHunk {
                    hunk,
                    numbered: true,
                    title: String::new(),
                    plain: Vec::new(),
                    marks: Default::default(),
                })
                .collect(),
        })
        .collect();
    let mut opened = staged(
        head(Icon::Rows, &format!("Read {long}"), Some(&long), "Done"),
        vec![
            caption(
                &format!("Command for {long}"),
                &["194 lines", "Exit 0"],
                Some(&long),
            ),
            Part::Output {
                text: (0..31).map(|i| format!("{i}  {long}\n")).collect(),
                fold: Fold::Preview { head: 2, tail: 1 },
                format: Format::Literal,
            },
            Part::Facts(vec![
                fact(Some(Icon::Folder), Some("Folder"), &long),
                fact(Some(Icon::Search), Some("Scope"), &long),
            ]),
            state(StateKind::Failed, &format!("Refused: {long}"), Some(&long)),
            hint(
                &format!("Only some of the text was kept: {long}"),
                HintStyle::Dashed,
            ),
            file_lines(true),
            search_hits(true),
            Part::Changes(changes),
            Part::Picture(sample_picture(&format!("{long}.bmp"))),
            words(&format!("This is the sample from {long}.")),
            Part::Parties {
                from: long.clone(),
                to: vec![long.clone()],
                note: Some(long.clone()),
            },
            Part::Rows(vec![entry(
                &long,
                Some(&long),
                Some((Tone::Danger, "Refused")),
            )]),
        ],
    );
    opened.author = long;
    opened
}

const SAMPLE_WORK: &str = "wi_aabbccdd";

fn seed_work(s: &mut App) {
    let Some(agent) = s.model.agents.first().map(|agent| agent.id.clone()) else {
        return;
    };
    let item = serde_json::from_value(json!({
        "id":SAMPLE_WORK,"type":"Mason","title":"Review the station reader before the next export",
        "state":"done","session":{"runner":"broca","harness":"broca","session":"station-reader-review"}
    }))
    .expect("the sample has a delegated work row");
    s.model.work.entry(agent).or_default().push(item);
}

fn message(s: &App) -> Opened {
    let from = s
        .model
        .agents
        .first()
        .map_or("FINCH", |agent| agent.name.as_str());
    let to = s
        .model
        .agents
        .get(1)
        .map_or("WREN", |agent| agent.name.as_str());
    let text = format!(
        "{from} → {to}: the first set of test readings is ready. The time column now uses the clock the station reports, and empty periods no longer show a zero.\n\nThe example with a station that reports on a fifteen-minute boundary is a useful one to check. It displays one reading on each side of the break, and the caption says where the readings stopped. I put the notes in `observations.md`."
    );
    let mut opened = staged(
        head(Icon::Message, &format!("To {to}"), None, "Sent"),
        vec![
            Part::Parties {
                from: from.into(),
                to: vec![to.into()],
                note: Some(format!("Low urgency: waits until {to} is free")),
            },
            words(&text),
        ],
    );
    opened.author = from.into();
    opened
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

fn field(name: &str, text: &str, code: Option<&str>) -> TableRow {
    TableRow {
        name: name.into(),
        text: text.into(),
        code: code.map(str::to_owned),
    }
}

fn hint(text: &str, style: HintStyle) -> Part {
    Part::Hint {
        text: text.into(),
        style,
    }
}

fn sample_table(name: &str) -> Opened {
    let (heading, rows) = if name == "inspect" {
        (
            head(Icon::Search, "Inspect the panes", None, "Done"),
            vec![
                field("Checked", "src/panes", Some("61 files")),
                field("Diagnostics", "No errors, 2 warnings", None),
                field("Unused code", "3 symbols may be unused", None),
                field("Duplicates", "1 group of similar code", None),
                field("To-dos", "None", None),
            ],
        )
    } else {
        (
            head(Icon::Rows, "Updated the board", None, "Done"),
            vec![
                field(
                    "Status",
                    "All station samples are ready for a second look before tomorrow morning.",
                    None,
                ),
                field(
                    "Item done",
                    "The station summary now compares observed times with exported times.",
                    Some("Release"),
                ),
                field(
                    "Item waits",
                    "Review the late station readings alongside the original files to confirm which timestamps belong to the missing intervals on the chart.",
                    Some("on an answer"),
                ),
                field(
                    "Lane",
                    "The station review is now listed with work that is ready to be checked.",
                    Some("status"),
                ),
            ],
        )
    };
    staged(
        heading,
        vec![Part::Table {
            rows,
            refusal: None,
        }],
    )
}

fn archive_sources() -> Vec<SourceMatches> {
    [
        (Icon::Archive, "Memory 42182", "Project notes", "The station keeps its last good reading while it waits for a new one. The reader leaves a gap in the chart when the file contains an incomplete measurement. An example covers the west station at the end of the hour, when a report arrives after the next window has already opened."),
        (Icon::Message, "Message 301", "FINCH · 24 Nov", "The list now keeps its place when the next reading lands. The last complete sample stays visible until the station supplies a better one."),
        (Icon::Change, "Commit bfe243d", "18 Nov", "Do not replace a real reading with a placeholder. This keeps the last reading visible while the reader checks the next file."),
        (Icon::File, "Note 16", "2 days ago", "Review the picture at both window widths. Check how the last reading sits beside the note that says the next one is not yet available."),
    ].into_iter().map(|(icon, name, detail, text)| SourceMatches {
        icon, name: name.into(), detail: Some(detail.into()),
        lines: vec![MatchText { text: text.into(), spans: ["reading", "visible"].into_iter()
            .flat_map(|word| text.match_indices(word).map(|(at, value)| at..at + value.len())).collect() }],
    }).collect()
}
