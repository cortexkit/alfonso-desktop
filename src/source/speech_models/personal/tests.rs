use super::*;
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{decode_modules, decode_schema, decode_show};
use serde_json::json;

const OLD: &str = "qwen3-asr-1.7b";
const NEW: &str = "parakeet-tdt-0.6b-v3";
const SCHEMA: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn saved(model: &str) -> rules::Saved {
    let schema = json!({"op":"config.schema", "module_id":"colliculus", "schema_digest": SCHEMA,
    "schema":{"type":"object", "properties":{
        "local_speech_model":{"type":"string","default":OLD,"x-ck-apply":"live","oneOf":[{"const":OLD},{"const":NEW}]}
    }}});
    let show = json!({"op":"config.show", "module_id":"colliculus", "through":"user", "base_generation":7,
        "stamped":true, "effective":{"local_speech_model":model}, "sources":{"/local_speech_model":"user"},
        "layers":[{"layer":"user","document":{"local_speech_model":model}}]
    });
    rules::Saved::read(
        &decode_schema(schema.to_string().as_bytes()).unwrap(),
        &decode_show(show.to_string().as_bytes()).unwrap(),
    )
    .unwrap()
}

fn data() -> Data {
    Data::new(Link::Connected {
        modules: 1,
        ready: 1,
    })
}

#[test]
fn speech_models_watch_loss_retires_the_choice_and_disallows_its_basis() {
    let mut data = data();
    let list = json!({"op":"config.modules","stamped":true,"modules":[{
        "module_id":"colliculus","gated":true,"status":"adopted","approved_generation":7,"schema_digest":SCHEMA
    }]});
    let modules = decode_modules(list.to_string().as_bytes()).unwrap();
    let notice = WatchEvent::Resync(modules.clone());
    settings_watch(&mut data, &notice);
    data.settings.modules = Some(Ok(modules));
    let old = saved(OLD);
    let pending = {
        let held = &mut *data.speech_models;
        held.personal.visible = true;
        let read = held.personal.begin_read(1).unwrap();
        assert!(store_read(held, read, Some(old.clone())));
        held.personal.due = true;
        held.personal.begin_read(1).unwrap()
    };
    assert!(not_blocked(&data, &old));
    settings_watch_lost(&mut data);
    assert!(!not_blocked(&data, &old));
    assert_eq!(data.speech_models.choice, Choice::NotDeclared);
    assert!(!store_read(
        &mut data.speech_models,
        pending,
        Some(saved(NEW))
    ));
    assert_eq!(data.speech_models.choice, Choice::NotDeclared);
}

#[test]
fn speech_models_dialog_demand_ends_on_close_and_a_one_shot_does_not_hold_the_watch() {
    let mut held = Held::default();
    held.personal.visible = true;
    invalidate(&mut held);
    assert!(held.personal.wants_watch());
    assert!(held.personal.begin_read(1).is_some());
    held.personal.visible = false;
    invalidate(&mut held);
    assert!(!held.personal.wants_watch());
    assert!(held.personal.begin_read(1).is_none());

    held.personal.once = true;
    let read = held.personal.begin_read(1).unwrap();
    assert!(!held.personal.wants_watch());
    assert!(store_read(&mut held, read, Some(saved(OLD))));
    assert!(held.personal.begin_read(1).is_none());
}

#[test]
fn speech_models_lost_apply_reads_back_once_without_optimistic_choice_or_retry() {
    for (model, failed) in [(NEW, false), (OLD, true)] {
        let mut held = Held::default();
        held.personal.visible = true;
        invalidate(&mut held);
        let read = held.personal.begin_read(1).unwrap();
        store_read(&mut held, read, Some(saved(OLD)));
        let write = held.personal.ticket(1);
        held.personal.saving = Some(Save::Applying(write, NEW.into()));
        assert_eq!(held.choice, Choice::Model(OLD.into()));
        assert!(finish_apply(&mut held, write, &review::ApplyAnswer::Lost));
        assert_eq!(held.choice, Choice::NotDeclared);
        let check = held.personal.begin_read(1).unwrap();
        assert!(store_read(&mut held, check, Some(saved(model))));
        assert_eq!(held.choice, Choice::Model(model.into()));
        assert_eq!(held.personal.failed, failed);
        assert!(held.personal.saving.is_none());
        assert!(!finish_apply(
            &mut held,
            write,
            &review::ApplyAnswer::Applied
        ));
        assert!(held.personal.begin_read(1).is_none());
    }
}

#[test]
fn speech_models_old_link_cannot_set_the_choice_after_reconnect() {
    use subc_client_rs::ConnectionState;
    let mut data = data();
    let reconnect = |data: &mut Data, epoch| {
        data.sign_ins_transport_epoch = Some(epoch);
        crate::source::settings_reads::connection_changed(
            data,
            &ConnectionState::Restored { epoch },
        );
        connection_changed(data);
    };
    reconnect(&mut data, 1);
    let settings = &mut data.speech_models.personal;
    settings.visible = true;
    let old = settings.begin_read(1).unwrap();
    reconnect(&mut data, 2);
    let new = data.speech_models.personal.begin_read(2).unwrap();
    read_answered(&mut data, new, Some(saved(NEW)));
    read_answered(&mut data, old, Some(saved(OLD)));
    assert_eq!(data.speech_models.choice, Choice::Model(NEW.into()));
}
