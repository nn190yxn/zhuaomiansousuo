import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { commandClient } from "../../lib/commandClient";
import { ensureNotificationPermission } from "../../lib/notificationPermission";
import { ProductivitySettings } from "./ProductivitySettings";

vi.mock("../../lib/commandClient", () => ({
  commandClient: {
    getScheduledScanState: vi.fn(),
    configureScheduledScan: vi.fn(),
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
});
