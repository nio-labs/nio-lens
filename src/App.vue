<script setup lang="ts">
import { onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";

interface AppStatus {
  version: string;
  modelsDir: string;
  minkSReady: boolean;
}

const status = ref<AppStatus | null>(null);
const error = ref<string | null>(null);

onMounted(async () => {
  try {
    status.value = await invoke<AppStatus>("niolens_status");
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err);
  }
});
</script>

<template>
  <main class="min-h-screen flex items-center justify-center p-6 bg-background text-foreground">
    <section class="w-full max-w-md rounded-lg border bg-card p-6 shadow-lg space-y-4">
      <div class="flex items-center justify-between">
        <div>
          <h1 class="text-xl font-semibold tracking-tight">NioLens</h1>
          <p class="text-sm text-muted-foreground">
            Lightweight screen-to-AI overlay · Local &amp; Offline
          </p>
        </div>
        <span
          v-if="status"
          class="rounded-full bg-primary/15 px-2.5 py-0.5 text-xs font-medium text-primary"
        >
          v{{ status.version }}
        </span>
      </div>

      <div v-if="status" class="rounded-md bg-secondary/50 p-3 text-xs space-y-1.5">
        <div class="flex justify-between gap-2">
          <span class="text-muted-foreground">Model cache</span>
          <span class="font-mono truncate">{{ status.modelsDir }}</span>
        </div>
        <div class="flex justify-between gap-2">
          <span class="text-muted-foreground">Mink S</span>
          <span :class="status.minkSReady ? 'text-primary' : 'text-amber-400'">
            {{ status.minkSReady ? "Ready" : "Pending first-run download" }}
          </span>
        </div>
      </div>

      <p v-else-if="error" class="text-xs text-red-400">
        {{ error }}
      </p>
      <p v-else class="text-xs text-muted-foreground">Initializing NioLens...</p>
    </section>
  </main>
</template>
