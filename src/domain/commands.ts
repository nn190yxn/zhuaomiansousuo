import type {
  BatchOperationResult,
  ComparisonSession,
  DocumentId,
  DroppedSourcePathFilter,
  ExtensionRule,
  ExportResult,
  GroupingSuggestion,
  IndexStatus,
  IndexStatistics,
  IndexSource,
  Page,
  PreviewSession,
  PreviewViewport,
  RecycleResult,
  ScanProgress,
  ScanError,
  ScanRun,
  ScanRunId,
  SearchQuery,
  SourceId,
  SuggestionId,
  TopicDetail,
  TopicId,
  TopicSummary,
} from "./models";
import type {
  BackupPreferences,
  AutostartState,
  DesktopAutomationState,
  ScanSchedule,
  ShortcutRegistrationState,
} from "./preferences";

export type { BackupPreferences } from "./preferences";

export const errorCodes = [
  "INVALID_INPUT",
  "SOURCE_NOT_FOUND",
  "SOURCE_UNAVAILABLE",
  "SOURCE_OVERLAP",
  "PATH_OUTSIDE_SOURCE",
  "DOCUMENT_NOT_FOUND",
  "TOPIC_NOT_FOUND",
  "SCAN_NOT_FOUND",
  "SCAN_ALREADY_RUNNING",
  "DATABASE_ERROR",
  "FILE_SYSTEM_ERROR",
  "COMMAND_INVOCATION_FAILED",
  "INTERNAL_ERROR",
] as const;

export type ErrorCode = (typeof errorCodes)[number];

export interface DomainError {
  code: ErrorCode | (string & {});
  message: string;
  field?: string;
}

export type CommandResult<T> =
  | { ok: true; data: T; version: number }
  | { ok: false; error: DomainError };

export interface BackupExportResult {
  sourceCount: number;
  topicCount: number;
  documentCount: number;
}

export interface BackupRestoreResult extends BackupExportResult {
  preferences: BackupPreferences;
}

export interface CommandContract {
  health: { args: undefined; output: "ready" };
  export_index_backup: { args: { path: string; preferences: BackupPreferences }; output: BackupExportResult };
  restore_index_backup: { args: { path: string }; output: BackupRestoreResult };
  get_shortcut_state: { args: undefined; output: ShortcutRegistrationState };
  update_global_shortcut: { args: { shortcut: string }; output: ShortcutRegistrationState };
  get_autostart_state: { args: undefined; output: AutostartState };
  configure_autostart: { args: { enabled: boolean }; output: AutostartState };
  configure_close_to_tray: { args: { enabled: boolean }; output: boolean };
  configure_scheduled_scan: { args: { schedule: ScanSchedule; notificationsEnabled: boolean }; output: DesktopAutomationState };
  get_scheduled_scan_state: { args: undefined; output: DesktopAutomationState };
  list_sources: { args: undefined; output: IndexSource[] };
  filter_dropped_source_paths: { args: { paths: string[] }; output: DroppedSourcePathFilter };
  add_source: { args: { path: string }; output: IndexSource };
  set_source_enabled: { args: { sourceId: SourceId; enabled: boolean }; output: IndexSource };
  start_scan: { args: { sourceIds: SourceId[] }; output: ScanRun };
  cancel_scan: { args: { scanId: ScanRunId }; output: ScanRun };
  get_scan_status: { args: { scanId: ScanRunId }; output: ScanProgress };
  get_index_status: { args: undefined; output: IndexStatus };
  get_index_statistics: { args: undefined; output: IndexStatistics };
  list_scan_errors: { args: { scanId?: ScanRunId }; output: ScanError[] };
  list_extensions: { args: undefined; output: ExtensionRule[] };
  search_topics: { args: { query: SearchQuery }; output: Page<TopicSummary> };
  get_topic_detail: { args: { topicId: TopicId; sortBy: SearchQuery["sortBy"]; sortDirection: SearchQuery["sortDirection"] }; output: TopicDetail };
  open_document: { args: { documentId: DocumentId }; output: null };
  reveal_document: { args: { documentId: DocumentId }; output: null };
  batch_copy_paths: { args: { documentIds: DocumentId[] }; output: BatchOperationResult };
  batch_reveal_documents: { args: { documentIds: DocumentId[] }; output: BatchOperationResult };
  export_document_metadata: { args: { documentIds: DocumentId[]; targetPath: string }; output: ExportResult };
  create_preview_session: { args: { documentId: DocumentId; viewport: PreviewViewport }; output: PreviewSession };
  resize_preview_session: { args: { sessionId: string; viewport: PreviewViewport }; output: null };
  close_preview_session: { args: { sessionId: string }; output: null };
  create_comparison_session: { args: { leftDocumentId: DocumentId; rightDocumentId: DocumentId }; output: ComparisonSession };
  close_comparison_session: { args: { sessionId: string }; output: null };
  recycle_documents: { args: { documentIds: DocumentId[]; confirmationToken: string }; output: RecycleResult };
  open_recycle_bin: { args: undefined; output: null };
  rename_topic: { args: { topicId: TopicId; displayName: string }; output: TopicDetail };
  merge_topics: { args: { sourceTopicIds: TopicId[]; targetName: string }; output: TopicDetail };
  move_documents_to_topic: { args: { documentIds: DocumentId[]; targetTopicId?: TopicId; newTopicName?: string }; output: TopicDetail[] };
  list_organize_suggestions: { args: { page: number; pageSize: number }; output: Page<GroupingSuggestion> };
  accept_organize_suggestion: { args: { suggestionId: SuggestionId }; output: TopicDetail };
  dismiss_organize_suggestion: { args: { suggestionId: SuggestionId }; output: GroupingSuggestion };
  update_extensions: { args: { extensions: string[] }; output: ExtensionRule[] };
}

export type CommandName = keyof CommandContract;
