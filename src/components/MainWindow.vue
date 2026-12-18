<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  ArrowDownTrayIcon,
  ArrowPathIcon,
  BookmarkIcon,
  CameraIcon,
  ChatBubbleLeftRightIcon,
  CheckCircleIcon,
  CheckIcon,
  ChevronDoubleLeftIcon,
  ChevronDoubleRightIcon,
  Cog6ToothIcon,
  DocumentDuplicateIcon,
  EllipsisHorizontalIcon,
  EyeIcon,
  MagnifyingGlassIcon,
  MicrophoneIcon,
  MoonIcon,
  PaperAirplaneIcon,
  PhotoIcon,
  PlusIcon,
  StopIcon,
  SunIcon,
  TrashIcon,
  XMarkIcon,
} from "@heroicons/vue/24/outline";
import { useVoiceInput } from "../composables/useVoiceInput";
import {
  isCaretOnFirstLine,
  isCaretOnLastLine,
  stepPromptHistory,
} from "../lib/promptHistory";
import { currentTheme, toggleTheme } from "../lib/theme";
import { formatFullTimestamp, formatMessageTime, formatRelativeTime } from "../lib/time";
import MarkdownMessage from "./MarkdownMessage.vue";

interface CacheStats {
  modelsDir: string;
  fileCount: number;
  totalBytes: number;
  minkSReady: boolean;
  minkReady: boolean;
}

interface OverlayPreset {
  label: string;
  prompt: string;
}

interface LensSettings {
  hotkey: string;
  defaultModel: string;
  agyModel: string | null;
  idleUnloadMinutes: number;
  presets: OverlayPreset[];
  autoPinWatch: boolean;
  hfEndpoint: string | null;
  streamTimeoutSecs: number;
  computeDevice: "auto" | "cpu" | "gpu";
}

interface AgyModelOption {
  id: string;
  label: string;
}

interface AgentInfo {
  id: string;
  label: string;
  command: string;
  installed: boolean;
}

interface UpdateInfo {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseUrl: string;
}

interface CaptureDiagnostics {
  os: string;
  displayServer: string;
  monitorCount: number;
  captureReady: boolean;
  note: string | null;
}

interface AppStatus {
  version: string;
  cache: CacheStats;
  settings: LensSettings;
  agents: AgentInfo[];
}

interface SessionSummary {
  id: string;
  title: string;
  model: string;
  ocrText: string;
  imageDataUrl: string | null;
  createdAt: number;
  matchSnippet?: string;
}

interface ChatMessage {
  id: number;
  sessionId: string;
  role: string;
  content: string;
  createdAt: number;
  model?: string | null;
  durationMs?: number | null;
  tokensPerSec?: number | null;
}

interface DownloadProgress {
  modelId: string;
  downloadedBytes: number;
  totalBytes: number | null;
  done: boolean;
}

interface StreamToken {
  requestId: string;
  token: string;
  done: boolean;
}

interface WatchStatus {
  active: boolean;
  width: number;
  height: number;
  model: string;
  errorsOnly: boolean;
}

const HOTKEY_PRESETS = [
  "Ctrl+Shift+L",
  "Alt+Shift+Space",
  "Ctrl+Shift+Space",
  "Ctrl+Alt+L",
];

const activeTab = ref<"chat" | "settings">("chat");
const status = ref<AppStatus | null>(null);
const captureDiag = ref<CaptureDiagnostics | null>(null);
const checkingUpdate = ref(false);
const updateInfo = ref<UpdateInfo | null>(null);
const sessions = ref<SessionSummary[]>([]);
const activeSessionId = ref<string | null>(null);
const messages = ref<ChatMessage[]>([]);
const sidebarSearch = ref("");
const messageSearch = ref("");

const followUpPrompt = ref("");
const historyIdx = ref(-1);
const draftPrompt = ref("");
const chatScrollRef = ref<HTMLElement | null>(null);
const composerRef = ref<HTMLTextAreaElement | null>(null);
const chatModel = ref<string>("mink-s");
const chatAgyModel = ref<string>("");
const chatNioModel = ref<string>("");
const agyModels = ref<AgyModelOption[]>([]);
const nioModels = ref<AgyModelOption[]>([]);
const sending = ref(false);
const streamingAnswer = ref("");
const activeRequestId = ref<string | null>(null);

const downloadingModel = ref<string | null>(null);
const startingNioxs = ref(false);
const progress = ref<DownloadProgress | null>(null);
const showModelModal = ref(false);
const modalTargetModel = ref<"mink-s" | "mink">("mink-s");
interface SystemHealth {
  nioxsRunning: boolean;
  ocrReady: boolean;
  dbBytes: number;
}

const confirmDeleteId = ref<string | null>(null);
const confirmClearAll = ref(false);
const inspectorOpen = ref(false);
const inspectorVisuals = ref("");
const copiedOcr = ref(false);
const chatMenuOpen = ref(false);
const copiedMsgId = ref<number | null>(null);
const systemHealth = ref<SystemHealth | null>(null);
const vacuumingDb = ref(false);
const watchStatus = ref<WatchStatus | null>(null);
const isSidebarCollapsed = ref(localStorage.getItem("niolens_sidebar_collapsed") === "true");
const sidebarWidth = ref(
  Math.min(420, Math.max(180, Number(localStorage.getItem("niolens_sidebar_width")) || 256))
);
const isResizingSidebar = ref(false);

function toggleSidebar() {
  isSidebarCollapsed.value = !isSidebarCollapsed.value;
  localStorage.setItem("niolens_sidebar_collapsed", String(isSidebarCollapsed.value));
}

