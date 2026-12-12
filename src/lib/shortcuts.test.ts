import { describe, expect, it } from "vitest";
import { ACTIONS, buildKeymap, comboFromEvent, findConflict, prettyCombo } from "./shortcuts";

const ev = (key: string, o: Partial<{ ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }> = {}) =>
  ({ key, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, ...o });

describe("shortcuts", () => {
  it("normalises key events", () => {
    expect(comboFromEvent(ev(" "))).toBe("Space");
    expect(comboFromEvent(ev("K", { shiftKey: true }))).toBe("Shift+k");
    expect(comboFromEvent(ev("o", { ctrlKey: true }))).toBe("Ctrl+o");
    expect(comboFromEvent(ev("o", { metaKey: true }))).toBe("Ctrl+o");
    expect(comboFromEvent(ev("ArrowLeft", { shiftKey: true }))).toBe("Shift+ArrowLeft");
    expect(comboFromEvent(ev("}", { shiftKey: true }))).toBe("}");
    expect(comboFromEvent(ev("Shift", { shiftKey: true }))).toBeNull();
  });
  it("default keymap has no duplicate combos across actions", () => {
    const seen = new Map<string, string>();
    for (const a of ACTIONS) for (const c of a.defaults) {
      expect(seen.get(c), `${c} used by ${seen.get(c)} and ${a.id}`).toBeUndefined();
      seen.set(c, a.id);
    }
    expect(buildKeymap({}).get("Space")).toBe("play_pause");
  });
  it("overrides replace defaults for that action only", () => {
    const m = buildKeymap({ play_pause: "p2" });
    expect(m.get("p2")).toBe("play_pause");
    expect(m.get("Space")).toBeUndefined();
    expect(m.get("f")).toBe("fullscreen");
  });
  it("detects conflicts", () => {
    expect(findConflict({}, "mute", "f")).toBe("fullscreen");
    expect(findConflict({}, "fullscreen", "f")).toBeNull();
    expect(findConflict({}, "mute", "F9")).toBeNull();
  });
  it("prettifies", () => {
    expect(prettyCombo("Shift+ArrowLeft")).toBe("Shift+←");
    expect(prettyCombo("Ctrl+o")).toBe("Ctrl+O");
    expect(prettyCombo("m")).toBe("M");
  });
});
