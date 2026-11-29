interface LanguageServerAPI {
  memory: WebAssembly.Memory;
  allocate(len: number): number;
  release(ptr: number, len: number): void;
  lsp_receive(ptr: number, len: number): number;
  output_ptr(): number;
  output_len(): number;
}

export interface LanguageServerResult {
  messages: string[];
  exitCode: number | null;
}

// The browser Worker and Node integration tests use the same ABI adapter.
export async function createLanguageServer(bytes: BufferSource): Promise<(message: string) => LanguageServerResult> {
  const { instance } = await WebAssembly.instantiate(bytes);
  const api = instance.exports as unknown as LanguageServerAPI;
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  return (message) => {
    const input = encoder.encode(message);
    const pointer = api.allocate(input.length);
    let status: number;
    let output: Uint8Array;
    try {
      new Uint8Array(api.memory.buffer, pointer, input.length).set(input);
      status = api.lsp_receive(pointer, input.length);
      // Copy before releasing the input or invoking the server again.
      output = new Uint8Array(api.memory.buffer, api.output_ptr(), api.output_len()).slice();
    } finally {
      api.release(pointer, input.length);
    }
    const messages: unknown = JSON.parse(decoder.decode(output));
    if (!Array.isArray(messages)) throw new Error('Language server returned an invalid message list');
    if (status !== 0 && status !== 1 && status !== 2) throw new Error('Language server returned an invalid exit status');
    return { messages: messages.map((value) => JSON.stringify(value)), exitCode: status === 0 ? null : status === 1 ? 0 : 1 };
  };
}
