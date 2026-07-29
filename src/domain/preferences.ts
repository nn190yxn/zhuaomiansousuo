import type { AppTheme } from "../features/settings/themePreference";

export type TimeDimension = "modifiedAt" | "createdAt";

export type ScanSchedule =
  | { enabled: false }
  | { enabled: true; mode: "daily"; localTime: string }
  | { enabled: true; mode: "interval"; intervalHours: 6 | 12 | 24 };

export interface ProductivityPreferences {
  globalSearchShortcut: string;
  closeToTray: boolean;
  scanSchedule: ScanSchedule;
  notificationsEnabled: boolean;
  autostartEnabled: boolean;
}

export interface BackupPreferences extends ProductivityPreferences {
  defaultTimeDimension: TimeDimension;
  theme: AppTheme;
  workspaceSplit: number;
}

export type ShortcutRegistrationStatus = "unregistered" | "registered" | "conflict";
export type NotificationPermissionStatus = "unknown" | "granted" | "denied";

export interface DesktopIntegrationState {
  shortcutStatus: ShortcutRegistrationStatus;
  registeredShortcut?: string;
  notificationPermission: NotificationPermissionStatus;
  autostartEnabled: boolean;
  nextScheduledScanAt?: string;
}

export interface ShortcutRegistrationState {
  status: ShortcutRegistrationStatus;
  registeredShortcut?: string;
  requestedShortcut: string;
}

export interface AutostartState {
  enabled: boolean;
  lastError?: string;
}

export interface DesktopAutomationState {
  nextScheduledScanAt?: string;
  lastSkippedReason?: string;
  notificationsEnabled: boolean;
  lastNotificationError?: string;
}
