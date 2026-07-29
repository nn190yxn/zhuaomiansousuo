import { open, save } from "@tauri-apps/plugin-dialog";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { commandClient } from "../../lib/commandClient";
import { BackupSettings } from "./BackupSettings";

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("../../lib/notificationPermission", () => ({
  ensureNotificationPermission: vi.fn().mockResolvedValue("granted"),
}));
vi.mock("../../lib/commandClient", () => ({
  commandClient: {
    exportIndexBackup: vi.fn(),
    restoreIndexBackup: vi.fn(),
    getShortcutState: vi.fn().mockResolvedValue({
      ok: true,
      data: { status: "registered", registeredShortcut: "Ctrl+Shift+F", requestedShortcut: "Ctrl+Shift+F" },
      version: 0,
    }),
    updateGlobalShortcut: vi.fn().mockResolvedValue({
      ok: true,
      data: { status: "registered", registeredShortcut: "Ctrl+Shift+F", requestedShortcut: "Ctrl+Shift+F" },
      version: 0,
    }),
    getScheduledScanState: vi.fn().mockResolvedValue({
      ok: true,
      data: { notificationsEnabled: false },
      version: 0,
    }),
    configureScheduledScan: vi.fn().mockResolvedValue({
      ok: true,
      data: { notificationsEnabled: false },
      version: 0,
    }),
    getAutostartState: vi.fn().mockResolvedValue({
      ok: true,
      data: { enabled: false },
      version: 0,
    }),
    configureAutostart: vi.fn().mockImplementation(async (enabled: boolean) => ({
      ok: true as const,
      data: { enabled },
      version: 0,
    })),
    configureCloseToTray: vi.fn().mockImplementation(async (enabled: boolean) => ({
      ok: true as const,
      data: enabled,
      version: 0,
    })),
  },
}));

describe("BackupSettings", () => {
  const appearanceProps = {
    onThemeChange: vi.fn(),
    theme: "parchment" as const,
  };

  beforeEach(() => {
    vi.clearAllMocks();
    window.localStorage.clear();
  });

  it("exports the current preferences to a path selected by the native save dialog", async () => {
    window.localStorage.setItem("document-index.default-time-dimension", "createdAt");
    window.localStorage.setItem("document-index.workspace-split", "56");
    vi.mocked(save).mockResolvedValue("C:\\Backups\\index.json");
    vi.mocked(commandClient.exportIndexBackup).mockResolvedValue({
      ok: true,
      data: { sourceCount: 2, topicCount: 4, documentCount: 8 },
      version: 3,
    });

    render(<BackupSettings {...appearanceProps} onRestored={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "导出备份" }));

    await waitFor(() => expect(commandClient.exportIndexBackup).toHaveBeenCalledWith(
      "C:\\Backups\\index.json",
      {
        defaultTimeDimension: "createdAt",
        theme: "parchment",
        workspaceSplit: 56,
        globalSearchShortcut: "Ctrl+Shift+F",
        closeToTray: true,
        scanSchedule: { enabled: false },
        notificationsEnabled: true,
        autostartEnabled: false,
      },
    ));
    expect(await screen.findByText("备份已导出，包含 8 条文档元数据。")).toBeInTheDocument();
  });

  it("restores preferences to localStorage and refreshes authoritative application data", async () => {
    const onRestored = vi.fn();
    vi.mocked(open).mockResolvedValue("C:\\Backups\\index.json");
    vi.mocked(commandClient.restoreIndexBackup).mockResolvedValue({
      ok: true,
      data: {
        preferences: {
          defaultTimeDimension: "createdAt",
          theme: "minimal",
          workspaceSplit: 61,
          globalSearchShortcut: "Ctrl+Alt+F",
          closeToTray: false,
          scanSchedule: { enabled: true, mode: "interval", intervalHours: 12 },
          notificationsEnabled: false,
          autostartEnabled: true,
        },
        sourceCount: 1,
        topicCount: 2,
        documentCount: 3,
      },
      version: 3,
    });

    render(<BackupSettings {...appearanceProps} onRestored={onRestored} />);
    fireEvent.click(screen.getByRole("button", { name: "从备份恢复" }));
    await screen.findByRole("button", { name: "确认替换并恢复" });
    expect(commandClient.restoreIndexBackup).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "确认替换并恢复" }));

    await screen.findByText("索引已恢复，已重新校验 1 个索引位置。");
    expect(window.localStorage.getItem("document-index.default-time-dimension")).toBe("createdAt");
    expect(window.localStorage.getItem("document-index.workspace-split")).toBe("61");
    expect(appearanceProps.onThemeChange).toHaveBeenCalledWith("minimal");
    expect(onRestored).toHaveBeenCalledOnce();
    expect(vi.mocked(commandClient.updateGlobalShortcut).mock.invocationCallOrder[0])
      .toBeLessThan(vi.mocked(commandClient.configureCloseToTray).mock.invocationCallOrder[0]);
    expect(vi.mocked(commandClient.configureCloseToTray).mock.invocationCallOrder[0])
      .toBeLessThan(vi.mocked(commandClient.configureScheduledScan).mock.invocationCallOrder[0]);
    expect(vi.mocked(commandClient.configureScheduledScan).mock.invocationCallOrder[0])
      .toBeLessThan(vi.mocked(commandClient.configureAutostart).mock.invocationCallOrder[0]);
  });

  it("leaves the current index unchanged when backup validation fails", async () => {
    vi.mocked(open).mockResolvedValue("C:\\Backups\\broken.json");
    vi.mocked(commandClient.restoreIndexBackup).mockResolvedValue({
      ok: false,
      error: { code: "INVALID_INPUT", message: "备份文件无效。", field: "backup" },
    });
    const onRestored = vi.fn();

    render(<BackupSettings {...appearanceProps} onRestored={onRestored} />);
    fireEvent.click(screen.getByRole("button", { name: "从备份恢复" }));
    fireEvent.click(await screen.findByRole("button", { name: "确认替换并恢复" }));

    expect(await screen.findByText("备份文件无效。")).toBeInTheDocument();
    expect(onRestored).not.toHaveBeenCalled();
    expect(window.localStorage.length).toBe(0);
  });

  it("shows a stable conflict while preserving the registered shortcut", async () => {
    vi.mocked(commandClient.updateGlobalShortcut).mockResolvedValueOnce({
      ok: true,
      data: { status: "conflict", registeredShortcut: "Ctrl+Shift+F", requestedShortcut: "Ctrl+Alt+F" },
      version: 0,
    });
    render(<BackupSettings {...appearanceProps} onRestored={vi.fn()} />);

    fireEvent.change(screen.getByRole("textbox", { name: "全局搜索快捷键" }), { target: { value: "Ctrl+Alt+F" } });
    fireEvent.click(screen.getByRole("button", { name: "应用快捷键" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Ctrl+Alt+F");
    expect(screen.getByRole("alert")).toHaveTextContent("Ctrl+Shift+F");
    expect(readStoredShortcut()).toBe("Ctrl+Shift+F");
  });
});

function readStoredShortcut() {
  const value = window.localStorage.getItem("document-index.preferences");
  return value ? JSON.parse(value).globalSearchShortcut : "Ctrl+Shift+F";
}
