<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  ArrowDownTrayIcon,
  ArrowPathIcon,
  BookmarkIcon,
  ChatBubbleLeftRightIcon,
  DocumentDuplicateIcon,
  DocumentTextIcon,
  EyeIcon,
  MicrophoneIcon,
  PaperAirplaneIcon,
  PhotoIcon,
  XMarkIcon,
} from "@heroicons/vue/24/outline";
import { useVoiceInput } from "../composables/useVoiceInput";
import MarkdownMessage from "./MarkdownMessage.vue";

interface FreezeFramePayload {
  width: number;
  height: number;
  dataUrl: string;
  isSample: boolean;
}

interface StreamToken {
  requestId: string;
  token: string;
  done: boolean;
}

interface AskResult {
  sessionId: string;
  answer: string;
  ocrText: string;
}

interface AgentInfo {
  id: string;
  label: string;
  command: string;
  installed: boolean;
}

interface AgyModelOption {
  id: string;
  label: string;
}

interface OverlayPreset {
  label: string;
  prompt: string;
}

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface DownloadProgress {
  modelId: string;
  downloadedBytes: number;
  totalBytes: number | null;
  done: boolean;
}

const DEFAULT_PRESETS: OverlayPreset[] = [
  { label: "Explain", prompt: "Explain clearly what is shown in this capture." },
  { label: "Fix Error", prompt: "Diagnose the error shown and give a concise fix." },
  { label: "Translate", prompt: "Translate the text in this capture to English cleanly." },
  { label: "Extract Table", prompt: "Extract any structured data or table as clean Markdown." },
];
const presets = ref<OverlayPreset[]>(DEFAULT_PRESETS);

const frame = ref<FreezeFramePayload | null>(null);
const dragging = ref(false);
const startPt = ref<{ x: number; y: number } | null>(null);
const box = ref<Box | null>(null);

const prompt = ref("");
const promptInputRef = ref<HTMLInputElement | null>(null);
const model = ref<string>("mink-s");
const agyModel = ref<string>("");
const agyModels = ref<AgyModelOption[]>([]);
const installedAgents = ref<AgentInfo[]>([]);
const asking = ref(false);
const answer = ref("");
const sessionId = ref<string | null>(null);
const statusNote = ref<string | null>(null);
const needsOcrInstall = ref(false);
const needsModelDownload = ref<"mink-s" | "mink" | null>(null);
const downloadingModel = ref(false);
const downloadProgress = ref<DownloadProgress | null>(null);

const downloadPercent = computed(() => {
  const p = downloadProgress.value;
  if (!p || !p.totalBytes || p.totalBytes <= 0) return null;
  return Math.min(100, Math.round((p.downloadedBytes / p.totalBytes) * 100));
});

const downloadMbLabel = computed(() => {
  const p = downloadProgress.value;
  if (!p) return "";
  const dlMb = (p.downloadedBytes / (1024 * 1024)).toFixed(1);
  if (p.totalBytes && p.totalBytes > 0) {
    const totMb = (p.totalBytes / (1024 * 1024)).toFixed(1);
    return `${dlMb} / ${totMb} MB`;
  }
  return `${dlMb} MB`;
});
const activeRequestId = ref<string | null>(null);

const {
  listening: voiceListening,
  voiceError,
  toggle: toggleVoice,
} = useVoiceInput((text) => {
  prompt.value = text;
});

let unlistenFrame: UnlistenFn | null = null;
let unlistenToken: UnlistenFn | null = null;
let unlistenSettings: UnlistenFn | null = null;
let unlistenDownload: UnlistenFn | null = null;

const hasSelection = computed(() => Boolean(box.value && box.value.width >= 8 && box.value.height >= 8));

const toolbarRef = ref<HTMLElement | null>(null);
const toolbarSize = ref({ width: 440, height: 240 });
let toolbarObserver: ResizeObserver | null = null;

watch(toolbarRef, (el) => {
  toolbarObserver?.disconnect();
  toolbarObserver = null;
  if (!el) return;
  const update = () => {
    const rect = el.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      toolbarSize.value = { width: rect.width, height: rect.height };
    }
  };
  update();
  toolbarObserver = new ResizeObserver(update);
  toolbarObserver.observe(el);
});

