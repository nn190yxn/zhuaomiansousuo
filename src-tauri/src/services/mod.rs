mod atomic_file;
mod backup_service;
mod batch_file_service;
mod comparison_service;
mod desktop_integration;
mod grouping_service;
mod name_normalizer;
mod preview_service;
mod recycle_bin_service;
mod scan_coordinator;
mod scan_scheduler;
mod search_service;
mod shell_service;
mod source_service;
mod statistics_service;
mod topic_service;
#[cfg(any(feature = "desktop-app", test))]
mod tray_service;
mod watch_service;
mod windows_preview_host;

pub use backup_service::{
    BackupExportResult, BackupPreferences, BackupRestoreResult, BackupService, ScanSchedule,
};
pub use batch_file_service::BatchFileService;
pub use comparison_service::ComparisonService;
pub use desktop_integration::{
    AutostartAdapter, AutostartService, AutostartState, NotificationAdapter, NotificationService,
    NotificationState, ShortcutAdapter, ShortcutRegistrationState, ShortcutRegistrationStatus,
    ShortcutService, DEFAULT_GLOBAL_SEARCH_SHORTCUT,
};
#[cfg(feature = "desktop-app")]
pub use desktop_integration::{
    SystemAutostartAdapter, SystemNotificationAdapter, SystemShortcutAdapter,
};
pub use grouping_service::{GroupingDecision, GroupingMatch, GroupingService};
pub use name_normalizer::{NameNormalizer, NormalizedFileName};
pub use preview_service::PreviewService;
pub use recycle_bin_service::{RecycleBinAdapter, RecycleBinService, SystemRecycleBinAdapter};
pub use scan_coordinator::{ProgressSink, ReconcileSummary, ScanCoordinator};
pub use scan_scheduler::{ScanScheduler, ScheduledScanState};
pub use search_service::SearchService;
pub use shell_service::{ShellAdapter, ShellService, SystemShellAdapter};
pub use source_service::SourceService;
pub use statistics_service::StatisticsService;
pub use topic_service::TopicService;
#[cfg(feature = "desktop-app")]
pub use tray_service::TrayService;
pub use watch_service::WatchService;
pub use windows_preview_host::WindowsPreviewHost;
