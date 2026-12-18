export interface HistoryNavResult {
  nextIndex: number;
  nextValue: string;
  nextDraft: string;
}

/**
 * Checks whether the caret is on the first line of a textarea so ArrowUp can trigger history.
 */
export function isCaretOnFirstLine(text: string, selectionStart: number, selectionEnd: number): boolean {
  if (selectionStart !== selectionEnd) return false;
  return !text.slice(0, selectionStart).includes("\n");
}

/**
 * Checks whether the caret is on the last line of a textarea so ArrowDown can trigger history.
 */
export function isCaretOnLastLine(text: string, selectionStart: number, selectionEnd: number): boolean {
  if (selectionStart !== selectionEnd) return false;
  return !text.slice(selectionStart).includes("\n");
}

/**
 * Steps backward (older) or forward (newer/draft) through user prompt history.
 * `promptsNewestFirst` has the most recent user prompt at index 0.
 */
export function stepPromptHistory(
  direction: "up" | "down",
  promptsNewestFirst: string[],
  currentIndex: number,
  currentText: string,
  savedDraft: string
): HistoryNavResult | null {
  if (promptsNewestFirst.length === 0) return null;

  if (direction === "up") {
    if (currentIndex === -1) {
      return {
        nextIndex: 0,
        nextValue: promptsNewestFirst[0],
        nextDraft: currentText,
      };
    }
    const nextIndex = Math.min(promptsNewestFirst.length - 1, currentIndex + 1);
    return {
      nextIndex,
      nextValue: promptsNewestFirst[nextIndex],
      nextDraft: savedDraft,
    };
  }

  if (currentIndex < 0) return null;
  if (currentIndex === 0) {
    return {
      nextIndex: -1,
      nextValue: savedDraft,
      nextDraft: savedDraft,
    };
  }
  const nextIndex = currentIndex - 1;
  return {
    nextIndex,
    nextValue: promptsNewestFirst[nextIndex],
    nextDraft: savedDraft,
  };
}
