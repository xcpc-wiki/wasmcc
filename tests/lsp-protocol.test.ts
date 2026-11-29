import test from 'node:test';
import assert from 'node:assert/strict';
import type { InitializeResult } from './lsp-helpers.ts';
import {
  change, createSession, definitionAt, diagnostics, expectedDefinition, hoverAt, notify, open, ready, request,
} from './lsp-helpers.ts';

test('handshake and shutdown enforce lifecycle and advertise capabilities', async () => {
  const session = await createSession();
  const uri = 'file:///a.c';
  assert.equal(request(session, 0, 'shutdown', null).messages[0].error?.code, -32002);
  assert.deepEqual(open(session, uri, 'c', 1, '@').messages, []);

  const { messages: [reply] } = request<InitializeResult>(session, '初始化', 'initialize', {
    capabilities: {},
  });
  assert.equal(reply.id, '初始化');
  assert.ok(reply.result);
  const { capabilities } = reply.result;
  for (const provider of ['definitionProvider', 'hoverProvider', 'documentHighlightProvider', 'referencesProvider'] as const) {
    assert.equal(capabilities[provider], true);
  }
  assert.ok(capabilities.completionProvider);
  assert.ok(capabilities.signatureHelpProvider);
  assert.deepEqual(open(session, uri, 'c', 1, '@').messages, []);
  notify(session, 'initialized');
  assert.equal(diagnostics(open(session, uri, 'c', 1, '@')).length, 1);
  assert.equal(request(session, 2, 'initialize').messages[0].error?.code, -32600);

  assert.deepEqual(request(session, 4, 'shutdown', null).messages, [{ jsonrpc: '2.0', id: 4, result: null }]);
  assert.equal(request(session, 5, 'unknown', null).messages[0].error?.code, -32600);
  assert.deepEqual(open(session, uri, 'c', 1, '@').messages, []);
  assert.deepEqual(notify(session, 'exit', null), { messages: [], exitCode: 0 });
  assert.deepEqual(session('anything'), { messages: [], exitCode: 0 });
});

test('standard JSON-RPC errors and unknown notifications', async () => {
  const session = await ready();
  const [malformed] = session('{').messages;
  assert.equal(malformed.id, null);
  assert.equal(malformed.error?.code, -32700);
  for (const invalid of [
    [], { method: 'test' }, { jsonrpc: '2.0', method: 5 }, { jsonrpc: '2.0', method: 'test', id: {} },
  ]) {
    assert.equal(session(invalid).messages[0].error?.code, -32600);
  }
  const [unknown] = request(session, 'unknown', 'unknown/request').messages;
  assert.equal(unknown.id, 'unknown');
  assert.equal(unknown.error?.code, -32601);
  assert.deepEqual(notify(session, 'unknown').messages, []);
  assert.deepEqual(notify(session, 'textDocument/didOpen').messages, []);
  assert.equal(request(session, 3, 'shutdown').messages[0].error?.code, -32602);
});

test('document notifications publish versions and keep open documents independent', async () => {
  const session = await ready();
  const uri = 'file:///a.c';
  const other = 'file:///b.c';
  const valid = 'int f(){return 0;}int main(){return f();}';
  const initial = open(session, uri, 'c', 10, '@');
  const errors = diagnostics(initial);
  assert.equal(errors.length, 1);
  assert.equal(initial.messages[0].params?.uri, uri);
  assert.equal(initial.messages[0].params?.version, 10);
  assert.equal(errors[0].severity, 1);
  assert.deepEqual(errors[0].range, { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } });
  assert.equal(diagnostics(open(session, other, 'c', 1, '@')).length, 1);
  for (const version of [9, 10]) assert.deepEqual(change(session, uri, version, valid).messages, []);
  for (const [language, version] of [['c', 10], ['cpp', 11]] as const) {
    assert.deepEqual(open(session, uri, language, version, valid).messages, []);
  }
  assert.equal(definitionAt(session, uri, valid, valid.lastIndexOf('f()')), null);
  const repair = change(session, other, 2, valid);
  assert.deepEqual(diagnostics(repair), []);
  assert.equal(repair.messages[0].params?.version, 2);
  const close = notify(session, 'textDocument/didClose', { textDocument: { uri } });
  assert.deepEqual(diagnostics(close), []);
  assert.equal(close.messages[0].params?.version, 10);
  assert.deepEqual(change(session, uri, 11, '@').messages, []);
  assert.deepEqual(
    definitionAt(session, other, valid, valid.lastIndexOf('f()')),
    expectedDefinition(other, valid, valid.indexOf('f()'), 1),
  );
  const reopened = open(session, uri, 'c', 1, '@');
  assert.equal(diagnostics(reopened).length, 1);
  assert.equal(reopened.messages[0].params?.version, 1);
});

test('full document changes apply atomically and malformed changes do not update the document', async () => {
  const session = await ready();
  const uri = 'file:///a.c';
  const source = 'int main(){int value=1;return value;}';
  const reference = source.lastIndexOf('value');
  const definition = expectedDefinition(uri, source, source.indexOf('value'), 5);
  open(session, uri, 'c', 1, source);
  const sendChanges = (contentChanges: unknown) => notify(session, 'textDocument/didChange', {
    textDocument: { uri, version: 2 }, contentChanges,
  });
  for (const changes of [
    [], [{ text: 'int main(){return 0;}', range: null }], [{ text: 'valid', rangeLength: 0 }],
    [{ text: 'valid' }, { text: 42 }],
  ]) {
    assert.deepEqual(sendChanges(changes).messages, []);
    assert.deepEqual(definitionAt(session, uri, source, reference), definition);
  }
  const reply = sendChanges([{ text: '@' }, { text: 'int main(){return 0;}' }]);
  assert.deepEqual(diagnostics(reply), []);
  assert.equal(reply.messages[0].params?.version, 2);
  assert.equal(definitionAt(session, uri, source, reference), null);
});

test('language IDs are explicit and unsupported languages are not treated as C++', async () => {
  const source = 'int main(){int value=1;int& alias=value;return alias;}';
  const session = await ready();
  assert.deepEqual(diagnostics(open(session, 'file:///cpp.c', 'cpp', 1, source)), []);
  assert.equal(diagnostics(open(session, 'file:///c.cpp', 'c', 1, source)).length, 1);
  assert.deepEqual(diagnostics(open(session, 'file:///invalid.txt', 'plaintext', 1, '@ invalid')), []);
  const uri = 'file:///a.txt';
  assert.deepEqual(diagnostics(open(session, uri, 'plaintext', 1, source)), []);
  const reference = source.lastIndexOf('value');
  assert.equal(definitionAt(session, uri, source, reference), null);
  assert.equal(hoverAt(session, uri, source, reference), null);
});

test('Wasm ABI returns JSON arrays and an unsuccessful exit status', async () => {
  const session = await createSession();
  const initialize = request(session, '初始化', 'initialize');
  assert.equal(initialize.exitCode, null);
  assert.equal(initialize.messages[0].id, '初始化');
  assert.deepEqual(notify(session, 'exit'), { messages: [], exitCode: 1 });
});
