import { describe, expect, it } from "vitest";
import { escapeHtml, parseMarkdownBlocks, renderInlineMarkdown } from "./markdown";

describe("markdown parser", () => {
  it("escapes HTML to prevent XSS", () => {
    expect(escapeHtml('<script>alert("x")</script>')).toBe(
      "&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;"
    );
  });

  it("parses headings, lists, quotes, and fenced code blocks", () => {
    const md = [
      "### Root Cause",
      "> Check line 42",
      "- Item one",
      "- Item two",
      "```rust",
      "let x: u32 = 1;",
      "```",
    ].join("\n");

    const blocks = parseMarkdownBlocks(md);
    expect(blocks).toEqual([
      { type: "heading", level: 3, text: "Root Cause" },
      { type: "quote", text: "Check line 42" },
      { type: "list", ordered: false, items: ["Item one", "Item two"] },
      { type: "code", lang: "rust", body: "let x: u32 = 1;" },
    ]);
  });

  it("renders inline bold, code, and links", () => {
    const html = renderInlineMarkdown("**Fix** `src/lib.rs` via [docs](https://example.com)");
    expect(html).toContain("<strong");
    expect(html).toContain("<code");
    expect(html).toContain('href="https://example.com"');
  });
});
