import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ComparisonSession, DocumentSummary } from "../../domain/models";
import { ComparisonPanel } from "./ComparisonPanel";

const documents: [DocumentSummary, DocumentSummary] = [
  {
    id: "document-a",
    sourceId: "source-a",
    topicId: "topic-a",
    fileName: "计划-v1.txt",
    normalizedName: "计划",
    absolutePath: "C:\\资料\\计划-v1.txt",
    extension: "txt",
    sizeBytes: 10,
    versionLabel: "v1",
    availability: "available",
  },
  {
    id: "document-b",
    sourceId: "source-a",
    topicId: "topic-a",
    fileName: "计划-v2.txt",
    normalizedName: "计划",
    absolutePath: "C:\\资料\\计划-v2.txt",
    extension: "txt",
    sizeBytes: 20,
    versionLabel: "v2",
    availability: "available",
  },
];

const session: ComparisonSession = {
  id: "comparison-1",
  left: {
    documentId: "document-a",
    fileName: documents[0].fileName,
    absolutePath: documents[0].absolutePath,
    extension: "txt",
    sizeBytes: 10,
    createdAt: null,
    modifiedAt: null,
    versionLabel: "v1",
    availability: "available",
  },
  right: {
    documentId: "document-b",
    fileName: documents[1].fileName,
    absolutePath: documents[1].absolutePath,
    extension: "txt",
    sizeBytes: 20,
    createdAt: null,
    modifiedAt: null,
    versionLabel: "v2",
    availability: "available",
  },
  metadataDifferences: ["fileName", "absolutePath", "sizeBytes", "versionLabel"],
  content: {
    type: "textDiff",
    fragments: [
      { kind: "unchanged", lines: ["标题\n"] },
      { kind: "removed", lines: ["旧内容\n"] },
      { kind: "added", lines: ["新内容\n"] },
    ],
  },
};

describe("ComparisonPanel", () => {
  it("renders required metadata and line fragments", () => {
    render(
      <ComparisonPanel
        documents={documents}
        onClose={vi.fn()}
        onPreviewDocument={vi.fn()}
        session={session}
      />,
    );

    const table = screen.getByRole("table", { name: "版本元数据差异" });
    expect(within(table).getByText("文件名")).toBeInTheDocument();
    expect(within(table).getByText("路径")).toBeInTheDocument();
    expect(within(table).getByText("创建时间")).toBeInTheDocument();
    expect(within(table).getByText("修改时间")).toBeInTheDocument();
    expect(within(table).getByText("版本标记")).toBeInTheDocument();
    expect(within(table).getByText("可用状态")).toBeInTheDocument();
    expect(screen.getByText(/旧内容/).closest("pre")).toHaveAttribute("data-kind", "removed");
    expect(screen.getByText(/新内容/).closest("pre")).toHaveAttribute("data-kind", "added");
  });

  it("renders preview targets for non-text results", () => {
    const onPreviewDocument = vi.fn();
    render(
      <ComparisonPanel
        documents={documents}
        onClose={vi.fn()}
        onPreviewDocument={onPreviewDocument}
        session={{ ...session, content: { type: "previewTargets" } }}
      />,
    );

    const targets = screen.getByLabelText("并排预览入口");
    const buttons = within(targets).getAllByRole("button", { name: "在预览区查看" });
    expect(buttons).toHaveLength(2);
    fireEvent.click(buttons[1]);
    expect(onPreviewDocument).toHaveBeenCalledWith(documents[1]);
  });

  it("explains limited content and closes explicitly", () => {
    const onClose = vi.fn();
    render(
      <ComparisonPanel
        documents={documents}
        onClose={onClose}
        onPreviewDocument={vi.fn()}
        session={{
          ...session,
          content: { type: "limited", reason: "tooManyLines", restrictedDocumentIds: ["document-a", "document-b"] },
        }}
      />,
    );

    expect(screen.getByRole("status")).toHaveTextContent("总行数超过比较上限");
    fireEvent.click(screen.getByRole("button", { name: "关闭比较" }));
    expect(onClose).toHaveBeenCalledOnce();
  });
});
