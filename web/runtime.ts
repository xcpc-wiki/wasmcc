import type { CompileResult, Execution, Language } from './types.ts';
import { messages, defaultLocale, runtimeErrorMessage, type Locale, type RuntimeIssue } from './locale.ts';
interface CompilerAPI {
  memory: WebAssembly.Memory;
  allocate(len: number): number;
  release(ptr: number, len: number): void;
  compile_localized(ptr: number, len: number, language: number, locale: number): number;
  output_ptr(): number;
  output_len(): number;
}

// Both the browser Worker and the integration tests use this exact runtime.
const encoder = new TextEncoder();
const decoder = new TextDecoder();

export async function createCompiler(bytes: BufferSource) {
  const { instance } = await WebAssembly.instantiate(bytes);
  const api = instance.exports as unknown as CompilerAPI;
  return (source: string, language: Language, locale: Locale = defaultLocale): CompileResult => {
    const t = messages[locale];
    if (language !== 'c' && language !== 'cpp') return { ok: false, diagnostic: { line: 1, column: 1, message: t.unknownLanguage } };
    const input = encoder.encode(source);
    const pointer = api.allocate(input.length);
    try {
      new Uint8Array(api.memory.buffer, pointer, input.length).set(input);
      const status = api.compile_localized(pointer, input.length, language === 'c' ? 0 : 1, locale === 'zh-CN' ? 1 : 0);
      // Always copy: the compiler reuses this buffer on its next invocation.
      const bytes = new Uint8Array(api.memory.buffer, api.output_ptr(), api.output_len()).slice();
      return status === 0 ? { ok: true, bytes } : { ok: false, diagnostic: JSON.parse(decoder.decode(bytes)) };
    } finally {
      api.release(pointer, input.length);
    }
  };
}

interface ProgramAPI {
  memory: WebAssembly.Memory;
  stdio: WebAssembly.Global;
  initialize(stackBytes: number): void;
  allocate(length: bigint): number;
  main(): number;
}

interface ExecutionOptions { locale?: Locale; stackBytes?: number }

export async function execute(
  bytes: BufferSource, stdin = '', { locale = defaultLocale, stackBytes = 8 * 1024 * 1024 }: ExecutionOptions = {},
): Promise<Execution> {
  const started = performance.now();
  let program: ProgramAPI | undefined;
  let stdio = 0;
  let exitCode: number | undefined;
  let issue: RuntimeIssue | undefined;
  try {
    const { instance } = await WebAssembly.instantiate(bytes);
    const api = instance.exports as unknown as ProgramAPI;
    api.initialize(stackBytes);
    const input = encoder.encode(stdin);
    const pointer = input.length ? api.allocate(BigInt(input.length)) : 0;
    const buffer = api.memory.buffer;
    if (input.length) new Uint8Array(buffer, pointer, input.length).set(input);
    stdio = Number(api.stdio.value);
    const fields = new DataView(buffer, stdio);
    fields.setInt32(0, pointer, true);
    fields.setInt32(4, pointer + input.length, true);
    program = api;
    exitCode = api.main();
  } catch (e) {
    issue = { type: e instanceof WebAssembly.RuntimeError ? 'wasmTrap' : 'executionFailed' };
  }
  let output = '';
  let stderr = '';
  if (program) {
    // Program allocations may have grown linear memory during main.
    const buffer = program.memory.buffer;
    const fields = new DataView(buffer, stdio);
    const readStream = (offset: number) => {
      const length = fields.getInt32(offset + 4, true);
      return length ? decoder.decode(new Uint8Array(buffer, fields.getInt32(offset, true), length)) : '';
    };
    output = readStream(8);
    stderr = readStream(20);
  }
  return {
    ok: !issue, output, stderr, exitCode,
    error: issue && runtimeErrorMessage(locale, issue), ...(issue && { issue }),
    duration: performance.now() - started,
  };
}
