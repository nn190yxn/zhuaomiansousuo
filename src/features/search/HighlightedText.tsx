import { Fragment } from "react";

import type { TextRange } from "../../domain/models";

interface HighlightedTextProps {
  ranges: TextRange[];
  text: string;
}

export function HighlightedText({ ranges, text }: HighlightedTextProps) {
  const characters = Array.from(text);
  const normalized = normalizeRanges(ranges, characters.length);
  if (!normalized) return text;

  let position = 0;
  return normalized.map((range, index) => {
    const before = characters.slice(position, range.start).join("");
    const match = characters.slice(range.start, range.end).join("");
    position = range.end;
    const after = index === normalized.length - 1 ? characters.slice(position).join("") : "";
    return (
      <Fragment key={`${range.start}-${range.end}`}>
        {before}
        <mark>{match}</mark>
        {after}
      </Fragment>
    );
  });
}

function normalizeRanges(ranges: TextRange[], length: number): TextRange[] | undefined {
  if (ranges.length === 0) return undefined;
  const sorted = ranges.map((range) => ({ ...range })).sort((left, right) => left.start - right.start || left.end - right.end);
  if (sorted.some((range) => !Number.isInteger(range.start)
    || !Number.isInteger(range.end)
    || range.start < 0
    || range.start >= range.end
    || range.end > length)) return undefined;

  const merged: TextRange[] = [];
  for (const range of sorted) {
    const previous = merged.at(-1);
    if (previous && range.start <= previous.end) {
      previous.end = Math.max(previous.end, range.end);
    } else {
      merged.push(range);
    }
  }
  return merged;
}
