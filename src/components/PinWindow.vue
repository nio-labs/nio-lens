<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { DocumentDuplicateIcon, XMarkIcon, CheckIcon } from "@heroicons/vue/24/outline";
import MarkdownMessage from "./MarkdownMessage.vue";

interface PinPayload {
  title: string;
  content: string;
  model: string;
}

const title = ref("Pinned Note");
const content = ref("");
const model = ref("");
const copied = ref(false);
let unlisten: UnlistenFn | null = null;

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

async function closePin() {
  await invoke("close_pin_card");
}

onMounted(async () => {
  unlisten = await listen<PinPayload>("niolens://pin-payload", (event) => {
    title.value = event.payload.title || "Pinned Note";
    content.value = event.payload.content || "";
    model.value = event.payload.model || "";
  });
});

onUnmounted(() => {
  if (unlisten) unlisten();
});
</script>

<template>
  <div class="flex h-screen w-screen flex-col overflow-hidden border border-slate-700/80 bg-slate-950/95 text-slate-100 shadow-2xl">
    <header
      data-tauri-drag-region
      class="flex cursor-move items-center justify-between border-b border-slate-800/80 bg-slate-900/90 px-3 py-2 select-none"
    >
      <div data-tauri-drag-region class="flex min-w-0 items-center gap-2">
        <span class="h-2 w-2 shrink-0 rounded-full bg-indigo-400"></span>
        <span data-tauri-drag-region class="truncate text-xs font-medium text-slate-200">{{ title }}</span>
        <span
          v-if="model"
          class="shrink-0 rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-400"
        >
          {{ model }}
        </span>
      </div>
      <div class="flex items-center gap-1">
        <button
          type="button"
          class="rounded p-1 text-slate-400 transition hover:bg-slate-800 hover:text-slate-100"
          title="Copy Markdown"
          @click="copyContent"
        >
          <CheckIcon v-if="copied" class="h-3.5 w-3.5 text-emerald-400" />
          <DocumentDuplicateIcon v-else class="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-slate-400 transition hover:bg-slate-800 hover:text-rose-300"
          title="Close Pin Card"
          @click="closePin"
        >
          <XMarkIcon class="h-3.5 w-3.5" />
        </button>
      </div>
    </header>
    <main class="flex-1 overflow-y-auto px-3.5 py-2.5 text-xs leading-relaxed">
      <MarkdownMessage v-if="content" :content="content" />
      <p v-else class="text-slate-500">Waiting for pinned answer...</p>
    </main>
  </div>
</template>
