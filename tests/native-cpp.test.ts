import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler } from '../web/runtime.ts';
const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));
// Deliberately independent of execute(): use only the generated module's ABI.
async function native(source: string, input: string) {
  const result = compile(source, 'cpp');
  assert.equal(result.ok, true, result.ok ? '' : result.diagnostic.message);
  const module = await WebAssembly.compile(result.bytes);
  const { exports } = await WebAssembly.instantiate(module);
  const { memory, stdio, initialize, allocate, main } = exports as {
    memory: WebAssembly.Memory; stdio: WebAssembly.Global; initialize: (stackBytes: number) => void;
    allocate: (length: bigint) => number; main: () => number;
  };
  initialize(64 * 1024);
  const stdin = new TextEncoder().encode(input);
  const pointer = allocate(BigInt(stdin.length));
  new Uint8Array(memory.buffer, pointer, stdin.length).set(stdin);
  const header = Number(stdio.value);
  const before = new DataView(memory.buffer, header);
  before.setInt32(0, pointer, true);
  before.setInt32(4, pointer + stdin.length, true);
  assert.equal(main(), 0);
  const after = new DataView(memory.buffer, header);
  const decoder = new TextDecoder();
  const read = (offset: number) => decoder.decode(
    new Uint8Array(memory.buffer, after.getInt32(offset, true), after.getInt32(offset + 4, true)),
  );
  return { stdout: read(8), stderr: read(20) };
}
// Both interfaces use the same input cursor: scanf stops at the raw trailer,
// which is copied back unchanged after the C++ template algorithm runs.
test('C++ templates and stdio run with bulk host buffers', async () => {
  assert.deepEqual(await native(`#include <cstdio>
    #include <vector>
    #include <algorithm>
    #include <iostream>
    #include <vector>
    #include <cstdio>
    int main(){
      double value;std::vector<unsigned long long> numbers(2);
      std::scanf("%lf %llu %llu",&value,&numbers[0],&numbers[1]);
      std::sort(numbers.begin(),numbers.end());
      std::cout<<numbers[0]<<' ';
      std::printf("%.0f %.2f %llu:",value,1.125,numbers[1]);
      char tail[3];int read=std::fread(tail,1,3,stdin);
      int written=std::fwrite(tail,1,read,stdout);
      std::printf(":%d:%d:%d",read,written,getchar_unlocked());
      std::cerr<<"read "<<read;
    }`, '2.5 18446744073709551615 7abc'),
  { stdout: '7 2 1.12 18446744073709551615:abc:3:3:-1', stderr: 'read 3' });
});
