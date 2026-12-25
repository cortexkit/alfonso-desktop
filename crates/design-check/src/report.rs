use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use alfonso_design_check::{Rect, StateReport};
use image::{Rgb, RgbImage};
use serde::Serialize;

use crate::Key;

#[derive(Serialize)]
pub(crate) struct Pictures {
    reference: Option<String>,
    native: Option<String>,
    difference: Option<String>,
    compare: String,
}

#[derive(Default, Serialize)]
pub(crate) struct Report {
    states: Vec<Entry>,
}

#[derive(Serialize)]
struct Entry {
    #[serde(flatten)]
    state: StateReport,
    pictures: Pictures,
}

impl Report {
    pub(crate) fn push(&mut self, state: StateReport, pictures: Pictures) {
        self.states.push(Entry { state, pictures });
    }

    pub(crate) fn matches(&self) -> usize {
        self.states
            .iter()
            .filter(|entry| entry.state.matched)
            .count()
    }

    pub(crate) fn len(&self) -> usize {
        self.states.len()
    }

    pub(crate) fn print(&self) -> Result<(), String> {
        let mut out = io::stdout().lock();
        let error = |error| format!("Could not write the summary: {error}");
        for Entry { state, .. } in &self.states {
            for finding in &state.findings {
                let line = format!("{}/{}: {finding}", state.board, state.state);
                writeln!(out, "{}", line.replace('\r', "\\r").replace('\n', "\\n"))
                    .map_err(error)?;
            }
        }
        writeln!(out, "MATCH {}/{} states", self.matches(), self.len()).map_err(error)?;
        out.flush().map_err(error)
    }
}

fn save(out: &Path, path: &str, picture: &RgbImage) -> Result<(), String> {
    let path = out.join(path);
    picture
        .save(&path)
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

pub(crate) fn write_pictures(
    out: &Path,
    key: &Key,
    reference: Option<&RgbImage>,
    native: Option<&RgbImage>,
    difference: Option<&RgbImage>,
) -> Result<Pictures, String> {
    let directory = out.join(&key.board);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create {}: {error}", directory.display()))?;
    let path = |kind| format!("{}/{}.{kind}.png", key.board, key.state);
    let write = |image, kind| -> Result<Option<String>, String> {
        let Some(image) = image else { return Ok(None) };
        let path = path(kind);
        save(out, &path, image)?;
        Ok(Some(path))
    };
    let panels = [reference, native, difference];
    let compare = path("compare");
    let combined = combine(panels).map_err(|error| format!("Could not make {compare}: {error}"))?;
    save(out, &compare, &combined)?;
    Ok(Pictures {
        reference: write(reference, "reference")?,
        native: write(native, "native")?,
        difference: write(difference, "diff")?,
        compare,
    })
}

fn combine(panels: [Option<&RgbImage>; 3]) -> Result<RgbImage, &'static str> {
    const GAP: u32 = 16;
    let present = panels
        .into_iter()
        .flatten()
        .next()
        .ok_or("no pictures are available")?;
    let dimensions = panels.map(|panel| panel.unwrap_or(present).dimensions());
    let width = dimensions
        .iter()
        .try_fold(2 * GAP, |width, &(w, _)| width.checked_add(w))
        .ok_or("the pictures are too wide to put together")?;
    let height = dimensions.iter().map(|&(_, h)| h).max().unwrap_or(0);
    let mut result = RgbImage::from_pixel(width, height, Rgb([255, 255, 255]));
    let mut left = 0;
    for (panel, (w, h)) in panels.into_iter().zip(dimensions) {
        if let Some(panel) = panel {
            image::imageops::replace(&mut result, panel, i64::from(left), 0);
        } else {
            // A crossed-out panel marks a missing picture without inventing a capture.
            for y in 0..h {
                let diagonal = (u64::from(y) * u64::from(w) / u64::from(h)) as u32;
                for x in 0..w {
                    let colour = if x == diagonal || x == w - 1 - diagonal {
                        128
                    } else {
                        235
                    };
                    result.put_pixel(left + x, y, Rgb([colour; 3]));
                }
            }
        }
        left += w;
        if left < width {
            left += GAP;
        }
    }
    Ok(result)
}

pub(crate) fn write_report(out: &Path, report: &Report) -> Result<(), String> {
    let write = |name, bytes: &[u8]| {
        let path = out.join(name);
        fs::write(&path, bytes)
            .map_err(|error| format!("Could not write {}: {error}", path.display()))
    };
    let json = serde_json::to_vec_pretty(report)
        .map_err(|error| format!("Could not make the JSON report: {error}"))?;
    write("report.json", &json)?;
    let page = html(report).map_err(|error| format!("Could not make the HTML report: {error}"))?;
    write("report.html", page.as_bytes())
}
fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for char in text.chars() {
        match char {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(char),
        }
    }
    escaped
}

fn relative_url(path: &str) -> String {
    let mut href = "./".to_string();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            href.push(char::from(byte));
        } else {
            write!(href, "%{byte:02X}").expect("writing into a string cannot fail");
        }
    }
    href
}

