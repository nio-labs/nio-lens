import { chromium } from "@playwright/test";
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const rootDir = resolve(__dirname, "..");
const outDir = resolve(rootDir, "docs/screenshots");
mkdirSync(outDir, { recursive: true });

function makeSampleFreezeFrameDataUrl() {
  // 1x1 dark slate PNG placeholder; CSS object-fill scales cleanly in the overlay preview.
  return "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
}

function tauriMockScript(windowLabel) {
  return ({ label, sampleUrl }) => {
    const listeners = new Map();
    let nextCbId = 1;
    const callbacks = new Map();

    const sessions = [
      {
        id: "w-1",
        title: "[Watch] error[E0308]: mismatched types",
        model: "agent:agy",
        ocrText: "error[E0308]: mismatched types --> src/lib.rs:42:18 | expected `u32`, found `&str`",
        imageDataUrl: sampleUrl,
        createdAt: Math.floor(Date.now() / 1000) - 60,
      },
      {
        id: "s-2",
        title: "Explain this TypeScript generic constraint",
        model: "mink-s",
        ocrText: "function pick<T, K extends keyof T>(obj: T, key: K): T[K]",
        imageDataUrl: sampleUrl,
        createdAt: Math.floor(Date.now() / 1000) - 420,
      },
      {
        id: "s-3",
        title: "Summarize Docker Compose healthcheck",
        model: "mink",
        ocrText: "healthcheck: test: ['CMD', 'curl', '-f', 'http://localhost:7460/health']",
        imageDataUrl: sampleUrl,
        createdAt: Math.floor(Date.now() / 1000) - 1800,
      },
    ];

    const messagesBySession = {
      "w-1": [
        {
          id: 1,
          sessionId: "w-1",
          role: "user",
          content: "Watched region changed. Diagnose any error or issue shown and suggest a concise fix.",
          createdAt: Math.floor(Date.now() / 1000) - 59,
        },
        {
          id: 2,
          sessionId: "w-1",
          role: "assistant",
          content:
            "### Root Cause\n`src/lib.rs:42` passes a `&str` where a `u32` is expected.\n\n### Fix\nParse the string slice before passing it in:\n\n```rust\nlet port: u32 = raw_port.trim().parse()?;\n```",
          createdAt: Math.floor(Date.now() / 1000) - 55,
        },
      ],
    };

    const status = {
      version: "0.3.4",
      cache: {
        modelsDir: "/home/user/.nioxs/models",
        fileCount: 5,
        totalBytes: 1717986918,
        minkSReady: true,
        minkReady: true,
      },
      settings: {
        hotkey: "Ctrl+Shift+L",
        defaultModel: "agent:agy",
        agyModel: "gemini-4-hydrogen-medium",
        idleUnloadMinutes: 5,
      },
      agents: [
        { id: "nio", label: "NioAI", command: "nio", installed: true },
        { id: "agy", label: "AGY", command: "agy", installed: true },
        { id: "claude", label: "Claude Code", command: "claude", installed: true },
        { id: "codex", label: "Codex CLI", command: "codex", installed: false },
        { id: "opencode", label: "OpenCode", command: "opencode", installed: true },
        { id: "kilo", label: "Kilo Code", command: "kilo", installed: false },
        { id: "gemini", label: "Gemini CLI", command: "gemini", installed: false },
      ],
    };

    const agyModels = [
      { id: "gemini-4-hydrogen-medium", label: "Gemini 4 Hydrogen (Medium)" },
      { id: "gemini-4-neon-medium", label: "Gemini 4 Neon (Medium)" },
      { id: "claude-sonnet-5-5-high", label: "Claude Sonnet 5.5 (High)" },
    ];

    window.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label },
        currentWebview: { label },
      },
      transformCallback(fn, once) {
        const id = nextCbId++;
        callbacks.set(id, { fn, once });
        return id;
      },
      unregisterCallback(id) {
        callbacks.delete(id);
      },
      async invoke(cmd, args = {}) {
        switch (cmd) {
          case "niolens_status":
            return status;
          case "list_sessions":
            return sessions;
          case "get_session_messages":
            return messagesBySession[args.sessionId] || [];
          case "get_watch_status":
            return {
              active: true,
              width: 840,
              height: 320,
              model: "agent:agy",
              errorsOnly: true,
            };
          case "list_agents":
            return status.agents;
          case "get_settings":
            return status.settings;
          case "list_agy_models":
            return agyModels;
          case "ask_selection":
            return {
              sessionId: "s-demo",
              ocrText: "error[E0308]: mismatched types",
              answer:
                "Parse the string to `u32` before passing it:\n\n```rust\nlet port: u32 = raw_port.parse()?;\n```",
            };
          case "plugin:event|listen": {
            const list = listeners.get(args.event) || [];
            list.push(args.handler);
            listeners.set(args.event, list);
            return args.handler;
          }
          case "plugin:event|unlisten":
            return null;
          default:
            return null;
        }
      },
    };

    window.__NIOLENS_EMIT__ = (eventName, payload) => {
      const ids = listeners.get(eventName) || [];
      for (const id of ids) {
        const entry = callbacks.get(id);
        if (entry?.fn) {
          entry.fn({ event: eventName, payload });
        }
      }
    };
  };
}

