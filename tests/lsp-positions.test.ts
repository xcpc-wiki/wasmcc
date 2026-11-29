import assert from 'node:assert/strict';
import test from 'node:test';
import { diagnostics, expectedDefinition, notify, open, query, ready, request } from './lsp-helpers.ts';

test('compiler diagnostics use UTF-16 ranges including zero-width EOF', async () => {
  const session = await ready();
  const unicode = '// 中文😀\r\nint main(){printf("中文😀"); @}';
  const column = unicode.split('\n')[1].indexOf('@');
  for (const [uri, source, line, start, end] of [
    ['file:///unicode.c', unicode, 1, column, column + 1],
    ['file:///emoji.c', '😀', 0, 0, 2],
    ['file:///chinese.c', '中', 0, 0, 1],
    ['file:///eof.c', 'int main(){\r\n', 1, 0, 0],
  ] as const) {
    const reply = open(session, uri, 'c', 1, source);
    assert.deepEqual(diagnostics(reply)[0].range, {
      start: { line, character: start },
      end: { line, character: end },
    }, uri);
  }
});

test('symbol requests reject malformed positions, split surrogate pairs and nonexistent lines', async () => {
  const session = await ready();
  const uri = 'file:///positions.c';
  const source = '// 😀\r\nint main(){int value=1;return value;}';
  open(session, uri, 'c', 1, source);
  const params = (position: unknown) => ({
    textDocument: { uri }, position, context: { includeDeclaration: true },
  });
  for (const method of [
    'textDocument/definition',
    'textDocument/hover',
    'textDocument/documentHighlight',
    'textDocument/references',
    'textDocument/completion',
    'textDocument/signatureHelp',
  ] as const) {
    for (const position of [
      { line: -1, character: 0 },
      { line: 0, character: 1.5 },
      { line: 0 },
      { line: '0', character: 0 },
      { line: 2147483648, character: 0 },
    ]) {
      const reply = request(session, 9, method, params(position));
      assert.equal(reply.messages[0].error?.code, -32602);
    }
    for (const position of [
      { line: 0, character: 4 }, // Inside the emoji's surrogate pair.
      { line: 10, character: 0 },
    ]) {
      assert.equal(query(session, method, params(position)), null, method);
    }
    const reply = request(session, 11, method, { position: { line: 0, character: 0 } });
    assert.equal(reply.messages[0].error?.code, -32602);
    assert.deepEqual(notify(session, method).messages, []);
  }
});

test('symbol requests clamp columns past an existing line to its UTF-16 end', async () => {
  const session = await ready();
  const uri = 'file:///line-end.c';
  const source = 'int main(){/*😀*/int value=1;return value\r\n;}';
  open(session, uri, 'c', 1, source);
  const end = source.indexOf('\r');
  const definition = expectedDefinition(uri, source, source.indexOf('value'), 'value'.length);
  for (const character of [end, end + 1, 1000]) {
    assert.deepEqual(query(session, 'textDocument/definition', {
      textDocument: { uri }, position: { line: 0, character },
    }), definition);
  }
});
