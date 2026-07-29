import { open, save } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";

import type { ShortcutRegistrationState } from "../../domain/preferences";
import { commandClient } from "../../lib/commandClient";
import { ensureNotificationPermission } from "../../lib/notificationPermission";
import { AppearanceSettings } from "./AppearanceSettings";
import { ProductivitySettings } from "./ProductivitySettings";
import { readPreferences, updatePreferences, writePreferences } from "./productivityPreference";
import type { AppTheme } from "./themePreference";

const JSON_FILTER = [{ name: "资料索引备份", extensions: ["json"] }];

interface BackupSettingsProps {
  onRestored: () => void;
  onThemeChange: (theme: AppTheme) => void;
  theme: AppTheme;
}

export function BackupSettings({ onRestored, onThemeChange, theme }: BackupSettingsProps) {
  const [busy, setBusy] = useState<"export" | "restore">();
  const [feedback, setFeedback] = useState<{ type: "success" | "error"; message: string }>();
  const [restorePath, setRestorePath] = useState<string>();
  const [shortcut, setShortcut] = useState(() => readPreferences().globalSearchShortcut);
  const [shortcutState, setShortcutState] = useState<ShortcutRegistrationState>();
  const [productivityRevision, setProductivityRevision] = useState(0);

  useEffect(() => {
    void commandClient.getShortcutState().then((result) => {
      if (result.ok) setShortcutState(result.data);
    });
  }, []);

  async function registerShortcut() {
    const result = await commandClient.updateGlobalShortcut(shortcut.trim());
    if (!result.ok) {
      setFeedback({ type: "error", message: "无法更新全局搜索快捷键。" });
      return;
    }
    setShortcutState(result.data);
    if (result.data.status === "registered" && result.data.registeredShortcut === shortcut.trim()) {
      updatePreferences({ globalSearchShortcut: shortcut.trim() });
    }
  }

  async function exportBackup() {
    setFeedback(undefined);
    let path: string | null;
    try {
      path = await save({
        title: "导出资料索引备份",
        defaultPath: "document-index-backup.json",
        filters: JSON_FILTER,
      });
    } catch {
      setFeedback({ type: "error", message: "无法打开系统保存窗口。" });
      return;
    }
    if (!path) return;
    setBusy("export");
    setFeedback(undefined);
    const result = await commandClient.exportIndexBackup(path, { ...readPreferences(), theme });
    setFeedback(result.ok
      ? { type: "success", message: `备份已导出，包含 ${result.data.documentCount} 条文档元数据。` }
      : { type: "error", message: result.error.message });
    setBusy(undefined);
  }

  async function restoreBackup() {
    setFeedback(undefined);
    let path: string | string[] | null;
    try {
      path = await open({
        title: "恢复资料索引备份",
        directory: false,
        multiple: false,
        filters: JSON_FILTER,
      });
    } catch {
      setFeedback({ type: "error", message: "无法打开系统文件选择窗口。" });
      return;
    }
    if (typeof path !== "string") return;
    setRestorePath(path);
  }

  async function confirmRestore() {
    if (!restorePath) return;
    setBusy("restore");
    try {
      const result = await commandClient.restoreIndexBackup(restorePath);
      if (result.ok) {
        const currentPreferences = readPreferences();
        const effectivePreferences = { ...result.data.preferences };
        const warnings: string[] = [];
        const shortcutResult = await commandClient.updateGlobalShortcut(effectivePreferences.globalSearchShortcut);
        if (shortcutResult.ok) setShortcutState(shortcutResult.data);
        if (shortcutResult.ok && shortcutResult.data.registeredShortcut) {
          effectivePreferences.globalSearchShortcut = shortcutResult.data.registeredShortcut;
          if (shortcutResult.data.status === "conflict") warnings.push("全局快捷键保持当前注册值");
        } else {
          effectivePreferences.globalSearchShortcut = currentPreferences.globalSearchShortcut;
          warnings.push("全局快捷键保持当前设置");
        }
        setShortcut(effectivePreferences.globalSearchShortcut);
        const trayResult = await commandClient.configureCloseToTray(effectivePreferences.closeToTray);
        if (trayResult.ok) effectivePreferences.closeToTray = trayResult.data;
        else {
          effectivePreferences.closeToTray = currentPreferences.closeToTray;
          warnings.push("关闭到托盘保持当前设置");
        }
        const notificationsEnabled = effectivePreferences.notificationsEnabled
          && await ensureNotificationPermission() === "granted";
        const scheduleResult = await commandClient.configureScheduledScan(
          effectivePreferences.scanSchedule,
          notificationsEnabled,
        );
        if (scheduleResult.ok) effectivePreferences.notificationsEnabled = scheduleResult.data.notificationsEnabled;
        else {
          effectivePreferences.scanSchedule = currentPreferences.scanSchedule;
          effectivePreferences.notificationsEnabled = currentPreferences.notificationsEnabled;
          warnings.push("扫描计划与通知保持当前设置");
        }
        const autostartResult = await commandClient.configureAutostart(effectivePreferences.autostartEnabled);
        if (autostartResult.ok) {
          effectivePreferences.autostartEnabled = autostartResult.data.enabled;
          if (autostartResult.data.lastError) warnings.push("开机自启保持系统实际状态");
        } else {
          effectivePreferences.autostartEnabled = currentPreferences.autostartEnabled;
          warnings.push("开机自启保持当前设置");
        }
        writePreferences(effectivePreferences);
        setProductivityRevision((current) => current + 1);
        onThemeChange(effectivePreferences.theme);
        const warningMessage = warnings.length > 0 ? ` ${warnings.join("；")}。` : "";
        setFeedback({
          type: "success",
          message: `索引已恢复，已重新校验 ${result.data.sourceCount} 个索引位置。${warningMessage}`,
        });
        setRestorePath(undefined);
        onRestored();
      } else {
        setFeedback({ type: "error", message: result.error.message });
      }
    } finally {
      setBusy(undefined);
    }
  }

  return (
    <div className="backup-settings">
      <header className="backup-settings-header">
        <div>
          <p className="eyebrow">资料台账 / 05</p>
          <h2 id="workspace-title">调整资料索引偏好</h2>
          <p>备份保存索引源、主题关系、文档元数据、人工归组规则、扩展名规则和界面偏好。</p>
        </div>
        <span className="local-badge">JSON / 本机文件</span>
      </header>
      {feedback && <p className={`backup-feedback backup-feedback-${feedback.type}`} role="status">{feedback.message}</p>}
      <AppearanceSettings onThemeChange={onThemeChange} theme={theme} />
      <ProductivitySettings key={productivityRevision} />
      <section className="backup-section" aria-labelledby="shortcut-title">
        <div className="backup-section-heading">
          <div>
            <p className="eyebrow">桌面操作</p>
            <h3 id="shortcut-title">全局搜索快捷键</h3>
          </div>
          <span>{shortcutState?.status === "conflict" ? "快捷键冲突" : shortcutState?.status === "registered" ? "已注册" : "等待注册"}</span>
        </div>
        <p className="backup-description">在其他窗口工作时也可唤起资料索引，并直接聚焦搜索框。</p>
        <div className="backup-actions">
          <label>
            <span>组合键</span>
            <input aria-label="全局搜索快捷键" onChange={(event) => setShortcut(event.target.value)} value={shortcut} />
          </label>
          <button onClick={() => void registerShortcut()} type="button">应用快捷键</button>
        </div>
        {shortcutState?.status === "conflict" && <p role="alert">“{shortcutState.requestedShortcut}”已被其他应用占用，当前快捷键保持为“{shortcutState.registeredShortcut ?? "未注册"}”。</p>}
      </section>
      <section className="backup-section" aria-labelledby="backup-title">
        <div className="backup-section-heading">
          <div>
            <p className="eyebrow">本地数据</p>
            <h3 id="backup-title">索引配置备份与恢复</h3>
          </div>
          <span>VERSION 1</span>
        </div>
        <p className="backup-description">备份文件排除文档正文、预览内容、原始文件、扫描历史、错误记录和整理建议。恢复会整套替换当前索引配置，并重新检查本地路径。</p>
        <div className="backup-actions">
          <button disabled={busy !== undefined} onClick={() => void exportBackup()} type="button">
            {busy === "export" ? "正在导出" : "导出备份"}
          </button>
          <button disabled={busy !== undefined} onClick={() => void restoreBackup()} type="button">
            {busy === "restore" ? "正在恢复" : "从备份恢复"}
          </button>
        </div>
        {restorePath && (
          <div className="backup-confirmation" role="alert">
            <strong>确认替换当前索引配置</strong>
            <p>将恢复所选备份，并整套替换当前索引源、主题关系和人工归组规则。</p>
            <code>{restorePath}</code>
            <div className="backup-actions">
              <button disabled={busy !== undefined} onClick={() => setRestorePath(undefined)} type="button">取消恢复</button>
              <button disabled={busy !== undefined} onClick={() => void confirmRestore()} type="button">
                {busy === "restore" ? "正在恢复" : "确认替换并恢复"}
              </button>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
