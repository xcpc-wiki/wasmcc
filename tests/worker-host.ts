// Browser Worker shim: test the actual worker module, not a copied pipeline.
import { parentPort, workerData } from 'node:worker_threads';
import { readFile } from 'node:fs/promises';
const port = parentPort;
if (!port) throw new Error('Expected a worker parent port');
const scope: {
  postMessage: (message: unknown) => void;
  close: () => void;
  onmessage: ((event: { data: unknown }) => void) | null;
} = {
  postMessage: (message) => port.postMessage(message),
  close: () => port.close(),
  onmessage: null,
};
Object.defineProperties(globalThis, {
  self: { value: scope },
  fetch: {
    value: async (url: URL) => ({
      ok: true,
      arrayBuffer: () => readFile(new URL(`../web/public${url.pathname}`, import.meta.url)),
    }),
  },
});
await import(workerData === 'lsp' ? '../web/lsp-worker.ts' : '../web/worker.ts');
port.on('message', (data: unknown) => {
  if (!scope.onmessage) throw new Error('Worker did not install a message handler');
  scope.onmessage({ data });
});