fn percentage(share: Option<f64>) -> String {
    share.map_or_else(|| "—".into(), |share| format!("{:.2}%", 100.0 * share))
}

fn rectangles(rectangles: &[Rect]) -> String {
    if rectangles.is_empty() {
        "—".into()
    } else {
        rectangles
            .iter()
            .map(Rect::to_string)
            .collect::<Vec<_>>()
            .join("<br>")
    }
}

fn changes(page: &mut String, delta: Option<Rect>) -> std::fmt::Result {
    if let Some(Rect { x, y, w, h }) = delta {
        for value in [x, y, w, h] {
            if value == 0.0 {
                write!(page, "<td>0</td>")?;
            } else {
                write!(page, "<td>{value:+}</td>")?;
            }
        }
        Ok(())
    } else {
        write!(page, "<td>—</td><td>—</td><td>—</td><td>—</td>")
    }
}

fn list(page: &mut String, title: &str, lines: &[String]) -> std::fmt::Result {
    write!(page, "<h3>{title}</h3>")?;
    if lines.is_empty() {
        writeln!(page, "<p>None</p>")
    } else {
        write!(page, "<ul>")?;
        for line in lines {
            write!(page, "<li>{}</li>", escape(line))?;
        }
        writeln!(page, "</ul>")
    }
}

fn html(report: &Report) -> Result<String, std::fmt::Error> {
    let mut page = String::from(
        r#"<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Screen comparison</title>
<style>
body { margin: 2rem auto; max-width: 96rem; padding: 0 1rem; font: 1rem/1.5 system-ui, sans-serif; background: #fafafa; color: #202124; }
section { border-top: 1px solid #c6c6c6; margin-top: 2rem; }
table { width: 100%; border-collapse: collapse; }
th, td { padding: .4rem .6rem; border-bottom: 1px solid #ddd; text-align: left; vertical-align: top; }
th { background: #eee; }
.pictures { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 1rem; }
figure { margin: 0; }
figure img { display: block; max-width: 100%; height: auto; }
figcaption { margin-bottom: .25rem; font-weight: bold; }
.unavailable { padding: .7rem; background: #eee; }
</style>
<main>
<h1>Screen comparison</h1>
<table><thead><tr><th>Board</th><th>State</th><th>Result</th><th>Findings</th><th>Picture difference</th></tr></thead><tbody>
"#,
    );
    for (index, Entry { state, .. }) in report.states.iter().enumerate() {
        let verdict = if state.matched {
            "Match"
        } else {
            "Does not match"
        };
        writeln!(
            page,
            "<tr><td>{}</td><td><a href=\"#state-{index}\">{}</a></td><td>{verdict}</td><td>{}</td><td>{}</td></tr>",
            escape(&state.board),
            escape(&state.state),
            state.findings.len(),
            percentage(state.picture_share)
        )?;
    }
    writeln!(page, "</tbody></table>")?;
    for (index, Entry { state, pictures }) in report.states.iter().enumerate() {
        writeln!(
            page,
            "<section id=\"state-{index}\"><h2>{} / {}</h2><div class=\"pictures\">",
            escape(&state.board),
            escape(&state.state)
        )?;
        for (label, picture) in [
            ("Reference", &pictures.reference),
            ("App", &pictures.native),
            ("Difference", &pictures.difference),
        ] {
            write!(page, "<figure><figcaption>{label}</figcaption>")?;
            if let Some(picture) = picture {
                write!(
                    page,
                    "<img src=\"{}\" alt=\"{label} picture\">",
                    relative_url(picture)
                )?;
            } else {
                write!(page, "<div class=\"unavailable\">Picture unavailable</div>")?;
            }
            writeln!(page, "</figure>")?;
        }
        writeln!(
            page,
            "</div><p><a href=\"{}\">Download all three panels as one picture</a></p>",
            relative_url(&pictures.compare)
        )?;
        list(&mut page, "Findings", &state.findings)?;
        list(&mut page, "Notes", &state.notes)?;
        writeln!(
            page,
            "<h3>Boxes</h3><p>Box positions and changes are in logical pixels. Positive changes move a box right or down, or make it wider or taller. Blue or dark red outlines mark boxes with findings.</p>"
        )?;
        writeln!(
            page,
            "<table><thead><tr><th>Box</th><th>Reference</th><th>App</th><th>Left change</th><th>Top change</th><th>Width change</th><th>Height change</th><th>Picture difference</th></tr></thead><tbody>"
        )?;
        for row in &state.boxes {
            write!(
                page,
                "<tr><td>{}</td><td>{}</td><td>{}</td>",
                escape(&row.id),
                rectangles(&row.reference),
                rectangles(&row.native)
            )?;
            changes(&mut page, row.delta)?;
            writeln!(page, "<td>{}</td></tr>", percentage(row.picture_share))?;
        }
        writeln!(page, "</tbody></table></section>")?;
    }
    writeln!(page, "</main></html>")?;
    Ok(page)
}
