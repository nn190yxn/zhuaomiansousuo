import { useEffect, useState } from "react";

import type { DocumentAvailability, IndexStatistics, SearchFilters } from "../../domain/models";
import { commandClient } from "../../lib/commandClient";

interface IndexStatisticsDashboardProps {
  onFilterSelected: (filters: SearchFilters) => void;
  scanActive: boolean;
}

export function IndexStatisticsDashboard({ onFilterSelected, scanActive }: IndexStatisticsDashboardProps) {
  const [statistics, setStatistics] = useState<IndexStatistics>();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState(false);
  const [revision, setRevision] = useState(0);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(false);
    void commandClient.getIndexStatistics().then((result) => {
      if (!active) return;
      if (result.ok) setStatistics(result.data);
      else setError(true);
      setLoading(false);
    });
    return () => {
      active = false;
    };
  }, [revision]);

  const refresh = () => setRevision((current) => current + 1);

  return (
    <div className="statistics-dashboard">
      <header className="statistics-header">
        <div>
          <p className="eyebrow">资料台账 / 05</p>
          <h2 id="workspace-title">看清索引构成与健康状态</h2>
          <p>全部指标仅聚合本机文件系统元数据。</p>
        </div>
        <div className="statistics-refresh">
          <span>{scanActive ? "扫描进行中，展示最近完成统计" : "统计快照"}</span>
          <time dateTime={statistics?.updatedAt}>{formatUpdatedAt(statistics?.updatedAt)}</time>
          <button disabled={loading} onClick={refresh} type="button">{loading ? "正在统计" : "刷新统计"}</button>
        </div>
      </header>

      {error && !statistics && (
        <div className="statistics-message" role="alert">
          <strong>统计暂时无法加载</strong>
          <p>其他资料工作区仍可继续使用。</p>
          <button onClick={refresh} type="button">重试</button>
        </div>
      )}

      {!statistics && !error && <p className="statistics-loading">正在汇总索引元数据...</p>}

      {statistics && (
        <>
          {error && <p className="statistics-inline-error" role="alert">刷新失败，当前继续显示上一次统计结果。</p>}
          <dl className="statistics-summary" aria-label="索引统计摘要">
            <Metric label="文档" value={formatCount(statistics.documentCount)} />
            <Metric label="主题" value={formatCount(statistics.topicCount)} />
            <Metric label="总文件大小" value={formatFileSize(statistics.totalSizeBytes)} />
            <Metric label="待整理" value={formatCount(statistics.pendingOrganizationCount)} />
            <Metric label="最近扫描失败" value={formatCount(statistics.failureCount)} tone={statistics.failureCount > 0 ? "warning" : undefined} />
          </dl>

          <div className="statistics-grid">
            <Distribution
              caption="按索引位置"
              emptyLabel="暂无来源分布"
              onRefresh={refresh}
              rows={statistics.bySource.map((item) => ({
                key: item.sourceId,
                label: item.displayName,
                count: item.count,
                onSelect: () => onFilterSelected({ sourceIds: [item.sourceId] }),
              }))}
              unit="个文件"
            />
            <Distribution
              caption="按扩展名"
              emptyLabel="暂无扩展名分布"
              onRefresh={refresh}
              rows={statistics.byExtension.map((item) => ({
                key: item.value || "no-extension",
                label: item.value ? `.${item.value}` : "无扩展名",
                count: item.count,
                onSelect: item.value ? () => onFilterSelected({ extensions: [item.value] }) : undefined,
              }))}
              unit="个文件"
            />
            <Distribution
              caption="按可用状态"
              emptyLabel="暂无状态分布"
              onRefresh={refresh}
              rows={statistics.byAvailability.map((item) => ({
                key: item.value,
                label: availabilityLabel(item.value),
                count: item.count,
                onSelect: isAvailability(item.value)
                  ? () => onFilterSelected({ availabilities: [item.value as DocumentAvailability] })
                  : undefined,
              }))}
              unit="个文件"
            />
            <Distribution
              caption="按归组置信度"
              emptyLabel="暂无归组置信度分布"
              onRefresh={refresh}
              rows={statistics.byGroupingConfidence.map((item) => ({
                key: item.value,
                label: confidenceLabel(item.value),
                count: item.count,
              }))}
              unit="个主题"
            />
          </div>
        </>
      )}
    </div>
  );
}

function Metric({ label, tone, value }: { label: string; tone?: "warning"; value: string }) {
  return <div data-tone={tone}><dt>{label}</dt><dd>{value}</dd></div>;
}

interface DistributionRow {
  key: string;
  label: string;
  count: number;
  onSelect?: () => void;
}

function Distribution({ caption, emptyLabel, onRefresh, rows, unit }: {
  caption: string;
  emptyLabel: string;
  onRefresh: () => void;
  rows: DistributionRow[];
  unit: string;
}) {
  const maximum = Math.max(...rows.map((row) => row.count), 1);
  return (
    <section className="statistics-panel">
      <h3>{caption}</h3>
      {rows.length === 0 ? (
        <div className="statistics-empty">
          <p>{emptyLabel}。完成索引扫描后可重新加载。</p>
          <button onClick={onRefresh} type="button">重新加载统计</button>
        </div>
      ) : (
        <table>
          <caption className="sr-only">{caption}</caption>
          <thead><tr><th scope="col">分组</th><th scope="col">数量</th></tr></thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.key}>
                <th scope="row">
                  {row.onSelect
                    ? <button aria-label={`按${row.label}筛选搜索`} onClick={row.onSelect} type="button">{row.label}</button>
                    : row.label}
                  <span className="statistics-bar" aria-hidden="true"><span style={{ width: `${(row.count / maximum) * 100}%` }} /></span>
                </th>
                <td>{formatCount(row.count)} {unit}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

function formatCount(value: number) {
  return new Intl.NumberFormat("zh-CN").format(value);
}

function formatFileSize(value: number) {
  if (value < 1024) return `${value} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let size = value / 1024;
  let unit = units[0];
  for (let index = 1; index < units.length && size >= 1024; index += 1) {
    size /= 1024;
    unit = units[index];
  }
  return `${new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 1 }).format(size)} ${unit}`;
}

function formatUpdatedAt(value?: string) {
  if (!value) return "暂无完成记录";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "更新时间未知";
  return new Intl.DateTimeFormat("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

function availabilityLabel(value: string) {
  return { available: "可用", missing: "缺失", inaccessible: "不可访问" }[value] ?? value;
}

function confidenceLabel(value: string) {
  return { manual: "人工确认", high: "高", medium: "中", low: "低" }[value] ?? value;
}

function isAvailability(value: string): value is "available" | "missing" | "inaccessible" {
  return value === "available" || value === "missing" || value === "inaccessible";
}
