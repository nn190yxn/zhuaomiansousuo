use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::{
    services::{
        AutostartService, AutostartState, NotificationService, ScanSchedule, ScanScheduler,
        ScheduledScanState, ShortcutRegistrationState, ShortcutService,
    },
    CommandResult,
};

#[cfg(feature = "desktop-app")]
use crate::services::TrayService;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopAutomationState {
    #[serde(flatten)]
    pub scheduled_scan: ScheduledScanState,
    pub notifications_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_notification_error: Option<String>,
}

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

#[tauri::command]
pub fn get_autostart_state(
    service: State<'_, Arc<AutostartService>>,
) -> CommandResult<AutostartState> {
    match service.state() {
        Ok(state) => CommandResult::success(state, 0),
        Err(error) => CommandResult::failure(error),
    }
}

#[tauri::command]
pub fn configure_autostart(
    enabled: bool,
    service: State<'_, Arc<AutostartService>>,
) -> CommandResult<AutostartState> {
    match service.configure(enabled) {
        Ok(state) => CommandResult::success(state, 0),
        Err(error) => CommandResult::failure(error),
    }
}

#[cfg(feature = "desktop-app")]
#[tauri::command]
pub fn configure_close_to_tray(
    enabled: bool,
    service: State<'_, Arc<TrayService>>,
) -> CommandResult<bool> {
    CommandResult::success(service.configure_close_to_tray(enabled), 0)
}

#[tauri::command]
pub fn configure_scheduled_scan(
    schedule: ScanSchedule,
    notifications_enabled: bool,
    scheduler: State<'_, Arc<ScanScheduler>>,
    notifications: State<'_, Arc<NotificationService>>,
) -> CommandResult<DesktopAutomationState> {
    match scheduler.configure(schedule) {
        Ok(scheduled_scan) => {
            let notification_state = notifications.configure(notifications_enabled);
            CommandResult::success(
                DesktopAutomationState {
                    scheduled_scan,
                    notifications_enabled: notification_state.enabled,
                    last_notification_error: notification_state.last_error,
                },
                0,
            )
        }
        Err(error) => CommandResult::failure(error),
    }
}

#[tauri::command]
pub fn get_scheduled_scan_state(
    scheduler: State<'_, Arc<ScanScheduler>>,
    notifications: State<'_, Arc<NotificationService>>,
) -> CommandResult<DesktopAutomationState> {
    let notification_state = notifications.state();
    CommandResult::success(
        DesktopAutomationState {
            scheduled_scan: scheduler.state(),
            notifications_enabled: notification_state.enabled,
            last_notification_error: notification_state.last_error,
        },
        0,
    )
}
