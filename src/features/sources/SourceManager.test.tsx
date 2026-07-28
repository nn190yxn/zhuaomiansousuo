import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { commandClient } from "../../lib/commandClient";
import { SourceManager } from "./SourceManager";

type TestDragDropEvent = { payload:
  | { type: "enter"; paths: string[]; position: { x: number; y: number } }
  | { type: "over"; position: { x: number; y: number } }
  | { type: "drop"; paths: string[]; position: { x: number; y: number } }
  | { type: "leave" }
};

const dragDropMocks = vi.hoisted(() => ({
  handler: undefined as ((event: TestDragDropEvent) => void) | undefined,
  unlisten: vi.fn(),
  onDragDropEvent: vi.fn(async (handler: (event: TestDragDropEvent) => void) => {
    dragDropMocks.handler = handler;
    return dragDropMocks.unlisten;
  }),
}));

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(vi.fn()) }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: dragDropMocks.onDragDropEvent }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("../../lib/commandClient", () => ({
  commandClient: {
    listSources: vi.fn(),
    listExtensions: vi.fn(),
    listScanErrors: vi.fn(),
    filterDroppedSourcePaths: vi.fn(),
    addSource: vi.fn(),
    setSourceEnabled: vi.fn(),
    startScan: vi.fn(),
    updateExtensions: vi.fn(),
  },
}));

const source = {
  id: "source-1",
  path: "C:\\Archive",
  displayName: "Archive",
  enabled: true,
  status: "ready" as const,
  addedAt: "2026-07-24T08:00:00.000Z",
  lastScanAt: "2026-07-24T09:00:00.000Z",
  lastSuccessAt: "2026-07-24T09:05:00.000Z",
};

const rules = [
  { id: "built-in-pdf", extension: "pdf", builtIn: true, enabled: true },
  { id: "built-in-docx", extension: "docx", builtIn: true, enabled: true },
];

