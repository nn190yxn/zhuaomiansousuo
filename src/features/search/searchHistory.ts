const STORAGE_KEY = "document-index.search-history";
export const SEARCH_HISTORY_LIMIT = 20;

export interface SearchHistoryEntry {
  query: string;
  usedAt: number;
}

export function readSearchHistory(): SearchHistoryEntry[] {
  try {
    const value: unknown = JSON.parse(window.localStorage.getItem(STORAGE_KEY) ?? "[]");
    if (!Array.isArray(value)) return [];
    const seen = new Set<string>();
    return value
      .filter(isSearchHistoryEntry)
      .map((entry) => ({ query: normalizeWhitespace(entry.query), usedAt: entry.usedAt }))
      .filter((entry) => entry.query.length > 0)
      .sort((left, right) => right.usedAt - left.usedAt)
      .filter((entry) => {
        const key = comparisonKey(entry.query);
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      })
      .slice(0, SEARCH_HISTORY_LIMIT);
  } catch {
    return [];
  }
}

export function recordSearch(query: string, usedAt = Date.now()): SearchHistoryEntry[] {
  const normalizedQuery = normalizeWhitespace(query);
  if (!normalizedQuery) return readSearchHistory();
  const key = comparisonKey(normalizedQuery);
  const next = [
    { query: normalizedQuery, usedAt },
    ...readSearchHistory().filter((entry) => comparisonKey(entry.query) !== key),
  ].slice(0, SEARCH_HISTORY_LIMIT);
  writeSearchHistory(next);
  return next;
}

export function removeSearchHistory(query: string): SearchHistoryEntry[] {
  const key = comparisonKey(query);
  const next = readSearchHistory().filter((entry) => comparisonKey(entry.query) !== key);
  writeSearchHistory(next);
  return next;
}

export function clearSearchHistory(): SearchHistoryEntry[] {
  writeSearchHistory([]);
  return [];
}

function writeSearchHistory(entries: SearchHistoryEntry[]) {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(entries));
  } catch {
    // Search remains usable when browser storage is unavailable.
  }
}

function normalizeWhitespace(value: string) {
  return value.trim().replace(/\s+/gu, " ");
}

function comparisonKey(value: string) {
  return normalizeWhitespace(value).normalize("NFKC").toLocaleLowerCase();
}

function isSearchHistoryEntry(value: unknown): value is SearchHistoryEntry {
  if (!value || typeof value !== "object") return false;
  const entry = value as Partial<SearchHistoryEntry>;
  return typeof entry.query === "string" && Number.isFinite(entry.usedAt) && Number(entry.usedAt) >= 0;
}
