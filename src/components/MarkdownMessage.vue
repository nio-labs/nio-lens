<script setup lang="ts">
import { computed, ref } from "vue";
import { CheckIcon, DocumentDuplicateIcon } from "@heroicons/vue/24/outline";
import { parseMarkdownBlocks, renderInlineMarkdown } from "../lib/markdown";

const props = defineProps<{
  content: string;
}>();

const copiedIdx = ref<number | null>(null);
const blocks = computed(() => parseMarkdownBlocks(props.content));

async function copyCode(idx: number, code: string) {
  try {
    await navigator.clipboard.writeText(code);
    copiedIdx.value = idx;
    setTimeout(() => {
      if (copiedIdx.value === idx) copiedIdx.value = null;
    }, 1500);
  } catch {
    // clipboard may be restricted in headless contexts
  }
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

      <h3
        v-else-if="blk.type === 'heading'"
        class="font-semibold text-foreground"
        :class="blk.level === 1 ? 'text-sm' : blk.level === 2 ? 'text-[13px]' : 'text-xs'"
        v-html="renderInlineMarkdown(blk.text)"
      />

      <blockquote
        v-else-if="blk.type === 'quote'"
        class="border-l-2 border-primary/60 pl-2.5 text-muted-foreground whitespace-pre-wrap"
        v-html="renderInlineMarkdown(blk.text)"
      />

      <component
        :is="blk.ordered ? 'ol' : 'ul'"
        v-else-if="blk.type === 'list'"
        class="space-y-1 pl-4"
        :class="blk.ordered ? 'list-decimal' : 'list-disc'"
      >
        <li v-for="(item, i) in blk.items" :key="i" v-html="renderInlineMarkdown(item)" />
      </component>

      <p v-else class="whitespace-pre-wrap" v-html="renderInlineMarkdown(blk.text)" />
    </template>
  </div>
</template>
