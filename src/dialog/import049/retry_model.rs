//! A model picked for a stopped import belongs to that row, not to the Fonso’s
//! running chat. Closing the picker stages the choice; only Try again writes.

use alfonso_core::gate::Operation;
use alfonso_core::panes::details_dialog::harness::Label;
use alfonso_core::panes::import049::{Stage, runner_of, setup};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::import_run::{RetryModel, Row, RowKind, RowState};
use alfonso_core::wire::start_status::ImportRow;
use rune::{El, Tx};
use serde_json::json;

use super::{Opened, choose_model, draw, held, opened_mut, row_button_key, rows, source};
use crate::shown::Shown;
use crate::state::{App, WindowId};

pub(crate) fn key(row: &str) -> String {
    format!("import049-retry-model-{row}")
}

pub(super) fn row<'a>(s: &'a App, sheet: &Opened, id: &str) -> Option<&'a Row> {
    s.data
        .import049
        .run(sheet.run.as_deref()?)?
        .rows
        .iter()
        .find(|row| row.row_id == id)
}

pub(super) fn offer(sheet: &Opened, row: &Row) -> Option<&'static str> {
    let stop = row.stopped.as_ref()?;
    if row.kind != RowKind::Chat
        || row.state != RowState::Failed
        || !stop.retry_model
        || stop.retryable == Some(false)
        || sheet.model_refusals.get(&row.row_id) == Some(row)
    {
        return None;
    }
    runner_of(&row.chat.as_ref()?.harness).map(|(_, harness)| harness)
}

pub(super) fn needed(s: &App, sheet: &Opened) -> impl Iterator<Item = &'static str> {
    sheet
        .run
        .as_deref()
        .and_then(|id| s.data.import049.run(id))
        .into_iter()
        .flat_map(|run| &run.rows)
        .filter_map(|row| offer(sheet, row))
}

fn original(sheet: &Opened, row: &Row) -> Option<RetryModel> {
    if let Some(model) = row
        .stopped
        .as_ref()?
        .detail
        .as_ref()
        .and_then(|detail| detail.model.as_ref())
    {
        return Some(model.clone());
    }
    // A resumed import needn't report its original model. Only use the start
    // request if this window actually sent it for the same import and chat.
    let (import, launch) = sheet.started.as_ref()?;
    if sheet.run.as_ref() != Some(import) {
        return None;
    }
    let chat = row.chat.as_ref()?;
    launch.start().params()["projects"]
        .as_array()?
        .iter()
        .find_map(|project| {
            std::iter::once(&project["head"])
                .chain(project["hires"].as_array().into_iter().flatten())
                .find(|agent| {
                    agent["chat"]["harness"] == chat.harness
                        && agent["chat"]["session"] == chat.session
                })
                .and_then(|agent| serde_json::from_value(agent["model"].clone()).ok())
        })
}

pub(super) struct Pick {
    row: Row,
    model: RetryModel,
}

fn picked<'a>(s: &App, sheet: &'a Opened, row: &Row) -> Option<&'a RetryModel> {
    let harness = offer(sheet, row)?;
    let pick = sheet
        .retry_models
        .get(&row.row_id)
        .filter(|pick| pick.row == *row)?;
    match s.data.import049.models.get(harness) {
        Some(setup::Listing::Read(list)) if list.offers_retry(&pick.model) => Some(&pick.model),
        _ => None,
    }
}

pub(super) fn forget_withdrawn(s: &mut App, window: WindowId) -> bool {
    let Some(sheet) = held(s, window) else {
        return false;
    };
    let old: Vec<_> = sheet
        .retry_models
        .keys()
        .filter(|id| {
            row(s, sheet, id)
                .and_then(|row| picked(s, sheet, row))
                .is_none()
        })
        .cloned()
        .collect();
    let refusals: Vec<_> = sheet
        .model_refusals
        .iter()
        .filter(|(id, refused)| row(s, sheet, id) != Some(*refused))
        .map(|(id, _)| id.clone())
        .collect();
    if old.is_empty() && refusals.is_empty() {
        return false;
    }
    if let Some(sheet) = super::held_mut(s, window) {
        for id in old {
            sheet.retry_models.remove(&id);
        }
        for id in refusals {
            sheet.model_refusals.remove(&id);
            sheet.retry_failed.remove(&id);
        }
    }
    true
}

fn current<'a>(
    s: &'a App,
    window: WindowId,
    target: &ImportRow,
) -> Option<(&'a Opened, &'a Row, &'static str)> {
    let sheet = held(s, window)?;
    if sheet.stage != Stage::Import
        || sheet.run.as_deref() != Some(&target.import_id)
        || sheet.retrying.contains(&target.row_id)
        || s.data.import049.checking(&target.import_id, &target.row_id)
    {
        return None;
    }
    let row = row(s, sheet, &target.row_id)?;
    Some((sheet, row, offer(sheet, row)?))
}

