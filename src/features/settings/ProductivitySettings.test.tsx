import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { commandClient } from "../../lib/commandClient";
import { ensureNotificationPermission } from "../../lib/notificationPermission";
import { ProductivitySettings } from "./ProductivitySettings";

vi.mock("../../lib/commandClient", () => ({
  commandClient: {
    getScheduledScanState: vi.fn(),
    configureScheduledScan: vi.fn(),
    getAutostartState: vi.fn(),
    configureAutostart: vi.fn(),
    configureCloseToTray: vi.fn(),
  },
}));
vi.mock("../../lib/notificationPermission", () => ({ ensureNotificationPermission: vi.fn() }));

describe("ProductivitySettings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.localStorage.clear();
    vi.mocked(commandClient.getScheduledScanState).mockResolvedValue({
      ok: true,
      data: { notificationsEnabled: false },
      version: 0,
    });
    vi.mocked(commandClient.configureScheduledScan).mockResolvedValue({
      ok: true,
      data: { nextScheduledScanAt: "2026-07-29T09:00:00Z", notificationsEnabled: true },
      version: 0,
    });
    vi.mocked(commandClient.getAutostartState).mockResolvedValue({
      ok: true,
      data: { enabled: false },
      version: 0,
    });
    vi.mocked(commandClient.configureAutostart).mockResolvedValue({
      ok: true,
      data: { enabled: true },
      version: 0,
    });
    vi.mocked(commandClient.configureCloseToTray).mockResolvedValue({
      ok: true,
      data: false,
      version: 0,
    });
    vi.mocked(ensureNotificationPermission).mockResolvedValue("granted");
  });

  it("applies and persists a daily scan schedule", async () => {
    render(<ProductivitySettings />);
    fireEvent.click(screen.getByRole("checkbox", { name: "启用计划扫描" }));
    fireEvent.change(screen.getByLabelText("本机时间"), { target: { value: "08:30" } });
    fireEvent.click(screen.getByRole("button", { name: "应用扫描计划" }));

    await waitFor(() => expect(commandClient.configureScheduledScan).toHaveBeenCalledWith(
      { enabled: true, mode: "daily", localTime: "08:30" },
      true,
    ));
    expect(await screen.findByText("扫描计划设置已应用。")).toBeInTheDocument();
    expect(JSON.parse(window.localStorage.getItem("document-index.preferences") ?? "{}").scanSchedule)
      .toEqual({ enabled: true, mode: "daily", localTime: "08:30" });
  });

  it("keeps scheduling active when notification permission is denied", async () => {
    vi.mocked(ensureNotificationPermission).mockResolvedValue("denied");
    render(<ProductivitySettings />);
    fireEvent.click(screen.getByRole("checkbox", { name: "启用计划扫描" }));
    fireEvent.click(screen.getByRole("button", { name: "应用扫描计划" }));

    await waitFor(() => expect(commandClient.configureScheduledScan).toHaveBeenCalledWith(
      { enabled: true, mode: "daily", localTime: "09:00" },
      false,
    ));
    expect(await screen.findByText("系统通知权限未授予，扫描计划仍会正常运行。")).toBeInTheDocument();
  });

  it("persists authoritative desktop startup settings", async () => {
    render(<ProductivitySettings />);
    const autostart = await screen.findByRole("checkbox", { name: "登录 Windows 后自动启动" });
    const closeToTray = screen.getByRole("checkbox", { name: "关闭主窗口时最小化到托盘" });
    fireEvent.click(autostart);
    fireEvent.click(closeToTray);
    fireEvent.click(screen.getByRole("button", { name: "应用桌面启动设置" }));

    await waitFor(() => expect(commandClient.configureAutostart).toHaveBeenCalledWith(true));
    expect(commandClient.configureCloseToTray).toHaveBeenCalledWith(false);
    expect(JSON.parse(window.localStorage.getItem("document-index.preferences") ?? "{}")).toEqual(
      expect.objectContaining({ autostartEnabled: true, closeToTray: false }),
    );
  });

  it("restores the actual autostart state after a rejected update", async () => {
    vi.mocked(commandClient.configureAutostart).mockResolvedValue({
      ok: true,
      data: {
        enabled: false,
        lastError: "系统拒绝修改开机自启设置，已恢复系统中的实际状态。",
      },
      version: 0,
    });
    render(<ProductivitySettings />);
    const autostart = await screen.findByRole("checkbox", { name: "登录 Windows 后自动启动" });
    fireEvent.click(autostart);
    fireEvent.click(screen.getByRole("button", { name: "应用桌面启动设置" }));

    expect(await screen.findByText("系统拒绝修改开机自启设置，已恢复系统中的实际状态。")).toBeInTheDocument();
    expect(autostart).not.toBeChecked();
  });

  it("ignores an initial autostart read that completes after a newer update", async () => {
    let resolveInitialRead!: (result: Awaited<ReturnType<typeof commandClient.getAutostartState>>) => void;
    vi.mocked(commandClient.getAutostartState).mockReturnValue(new Promise((resolve) => {
      resolveInitialRead = resolve;
    }));
    render(<ProductivitySettings />);
    const autostart = screen.getByRole("checkbox", { name: "登录 Windows 后自动启动" });
    fireEvent.click(autostart);
    fireEvent.click(screen.getByRole("button", { name: "应用桌面启动设置" }));
    await waitFor(() => expect(commandClient.configureAutostart).toHaveBeenCalledWith(true));

    await act(async () => resolveInitialRead({ ok: true, data: { enabled: false }, version: 0 }));

    expect(autostart).toBeChecked();
    expect(JSON.parse(window.localStorage.getItem("document-index.preferences") ?? "{}").autostartEnabled).toBe(true);
  });
});
