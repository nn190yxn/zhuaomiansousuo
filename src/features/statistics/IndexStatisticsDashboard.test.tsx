import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { IndexStatistics } from "../../domain/models";
import { commandClient } from "../../lib/commandClient";
import { IndexStatisticsDashboard } from "./IndexStatisticsDashboard";

vi.mock("../../lib/commandClient", () => ({
  commandClient: {
    getIndexStatistics: vi.fn(),
  },
}));

const statistics: IndexStatistics = {
  documentCount: 6,
  topicCount: 3,
  totalSizeBytes: 1536,
  pendingOrganizationCount: 1,
  failureCount: 2,
  updatedAt: "2026-07-28T09:00:00.000Z",
  bySource: [
    { sourceId: "source-a", displayName: "资料 A", count: 4 },
    { sourceId: "source-b", displayName: "资料 B", count: 2 },
  ],
  byExtension: [
    { value: "pdf", count: 4 },
    { value: "docx", count: 2 },
  ],
  byAvailability: [
    { value: "available", count: 5 },
    { value: "missing", count: 1 },
  ],
  byGroupingConfidence: [
    { value: "high", count: 2 },
    { value: "low", count: 1 },
  ],
};

describe("IndexStatisticsDashboard", () => {
  beforeEach(() => {
    vi.mocked(commandClient.getIndexStatistics).mockReset().mockResolvedValue({
      ok: true,
      data: statistics,
      version: 4,
    });
  });

  it("renders aggregate distributions and forwards searchable filters", async () => {
    const onFilterSelected = vi.fn();
    render(<IndexStatisticsDashboard onFilterSelected={onFilterSelected} scanActive />);

    expect(await screen.findByText("1.5 KB")).toBeInTheDocument();
    expect(screen.getByText("扫描进行中，展示最近完成统计")).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "按索引位置" })).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "按归组置信度" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "按资料 A筛选搜索" }));
    expect(onFilterSelected).toHaveBeenLastCalledWith({ sourceIds: ["source-a"] });
    fireEvent.click(screen.getByRole("button", { name: "按.pdf筛选搜索" }));
    expect(onFilterSelected).toHaveBeenLastCalledWith({ extensions: ["pdf"] });
    fireEvent.click(screen.getByRole("button", { name: "按缺失筛选搜索" }));
    expect(onFilterSelected).toHaveBeenLastCalledWith({ availabilities: ["missing"] });
  });

  it("keeps every empty distribution actionable", async () => {
    vi.mocked(commandClient.getIndexStatistics).mockResolvedValue({
      ok: true,
      data: {
        ...statistics,
        documentCount: 0,
        topicCount: 0,
        totalSizeBytes: 0,
        bySource: [],
        byExtension: [],
        byAvailability: [],
        byGroupingConfidence: [],
      },
      version: 4,
    });
    render(<IndexStatisticsDashboard onFilterSelected={vi.fn()} scanActive={false} />);

    expect(await screen.findByText(/暂无来源分布/)).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "重新加载统计" })).toHaveLength(4);
  });

  it("offers a retry when the statistics command fails", async () => {
    vi.mocked(commandClient.getIndexStatistics).mockResolvedValueOnce({
      ok: false,
      error: { code: "DATABASE_ERROR", message: "failed" },
    });
    render(<IndexStatisticsDashboard onFilterSelected={vi.fn()} scanActive={false} />);

    const retry = await screen.findByRole("button", { name: "重试" });
    vi.mocked(commandClient.getIndexStatistics).mockResolvedValueOnce({
      ok: true,
      data: statistics,
      version: 4,
    });
    fireEvent.click(retry);

    expect(await screen.findByText("1.5 KB")).toBeInTheDocument();
  });
});
