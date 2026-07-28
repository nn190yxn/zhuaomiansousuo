import { invoke } from "@tauri-apps/api/core";

export type NotificationPermission = "granted" | "denied";

export async function isNotificationPermissionGranted(): Promise<boolean> {
  try {
    return await invoke<boolean>("plugin:notification|is_permission_granted");
  } catch {
    return false;
  }
}

export async function ensureNotificationPermission(): Promise<NotificationPermission> {
  if (await isNotificationPermissionGranted()) return "granted";
  try {
    const permission = await window.Notification.requestPermission();
    return permission === "granted" ? "granted" : "denied";
  } catch {
    return "denied";
  }
}
