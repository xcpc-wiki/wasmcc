<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import UApp from '@nuxt/ui/components/App.vue';
import { en, zh_cn } from '@nuxt/ui/locale';
import { SplitterGroup, SplitterPanel, SplitterResizeHandle } from 'reka-ui';
import AppToolbar from './components/AppToolbar.vue';
import EditorPanel from './components/EditorPanel.vue';
import DiagnosticsPanel from './components/DiagnosticsPanel.vue';
import IoPanel from './components/IoPanel.vue';
import { useCompiler } from './composables/useCompiler.ts';
import { examples } from './examples.ts';
import { defaultLocale, messages } from './locale.ts';
import type { Language } from './types.ts';
const viewport = window.matchMedia('(max-width: 700px)');
const mobile = ref(viewport.matches);
const updateViewport = () => { mobile.value = viewport.matches; };
const columnSize = computed(() => mobile.value ? 40 : 62);
const diagnosticSize = 25;
const editorPane = useTemplateRef('editorPane');
watch(mobile, () => editorPane.value?.resize(columnSize.value), { flush: 'post' });

const locale = ref(defaultLocale);
const language = ref<Language>('c');
const source = ref(examples.c.source);
const input = ref(examples.c.input);
const filename = computed(() => language.value === 'c' ? 'main.c' : 'main.cpp');
watch(locale, value => {
  document.documentElement.lang = value;
  document.querySelector('meta[name="description"]')?.setAttribute('content', messages[value].description);
}, { immediate: true });
const editorPanel = useTemplateRef('editorPanel');
const { compilation, execution, busy, artifact, canCompile, canRun, launch, stop } = useCompiler(
  () => ({ source: source.value, input: input.value, language: language.value }), locale,
);

function loadExample() {
  const example = examples[language.value];
  source.value = example.source;
  input.value = example.input;
}
function changeLocale() {
  locale.value = locale.value === 'en' ? 'zh-CN' : 'en';
}
onMounted(() => viewport.addEventListener('change', updateViewport));
onUnmounted(() => viewport.removeEventListener('change', updateViewport));
</script>

<template>
  <UApp :toaster="null" :locale="locale === 'en' ? en : zh_cn">
  <AppToolbar
    v-model:language="language" :locale="locale" :can-compile="canCompile" :can-run="canRun" :busy="busy"
    @toggle-locale="changeLocale" @example="loadExample" @launch="launch" @stop="stop"
  />
  <main class="min-h-0 overflow-hidden">
    <SplitterGroup id="workspace" class="h-full"
      :direction="mobile ? 'vertical' : 'horizontal'">
      <SplitterPanel ref="editorPane" :default-size="columnSize" :min-size="25" :max-size="75">
        <EditorPanel ref="editorPanel" v-model:source="source" :language="language" :locale="locale" />
      </SplitterPanel>
      <SplitterResizeHandle class="splitter-handle"
        :aria-orientation="mobile ? 'horizontal' : 'vertical'" />
      <SplitterPanel :default-size="100 - columnSize" :min-size="25">
        <SplitterGroup id="right-column" direction="vertical">
          <SplitterPanel :default-size="diagnosticSize" :min-size="15" :max-size="65">
            <DiagnosticsPanel :compilation="compilation" :filename="filename" :artifact="artifact" :locale="locale"
              @focus="editorPanel?.focusDiagnostic($event)" />
          </SplitterPanel>
          <SplitterResizeHandle class="splitter-handle" aria-orientation="horizontal" />
          <SplitterPanel :default-size="100 - diagnosticSize" :min-size="35">
            <IoPanel v-model:input="input" :execution="execution" :locale="locale" />
          </SplitterPanel>
        </SplitterGroup>
      </SplitterPanel>
    </SplitterGroup>
  </main>
  </UApp>
</template>
