use super::*;
use crate::panes::call_view::Refusal;

pub(in crate::panes::call_view) fn board(call: &Call<'_>) -> Option<View> {
    let held = Held::new(call)?;
    match held.word("verb")? {
        "show" => Some(show(&held)),
        "update" => update(&held),
        _ => None,
    }
}

fn show(held: &Held<'_>) -> View {
    let reply = held.known_reply();
    let lane = reply.and_then(lane_rows);
    let digest = reply.and_then(digest_rows);
    let fallback = held
        .word("lane")
        .map_or_else(|| "The board".into(), |s| format!("Show {s}"));
    let mut view = held.begin(
        Icon::Rows,
        lane.as_ref()
            .map_or_else(|| held.title(&fallback), |(name, _, _)| name),
        None,
        lane.as_ref()
            .map(|(_, _, rows)| count(rows.len(), "item", "items")),
    );
    if let Some((_, status, rows)) = lane {
        if !status.is_empty() {
            view.parts.push(state(StateKind::Info, status));
        }
        if !rows.is_empty() {
            view.parts.push(caption("Items", Vec::new(), None));
            view.parts.push(Part::Rows(rows));
        }
    } else if let Some(rows) = digest {
        view.parts.push(caption("Lanes", Vec::new(), None));
        view.parts.push(Part::Rows(rows));
    } else {
        if let Some(selector) = held.word("lane").filter(|selector| !id(selector, "ln_")) {
            view.table(vec![field("Lane", selector)]);
        }
        held.unparsed(&mut view.parts);
    }
    view
}

fn lane_rows(text: &str) -> Option<(&str, &str, Vec<Row>)> {
    // A lane read starts with "[<title>] (<lane id>) …" followed by indented item rows.
    let (header, rest) = text.split_once('\n').unwrap_or((text, ""));
    let (name, info) = header.strip_prefix('[')?.split_once("] (")?;
    let (lane, status) = info.split_once(')')?;
    if name.is_empty() || !id(lane, "ln_") {
        return None;
    }
    let rows = rest
        .lines()
        .map(|line| {
            let (mark, item) = line.strip_prefix("  ")?.split_once(' ')?;
            let state = match mark {
                "✓" => (Tone::Success, "Done"),
                "⏸" => (Tone::Danger, "Blocked"),
                "▶" => (Tone::Muted, "Active"),
                _ => return None,
            };
            let item = item.rsplit_once(" [").map_or(item, |(text, suffix)| {
                if suffix.strip_suffix(']').is_some_and(|item| id(item, "it_")) {
                    text
                } else {
                    item
                }
            });
            let (item, detail) = item
                .split_once(" — ")
                .map_or((item, None), |(item, detail)| (item, Some(detail.into())));
            (!item.is_empty()).then(|| row(item, detail, Some((state.0, state.1.into()))))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((name, status.trim(), rows))
}

fn digest_rows(text: &str) -> Option<Vec<Row>> {
    // The digest begins with status, then includes ask lines and lines keyed by lane id.
    let (status, rest) = text.split_once('\n')?;
    let status = status.strip_prefix("status: ")?;
    let mut rows = vec![row("Status", Some(status.into()), None)];
    for line in rest.lines() {
        if let Some(ask) = line.strip_prefix("asks: ") {
            rows.push(row("Ask", Some(ask.into()), None));
        } else {
            let (lane, detail) = line.split_once(' ')?;
            if !id(lane, "ln_") || detail.is_empty() {
                return None;
            }
            rows.push(row(detail, None, None));
        }
    }
    Some(rows)
}

fn update(held: &Held<'_>) -> Option<View> {
    let ops = held.input.get("ops")?.as_array()?;
    if ops.is_empty() {
        return None;
    }
    let mut changes = ops.iter().map(change).collect::<Option<Vec<_>>>()?;
    let applied = held.known_reply().and_then(|text| applied_item(text, ops));
    let all_applied = !held.failed()
        && !held.running()
        && held.number("opsApplied") == Some(ops.len() as u64)
        && held.number("opsRefused") == Some(0);
    let refused = held
        .failed()
        .then(|| held.reply.and_then(|text| refused_ops(text, ops.len())))
        .flatten();
    let mut view = held.begin(
        Icon::Rows,
        held.title("Update the board"),
        Some(count(ops.len(), "change", "changes")),
        (all_applied || applied.is_some()).then(|| format!("{} applied", ops.len())),
    );
    if all_applied || applied.is_some() {
        for rows in &mut changes {
            rows[0].code = Some("Applied".into());
        }
    }
    if let Some(reasons) = refused {
        for (rows, reason) in changes.iter_mut().zip(reasons) {
            rows[0].code = Some("Refused".into());
            rows.push(field("Reason", reason));
        }
        if let Some(Part::State { words, .. }) = view.parts.first_mut() {
            let title = words.lines().next()?.to_owned();
            view.parts[0] = table(
                Vec::new(),
                Some(Refusal {
                    title,
                    detail: None,
                }),
            )?;
        }
    }
    for rows in changes {
        view.table(rows);
    }
    if let Some(text) = applied {
        words(&mut view.parts, "Answer", Vec::new(), text);
    } else {
        held.unparsed(&mut view.parts);
    }
    Some(view)
}

fn change(value: &Value) -> Option<Vec<TableRow>> {
    let op = value.as_object()?;
    let rows = match word(op.get("op")?)? {
        "item" => {
            let item = word(op.get("item")?)?;
            let mut rows = vec![field("Item", item)];
            if let Some(state) = op
                .get("state")
                .and_then(word)
                .and_then(|state| match state {
                    "done" => Some("Done"),
                    "blocked" => Some("Blocked"),
                    "active" => Some("Active"),
                    _ => None,
                })
            {
                rows.push(field("State", state));
            }
            rows.extend(fields(op, &[("follow_up", "Follow-up")], &[]));
            rows
        }
        "lane" => {
            let lane = op.get("lane")?.as_object()?;
            let mut rows = vec![field("Lane", word(lane.get("title")?)?)];
            rows.extend(fields(lane, &[("status", "Status")], &[]));
            rows
        }
        "status" => vec![field("Status", word(op.get("status")?)?)],
        _ => return None,
    };
    Some(rows)
}

fn applied_item<'a>(text: &'a str, ops: &[Value]) -> Option<&'a str> {
    // The sampled single-item success names the item, lane and new state on its first line.
    let [op] = ops else {
        return None;
    };
    if op.get("op")?.as_str()? != "item" {
        return None;
    }
    let first = text.lines().next()?;
    let (item, rest) = first.strip_prefix("ok: item ")?.split_once(" in lane ")?;
    let (lane, status) = rest.split_once(" set to ")?;
    let selector = word(op.get("item")?)?;
    (id(item, "it_")
        && (item == selector || item.strip_prefix("it_")?.starts_with(selector))
        && id(lane, "ln_")
        && lane == word(op.get("lane")?)?
        && status == word(op.get("state")?)?)
    .then_some(text)
}

fn refused_ops(text: &str, count: usize) -> Option<Vec<&str>> {
    // A full refusal starts "Error: no ops applied"; each following line names its input index.
    let (header, rest) = text.split_once('\n')?;
    if header != "Error: no ops applied" {
        return None;
    }
    let mut reasons = vec![None; count];
    for line in rest.lines() {
        let (index, reason) = line.strip_prefix("op ")?.split_once(" refused: ")?;
        let slot = reasons.get_mut(index.parse::<usize>().ok()?)?;
        if slot.is_some() || reason.is_empty() {
            return None;
        }
        *slot = Some(reason);
    }
    reasons.into_iter().collect()
}
