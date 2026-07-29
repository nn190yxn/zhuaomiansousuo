import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";

import type { BatchOperationFailure, ComparisonSession, DocumentSummary, SortField, TopicDetail } from "../../domain/models";
import { commandClient, RECYCLE_CONFIRMATION_TOKEN } from "../../lib/commandClient";
import { ComparisonPanel } from "../comparison/ComparisonPanel";
import { readPreferences, updatePreferences } from "../settings/productivityPreference";

const CSV_FILTER = [{ name: "文档元数据", extensions: ["csv"] }];

interface TopicDetailPanelProps {
  dismissConfirmationRevision?: number;
  dismissComparisonRevision?: number;
  onConfirmationChange?: (open: boolean) => void;
  onComparisonChange?: (open: boolean) => void;
  topicId: string;
  onTopicUpdated: () => void;
  onPreviewDocument?: (document?: DocumentSummary) => void;
  previewDocumentId?: string;
}

export function TopicDetailPanel({ dismissConfirmationRevision = 0, dismissComparisonRevision = 0, onConfirmationChange, onComparisonChange, topicId, onTopicUpdated, onPreviewDocument, previewDocumentId }: TopicDetailPanelProps) {
  const [sortBy, setSortBy] = useState<SortField>(readTimeDimension);
  const [detail, setDetail] = useState<TopicDetail>();
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [confirmationIds, setConfirmationIds] = useState<string[]>([]);
  const [confirmationKind, setConfirmationKind] = useState<"recycle" | "reveal">("recycle");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [notice, setNotice] = useState<string>();
  const [batchFailures, setBatchFailures] = useState<BatchOperationFailure[]>([]);
  const [reloadToken, setReloadToken] = useState(0);
  const [comparisonSession, setComparisonSession] = useState<ComparisonSession>();
  const [comparisonLoading, setComparisonLoading] = useState(false);
  const [comparisonError, setComparisonError] = useState<string>();
  const comparisonSessionId = useRef<string | undefined>(undefined);
  const comparisonDocumentIds = useRef<readonly [string, string] | undefined>(undefined);
  const comparisonRequestRevision = useRef(0);
  const comparisonPreviewDocumentId = useRef<string | undefined>(undefined);

  const sortDirection = sortBy === "fileName" ? "asc" : "desc";

  useEffect(() => {
    closeComparison();
    setSelectedIds([]);
    setConfirmationIds([]);
    onConfirmationChange?.(false);
    setNotice(undefined);
    setBatchFailures([]);
  }, [topicId]);

  useEffect(() => {
    setConfirmationIds([]);
  }, [dismissConfirmationRevision]);

  useEffect(() => {
    if (dismissComparisonRevision > 0) closeComparison();
  }, [dismissComparisonRevision]);

  useEffect(() => () => {
    comparisonRequestRevision.current += 1;
    const sessionId = comparisonSessionId.current;
    comparisonSessionId.current = undefined;
    comparisonDocumentIds.current = undefined;
    if (sessionId) void commandClient.closeComparisonSession(sessionId);
    onComparisonChange?.(false);
    if (comparisonPreviewDocumentId.current) onPreviewDocument?.(undefined);
  }, []);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(undefined);
    void commandClient.getTopicDetail(topicId, sortBy, sortDirection).then((result) => {
      if (!active) return;
      if (result.ok) {
        setDetail(result.data);
        const documentIds = new Set(result.data.documents.map((document) => document.id));
        const availableIds = new Set(result.data.documents
          .filter((document) => document.availability === "available")
          .map((document) => document.id));
        setSelectedIds((current) => current.filter((id) => documentIds.has(id)));
        const comparedIds = comparisonDocumentIds.current;
        if (comparedIds && comparedIds.some((id) => !documentIds.has(id))) closeComparison();
        if (previewDocumentId && !availableIds.has(previewDocumentId)) onPreviewDocument?.(undefined);
      } else {
        setDetail(undefined);
        setError("主题详情暂时无法读取，请稍后重试。");
      }
      setLoading(false);
    });
    return () => {
      active = false;
    };
  }, [reloadToken, sortBy, sortDirection, topicId]);

  function changeSort(nextSort: SortField) {
    setSortBy(nextSort);
    if (nextSort === "modifiedAt" || nextSort === "createdAt") {
      updatePreferences({ defaultTimeDimension: nextSort });
    }
  }

  function toggleDocument(documentId: string) {
    setSelectedIds((current) => current.includes(documentId)
      ? current.filter((id) => id !== documentId)
      : [...current, documentId]);
  }

  async function openComparison() {
    if (selectedIds.length !== 2) return;
    const revision = comparisonRequestRevision.current + 1;
    comparisonRequestRevision.current = revision;
    const previousSessionId = comparisonSessionId.current;
    comparisonSessionId.current = undefined;
    if (previousSessionId) void commandClient.closeComparisonSession(previousSessionId);
    setComparisonSession(undefined);
    setComparisonError(undefined);
    setComparisonLoading(true);
    onComparisonChange?.(true);
    const result = await commandClient.createComparisonSession(selectedIds[0], selectedIds[1]);
    if (comparisonRequestRevision.current !== revision) {
      if (result.ok) void commandClient.closeComparisonSession(result.data.id);
      return;
    }
    setComparisonLoading(false);
    if (result.ok) {
      comparisonSessionId.current = result.data.id;
      comparisonDocumentIds.current = [result.data.left.documentId, result.data.right.documentId];
      setComparisonSession(result.data);
    } else {
      onComparisonChange?.(false);
      setComparisonError("版本比较暂时无法创建，请确认选择来自同一主题。");
    }
  }

  function closeComparison() {
    comparisonRequestRevision.current += 1;
    const sessionId = comparisonSessionId.current;
    comparisonSessionId.current = undefined;
    comparisonDocumentIds.current = undefined;
    setComparisonSession(undefined);
    setComparisonLoading(false);
    setComparisonError(undefined);
    onComparisonChange?.(false);
    if (sessionId) void commandClient.closeComparisonSession(sessionId);
    if (comparisonPreviewDocumentId.current) {
      comparisonPreviewDocumentId.current = undefined;
      onPreviewDocument?.(undefined);
    }
  }

  async function runDocumentAction(action: "open" | "reveal", documentId: string) {
    setBusy(true);
    setError(undefined);
    const result = action === "open"
      ? await commandClient.openDocument(documentId)
      : await commandClient.revealDocument(documentId);
    if (!result.ok) setError(action === "open" ? "无法使用默认程序打开文件。" : "无法在资源管理器中定位文件。");
    setBusy(false);
  }

  async function confirmRecycle() {
    if (confirmationIds.length === 0) return;
    setBusy(true);
    setError(undefined);
    const count = confirmationIds.length;
    const result = await commandClient.recycleDocuments(confirmationIds, RECYCLE_CONFIRMATION_TOKEN);
    if (result.ok) {
      setConfirmationIds([]);
      onConfirmationChange?.(false);
      setSelectedIds([]);
      setNotice(`${count} 个文件已移入 Windows 回收站。`);
      setReloadToken((current) => current + 1);
      onTopicUpdated();
    } else {
      setError("文件未能移入 Windows 回收站，当前索引保持原状。");
    }
    setBusy(false);
  }

  function describeBatchResult(action: string, successCount: number, failureCount: number) {
    return failureCount > 0
      ? `${action}完成：成功 ${successCount} 个，失败 ${failureCount} 个。`
      : `${action}完成：共 ${successCount} 个文件。`;
  }

  async function copySelectedPaths(documentIds: string[]) {
    if (documentIds.length === 0) return;
    setBusy(true);
    setError(undefined);
    setNotice(undefined);
    setBatchFailures([]);
    const result = await commandClient.batchCopyPaths(documentIds);
    if (!result.ok) {
      setError("无法读取所选文件的路径。");
    } else if (result.data.successes.length === 0) {
      setBatchFailures(result.data.failures);
      setError(describeBatchResult("复制路径", 0, result.data.failures.length));
    } else {
      setBatchFailures(result.data.failures);
      try {
        await navigator.clipboard.writeText(result.data.successes.map((item) => item.path).join("\r\n"));
        setNotice(describeBatchResult("复制路径", result.data.successes.length, result.data.failures.length));
      } catch {
        setError("路径已通过安全校验，但无法写入系统剪贴板。");
      }
    }
    setBusy(false);
  }

  async function revealSelectedDocuments(documentIds: string[]) {
    if (documentIds.length === 0) return;
    setBusy(true);
    setError(undefined);
    setNotice(undefined);
    setBatchFailures([]);
    const result = await commandClient.batchRevealDocuments(documentIds);
    if (result.ok) {
      setBatchFailures(result.data.failures);
      const message = describeBatchResult("批量定位", result.data.successes.length, result.data.failures.length);
      if (result.data.successes.length > 0) setNotice(message);
      else setError(message);
    } else {
      setError("无法在资源管理器中定位所选文件。");
    }
    setConfirmationIds([]);
    onConfirmationChange?.(false);
    setBusy(false);
  }

  function requestBatchReveal(documentIds: string[]) {
    if (documentIds.length > 10) {
      setConfirmationKind("reveal");
      setConfirmationIds(documentIds);
      onConfirmationChange?.(true);
      return;
    }
    void revealSelectedDocuments(documentIds);
  }

  async function exportSelectedMetadata() {
    if (selectedIds.length === 0) return;
    setError(undefined);
    setNotice(undefined);
    setBatchFailures([]);
    let targetPath: string | null;
    try {
      targetPath = await save({
        title: "导出文档元数据",
        defaultPath: `${detail?.displayName ?? "文档"}-元数据.csv`,
        filters: CSV_FILTER,
      });
    } catch {
      setError("无法打开系统保存窗口。");
      return;
    }
    if (!targetPath) return;
    setBusy(true);
    const result = await commandClient.exportDocumentMetadata(selectedIds, targetPath);
    if (result.ok) setNotice(`已导出 ${result.data.exportedCount} 条文档元数据。`);
    else setError("文档元数据导出失败。");
    setBusy(false);
  }

  if (loading && !detail) {
    return <DetailState title="正在读取全部版本" description="文件正文不会在这个过程中加载。" />;
  }

  if (error && !detail) {
    return <DetailState title="主题详情不可用" description={error} role="alert" />;
  }

  if (!detail) return null;

  const availableDocuments = detail.documents.filter((document) => document.availability === "available");
  const selectedAvailableIds = selectedIds.filter((id) => availableDocuments.some((document) => document.id === id));
  const confirmationDocuments = detail.documents.filter((document) => confirmationIds.includes(document.id));
  const comparisonDocuments = comparisonSession
    ? [
        detail.documents.find((document) => document.id === comparisonSession.left.documentId),
        detail.documents.find((document) => document.id === comparisonSession.right.documentId),
      ]
    : [];

  return (
    <div className="topic-detail">
      <header className="topic-detail-header">
        <div>
          <p className="eyebrow">主题详情</p>
          <span className="preview-count">{detail.documentCount} 个版本</span>
          <h3>{detail.displayName}</h3>
          <p>规范化名称：{detail.canonicalName}</p>
        </div>
        <label className="version-sort">
          <span>版本排序</span>
          <select aria-label="版本排序" onChange={(event) => changeSort(event.target.value as SortField)} value={sortBy}>
            <option value="modifiedAt">最近修改时间</option>
            <option value="createdAt">最新创建时间</option>
            <option value="version">版本号</option>
            <option value="fileName">文件名</option>
          </select>
        </label>
      </header>

      {error && <div className="detail-feedback detail-error" role="alert">{error}</div>}
      {comparisonError && <div className="detail-feedback detail-error" role="alert">{comparisonError}</div>}
      {notice && (
        <div className="detail-feedback detail-success" role="status">
          <span>{notice}</span>
          {notice.includes("回收站") && <button disabled={busy} onClick={() => void commandClient.openRecycleBin()} type="button">打开回收站</button>}
        </div>
      )}
      {batchFailures.length > 0 && (
        <details className="batch-failure-details">
          <summary>查看 {batchFailures.length} 项错误</summary>
          <ul>
            {batchFailures.map((failure) => (
              <li key={failure.documentId}>
                <span>{detail.documents.find((document) => document.id === failure.documentId)?.fileName ?? failure.documentId}</span>
                <code>{failure.errorCode}</code>
              </li>
            ))}
          </ul>
        </details>
      )}

      <div className="version-actions" aria-label="版本批量操作" role="toolbar">
        <span>已选择 {selectedIds.length} / {detail.documents.length}</span>
        <button
          disabled={detail.documents.length === 0 || busy}
          onClick={() => setSelectedIds(selectedIds.length === detail.documents.length ? [] : detail.documents.map((document) => document.id))}
          type="button"
        >
          {selectedIds.length === detail.documents.length && detail.documents.length > 0 ? "取消全选" : "选择全部版本"}
        </button>
        <button disabled={selectedAvailableIds.length === 0 || busy} onClick={() => void copySelectedPaths(selectedAvailableIds)} type="button">复制路径</button>
        <button disabled={selectedAvailableIds.length === 0 || busy} onClick={() => requestBatchReveal(selectedAvailableIds)} type="button">批量定位</button>
        <button disabled={selectedIds.length === 0 || busy} onClick={() => void exportSelectedMetadata()} type="button">导出 CSV</button>
        <button disabled={selectedIds.length !== 2 || comparisonLoading} onClick={() => void openComparison()} type="button">
          {comparisonLoading ? "正在比较" : "比较版本"}
        </button>
        <button disabled={selectedAvailableIds.length === 0 || busy} onClick={() => { setConfirmationKind("recycle"); setConfirmationIds(selectedAvailableIds); onConfirmationChange?.(true); }} type="button">移入回收站</button>
      </div>

      <div className="version-list" aria-label="主题版本列表">
        {detail.documents.map((document) => (
          <VersionRow
            busy={busy}
            document={document}
            isNewestCreated={detail.newestCreatedDocument?.id === document.id}
            isRecentlyModified={detail.recentlyModifiedDocument?.id === document.id}
            isSelected={selectedIds.includes(document.id)}
            key={document.id}
            onAction={runDocumentAction}
            onPreview={() => onPreviewDocument?.(document)}
            onRecycle={() => { setConfirmationKind("recycle"); setConfirmationIds([document.id]); onConfirmationChange?.(true); }}
            onToggle={() => toggleDocument(document.id)}
            previewing={previewDocumentId === document.id}
          />
        ))}
      </div>

      {confirmationDocuments.length > 0 && (
        <div aria-label={confirmationKind === "recycle" ? "确认移入回收站" : "确认批量定位"} aria-modal="true" className="recycle-backdrop" role="dialog">
          <section className="recycle-confirmation">
            <p className="eyebrow">{confirmationKind === "recycle" ? "WINDOWS 回收站" : "WINDOWS 资源管理器"}</p>
            <h4>{confirmationKind === "recycle" ? "确认移入回收站" : "确认批量定位"}</h4>
            <p>{confirmationKind === "recycle"
              ? `${confirmationDocuments.length} 个文件将从“${detail.displayName}”主题移入 Windows 回收站，可在系统回收站中恢复。`
              : `即将在资源管理器中依次定位 ${confirmationDocuments.length} 个文件，可能打开多个窗口。`}</p>
            <ul>
              {confirmationDocuments.map((document) => (
                <li key={document.id}><strong>{document.fileName}</strong><span>{document.absolutePath}</span></li>
              ))}
            </ul>
            <div className="recycle-confirmation-actions">
              <button disabled={busy} onClick={() => { setConfirmationIds([]); onConfirmationChange?.(false); }} type="button">取消</button>
              <button disabled={busy} onClick={() => confirmationKind === "recycle" ? void confirmRecycle() : void revealSelectedDocuments(confirmationIds)} type="button">
                {confirmationKind === "recycle" ? "确认移入 Windows 回收站" : "确认批量定位"}
              </button>
            </div>
          </section>
        </div>
      )}
      {comparisonSession && comparisonDocuments[0] && comparisonDocuments[1] && (
        <ComparisonPanel
          documents={[comparisonDocuments[0], comparisonDocuments[1]]}
          onClose={closeComparison}
          onPreviewDocument={(document) => {
            comparisonPreviewDocumentId.current = document.id;
            onPreviewDocument?.(document);
          }}
          session={comparisonSession}
        />
      )}
    </div>
  );
}

