import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { HighlightedText } from "./HighlightedText";

describe("HighlightedText", () => {
  it("renders Unicode character ranges without splitting emoji", () => {
    const { container } = render(<p><HighlightedText ranges={[{ start: 2, end: 4 }]} text="A😀年度计划" /></p>);

    expect(container).toHaveTextContent("A😀年度计划");
    expect(screen.getByText("年度").tagName).toBe("MARK");
  });

  it("merges adjacent ranges and keeps user HTML as text", () => {
    const value = "<img src=x onerror=alert(1)>年度";
    const start = Array.from(value).length - 2;
    const { container } = render(
      <p><HighlightedText ranges={[{ start, end: start + 1 }, { start: start + 1, end: start + 2 }]} text={value} /></p>,
    );

    expect(container.querySelectorAll("mark")).toHaveLength(1);
    expect(container.querySelector("img")).toBeNull();
    expect(container).toHaveTextContent(value);
  });

  it("falls back to plain text for invalid ranges", () => {
    const { container } = render(<p><HighlightedText ranges={[{ start: -1, end: 20 }]} text="年度计划" /></p>);

    expect(container).toHaveTextContent("年度计划");
    expect(container.querySelector("mark")).toBeNull();
  });
});
