//! Local account-device removal requests and the operations they follow.

mod keys;
mod live;

pub(crate) use keys::{
    associate, check_id, check_on_open, delete as delete_checklist, tick as tick_checklist,
    vault_offer,
};
pub(crate) use live::*;