function startSidebarResize(e: PointerEvent) {
  e.preventDefault();
  isResizingSidebar.value = true;
  const onMove = (ev: PointerEvent) => {
    sidebarWidth.value = Math.min(420, Math.max(180, ev.clientX));
  };
  const onUp = () => {
    isResizingSidebar.value = false;
    localStorage.setItem("niolens_sidebar_width", String(sidebarWidth.value));
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}
const DEFAULT_PRESETS: OverlayPreset[] = [
  { label: "Explain", prompt: "Explain clearly what is shown in this capture." },
  { label: "Fix Error", prompt: "Diagnose the error shown and give a concise fix." },
  { label: "Translate", prompt: "Translate the text in this capture to English cleanly." },
  { label: "Extract Table", prompt: "Extract any structured data or table as clean Markdown." },
];

const settingsForm = ref<LensSettings>({
  hotkey: "Ctrl+Shift+L",
  defaultModel: "mink-s",
  agyModel: null,
  idleUnloadMinutes: 5,
  presets: DEFAULT_PRESETS.map((p) => ({ ...p })),
  autoPinWatch: false,
  hfEndpoint: null,
  streamTimeoutSecs: 120,
  computeDevice: "auto",
});
const notice = ref<string | null>(null);

const {
  listening: voiceListening,
  voiceError,
  toggle: toggleVoice,
} = useVoiceInput((text) => {
  followUpPrompt.value = text;
});

let unlistenProgress: UnlistenFn | null = null;
let unlistenSessions: UnlistenFn | null = null;
let unlistenOpenSession: UnlistenFn | null = null;
let unlistenToken: UnlistenFn | null = null;
let unlistenWatchStatus: UnlistenFn | null = null;

const activeSession = computed(
  () => sessions.value.find((s) => s.id === activeSessionId.value) ?? null
);

const userPromptHistory = computed(() =>
  messages.value
    .filter((m) => m.role === "user")
    .map((m) => m.content)
    .reverse()
);

const filteredMessages = computed(() => {
  const q = messageSearch.value.trim().toLowerCase();
  if (!q) return messages.value;
  return messages.value.filter((m) => m.content.toLowerCase().includes(q));
});

let searchTimer: ReturnType<typeof setTimeout> | null = null;
watch(sidebarSearch, (val) => {
  if (searchTimer) clearTimeout(searchTimer);
  searchTimer = setTimeout(async () => {
    try {
      sessions.value = await invoke<SessionSummary[]>("search_sessions", {
        query: val,
      });
    } catch {
      // ignore transient search errors
    }
  }, 120);
});

const cacheMb = computed(() =>
  status.value ? (status.value.cache.totalBytes / (1024 * 1024)).toFixed(1) : "0.0"
);

function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms}ms`;
  return `${(ms / 1000).toFixed(1)}s`;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

const downloadPercent = computed(() => {
  if (!progress.value?.totalBytes) return null;
  return Math.min(
    100,
    Math.round((progress.value.downloadedBytes / progress.value.totalBytes) * 100)
  );
});

async function refreshAll() {
  const q = sidebarSearch.value.trim();
  const [st, list, ws, diag, health] = await Promise.all([
    invoke<AppStatus>("niolens_status"),
    q
      ? invoke<SessionSummary[]>("search_sessions", { query: q })
      : invoke<SessionSummary[]>("list_sessions"),
    invoke<WatchStatus>("get_watch_status"),
    invoke<CaptureDiagnostics>("get_capture_diagnostics"),
    invoke<SystemHealth>("get_system_health").catch(() => null),
  ]);
  status.value = st;
  captureDiag.value = diag;
  watchStatus.value = ws;
  systemHealth.value = health;
  settingsForm.value = { ...st.settings };
  if (st.settings.agyModel) {
    chatAgyModel.value = st.settings.agyModel;
  }
  sessions.value = list;
  if (st.agents.some((a) => a.id === "agy" && a.installed) && agyModels.value.length === 0) {
    invoke<AgyModelOption[]>("list_agy_models")
      .then((mods) => {
        agyModels.value = mods;
      })
      .catch(() => {});
  }
  if (st.agents.some((a) => a.id === "nio" && a.installed) && nioModels.value.length === 0) {
    invoke<AgyModelOption[]>("list_nio_models")
      .then((mods) => {
        nioModels.value = mods;
      })
      .catch(() => {});
  }
  if (activeSessionId.value && list.some((s) => s.id === activeSessionId.value)) {
    await selectSession(activeSessionId.value);
  } else if (list.length > 0) {
    await selectSession(list[0].id);
  } else {
    activeSessionId.value = null;
    messages.value = [];
  }
}

function scrollChatToBottom() {
  void nextTick(() => {
    if (chatScrollRef.value) {
      chatScrollRef.value.scrollTop = chatScrollRef.value.scrollHeight;
    }
  });
}

watch(
  () => [messages.value.length, streamingAnswer.value],
  () => {
    scrollChatToBottom();
  }
);

async function selectSession(id: string) {
  activeSessionId.value = id;
  activeTab.value = "chat";
  historyIdx.value = -1;
  draftPrompt.value = "";
  const session = sessions.value.find((s) => s.id === id);
  if (session) {
    chatModel.value = session.model || "mink-s";
  }
  messages.value = await invoke<ChatMessage[]>("get_session_messages", { sessionId: id });
}

async function handleDeleteSession(id: string) {
  if (confirmDeleteId.value !== id) {
    confirmDeleteId.value = id;
    return;
  }
  confirmDeleteId.value = null;
  chatMenuOpen.value = false;
  await invoke("delete_session", { sessionId: id });
  if (activeSessionId.value === id) {
    activeSessionId.value = null;
    messages.value = [];
  }
  await refreshAll();
}

async function handleNewChat() {
  notice.value = null;
  try {
    const created = await invoke<SessionSummary>("create_casual_session", {
      model: status.value?.settings.defaultModel || null,
    });
    if (!sessions.value.some((s) => s.id === created.id)) {
      sessions.value = [created, ...sessions.value];
    }
    activeSessionId.value = created.id;
    messages.value = [];
    historyIdx.value = -1;
    draftPrompt.value = "";
    chatModel.value = created.model;
    activeTab.value = "chat";
    await nextTick();
    composerRef.value?.focus();
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleClearAllSessions() {
  if (!confirmClearAll.value) {
    confirmClearAll.value = true;
    return;
  }
  confirmClearAll.value = false;
  activeSessionId.value = null;
  messages.value = [];
  await invoke("clear_sessions");
  await refreshAll();
}

async function handleCaptureNow() {
  notice.value = null;
  try {
    await invoke("start_capture");
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleOpenImage() {
  notice.value = null;
  try {
    await invoke<boolean>("open_image_in_overlay");
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleSendFollowUp() {
  const q = followUpPrompt.value.trim();
  if (!q || !activeSessionId.value || sending.value) return;

  if (chatModel.value === "mink-s" || chatModel.value === "mink") {
    status.value = await invoke<AppStatus>("niolens_status");
    if (chatModel.value === "mink-s" && !status.value.cache.minkSReady) {
      modalTargetModel.value = "mink-s";
      showModelModal.value = true;
      return;
    }
    if (chatModel.value === "mink" && !status.value.cache.minkReady) {
      modalTargetModel.value = "mink";
      showModelModal.value = true;
      return;
    }
  }

  const sid = activeSessionId.value;
  const requestId = `${Date.now()}`;
  activeRequestId.value = requestId;
  sending.value = true;
  streamingAnswer.value = "";
  followUpPrompt.value = "";
  historyIdx.value = -1;
  draftPrompt.value = "";

  messages.value.push({
    id: Date.now(),
    sessionId: sid,
    role: "user",
    content: q,
    createdAt: Math.floor(Date.now() / 1000),
  });

  try {
    await invoke<string>("send_chat_message", {
      sessionId: sid,
      prompt: q,
      requestId,
      model: chatModel.value,
      agentModel:
        chatModel.value === "agent:agy" && chatAgyModel.value
          ? chatAgyModel.value
          : chatModel.value === "agent:nio" && chatNioModel.value
            ? chatNioModel.value
            : null,
    });
    messages.value = await invoke<ChatMessage[]>("get_session_messages", { sessionId: sid });
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    notice.value = msg;
    if (msg.includes("127.0.0.1:7460") && (chatModel.value === "mink-s" || chatModel.value === "mink")) {
      modalTargetModel.value = chatModel.value;
      showModelModal.value = true;
    }
  } finally {
    sending.value = false;
    streamingAnswer.value = "";
    activeRequestId.value = null;
  }
}

async function handleStartNioxs() {
  startingNioxs.value = true;
  notice.value = null;
  try {
    await invoke("start_nioxs");
    showModelModal.value = false;
    await refreshAll();
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  } finally {
    startingNioxs.value = false;
  }
}

async function handleRestartNioxs() {
  startingNioxs.value = true;
  notice.value = null;
  try {
    await invoke("restart_nioxs");
    await refreshAll();
    notice.value = `NioXS restarted (${settingsForm.value.computeDevice.toUpperCase()})`;
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  } finally {
    startingNioxs.value = false;
  }
}

async function handleDownload(modelId: "mink-s" | "mink") {
  downloadingModel.value = modelId;
  notice.value = null;
  try {
    await invoke("download_model", { modelId });
    await refreshAll();
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  } finally {
    downloadingModel.value = null;
  }
}

async function handleStopWatch() {
  watchStatus.value = await invoke<WatchStatus>("stop_watch");
}

async function handleToggleWatchErrorsOnly() {
  if (!watchStatus.value) return;
  watchStatus.value = await invoke<WatchStatus>("set_watch_errors_only", {
    errorsOnly: !watchStatus.value.errorsOnly,
  });
}

function handleComposerKeydown(e: KeyboardEvent) {
  if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
  const el = e.target as HTMLTextAreaElement | null;
  const start = el?.selectionStart ?? 0;
  const end = el?.selectionEnd ?? 0;
  const text = followUpPrompt.value;
  if (e.key === "ArrowUp" && !isCaretOnFirstLine(text, start, end)) return;
  if (e.key === "ArrowDown" && !isCaretOnLastLine(text, start, end)) return;

  const dir = e.key === "ArrowUp" ? "up" : "down";
  const next = stepPromptHistory(
    dir,
    userPromptHistory.value,
    historyIdx.value,
    text,
    draftPrompt.value
  );
  if (!next) return;
  e.preventDefault();
  historyIdx.value = next.nextIndex;
  draftPrompt.value = next.nextDraft;
  followUpPrompt.value = next.nextValue;
  void nextTick(() => {
    if (composerRef.value) {
      const len = followUpPrompt.value.length;
      composerRef.value.setSelectionRange(len, len);
    }
  });
}

async function handleOpenPrivacySettings() {
  try {
    await invoke("open_privacy_settings");
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleStopGenerating() {
  if (!sending.value || !activeRequestId.value) return;
  await invoke("cancel_stream", { requestId: activeRequestId.value }).catch(() => {});
}

async function handleVacuumDb() {
  vacuumingDb.value = true;
  try {
    const newBytes = await invoke<number>("vacuum_database");
    if (systemHealth.value) {
      systemHealth.value = { ...systemHealth.value, dbBytes: newBytes };
    }
    notice.value = "Database compacted.";
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  } finally {
    vacuumingDb.value = false;
  }
}

async function handleCheckUpdate() {
  checkingUpdate.value = true;
  notice.value = null;
  try {
    updateInfo.value = await invoke<UpdateInfo>("check_for_update");
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  } finally {
    checkingUpdate.value = false;
  }
}

async function handleSaveSettings() {
  notice.value = null;
  try {
    const cleaned = {
      ...settingsForm.value,
      presets: settingsForm.value.presets.filter(
        (p) => p.label.trim().length > 0 && p.prompt.trim().length > 0
      ),
    };
    const saved = await invoke<LensSettings>("update_settings", {
      settings: cleaned,
    });
    settingsForm.value = saved;
    chatModel.value = saved.defaultModel;
    chatAgyModel.value = saved.agyModel ?? "";
    await refreshAll();
    notice.value = "Settings saved";
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  }
}

function addPreset() {
  settingsForm.value.presets.push({ label: "New Preset", prompt: "" });
}

function removePreset(index: number) {
  settingsForm.value.presets.splice(index, 1);
}

function resetPresets() {
  settingsForm.value.presets = DEFAULT_PRESETS.map((p) => ({ ...p }));
}

async function openCaptureInspector() {
  if (!activeSession.value?.imageDataUrl) return;
  inspectorOpen.value = true;
  inspectorVisuals.value = "";
  try {
    inspectorVisuals.value = await invoke<string>("inspect_session_visuals", {
      sessionId: activeSession.value.id,
    });
  } catch {
    inspectorVisuals.value = "";
  }
}

async function copyInspectorOcr() {
  if (!activeSession.value?.ocrText) return;
  try {
    await navigator.clipboard.writeText(activeSession.value.ocrText);
    copiedOcr.value = true;
    setTimeout(() => {
      copiedOcr.value = false;
    }, 1500);
  } catch {
    notice.value = "Clipboard unavailable";
  }
}

function handleExportMarkdown() {
  if (!activeSession.value) return;
  const s = activeSession.value;
  const lines: string[] = [
    `# ${s.title}`,
    "",
    `- **Created**: ${formatFullTimestamp(s.createdAt)}`,
    `- **Default Model**: ${s.model}`,
    "",
  ];
  if (s.ocrText?.trim()) {
    lines.push("## Extracted OCR Text", "", "```", s.ocrText.trim(), "```", "");
  }
  lines.push("## Conversation", "");
  for (const m of messages.value) {
    const label = m.role === "assistant" && m.model ? `Assistant (${m.model})` : m.role === "assistant" ? "Assistant" : "User";
    const ts = m.createdAt ? ` · ${formatFullTimestamp(m.createdAt)}` : "";
    lines.push(`### ${label}${ts}`, "", m.content, "");
  }
  const blob = new Blob([lines.join("\n")], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  const slug = s.title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "")
    .slice(0, 48) || s.id;
  a.href = url;
  a.download = `niolens-${slug}.md`;
  a.click();
  URL.revokeObjectURL(url);
  notice.value = `Exported ${a.download}`;
}

