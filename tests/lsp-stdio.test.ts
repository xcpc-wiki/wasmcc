import test, { before } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';

const compiler = fileURLToPath(new URL('../compiler/', import.meta.url));
let executable: string;

before(() => {
  const output = execFileSync('cargo', [
    'build', '--features', 'lsp', '--bin', 'wasm-cc-lsp', '--message-format=json',
  ], { cwd: compiler, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  for (const line of output.trim().split('\n')) {
    const event = JSON.parse(line);
    if (event.reason === 'compiler-artifact' && event.target.name === 'wasm-cc-lsp' && event.executable) {
      executable = event.executable;
      break;
    }
  }
  assert.ok(executable, 'Cargo did not report the language-server executable');
});

function frame(body: Buffer | { method: string; id?: number | string; params?: object }) {
  const bytes = Buffer.isBuffer(body) ? body : Buffer.from(JSON.stringify({ jsonrpc: '2.0', ...body }));
  return Buffer.concat([
    Buffer.from(`Content-Length: ${bytes.length}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n`),
    bytes,
  ]);
}

interface Reply {
  id?: unknown;
  method?: string;
  params?: { uri: string; version: number; diagnostics: { range: { end: { character: number } } }[] };
  error?: { code: number };
}

function decodeFrames(bytes: Buffer) {
  const messages: Reply[] = [];
  while (bytes.length) {
    const end = bytes.indexOf('\r\n\r\n');
    assert.notEqual(end, -1, 'missing frame header terminator');
    const match = /^Content-Length: (\d+)\r?$/mi.exec(bytes.toString('utf8', 0, end));
    assert.ok(match, 'missing Content-Length');
    const start = end + 4;
    const next = start + Number(match[1]);
    assert.ok(next <= bytes.length, 'truncated frame body');
    messages.push(JSON.parse(bytes.toString('utf8', start, next)));
    bytes = bytes.subarray(next);
  }
  return messages;
}

async function runNative(input: Parameters<typeof frame>[0][], signal: AbortSignal) {
  const child = spawn(executable, { stdio: ['pipe', 'pipe', 'pipe'], signal });
  const stdout: Buffer[] = [], stderr: Buffer[] = [];
  child.stdout.on('data', (chunk: Buffer) => stdout.push(chunk));
  child.stderr.on('data', (chunk: Buffer) => stderr.push(chunk));
  const closed = once(child, 'close');
  const writeFailed = once(child.stdin, 'error').then(([error]) => { throw error; });
  // Fragment both headers and bodies, including multibyte characters.
  for (const message of input) {
    const bytes = frame(message);
    for (let i = 0; i < bytes.length; i += 3) child.stdin.write(bytes.subarray(i, i + 3));
  }
  child.stdin.end();
  const [code, signalName] = await Promise.race([closed, writeFailed]);
  assert.equal(signalName, null);
  assert.equal(Buffer.concat(stderr).length, 0, Buffer.concat(stderr).toString());
  return { code, messages: decodeFrames(Buffer.concat(stdout)) };
}

const initialize = { id: '初始化😀', method: 'initialize', params: {} };
const initialized = { method: 'initialized', params: {} };
const shutdown = { id: 2, method: 'shutdown' };
const exit = { method: 'exit' };
const shutdownReply = { jsonrpc: '2.0', id: 2, result: null };

test('native process frames Unicode diagnostics and exits cleanly', { timeout: 10000 }, async ({ signal }) => {
  const { code, messages } = await runNative([
    initialize, initialized,
    { method: 'textDocument/didOpen', params: { textDocument: {
      uri: 'file:///中文.c', languageId: 'c', version: 3, text: '😀',
    } } },
    shutdown, exit,
  ], signal);
  assert.equal(code, 0);
  assert.equal(messages.length, 3);
  const [handshake, diagnostic, stopped] = messages;
  assert.equal(handshake.id, initialize.id);
  assert.equal(diagnostic.method, 'textDocument/publishDiagnostics');
  assert.ok(diagnostic.params);
  assert.equal(diagnostic.params.uri, 'file:///中文.c');
  assert.equal(diagnostic.params.version, 3);
  assert.equal(diagnostic.params.diagnostics[0].range.end.character, 2);
  assert.deepEqual(stopped, shutdownReply);
});

test('native process exit without shutdown fails', { timeout: 10000 }, async ({ signal }) => {
  assert.deepEqual(await runNative([exit], signal), { code: 1, messages: [] });
});

test('native process reports invalid UTF-8 as a JSON-RPC parse error', { timeout: 10000 }, async ({ signal }) => {
  const { code, messages } = await runNative([initialize, initialized, Buffer.from([0xff]), shutdown, exit], signal);
  assert.equal(code, 0);
  assert.equal(messages.length, 3);
  assert.equal(messages[1].id, null);
  assert.equal(messages[1].error?.code, -32700);
});
