import { expect, test } from "@playwright/test";

const MOCK_SESSION = {
  id: "s-1",
  title: "Teal Color Check",
  model: "mink-s",
  ocrText: "Sample OCR text",
  imageDataUrl:
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAEElEQVR4nGP4z8DwH4bRBQAWfQMBqU4iYQAAAABJRU5ErkJggg==",
  createdAt: 1766040000,
};

const MOCK_MESSAGES = [
  {
    id: 1,
    sessionId: "s-1",
    role: "user",
    content: "What color is this?",
    createdAt: 1766040001,
  },
  {
    id: 2,
    sessionId: "s-1",
    role: "assistant",
    content: "The captured region is teal (#0E7C7B).",
    createdAt: 1766040002,
    model: "Mink S",
  },
];

test.beforeEach(async ({ page }) => {
  await page.addInitScript(
    ({ session, messages }) => {
      const listeners = new Map<number, { event: string }>();
      let nextCbId = 1;
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main" },
        },
        convertFileSrc: (src: string) => src,
        transformCallback: (fn: unknown) => {
          const id = nextCbId++;
          (window as unknown as Record<string, unknown>)[`__cb_${id}`] = fn;
          return id;
        },
        invoke: async (cmd: string) => {
          switch (cmd) {
            case "niolens_status":
              return {
                version: "0.5.1",
                cache: {
                  modelsDir: "/tmp/models",
                  fileCount: 1,
                  totalBytes: 1024 * 1024,
                  minkSReady: true,
                  minkReady: false,
                },
                settings: {
                  defaultModel: "mink-s",
                  agyModel: null,
                  hotkey: "Ctrl+Shift+L",
                  idleUnloadMinutes: 5,
                  autoPinWatch: true,
                  presets: [{ label: "Explain", prompt: "Explain this" }],
                },
                agents: [{ id: "agy", label: "AGY", command: "agy", installed: true }],
              };
            case "list_sessions":
            case "search_sessions":
              return [session];
            case "get_session_messages":
              return messages;
            case "get_watch_status":
              return {
                running: false,
                errorsOnly: true,
                intervalMs: 2000,
                alertCount: 0,
                lastStatus: "Idle",
              };
            case "get_capture_diagnostics":
              return {
                os: "linux",
                displayServer: "wayland",
                monitorCount: 1,
                captureReady: true,
                note: null,
              };
            case "get_system_health":
              return {
                nioxsRunning: true,
                ocrReady: true,
                dbBytes: 65536,
              };
            case "inspect_session_visuals":
              return "4x4px, dominant colors: teal (#0E7C7B, 100%)";
            case "list_agy_models":
              return [];
            case "plugin:event|listen":
              listeners.set(nextCbId, { event: "mock" });
              return nextCbId;
            case "plugin:event|unlisten":
              return null;
            default:
              return null;
          }
        },
      };
    },
    { session: MOCK_SESSION, messages: MOCK_MESSAGES }
  );
});

test("renders chat with model badge, header menu, capture inspector, and system health", async ({
  page,
}) => {
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "Teal Color Check" })).toBeVisible();
  await expect(page.getByText("The captured region is teal (#0E7C7B).")).toBeVisible();
  await expect(page.getByText("Mink S", { exact: true }).first()).toBeVisible();

  // Open ... chat menu and filter messages, then close with Escape
  await page.getByTitle("Chat actions (Filter, Export, Delete)").click();
  const filterInput = page.getByPlaceholder("Filter messages...");
  await expect(filterInput).toBeVisible();
  await filterInput.fill("teal");
  await expect(page.getByText("The captured region is teal (#0E7C7B).")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(filterInput).toBeHidden();

  // Open Capture Inspector modal via thumbnail and close with Escape
  await page.getByTitle("Inspect capture (zoom, OCR & colors)").click();
  await expect(page.getByText("Capture Inspector — Teal Color Check")).toBeVisible();
  await expect(page.getByText("4x4px, dominant colors: teal (#0E7C7B, 100%)")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByText("Capture Inspector — Teal Color Check")).toBeHidden();

  // Open Settings and verify System Health card
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByText("System Health")).toBeVisible();
  await expect(page.getByText("NioXS Gateway")).toBeVisible();
  await expect(page.getByText("Local OCR (Tesseract)")).toBeVisible();
});
