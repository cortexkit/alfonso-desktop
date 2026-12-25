//! Reads a recording of `ck doctor --json --stream` as the doctor's window
//! does, through the same line reader and rules, and prints what the window
//! would show: the line under the title, the count, each problem's card and
//! the folded rows. It also prints what the reader could not take: unreadable
//! lines, fields it had to leave out, event kinds it doesn't know and gaps in
//! the sequence. For checking the window against a real `ck` without opening
//! it:
//!
//! ```text
//! ck doctor --json --stream > check.jsonl
//! cargo run --example doctor_probe -- check.jsonl
//! ```
//!
//! It starts no program and reads only the file it is given. It exits 1 when
//! the reader could not take every line whole, so a script can tell.

use alfonso_core::doctor::check::CheckState;
use alfonso_core::doctor::{Event, Mode, decode_line};
use alfonso_core::panes::doctor::{Body, CalledFrom, Results, Row, view};

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: doctor_probe <a file holding `ck doctor --json --stream` output>");
        std::process::exit(2);
    };
    let recording = std::fs::read_to_string(&path).expect("read the recording");

    let mut state = CheckState::default();
    let mut unknown = Vec::new();
    for line in recording.lines() {
        let line = decode_line(Mode::Check, line.as_bytes());
        if let Ok(read) = &line
            && let Event::Unknown { kind, .. } = &read.event
        {
            unknown.push(kind.clone());
        }
        state.apply(line);
    }
    // The recording holds no exit code; a stream that ended carries its own
    // in its last line, which `apply` has taken.
    state.process_ended(None);

    let shown = view(&state, None, &CalledFrom::CommandList, None);
    println!(
        "under the title: {}",
        shown.quiet.as_deref().unwrap_or("(nothing)")
    );
    println!("how it ended: {:?}", state.run.completion);
    match &shown.body {
        Body::Checking(groups) => println!("still checking, {} groups shown", groups.len()),
        Body::Results(results) => print_results(results),
        Body::CantRun { notice, kept } => {
            println!("can't run: {}", notice.sentence);
            if let Some(results) = kept {
                print_results(results);
            }
        }
    }

    let health = &state.run.health;
    println!();
    println!("lines read: {}", health.lines);
    println!("unreadable lines: {}", health.unreadable.len());
    for line in &health.unreadable {
        println!("  seq {:?}: {}", line.seq, line.reason);
    }
    println!("lines with a field left out: {}", health.partial.len());
    for line in &health.partial {
        println!("  seq {}: {:?}", line.seq, line.unreadable_fields);
    }
    println!("event kinds the reader doesn't know: {unknown:?}");
    println!("sequence gaps: {}", health.sequence_mismatches);

    let whole = health.unreadable.is_empty()
        && health.partial.is_empty()
        && unknown.is_empty()
        && health.sequence_mismatches == 0;
    if !whole {
        std::process::exit(1);
    }
}

fn print_results(results: &Results) {
    println!("count: {}", results.count);
    for row in &results.rows {
        match row {
            Row::Card(card) => {
                println!("  card [{:?}] {}: {}", card.mark, card.key, card.sentence);
                if let Some(explanation) = &card.explanation {
                    println!("    explains: {explanation}");
                }
                for advice in &card.commands {
                    println!("    {}: {}", advice.label, advice.command);
                }
                match (&card.fix_class, &card.fix_note) {
                    (Some(class), note) => {
                        println!(
                            "    fix offered ({class:?}): {}",
                            note.as_deref().unwrap_or("")
                        )
                    }
                    (None, Some(note)) => println!("    no fix offered: {note}"),
                    (None, None) => {}
                }
            }
            Row::Fold(fold) => {
                println!("  {}: {}", fold.kind.title(), fold.quiet);
                for line in &fold.lines {
                    println!("    {line}");
                }
            }
        }
    }
}
