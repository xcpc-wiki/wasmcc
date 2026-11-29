import { createLanguageServer } from './lsp-runtime.ts';

const scope = self as unknown as {
  postMessage(message: string): void;
  onmessage: ((event: MessageEvent<string>) => void) | null;
  close(): void;
};
let failed = false;
let exited = false;

function fail(error: unknown) {
  if (failed || exited) return;
  failed = true;
  // Surface loading/ABI failures through the Worker's standard error event,
  // not through a second, editor-specific diagnostics protocol.
  setTimeout(() => { throw error instanceof Error ? error : new Error(String(error)); }, 0);
}

async function load() {
  const response = await fetch(new URL('/language-server.wasm', import.meta.url));
  if (!response.ok) throw new Error(`Language server request failed with HTTP ${response.status}`);
  return createLanguageServer(await response.arrayBuffer());
}

const ready = load();
let queue: Promise<unknown> = ready;
void ready.catch(fail);
scope.onmessage = ({ data }) => {
  // Chain onto initialization and every previous receive to preserve ordering,
  // including messages delivered while fetch/instantiation is still pending.
  queue = queue.then(async () => {
    if (failed || exited) return;
    if (typeof data !== 'string') throw new Error('Language server expects JSON strings');
    const receive = await ready;
    const result = receive(data);
    for (const message of result.messages) scope.postMessage(message);
    if (result.exitCode === 1) throw new Error('Language server exited with an error');
    if (result.exitCode === 0) { exited = true; scope.close(); }
  }).catch(fail);
};
