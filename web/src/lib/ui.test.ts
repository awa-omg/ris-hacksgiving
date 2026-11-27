import { describe, expect, it } from "vitest";

import { count, modelLabel, money, percent, points, shortHash } from "./ui";

describe("formatting", () => {
  it("formats percentages and points", () => {
    expect(percent(0.41)).toBe("41.0%");
    expect(percent(null)).toBe("—");
    expect(points(0.125)).toBe("+12.5 pp");
    expect(points(null)).toBe("—");
  });

  it("formats money and counts", () => {
    expect(money(0.0733)).toBe("$0.0733");
    expect(count(2000)).toBe("2,000");
  });

  it("shortens hashes and model names", () => {
    expect(shortHash("abcdef0123456789")).toBe("abcdef012345");
    expect(modelLabel("dphn/deepseek-ai/DeepSeek-V4.1-Flash")).toBe("DeepSeek-V4.1-Flash");
  });
});
