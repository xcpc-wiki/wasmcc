import test from 'node:test';
import assert from 'node:assert/strict';
import { Worker } from 'node:worker_threads';
import type { WorkerMessage } from '../web/types.ts';

test('actual Worker can compile, run an existing artifact, or compile and run', { timeout: 10000 }, async () => {
  const worker = new Worker(new URL('./worker-host.ts', import.meta.url));
  const queue: WorkerMessage[] = [];
  let waiter: ((message: WorkerMessage) => void) | null = null;
  worker.on('message', (message: WorkerMessage) => {
    if (waiter) { const resolve = waiter; waiter = null; resolve(message); } else queue.push(message);
  });
  function next() {
    const message = queue.shift();
    if (message) return Promise.resolve(message);
    const { promise, resolve } = Promise.withResolvers<WorkerMessage>();
    waiter = resolve;
    return promise;
  }
  try {
    assert.equal((await next()).type, 'ready');
    const inputProgram = '#include <stdio.h>\nint main(){int n;if(scanf("%d",&n)!=1)return 1;printf("%d",n*2);fwrite("notice",1,6,stderr);}';
    worker.postMessage({ id: 1, action: 'compile', source: inputProgram, language: 'c' });
    const compiled = await next();
    assert.equal(compiled.type, 'compiled');
    assert.equal(compiled.id, 1);

    worker.postMessage({ id: 3, action: 'run', bytes: compiled.bytes, input: '21' });
    const standalone = await next();
    assert.equal(standalone.type, 'result');
    assert.equal(standalone.id, 3);
    assert.equal(standalone.ok, true, standalone.error ?? '');
    assert.equal(standalone.output, '42');
    assert.equal(standalone.stderr, 'notice');

    worker.postMessage({ id: 2, action: 'compile-run', source: inputProgram, language: 'c', input: '15' });
    const rebuilt = await next();
    assert.equal(rebuilt.type, 'compiled'); assert.equal(rebuilt.id, 2);
    const run = await next();
    assert.equal(run.type, 'result'); assert.equal(run.id, 2); assert.equal(run.ok, true, run.error ?? ''); assert.equal(run.output, '30');
    assert.equal(run.stderr, 'notice');

    const source = 'template<class T> T twice(T x){return x+x;}\n#include <stdio.h>\nint main(){printf("%d",twice(21));}';
    worker.postMessage({ id: 7, action: 'compile-run', source, language: 'c' });
    const diagnostic = await next();
    assert.equal(diagnostic.type, 'diagnostic'); assert.equal(diagnostic.id, 7);
    worker.postMessage({ id: 8, action: 'compile-run', source, language: 'cpp' });
    const cppCompiled = await next();
    assert.equal(cppCompiled.type, 'compiled'); assert.equal(cppCompiled.id, 8);
    const cpp = await next();
    assert.equal(cpp.type, 'result'); assert.equal(cpp.id, 8); assert.equal(cpp.ok, true, cpp.error ?? ''); assert.equal(cpp.output, '42');
  } finally { await worker.terminate(); }
});
