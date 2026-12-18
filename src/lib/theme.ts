import { ref } from "vue";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ThemeMode = "dark" | "light";

const STORAGE_KEY = "niolens_theme";
export const currentTheme = ref<ThemeMode>("dark");

export function readStoredTheme(): ThemeMode {
  try {
    return localStorage.getItem(STORAGE_KEY) === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

export function applyTheme(mode: ThemeMode): void {
  currentTheme.value = mode;
  if (typeof document !== "undefined") {
    const root = document.documentElement;
    root.classList.toggle("dark", mode === "dark");
    root.setAttribute("data-theme", mode);
  }
}

export async function setTheme(mode: ThemeMode): Promise<void> {
  applyTheme(mode);
  try {
    localStorage.setItem(STORAGE_KEY, mode);
  } catch {
    // ignore storage errors in restricted environments
  }
  try {
    await emit("niolens://theme-changed", mode);
  } catch {
    // ignore outside Tauri runtime (e.g. Vitest / browser preview)
  }
}

export async function toggleTheme(): Promise<ThemeMode> {
  const next: ThemeMode = currentTheme.value === "dark" ? "light" : "dark";
  await setTheme(next);
  return next;
}

export async function initThemeSync(): Promise<UnlistenFn | null> {
  applyTheme(readStoredTheme());
  try {
    return await listen<ThemeMode>("niolens://theme-changed", (event) => {
      if (event.payload === "light" || event.payload === "dark") {
        applyTheme(event.payload);
      }
    });
  } catch {
    return null;
  }
}
