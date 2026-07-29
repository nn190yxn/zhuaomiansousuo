use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};

use serde::Serialize;

use crate::domain::{
    error::{DomainError, ErrorCode},
    models::{ScanProgress, ScanStatus},
};

#[cfg(feature = "desktop-app")]
use tauri::AppHandle;
#[cfg(feature = "desktop-app")]
use tauri_plugin_autostart::ManagerExt;
#[cfg(feature = "desktop-app")]
use tauri_plugin_global_shortcut::GlobalShortcutExt;
#[cfg(feature = "desktop-app")]
use tauri_plugin_notification::NotificationExt;

pub const DEFAULT_GLOBAL_SEARCH_SHORTCUT: &str = "Ctrl+Shift+F";

pub trait ShortcutAdapter: Send + Sync {
    fn register(&self, shortcut: &str) -> Result<(), String>;
    fn unregister(&self, shortcut: &str) -> Result<(), String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ShortcutRegistrationStatus {
    Unregistered,
    Registered,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutRegistrationState {
    pub status: ShortcutRegistrationStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_shortcut: Option<String>,
    pub requested_shortcut: String,
}

struct ShortcutState {
    status: ShortcutRegistrationStatus,
    registered_shortcut: Option<String>,
    requested_shortcut: String,
}

pub struct ShortcutService {
    adapter: Box<dyn ShortcutAdapter>,
    state: Mutex<ShortcutState>,
}

impl ShortcutService {
    pub fn new(adapter: impl ShortcutAdapter + 'static) -> Self {
        Self {
            adapter: Box::new(adapter),
            state: Mutex::new(ShortcutState {
                status: ShortcutRegistrationStatus::Unregistered,
                registered_shortcut: None,
                requested_shortcut: DEFAULT_GLOBAL_SEARCH_SHORTCUT.to_owned(),
            }),
        }
    }

    pub fn state(&self) -> ShortcutRegistrationState {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        shortcut_state(&state)
    }

    pub fn register(&self, shortcut: &str) -> ShortcutRegistrationState {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.requested_shortcut = shortcut.to_owned();

        if state.registered_shortcut.as_deref() == Some(shortcut) {
            state.status = ShortcutRegistrationStatus::Registered;
            return shortcut_state(&state);
        }

        if self.adapter.register(shortcut).is_err() {
            state.status = ShortcutRegistrationStatus::Conflict;
            return shortcut_state(&state);
        }

        if let Some(previous) = state.registered_shortcut.as_deref() {
            if self.adapter.unregister(previous).is_err() {
                let _ = self.adapter.unregister(shortcut);
                state.status = ShortcutRegistrationStatus::Conflict;
                return shortcut_state(&state);
            }
        }

        state.registered_shortcut = Some(shortcut.to_owned());
        state.status = ShortcutRegistrationStatus::Registered;
        shortcut_state(&state)
    }
}

fn shortcut_state(state: &ShortcutState) -> ShortcutRegistrationState {
    ShortcutRegistrationState {
        status: state.status,
        registered_shortcut: state.registered_shortcut.clone(),
        requested_shortcut: state.requested_shortcut.clone(),
    }
}

#[cfg(feature = "desktop-app")]
#[derive(Clone)]
pub struct SystemShortcutAdapter {
    app: AppHandle,
}

#[cfg(feature = "desktop-app")]
impl SystemShortcutAdapter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

#[cfg(feature = "desktop-app")]
impl ShortcutAdapter for SystemShortcutAdapter {
    fn register(&self, shortcut: &str) -> Result<(), String> {
        self.app
            .global_shortcut()
            .register(shortcut)
            .map_err(|error| error.to_string())
    }

    fn unregister(&self, shortcut: &str) -> Result<(), String> {
        self.app
            .global_shortcut()
            .unregister(shortcut)
            .map_err(|error| error.to_string())
    }
}

pub trait NotificationAdapter: Send + Sync {
    fn notify(&self, title: &str, body: &str) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationState {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

struct NotificationRuntimeState {
    enabled: bool,
    last_error: Option<String>,
    notified_scan_ids: HashSet<String>,
    notified_scan_order: VecDeque<String>,
}

pub struct NotificationService {
    adapter: Box<dyn NotificationAdapter>,
    state: Mutex<NotificationRuntimeState>,
}

impl NotificationService {
    pub fn new(adapter: impl NotificationAdapter + 'static) -> Self {
        Self {
            adapter: Box::new(adapter),
            state: Mutex::new(NotificationRuntimeState {
                enabled: false,
                last_error: None,
                notified_scan_ids: HashSet::new(),
                notified_scan_order: VecDeque::new(),
            }),
        }
    }

    pub fn configure(&self, enabled: bool) -> NotificationState {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.enabled = enabled;
        if !enabled {
            state.last_error = None;
        }
        notification_state(&state)
    }

    pub fn state(&self) -> NotificationState {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        notification_state(&state)
    }

    pub fn handle_progress(&self, progress: &ScanProgress) {
        let (title, body) = match progress.run.status {
            ScanStatus::Completed => (
                "资料索引扫描完成",
                format!(
                    "已处理 {} 项，失败 {} 项。",
                    progress.run.processed_count, progress.run.failure_count
                ),
            ),
            ScanStatus::Failed => (
                "资料索引扫描失败",
                format!(
                    "已处理 {} 项，失败 {} 项。",
                    progress.run.processed_count, progress.run.failure_count
                ),
            ),
            _ => return,
        };

        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !state.enabled || state.notified_scan_ids.contains(&progress.run.id) {
                return;
            }
            state.notified_scan_ids.insert(progress.run.id.clone());
            state.notified_scan_order.push_back(progress.run.id.clone());
            while state.notified_scan_order.len() > 128 {
                if let Some(scan_id) = state.notified_scan_order.pop_front() {
                    state.notified_scan_ids.remove(&scan_id);
                }
            }
        }

        let last_error = self
            .adapter
            .notify(title, &body)
            .err()
            .map(|_| "系统通知发送失败。".to_owned());
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.last_error = last_error;
    }
}

fn notification_state(state: &NotificationRuntimeState) -> NotificationState {
    NotificationState {
        enabled: state.enabled,
        last_error: state.last_error.clone(),
    }
}

#[cfg(feature = "desktop-app")]
#[derive(Clone)]
pub struct SystemNotificationAdapter {
    app: AppHandle,
}

#[cfg(feature = "desktop-app")]
impl SystemNotificationAdapter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

#[cfg(feature = "desktop-app")]
impl NotificationAdapter for SystemNotificationAdapter {
    fn notify(&self, title: &str, body: &str) -> Result<(), String> {
        self.app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .map_err(|error| error.to_string())
    }
}

pub trait AutostartAdapter: Send + Sync {
    fn enable(&self) -> Result<(), String>;
    fn disable(&self) -> Result<(), String>;
    fn is_enabled(&self) -> Result<bool, String>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartState {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

pub struct AutostartService {
    adapter: Box<dyn AutostartAdapter>,
    operation_lock: Mutex<()>,
    last_error: Mutex<Option<String>>,
}

impl AutostartService {
    pub fn new(adapter: impl AutostartAdapter + 'static) -> Self {
        Self {
            adapter: Box::new(adapter),
            operation_lock: Mutex::new(()),
            last_error: Mutex::new(None),
        }
    }

    pub fn state(&self) -> Result<AutostartState, DomainError> {
        let _operation = self
            .operation_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let enabled = self.adapter.is_enabled().map_err(autostart_read_error)?;
        let last_error = self
            .last_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        Ok(AutostartState {
            enabled,
            last_error,
        })
    }

    pub fn configure(&self, enabled: bool) -> Result<AutostartState, DomainError> {
        let _operation = self
            .operation_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous_enabled = self.adapter.is_enabled().map_err(autostart_read_error)?;
        let update_failed = if enabled {
            self.adapter.enable()
        } else {
            self.adapter.disable()
        }
        .is_err();
        let actual_enabled = match self.adapter.is_enabled() {
            Ok(actual_enabled) => actual_enabled,
            Err(error) => {
                if !update_failed {
                    if previous_enabled {
                        let _ = self.adapter.enable();
                    } else {
                        let _ = self.adapter.disable();
                    }
                }
                return Err(autostart_read_error(error));
            }
        };
        let last_error =
            update_failed.then(|| "系统拒绝修改开机自启设置，已恢复系统中的实际状态。".to_owned());
        *self
            .last_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = last_error.clone();
        Ok(AutostartState {
            enabled: actual_enabled,
            last_error,
        })
    }
}

fn autostart_read_error(_error: String) -> DomainError {
    DomainError {
        code: ErrorCode::InternalError,
        message: "无法读取系统开机自启状态。".into(),
        field: Some("autostartEnabled".into()),
    }
}

#[cfg(feature = "desktop-app")]
#[derive(Clone)]
pub struct SystemAutostartAdapter {
    app: AppHandle,
}

#[cfg(feature = "desktop-app")]
impl SystemAutostartAdapter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

#[cfg(feature = "desktop-app")]
impl AutostartAdapter for SystemAutostartAdapter {
    fn enable(&self) -> Result<(), String> {
        self.app
            .autolaunch()
            .enable()
            .map_err(|error| error.to_string())
    }

    fn disable(&self) -> Result<(), String> {
        self.app
            .autolaunch()
            .disable()
            .map_err(|error| error.to_string())
    }

    fn is_enabled(&self) -> Result<bool, String> {
        self.app
            .autolaunch()
            .is_enabled()
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct RecordingAdapter {
        operations: Arc<Mutex<Vec<String>>>,
        rejected: Arc<Mutex<Vec<String>>>,
        autostart_enabled: Arc<Mutex<bool>>,
        autostart_read_fails: Arc<Mutex<bool>>,
        autostart_read_count: Arc<Mutex<usize>>,
        autostart_fail_on_read: Arc<Mutex<Option<usize>>>,
    }

    impl ShortcutAdapter for RecordingAdapter {
        fn register(&self, shortcut: &str) -> Result<(), String> {
            self.operations
                .lock()
                .unwrap()
                .push(format!("register:{shortcut}"));
            if self
                .rejected
                .lock()
                .unwrap()
                .iter()
                .any(|value| value == shortcut)
            {
                return Err("conflict".to_owned());
            }
            Ok(())
        }

        fn unregister(&self, shortcut: &str) -> Result<(), String> {
            self.operations
                .lock()
                .unwrap()
                .push(format!("unregister:{shortcut}"));
            Ok(())
        }
    }

    impl NotificationAdapter for RecordingAdapter {
        fn notify(&self, title: &str, body: &str) -> Result<(), String> {
            self.operations
                .lock()
                .unwrap()
                .push(format!("notify:{title}:{body}"));
            if self
                .rejected
                .lock()
                .unwrap()
                .iter()
                .any(|value| value == title)
            {
                return Err("notification unavailable".into());
            }
            Ok(())
        }
    }

    impl AutostartAdapter for RecordingAdapter {
        fn enable(&self) -> Result<(), String> {
            self.operations
                .lock()
                .unwrap()
                .push("autostart:enable".into());
            if self
                .rejected
                .lock()
                .unwrap()
                .iter()
                .any(|value| value == "autostart:enable")
            {
                return Err("private system error".into());
            }
            *self.autostart_enabled.lock().unwrap() = true;
            Ok(())
        }

        fn disable(&self) -> Result<(), String> {
            self.operations
                .lock()
                .unwrap()
                .push("autostart:disable".into());
            if self
                .rejected
                .lock()
                .unwrap()
                .iter()
                .any(|value| value == "autostart:disable")
            {
                return Err("private system error".into());
            }
            *self.autostart_enabled.lock().unwrap() = false;
            Ok(())
        }

        fn is_enabled(&self) -> Result<bool, String> {
            self.operations
                .lock()
                .unwrap()
                .push("autostart:read".into());
            let read_count = {
                let mut read_count = self.autostart_read_count.lock().unwrap();
                *read_count += 1;
                *read_count
            };
            if *self.autostart_read_fails.lock().unwrap()
                || *self.autostart_fail_on_read.lock().unwrap() == Some(read_count)
            {
                return Err("private read error".into());
            }
            Ok(*self.autostart_enabled.lock().unwrap())
        }
    }

    #[test]
    fn re_registers_before_releasing_the_previous_shortcut() {
        let adapter = RecordingAdapter::default();
        let operations = adapter.operations.clone();
        let service = ShortcutService::new(adapter);

        service.register(DEFAULT_GLOBAL_SEARCH_SHORTCUT);
        let state = service.register("Ctrl+Alt+F");

        assert_eq!(state.status, ShortcutRegistrationStatus::Registered);
        assert_eq!(state.registered_shortcut.as_deref(), Some("Ctrl+Alt+F"));
        assert_eq!(
            *operations.lock().unwrap(),
            vec![
                "register:Ctrl+Shift+F",
                "register:Ctrl+Alt+F",
                "unregister:Ctrl+Shift+F",
            ]
        );
    }

    #[test]
    fn reports_conflict_and_keeps_the_previous_registration() {
        let adapter = RecordingAdapter::default();
        adapter
            .rejected
            .lock()
            .unwrap()
            .push("Ctrl+Alt+F".to_owned());
        let service = ShortcutService::new(adapter);
        service.register(DEFAULT_GLOBAL_SEARCH_SHORTCUT);

        let state = service.register("Ctrl+Alt+F");

        assert_eq!(state.status, ShortcutRegistrationStatus::Conflict);
        assert_eq!(
            state.registered_shortcut.as_deref(),
            Some(DEFAULT_GLOBAL_SEARCH_SHORTCUT)
        );
        assert_eq!(state.requested_shortcut, "Ctrl+Alt+F");
    }

    fn scan_progress(id: &str, status: ScanStatus) -> ScanProgress {
        ScanProgress {
            run: crate::domain::models::ScanRun {
                id: id.into(),
                source_ids: vec!["source-a".into()],
                status,
                started_at: None,
                completed_at: None,
                discovered_count: 5,
                processed_count: 4,
                topic_count: 2,
                suggestion_count: 1,
                failure_count: 1,
            },
            current_path: None,
            elapsed_ms: 100,
        }
    }

    #[test]
    fn terminal_scan_notifications_are_enabled_and_deduplicated() {
        let adapter = RecordingAdapter::default();
        let operations = adapter.operations.clone();
        let service = NotificationService::new(adapter);
        let completed = scan_progress("scan-a", ScanStatus::Completed);

        service.handle_progress(&completed);
        service.configure(true);
        service.handle_progress(&completed);
        service.handle_progress(&completed);
        service.handle_progress(&scan_progress("scan-b", ScanStatus::Cancelled));

        assert_eq!(operations.lock().unwrap().len(), 1);
        assert_eq!(service.state().last_error, None);
    }

    #[test]
    fn notification_failure_updates_only_notification_state() {
        let adapter = RecordingAdapter::default();
        adapter
            .rejected
            .lock()
            .unwrap()
            .push("资料索引扫描失败".into());
        let service = NotificationService::new(adapter);
        service.configure(true);

        service.handle_progress(&scan_progress("scan-a", ScanStatus::Failed));

        assert_eq!(
            service.state().last_error.as_deref(),
            Some("系统通知发送失败。")
        );
    }

    #[test]
    fn autostart_updates_are_followed_by_an_authoritative_read() {
        let adapter = RecordingAdapter::default();
        let operations = adapter.operations.clone();
        let service = AutostartService::new(adapter);

        assert_eq!(service.state().unwrap().enabled, false);
        assert_eq!(service.configure(true).unwrap().enabled, true);
        assert_eq!(service.configure(false).unwrap().enabled, false);
        assert_eq!(
            *operations.lock().unwrap(),
            vec![
                "autostart:read",
                "autostart:read",
                "autostart:enable",
                "autostart:read",
                "autostart:read",
                "autostart:disable",
                "autostart:read",
            ]
        );
    }

    #[test]
    fn rejected_autostart_update_returns_the_actual_state_and_stable_error() {
        let adapter = RecordingAdapter::default();
        adapter
            .rejected
            .lock()
            .unwrap()
            .push("autostart:enable".into());
        let service = AutostartService::new(adapter);

        let state = service.configure(true).unwrap();

        assert!(!state.enabled);
        assert_eq!(
            state.last_error.as_deref(),
            Some("系统拒绝修改开机自启设置，已恢复系统中的实际状态。")
        );
    }

    #[test]
    fn autostart_read_failure_uses_a_stable_domain_error() {
        let adapter = RecordingAdapter::default();
        *adapter.autostart_read_fails.lock().unwrap() = true;
        let service = AutostartService::new(adapter);

        let error = service.state().unwrap_err();

        assert_eq!(error.code, ErrorCode::InternalError);
        assert_eq!(error.field.as_deref(), Some("autostartEnabled"));
        assert_eq!(error.message, "无法读取系统开机自启状态。");
    }

    #[test]
    fn autostart_update_rolls_back_when_the_authoritative_read_fails() {
        let adapter = RecordingAdapter::default();
        *adapter.autostart_fail_on_read.lock().unwrap() = Some(2);
        let operations = adapter.operations.clone();
        let actual_enabled = adapter.autostart_enabled.clone();
        let service = AutostartService::new(adapter);

        let error = service.configure(true).unwrap_err();

        assert_eq!(error.message, "无法读取系统开机自启状态。");
        assert!(!*actual_enabled.lock().unwrap());
        assert_eq!(
            *operations.lock().unwrap(),
            vec![
                "autostart:read",
                "autostart:enable",
                "autostart:read",
                "autostart:disable",
            ]
        );
    }
}
