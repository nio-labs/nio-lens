<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import {
  ArrowsPointingOutIcon,
  ChatBubbleLeftRightIcon,
  CheckIcon,
  DocumentDuplicateIcon,
  XMarkIcon,
} from "@heroicons/vue/24/outline";
import MarkdownMessage from "./MarkdownMessage.vue";

interface PinPayload {
  title: string;
  content: string;
  model: string;
  loading?: boolean;
  requestId?: string | null;
  sessionId?: string | null;
  error?: string | null;
}

interface StreamToken {
  requestId: string;
  token: string;
  done: boolean;
}

const title = ref("NioLens");
const content = ref("");
const model = ref("");
const loading = ref(false);
const requestId = ref<string | null>(null);
const sessionId = ref<string | null>(null);
const errorMsg = ref<string | null>(null);
const copied = ref(false);
let expandedSize = false;
let unlistenPayload: UnlistenFn | null = null;
let unlistenToken: UnlistenFn | null = null;

function startDrag(e: MouseEvent) {
  if (e.button !== 0) return;
  if ((e.target as HTMLElement)?.closest("button")) return;
  getCurrentWindow().startDragging().catch(() => {});
}

async function ensureExpandedSize() {
  if (expandedSize) return;
  expandedSize = true;
  await getCurrentWindow().setSize(new LogicalSize(440, 340)).catch(() => {});
}

async function copyOcrInstallCmd() {
  try {
    await navigator.clipboard.writeText("sudo apt update && sudo apt install -y tesseract-ocr");
    copied.value = true;
    setTimeout(() => {
      copied.value = false;
    }, 1500);
  } catch {
    // clipboard may be restricted in headless contexts
  }
}

async function copyContent() {
  if (!content.value) return;
  try {
    await navigator.clipboard.writeText(content.value);
    copied.value = true;
    setTimeout(() => {
      copied.value = false;
    }, 1500);
  } catch {
    // clipboard may be restricted in headless contexts
  }
}

async function openInChat() {
  if (!sessionId.value) return;
  await invoke("continue_in_chat", { sessionId: sessionId.value });
  await invoke("close_pin_card");
}

async function restoreMainWindow() {
  if (sessionId.value) {
    await invoke("continue_in_chat", { sessionId: sessionId.value });
  } else {
    await invoke("open_main_window");
  }
}

async function closePin() {
  await invoke("close_pin_card");
}

onMounted(async () => {
  document.documentElement.style.backgroundColor = "transparent";
  document.body.style.backgroundColor = "transparent";
  unlistenPayload = await listen<PinPayload>("niolens://pin-payload", (event) => {
    title.value = event.payload.title || "NioLens";
    content.value = event.payload.content || "";
    model.value = event.payload.model || "";
    loading.value = Boolean(event.payload.loading);
    requestId.value = event.payload.requestId ?? null;
    sessionId.value = event.payload.sessionId ?? null;
    errorMsg.value = event.payload.error ?? null;
    expandedSize = Boolean(content.value || errorMsg.value || !loading.value);
  });
  unlistenToken = await listen<StreamToken>("niolens://stream-token", (event) => {
    if (!requestId.value || event.payload.requestId !== requestId.value) return;
    if (event.payload.token) {
      content.value += event.payload.token;
      void ensureExpandedSize();
    }
    if (event.payload.done) {
      loading.value = false;
    }
  });
});

onUnmounted(() => {
  unlistenPayload?.();
  unlistenToken?.();
});
</script>

