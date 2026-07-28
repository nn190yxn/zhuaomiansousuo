use std::sync::Arc;

use tauri::State;

use crate::{
    services::{ShortcutRegistrationState, ShortcutService},
    CommandResult,
};

#[tauri::command]
pub fn get_shortcut_state(
    service: State<'_, Arc<ShortcutService>>,
) -> CommandResult<ShortcutRegistrationState> {
    CommandResult::success(service.state(), 0)
}

#[tauri::command]
pub fn update_global_shortcut(
    shortcut: String,
    service: State<'_, Arc<ShortcutService>>,
) -> CommandResult<ShortcutRegistrationState> {
    CommandResult::success(service.register(&shortcut), 0)
}
