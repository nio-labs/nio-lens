<script setup lang="ts">
import { onMounted, onUnmounted } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { initThemeSync } from "./lib/theme";
import MainWindow from "./components/MainWindow.vue";
import OverlayWindow from "./components/OverlayWindow.vue";
import PinWindow from "./components/PinWindow.vue";

const label = getCurrentWindow().label;
let unlistenTheme: UnlistenFn | null = null;

onMounted(async () => {
  unlistenTheme = await initThemeSync();
});

onUnmounted(() => {
  if (unlistenTheme) unlistenTheme();
});
</script>

<template>
  <OverlayWindow v-if="label === 'overlay'" />
  <PinWindow v-else-if="label === 'pin'" />
  <MainWindow v-else />
</template>
