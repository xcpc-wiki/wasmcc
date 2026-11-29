<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { createEditor, type CodeEditor } from '../editor.ts';
import type { Diagnostic, Language } from '../types.ts';
import type { Locale } from '../locale.ts';

const props = defineProps<{ source: string; language: Language; locale: Locale }>();
const emit = defineEmits<{
  'update:source': [source: string];
}>();
const parent = ref<HTMLElement>();
let editor: CodeEditor | undefined;
let replacing = false;
let disposed = false;

watch(() => props.source, (source) => {
  if (!editor || disposed || source === editor.source) return;
  replacing = true;
  try { editor.replace(source); } finally { replacing = false; }
});
watch(() => [props.language, props.locale] as const, ([language, locale]) => {
  if (!disposed) editor?.configure(language, locale);
});
function focusDiagnostic(diagnostic: Diagnostic) { editor?.focusDiagnostic(diagnostic); }
defineExpose({ focusDiagnostic });

function dispose() {
  if (disposed) return;
  disposed = true;
  editor?.destroy();
  window.removeEventListener('pagehide', pageHidden);
}
function pageHidden(event: PageTransitionEvent) { if (!event.persisted) dispose(); }
onMounted(() => {
  editor = createEditor({
    parent: parent.value!, source: props.source, language: props.language, locale: props.locale,
    onChange: (source) => { if (!replacing) emit('update:source', source); },
  });
  window.addEventListener('pagehide', pageHidden);
});
onBeforeUnmount(dispose);
</script>

<template>
  <section class="panel">
    <div ref="parent" id="editor" class="min-h-0 flex-1 overflow-hidden"></div>
  </section>
</template>
