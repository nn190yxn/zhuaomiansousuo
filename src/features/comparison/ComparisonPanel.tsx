import type {
  ComparisonDocumentMetadata,
  ComparisonLimitReason,
  ComparisonMetadataField,
  ComparisonSession,
  DocumentSummary,
} from "../../domain/models";

interface ComparisonPanelProps {
  documents: readonly [DocumentSummary, DocumentSummary];
  onClose: () => void;
  onPreviewDocument: (document: DocumentSummary) => void;
  session: ComparisonSession;
}

interface MetadataRow {
  field: ComparisonMetadataField;
  label: string;
  value: (document: ComparisonDocumentMetadata) => string;
}

const METADATA_ROWS: MetadataRow[] = [
  { field: "fileName", label: "文件名", value: (document) => document.fileName },
  { field: "absolutePath", label: "路径", value: (document) => document.absolutePath },
  { field: "sizeBytes", label: "大小", value: (document) => formatSize(document.sizeBytes) },
  { field: "createdAt", label: "创建时间", value: (document) => formatDateTime(document.createdAt) },
  { field: "modifiedAt", label: "修改时间", value: (document) => formatDateTime(document.modifiedAt) },
  { field: "versionLabel", label: "版本标记", value: (document) => document.versionLabel ?? "无版本标记" },
  { field: "availability", label: "可用状态", value: (document) => availabilityLabel(document.availability) },
];

export function ComparisonPanel({ documents, onClose, onPreviewDocument, session }: ComparisonPanelProps) {
  return (
    <div aria-label="版本比较" aria-modal="true" className="comparison-backdrop" role="dialog">
      <section className="comparison-panel">
        <header className="comparison-header">
          <div>
            <p className="eyebrow">VERSION COMPARISON</p>
            <h4>版本差异</h4>
            <p>正文仅在当前比较会话中短暂读取，关闭后立即释放。</p>
          </div>
          <button onClick={onClose} type="button">关闭比较</button>
        </header>

        <div className="comparison-metadata" role="table" aria-label="版本元数据差异">
          <div className="comparison-metadata-row comparison-metadata-heading" role="row">
            <span role="columnheader">字段</span>
            <strong role="columnheader">{session.left.fileName}</strong>
            <strong role="columnheader">{session.right.fileName}</strong>
          </div>
          {METADATA_ROWS.map((row) => {
            const different = session.metadataDifferences.includes(row.field);
            return (
              <div className="comparison-metadata-row" data-different={different} key={row.field} role="row">
                <span role="rowheader">{row.label}</span>
                <code role="cell">{row.value(session.left)}</code>
                <code role="cell">{row.value(session.right)}</code>
              </div>
            );
          })}
        </div>

        {session.content.type === "textDiff" && (
          <section className="comparison-diff" aria-label="逐行文本差异">
            <header><strong>文本片段</strong><span>未变化 / 删除 / 新增</span></header>
            <div className="comparison-fragments">
              {session.content.fragments.map((fragment, index) => (
                <pre data-kind={fragment.kind} key={`${fragment.kind}-${index}`}>
                  <span>{diffMarker(fragment.kind)}</span>{fragment.lines.join("")}
                </pre>
              ))}
            </div>
          </section>
        )}

        {session.content.type === "limited" && (
          <div className="comparison-limit" role="status">
            <strong>内容比较受限</strong>
            <p>{limitReasonLabel(session.content.reason)}</p>
          </div>
        )}

        {session.content.type !== "textDiff" && (
          <PreviewTargets documents={documents} onPreviewDocument={onPreviewDocument} />
        )}
      </section>
    </div>
  );
}

function PreviewTargets({ documents, onPreviewDocument }: {
  documents: readonly [DocumentSummary, DocumentSummary];
  onPreviewDocument: (document: DocumentSummary) => void;
}) {
  return (
    <section className="comparison-preview-targets" aria-label="并排预览入口">
      {documents.map((document, index) => (
        <article key={document.id}>
          <span>版本 {index === 0 ? "A" : "B"}</span>
          <strong>{document.fileName}</strong>
          <code>{document.absolutePath}</code>
          <button
            disabled={document.availability !== "available"}
            onClick={() => onPreviewDocument(document)}
            type="button"
          >
            在预览区查看
          </button>
        </article>
      ))}
    </section>
  );
}

function diffMarker(kind: "unchanged" | "added" | "removed") {
  if (kind === "added") return "+";
  if (kind === "removed") return "−";
  return " ";
}

function limitReasonLabel(reason: ComparisonLimitReason) {
  const labels: Record<ComparisonLimitReason, string> = {
    documentUnavailable: "至少一个版本当前不可用，元数据仍可比较。",
    fileTooLarge: "文本总大小超过安全读取上限，元数据仍可比较。",
    tooManyLines: "文本总行数超过比较上限，元数据仍可比较。",
    invalidContent: "至少一个版本无法安全解析，元数据仍可比较。",
  };
  return labels[reason];
}

function availabilityLabel(availability: ComparisonDocumentMetadata["availability"]) {
  if (availability === "missing") return "文件缺失";
  if (availability === "inaccessible") return "无法访问";
  return "可用";
}

function formatDateTime(value?: string | null) {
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
