use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tauri_plugin_notification::NotificationExt;

pub trait ShortcutAdapter: Send + Sync {
    fn register(&self, shortcut: &str) -> Result<(), String>;
    fn unregister(&self, shortcut: &str) -> Result<(), String>;
}

#[derive(Clone)]
pub struct SystemShortcutAdapter {
    app: AppHandle,
}

impl SystemShortcutAdapter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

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

#[derive(Clone)]
pub struct SystemNotificationAdapter {
    app: AppHandle,
}

impl SystemNotificationAdapter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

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

#[derive(Clone)]
pub struct SystemAutostartAdapter {
    app: AppHandle,
}

impl SystemAutostartAdapter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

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
