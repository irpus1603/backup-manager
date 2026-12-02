import { describe, expect, it } from "vitest";
import { defaultDestination, formatBytes, scheduleLabel } from "./format";

describe("format", () => {
  it("formatBytes", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(2 * 1024 ** 3)).toBe("2.0 GB");
  });
  it("scheduleLabel", () => {
    expect(scheduleLabel({ kind: "manual" })).toBe("manual");
    expect(scheduleLabel({ kind: "interval", minutes: 45 })).toBe("every 45 min");
    expect(scheduleLabel({ kind: "interval", minutes: 120 })).toBe("every 2 h");
    expect(scheduleLabel({ kind: "daily", hour: 2, minute: 0 })).toBe("daily 02:00");
  });
  it("defaultDestination", () => {
    expect(defaultDestination("/Volumes/Drive/Backups", "/Users/me/code/my-api")).toBe(
      "/Volumes/Drive/Backups/my-api",
    );
    expect(defaultDestination(null, "/x/y")).toBe("");
  });
});