async function main() {
  const preview = spawn("npx", ["vite", "preview", "--port", "1429", "--strictPort"], {
    cwd: rootDir,
    stdio: "ignore",
  });

  const url = "http://127.0.0.1:1429";
  await new Promise((r) => setTimeout(r, 1500));

  const browser = await chromium.launch();
  try {
    const sampleUrl = makeSampleFreezeFrameDataUrl();

    // 1. Main Workspace (Chat + Watch Mode + Sidebar)
    const ctx1 = await browser.newContext({ viewport: { width: 960, height: 620 } });
    const page1 = await ctx1.newPage();
    await page1.addInitScript(tauriMockScript("main"), { label: "main", sampleUrl });
    await page1.goto(url, { waitUntil: "networkidle" });
    await page1.waitForTimeout(800);
    await page1.screenshot({ path: resolve(outDir, "workspace.png") });
    console.log("Saved docs/screenshots/workspace.png");

    // 2. Settings & CLI Agent Bridges
    await page1.getByRole("button", { name: "Settings" }).click();
    await page1.waitForTimeout(400);
    await page1.screenshot({ path: resolve(outDir, "settings.png") });
    console.log("Saved docs/screenshots/settings.png");
    await ctx1.close();

    // 3. Freeze-Frame Overlay + Selection Toolbar + Result Popup (over real workspace screenshot)
    const workspaceB64 = readFileSync(resolve(outDir, "workspace.png")).toString("base64");
    const overlayBgUrl = `data:image/png;base64,${workspaceB64}`;
    const ctx2 = await browser.newContext({ viewport: { width: 1120, height: 680 } });
    const page2 = await ctx2.newPage();
    await page2.addInitScript(tauriMockScript("overlay"), { label: "overlay", sampleUrl: overlayBgUrl });
    await page2.goto(url, { waitUntil: "networkidle" });
    await page2.waitForTimeout(500);
    await page2.evaluate((imgUrl) => {
      window.__NIOLENS_EMIT__("niolens://freeze-frame", {
        width: 1120,
        height: 680,
        dataUrl: imgUrl,
        isSample: false,
      });
    }, overlayBgUrl);
    await page2.waitForTimeout(200);
    await page2.mouse.move(140, 90);
    await page2.mouse.down();
    await page2.mouse.move(680, 250, { steps: 8 });
    await page2.mouse.up();
    await page2.waitForTimeout(300);
    await page2.getByRole("button", { name: "Fix this error" }).click();
    await page2.waitForTimeout(500);
    await page2.screenshot({ path: resolve(outDir, "overlay.png") });
    console.log("Saved docs/screenshots/overlay.png");
    await ctx2.close();
  } finally {
    await browser.close();
    preview.kill("SIGTERM");
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
