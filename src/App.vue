<script setup lang="ts">
import { getCurrentWindow } from "@tauri-apps/api/window";
import MainWindow from "./components/MainWindow.vue";
import OverlayWindow from "./components/OverlayWindow.vue";
import PinWindow from "./components/PinWindow.vue";

const label = getCurrentWindow().label;
</script>

<template>
  <OverlayWindow v-if="label === 'overlay'" />
  <PinWindow v-else-if="label === 'pin'" />
  <MainWindow v-else />
</template>
