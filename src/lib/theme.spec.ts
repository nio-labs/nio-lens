import { describe, expect, it } from "vitest";
import { applyTheme, currentTheme } from "./theme";

describe("theme helper", () => {
  it("applies dark and light modes to document root", () => {
    applyTheme("light");
    expect(currentTheme.value).toBe("light");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");

    applyTheme("dark");
    expect(currentTheme.value).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
  });
});