pub(in crate::dialog) fn choice<'a>(
    s: &'a App,
    window: WindowId,
    target: &ImportRow,
) -> Option<choose_model::Held<'a>> {
    let (sheet, row, harness) = current(s, window, target)?;
    Some(choose_model::Held {
        runs_on: choose_model::RunsOn {
            computer: None,
            harness,
        },
        list: match s.data.import049.models.get(harness) {
            Some(setup::Listing::Read(list)) => choose_model::List::Retry(list.retry_choices()),
            Some(setup::Listing::Failed(_)) => choose_model::List::Failed,
            _ => choose_model::List::Reading,
        },
        model: picked(s, sheet, row)
            .cloned()
            .or_else(|| original(sheet, row))
            .as_ref()
            .map(setup::retry_selection),
    })
}

pub(in crate::dialog) fn take(
    s: &mut App,
    window: WindowId,
    target: &ImportRow,
    selection: &Selection,
) -> bool {
    let Some((sheet, row, harness)) = current(s, window, target) else {
        return false;
    };
    let model = RetryModel::from(selection);
    if !matches!(s.data.import049.models.get(harness), Some(setup::Listing::Read(list)) if list.offers_retry(&model))
    {
        return false;
    }
    let pick = (original(sheet, row).as_ref() != Some(&model)).then(|| Pick {
        row: row.clone(),
        model,
    });
    if let Some(sheet) = super::held_mut(s, window) {
        if let Some(pick) = pick {
            sheet.retry_models.insert(target.row_id.clone(), pick);
        } else {
            sheet.retry_models.remove(&target.row_id);
        }
    }
    true
}

pub(super) fn field(
    s: &App,
    sheet: &Opened,
    id: &str,
    width: f32,
    tab: i32,
    busy: bool,
) -> Option<El> {
    let row = row(s, sheet, id)?;
    let harness = offer(sheet, row)?;
    let model = picked(s, sheet, row)
        .cloned()
        .or_else(|| original(sheet, row));
    let label = model.map_or_else(
        || Label {
            name: setup::CHOOSE_MODEL.into(),
            detail: None,
        },
        |model| {
            setup::retry_label(
                &s.data.import049.models,
                harness,
                &model,
                &s.data.model_names,
                true,
            )
        },
    );
    let target = ImportRow {
        import_id: sheet.run.clone()?,
        row_id: id.into(),
    };
    let field = key(id);
    let open = field.clone();
    Some(
        draw::choice(s, field, "Model", &label, width, move |s, tx| {
            choose_model::open(
                s,
                choose_model::Of::ImportRetry(target.clone()),
                open.clone(),
                tx,
            );
        })
        .min_w(0.)
        .min_h(crate::ui::menu_field::TWO_LINES)
        .shrink()
        .tab_index(tab)
        .opacity(if busy { 0.5 } else { 1. }),
    )
}

/// A draw captures the request and its scope. An event dispatched using an
/// earlier draw must not spend a press on a different row, choice or link.
#[derive(Clone)]
pub(super) struct Press {
    target: ImportRow,
    epoch: Option<u64>,
    operation: Operation,
    request: Request,
}

pub(super) fn press(s: &App, sheet: &Opened, id: &str) -> Option<Press> {
    let row = row(s, sheet, id)?;
    let import = sheet.run.as_ref()?;
    let epoch = source::retry_epoch(s);
    let model = offer(sheet, row).is_some();
    let original = model.then(|| original(sheet, row)).flatten();
    let picked = picked(s, sheet, row);
    let name = sheet.renames.get(id).map(|edit| edit.text.as_str());
    let tag = sheet.retags.get(id).map(|edit| edit.text.as_str());
    let (mut operation, request) = rows::retry(import, row, name, tag, original.as_ref(), picked)?;
    // The unchanged model is omitted from the wire request, but not from
    // what the press authorises. The displayed version also binds an assistive
    // press confirmed before the service changed the row.
    operation.choice = json!({
        "request": request.params(),
        "frame": Shown::version(&s.data.import049),
        "modelShown": picked.or(original.as_ref()),
        "epoch": epoch,
    })
    .to_string();
    Some(Press {
        target: ImportRow {
            import_id: import.clone(),
            row_id: id.into(),
        },
        epoch,
        operation,
        request,
    })
}

impl Press {
    pub(super) fn send(&self, s: &mut App, tx: &mut Tx) {
        let id = &self.target.row_id;
        let import = &self.target.import_id;
        let window = tx.window_key();
        let Some(sheet) = super::opened(s, window) else {
            return;
        };
        if sheet.stage != Stage::Import
            || sheet.run.as_ref() != Some(import)
            || sheet.retrying.contains(id)
            || s.data.import049.checking(import, id)
            || press(s, sheet, id).is_none_or(|current| current.operation != self.operation)
        {
            return;
        }
        let Some(epoch) = self.epoch else {
            let sheet = opened_mut(s, window).expect("the sheet that retried");
            sheet.retry_failed.insert(
                id.clone(),
                super::RetryNotice {
                    words: super::rules::NOT_CONNECTED,
                    cannot_ask: false,
                },
            );
            tx.instant();
            return;
        };
        if !s.allows(&row_button_key(id), &self.operation, tx) {
            return;
        }
        let sheet = opened_mut(s, window).expect("the sheet that retried");
        sheet.retrying.insert(id.clone());
        sheet.retry_failed.remove(id);
        source::retry(s, self.request.clone(), import.clone(), id.clone(), epoch);
        tx.instant();
    }
}
