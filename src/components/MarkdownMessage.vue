<script setup lang="ts">
import { computed, ref } from "vue";
import { CheckIcon, DocumentDuplicateIcon } from "@heroicons/vue/24/outline";

const props = defineProps<{
  content: string;
}>();

interface Block {
  type: "text" | "code";
  lang?: string;
  body: string;
}

const copiedIdx = ref<number | null>(null);

const blocks = computed<Block[]>(() => {
  const result: Block[] = [];
  const fenceRegex = /```([a-zA-Z0-9_-]*)\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = fenceRegex.exec(props.content)) !== null) {
    if (match.index > lastIndex) {
      const text = props.content.slice(lastIndex, match.index).trim();
      if (text) result.push({ type: "text", body: text });
    }
    result.push({
      type: "code",
      lang: match[1] || "code",
      body: match[2].replace(/\n$/, ""),
    });
    lastIndex = fenceRegex.lastIndex;
  }

  if (lastIndex < props.content.length) {
    const rest = props.content.slice(lastIndex).trim();
    if (rest) result.push({ type: "text", body: rest });
  }

  if (result.length === 0 && props.content.trim()) {
    result.push({ type: "text", body: props.content });
  }

  return result;
});

async function copyCode(idx: number, code: string) {
  await navigator.clipboard.writeText(code);
  copiedIdx.value = idx;
  setTimeout(() => {
    if (copiedIdx.value === idx) copiedIdx.value = null;
  }, 1500);
}
</script>

<template>
  <div class="space-y-2 text-xs leading-relaxed">
    <template v-for="(blk, idx) in blocks" :key="idx">
      <div v-if="blk.type === 'code'" class="rounded-md border bg-background overflow-hidden">
        <div class="flex items-center justify-between border-b bg-secondary/40 px-2.5 py-1 text-[10px] text-muted-foreground">
          <span class="font-mono">{{ blk.lang }}</span>
          <button
            type="button"
            @click="copyCode(idx, blk.body)"
            class="inline-flex items-center gap-1 hover:text-foreground"
          >
            <CheckIcon v-if="copiedIdx === idx" class="h-3 w-3 text-primary" />
            <DocumentDuplicateIcon v-else class="h-3 w-3" />
            {{ copiedIdx === idx ? "Copied" : "Copy" }}
          </button>
        </div>
        <pre class="overflow-x-auto p-2.5 font-mono text-[11px] text-foreground">{{ blk.body }}</pre>
      </div>
      <p v-else class="whitespace-pre-wrap">{{ blk.body }}</p>
    </template>
  </div>
</template>