<template>
  <div class="flex h-screen w-screen flex-col justify-end bg-transparent">
    <!-- Compact Stitch-style floating pill while thinking before first token -->
    <div
      v-if="loading && !content && !errorMsg"
      data-tauri-drag-region
      @mousedown="startDrag"
      class="flex h-12 w-full cursor-move items-center justify-between gap-2.5 rounded-full border border-primary/50 bg-card px-3.5 py-2 text-foreground shadow-lg select-none"
    >
      <div data-tauri-drag-region class="flex min-w-0 items-center gap-2">
        <img src="/logo.svg" alt="NioLens" class="h-5 w-5 rounded shrink-0 pointer-events-none" />
        <span class="relative flex h-2 w-2 shrink-0">
          <span class="absolute inline-flex h-full w-full animate-ping rounded-full bg-primary opacity-75"></span>
          <span class="relative inline-flex h-2 w-2 rounded-full bg-primary"></span>
        </span>
        <span data-tauri-drag-region class="truncate text-xs font-medium text-foreground">
          {{ title }}
        </span>
        <span
          v-if="model"
          class="shrink-0 rounded-full bg-secondary px-2 py-0.5 text-[10px] text-primary"
        >
          {{ model }}
        </span>
      </div>
      <div class="flex items-center gap-1 shrink-0">
        <button
          type="button"
          class="rounded-full p-1 text-muted-foreground transition hover:bg-secondary hover:text-foreground"
          title="Open NioLens"
          @click="restoreMainWindow"
        >
          <ArrowsPointingOutIcon class="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          class="rounded-full p-1 text-muted-foreground transition hover:bg-secondary hover:text-rose-400"
          title="Dismiss"
          @click="closePin"
        >
          <XMarkIcon class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    <!-- Expanded floating card once streaming starts or error/content is ready -->
    <div
      v-else
      class="flex h-full w-full flex-col overflow-hidden rounded-xl border border-border bg-background/95 text-foreground"
    >
      <header
        data-tauri-drag-region
        @mousedown="startDrag"
        class="flex cursor-move items-center justify-between border-b border-border bg-card/90 px-3 py-2 select-none"
      >
        <div data-tauri-drag-region class="flex min-w-0 items-center gap-2">
          <img src="/logo.svg" alt="NioLens" class="h-5 w-5 rounded shrink-0 pointer-events-none" />
          <span
            class="h-2 w-2 shrink-0 rounded-full"
            :class="errorMsg ? 'bg-rose-400' : loading ? 'bg-primary animate-pulse' : 'bg-indigo-400'"
          ></span>
          <span data-tauri-drag-region class="truncate text-xs font-medium text-foreground">{{ title }}</span>
          <span
            v-if="model"
            class="shrink-0 rounded bg-secondary px-1.5 py-0.5 text-[10px] text-muted-foreground"
          >
            {{ model }}
          </span>
        </div>
        <div class="flex items-center gap-1 shrink-0">
          <button
            v-if="sessionId"
            type="button"
            class="inline-flex items-center gap-1 rounded bg-primary/15 px-1.5 py-0.5 text-[10px] text-primary transition hover:bg-primary/25"
            title="Continue in Chat"
            @click="openInChat"
          >
            <ChatBubbleLeftRightIcon class="h-3 w-3" />
            <span>Chat</span>
          </button>
          <button
            type="button"
            class="rounded p-1 text-muted-foreground transition hover:bg-secondary hover:text-foreground"
            title="Open NioLens"
            @click="restoreMainWindow"
          >
            <ArrowsPointingOutIcon class="h-3.5 w-3.5" />
          </button>
          <button
            v-if="content"
            type="button"
            class="rounded p-1 text-muted-foreground transition hover:bg-secondary hover:text-foreground"
            title="Copy Markdown"
            @click="copyContent"
          >
            <CheckIcon v-if="copied" class="h-3.5 w-3.5 text-primary" />
            <DocumentDuplicateIcon v-else class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            class="rounded p-1 text-muted-foreground transition hover:bg-secondary hover:text-rose-400"
            title="Close"
            @click="closePin"
          >
            <XMarkIcon class="h-3.5 w-3.5" />
          </button>
        </div>
      </header>
      <main class="flex-1 overflow-y-auto px-3.5 py-2.5 text-xs leading-relaxed">
        <div v-if="errorMsg" class="rounded-lg border border-rose-500/40 bg-rose-500/10 p-2.5 text-[11px] text-rose-500 dark:text-rose-200 space-y-2">
          <p>{{ errorMsg }}</p>
          <button
            v-if="errorMsg.includes('Local OCR unavailable')"
            type="button"
            @click="copyOcrInstallCmd"
            class="inline-flex items-center gap-1 rounded bg-secondary px-2 py-1 text-[10px] font-medium text-foreground hover:bg-secondary/80"
          >
            <CheckIcon v-if="copied" class="h-3 w-3 text-primary" />
            <DocumentDuplicateIcon v-else class="h-3 w-3" />
            {{ copied ? "Copied install command" : "Copy install command (tesseract-ocr)" }}
          </button>
        </div>
        <MarkdownMessage v-else-if="content" :content="content" />
        <p v-else class="text-muted-foreground">Waiting for answer…</p>
      </main>
    </div>
  </div>
</template>
