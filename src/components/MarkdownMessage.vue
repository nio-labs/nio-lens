<script setup lang="ts">
import { computed, ref } from "vue";
import { CheckIcon, DocumentDuplicateIcon } from "@heroicons/vue/24/outline";

const props = defineProps<{
  content: string;
}>();

type Block =
  | { type: "code"; lang: string; body: string }
  | { type: "heading"; level: 1 | 2 | 3; text: string }
  | { type: "list"; ordered: boolean; items: string[] }
  | { type: "quote"; text: string }
  | { type: "paragraph"; text: string };

const copiedIdx = ref<number | null>(null);

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function renderInline(raw: string): string {
  let out = escapeHtml(raw);
  out = out.replace(
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
    '<a href="$2" target="_blank" rel="noopener noreferrer" class="text-primary underline underline-offset-2 hover:opacity-80">$1</a>'
  );
  out = out.replace(
    /`([^`]+)`/g,
    '<code class="rounded bg-secondary px-1 py-0.5 font-mono text-[11px] text-foreground">$1</code>'
  );
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong class="font-semibold text-foreground">$1</strong>');
  out = out.replace(/\*([^*]+)\*/g, "<em>$1</em>");
  out = out.replace(/~~([^~]+)~~/g, '<del class="opacity-70">$1</del>');
  return out;
}

function parseProse(text: string): Block[] {
  const out: Block[] = [];
  const lines = text.split("\n");
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i++;
      continue;
    }

    const headingMatch = trimmed.match(/^(#{1,3})\s+(.+)$/);
    if (headingMatch) {
      const level = headingMatch[1].length as 1 | 2 | 3;
      out.push({ type: "heading", level, text: headingMatch[2] });
      i++;
      continue;
    }

    if (trimmed.startsWith("> ")) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith("> ")) {
        quoteLines.push(lines[i].trim().slice(2));
        i++;
      }
      out.push({ type: "quote", text: quoteLines.join("\n") });
      continue;
    }

    if (/^[-*]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^[-*]\s+/, ""));
        i++;
      }
      out.push({ type: "list", ordered: false, items });
      continue;
    }

    if (/^\d+\.\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^\d+\.\s+/, ""));
        i++;
      }
      out.push({ type: "list", ordered: true, items });
      continue;
    }

    const paraLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^(#{1,3})\s+/.test(lines[i].trim()) &&
      !lines[i].trim().startsWith("> ") &&
      !/^[-*]\s+/.test(lines[i].trim()) &&
      !/^\d+\.\s+/.test(lines[i].trim())
    ) {
      paraLines.push(lines[i]);
      i++;
    }
    if (paraLines.length > 0) {
      out.push({ type: "paragraph", text: paraLines.join("\n") });
    }
  }

  return out;
}

const blocks = computed<Block[]>(() => {
  const result: Block[] = [];
  const fenceRegex = /```([a-zA-Z0-9_-]*)\r?\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = fenceRegex.exec(props.content)) !== null) {
    if (match.index > lastIndex) {
      result.push(...parseProse(props.content.slice(lastIndex, match.index)));
    }
    result.push({
      type: "code",
      lang: match[1] || "code",
      body: match[2].replace(/\n$/, ""),
    });
    lastIndex = fenceRegex.lastIndex;
  }

  if (lastIndex < props.content.length) {
    result.push(...parseProse(props.content.slice(lastIndex)));
  }

  if (result.length === 0 && props.content.trim()) {
    result.push({ type: "paragraph", text: props.content });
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

      <h3
        v-else-if="blk.type === 'heading'"
        class="font-semibold text-foreground"
        :class="blk.level === 1 ? 'text-sm' : blk.level === 2 ? 'text-[13px]' : 'text-xs'"
        v-html="renderInline(blk.text)"
      />

      <blockquote
        v-else-if="blk.type === 'quote'"
        class="border-l-2 border-primary/60 pl-2.5 text-muted-foreground whitespace-pre-wrap"
        v-html="renderInline(blk.text)"
      />

      <component
        :is="blk.ordered ? 'ol' : 'ul'"
        v-else-if="blk.type === 'list'"
        class="space-y-1 pl-4"
        :class="blk.ordered ? 'list-decimal' : 'list-disc'"
      >
        <li v-for="(item, i) in blk.items" :key="i" v-html="renderInline(item)" />
      </component>

      <p v-else class="whitespace-pre-wrap" v-html="renderInline(blk.text)" />
    </template>
  </div>
</template>
