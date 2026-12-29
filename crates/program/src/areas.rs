use alfonso_desktop::area::Areas;
use alfonso_ui_backup as backup;

/// Alfonso and Alfonso Setup share the same area registrations, so the two
/// entry points cannot assign different slots to an area's state and views.
pub(super) static AREAS: Areas = Areas {
    panes: &[backup::PANE],
    states: &[backup::new_state],
    scenes: &[backup::SCENES],
    after_stats: &[backup::POLL],
    can_ask_again: &[backup::CAN_ASK_AGAIN],
};
