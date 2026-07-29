import { useEffect, useRef, useState } from "react";

import type { DesktopAutomationState, ScanSchedule } from "../../domain/preferences";
import { commandClient } from "../../lib/commandClient";
import { ensureNotificationPermission } from "../../lib/notificationPermission";
import { readPreferences, updatePreferences } from "./productivityPreference";

type ScheduleMode = "daily" | "interval";

export function ProductivitySettings() {
  const initialPreferences = readPreferences();
  const initialSchedule = initialPreferences.scanSchedule;
  const [enabled, setEnabled] = useState(initialSchedule.enabled);
  const [mode, setMode] = useState<ScheduleMode>(initialSchedule.enabled ? initialSchedule.mode : "daily");
  const [localTime, setLocalTime] = useState(initialSchedule.enabled && initialSchedule.mode === "daily" ? initialSchedule.localTime : "09:00");
  const [intervalHours, setIntervalHours] = useState<6 | 12 | 24>(initialSchedule.enabled && initialSchedule.mode === "interval" ? initialSchedule.intervalHours : 12);
  const [notificationsEnabled, setNotificationsEnabled] = useState(initialPreferences.notificationsEnabled);
  const [closeToTray, setCloseToTray] = useState(initialPreferences.closeToTray);
  const [autostartEnabled, setAutostartEnabled] = useState(initialPreferences.autostartEnabled);
  const [runtimeState, setRuntimeState] = useState<DesktopAutomationState>();
  const [feedback, setFeedback] = useState<string>();
  const [desktopFeedback, setDesktopFeedback] = useState<string>();
  const autostartRequestRevision = useRef(0);

  useEffect(() => {
    void commandClient.getScheduledScanState().then((result) => {
      if (result.ok) setRuntimeState(result.data);
    });
    const requestRevision = ++autostartRequestRevision.current;
    void commandClient.getAutostartState().then((result) => {
      if (requestRevision !== autostartRequestRevision.current) return;
      if (!result.ok) {
        setDesktopFeedback(result.error.message);
        return;
      }
      setAutostartEnabled(result.data.enabled);
      if (initialPreferences.autostartEnabled !== result.data.enabled) {
        updatePreferences({ autostartEnabled: result.data.enabled });
      }
      if (result.data.lastError) setDesktopFeedback(result.data.lastError);
    });
  }, []);

  function scheduleValue(): ScanSchedule {
    if (!enabled) return { enabled: false };
    return mode === "daily"
      ? { enabled: true, mode, localTime }
      : { enabled: true, mode, intervalHours };
  }

  async function applySettings() {
    setFeedback(undefined);
    let nextNotificationsEnabled = notificationsEnabled;
    let permissionFeedback: string | undefined;
    if (notificationsEnabled) {
      const permission = await ensureNotificationPermission();
      if (permission !== "granted") {
        nextNotificationsEnabled = false;
        setNotificationsEnabled(false);
        permissionFeedback = "系统通知权限未授予，扫描计划仍会正常运行。";
      }
    }
    const schedule = scheduleValue();
    const result = await commandClient.configureScheduledScan(schedule, nextNotificationsEnabled);
    if (!result.ok) {
      setFeedback(result.error.message);
      return;
    }
    updatePreferences({ scanSchedule: schedule, notificationsEnabled: nextNotificationsEnabled });
    setRuntimeState(result.data);
    setFeedback(permissionFeedback ?? "扫描计划设置已应用。");
  }

  async function applyDesktopSettings() {
    const requestRevision = ++autostartRequestRevision.current;
    setDesktopFeedback(undefined);
    const trayResult = await commandClient.configureCloseToTray(closeToTray);
    if (!trayResult.ok) {
      setDesktopFeedback("无法更新关闭到托盘设置。");
      return;
    }
    const autostartResult = await commandClient.configureAutostart(autostartEnabled);
    if (requestRevision !== autostartRequestRevision.current) return;
    if (!autostartResult.ok) {
      updatePreferences({ closeToTray: trayResult.data });
      setDesktopFeedback(autostartResult.error.message);
      return;
    }
    setCloseToTray(trayResult.data);
    setAutostartEnabled(autostartResult.data.enabled);
    updatePreferences({
      closeToTray: trayResult.data,
      autostartEnabled: autostartResult.data.enabled,
    });
    setDesktopFeedback(autostartResult.data.lastError ?? "桌面启动设置已应用。");
  }

  return (
    <>
      <section className="backup-section" aria-labelledby="scan-schedule-title">
      <div className="backup-section-heading">
        <div>
          <p className="eyebrow">自动维护</p>
          <h3 id="scan-schedule-title">计划扫描与通知</h3>
        </div>
        <span>{enabled ? "计划已启用" : "计划已关闭"}</span>
      </div>
      <p className="backup-description">按本机时间自动扫描已启用的索引位置。扫描繁忙时跳过当次计划，并继续计算下一次运行时间。</p>
      <div className="productivity-grid">
        <label className="toggle-field">
          <input checked={enabled} onChange={(event) => setEnabled(event.target.checked)} type="checkbox" />
          <span>启用计划扫描</span>
        </label>
        <label>
          <span>计划方式</span>
          <select disabled={!enabled} onChange={(event) => setMode(event.target.value as ScheduleMode)} value={mode}>
            <option value="daily">每天指定时间</option>
            <option value="interval">固定间隔</option>
          </select>
        </label>
        {mode === "daily" ? (
          <label>
            <span>本机时间</span>
            <input disabled={!enabled} onChange={(event) => setLocalTime(event.target.value)} type="time" value={localTime} />
          </label>
        ) : (
          <label>
            <span>扫描间隔</span>
            <select disabled={!enabled} onChange={(event) => setIntervalHours(Number(event.target.value) as 6 | 12 | 24)} value={intervalHours}>
              <option value={6}>每 6 小时</option>
              <option value={12}>每 12 小时</option>
              <option value={24}>每 24 小时</option>
            </select>
          </label>
        )}
        <label className="toggle-field">
          <input checked={notificationsEnabled} onChange={(event) => setNotificationsEnabled(event.target.checked)} type="checkbox" />
          <span>扫描结束后发送系统通知</span>
        </label>
      </div>
      <div className="schedule-status" aria-live="polite">
        <span>下次扫描：{formatScheduledTime(runtimeState?.nextScheduledScanAt)}</span>
        {runtimeState?.lastSkippedReason && <span>{runtimeState.lastSkippedReason}</span>}
        {runtimeState?.lastNotificationError && <span>{runtimeState.lastNotificationError}</span>}
      </div>
      <div className="backup-actions">
        <button onClick={() => void applySettings()} type="button">应用扫描计划</button>
      </div>
      {feedback && <p role="status">{feedback}</p>}
      </section>
      <section className="backup-section" aria-labelledby="desktop-startup-title">
        <div className="backup-section-heading">
          <div>
            <p className="eyebrow">桌面启动</p>
            <h3 id="desktop-startup-title">登录启动与窗口关闭</h3>
          </div>
          <span>{autostartEnabled ? "自启已启用" : "自启已关闭"}</span>
        </div>
        <p className="backup-description">可在登录 Windows 后隐藏主窗口并驻留托盘，也可决定关闭主窗口时是否继续后台索引。</p>
        <div className="productivity-grid">
          <label className="toggle-field">
            <input checked={autostartEnabled} onChange={(event) => setAutostartEnabled(event.target.checked)} type="checkbox" />
            <span>登录 Windows 后自动启动</span>
          </label>
          <label className="toggle-field">
            <input checked={closeToTray} onChange={(event) => setCloseToTray(event.target.checked)} type="checkbox" />
            <span>关闭主窗口时最小化到托盘</span>
          </label>
        </div>
        <div className="backup-actions">
          <button onClick={() => void applyDesktopSettings()} type="button">应用桌面启动设置</button>
        </div>
        {desktopFeedback && <p role="status">{desktopFeedback}</p>}
      </section>
    </>
  );
}

function formatScheduledTime(value?: string) {
  if (!value) return "未安排";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? "未安排" : date.toLocaleString();
}
