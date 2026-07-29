use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

use crate::domain::models::{ScanRun, ScanStatus};

struct TrayLifecycle {
    available: AtomicBool,
    close_to_tray: AtomicBool,
    exiting: AtomicBool,
    shutdown_started: AtomicBool,
    active_scans: Mutex<std::collections::HashSet<String>>,
}

impl Default for TrayLifecycle {
    fn default() -> Self {
        Self {
            available: AtomicBool::new(false),
            close_to_tray: AtomicBool::new(true),
            exiting: AtomicBool::new(false),
            shutdown_started: AtomicBool::new(false),
            active_scans: Mutex::new(std::collections::HashSet::new()),
        }
    }
}

impl TrayLifecycle {
    fn set_available(&self, available: bool) {
        self.available.store(available, Ordering::Release);
    }

    fn should_hide_on_close(&self) -> bool {
        self.available.load(Ordering::Acquire)
            && self.close_to_tray.load(Ordering::Acquire)
            && !self.exiting.load(Ordering::Acquire)
    }

    fn configure_close_to_tray(&self, enabled: bool) -> bool {
        let effective = enabled && self.available.load(Ordering::Acquire);
        self.close_to_tray.store(effective, Ordering::Release);
        effective
    }

    fn request_exit(&self) {
        self.exiting.store(true, Ordering::Release);
    }

    fn begin_shutdown(&self) -> bool {
        self.shutdown_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn track_scan(&self, run: &ScanRun) -> bool {
        let Ok(mut active_scans) = self.active_scans.lock() else {
            return false;
        };
        if matches!(run.status, ScanStatus::Queued | ScanStatus::Running) {
            active_scans.insert(run.id.clone());
        } else {
            active_scans.remove(&run.id);
        }
        !active_scans.is_empty()
    }
}

#[cfg(feature = "desktop-app")]
pub struct TrayService {
    lifecycle: TrayLifecycle,
    scan_item: Mutex<Option<tauri::menu::MenuItem<tauri::Wry>>>,
}

#[cfg(feature = "desktop-app")]
impl TrayService {
    pub fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            lifecycle: TrayLifecycle::default(),
            scan_item: Mutex::new(None),
        })
    }

    pub fn install(
        self: &std::sync::Arc<Self>,
        app: &tauri::AppHandle,
        coordinator: std::sync::Arc<super::ScanCoordinator>,
    ) -> tauri::Result<()> {
        use tauri::{menu::Menu, menu::MenuItem, tray::TrayIconBuilder};

        let show_item = MenuItem::with_id(app, SHOW_MENU_ID, "显示主窗口", true, None::<&str>)?;
        let scan_item = MenuItem::with_id(app, SCAN_MENU_ID, "立即扫描", true, None::<&str>)?;
        let exit_item = MenuItem::with_id(app, EXIT_MENU_ID, "退出", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&show_item, &scan_item, &exit_item])?;

        let menu_service = std::sync::Arc::clone(self);
        let mut builder = TrayIconBuilder::with_id(TRAY_ID)
            .menu(&menu)
            .show_menu_on_left_click(false)
            .tooltip("资料索引")
            .on_menu_event(move |app, event| {
                if event.id() == SHOW_MENU_ID {
                    show_main_window(app);
                } else if event.id() == SCAN_MENU_ID {
                    let result = coordinator.start_scan(
                        Vec::new(),
                        crate::commands::indexing::progress_sink(app.clone()),
                    );
                    if let Ok(run) = result {
                        menu_service.track_scan(&run);
                    }
                } else if event.id() == EXIT_MENU_ID {
                    menu_service.request_exit();
                    crate::shutdown_desktop(app);
                    app.exit(0);
                }
            })
            .on_tray_icon_event(move |tray, event| {
                if matches!(
                    event,
                    tauri::tray::TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    }
                ) {
                    show_main_window(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon().cloned() {
            builder = builder.icon(icon);
        }
        builder.build(app)?;

        *self
            .scan_item
            .lock()
            .map_err(|_| tauri::Error::FailedToReceiveMessage)? = Some(scan_item);
        self.lifecycle.set_available(true);
        Ok(())
    }

    pub fn should_hide_on_close(&self) -> bool {
        self.lifecycle.should_hide_on_close()
    }

    pub fn configure_close_to_tray(&self, enabled: bool) -> bool {
        self.lifecycle.configure_close_to_tray(enabled)
    }

    pub fn request_exit(&self) {
        self.lifecycle.request_exit();
    }

    pub fn track_scan(&self, run: &ScanRun) {
        let scan_active = self.lifecycle.track_scan(run);
        if let Ok(scan_item) = self.scan_item.lock() {
            if let Some(scan_item) = scan_item.as_ref() {
                let _ = scan_item.set_enabled(!scan_active);
            }
        }
    }

    pub fn shutdown(&self, app: &tauri::AppHandle) {
        if !self.lifecycle.begin_shutdown() {
            return;
        }
        self.lifecycle.request_exit();
        self.lifecycle.set_available(false);
        if let Ok(mut scan_item) = self.scan_item.lock() {
            *scan_item = None;
        }
        drop(app.remove_tray_by_id(TRAY_ID));
    }
}

#[cfg(feature = "desktop-app")]
const TRAY_ID: &str = "document-index-tray";
#[cfg(feature = "desktop-app")]
const SHOW_MENU_ID: &str = "tray-show-main";
#[cfg(feature = "desktop-app")]
const SCAN_MENU_ID: &str = "tray-scan-now";
#[cfg(feature = "desktop-app")]
const EXIT_MENU_ID: &str = "tray-exit";

#[cfg(feature = "desktop-app")]
fn show_main_window(app: &tauri::AppHandle) {
    use tauri::Manager;

    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_run(id: &str, status: ScanStatus) -> ScanRun {
        ScanRun {
            id: id.into(),
            source_ids: vec!["source-a".into()],
            status,
            started_at: None,
            completed_at: None,
            discovered_count: 0,
            processed_count: 0,
            topic_count: 0,
            suggestion_count: 0,
            failure_count: 0,
        }
    }

    #[test]
    fn close_hides_only_while_the_tray_is_available_and_exit_is_not_requested() {
        let lifecycle = TrayLifecycle::default();
        assert!(!lifecycle.should_hide_on_close());
        assert!(!lifecycle.configure_close_to_tray(true));

        lifecycle.set_available(true);
        assert!(lifecycle.configure_close_to_tray(true));
        assert!(lifecycle.should_hide_on_close());

        lifecycle.configure_close_to_tray(false);
        assert!(!lifecycle.should_hide_on_close());

        lifecycle.configure_close_to_tray(true);
        assert!(lifecycle.should_hide_on_close());

        lifecycle.request_exit();
        assert!(!lifecycle.should_hide_on_close());
    }

    #[test]
    fn scan_tracking_stays_active_until_every_scan_finishes() {
        let lifecycle = TrayLifecycle::default();
        assert!(lifecycle.track_scan(&scan_run("scan-a", ScanStatus::Queued)));
        assert!(lifecycle.track_scan(&scan_run("scan-b", ScanStatus::Running)));
        assert!(lifecycle.track_scan(&scan_run("scan-a", ScanStatus::Completed)));
        assert!(!lifecycle.track_scan(&scan_run("scan-b", ScanStatus::Failed)));
    }

    #[test]
    fn shutdown_can_only_start_once() {
        let lifecycle = TrayLifecycle::default();
        assert!(lifecycle.begin_shutdown());
        assert!(!lifecycle.begin_shutdown());
    }
}
