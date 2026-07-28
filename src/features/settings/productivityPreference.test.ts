import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  DEFAULT_BACKUP_PREFERENCES,
  PREFERENCES_STORAGE_KEY,
  readPreferences,
  updatePreferences,
  writePreferences,
} from "./productivityPreference";

describe("productivityPreference", () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
    vi.restoreAllMocks();
  });

  it("uses closed scheduling and autostart defaults", () => {
    expect(readPreferences()).toEqual(DEFAULT_BACKUP_PREFERENCES);
  });

  it("migrates legacy time and split preferences", () => {
    window.localStorage.setItem("document-index.default-time-dimension", "createdAt");
    window.localStorage.setItem("document-index.workspace-split", "58");

    expect(readPreferences()).toMatchObject({
      defaultTimeDimension: "createdAt",
      workspaceSplit: 58,
      globalSearchShortcut: "Ctrl+Shift+F",
      scanSchedule: { enabled: false },
    });
  });

  it("round-trips valid enhanced preferences and ignores invalid stored fields", () => {
    writePreferences({
      ...DEFAULT_BACKUP_PREFERENCES,
      globalSearchShortcut: "Ctrl+Alt+F",
      closeToTray: false,
      scanSchedule: { enabled: true, mode: "daily", localTime: "08:30" },
      notificationsEnabled: false,
      autostartEnabled: true,
    });
    expect(readPreferences()).toMatchObject({
      globalSearchShortcut: "Ctrl+Alt+F",
      closeToTray: false,
      scanSchedule: { enabled: true, mode: "daily", localTime: "08:30" },
      notificationsEnabled: false,
      autostartEnabled: true,
    });

    window.localStorage.setItem(PREFERENCES_STORAGE_KEY, JSON.stringify({
      globalSearchShortcut: "invalid",
      scanSchedule: { enabled: true, mode: "interval", intervalHours: 5 },
    }));
    expect(readPreferences()).toMatchObject({
      globalSearchShortcut: "Ctrl+Shift+F",
      scanSchedule: { enabled: false },
    });
  });

  it("updates one preference while preserving the remaining values", () => {
    updatePreferences({ workspaceSplit: 55 });
    const result = updatePreferences({ autostartEnabled: true });

    expect(result.workspaceSplit).toBe(55);
    expect(result.autostartEnabled).toBe(true);
  });
});
