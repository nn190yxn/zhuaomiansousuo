pub mod commands;
pub mod database;
pub mod domain;
pub mod repositories;
pub mod services;

pub use domain::error::{CommandResult, DomainError, ErrorCode};

fn should_start_hidden<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .any(|argument| argument.as_ref() == "--hidden")
}

#[cfg(feature = "desktop-app")]
pub fn run() {
    if let Err(message) = run_desktop() {
        show_startup_error(&message);
    }
}

#[cfg(feature = "desktop-app")]
fn run_desktop() -> Result<(), String> {
    use std::sync::Arc;

    use tauri::{Emitter, Manager};
    use tauri_plugin_global_shortcut::ShortcutState;

    let context = tauri::generate_context!();
    let app_data_dir = dirs::data_dir()
        .ok_or_else(|| "无法确定当前用户的应用数据目录。".to_owned())?
        .join(&context.config().identifier);
    std::fs::create_dir_all(&app_data_dir)
        .map_err(|_| "无法创建资料索引的本地数据目录。请检查磁盘空间和目录权限。".to_owned())?;
    let database = Arc::new(
        database::Database::open(app_data_dir.join("document-index.sqlite3"))
            .map_err(|_| "无法打开资料索引数据库。请检查磁盘空间和数据目录权限。".to_owned())?,
    );
    let scan_coordinator = services::ScanCoordinator::new(database.clone());
    let watch_service = services::WatchService::new(scan_coordinator.clone());
    let preview_service = services::PreviewService::new(database.clone());
    let comparison_service = services::ComparisonService::new(database.clone());
    let recycle_service = Arc::new(services::RecycleBinService::new(database));
    let tray_service = services::TrayService::new();
    let start_hidden = should_start_hidden(std::env::args());

    let app = tauri::Builder::default()
        .manage(scan_coordinator)
        .manage(watch_service)
        .manage(preview_service)
        .manage(comparison_service)
        .manage(recycle_service)
        .manage(tray_service)
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !should_start_hidden(args) {
                show_main_window(app);
            }
        }))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        .difference(tauri_plugin_window_state::StateFlags::VISIBLE),
                )
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                    }
                    let _ = app.emit("focus-search", ());
                })
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let tray = window.state::<Arc<services::TrayService>>();
                if tray.should_hide_on_close() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            let coordinator = app.state::<Arc<services::ScanCoordinator>>();
            let tray = app.state::<Arc<services::TrayService>>();
            let tray_available = tray.install(app.handle(), Arc::clone(&coordinator)).is_ok();
            let shortcut_service = Arc::new(services::ShortcutService::new(
                services::SystemShortcutAdapter::new(app.handle().clone()),
            ));
            shortcut_service.register(services::DEFAULT_GLOBAL_SEARCH_SHORTCUT);
            app.manage(shortcut_service);
            let notification_service = Arc::new(services::NotificationService::new(
                services::SystemNotificationAdapter::new(app.handle().clone()),
            ));
            app.manage(notification_service);
            let autostart_service = Arc::new(services::AutostartService::new(
                services::SystemAutostartAdapter::new(app.handle().clone()),
            ));
            app.manage(autostart_service);
            services::SourceService::new(coordinator.database()).list_sources()?;
            let progress_sink = commands::indexing::progress_sink(app.handle().clone());
            let scheduler =
                services::ScanScheduler::new(Arc::clone(&coordinator), progress_sink.clone());
            app.manage(scheduler);
            for run in coordinator.resume_unfinished(progress_sink.clone())? {
                tray.track_scan(&run);
            }
            if let Some(run) = coordinator.start_unscanned_sources(progress_sink)? {
                tray.track_scan(&run);
            }
            let watcher = app.state::<Arc<services::WatchService>>();
            watcher.sync_sources()?;
            if !start_hidden || !tray_available {
                show_main_window(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::batch::batch_copy_paths,
            commands::batch::batch_reveal_documents,
            commands::batch::export_document_metadata,
            commands::comparison::create_comparison_session,
            commands::comparison::close_comparison_session,
            commands::backup::export_index_backup,
            commands::backup::restore_index_backup,
            commands::desktop::get_shortcut_state,
            commands::desktop::update_global_shortcut,
            commands::desktop::get_autostart_state,
            commands::desktop::configure_autostart,
            commands::desktop::configure_close_to_tray,
            commands::desktop::configure_scheduled_scan,
            commands::desktop::get_scheduled_scan_state,
            commands::health::health,
            commands::indexing::list_sources,
            commands::indexing::filter_dropped_source_paths,
            commands::indexing::add_source,
            commands::indexing::set_source_enabled,
            commands::indexing::start_scan,
            commands::indexing::cancel_scan,
            commands::indexing::get_scan_status,
            commands::indexing::get_index_status,
            commands::indexing::list_scan_errors,
            commands::indexing::list_extensions,
            commands::indexing::update_extensions,
            commands::topics::rename_topic,
            commands::topics::merge_topics,
            commands::topics::move_documents_to_topic,
            commands::topics::list_organize_suggestions,
            commands::topics::accept_organize_suggestion,
            commands::topics::dismiss_organize_suggestion,
            commands::search::search_topics,
            commands::statistics::get_index_statistics,
            commands::search::get_topic_detail,
            commands::search::open_document,
            commands::search::reveal_document,
            commands::preview::create_preview_session,
            commands::preview::resize_preview_session,
            commands::preview::close_preview_session,
            commands::preview::recycle_documents,
            commands::preview::open_recycle_bin,
        ])
        .build(context)
        .map_err(|_| "资料索引桌面窗口启动失败。".to_owned())?;
    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::ExitRequested { .. }) {
            shutdown_desktop(app);
        }
    });
    Ok(())
}

#[cfg(feature = "desktop-app")]
fn show_main_window(app: &tauri::AppHandle) {
    use tauri::Manager;

    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(feature = "desktop-app")]
fn shutdown_desktop(app: &tauri::AppHandle) {
    use std::sync::Arc;

    use tauri::Manager;

    let tray = app.state::<Arc<services::TrayService>>();
    tray.request_exit();
    app.state::<Arc<services::ScanScheduler>>().shutdown();
    let _ = app.state::<Arc<services::ComparisonService>>().shutdown();
    let _ = app.state::<Arc<services::PreviewService>>().shutdown();
    let _ = app.state::<Arc<services::WatchService>>().shutdown();
    tray.shutdown(app);
}

#[cfg(all(feature = "desktop-app", target_os = "windows"))]
fn show_startup_error(message: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK},
    };

    let message = std::ffi::OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let title = std::ffi::OsStr::new("资料索引启动失败")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::should_start_hidden;

    #[test]
    fn startup_mode_only_accepts_the_exact_hidden_argument() {
        assert!(should_start_hidden(["document-index.exe", "--hidden"]));
        assert!(!should_start_hidden(["document-index.exe"]));
        assert!(!should_start_hidden([
            "document-index.exe",
            "--hidden-window"
        ]));
    }
}

#[cfg(all(feature = "desktop-app", not(target_os = "windows")))]
fn show_startup_error(message: &str) {
    eprintln!("{message}");
}
