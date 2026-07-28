import type {
  BackupPreferences,
  ProductivityPreferences,
  ScanSchedule,
  TimeDimension,
} from "../../domain/preferences";
import { DEFAULT_THEME, readTheme, saveTheme } from "./themePreference";

export const PREFERENCES_STORAGE_KEY = "document-index.preferences";
export const TIME_DIMENSION_STORAGE_KEY = "document-index.default-time-dimension";
export const WORKSPACE_SPLIT_STORAGE_KEY = "document-index.workspace-split";

export const DEFAULT_PRODUCTIVITY_PREFERENCES: ProductivityPreferences = {
  globalSearchShortcut: "Ctrl+Shift+F",
  closeToTray: true,
  scanSchedule: { enabled: false },
  notificationsEnabled: true,
  autostartEnabled: false,
};

export const DEFAULT_BACKUP_PREFERENCES: BackupPreferences = {
  defaultTimeDimension: "modifiedAt",
  theme: DEFAULT_THEME,
  workspaceSplit: 42,
  ...DEFAULT_PRODUCTIVITY_PREFERENCES,
};

export function readPreferences(): BackupPreferences {
  const stored = parseStoredPreferences(safeStorageGet(PREFERENCES_STORAGE_KEY));
  return {
    ...DEFAULT_BACKUP_PREFERENCES,
    ...stored,
    defaultTimeDimension: stored?.defaultTimeDimension ?? readLegacyTimeDimension(),
    theme: stored?.theme ?? readTheme(),
    workspaceSplit: stored?.workspaceSplit ?? readLegacyWorkspaceSplit(),
  };
}

export function writePreferences(preferences: BackupPreferences) {
  const normalized = normalizePreferences(preferences);
  safeStorageSet(PREFERENCES_STORAGE_KEY, JSON.stringify(normalized));
  safeStorageSet(TIME_DIMENSION_STORAGE_KEY, normalized.defaultTimeDimension);
  safeStorageSet(WORKSPACE_SPLIT_STORAGE_KEY, String(normalized.workspaceSplit));
  saveTheme(normalized.theme);
}

export function updatePreferences(patch: Partial<BackupPreferences>): BackupPreferences {
  const next = normalizePreferences({ ...readPreferences(), ...patch });
  writePreferences(next);
  return next;
}

function parseStoredPreferences(value: string | null): Partial<BackupPreferences> | undefined {
  if (!value) return undefined;
  try {
    const candidate = JSON.parse(value) as Record<string, unknown>;
    const preferences: Partial<BackupPreferences> = {};
    if (isTimeDimension(candidate.defaultTimeDimension)) preferences.defaultTimeDimension = candidate.defaultTimeDimension;
    if (candidate.theme === "parchment" || candidate.theme === "minimal") preferences.theme = candidate.theme;
    if (isWorkspaceSplit(candidate.workspaceSplit)) preferences.workspaceSplit = candidate.workspaceSplit;
    if (isShortcut(candidate.globalSearchShortcut)) preferences.globalSearchShortcut = candidate.globalSearchShortcut;
    if (typeof candidate.closeToTray === "boolean") preferences.closeToTray = candidate.closeToTray;
    if (isScanSchedule(candidate.scanSchedule)) preferences.scanSchedule = candidate.scanSchedule;
    if (typeof candidate.notificationsEnabled === "boolean") preferences.notificationsEnabled = candidate.notificationsEnabled;
    if (typeof candidate.autostartEnabled === "boolean") preferences.autostartEnabled = candidate.autostartEnabled;
    return preferences;
  } catch {
    return undefined;
  }
}

function normalizePreferences(preferences: BackupPreferences): BackupPreferences {
  return {
    defaultTimeDimension: isTimeDimension(preferences.defaultTimeDimension)
      ? preferences.defaultTimeDimension
      : DEFAULT_BACKUP_PREFERENCES.defaultTimeDimension,
    theme: preferences.theme === "minimal" ? "minimal" : DEFAULT_THEME,
    workspaceSplit: isWorkspaceSplit(preferences.workspaceSplit)
      ? preferences.workspaceSplit
      : DEFAULT_BACKUP_PREFERENCES.workspaceSplit,
    globalSearchShortcut: isShortcut(preferences.globalSearchShortcut)
      ? preferences.globalSearchShortcut
      : DEFAULT_PRODUCTIVITY_PREFERENCES.globalSearchShortcut,
    closeToTray: typeof preferences.closeToTray === "boolean"
      ? preferences.closeToTray
      : DEFAULT_PRODUCTIVITY_PREFERENCES.closeToTray,
    scanSchedule: isScanSchedule(preferences.scanSchedule)
      ? preferences.scanSchedule
      : DEFAULT_PRODUCTIVITY_PREFERENCES.scanSchedule,
    notificationsEnabled: typeof preferences.notificationsEnabled === "boolean"
      ? preferences.notificationsEnabled
      : DEFAULT_PRODUCTIVITY_PREFERENCES.notificationsEnabled,
    autostartEnabled: typeof preferences.autostartEnabled === "boolean"
      ? preferences.autostartEnabled
      : DEFAULT_PRODUCTIVITY_PREFERENCES.autostartEnabled,
  };
}

function readLegacyTimeDimension(): TimeDimension {
  return safeStorageGet(TIME_DIMENSION_STORAGE_KEY) === "createdAt" ? "createdAt" : "modifiedAt";
}

function readLegacyWorkspaceSplit() {
  const value = Number(safeStorageGet(WORKSPACE_SPLIT_STORAGE_KEY));
  return isWorkspaceSplit(value) ? value : DEFAULT_BACKUP_PREFERENCES.workspaceSplit;
}

function isTimeDimension(value: unknown): value is TimeDimension {
  return value === "modifiedAt" || value === "createdAt";
}

function isWorkspaceSplit(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 32 && value <= 68;
}

function isShortcut(value: unknown): value is string {
  return typeof value === "string" && /^(?=.{3,64}$)(?:(?:Ctrl|Alt|Shift|Super)\+)+(?:[A-Z0-9]|F(?:[1-9]|1\d|2[0-4]))$/.test(value);
}

function isScanSchedule(value: unknown): value is ScanSchedule {
  if (!value || typeof value !== "object") return false;
  const schedule = value as Record<string, unknown>;
  if (schedule.enabled === false) return Object.keys(schedule).length === 1;
  if (schedule.enabled !== true) return false;
  if (schedule.mode === "daily") {
    return typeof schedule.localTime === "string"
      && /^([01]\d|2[0-3]):[0-5]\d$/.test(schedule.localTime)
      && Object.keys(schedule).length === 3;
  }
  return schedule.mode === "interval"
    && (schedule.intervalHours === 6 || schedule.intervalHours === 12 || schedule.intervalHours === 24)
    && Object.keys(schedule).length === 3;
}

function safeStorageGet(key: string) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeStorageSet(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Preferences remain active for the current session when storage is unavailable.
  }
}
