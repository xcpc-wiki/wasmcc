<script setup lang="ts">
import { computed } from 'vue';
import { SplitterGroup, SplitterPanel, SplitterResizeHandle } from 'reka-ui';
import UTextarea from '@nuxt/ui/components/Textarea.vue';
import type { ExecutionState } from '../composables/useCompiler.ts';
import { messages, type Locale } from '../locale.ts';

const props = defineProps<{ execution: ExecutionState; locale: Locale }>();
const t = computed(() => messages[props.locale]);

const input = defineModel<string>('input', { required: true });
const inputSize = 40;
const streamText = 'px-3 py-2 font-mono text-base/5 md:text-[13px]/5';
</script>

<template>
  <section class="panel">
    <SplitterGroup id="io-grid" direction="vertical" class="min-h-0 flex-1">
      <SplitterPanel :default-size="inputSize" :min-size="20" :max-size="75" class="flex min-h-0 flex-col">
        <label for="stdin" class="panel-heading">
          <span>{{ t.input }} <span class="ml-1.5 font-mono text-muted">stdin</span></span>
        </label>
        <UTextarea id="stdin" v-model="input" variant="none" :autoresize="false" class="min-h-0 flex-1"
          :ui="{ base: `${streamText} h-full resize-none rounded-none [tab-size:4] focus-visible:outline-solid focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent` }"
          spellcheck="false" />
      </SplitterPanel>
      <SplitterResizeHandle class="splitter-handle" aria-orientation="horizontal" />
      <SplitterPanel :default-size="100 - inputSize" :min-size="25" class="flex min-h-0 flex-col">
        <div class="panel-heading">
          <div class="panel-heading-row">
            <span class="shrink-0">
              {{ t.output }} <span class="ml-1.5 font-mono text-muted">stdout</span>
            </span>
            <span id="run-meta" class="min-w-0 flex-1 truncate text-right font-mono text-muted"
              :title="execution.meta">{{ execution.meta }}</span>
          </div>
        </div>
        <p v-if="execution.error" class="m-0 px-3 py-1 text-xs text-error">{{ execution.error }}</p>
        <pre
          id="stdout"
          class="m-0 min-h-0 flex-1 overflow-auto whitespace-pre-wrap wrap-anywhere"
          :class="streamText"
          tabindex="0"
          aria-live="polite"
        >{{ execution.stdout }}</pre>
        <template v-if="execution.stderr">
          <div class="panel-heading"><span class="font-mono text-muted">stderr</span></div>
          <pre
            id="stderr"
            class="m-0 min-h-0 flex-1 overflow-auto whitespace-pre-wrap wrap-anywhere"
            :class="streamText"
            tabindex="0"
            aria-live="polite"
          >{{ execution.stderr }}</pre>
        </template>
      </SplitterPanel>
    </SplitterGroup>
  </section>
</template>
