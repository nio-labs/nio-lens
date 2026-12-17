import { describe, expect, it } from "vitest";
import { formatFullTimestamp, formatMessageTime, formatRelativeTime } from "./time";

describe("time formatting", () => {
  it("formats relative timestamps accurately", () => {
    const now = 1_700_000_000;
    expect(formatRelativeTime(now - 10, now)).toBe("just now");
    expect(formatRelativeTime(now - 300, now)).toBe("5m ago");
    expect(formatRelativeTime(now - 7200, now)).toBe("2h ago");
    expect(formatRelativeTime(now - 100_000, now)).toBe("yesterday");
    expect(formatRelativeTime(0, now)).toBe("");
  });

  it("formats message and full timestamps without throwing", () => {
    const epoch = 1_700_000_000;
    expect(formatMessageTime(epoch, epoch * 1000).length).toBeGreaterThan(0);
    expect(formatMessageTime(epoch, (epoch + 86400 * 3) * 1000)).toContain(",");
    expect(formatFullTimestamp(epoch).length).toBeGreaterThan(0);
    expect(formatFullTimestamp(0)).toBe("");
  });
});
