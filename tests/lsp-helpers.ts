import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createLanguageServer } from '../web/lsp-runtime.ts';
import type { LSPClient } from '@codemirror/lsp-client';
import type { LanguageServerResult } from '../web/lsp-runtime.ts';

type RpcId = string | number | null;
export type Position = { line: number; character: number };
type TextRange = { start: Position; end: Position };
type DocumentLocation = { uri: string; range: TextRange };
type Diagnostic = { range: TextRange; severity: number };
type Hover = { contents: { kind: 'plaintext' | 'markdown'; value: string }; range: TextRange };
type CompletionItem = {
  label: string;
  kind: number;
  detail?: string;
  textEdit: { range: TextRange; newText: string };
};
type Signature = { label: string; activeParameter?: number; parameters: { label: string | [number, number] }[] };
type QueryResults = {
  'textDocument/completion': { isIncomplete: boolean; items: CompletionItem[] };
  'textDocument/definition': DocumentLocation;
  'textDocument/documentHighlight': { range: TextRange; kind: number }[];
  'textDocument/hover': Hover;
  'textDocument/references': DocumentLocation[];
  'textDocument/semanticTokens/full': { data: number[] };
  'textDocument/signatureHelp': { activeParameter: number; activeSignature: number; signatures: Signature[] };
};

export type InitializeResult = { capabilities: NonNullable<LSPClient['serverCapabilities']> };
export type RpcMessage<Result = unknown> = {
  jsonrpc: '2.0';
  id?: RpcId;
  method?: string;
  result?: Result;
  error?: { code: number; message: string };
  params?: { uri: string; version: number; diagnostics: Diagnostic[] };
};
type SessionReply<Result = unknown> = {
  messages: RpcMessage<Result>[];
  exitCode: LanguageServerResult['exitCode'];
};
export type Session = <Result = unknown>(message: unknown) => SessionReply<Result>;

const bytes = await readFile(new URL('../web/public/language-server.wasm', import.meta.url));

export async function createSession(): Promise<Session> {
  const receive = await createLanguageServer(bytes);
  return <Result = unknown>(message: unknown): SessionReply<Result> => {
    const { messages, exitCode } = receive(typeof message === 'string' ? message : JSON.stringify(message));
    return { messages: messages.map((text) => JSON.parse(text) as RpcMessage<Result>), exitCode };
  };
}

export function request<Result = unknown>(session: Session, id: RpcId, method: string, params: unknown = {}) {
  return session<Result>({ jsonrpc: '2.0', id, method, params });
}

export function notify(session: Session, method: string, params: unknown = {}) {
  return session({ jsonrpc: '2.0', method, params });
}

export async function ready(params: unknown = {}) {
  const session = await createSession();
  assert.ok(Object.hasOwn(request(session, 1, 'initialize', params).messages[0], 'result'));
  assert.deepEqual(notify(session, 'initialized').messages, []);
  return session;
}

export function query<Method extends keyof QueryResults>(session: Session, method: Method, params: unknown) {
  const { messages, exitCode } = request(session, 'query', method, params);
  assert.equal(exitCode, null, method);
  assert.equal(messages.length, 1, method);
  const [message] = messages;
  assert.equal(message.jsonrpc, '2.0');
  assert.equal(message.id, 'query');
  assert.ok(Object.hasOwn(message, 'result'), `${method}: ${JSON.stringify(message)}`);
  return message.result as QueryResults[Method] | null;
}

export function open(session: Session, uri: string, languageId: string, version: number, text: string) {
  return notify(session, 'textDocument/didOpen', { textDocument: { uri, languageId, version, text } });
}

export function change(session: Session, uri: string, version: number, text: string) {
  return notify(session, 'textDocument/didChange', { textDocument: { uri, version }, contentChanges: [{ text }] });
}

export function diagnostics({ messages }: SessionReply): Diagnostic[] {
  assert.equal(messages.length, 1);
  assert.equal(messages[0].method, 'textDocument/publishDiagnostics');
  const { params } = messages[0];
  assert.ok(params);
  assert.ok(Array.isArray(params.diagnostics));
  return params.diagnostics;
}

export function textPosition(source: string, index: number): Position {
  const lines = source.slice(0, index).split('\n');
  const line = lines.length - 1;
  return { line, character: lines[line].length };
}

export function textRange(source: string, index: number, length: number): TextRange {
  return { start: textPosition(source, index), end: textPosition(source, index + length) };
}

export function queryAt<Method extends keyof QueryResults>(session: Session, method: Method, uri: string, source: string, index: number) {
  return query(session, method, { textDocument: { uri }, position: textPosition(source, index) });
}

export function definitionAt(session: Session, uri: string, source: string, index: number) {
  return queryAt(session, 'textDocument/definition', uri, source, index);
}

export function expectedDefinition(uri: string, source: string, index: number, length: number): DocumentLocation {
  return { uri, range: textRange(source, index, length) };
}

export function hoverAt(session: Session, uri: string, source: string, index: number) {
  return queryAt(session, 'textDocument/hover', uri, source, index);
}

export function declarationText(hover: Hover | null) {
  assert.ok(hover);
  assert.equal(hover.contents.kind, 'plaintext');
  return hover.contents.value.replace(/\s/g, '');
}