async function handleRetryMessage(filteredIdx: number) {
  if (!activeSession.value || sending.value) return;
  const targetMsg = filteredMessages.value[filteredIdx];
  if (!targetMsg) return;
  const allMsgs = messages.value;
  const pos = allMsgs.findIndex((m) => m.id === targetMsg.id);
  let promptToRetry = "";
  for (let i = (pos >= 0 ? pos : allMsgs.length) - 1; i >= 0; i--) {
    if (allMsgs[i].role === "user") {
      promptToRetry = allMsgs[i].content;
      break;
    }
  }
  if (!promptToRetry) {
    promptToRetry = activeSession.value.title;
  }
  followUpPrompt.value = promptToRetry;
  await handleSendFollowUp();
}

async function handleCopyMessage(msgId: number, content: string) {
  try {
    await navigator.clipboard.writeText(content);
    copiedMsgId.value = msgId;
    setTimeout(() => {
      if (copiedMsgId.value === msgId) copiedMsgId.value = null;
    }, 1500);
  } catch {
    notice.value = "Clipboard unavailable";
  }
}

async function handlePinMessage(content: string) {
  if (!content) return;
  await invoke("pin_card", {
    title: activeSession.value?.title || "Pinned Note",
    content,
    model: activeSession.value?.model || settingsForm.value.defaultModel,
  });
}

function matchesConfiguredHotkey(e: KeyboardEvent, hotkey: string): boolean {
  switch (hotkey) {
    case "Ctrl+Shift+L":
      return e.ctrlKey && e.shiftKey && !e.altKey && e.code === "KeyL";
    case "Alt+Shift+Space":
      return e.altKey && e.shiftKey && !e.ctrlKey && e.code === "Space";
    case "Ctrl+Shift+Space":
      return e.ctrlKey && e.shiftKey && !e.altKey && e.code === "Space";
    case "Ctrl+Alt+L":
      return e.ctrlKey && e.altKey && !e.shiftKey && e.code === "KeyL";
    default:
      return false;
  }
}

function onWindowKeyDown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    if (inspectorOpen.value) {
      inspectorOpen.value = false;
      return;
    }
    if (chatMenuOpen.value) {
      chatMenuOpen.value = false;
      confirmDeleteId.value = null;
      return;
    }
    if (showModelModal.value) {
      showModelModal.value = false;
      return;
    }
  }
  const activeHotkey = status.value?.settings.hotkey ?? "Ctrl+Shift+L";
  if (matchesConfiguredHotkey(e, activeHotkey)) {
    e.preventDefault();
    void handleCaptureNow();
  }
}

onMounted(async () => {
  window.addEventListener("keydown", onWindowKeyDown);
  unlistenProgress = await listen<DownloadProgress>("niolens://download-progress", (e) => {
    progress.value = e.payload;
  });
  unlistenSessions = await listen("niolens://sessions-updated", () => {
    void refreshAll();
  });
  unlistenOpenSession = await listen<string>("niolens://open-session", (e) => {
    void refreshAll().then(() => selectSession(e.payload));
  });
  unlistenToken = await listen<StreamToken>("niolens://stream-token", (e) => {
    if (e.payload.requestId !== activeRequestId.value) return;
    if (e.payload.token) {
      streamingAnswer.value += e.payload.token;
    }
    if (e.payload.done) {
      sending.value = false;
    }
  });
  unlistenWatchStatus = await listen<WatchStatus>("niolens://watch-status", (e) => {
    watchStatus.value = e.payload;
  });

  try {
    await refreshAll();
  } catch (err) {
    notice.value = err instanceof Error ? err.message : String(err);
  }
});

onUnmounted(() => {
  window.removeEventListener("keydown", onWindowKeyDown);
  unlistenProgress?.();
  unlistenSessions?.();
  unlistenOpenSession?.();
  unlistenToken?.();
  unlistenWatchStatus?.();
});
</script>

