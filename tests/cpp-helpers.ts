import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';
export const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));
export const header = '#include<bits/stdc++.h>\nusing namespace std;\n';
export async function run(body: string, input = '', options?: Parameters<typeof execute>[2]) {
  const result = compile(header + body, 'cpp');
  assert.equal(result.ok, true, result.ok ? '' : JSON.stringify(result.diagnostic));
  return execute(result.bytes, input, options);
}
export async function output(body: string, expected: string, input = '') {
  const r = await run(body, input);
  assert.equal(r.ok, true, r.error ?? '');
  assert.equal(r.output, expected);
  assert.equal(r.exitCode, 0);
}
export function rejects(body: string, pattern: RegExp) {
  const r = compile(header + body, 'cpp', 'zh-CN');assert.equal(r.ok, false);assert.match(r.diagnostic.message, pattern);
}