describe("SourceManager", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    dragDropMocks.handler = undefined;
    vi.mocked(listen).mockResolvedValue(vi.fn());
    vi.mocked(commandClient.listSources).mockResolvedValue({ ok: true, data: [source], version: 3 });
    vi.mocked(commandClient.listExtensions).mockResolvedValue({ ok: true, data: rules, version: 3 });
    vi.mocked(commandClient.listScanErrors).mockResolvedValue({
      ok: true,
      data: [{
        scanId: "scan-1",
        path: "C:\\Archive\\Restricted",
        errorType: "permission_denied",
        occurredAt: "2026-07-24T09:01:00.000Z",
        retryStatus: "pending",
      }],
      version: 3,
    });
    vi.mocked(commandClient.startScan).mockResolvedValue({
      ok: true,
      data: {
        id: "scan-2",
        sourceIds: ["source-1"],
        status: "queued",
        discoveredCount: 0,
        processedCount: 0,
        topicCount: 0,
        suggestionCount: 0,
        failureCount: 0,
      },
      version: 3,
    });
    vi.mocked(commandClient.filterDroppedSourcePaths).mockResolvedValue({
      ok: true,
      data: { candidatePaths: [], ignoredFileCount: 0 },
      version: 3,
    });
  });

  it("shows source state and supports refresh, pause, and error inspection", async () => {
    vi.mocked(commandClient.setSourceEnabled).mockResolvedValue({
      ok: true,
      data: { ...source, enabled: false, status: "paused" },
      version: 3,
    });
    render(<SourceManager />);

    expect(await screen.findByText("Archive")).toBeInTheDocument();
    expect(screen.getByText("C:\\Archive")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "手动刷新" }));
    await waitFor(() => expect(commandClient.startScan).toHaveBeenCalledWith(["source-1"]));

    fireEvent.click(screen.getByRole("button", { name: "暂停" }));
    await waitFor(() => expect(commandClient.setSourceEnabled).toHaveBeenCalledWith("source-1", false));
    expect(await screen.findByText("已暂停")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "查看错误 (1)" }));
    expect(screen.getByText("permission_denied")).toBeInTheDocument();
    expect(screen.getByText("C:\\Archive\\Restricted")).toBeInTheDocument();
  });

  it("adds a selected directory and saves a validated custom extension", async () => {
    const newSource = { ...source, id: "source-2", path: "D:\\Projects", displayName: "Projects" };
    vi.mocked(open).mockResolvedValue("D:\\Projects");
    vi.mocked(commandClient.addSource).mockResolvedValue({ ok: true, data: newSource, version: 3 });
    vi.mocked(commandClient.updateExtensions).mockResolvedValue({
      ok: true,
      data: [...rules, { id: "custom-odt", extension: "odt", builtIn: false, enabled: true }],
      version: 3,
    });
    const onScanStarted = vi.fn();
    const onSourcesChanged = vi.fn();
    render(<SourceManager onScanStarted={onScanStarted} onSourcesChanged={onSourcesChanged} />);
    await screen.findByText("Archive");

    fireEvent.click(screen.getByRole("button", { name: "添加索引位置" }));
    await waitFor(() => expect(open).toHaveBeenCalledWith({
      title: "选择需要建立索引的目录",
      directory: true,
      multiple: false,
    }));
    await waitFor(() => expect(commandClient.addSource).toHaveBeenCalledWith("D:\\Projects"));
    await waitFor(() => expect(commandClient.startScan).toHaveBeenCalledWith(["source-2"]));
    expect(onSourcesChanged).toHaveBeenLastCalledWith([source, newSource]);
    expect(onScanStarted).toHaveBeenCalledWith(expect.objectContaining({ id: "scan-2", status: "queued" }));
    expect(await screen.findByText("Projects")).toBeInTheDocument();

    fireEvent.change(screen.getByRole("textbox", { name: "自定义扩展名" }), { target: { value: ".ODT" } });
    fireEvent.click(screen.getByRole("button", { name: "加入规则" }));
    expect(screen.getByText(".odt")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "保存文件类型" }));
    await waitFor(() => expect(commandClient.updateExtensions).toHaveBeenCalledWith(["pdf", "docx", "odt"]));
  });

  it("adds dropped directories, ignores files, and continues after a source error", async () => {
    const projectSource = { ...source, id: "source-2", path: "D:\\Projects", displayName: "Projects" };
    const archiveSource = { ...source, id: "source-3", path: "E:\\Archive", displayName: "Archive 2" };
    vi.mocked(commandClient.listSources)
      .mockResolvedValueOnce({ ok: true, data: [source], version: 3 })
      .mockResolvedValueOnce({ ok: true, data: [source, projectSource, archiveSource], version: 3 });
    vi.mocked(commandClient.filterDroppedSourcePaths).mockResolvedValue({
      ok: true,
      data: {
        candidatePaths: ["D:\\Projects", "D:\\Projects\\Nested", "E:\\Archive"],
        ignoredFileCount: 1,
      },
      version: 3,
    });
    vi.mocked(commandClient.addSource)
      .mockResolvedValueOnce({ ok: true, data: projectSource, version: 3 })
      .mockResolvedValueOnce({
        ok: false,
        error: { code: "SOURCE_OVERLAP", message: "选中的目录与已有索引源重叠。", field: "source-2" },
      })
      .mockResolvedValueOnce({ ok: true, data: archiveSource, version: 3 });
    const onScanStarted = vi.fn();
    const onSourcesChanged = vi.fn();
    render(<SourceManager onScanStarted={onScanStarted} onSourcesChanged={onSourcesChanged} />);
    await screen.findByText("Archive");
    await waitFor(() => expect(dragDropMocks.handler).toBeDefined());

    act(() => dragDropMocks.handler?.({
      payload: { type: "enter", paths: ["D:\\Projects"], position: { x: 10, y: 20 } },
    }));
    expect(screen.getByText("释放目录以添加索引位置")).toBeInTheDocument();

    act(() => dragDropMocks.handler?.({
      payload: {
        type: "drop",
        paths: ["D:\\Projects", "D:\\notes.txt", "D:\\Projects\\Nested", "E:\\Archive"],
        position: { x: 10, y: 20 },
      },
    }));

    await waitFor(() => expect(commandClient.addSource).toHaveBeenCalledTimes(3));
    expect(commandClient.filterDroppedSourcePaths).toHaveBeenCalledWith([
      "D:\\Projects",
      "D:\\notes.txt",
      "D:\\Projects\\Nested",
      "E:\\Archive",
    ]);
    expect(commandClient.startScan).toHaveBeenCalledTimes(1);
    expect(commandClient.startScan).toHaveBeenCalledWith(["source-2", "source-3"]);
    expect(onScanStarted).toHaveBeenCalledWith(expect.objectContaining({ id: "scan-2" }));
    await waitFor(() => expect(onSourcesChanged).toHaveBeenLastCalledWith([source, projectSource, archiveSource]));

    const summary = screen.getByRole("region", { name: "拖放处理结果" });
    expect(within(summary).getByText("D:\\Projects\\Nested")).toBeInTheDocument();
    expect(summary).toHaveTextContent(/成功\s*2/);
    expect(summary).toHaveTextContent(/忽略文件\s*1/);
    expect(summary).toHaveTextContent(/错误\s*1/);
    expect(screen.queryByText("释放目录以添加索引位置")).not.toBeInTheDocument();
  });

  it("removes the native drag listener when the workspace unmounts", async () => {
    const { unmount } = render(<SourceManager />);
    await waitFor(() => expect(dragDropMocks.onDragDropEvent).toHaveBeenCalledTimes(1));

    unmount();

    expect(dragDropMocks.unlisten).toHaveBeenCalledTimes(1);
  });
});
