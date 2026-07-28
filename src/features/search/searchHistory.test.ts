import { beforeEach, describe, expect, it } from "vitest";

import {
  clearSearchHistory,
  readSearchHistory,
  recordSearch,
  removeSearchHistory,
  SEARCH_HISTORY_LIMIT,
} from "./searchHistory";

describe("searchHistory", () => {
  beforeEach(() => window.localStorage.clear());

  it("normalizes queries, removes duplicates, and keeps the latest query first", () => {
    recordSearch("  年度   计划  ", 1);
    recordSearch("年度 计划", 2);
    const history = recordSearch("ＮＥＷ", 3);
    recordSearch("new", 4);

    expect(history.map((entry) => entry.query)).toEqual(["ＮＥＷ", "年度 计划"]);
    expect(readSearchHistory()).toEqual([
      { query: "new", usedAt: 4 },
      { query: "年度 计划", usedAt: 2 },
    ]);
  });

  it("keeps at most twenty valid queries and supports single or complete clearing", () => {
    for (let index = 0; index < SEARCH_HISTORY_LIMIT + 4; index += 1) {
      recordSearch(`查询 ${index}`, index);
    }

    expect(readSearchHistory()).toHaveLength(SEARCH_HISTORY_LIMIT);
    expect(readSearchHistory()[0]?.query).toBe("查询 23");
    expect(removeSearchHistory("查询 23")[0]?.query).toBe("查询 22");
    expect(clearSearchHistory()).toEqual([]);
    expect(readSearchHistory()).toEqual([]);
  });

  it("ignores blank queries and damaged storage", () => {
    recordSearch("   ", 1);
    expect(readSearchHistory()).toEqual([]);

    window.localStorage.setItem("document-index.search-history", "{damaged");
    expect(readSearchHistory()).toEqual([]);
  });
});
