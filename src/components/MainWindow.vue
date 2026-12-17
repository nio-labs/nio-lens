<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Camera, Download, CheckCircle2, Sparkles } from "lucide-vue-next";

interface AppStatus {
  version: string;
  modelsDir: string;
  minkSReady: boolean;
  hotkey: string;
}

interface DownloadProgress {
  modelId: string;
  downloadedBytes: number;
  totalBytes: number | null;
  done: boolean;
}

const status = ref<AppStatus | null>(null);
const downloading = ref(false);
const progress = ref<DownloadProgress | null>(null);
const error = ref<string | null>(null);
let unlistenProgress: UnlistenFn | null = null;

const percent = computed(() => {
  if (!progress.value?.totalBytes) return null;
  return Math.min(
    100,
    Math.round((progress.value.downloadedBytes / progress.value.totalBytes) * 100)
  );
});

const downloadedMb = computed(() =>
  progress.value ? (progress.value.downloadedBytes / (1024 * 1024)).toFixed(1) : "0.0"
);

async function refreshStatus() {
  status.value = await invoke<AppStatus>("niolens_status");
}

async function handleDownloadMinkS() {
  downloading.value = true;
  error.value = null;
  try {
    await invoke("download_mink_s");
    await refreshStatus();
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err);
  } finally {
    downloading.value = false;
  }
}

async function handleCaptureNow() {
  error.value = null;
  try {
    await invoke("start_capture");
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err);
  }
}

onMounted(async () => {
  unlistenProgress = await listen<DownloadProgress>("niolens://download-progress", (e) => {
    progress.value = e.payload;
    if (e.payload.done && status.value) {
      status.value.minkSReady = true;
    }
  });
  try {
    await refreshStatus();
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err);
  }
});

onUnmounted(() => {
  unlistenProgress?.();
});
</script>

<template>
  <main class="min-h-screen flex items-center justify-center p-5 bg-background text-foreground">
    <section class="w-full rounded-lg border bg-card p-5 shadow-lg space-y-4">
      <header class="flex items-center justify-between gap-3">
        <div class="flex items-center gap-2.5">
          <div class="h-9 w-9 rounded-md bg-primary/15 text-primary flex items-center justify-center">
            <Sparkles class="h-5 w-5" />
          </div>
          <div>
            <h1 class="text-lg font-semibold leading-tight">NioLens</h1>
            <p class="text-xs text-muted-foreground">Local screen-to-AI overlay · Offline</p>
          </div>
        </div>
        <span
          v-if="status"
          class="rounded-full border px-2.5 py-0.5 text-xs font-mono text-muted-foreground"
        >
          v{{ status.version }}
        </span>
      </header>

      <div v-if="status" class="rounded-md bg-secondary/50 p-3 text-xs space-y-2">
        <div class="flex items-center justify-between gap-2">
          <span class="text-muted-foreground">Shortcut</span>
          <kbd class="rounded border bg-background px-2 py-0.5 font-mono text-[11px]">
            {{ status.hotkey }}
          </kbd>
        </div>
        <div class="flex items-center justify-between gap-2">
          <span class="text-muted-foreground">Model cache</span>
          <span class="font-mono truncate max-w-[230px]">{{ status.modelsDir }}</span>
        </div>
        <div class="flex items-center justify-between gap-2">
          <span class="text-muted-foreground">Default model</span>
          <span v-if="status.minkSReady" class="inline-flex items-center gap-1 text-primary font-medium">
            <CheckCircle2 class="h-3.5 w-3.5" /> Mink S ready
          </span>
          <span v-else class="text-amber-400 font-medium">Mink S not downloaded</span>
        </div>
      </div>

      <div v-if="status && !status.minkSReady" class="space-y-2">
        <button
          type="button"
          :disabled="downloading"
          @click="handleDownloadMinkS"
          class="w-full inline-flex items-center justify-center gap-2 rounded-md bg-secondary px-3 py-2 text-xs font-medium hover:bg-secondary/80 disabled:opacity-60"
        >
          <Download class="h-3.5 w-3.5" />
          <span v-if="!downloading">Download Mink S (~319 MB)</span>
          <span v-else-if="percent !== null">Downloading Mink S... {{ percent }}% ({{ downloadedMb }} MB)</span>
          <span v-else>Downloading Mink S... {{ downloadedMb }} MB</span>
        </button>
        <div v-if="downloading && percent !== null" class="h-1.5 w-full rounded-full bg-secondary overflow-hidden">
          <div class="h-full bg-primary transition-all" :style="{ width: `${percent}%` }" />
        </div>
      </div>

      <button
        type="button"
        @click="handleCaptureNow"
        class="w-full inline-flex items-center justify-center gap-2 rounded-md bg-primary px-4 py-2.5 text-sm font-medium text-primary-foreground hover:opacity-90 transition"
      >
        <Camera class="h-4 w-4" />
        Capture Region
      </button>

      <p v-if="error" class="text-xs text-red-400 break-words">{{ error }}</p>
    </section>
  </main>
</template>
