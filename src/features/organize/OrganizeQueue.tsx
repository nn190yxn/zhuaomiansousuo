import { useEffect, useState } from "react";

import type { DocumentSummary, GroupingEvidence, GroupingSuggestion, Page, TopicDetail } from "../../domain/models";
import { commandClient } from "../../lib/commandClient";
import { PreviewPane } from "../preview/PreviewPane";
import { TopicEditor } from "./TopicEditor";

const PAGE_SIZE = 20;

type OrganizeQueueProps = {
  onSuggestionResolved?: () => void;
};

export function OrganizeQueue({ onSuggestionResolved }: OrganizeQueueProps) {
  const [suggestions, setSuggestions] = useState<Page<GroupingSuggestion>>({
    items: [],
    page: 1,
    pageSize: PAGE_SIZE,
    total: 0,
  });
  const [page, setPage] = useState(1);
  const [loading, setLoading] = useState(true);
  const [resolvingId, setResolvingId] = useState<string>();
  const [feedback, setFeedback] = useState<{ type: "success" | "error"; message: string }>();
  const [topicRevision, setTopicRevision] = useState(0);
  const [expandedId, setExpandedId] = useState<string>();
  const [topicDetails, setTopicDetails] = useState<Map<string, TopicDetail>>(new Map());
  const [loadingDetails, setLoadingDetails] = useState(false);
  const [previewDocument, setPreviewDocument] = useState<DocumentSummary>();
  const [previewMode, setPreviewMode] = useState<"normal" | "collapsed" | "full">("normal");

  useEffect(() => {
    let active = true;
    setLoading(true);
    void commandClient.listOrganizeSuggestions(page, PAGE_SIZE).then((result) => {
      if (!active) return;
      if (result.ok) {
        setSuggestions(result.data);
        setExpandedId(undefined);
        setTopicDetails(new Map());
        setPreviewDocument(undefined);
      } else {
        setFeedback({ type: "error", message: result.error.message });
      }
      setLoading(false);
    });
    return () => {
      active = false;
    };
  }, [page, topicRevision]);

  const toggleExpand = async (suggestionId: string) => {
    if (expandedId === suggestionId) {
      setExpandedId(undefined);
      setPreviewDocument(undefined);
      return;
    }
    setExpandedId(suggestionId);
    setPreviewDocument(undefined);
    const suggestion = suggestions.items.find((s) => s.id === suggestionId);
    if (!suggestion) return;

    setLoadingDetails(true);
    const details = new Map(topicDetails);
    for (const topicId of suggestion.sourceTopicIds) {
      if (details.has(topicId)) continue;
      const result = await commandClient.getTopicDetail(topicId, "version", "desc");
      if (result.ok) details.set(topicId, result.data);
    }
    setTopicDetails(details);
    setLoadingDetails(false);
  };

  const resolveSuggestion = async (suggestion: GroupingSuggestion, action: "accept" | "dismiss") => {
    setResolvingId(suggestion.id);
    setFeedback(undefined);
    const result = action === "accept"
      ? await commandClient.acceptOrganizeSuggestion(suggestion.id)
      : await commandClient.dismissOrganizeSuggestion(suggestion.id);
    setResolvingId(undefined);
    if (!result.ok) {
      setFeedback({ type: "error", message: result.error.message });
      return;
    }
    setFeedback({
      type: "success",
      message: action === "accept"
        ? `已合并为\u201c${suggestion.proposedDisplayName}\u201d。`
        : `已忽略\u201c${suggestion.proposedDisplayName}\u201d建议。`,
    });
    const nextPage = suggestions.items.length === 1 && page > 1 ? page - 1 : page;
    if (nextPage === page) setTopicRevision((value) => value + 1);
    else setPage(nextPage);
    onSuggestionResolved?.();
  };

  const totalPages = Math.max(1, Math.ceil(suggestions.total / PAGE_SIZE));

  return (
    <div className="organize-workspace">
      <header className="organize-header">
        <div>
          <p className="eyebrow">资料台账 / 03</p>
          <h2 id="workspace-title">检查需要人工确认的归组</h2>
          <p>先核对系统证据，再接受或忽略建议。人工操作会覆盖后续扫描归组。</p>
        </div>
        <span className="organize-count">{suggestions.total} 条待处理</span>
      </header>

      {feedback && (
        <p className={`organize-feedback organize-feedback-${feedback.type}`} role="status">
          {feedback.message}
        </p>
      )}

      <section className="organize-section" aria-labelledby="suggestion-heading">
        <div className="organize-section-heading">
          <div>
            <p className="eyebrow">系统建议</p>
            <h3 id="suggestion-heading">系统合并建议</h3>
          </div>
          <span>按评分从高到低</span>
        </div>
        {loading ? (
          <p className="organize-empty">正在读取待整理建议...</p>
        ) : suggestions.items.length === 0 ? (
          <p className="organize-empty">当前没有待确认的系统合并建议。</p>
        ) : (
          <div className="suggestion-list">
            {suggestions.items.map((suggestion) => {
              const isExpanded = expandedId === suggestion.id;
              return (
                <article className="suggestion-card" key={suggestion.id}>
                  <div className="suggestion-main">
                    <div className="suggestion-title-line">
                      <h4>{suggestion.proposedDisplayName}</h4>
                      <span>{confidenceLabel(suggestion.confidence)}</span>
                      <strong>{Math.round(suggestion.score * 100)}%</strong>
                    </div>
                    <p>{suggestion.sourceTopicIds.length} 个主题将合并</p>
                    <code>{suggestion.sourceTopicIds.join("  +  ")}</code>
                    <ul className="evidence-list" aria-label={`${suggestion.proposedDisplayName} 归组证据`}>
                      {suggestion.evidence.map((evidence, index) => (
                        <EvidenceItem evidence={evidence} key={`${evidence.kind}-${index}`} />
                      ))}
                    </ul>
                    <button
                      className="suggestion-expand-toggle"
                      disabled={loadingDetails && isExpanded}
                      onClick={() => void toggleExpand(suggestion.id)}
                      type="button"
                    >
                      {isExpanded ? "收起详情" : "展开查看文档"}
                    </button>
                    {isExpanded && (
                      <TopicDocuments
                        loading={loadingDetails}
                        onPreview={(document) => {
                          setPreviewDocument(document);
                          setPreviewMode((mode) => mode === "collapsed" ? "normal" : mode);
                        }}
                        previewDocumentId={previewDocument?.id}
                        suggestion={suggestion}
                        topicDetails={topicDetails}
                      />
                    )}
                  </div>
                  <div className="suggestion-actions">
                    <button
                      disabled={Boolean(resolvingId)}
                      onClick={() => void resolveSuggestion(suggestion, "accept")}
                      type="button"
                    >
                      接受合并
                    </button>
                    <button
                      disabled={Boolean(resolvingId)}
                      onClick={() => void resolveSuggestion(suggestion, "dismiss")}
                      type="button"
                    >
                      忽略建议
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        )}
        {suggestions.total > PAGE_SIZE && (
          <div className="pagination">
            <button disabled={page <= 1} onClick={() => setPage((value) => value - 1)} type="button">上一页</button>
            <span>第 {page} / {totalPages} 页</span>
            <button disabled={page >= totalPages} onClick={() => setPage((value) => value + 1)} type="button">下一页</button>
          </div>
        )}
      </section>

      <TopicEditor refreshToken={topicRevision} />

      {previewDocument && (
        <aside className="preview-context" aria-label="文件预览区域">
          <PreviewPane
            document={previewDocument}
            fullWidth={previewMode === "full"}
            onCollapse={() => {
              setPreviewDocument(undefined);
              setPreviewMode("normal");
            }}
            onToggleFullWidth={() => setPreviewMode((mode) => mode === "full" ? "normal" : "full")}
          />
        </aside>
      )}
    </div>
  );
}

function TopicDocuments({ loading, onPreview, previewDocumentId, suggestion, topicDetails }: {
  loading: boolean;
  onPreview: (document: DocumentSummary) => void;
  previewDocumentId?: string;
  suggestion: GroupingSuggestion;
  topicDetails: Map<string, TopicDetail>;
}) {
  if (loading) return <p className="organize-empty">正在读取主题文档...</p>;

  return (
    <div className="suggestion-documents">
      {suggestion.sourceTopicIds.map((topicId) => {
        const detail = topicDetails.get(topicId);
        return (
          <section className="suggestion-topic" key={topicId}>
            <div className="suggestion-topic-header">
              <strong>{detail?.displayName ?? topicId}</strong>
              {detail && <span>{detail.documentCount} 个版本</span>}
            </div>
            {detail && (
              <ul className="suggestion-document-list">
                {detail.documents.slice(0, 5).map((document) => (
                  <li key={document.id}>
                    <span className="suggestion-doc-name">{document.fileName}</span>
                    <span className="suggestion-doc-meta">{formatSize(document.sizeBytes)} · {document.extension.toUpperCase()}</span>
                    <button
                      aria-pressed={previewDocumentId === document.id}
                      className="suggestion-doc-preview"
                      disabled={document.availability !== "available"}
                      onClick={() => onPreview(document)}
                      type="button"
                    >
                      预览
                    </button>
                  </li>
                ))}
                {detail.documents.length > 5 && <li className="suggestion-doc-more">... 还有 {detail.documents.length - 5} 个版本</li>}
              </ul>
            )}
          </section>
        );
      })}
    </div>
  );
}

function EvidenceItem({ evidence }: { evidence: GroupingEvidence }) {
  return (
    <li>
      <span>{evidenceLabel(evidence.kind)}</span>
      <strong>{Math.round(evidence.score * 100)}%</strong>
      <p>{evidence.summary}</p>
    </li>
  );
}

function confidenceLabel(confidence: GroupingSuggestion["confidence"]) {
  return confidence === "high" ? "高置信度" : confidence === "medium" ? "中置信度" : "低置信度";
}

function evidenceLabel(kind: GroupingEvidence["kind"]) {
  const labels: Record<GroupingEvidence["kind"], string> = {
    normalizedName: "规范化名称",
    keywords: "关键词",
    editSimilarity: "名称相似度",
    version: "版本标记",
    fileType: "文件类型",
    path: "所在路径",
  };
  return labels[kind];
}

function formatSize(sizeBytes: number) {
  if (sizeBytes < 1024) return `${sizeBytes} B`;
  if (sizeBytes < 1024 * 1024) return `${(sizeBytes / 1024).toFixed(1)} KB`;
  return `${(sizeBytes / (1024 * 1024)).toFixed(1)} MB`;
}
