export type SourceId = string;
export type DocumentId = string;
export type TopicId = string;
export type ScanRunId = string;
export type SuggestionId = string;
export type ExtensionRuleId = string;
export type PreviewSessionId = string;
export type ComparisonSessionId = string;

export interface BatchOperationSuccess {
  documentId: DocumentId;
  path: string;
}

export interface BatchOperationFailure {
  documentId: DocumentId;
  errorCode: string;
}

export interface BatchOperationResult {
  successes: BatchOperationSuccess[];
  failures: BatchOperationFailure[];
}

export interface ExportResult {
  exportedCount: number;
  path: string;
}

export interface RecycleResult {
  recycledDocumentIds: DocumentId[];
  affectedTopicIds: TopicId[];
}

export type SourceStatus = "ready" | "scanning" | "unavailable" | "paused" | "error";
export type DocumentAvailability = "available" | "missing" | "inaccessible";
export type GroupingConfidence = "manual" | "high" | "medium" | "low";
export type ScanStatus = "queued" | "running" | "completed" | "cancelled" | "failed";
export type SortField = "modifiedAt" | "createdAt" | "version" | "fileName";
export type SortDirection = "asc" | "desc";

export interface IndexSource {
  id: SourceId;
  path: string;
  displayName: string;
  enabled: boolean;
  status: SourceStatus;
  addedAt: string;
  lastScanAt?: string;
  lastSuccessAt?: string;
}

export interface DroppedSourcePathFilter {
  candidatePaths: string[];
  ignoredFileCount: number;
}

export interface DocumentSummary {
  id: DocumentId;
  sourceId: SourceId;
  topicId: TopicId;
  fileName: string;
  normalizedName: string;
  absolutePath: string;
  extension: string;
  sizeBytes: number;
  versionLabel?: string;
  versionSortKey?: string;
  createdAt?: string;
  modifiedAt?: string;
  availability: DocumentAvailability;
}

export interface TopicSummary {
  id: TopicId;
  displayName: string;
  documentCount: number;
  newestCreatedDocument?: DocumentSummary;
  recentlyModifiedDocument?: DocumentSummary;
  groupingConfidence: GroupingConfidence;
  searchMatch?: SearchMatch;
}

export type SearchMatchField = "topicName" | "fileName" | "normalizedName" | "absolutePath";

export interface TextRange {
  start: number;
  end: number;
}

export interface SearchMatch {
  field: SearchMatchField;
  text: string;
  ranges: TextRange[];
}

export interface TopicDetail extends TopicSummary {
  canonicalName: string;
  displayNameManual: boolean;
  documents: DocumentSummary[];
}

export type PreviewLimitReason = "unsupportedFormat" | "fileTooLarge" | "invalidContent";

export type PreviewContent =
  | { type: "text"; text: string }
  | { type: "binary"; mediaType: string; dataBase64: string }
  | { type: "office"; sections: PreviewSection[] }
  | { type: "native" }
  | { type: "limited"; reason: PreviewLimitReason };

export interface PreviewViewport {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PreviewSection {
  label: string;
  text: string;
}

export interface PreviewSession {
  id: PreviewSessionId;
  documentId: DocumentId;
  fileName: string;
  extension: string;
  sizeBytes: number;
  content: PreviewContent;
}

export type ComparisonMetadataField =
  | "fileName"
  | "absolutePath"
  | "sizeBytes"
  | "createdAt"
  | "modifiedAt"
  | "versionLabel"
  | "availability";

export interface ComparisonDocumentMetadata {
  documentId: DocumentId;
  fileName: string;
  absolutePath: string;
  extension: string;
  sizeBytes: number;
  createdAt: string | null;
  modifiedAt: string | null;
  versionLabel: string | null;
  availability: DocumentAvailability;
}

export type ComparisonDiffKind = "unchanged" | "added" | "removed";

export interface ComparisonDiffFragment {
  kind: ComparisonDiffKind;
  lines: string[];
}

export type ComparisonLimitReason =
  | "documentUnavailable"
  | "fileTooLarge"
  | "tooManyLines"
  | "invalidContent";

export type ComparisonContent =
  | { type: "textDiff"; fragments: ComparisonDiffFragment[] }
  | { type: "previewTargets" }
  | { type: "limited"; reason: ComparisonLimitReason; restrictedDocumentIds: DocumentId[] };

export interface ComparisonSession {
  id: ComparisonSessionId;
  left: ComparisonDocumentMetadata;
  right: ComparisonDocumentMetadata;
  metadataDifferences: ComparisonMetadataField[];
  content: ComparisonContent;
}

export interface SearchQuery {
  text: string;
  sourceIds: SourceId[];
  extensions: string[];
  availabilities: DocumentAvailability[];
  directory?: string;
  createdFrom?: string;
  createdTo?: string;
  modifiedFrom?: string;
  modifiedTo?: string;
  sortBy: SortField;
  sortDirection: SortDirection;
  page: number;
  pageSize: number;
}

export interface SearchFilters {
  sourceIds?: SourceId[];
  extensions?: string[];
  availabilities?: DocumentAvailability[];
}

export interface StatisticsBucket {
  value: string;
  count: number;
}

export interface SourceStatistics {
  sourceId: SourceId;
  displayName: string;
  count: number;
}

export interface IndexStatistics {
  documentCount: number;
  topicCount: number;
  totalSizeBytes: number;
  pendingOrganizationCount: number;
  failureCount: number;
  updatedAt?: string;
  bySource: SourceStatistics[];
  byExtension: StatisticsBucket[];
  byAvailability: StatisticsBucket[];
  byGroupingConfidence: StatisticsBucket[];
}

export interface Page<T> {
  items: T[];
  page: number;
  pageSize: number;
  total: number;
}

export interface ScanRun {
  id: ScanRunId;
  sourceIds: SourceId[];
  status: ScanStatus;
  startedAt?: string;
  completedAt?: string;
  discoveredCount: number;
  processedCount: number;
  topicCount: number;
  suggestionCount: number;
  failureCount: number;
}

export interface IndexStatus {
  scanStatus?: ScanStatus;
  discoveredCount: number;
  processedCount: number;
  documentCount: number;
  topicCount: number;
  suggestionCount: number;
  failureCount: number;
  lastCompletedAt?: string;
}

export interface ScanProgress extends ScanRun {
  currentPath?: string;
  elapsedMs: number;
}

export interface ScanError {
  scanId: ScanRunId;
  path: string;
  errorType: string;
  occurredAt: string;
  retryStatus: string;
}

export interface GroupingEvidence {
  kind: "normalizedName" | "keywords" | "editSimilarity" | "version" | "fileType" | "path";
  score: number;
  summary: string;
}

export interface GroupingSuggestion {
  id: SuggestionId;
  sourceTopicIds: TopicId[];
  proposedDisplayName: string;
  confidence: Exclude<GroupingConfidence, "manual">;
  score: number;
  evidence: GroupingEvidence[];
  status: "pending" | "accepted" | "dismissed";
}

export interface ExtensionRule {
  id: ExtensionRuleId;
  extension: string;
  builtIn: boolean;
  enabled: boolean;
}
