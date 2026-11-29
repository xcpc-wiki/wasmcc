<script setup lang="ts">
import { computed } from 'vue';
import UButton from '@nuxt/ui/components/Button.vue';
import type { CompilationState } from '../composables/useCompiler.ts';
import type { Diagnostic } from '../types.ts';
import { messages, type Locale } from '../locale.ts';

const props = defineProps<{
  compilation: CompilationState;
  filename: string;
  locale: Locale;
  artifact?: Uint8Array<ArrayBuffer>;
}>();
const t = computed(() => messages[props.locale]);

const emit = defineEmits<{
  focus: [diagnostic: Diagnostic];
}>();

const diagnosticExcerpt = computed(() => {
  const diagnostic = props.compilation.diagnostic;
  if (!diagnostic?.line) return '';
  const line = props.compilation.source.split('\n')[diagnostic.line - 1] || '';
  return `${diagnostic.line} │ ${line}\n${' '.repeat(String(diagnostic.line).length)} │ ${' '.repeat(Math.min((diagnostic.column ?? 1) - 1, 200))}^`;
});

function download() {
  if (!props.artifact) return;
  const url = URL.createObjectURL(new Blob([props.artifact], { type: 'application/wasm' }));
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = 'main.wasm';
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
</script>

<template>
  <section class="panel">
    <div class="panel-heading">
      <div class="panel-heading-row flex-wrap gap-y-0">
        <h2 class="shrink-0">{{ t.diagnostics }}</h2>
        <span id="compile-meta" class="min-w-0 flex-1 truncate text-right font-mono text-muted"
          :title="compilation.meta">{{ compilation.meta }}</span>
        <UButton v-if="artifact" id="download" :label="t.download" variant="link" size="xs" class="ml-auto shrink-0" @click="download" />
      </div>
    </div>
    <div
      id="diagnostics"
      class="min-h-0 flex-1 overflow-auto px-3 py-[10px] font-mono text-xs leading-[1.8] max-[700px]:px-[10px] max-[700px]:py-[6px]"
      aria-live="polite"
    >
      <template v-if="compilation.diagnostic">
        <div class="flex items-baseline gap-[9px]">
          <span class="text-xs text-error">✕</span>
          <p class="m-0 break-words text-error">{{ compilation.diagnostic.message }}</p>
        </div>
        <UButton v-if="compilation.diagnostic.line" variant="link" size="xs" class="font-mono"
          :label="`${filename}:${compilation.diagnostic.line}:${compilation.diagnostic.column}`"
          @click="emit('focus', compilation.diagnostic)" />
        <pre
          v-if="compilation.diagnostic.line"
          class="mt-2 overflow-auto border-l-2 border-error/40 bg-error/5 px-2 py-1.5 font-mono text-[11px] leading-[1.7] text-ink"
        >{{ diagnosticExcerpt }}</pre>
      </template>
      <div v-else-if="compilation.compiled" class="font-mono text-xs text-success">✓ {{ t.compilePassed }}</div>
    </div>
  </section>
</template>
