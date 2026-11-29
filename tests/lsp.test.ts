import test from 'node:test';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { Worker } from 'node:worker_threads';

interface RpcMessage {
  id?: number;
  method?: string;
  params?: { uri: string; version?: number; diagnostics: { message: string }[] };
}

const request = (id: number, method: string, params: object | null = {}) => ({ jsonrpc: '2.0', id, method, params });
const notification = (method: string, params: object = {}) => ({ jsonrpc: '2.0', method, params });
const open = (uri: string, text: string, version = 1, languageId = 'cpp') => notification('textDocument/didOpen', { textDocument: { uri, text, version, languageId } });
const change = (uri: string, text: string, version: number) => notification('textDocument/didChange', { textDocument: { uri, version }, contentChanges: [{ text }] });

function diagnostics(message: RpcMessage, uri: string, version?: number) {
  assert.equal(message.method, 'textDocument/publishDiagnostics');
  assert.ok(message.params);
  assert.equal(message.params.uri, uri);
  if (version !== undefined) assert.equal(message.params.version, version);
  return message.params.diagnostics;
}

test('analysis Worker preserves queued requests through initialization, repair and clean exit', { timeout: 10000 }, async () => {
  const worker = new Worker(new URL('./worker-host.ts', import.meta.url), { workerData: 'lsp' });
  const received: RpcMessage[] = [];
  const waiting: ((message: RpcMessage) => void)[] = [];
  worker.on('message', (message: string) => {
    const value = JSON.parse(message) as RpcMessage;
    const resolve = waiting.shift();
    if (resolve) resolve(value); else received.push(value);
  });
  function next() {
    const message = received.shift();
    if (message) return Promise.resolve(message);
    const { promise, resolve } = Promise.withResolvers<RpcMessage>();
    waiting.push(resolve);
    return promise;
  }
  const send = (message: object) => worker.postMessage(JSON.stringify(message));
  try {
    const uri = 'file:///worker.cpp';
    send(request(1, 'initialize', { capabilities: {}, initializationOptions: { locale: 'zh-CN' } }));
    send(notification('initialized'));
    send(open(uri, 'int main(){missing=1;}'));
    assert.equal((await next()).id, 1);
    const [diagnostic] = diagnostics(await next(), uri, 1);
    assert.match(diagnostic.message, /missing/);
    send(change(uri, 'int main(){return 0;}', 2));
    assert.deepEqual(diagnostics(await next(), uri, 2), []);
    send(change(uri, 'int helper(){return 0;}', 3));
    const [entryPoint] = diagnostics(await next(), uri, 3);
    assert.match(entryPoint.message, /需要定义 int main/);
    send(notification('textDocument/didClose', { textDocument: { uri } }));
    assert.deepEqual(diagnostics(await next(), uri), []);
    send(request(2, 'shutdown', null));
    assert.deepEqual(await next(), { jsonrpc: '2.0', id: 2, result: null });
    const stopped = once(worker, 'exit');
    send(notification('exit'));
    assert.deepEqual(await stopped, [0]);
  } finally {
    await worker.terminate();
  }
});
