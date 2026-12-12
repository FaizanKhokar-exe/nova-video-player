import { describe, expect, it } from "vitest";
import { basename, clamp, formatBitrate, formatBytes, formatTime, parentDir, redact, relativeDay, resolutionLabel } from "./format";

describe("format", () => {
  it("formats time", () => {
    expect(formatTime(0)).toBe("0:00");
    expect(formatTime(65.9)).toBe("1:05");
    expect(formatTime(3725)).toBe("1:02:05");
    expect(formatTime(NaN)).toBe("0:00");
    expect(formatTime(null)).toBe("0:00");
    expect(formatTime(-4)).toBe("0:00");
  });
  it("formats sizes and bitrates", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(52428800000)).toBe("48.8 GB");
    expect(formatBitrate(57760000)).toBe("57.8 Mb/s");
    expect(formatBitrate(192000)).toBe("192 kb/s");
    expect(formatBitrate(null)).toBe("—");
  });
  it("labels resolutions", () => {
    expect(resolutionLabel(7680, 4320)).toContain("8K");
    expect(resolutionLabel(3840, 2160)).toContain("4K");
    expect(resolutionLabel(1920, 800)).toContain("1080p");
    expect(resolutionLabel(320, 240)).toContain("SD");
  });
  it("relative days", () => {
    const now = 1_000_000_000;
    expect(relativeDay(now - 10, now)).toBe("Today");
    expect(relativeDay(now - 86400 * 1.5, now)).toBe("Yesterday");
    expect(relativeDay(now - 86400 * 3, now)).toBe("3 days ago");
    expect(relativeDay(now - 86400 * 70, now)).toBe("2 mo ago");
  });
  it("clamps", () => { expect(clamp(5, 0, 3)).toBe(3); expect(clamp(-1, 0, 3)).toBe(0); });
  it("redacts private paths", () => {
    expect(redact(String.raw`Cannot open C:\Users\Ali\Videos\secret movie.mkv: error`)).toBe("Cannot open <path>");
    expect(redact(String.raw`open \\nas\share\x.mkv`)).toContain("<path>");
    expect(redact("opening /home/ali/v.mp4 now")).toBe("opening <path> now");
    expect(redact("hwdec d3d11va ok")).toBe("hwdec d3d11va ok");
  });
  it("path helpers", () => {
    expect(basename(String.raw`C:\a\Big.Buck.Bunny.mp4`)).toBe("Big.Buck.Bunny");
    expect(parentDir(String.raw`C:\a\b.mp4`)).toBe(String.raw`C:\a`);
    expect(parentDir("/x/y.mp4")).toBe("/x");
  });
});
