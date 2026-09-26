import { describe, expect, it } from "vitest";
import { formatNumber, formatPercent } from "./format";

describe("formatters", () => {
  it("does not turn unknown values into zero", () => {
    expect(formatNumber(null)).toBe("—");
    expect(formatPercent(null)).toBe("未知");
  });

  it("keeps over-window percentages visible", () => {
    expect(formatPercent(103.25)).toBe("103.3%");
  });
});
