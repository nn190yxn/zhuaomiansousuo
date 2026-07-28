use std::sync::Mutex;

use serde::Serialize;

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
}
