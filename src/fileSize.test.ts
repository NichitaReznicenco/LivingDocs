import { describe, expect, it } from "vitest";

import { formatSize } from "./fileSize";

describe("formatSize", () => {
  it.each([
    [0, "0 Б"],
    [512, "512 Б"],
    [1024, "1,0 КБ"],
    [10_239, "10 КБ"],
    [1_003_520, "980 КБ"],
    [1_048_575, "1,0 МБ"],
    [1_468_006, "1,4 МБ"],
    [27_262_976, "26 МБ"],
    [5_368_709_120, "5,0 ГБ"],
  ])("tells %i bytes as «%s»", (bytes, told) => {
    expect(formatSize(bytes)).toBe(told);
  });
});
