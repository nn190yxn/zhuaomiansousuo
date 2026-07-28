import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ensureNotificationPermission, isNotificationPermissionGranted } from "./notificationPermission";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

describe("notificationPermission", () => {
  const requestPermission = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal("Notification", { permission: "default", requestPermission });
  });

  it("uses an existing permission without requesting it again", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(true);

    await expect(ensureNotificationPermission()).resolves.toBe("granted");
    expect(invoke).toHaveBeenCalledOnce();
  });

  it("requests permission when the current permission is absent", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(false);
    requestPermission.mockResolvedValueOnce("denied");

    await expect(ensureNotificationPermission()).resolves.toBe("denied");
    expect(requestPermission).toHaveBeenCalledOnce();
  });

  it("treats plugin failures as an unavailable permission", async () => {
    vi.mocked(invoke).mockRejectedValue(new Error("unavailable"));

    await expect(isNotificationPermissionGranted()).resolves.toBe(false);
  });
});