<template>
  <div class="h-screen flex bg-background text-foreground overflow-hidden">
    <aside
      :style="isSidebarCollapsed ? undefined : { width: `${sidebarWidth}px` }"
      :class="[
        'relative border-r border-border bg-card/60 flex flex-col justify-between select-none shrink-0',
        isResizingSidebar ? '' : 'transition-all duration-300',
        isSidebarCollapsed ? 'w-12 items-center' : '',
      ]"
    >
      <div
        v-if="!isSidebarCollapsed"
        @pointerdown="startSidebarResize"
        title="Drag to resize sidebar"
        class="absolute top-0 right-0 bottom-0 w-1 cursor-col-resize z-20 hover:bg-primary/40 active:bg-primary/60 transition-colors"
      />

      <div
        :class="[
          'border-b w-full space-y-2.5 shrink-0',
          isSidebarCollapsed ? 'p-2 flex flex-col items-center' : 'p-3',
        ]"
      >
        <button
          type="button"
          @click="handleCaptureNow"
          :title="`Capture (${status?.settings.hotkey ?? 'Ctrl+Shift+L'})`"
          :class="[
            'inline-flex items-center justify-center rounded-md bg-primary text-xs font-medium text-primary-foreground hover:opacity-90',
            isSidebarCollapsed ? 'h-8 w-8 p-0' : 'w-full gap-1.5 px-3 py-1.5',
          ]"
        >
          <CameraIcon class="h-3.5 w-3.5 shrink-0" />
          <span v-if="!isSidebarCollapsed">Capture ({{ status?.settings.hotkey ?? "Ctrl+Shift+L" }})</span>
        </button>

        <button
          type="button"
          @click="handleNewChat"
          title="New Chat"
          :class="[
            'inline-flex items-center justify-center rounded-md border border-border text-xs font-medium hover:bg-secondary',
            isSidebarCollapsed ? 'h-8 w-8 p-0' : 'w-full gap-1.5 px-3 py-1.5',
          ]"
        >
          <PlusIcon class="h-3.5 w-3.5 shrink-0" />
          <span v-if="!isSidebarCollapsed">New Chat</span>
        </button>

        <div
          :class="[
            'rounded-md bg-secondary/60 p-0.5 text-xs w-full',
            isSidebarCollapsed ? 'flex flex-col gap-1 items-center' : 'grid grid-cols-2 gap-1',
          ]"
        >
          <button
            type="button"
            title="Chat"
            @click="activeTab = 'chat'"
            :class="[
              'inline-flex items-center justify-center rounded transition',
              isSidebarCollapsed ? 'h-7 w-7' : 'gap-1 py-1',
              activeTab === 'chat' ? 'bg-background text-foreground shadow-sm' : 'text-muted-foreground',
            ]"
          >
            <ChatBubbleLeftRightIcon class="h-3.5 w-3.5" />
            <span v-if="!isSidebarCollapsed">Chat</span>
          </button>
          <button
            type="button"
            title="Settings"
            @click="activeTab = 'settings'"
            :class="[
              'inline-flex items-center justify-center rounded transition',
              isSidebarCollapsed ? 'h-7 w-7' : 'gap-1 py-1',
              activeTab === 'settings' ? 'bg-background text-foreground shadow-sm' : 'text-muted-foreground',
            ]"
          >
            <Cog6ToothIcon class="h-3.5 w-3.5" />
            <span v-if="!isSidebarCollapsed">Settings</span>
          </button>
        </div>
      </div>

      <div v-if="!isSidebarCollapsed" class="flex-1 overflow-y-auto p-2 space-y-1 w-full">
        <div class="relative mb-1.5">
          <MagnifyingGlassIcon class="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
          <input
            v-model="sidebarSearch"
            type="text"
            placeholder="Search chats & messages..."
            class="w-full rounded-md border bg-background pl-7 pr-6 py-1 text-[11px] placeholder:text-muted-foreground focus:outline-none focus:ring-1 focus:ring-primary"
          />
          <button
            v-if="sidebarSearch"
            type="button"
            title="Clear search"
            @click="sidebarSearch = ''"
            class="absolute right-1.5 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
          >
            <XMarkIcon class="h-3 w-3" />
          </button>
        </div>
        <div class="flex items-center justify-between px-2 py-1">
          <p class="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
            {{ sidebarSearch.trim() ? `Matches (${sessions.length})` : "Capture History" }}
          </p>
          <button
            v-if="sessions.length > 0 && !sidebarSearch.trim()"
            type="button"
            @click="handleClearAllSessions"
            @blur="confirmClearAll = false"
            class="text-[10px] hover:underline"
            :class="confirmClearAll ? 'text-red-400 font-medium' : 'text-muted-foreground'"
          >
            {{ confirmClearAll ? "Confirm clear?" : "Clear all" }}
          </button>
        </div>
        <p v-if="sessions.length === 0" class="px-2 py-3 text-xs text-muted-foreground">
          {{
            sidebarSearch.trim()
              ? "No matching chats or messages."
              : `No captures yet. Press ${status?.settings.hotkey ?? "Ctrl+Shift+L"} to start.`
          }}
        </p>
        <div
          v-for="s in sessions"
          :key="s.id"
          @click="selectSession(s.id)"
          class="group flex items-center justify-between gap-2 rounded-md px-2.5 py-2 text-xs cursor-pointer transition"
          :class="activeSessionId === s.id && activeTab === 'chat' ? 'bg-secondary text-foreground' : 'hover:bg-secondary/50 text-muted-foreground'"
        >
          <div class="min-w-0 flex-1">
            <p class="truncate font-medium text-foreground">{{ s.title || "Untitled capture" }}</p>
            <p v-if="s.matchSnippet" class="truncate text-[10px] text-primary/90 italic">
              {{ s.matchSnippet }}
            </p>
            <p class="text-[10px] text-muted-foreground" :title="formatFullTimestamp(s.createdAt)">
              {{ s.model }}<span v-if="s.createdAt"> · {{ formatRelativeTime(s.createdAt) }}</span>
            </p>
          </div>
          <button
            type="button"
            :title="confirmDeleteId === s.id ? 'Click again to delete' : 'Delete chat'"
            @click.stop="handleDeleteSession(s.id)"
            @blur="confirmDeleteId = null"
            class="rounded p-1 hover:bg-background transition"
            :class="
              confirmDeleteId === s.id
                ? 'opacity-100 text-red-400 font-medium text-[10px]'
                : 'opacity-0 group-hover:opacity-100 text-muted-foreground hover:text-red-400'
            "
          >
            <span v-if="confirmDeleteId === s.id">Delete?</span>
            <TrashIcon v-else class="h-3 w-3" />
          </button>
        </div>
      </div>

      <div
        :class="[
          'shrink-0 border-t border-border p-2 w-full flex',
          isSidebarCollapsed ? 'flex-col items-center gap-1' : 'items-center justify-between gap-2',
        ]"
      >
        <button
          type="button"
          @click="toggleSidebar"
          :title="isSidebarCollapsed ? 'Expand sidebar' : 'Collapse sidebar'"
          :class="
            isSidebarCollapsed
              ? 'h-7 w-7 inline-flex items-center justify-center rounded-md text-muted-foreground hover:bg-secondary hover:text-foreground'
              : 'h-7 flex-1 inline-flex items-center justify-start gap-2 rounded-md px-2 text-[11px] text-muted-foreground hover:bg-secondary hover:text-foreground'
          "
        >
          <ChevronDoubleRightIcon v-if="isSidebarCollapsed" class="h-3.5 w-3.5" />
          <ChevronDoubleLeftIcon v-else class="h-3.5 w-3.5" />
          <span v-if="!isSidebarCollapsed">Collapse sidebar</span>
        </button>
        <div class="flex items-center gap-1 shrink-0">
          <span
            v-if="status && !isSidebarCollapsed"
            class="pr-1 text-[10px] font-mono text-muted-foreground/80 shrink-0"
          >
            v{{ status.version }}
          </span>
          <button
            type="button"
            @click="toggleTheme"
            :title="currentTheme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'"
            :aria-label="currentTheme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'"
            class="h-7 w-7 inline-flex items-center justify-center rounded-md text-muted-foreground hover:bg-secondary hover:text-foreground transition"
          >
            <SunIcon v-if="currentTheme === 'dark'" class="h-3.5 w-3.5" />
            <MoonIcon v-else class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </aside>

    <main class="flex-1 flex flex-col min-w-0">
      <div
        v-if="watchStatus?.active"
        class="flex items-center justify-between gap-2 border-b bg-primary/10 px-4 py-2 text-xs"
      >
        <div class="flex items-center gap-2 min-w-0">
          <EyeIcon class="h-4 w-4 text-primary animate-pulse shrink-0" />
          <span class="font-medium text-foreground truncate">
            Watching {{ watchStatus.width }}×{{ watchStatus.height }} ({{ watchStatus.model }})
          </span>
        </div>
        <div class="flex items-center gap-2 shrink-0">
          <button
            type="button"
            @click="handleToggleWatchErrorsOnly"
            class="rounded border px-2 py-0.5 text-[11px] hover:bg-secondary"
          >
            {{ watchStatus.errorsOnly ? "Errors only" : "Any change" }}
          </button>
          <button
            type="button"
            @click="handleStopWatch"
            class="rounded bg-secondary px-2.5 py-0.5 text-[11px] text-red-400 hover:bg-secondary/80"
          >
            Stop Watch
          </button>
        </div>
      </div>

      <div v-if="activeTab === 'chat'" class="flex-1 flex flex-col min-h-0">
        <div v-if="activeSession" class="flex-1 flex flex-col min-h-0">
          <div class="p-3 border-b bg-card/40 flex items-center gap-3">
            <button
              v-if="activeSession.imageDataUrl"
              type="button"
              title="Inspect capture (zoom, OCR & colors)"
              @click="openCaptureInspector"
              class="shrink-0 rounded border overflow-hidden hover:ring-2 hover:ring-primary/60 transition"
            >
              <img
                :src="activeSession.imageDataUrl"
                alt="Capture"
                class="h-12 w-20 object-cover bg-black"
              />
            </button>
            <div class="min-w-0 flex-1">
              <h2 class="text-sm font-medium truncate">{{ activeSession.title }}</h2>
              <p
                v-if="activeSession.createdAt"
                class="text-[11px] text-muted-foreground"
              >
                {{ formatFullTimestamp(activeSession.createdAt) }}
              </p>
              <p v-if="activeSession.ocrText" class="text-[11px] text-muted-foreground truncate">
                OCR: {{ activeSession.ocrText }}
              </p>
            </div>
            <div class="relative shrink-0">
              <button
                type="button"
                title="Chat actions (Filter, Export, Delete)"
                @click="chatMenuOpen = !chatMenuOpen; confirmDeleteId = null"
                class="relative inline-flex h-8 w-8 items-center justify-center rounded-md border text-muted-foreground hover:bg-secondary hover:text-foreground transition"
                :class="chatMenuOpen ? 'bg-secondary text-foreground' : ''"
              >
                <EllipsisHorizontalIcon class="h-4 w-4" />
                <span
                  v-if="messageSearch.trim()"
                  class="absolute -top-0.5 -right-0.5 h-2 w-2 rounded-full bg-primary"
                ></span>
              </button>
              <div
                v-if="chatMenuOpen"
                class="fixed inset-0 z-30"
                @click="chatMenuOpen = false; confirmDeleteId = null"
              ></div>
              <div
                v-if="chatMenuOpen"
                class="absolute right-0 top-9 z-40 w-60 rounded-lg border bg-background p-2 shadow-xl space-y-1.5"
              >
                <div class="relative">
                  <MagnifyingGlassIcon class="pointer-events-none absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-muted-foreground" />
                  <input
                    v-model="messageSearch"
                    type="text"
                    placeholder="Filter messages..."
                    class="w-full rounded-md border bg-card pl-6 pr-6 py-1.5 text-[11px] placeholder:text-muted-foreground focus:outline-none focus:ring-1 focus:ring-primary"
                  />
                  <button
                    v-if="messageSearch"
                    type="button"
                    title="Clear filter"
                    @click="messageSearch = ''"
                    class="absolute right-1.5 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                  >
                    <XMarkIcon class="h-3 w-3" />
                  </button>
                </div>
                <button
                  type="button"
                  @click="handleExportMarkdown(); chatMenuOpen = false"
                  class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[11px] text-foreground hover:bg-secondary transition"
                >
                  <ArrowDownTrayIcon class="h-3.5 w-3.5 text-muted-foreground" />
                  Export Markdown (.md)
                </button>
                <button
                  type="button"
                  @click="handleDeleteSession(activeSession.id)"
                  class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[11px] hover:bg-secondary transition"
                  :class="
                    confirmDeleteId === activeSession.id
                      ? 'bg-red-500/10 text-red-400 font-medium'
                      : 'text-red-400'
                  "
                >
                  <TrashIcon class="h-3.5 w-3.5" />
                  {{ confirmDeleteId === activeSession.id ? "Confirm Delete" : "Delete Chat" }}
                </button>
              </div>
            </div>
          </div>

          <div ref="chatScrollRef" class="flex-1 overflow-y-auto p-4 space-y-3">
            <p
              v-if="messageSearch.trim() && filteredMessages.length === 0"
              class="text-xs text-muted-foreground"
            >
              No messages in this chat match "{{ messageSearch.trim() }}".
            </p>
            <div
              v-for="(msg, idx) in filteredMessages"
              :key="msg.id"
              class="rounded-lg p-3 text-xs"
              :class="[
                msg.role === 'user' ? 'ml-12 bg-secondary text-foreground' : 'mr-8 border bg-card',
                messageSearch.trim() ? 'ring-1 ring-primary/40' : '',
              ]"
            >
              <div class="flex items-center justify-between mb-1">
                <div class="flex items-center gap-2">
                  <p class="text-[10px] font-medium uppercase text-muted-foreground">
                    {{ msg.role }}
                  </p>
                  <span
                    v-if="msg.role === 'assistant' && (msg.model || activeSession?.model)"
                    class="rounded bg-secondary px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground"
                  >
                    {{ msg.model || (activeSession?.model === 'mink-s' ? 'Mink S' : activeSession?.model === 'mink' ? 'Mink' : activeSession?.model?.replace(/^agent:/, '').toUpperCase()) }}
                  </span>
                  <span
                    v-if="msg.createdAt"
                    :title="formatFullTimestamp(msg.createdAt)"
                    class="text-[10px] text-muted-foreground/80"
                  >
                    {{ formatMessageTime(msg.createdAt) }}
                  </span>
                </div>
                <div v-if="msg.role === 'assistant'" class="flex items-center gap-1">
                  <button
                    type="button"
                    :disabled="sending"
                    title="Retry this prompt with the selected composer model"
                    @click="handleRetryMessage(idx)"
                    class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-muted-foreground hover:bg-secondary hover:text-foreground disabled:opacity-40"
                  >
                    <ArrowPathIcon class="h-3 w-3" /> Retry
                  </button>
                  <button
                    type="button"
                    title="Pin floating card"
                    @click="handlePinMessage(msg.content)"
                    class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-muted-foreground hover:bg-secondary hover:text-foreground"
                  >
                    <BookmarkIcon class="h-3 w-3" /> Pin
                  </button>
                </div>
              </div>
              <MarkdownMessage :content="msg.content" />
              <div
                v-if="msg.role === 'assistant'"
                class="mt-2 pt-1.5 border-t border-border/50 flex items-center justify-between gap-2 text-[10px] text-muted-foreground/80"
              >
                <button
                  type="button"
                  title="Copy reply to clipboard"
                  @click="handleCopyMessage(msg.id, msg.content)"
                  class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 hover:bg-secondary hover:text-foreground transition"
                >
                  <CheckIcon v-if="copiedMsgId === msg.id" class="h-3 w-3 text-primary" />
                  <DocumentDuplicateIcon v-else class="h-3 w-3" />
                  {{ copiedMsgId === msg.id ? "Copied" : "Copy" }}
                </button>
                <div v-if="msg.durationMs != null" class="flex items-center gap-1.5">
                  <span>{{ formatDuration(msg.durationMs) }}</span>
                  <span v-if="msg.tokensPerSec != null">· {{ msg.tokensPerSec.toFixed(1) }} tok/s</span>
                </div>
              </div>
            </div>

            <div
              v-if="streamingAnswer || sending"
              class="mr-8 rounded-lg border bg-card p-3 text-xs"
            >
              <div class="flex items-center gap-2 mb-1">
                <p class="text-[10px] font-medium uppercase text-primary">assistant</p>
                <span class="rounded bg-secondary px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                  {{
                    chatModel === "mink-s"
                      ? "Mink S"
                      : chatModel === "mink"
                        ? "Mink"
                        : chatModel === "agent:agy" && chatAgyModel
                          ? `AGY · ${chatAgyModel}`
                          : chatModel === "agent:nio" && chatNioModel
                            ? `Nio · ${chatNioModel}`
                            : chatModel.replace(/^agent:/, "").toUpperCase()
                  }}
                </span>
                <span v-if="sending" class="relative flex h-2 w-2">
                  <span class="absolute inline-flex h-full w-full animate-ping rounded-full bg-primary opacity-75"></span>
                  <span class="relative inline-flex h-2 w-2 rounded-full bg-primary"></span>
                </span>
              </div>
              <MarkdownMessage v-if="streamingAnswer" :content="streamingAnswer" />
              <div v-else class="flex items-center gap-2 text-muted-foreground">
                <ArrowPathIcon class="h-3.5 w-3.5 animate-spin text-primary" />
                <span>Thinking…</span>
              </div>
            </div>
          </div>

          <form class="p-3 border-t shrink-0" @submit.prevent="handleSendFollowUp">
            <div class="rounded-xl border bg-background/90 p-2.5 space-y-2 focus-within:border-primary/60 focus-within:ring-1 focus-within:ring-primary/30 transition">
              <textarea
                ref="composerRef"
                v-model="followUpPrompt"
                rows="2"
                :placeholder="
                  activeSession.imageDataUrl || activeSession.ocrText
                    ? 'Ask a follow-up… (Enter to send, ↑/↓ history)'
                    : 'Ask anything… (Enter to send, ↑/↓ history)'
                "
                @keydown.enter.exact.prevent="handleSendFollowUp"
                @keydown="handleComposerKeydown"
                class="w-full resize-none bg-transparent text-xs leading-relaxed text-foreground placeholder:text-muted-foreground focus:outline-none"
              ></textarea>
              <div class="flex flex-wrap items-center justify-between gap-2 border-t border-border/50 pt-2">
                <div class="flex min-w-0 flex-wrap items-center gap-1.5">
                  <select
                    v-model="chatModel"
                    class="h-7 rounded-md border bg-background text-foreground px-2 text-[11px] focus:outline-none focus:ring-1 focus:ring-ring"
                  >
                    <option value="mink-s" class="bg-background text-foreground">Mink S</option>
                    <option value="mink" class="bg-background text-foreground">Mink</option>
                    <option
                      v-for="ag in (status?.agents ?? []).filter((a) => a.installed)"
                      :key="ag.id"
                      :value="`agent:${ag.id}`"
                      class="bg-background text-foreground"
                    >
                      {{ ag.label }}
                    </option>
                  </select>
                  <select
                    v-if="chatModel === 'agent:agy' && agyModels.length > 0"
                    v-model="chatAgyModel"
                    class="h-7 max-w-[230px] rounded-md border bg-background text-foreground px-2 text-[11px] focus:outline-none focus:ring-1 focus:ring-ring"
                  >
                    <option value="" class="bg-background text-foreground">AGY Default</option>
                    <option
                      v-for="m in agyModels"
                      :key="m.id"
                      :value="m.id"
                      class="bg-background text-foreground"
                    >
                      {{ m.label }}
                    </option>
                  </select>
                  <select
                    v-if="chatModel === 'agent:nio' && nioModels.length > 0"
                    v-model="chatNioModel"
                    class="h-7 max-w-[230px] rounded-md border bg-background text-foreground px-2 text-[11px] focus:outline-none focus:ring-1 focus:ring-ring"
                  >
                    <option value="" class="bg-background text-foreground">NioAI Default</option>
                    <option
                      v-for="m in nioModels"
                      :key="m.id"
                      :value="m.id"
                      class="bg-background text-foreground"
                    >
                      {{ m.label }}
                    </option>
                  </select>
                </div>
                <div class="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    title="Voice input (Ctrl+Space)"
                    @click="toggleVoice(); if (voiceError) notice = voiceError;"
                    class="h-7 w-7 inline-flex items-center justify-center rounded-md border text-xs hover:bg-secondary shrink-0"
                    :class="voiceListening ? 'border-red-400 text-red-400 animate-pulse' : 'text-muted-foreground'"
                  >
                    <MicrophoneIcon class="h-3.5 w-3.5" />
                  </button>
                  <button
                    v-if="sending"
                    type="button"
                    @click="handleStopGenerating"
                    class="h-7 inline-flex items-center gap-1.5 rounded-md bg-rose-500 px-3 text-xs font-medium text-white hover:bg-rose-600 shrink-0"
                  >
                    <StopIcon class="h-3.5 w-3.5" />
                    Stop
                  </button>
                  <button
                    v-else
                    type="submit"
                    :disabled="!followUpPrompt.trim()"
                    class="h-7 inline-flex items-center gap-1.5 rounded-md bg-primary px-3 text-xs font-medium text-primary-foreground hover:opacity-90 disabled:opacity-60 shrink-0"
                  >
                    <PaperAirplaneIcon class="h-3.5 w-3.5" />
                    Send
                  </button>
                </div>
              </div>
            </div>
          </form>
        </div>

        <div v-else class="flex-1 flex flex-col items-center justify-center p-6 text-center space-y-3">
          <img src="/logo.svg" alt="NioLens" class="h-10 w-10 rounded-lg opacity-90" />
          <div class="space-y-1">
            <h2 class="text-sm font-medium">Ready to capture</h2>
            <p class="text-xs text-muted-foreground max-w-xs">
              Press <kbd class="rounded border px-1.5 py-0.5 font-mono">{{ status?.settings.hotkey ?? "Ctrl+Shift+L" }}</kbd>
              or click <b>Capture</b> to select any screen region.
            </p>
            <p v-if="status" class="text-[11px] text-primary">
              Active backend: {{ status.settings.defaultModel }}
            </p>
          </div>
          <div class="flex items-center gap-2 pt-1">
            <button
              type="button"
              @click="handleNewChat"
              class="inline-flex items-center gap-1.5 rounded-md bg-primary px-3 py-1.5 text-xs font-medium text-primary-foreground hover:opacity-90"
            >
              <PlusIcon class="h-3.5 w-3.5" /> New Chat
            </button>
            <button
              type="button"
              @click="handleOpenImage"
              class="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-xs font-medium hover:bg-secondary"
            >
              <PhotoIcon class="h-3.5 w-3.5" />
              Open Image
            </button>
            <button
              v-if="status && status.settings.defaultModel === 'mink-s' && !status.cache.minkSReady"
              type="button"
              :disabled="downloadingModel !== null"
              @click="handleDownload('mink-s')"
              class="inline-flex items-center gap-1.5 rounded-md bg-secondary px-3 py-1.5 text-xs font-medium hover:bg-secondary/80"
            >
              <ArrowDownTrayIcon class="h-3.5 w-3.5" />
              Download Mink S (~280 MB + LoRAs)
            </button>
          </div>
        </div>
      </div>

      <div v-else class="flex-1 overflow-y-auto p-5 space-y-5">
        <h2 class="text-base font-semibold">Settings &amp; Models</h2>

        <div class="rounded-lg border bg-card p-4 space-y-3">
          <div class="space-y-1">
            <label class="text-xs font-medium">Global Capture Hotkey</label>
            <select
              v-model="settingsForm.hotkey"
              class="w-full rounded-md border bg-background text-foreground px-3 py-2 text-xs"
            >
              <option v-for="hk in HOTKEY_PRESETS" :key="hk" :value="hk" class="bg-background text-foreground">
                {{ hk }}
              </option>
            </select>
          </div>

          <div class="space-y-1">
            <label class="text-xs font-medium">Default Model</label>
            <select
              v-model="settingsForm.defaultModel"
              class="w-full rounded-md border bg-background text-foreground px-3 py-2 text-xs"
            >
              <option value="mink-s" class="bg-background text-foreground">
                Mink S (Fast offline OCR + code triage)
              </option>
              <option value="mink" class="bg-background text-foreground">
                Mink (0.5B Scout + 1.5B Builder)
              </option>
              <option
                v-for="ag in (status?.agents ?? []).filter((a) => a.installed)"
                :key="ag.id"
                :value="`agent:${ag.id}`"
                class="bg-background text-foreground"
              >
                {{ ag.label }} ({{ ag.command }} CLI)
              </option>
            </select>
          </div>

          <div
            v-if="settingsForm.defaultModel === 'agent:agy' && agyModels.length > 0"
            class="space-y-1"
          >
            <label class="text-xs font-medium">AGY Model</label>
            <select
              :value="settingsForm.agyModel ?? ''"
              @change="settingsForm.agyModel = ($event.target as HTMLSelectElement).value || null"
              class="w-full rounded-md border bg-background text-foreground px-3 py-2 text-xs"
            >
              <option value="" class="bg-background text-foreground">AGY Default</option>
              <option
                v-for="m in agyModels"
                :key="m.id"
                :value="m.id"
                class="bg-background text-foreground"
              >
                {{ m.label }}
              </option>
            </select>
          </div>

          <div class="space-y-1">
            <label class="text-xs font-medium">Idle Pod Unload Timeout (minutes)</label>
            <input
              v-model.number="settingsForm.idleUnloadMinutes"
              type="number"
              min="1"
              max="60"
              class="w-full rounded-md border bg-background px-3 py-2 text-xs"
            />
          </div>

          <div class="space-y-1">
            <label class="text-xs font-medium">Stream Read Timeout (seconds)</label>
            <input
              v-model.number="settingsForm.streamTimeoutSecs"
              type="number"
              min="30"
              max="600"
              class="w-full rounded-md border bg-background px-3 py-2 text-xs"
            />
          </div>

          <div class="space-y-1">
            <label class="text-xs font-medium">Hardware Compute Device (<code class="font-mono">NioXS</code>)</label>
            <select
              v-model="settingsForm.computeDevice"
              class="w-full rounded-md border bg-background text-foreground px-3 py-2 text-xs"
            >
              <option value="auto" class="bg-background text-foreground">Auto (GPU if available, else CPU)</option>
              <option value="gpu" class="bg-background text-foreground">GPU (--device gpu)</option>
              <option value="cpu" class="bg-background text-foreground">CPU (--device cpu)</option>
            </select>
          </div>

          <div class="space-y-1">
            <label class="text-xs font-medium">Model Mirror (<code class="font-mono">HF_ENDPOINT</code>)</label>
            <input
              :value="settingsForm.hfEndpoint ?? ''"
              @input="settingsForm.hfEndpoint = ($event.target as HTMLInputElement).value.trim() || null"
              type="url"
              placeholder="https://huggingface.co (or custom mirror / local URL)"
              class="w-full rounded-md border bg-background px-3 py-2 text-xs"
            />
          </div>

          <label class="flex items-center gap-2 text-xs cursor-pointer select-none">
            <input
              v-model="settingsForm.autoPinWatch"
              type="checkbox"
              class="rounded border-border"
            />
            <span>Auto-pin Watch Mode alerts to floating Pin Card</span>
          </label>

          <div class="space-y-2">
            <div class="flex items-center justify-between">
              <label class="text-xs font-medium">Overlay Quick Presets</label>
              <div class="flex items-center gap-1.5">
                <button
                  type="button"
                  @click="resetPresets"
                  class="rounded border px-2 py-0.5 text-[11px] text-muted-foreground hover:bg-secondary hover:text-foreground"
                >
                  Reset
                </button>
                <button
                  type="button"
                  @click="addPreset"
                  class="inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11px] hover:bg-secondary"
                >
                  <PlusIcon class="h-3 w-3" /> Add
                </button>
              </div>
            </div>
            <div class="space-y-2">
              <div
                v-for="(preset, idx) in settingsForm.presets"
                :key="idx"
                class="flex items-center gap-2"
              >
                <input
                  v-model="preset.label"
                  type="text"
                  placeholder="Label"
                  class="w-28 shrink-0 rounded-md border bg-background px-2 py-1.5 text-xs"
                />
                <input
                  v-model="preset.prompt"
                  type="text"
                  placeholder="Prompt sent on click"
                  class="flex-1 rounded-md border bg-background px-2 py-1.5 text-xs"
                />
                <button
                  type="button"
                  title="Remove preset"
                  @click="removePreset(idx)"
                  class="rounded p-1 text-muted-foreground hover:bg-secondary hover:text-destructive"
                >
                  <TrashIcon class="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          </div>

          <button
            type="button"
            @click="handleSaveSettings"
            class="rounded-md bg-primary px-4 py-1.5 text-xs font-medium text-primary-foreground hover:opacity-90"
          >
            Save Settings
          </button>
        </div>

        <div v-if="status" class="rounded-lg border bg-card p-4 space-y-3 text-xs">
          <div class="flex items-center justify-between">
            <span class="font-medium">Shared Model Cache</span>
            <span class="text-muted-foreground">{{ status.cache.fileCount }} files · {{ cacheMb }} MB</span>
          </div>
          <p class="font-mono text-[11px] text-muted-foreground break-all">{{ status.cache.modelsDir }}</p>

          <div class="flex items-center justify-between pt-1">
            <span>Mink S (0.5B IQ3_XXS + LoRAs, ~280 MB)</span>
            <span v-if="status.cache.minkSReady" class="inline-flex items-center gap-1 text-primary">
              <CheckCircleIcon class="h-3.5 w-3.5" /> Ready
            </span>
            <button
              v-else
              type="button"
              :disabled="downloadingModel !== null"
              @click="handleDownload('mink-s')"
              class="rounded bg-secondary px-2.5 py-1 hover:bg-secondary/80"
            >
              Download
            </button>
          </div>

          <div class="flex items-center justify-between">
            <span>Mink (0.5B Scout + 1.5B Builder + LoRAs, ~1.32 GB)</span>
            <span v-if="status.cache.minkReady" class="inline-flex items-center gap-1 text-primary">
              <CheckCircleIcon class="h-3.5 w-3.5" /> Ready
            </span>
            <button
              v-else
              type="button"
              :disabled="downloadingModel !== null"
              @click="handleDownload('mink')"
              class="rounded bg-secondary px-2.5 py-1 hover:bg-secondary/80"
            >
              Download
            </button>
          </div>

          <div v-if="downloadingModel && downloadPercent !== null" class="space-y-1">
            <div class="flex justify-between text-[11px] text-muted-foreground">
              <span>Downloading {{ downloadingModel }}...</span>
              <span>{{ downloadPercent }}%</span>
            </div>
            <div class="h-1.5 w-full rounded-full bg-secondary overflow-hidden">
              <div class="h-full bg-primary transition-all" :style="{ width: `${downloadPercent}%` }" />
            </div>
          </div>
        </div>

        <div v-if="status" class="rounded-lg border bg-card p-4 space-y-2.5 text-xs">
          <div class="flex items-center justify-between">
            <span class="font-medium">Detected CLI Agent Bridges</span>
            <span class="text-muted-foreground">
              {{ status.agents.filter((a) => a.installed).length }} / {{ status.agents.length }} installed
            </span>
          </div>
          <div class="grid grid-cols-2 gap-2">
            <div
              v-for="ag in status.agents"
              :key="ag.id"
              class="flex items-center justify-between rounded border px-2.5 py-1.5"
            >
              <span>{{ ag.label }} <span class="text-muted-foreground">({{ ag.command }})</span></span>
              <span :class="ag.installed ? 'text-primary' : 'text-muted-foreground'">
                {{ ag.installed ? "Ready" : "Not found" }}
              </span>
            </div>
          </div>
        </div>

        <div v-if="systemHealth" class="rounded-lg border bg-card p-4 space-y-2.5 text-xs">
          <div class="flex items-center justify-between">
            <span class="font-medium">System Health</span>
            <span class="text-[11px] text-muted-foreground">
              DB: {{ formatBytes(systemHealth.dbBytes) }}
            </span>
          </div>
          <div class="grid grid-cols-2 gap-2">
            <div class="flex items-center justify-between rounded border px-2.5 py-1.5">
              <span>NioXS Gateway</span>
              <span :class="systemHealth.nioxsRunning ? 'text-primary' : 'text-amber-400'">
                {{ systemHealth.nioxsRunning ? "Running" : "Stopped" }}
              </span>
            </div>
            <div class="flex items-center justify-between rounded border px-2.5 py-1.5">
              <span>Local OCR (Tesseract)</span>
              <span :class="systemHealth.ocrReady ? 'text-primary' : 'text-amber-400'">
                {{ systemHealth.ocrReady ? "Ready" : "Missing" }}
              </span>
            </div>
          </div>
          <div class="flex items-center gap-2">
            <button
              v-if="!systemHealth.nioxsRunning"
              type="button"
              :disabled="startingNioxs"
              @click="handleStartNioxs"
              class="rounded bg-secondary px-2.5 py-1 text-[11px] hover:bg-secondary/80 disabled:opacity-50"
            >
              {{ startingNioxs ? "Starting..." : "Start NioXS" }}
            </button>
            <button
              v-else
              type="button"
              :disabled="startingNioxs"
              @click="handleRestartNioxs"
              class="rounded bg-secondary px-2.5 py-1 text-[11px] hover:bg-secondary/80 disabled:opacity-50"
            >
              {{ startingNioxs ? "Restarting..." : "Restart NioXS" }}
            </button>
            <button
              type="button"
              :disabled="vacuumingDb"
              @click="handleVacuumDb"
              class="rounded bg-secondary px-2.5 py-1 text-[11px] hover:bg-secondary/80 disabled:opacity-50"
            >
              {{ vacuumingDb ? "Compacting..." : "Compact Database" }}
            </button>
          </div>
        </div>

        <div v-if="captureDiag" class="rounded-lg border bg-card p-4 space-y-2 text-xs">
          <div class="flex items-center justify-between">
            <span class="font-medium">Capture &amp; Permissions</span>
            <span :class="captureDiag.captureReady ? 'text-primary' : 'text-amber-400'">
              {{ captureDiag.captureReady ? "Ready" : "Attention needed" }}
            </span>
          </div>
          <div class="flex flex-wrap gap-3 text-[11px] text-muted-foreground">
            <span>OS: {{ captureDiag.os }}</span>
            <span>Display: {{ captureDiag.displayServer }}</span>
            <span>Monitors: {{ captureDiag.monitorCount }}</span>
          </div>
          <p v-if="captureDiag.note" class="text-[11px] text-amber-300">
            {{ captureDiag.note }}
          </p>
          <button
            v-if="captureDiag.note && (captureDiag.os === 'macos' || captureDiag.os === 'windows')"
            type="button"
            @click="handleOpenPrivacySettings"
            class="rounded bg-secondary px-2.5 py-1 text-[11px] hover:bg-secondary/80"
          >
            Open Privacy Settings
          </button>
        </div>

        <div v-if="status" class="rounded-lg border bg-card p-4 space-y-2 text-xs">
          <div class="flex items-center justify-between">
            <span class="font-medium">Updates</span>
            <span class="text-muted-foreground">v{{ status.version }}</span>
          </div>
          <div class="flex items-center justify-between gap-2">
            <span v-if="updateInfo?.hasUpdate" class="text-primary font-medium">
              v{{ updateInfo.latestVersion }} available — run <code class="font-mono">npx @nio-labs/nio-lens --update</code>
            </span>
            <span v-else-if="updateInfo" class="text-muted-foreground">
              You are on the latest release (v{{ updateInfo.latestVersion }}).
            </span>
            <span v-else class="text-muted-foreground">
              Check GitHub Releases for newer desktop installers.
            </span>
            <button
              type="button"
              :disabled="checkingUpdate"
              @click="handleCheckUpdate"
              class="shrink-0 rounded bg-secondary px-2.5 py-1 text-[11px] hover:bg-secondary/80 disabled:opacity-50"
            >
              {{ checkingUpdate ? "Checking..." : "Check for Updates" }}
            </button>
          </div>
          <a
            v-if="updateInfo?.hasUpdate"
            :href="updateInfo.releaseUrl"
            target="_blank"
            rel="noreferrer"
            class="inline-block text-[11px] text-primary underline"
          >
            Open GitHub Release v{{ updateInfo.latestVersion }}
          </a>
        </div>
      </div>

      <div v-if="notice" class="px-4 py-2 border-t text-xs text-muted-foreground bg-card/60">
        {{ notice }}
      </div>
    </main>

    <!-- Capture Inspector Modal -->
    <div
      v-if="inspectorOpen && activeSession?.imageDataUrl"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      @click.self="inspectorOpen = false"
    >
      <div class="flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-xl border bg-background shadow-2xl">
        <div class="flex items-center justify-between border-b bg-card px-4 py-2.5">
          <div class="min-w-0">
            <h3 class="text-xs font-semibold truncate">Capture Inspector — {{ activeSession.title }}</h3>
            <p v-if="inspectorVisuals" class="text-[11px] text-muted-foreground truncate">
              {{ inspectorVisuals }}
            </p>
          </div>
          <button
            type="button"
            @click="inspectorOpen = false"
            class="rounded p-1 text-muted-foreground hover:bg-secondary hover:text-foreground"
          >
            <XMarkIcon class="h-4 w-4" />
          </button>
        </div>
        <div class="flex-1 overflow-y-auto p-4 space-y-3">
          <div class="flex items-center justify-center rounded-lg border bg-black/90 p-2">
            <img
              :src="activeSession.imageDataUrl"
              alt="Captured region"
              class="max-h-[45vh] w-auto object-contain rounded"
            />
          </div>
          <div v-if="activeSession.ocrText" class="rounded-lg border bg-card p-3 space-y-2">
            <div class="flex items-center justify-between">
              <span class="text-[11px] font-medium text-muted-foreground">Extracted OCR Text</span>
              <button
                type="button"
                @click="copyInspectorOcr"
                class="rounded bg-secondary px-2 py-0.5 text-[10px] hover:bg-secondary/80"
              >
                {{ copiedOcr ? "Copied" : "Copy OCR" }}
              </button>
            </div>
            <pre class="max-h-36 overflow-y-auto whitespace-pre-wrap break-words font-mono text-[11px] text-foreground">{{ activeSession.ocrText }}</pre>
          </div>
        </div>
      </div>
    </div>

    <div
      v-if="showModelModal"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      @click.self="showModelModal = false"
    >
      <div class="w-full max-w-md rounded-lg border bg-card p-5 shadow-2xl space-y-4">
        <div class="space-y-1">
          <h3 class="text-sm font-semibold">
            {{
              (modalTargetModel === "mink-s" ? status?.cache.minkSReady : status?.cache.minkReady)
                ? "Start Local NioXS Gateway"
                : `Download ${modalTargetModel === "mink" ? "Mink" : "Mink S"}`
            }}
          </h3>
          <p class="text-xs text-muted-foreground leading-relaxed">
            <template
              v-if="!(modalTargetModel === 'mink-s' ? status?.cache.minkSReady : status?.cache.minkReady)"
            >
              <b>{{ modalTargetModel === "mink" ? "Mink" : "Mink S" }}</b> is not in your
              local cache yet. Download it to <code class="text-foreground">~/.nioxs/models</code>,
              or switch to an installed CLI agent.
            </template>
            <template v-else>
              The model is downloaded, and NioLens can auto-install and start the local NioXS
              gateway (<code class="text-foreground">127.0.0.1:7460</code>) for you.
            </template>
          </p>
        </div>

        <div v-if="downloadingModel && downloadPercent !== null" class="space-y-1.5">
          <div class="flex justify-between text-[11px] text-muted-foreground">
            <span>Downloading {{ downloadingModel }}...</span>
            <span>{{ downloadPercent }}%</span>
          </div>
          <div class="h-1.5 w-full rounded-full bg-secondary overflow-hidden">
            <div class="h-full bg-primary transition-all" :style="{ width: `${downloadPercent}%` }" />
          </div>
        </div>

        <div class="flex items-center justify-end gap-2">
          <button
            type="button"
            @click="showModelModal = false"
            class="h-8 rounded-md border px-3 text-xs hover:bg-secondary"
          >
            Close
          </button>
          <button
            v-if="!(modalTargetModel === 'mink-s' ? status?.cache.minkSReady : status?.cache.minkReady)"
            type="button"
            :disabled="downloadingModel !== null"
            @click="handleDownload(modalTargetModel)"
            class="h-8 inline-flex items-center gap-1.5 rounded-md bg-primary px-3.5 text-xs font-medium text-primary-foreground hover:opacity-90 disabled:opacity-60"
          >
            <ArrowDownTrayIcon class="h-3.5 w-3.5" />
            Download {{ modalTargetModel === "mink" ? "Mink (~1.32 GB)" : "Mink S (~280 MB)" }}
          </button>
          <button
            v-else
            type="button"
            :disabled="startingNioxs"
            @click="handleStartNioxs"
            class="h-8 inline-flex items-center gap-1.5 rounded-md bg-primary px-3.5 text-xs font-medium text-primary-foreground hover:opacity-90 disabled:opacity-60"
          >
            {{ startingNioxs ? "Starting NioXS..." : "Start NioXS" }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