const toolbarStyle = computed(() => {
  if (!box.value) return {};
  const margin = 12;
  const bottomClearance = 160;
  const maxW = Math.max(240, window.innerWidth - margin * 2);
  const maxH = Math.max(160, window.innerHeight - margin * 2);
  const w = Math.min(toolbarSize.value.width || 440, maxW);
  const h = Math.min(toolbarSize.value.height || 240, maxH);

  const belowTop = box.value.y + box.value.height + 10;
  const aboveTop = box.value.y - h - 10;
  let top = belowTop;
  if (belowTop + h > window.innerHeight - bottomClearance) {
    if (aboveTop >= margin) {
      top = aboveTop;
    } else {
      top = Math.max(margin, window.innerHeight - h - bottomClearance);
    }
  }
  const left = Math.max(margin, Math.min(window.innerWidth - w - margin, box.value.x));
  return { top: `${Math.round(top)}px`, left: `${Math.round(left)}px` };
});

function renderedImageRect() {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  if (!frame.value || !frame.value.width || !frame.value.height) {
    return { left: 0, top: 0, width: vw, height: vh };
  }
  const scale = Math.min(vw / frame.value.width, vh / frame.value.height);
  const width = frame.value.width * scale;
  const height = frame.value.height * scale;
  return {
    left: (vw - width) / 2,
    top: (vh - height) / 2,
    width,
    height,
  };
}

function toPhysicalCropRect() {
  if (!box.value || !frame.value) return null;
  const r = renderedImageRect();
  const x1 = Math.max(r.left, box.value.x);
  const y1 = Math.max(r.top, box.value.y);
  const x2 = Math.min(r.left + r.width, box.value.x + box.value.width);
  const y2 = Math.min(r.top + r.height, box.value.y + box.value.height);
  const selW = Math.max(1, x2 - x1);
  const selH = Math.max(1, y2 - y1);
  const scaleX = frame.value.width / r.width;
  const scaleY = frame.value.height / r.height;
  return {
    x: Math.round((x1 - r.left) * scaleX),
    y: Math.round((y1 - r.top) * scaleY),
    width: Math.round(selW * scaleX),
    height: Math.round(selH * scaleY),
  };
}

function resetSelection() {
  dragging.value = false;
  startPt.value = null;
  box.value = null;
  answer.value = "";
  sessionId.value = null;
  statusNote.value = null;
  needsOcrInstall.value = false;
  needsModelDownload.value = null;
  asking.value = false;
  activeRequestId.value = null;
}

async function cancelOverlay() {
  resetSelection();
  frame.value = null;
  await invoke("cancel_capture");
}

function onPointerDown(e: PointerEvent) {
  if ((e.target as HTMLElement)?.closest("[data-toolbar]")) return;
  resetSelection();
  dragging.value = true;
  startPt.value = { x: e.clientX, y: e.clientY };
  box.value = { x: e.clientX, y: e.clientY, width: 0, height: 0 };
}

function onPointerMove(e: PointerEvent) {
  if (!dragging.value || !startPt.value) return;
  const x = Math.min(startPt.value.x, e.clientX);
  const y = Math.min(startPt.value.y, e.clientY);
  const width = Math.abs(e.clientX - startPt.value.x);
  const height = Math.abs(e.clientY - startPt.value.y);
  box.value = { x, y, width, height };
}

function onPointerUp() {
  if (!dragging.value) return;
  dragging.value = false;
  if (!hasSelection.value) {
    box.value = null;
  } else {
    void nextTick(() => promptInputRef.value?.focus());
  }
}

async function handleCopyOcr() {
  const rect = toPhysicalCropRect();
  if (!rect) return;
  needsOcrInstall.value = false;
  statusNote.value = "Running local OCR...";
  try {
    const text = await invoke<string>("ocr_selection", { rect, copyToClipboard: true });
    statusNote.value = text ? "OCR text copied to clipboard" : "No text detected";
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    statusNote.value = msg;
    if (msg.includes("Local OCR unavailable")) {
      needsOcrInstall.value = true;
    }
  }
}

async function copyOcrInstallCommand() {
  await navigator.clipboard.writeText("sudo apt update && sudo apt install -y tesseract-ocr");
  statusNote.value = "Install command copied. Run it in your terminal, then retry OCR.";
}

