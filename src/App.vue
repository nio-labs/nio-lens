<script setup lang="ts">
import { getCurrentWindow } from "@tauri-apps/api/window";
import MainWindow from "./components/MainWindow.vue";
import OverlayWindow from "./components/OverlayWindow.vue";

const isOverlay = getCurrentWindow().label === "overlay";
</script>

<template>
  <OverlayWindow v-if="isOverlay" />
  <MainWindow v-else />
</template>