interface VersionRowProps {
  busy: boolean;
  document: DocumentSummary;
  isNewestCreated: boolean;
  isRecentlyModified: boolean;
  isSelected: boolean;
  onAction: (action: "open" | "reveal", documentId: string) => Promise<void>;
  onPreview: () => void;
  onRecycle: () => void;
  onToggle: () => void;
  previewing: boolean;
}

function VersionRow(props: VersionRowProps) {
  const available = props.document.availability === "available";
  return (
    <article className="version-row" data-availability={props.document.availability}>
      <label className="version-select">
        <input
          aria-label={`选择 ${props.document.fileName}`}
          checked={props.isSelected}
          disabled={props.busy}
          onChange={props.onToggle}
          type="checkbox"
        />
      </label>
      <div className="version-main">
        <div className="version-title-line">
          <strong>{props.document.fileName}</strong>
          {props.document.versionLabel && <span>{props.document.versionLabel}</span>}
          {props.isNewestCreated && <span className="time-badge">最新创建</span>}
          {props.isRecentlyModified && <span className="time-badge">最近修改</span>}
          {!available && <span className="availability-badge">{availabilityLabel(props.document.availability)}</span>}
        </div>
        <p>规范化名称：{props.document.normalizedName}</p>
        <dl>
          <div><dt>创建时间</dt><dd>{formatDateTime(props.document.createdAt)}</dd></div>
          <div><dt>修改时间</dt><dd>{formatDateTime(props.document.modifiedAt)}</dd></div>
          <div><dt>类型</dt><dd>{props.document.extension.toUpperCase()}</dd></div>
          <div><dt>大小</dt><dd>{formatSize(props.document.sizeBytes)}</dd></div>
        </dl>
        <code>{props.document.absolutePath}</code>
      </div>
      <div className="version-file-actions">
        <button aria-pressed={props.previewing} disabled={!available || props.busy} onClick={props.onPreview} type="button">预览</button>
        <button disabled={!available || props.busy} onClick={() => void props.onAction("open", props.document.id)} type="button">默认程序打开</button>
        <button disabled={!available || props.busy} onClick={() => void props.onAction("reveal", props.document.id)} type="button">打开所在目录</button>
        <button disabled={!available || props.busy} onClick={props.onRecycle} type="button">移入回收站</button>
      </div>
    </article>
  );
}

function DetailState({ title, description, role }: { title: string; description: string; role?: "alert" }) {
  return <div className="topic-detail-state" role={role}><strong>{title}</strong><p>{description}</p></div>;
}

function readTimeDimension(): SortField {
  return readPreferences().defaultTimeDimension;
}

function availabilityLabel(availability: DocumentSummary["availability"]) {
  if (availability === "missing") return "文件缺失";
  if (availability === "inaccessible") return "无法访问";
  return "可用";
}

function formatDateTime(value?: string) {
  if (!value) return "时间未知";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "时间未知";
  return new Intl.DateTimeFormat("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

function formatSize(sizeBytes: number) {
  if (sizeBytes < 1024) return `${sizeBytes} B`;
  if (sizeBytes < 1024 * 1024) return `${(sizeBytes / 1024).toFixed(1)} KB`;
  return `${(sizeBytes / (1024 * 1024)).toFixed(1)} MB`;
}