async function handleCopyImage() {
  const rect = toPhysicalCropRect();
  if (!rect) return;
  try {
    await invoke("copy_selection_image", { rect });
    statusNote.value = "Image copied to clipboard";
  } catch (err) {
    statusNote.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleSaveImage() {
  const rect = toPhysicalCropRect();
  if (!rect) return;
  try {
    const saved = await invoke<string | null>("save_selection_image", { rect });
    statusNote.value = saved ? `Saved to ${saved}` : "Save cancelled";
  } catch (err) {
    statusNote.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleWatchRegion() {
  const rect = toPhysicalCropRect();
  if (!rect) return;
  try {
    await invoke("start_watch", {
      rect,
      model: model.value,
      agentModel: model.value === "agent:agy" && agyModel.value ? agyModel.value : null,
      errorsOnly: true,
    });
    resetSelection();
  } catch (err) {
    statusNote.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleAsk(customPrompt?: string) {
  const rect = toPhysicalCropRect();
  const q = (customPrompt ?? prompt.value).trim() || "Explain what is shown in this capture.";
  if (!rect || asking.value) return;

  if (model.value === "mink-s" || model.value === "mink") {
    try {
      const st = await invoke<{ cache?: { minkSReady?: boolean; minkReady?: boolean } }>("niolens_status");
      const ready = model.value === "mink" ? Boolean(st?.cache?.minkReady) : Boolean(st?.cache?.minkSReady);
      if (!ready) {
        needsModelDownload.value = model.value;
        statusNote.value = `${model.value === "mink" ? "Mink (~1.32 GB)" : "Mink S (~280 MB)"} is not downloaded yet. Click Download to install it first.`;
        return;
      }
    } catch {
      // fall through to ask_selection if status probe fails
    }
  }

  const requestId = `${Date.now()}`;
  const modelLabel = model.value.startsWith("agent:")
    ? model.value.replace("agent:", "").toUpperCase()
    : model.value === "mink"
      ? "Mink"
      : "Mink S";

  activeRequestId.value = requestId;
  asking.value = true;
  answer.value = "";
  sessionId.value = null;

  try {
    await invoke("show_floating_pill", {
      title: q,
      model: modelLabel,
      requestId,
    });
    const res = await invoke<AskResult>("ask_selection", {
      rect,
      prompt: q,
      requestId,
      model: model.value,
      agentModel: model.value === "agent:agy" && agyModel.value ? agyModel.value : null,
    });
    await invoke("update_floating_pill", {
      title: q,
      content: res.answer,
      model: modelLabel,
      loading: false,
      requestId,
      sessionId: res.sessionId,
      error: null,
    });
    resetSelection();
    frame.value = null;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    await invoke("update_floating_pill", {
      title: q,
      content: "",
      model: modelLabel,
      loading: false,
      requestId,
      sessionId: null,
      error: msg,
    });
    resetSelection();
    frame.value = null;
  } finally {
    asking.value = false;
  }
}

async function handleQuickDownload() {
  if (!needsModelDownload.value || downloadingModel.value) return;
  downloadingModel.value = true;
  downloadProgress.value = {
    modelId: needsModelDownload.value,
    downloadedBytes: 0,
    totalBytes: null,
    done: false,
  };
  const target = needsModelDownload.value;
  statusNote.value = `Downloading ${target}...`;
  try {
    await invoke("download_model", { modelId: target });
    needsModelDownload.value = null;
    downloadProgress.value = null;
    statusNote.value = `${target === "mink" ? "Mink" : "Mink S"} downloaded! Click Ask or a preset to run.`;
  } catch (err) {
    statusNote.value = err instanceof Error ? err.message : String(err);
  } finally {
    downloadingModel.value = false;
  }
}

async function copyAnswer() {
  if (!answer.value) return;
  await navigator.clipboard.writeText(answer.value);
  statusNote.value = "Answer copied";
}

async function handleContinueInChat() {
  if (!sessionId.value) return;
  const sid = sessionId.value;
  resetSelection();
  await invoke("continue_in_chat", { sessionId: sid });
}

async function handlePinAnswer() {
  if (!answer.value) return;
  await invoke("pin_card", {
    title: prompt.value.trim().slice(0, 40) || "Capture Note",
    content: answer.value,
    model: model.value,
  });
  await cancelOverlay();
}

function onKeyDown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    void cancelOverlay();
  } else if (e.ctrlKey && e.code === "Space" && hasSelection.value) {
    e.preventDefault();
    toggleVoice();
  }
}

async function handleOpenImage() {
  try {
    await invoke<boolean>("open_image_in_overlay");
  } catch (err) {
    statusNote.value = err instanceof Error ? err.message : String(err);
  }
}

async function handlePaste(e: ClipboardEvent) {
  const items = e.clipboardData?.items;
  if (!items) return;
  for (const item of items) {
    if (item.type.startsWith("image/")) {
      const file = item.getAsFile();
      if (!file) continue;
      const buf = new Uint8Array(await file.arrayBuffer());
      await invoke("load_image_bytes_in_overlay", { bytes: Array.from(buf) });
      return;
    }
  }
}

async function handleDrop(e: DragEvent) {
  const file = e.dataTransfer?.files?.[0];
  if (!file || !file.type.startsWith("image/")) return;
  const buf = new Uint8Array(await file.arrayBuffer());
  await invoke("load_image_bytes_in_overlay", { bytes: Array.from(buf) });
}

async function pullFreezeFrameIfMissing() {
  if (frame.value) return;
  try {
    const pulled = await invoke<FreezeFramePayload | null>("get_freeze_frame");
    if (pulled && !frame.value) {
      frame.value = pulled;
    }
  } catch {
    // ignore
  }
}

onMounted(async () => {
  document.documentElement.style.backgroundColor = "#09090b";
  document.body.style.backgroundColor = "#09090b";
  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("paste", handlePaste);
  window.addEventListener("focus", pullFreezeFrameIfMissing);
  await pullFreezeFrameIfMissing();
  setTimeout(() => {
    void pullFreezeFrameIfMissing();
  }, 150);
  try {
    const [list, settings] = await Promise.all([
      invoke<AgentInfo[]>("list_agents"),
      invoke<{ defaultModel: string; agyModel?: string | null; presets?: OverlayPreset[] }>("get_settings"),
    ]);
    installedAgents.value = list.filter((a) => a.installed);
    if (settings.defaultModel) {
      model.value = settings.defaultModel;
    }
    if (settings.agyModel) {
      agyModel.value = settings.agyModel;
    }
    if (settings.presets?.length) {
      presets.value = settings.presets;
    }
    if (installedAgents.value.some((a) => a.id === "agy")) {
      agyModels.value = await invoke<AgyModelOption[]>("list_agy_models");
    }
  } catch {
    installedAgents.value = [];
  }
  unlistenSettings = await listen<{ defaultModel: string; presets?: OverlayPreset[] }>(
    "niolens://settings-updated",
    (e) => {
      if (e.payload.defaultModel) {
        model.value = e.payload.defaultModel;
      }
      if (e.payload.presets?.length) {
        presets.value = e.payload.presets;
      }
    }
  );
  unlistenFrame = await listen<FreezeFramePayload>("niolens://freeze-frame", (e) => {
    resetSelection();
    frame.value = e.payload;
  });
  unlistenToken = await listen<StreamToken>("niolens://stream-token", (e) => {
    if (e.payload.requestId !== activeRequestId.value) return;
    if (e.payload.token) {
      answer.value += e.payload.token;
    }
    if (e.payload.done) {
      asking.value = false;
    }
  });
  unlistenDownload = await listen<DownloadProgress>("niolens://download-progress", (e) => {
    downloadProgress.value = e.payload;
  });
});

onUnmounted(() => {
  window.removeEventListener("keydown", onKeyDown);
  window.removeEventListener("paste", handlePaste);
  window.removeEventListener("focus", pullFreezeFrameIfMissing);
  toolbarObserver?.disconnect();
  unlistenFrame?.();
  unlistenToken?.();
  unlistenSettings?.();
  unlistenDownload?.();
});
</script>

<template>
  <div
    class="fixed inset-0 select-none overflow-hidden cursor-crosshair bg-black/70"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerUp"
    @dragover.prevent
    @drop.prevent="handleDrop"
  >
    <img
      v-if="frame"
      :src="frame.dataUrl"
      alt=""
      draggable="false"
      class="pointer-events-none fixed inset-0 h-full w-full object-contain opacity-85"
    />

    <div
      v-if="box"
      class="pointer-events-none fixed border-2 border-primary bg-primary/5 shadow-[0_0_0_9999px_rgba(0,0,0,0.45)]"
      :style="{
        left: `${box.x}px`,
        top: `${box.y}px`,
        width: `${box.width}px`,
        height: `${box.height}px`,
      }"
    />

    <div
      v-if="!box"
      data-toolbar
      class="fixed top-5 left-1/2 -translate-x-1/2 flex items-center gap-2 rounded-full border bg-card/90 px-4 py-1.5 text-xs text-foreground shadow-lg cursor-default"
    >
      <span v-if="frame?.isSample" class="text-amber-400">[Sample Overlay]</span>
      <span>Drag to select · Drop or <kbd class="font-mono text-primary">Ctrl+V</kbd> image · <kbd class="font-mono text-primary">Esc</kbd> cancel</span>
      <button
        type="button"
        @click="handleOpenImage"
        class="inline-flex items-center gap-1 rounded-full bg-secondary px-2.5 py-0.5 text-[11px] hover:bg-secondary/80"
      >
        <PhotoIcon class="h-3 w-3" /> Open Image
      </button>
    </div>

    <div
      v-if="hasSelection && !dragging"
      ref="toolbarRef"
      data-toolbar
      class="fixed z-50 w-[440px] max-w-[calc(100vw-24px)] max-h-[calc(100vh-24px)] overflow-y-auto rounded-lg border bg-card/95 p-3 shadow-2xl backdrop-blur space-y-2.5 cursor-default"
      :style="toolbarStyle"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="preset in presets"
            :key="preset.label"
            type="button"
            :title="preset.prompt"
            @click="handleAsk(preset.prompt)"
            class="rounded-md bg-secondary px-2 py-1 text-[11px] font-medium hover:bg-secondary/80"
          >
            {{ preset.label }}
          </button>
        </div>
        <button
          type="button"
          title="Cancel (Esc)"
          @click="cancelOverlay"
          class="rounded p-1 text-muted-foreground hover:bg-secondary hover:text-foreground"
        >
          <XMarkIcon class="h-3.5 w-3.5" />
        </button>
      </div>

      <form class="flex items-center gap-1.5" @submit.prevent="handleAsk()">
        <input
          ref="promptInputRef"
          v-model="prompt"
          type="text"
          :placeholder="model === 'mink' ? 'Ask Mink...' : 'Ask about this selection...'"
          class="h-8 flex-1 rounded-md border bg-background px-2.5 text-xs focus:outline-none focus:ring-1 focus:ring-ring"
        />
        <button
          type="button"
          title="Voice input (Ctrl+Space)"
          @click="toggleVoice(); if (voiceError) statusNote = voiceError;"
          class="h-8 inline-flex items-center justify-center rounded-md border px-2 text-xs hover:bg-secondary"
          :class="voiceListening ? 'border-red-400 text-red-400 animate-pulse' : 'text-muted-foreground'"
        >
          <MicrophoneIcon class="h-3.5 w-3.5" />
        </button>
        <button
          type="submit"
          :disabled="asking"
          class="h-8 inline-flex items-center gap-1 rounded-md bg-primary px-3 text-xs font-medium text-primary-foreground hover:opacity-90 disabled:opacity-60"
        >
          <ArrowPathIcon v-if="asking" class="h-3.5 w-3.5 animate-spin" />
          <PaperAirplaneIcon v-else class="h-3.5 w-3.5" />
          Ask
        </button>
      </form>

      <div class="flex flex-wrap items-center justify-between gap-1.5 text-[11px]">
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            @click="handleCopyOcr"
            class="inline-flex items-center gap-1 rounded border px-2 py-1 hover:bg-secondary"
          >
            <DocumentTextIcon class="h-3 w-3" /> Copy OCR
          </button>
          <button
            type="button"
            @click="handleCopyImage"
            class="inline-flex items-center gap-1 rounded border px-2 py-1 hover:bg-secondary"
          >
            <DocumentDuplicateIcon class="h-3 w-3" /> Image
          </button>
          <button
            type="button"
            @click="handleSaveImage"
            class="inline-flex items-center gap-1 rounded border px-2 py-1 hover:bg-secondary"
          >
            <ArrowDownTrayIcon class="h-3 w-3" /> Save
          </button>
          <button
            type="button"
            title="Watch this region for errors and auto-diagnose"
            @click="handleWatchRegion"
            class="inline-flex items-center gap-1 rounded border border-primary/50 text-primary px-2 py-1 hover:bg-primary/10"
          >
            <EyeIcon class="h-3 w-3" /> Watch
          </button>
        </div>

        <div class="flex items-center gap-1.5">
          <select
            v-model="model"
            class="rounded border bg-background text-foreground px-2 py-1 text-[11px]"
          >
            <option value="mink-s" class="bg-background text-foreground">Mink S (Offline)</option>
            <option value="mink" class="bg-background text-foreground">Mink</option>
            <option
              v-for="ag in installedAgents"
              :key="ag.id"
              :value="`agent:${ag.id}`"
              class="bg-background text-foreground"
            >
              {{ ag.label }} ({{ ag.command }})
            </option>
          </select>
          <select
            v-if="model === 'agent:agy' && agyModels.length > 0"
            v-model="agyModel"
            class="max-w-[140px] rounded border bg-background text-foreground px-1.5 py-1 text-[11px]"
          >
            <option value="" class="bg-background text-foreground">Default</option>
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
      </div>

      <p v-if="statusNote" class="text-[11px] text-muted-foreground">{{ statusNote }}</p>

      <div
        v-if="needsOcrInstall"
        class="rounded-md border bg-background/85 p-2.5 text-[11px] space-y-2"
      >
        <p class="font-medium text-foreground">Install Local OCR (`tesseract-ocr`)</p>
        <p class="text-muted-foreground">
          Run <code class="text-foreground">sudo apt install -y tesseract-ocr</code> in your terminal, then click Retry.
        </p>
        <div class="flex items-center justify-end gap-1.5">
          <button
            type="button"
            @click="copyOcrInstallCommand"
            class="inline-flex items-center gap-1 rounded border px-2 py-1 hover:bg-secondary"
          >
            <DocumentDuplicateIcon class="h-3 w-3" /> Copy Command
          </button>
          <button
            type="button"
            @click="handleCopyOcr"
            class="inline-flex items-center gap-1 rounded bg-primary px-2.5 py-1 text-primary-foreground font-medium hover:opacity-90"
          >
            Retry OCR
          </button>
        </div>
      </div>

      <div v-if="needsModelDownload" class="rounded-md border bg-background/80 px-2.5 py-2 text-[11px] space-y-1.5">
        <div class="flex items-center justify-between gap-2">
          <span class="text-muted-foreground">
            <template v-if="downloadingModel">
              Downloading {{ needsModelDownload }}
              <span v-if="downloadPercent !== null" class="text-foreground font-mono">
                ({{ downloadPercent }}% · {{ downloadMbLabel }})
              </span>
              <span v-else-if="downloadMbLabel" class="text-foreground font-mono">
                ({{ downloadMbLabel }})
              </span>
            </template>
            <template v-else>
              Need {{ needsModelDownload }} locally?
            </template>
          </span>
          <button
            type="button"
            :disabled="downloadingModel"
            @click="handleQuickDownload"
            class="inline-flex items-center gap-1 rounded bg-primary px-2.5 py-1 text-primary-foreground font-medium hover:opacity-90 disabled:opacity-60 shrink-0"
          >
            <ArrowDownTrayIcon class="h-3 w-3" />
            {{ downloadingModel ? (downloadPercent !== null ? `${downloadPercent}%` : "Downloading...") : `Download ${needsModelDownload}` }}
          </button>
        </div>
        <div v-if="downloadingModel" class="h-1.5 w-full overflow-hidden rounded-full bg-secondary">
          <div
            class="h-full bg-primary transition-all duration-150"
            :style="{ width: `${downloadPercent ?? 15}%` }"
          ></div>
        </div>
      </div>

      <div
        v-if="answer"
        class="max-h-56 overflow-y-auto rounded-md border bg-background/90 p-2.5 space-y-2"
      >
        <MarkdownMessage :content="answer" />
        <div class="flex justify-end gap-1.5 pt-1">
          <button
            type="button"
            @click="handlePinAnswer"
            class="inline-flex items-center gap-1 rounded bg-secondary px-2 py-0.5 text-[11px] hover:bg-secondary/80"
          >
            <BookmarkIcon class="h-3 w-3" /> Pin
          </button>
          <button
            type="button"
            @click="copyAnswer"
            class="inline-flex items-center gap-1 rounded bg-secondary px-2 py-0.5 text-[11px] hover:bg-secondary/80"
          >
            <DocumentDuplicateIcon class="h-3 w-3" /> Copy
          </button>
          <button
            v-if="sessionId"
            type="button"
            @click="handleContinueInChat"
            class="inline-flex items-center gap-1 rounded bg-primary px-2 py-0.5 text-[11px] text-primary-foreground hover:opacity-90"
          >
            <ChatBubbleLeftRightIcon class="h-3 w-3" /> Continue in Chat
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
