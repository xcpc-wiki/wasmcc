import { computed, onMounted, onUnmounted, ref, shallowRef, type Ref } from 'vue';
import type { Action, Diagnostic, Execution, Language, Task, WorkerMessage } from '../types.ts';
import { messages, runtimeErrorMessage, type CompilerFailure, type Locale } from '../locale.ts';

export interface CompilationState {
  diagnostic: Diagnostic | null;
  source: string;
  compiled: boolean;
  meta: string;
}
export interface ExecutionState {
  meta: string;
  stdout: string;
  stderr: string;
  error?: string;
}

type Build = { kind: 'failure'; reason: CompilerFailure } | ({ source: string; language: Language } & (
  | { kind: 'compiled'; duration: number; bytes: Uint8Array<ArrayBuffer> }
  | { kind: 'diagnostic'; diagnostic: Diagnostic }
));

export function useCompiler(currentDocument: () => { source: string; input: string; language: Language }, locale: Ref<Locale>) {
  const build = shallowRef<Build>();
  const buildStopped = ref(false);
  const result = shallowRef<Execution>();
  const runStopped = ref(false);
  const currentBuild = computed(() => {
    const value = build.value;
    if (!value || value.kind === 'failure') return value;
    const { source, language } = currentDocument();
    if (value.source === source && value.language === language) return value;
  });
  const compilation = computed<CompilationState>(() => {
    const t = messages[locale.value];
    const value = currentBuild.value;
    const compiled = value?.kind === 'compiled';
    const diagnostic = value?.kind === 'diagnostic' ? value.diagnostic
      : value?.kind === 'failure' ? { message: t[value.reason] } : null;
    return {
      diagnostic,
      source: value?.kind === 'diagnostic' ? value.source : '',
      compiled,
      meta: buildStopped.value ? t.manuallyStopped
        : compiled ? `${value.duration.toFixed(1)} ms · ${(value.bytes.length / 1024).toFixed(2)} KB` : '',
    };
  });
  const execution = computed<ExecutionState>(() => {
    const t = messages[locale.value];
    const value = result.value;
    const error = value?.issue ? runtimeErrorMessage(locale.value, value.issue) : undefined;
    return {
      stdout: value?.output ?? '',
      stderr: value?.stderr ?? '',
      error,
      meta: runStopped.value ? t.manuallyStopped
        : value ? `${value.duration.toFixed(1)} ms · ${value.ok ? t.exitCode(value.exitCode!) : t.runAborted}` : '',
    };
  });
  const ready = ref(false);
  const active = shallowRef<Task | null>(null);
  const busy = computed(() => active.value !== null);
  const artifact = computed(() => currentBuild.value?.kind === 'compiled' ? currentBuild.value.bytes : undefined);
  const canCompile = computed(() => ready.value && !busy.value);
  const canRun = computed(() => canCompile.value && !!artifact.value);
  let worker: Worker | undefined;
  let serial = 0;
  let disposed = false;

  function finish() { active.value = null; }
  function stop() {
    const task = active.value;
    if (!task) return;
    const { action } = task;
    ready.value = false; finish(); worker?.terminate();
    if (action !== 'run') buildStopped.value = true;
    if (action !== 'compile') runStopped.value = true;
    startWorker();
  }
  function startWorker() {
    worker = new Worker(new URL('../worker.ts', import.meta.url), { type: 'module' });
    const currentWorker = worker;
    worker.onmessage = ({ data: message }: MessageEvent<WorkerMessage>) => {
      if (disposed || worker !== currentWorker) return;
      if (message.type === 'ready') {
        ready.value = true;
        return;
      }
      const task = active.value;
      if (message.id !== undefined && message.id !== task?.id) return;
      if (message.type === 'failure') {
        build.value = { kind: 'failure', reason: message.reason };
        finish(); return;
      }
      if (message.type === 'result') {
        result.value = message;
        finish();
        return;
      }
      if (!task || task.action === 'run') return;
      if (message.type === 'diagnostic') {
        const { source, language } = task;
        build.value = { kind: 'diagnostic', diagnostic: message.diagnostic, source, language };
        finish();
        return;
      }
      if (message.type === 'compiled') {
        const { action, source, language } = task;
        build.value = { kind: 'compiled', duration: message.duration, bytes: message.bytes, source, language };
        if (action === 'compile') finish();
        return;
      }
    };
    worker.onerror = (event) => {
      if (disposed || worker !== currentWorker) return;
      event.preventDefault(); ready.value = false;
      build.value = { kind: 'failure', reason: 'compilerCrashed' };
      finish();
    };
  }
  function launch(action: Action) {
    if (disposed || !ready.value || active.value) return;
    const { source, input, language } = currentDocument();
    const request = { id: ++serial, input, locale: locale.value };
    if (action === 'run') {
      const bytes = artifact.value;
      if (!bytes) return;
      active.value = { ...request, action, bytes };
    } else {
      active.value = { ...request, action, source, language };
      build.value = undefined;
      buildStopped.value = false;
    }
    if (action !== 'compile') { result.value = undefined; runStopped.value = false; }
    worker!.postMessage(active.value);
  }
  function dispose() {
    if (disposed) return;
    disposed = true;
    worker?.terminate();
    window.removeEventListener('pagehide', pageHidden);
  }
  function pageHidden(event: PageTransitionEvent) { if (!event.persisted) dispose(); }
  onMounted(() => {
    startWorker();
    window.addEventListener('pagehide', pageHidden);
  });
  onUnmounted(dispose);

  return { compilation, execution, busy, artifact, canCompile, canRun, launch, stop };
}
