import { describe, expect, it } from "vitest";
import { isCaretOnFirstLine, isCaretOnLastLine, stepPromptHistory } from "./promptHistory";

describe("promptHistory", () => {
  it("cycles up and down while preserving unsent draft", () => {
    const history = ["second prompt", "first prompt"];

    const up1 = stepPromptHistory("up", history, -1, "wip", "");
    expect(up1).toEqual({ nextIndex: 0, nextValue: "second prompt", nextDraft: "wip" });

    const up2 = stepPromptHistory("up", history, 0, "second prompt", "wip");
    expect(up2).toEqual({ nextIndex: 1, nextValue: "first prompt", nextDraft: "wip" });

    const down1 = stepPromptHistory("down", history, 1, "first prompt", "wip");
    expect(down1).toEqual({ nextIndex: 0, nextValue: "second prompt", nextDraft: "wip" });

    const down2 = stepPromptHistory("down", history, 0, "second prompt", "wip");
    expect(down2).toEqual({ nextIndex: -1, nextValue: "wip", nextDraft: "wip" });
  });

  it("detects first and last line caret positions for multiline inputs", () => {
    const multi = "line1\nline2";
    expect(isCaretOnFirstLine(multi, 2, 2)).toBe(true);
    expect(isCaretOnFirstLine(multi, 7, 7)).toBe(false);
    expect(isCaretOnLastLine(multi, 7, 7)).toBe(true);
    expect(isCaretOnLastLine(multi, 2, 2)).toBe(false);
  });
});
