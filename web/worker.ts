import type { Task, WorkerMessage } from './types.ts';
import { normalizeLocale, type CompilerFailure } from './locale.ts';
import { createCompiler, execute } from './runtime.ts';

const scope = self as unknown as { postMessage(message: WorkerMessage): void; onmessage: ((event: MessageEvent<Task>) => void) | null };

let compiler: Awaited<ReturnType<typeof createCompiler>>;
async function load() {
  const response = await fetch(new URL('/compiler.wasm', import.meta.url));
  if (!response.ok) throw new Error(`Compiler request failed with HTTP ${response.status}`);
  compiler = await createCompiler(await response.arrayBuffer());
  scope.postMessage({ type: 'ready' });
}
const ready = load();
void ready.catch(() => failure('compilerLoadFailed'));

function failure(reason: CompilerFailure, id?: number) {
  scope.postMessage({ type: 'failure', id, reason });
}

scope.onmessage = async ({ data }) => {
  const locale = normalizeLocale(data.locale);
  try {
    await ready;
    let bytes: Uint8Array<ArrayBuffer>;
    if (data.action === 'run') {
      bytes = data.bytes;
    } else {
      const started = performance.now();
      const compiled = compiler(data.source, data.language, locale);
      if (!compiled.ok) {
        scope.postMessage({ type: 'diagnostic', id: data.id, diagnostic: compiled.diagnostic });
        return;
      }
      bytes = compiled.bytes;
      if (!WebAssembly.validate(bytes)) return failure('invalidWasm', data.id);
      scope.postMessage({ type: 'compiled', id: data.id, bytes, duration: performance.now() - started });
      if (data.action === 'compile') return;
    }
    const execution = await execute(bytes, data.input, { locale });
    scope.postMessage({ type: 'result', id: data.id, ...execution });
  } catch {
    failure('compilerCrashed', data.id);
  }
};
