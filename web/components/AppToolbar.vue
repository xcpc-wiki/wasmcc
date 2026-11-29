<script setup lang="ts">
import { computed } from 'vue';
import UButton from '@nuxt/ui/components/Button.vue';
import USelect from '@nuxt/ui/components/Select.vue';
import UTooltip from '@nuxt/ui/components/Tooltip.vue';
import { messages, type Locale } from '../locale.ts';
import type { Action, Language } from '../types.ts';

const props = defineProps<{ locale: Locale; canCompile: boolean; canRun: boolean; busy: boolean }>();
const language = defineModel<Language>('language', { required: true });
const t = computed(() => messages[props.locale]);
const emit = defineEmits<{
  toggleLocale: [];
  example: [];
  launch: [action: Action];
  stop: [];
}>();
const languages: { label: string; value: Language }[] = [{ label: 'C', value: 'c' }, { label: 'C++', value: 'cpp' }];
</script>

<template>
  <header class="flex min-h-11 flex-wrap items-center justify-end gap-x-2 gap-y-1 border-b border-border bg-chrome px-3 py-1.5 max-[359px]:gap-x-1 max-[359px]:px-2 min-[701px]:gap-x-3 min-[701px]:px-5">
    <a href="./" class="mr-auto text-[17px]/none font-bold tracking-tight text-ink no-underline">wasmcc</a>
    <div class="flex items-center gap-1">
      <USelect id="language" v-model="language" :items="languages" class="w-18" color="neutral"
        variant="ghost" size="sm" />
      <UTooltip :text="t.loadExample">
        <UButton id="load-example" icon="i-lucide-files" square size="sm" color="neutral" variant="ghost"
          @click="emit('example')" />
      </UTooltip>
      <UTooltip :text="t.switchLocale">
        <UButton id="locale-toggle" icon="i-lucide-languages" square size="sm" color="neutral" variant="ghost"
          @click="emit('toggleLocale')" />
      </UTooltip>
    </div>
    <div class="flex items-center gap-1">
      <UTooltip :text="t.compile">
        <UButton id="compile" icon="i-lucide-hammer" square size="sm" color="neutral" variant="ghost"
          :disabled="!canCompile" @click="emit('launch', 'compile')" />
      </UTooltip>
      <UTooltip :text="t.run">
        <UButton id="run" icon="i-lucide-play" square size="sm" color="neutral" variant="ghost"
          :disabled="!canRun" @click="emit('launch', 'run')" />
      </UTooltip>
      <UTooltip :text="busy ? t.stopRun : t.compileRun">
        <UButton :id="busy ? 'stop' : 'compile-run'" :icon="busy ? 'i-lucide-square' : 'i-lucide-fast-forward'"
          square size="sm" :disabled="!busy && !canCompile" :color="busy ? 'error' : 'primary'"
          @click="busy ? emit('stop') : emit('launch', 'compile-run')" />
      </UTooltip>
    </div>
  </header>
</template>
