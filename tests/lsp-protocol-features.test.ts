import assert from 'node:assert/strict';
import test from 'node:test';
import type { InitializeResult, Position, Session } from './lsp-helpers.ts';
import {
  change, createSession, declarationText as plainDeclaration, definitionAt, diagnostics,
  expectedDefinition as location, hoverAt,
  notify, open, query, queryAt, ready, request, textPosition, textRange,
} from './lsp-helpers.ts';

function completionsAt(server: Session, uri: string, source: string, index: number) {
  return queryAt(server, 'textDocument/completion', uri, source, index);
}

test('lexical completion edits the entire UTF-16 identifier using the innermost binding', async () => {
  for (const language of ['c', 'cpp']) {
    const server = await ready();
    const uri = `file:///completion.${language}`;
    const source = '// 中文\r\nint main(){/*😀*/int value=1;{int value[2]={1,2};valSuffix;}return 0;}';
    open(server, uri, language, 1, source);
    const start = source.indexOf('valSuffix');
    const candidates = completionsAt(server, uri, source, start + 3)?.items.filter(({ label }) => label === 'value');
    assert.deepEqual(candidates, [{
      label: 'value', kind: 6, detail: 'int value[2]',
      textEdit: { range: textRange(source, start, 'valSuffix'.length), newText: 'value' },
    }], language);
  }
});

test('member completion serializes method items and edits the entire UTF-16 identifier', async () => {
  const server = await ready();
  const uri = 'file:///members.cpp';
  const source = '#include <vector>\n#include <cstdio>\nvoid f(){std::vector<double> values;puts("😀");values.puSuffix;}';
  open(server, uri, 'cpp', 1, source);
  const start = source.indexOf('puSuffix');
  const completions = completionsAt(server, uri, source, start + 2);
  assert.ok(completions);
  const { items } = completions;
  const item = items.find(({ label }) => label === 'push_back');
  assert.ok(item);
  assert.equal(item.kind, 2);
  assert.ok(typeof item.detail === 'string');
  assert.match(item.detail, /double value/u);
  assert.deepEqual(item.textEdit, {
    range: textRange(source, start, 'puSuffix'.length), newText: 'push_back',
  });
});

test('member completion finds methods through a deep base chain', async () => {
  const server = await ready();
  const uri = 'file:///inherited-members.cpp';
  const classes = Array.from({ length: 20 }, (_, i) => `struct Base${i + 1}:Base${i}{};`).join('\n');
  const source = `struct Base0{int inherited();};\n${classes}\nvoid f(Base20& x){x.inh;}`;
  open(server, uri, 'cpp', 1, source);
  const start = source.lastIndexOf('inh');
  const completions = completionsAt(server, uri, source, start + 3);
  const item = completions?.items.find(({ label }) => label === 'inherited');
  assert.deepEqual(item?.textEdit, {
    range: textRange(source, start, 3), newText: 'inherited',
  });
});

test('member completion infers the receiver through a long chain of member calls', async () => {
  const server = await ready();
  const uri = 'file:///chained-members.cpp';
  // Repeated calls on the same AST span require fallback to the method declarations.
  const chain = '.next()'.repeat(40);
  const source = `struct Node{Node next();int finish();};void f(Node& node){node${chain}.fin;}`;
  open(server, uri, 'cpp', 1, source);
  const start = source.lastIndexOf('fin');
  const completions = completionsAt(server, uri, source, start + 3);
  const item = completions?.items.find(({ label }) => label === 'finish');
  assert.deepEqual(item?.textEdit, {
    range: textRange(source, start, 3), newText: 'finish',
  });
});

test('completion merges library candidates without hiding lexical bindings', async () => {
  const server = await ready();
  const uri = 'file:///shadow.cpp';
  const source = '#include <algorithm>\nusing namespace std;void f(){int sort=1;s;}';
  open(server, uri, 'cpp', 1, source);
  const completions = completionsAt(server, uri, source, source.lastIndexOf('s;') + 1);
  assert.ok(completions);
  const { items } = completions;
  const sort = items.filter(({ label }) => label === 'sort');
  assert.equal(sort.length, 1);
  assert.equal(sort[0].kind, 6);
  assert.equal(sort[0].detail, 'int sort');
  assert.ok(items.some(({ label, kind }) => label === 'swap' && kind === 3));
});

test('signature help negotiates UTF-16 label offsets and per-signature active parameters independently', async () => {
  const uri = 'file:///signature.cpp';
  const source = 'struct S{void repeated(int, int, const char *text = "😀", int end = 0) const noexcept;};'
    + 'void f(S& s){s.repeated(1,2,"",3);}';
  for (const [labelOffsets, activeParameter] of [[false, false], [true, false], [false, true], [true, true]]) {
    const server = await ready(labelOffsets || activeParameter ? {
      capabilities: { textDocument: { signatureHelp: { signatureInformation: {
        parameterInformation: { labelOffsetSupport: labelOffsets },
        activeParameterSupport: activeParameter,
      } } } },
    } : {});
    open(server, uri, 'cpp', 1, source);
    const result = queryAt(server, 'textDocument/signatureHelp', uri, source, source.indexOf('3);'));
    assert.ok(result);
    assert.equal(result.activeParameter, 3);
    const signature = result.signatures[result.activeSignature];
    assert.ok(signature);
    assert.equal(Object.hasOwn(signature, 'activeParameter'), activeParameter);
    if (activeParameter) assert.equal(signature.activeParameter, 3);

    const labels = signature.parameters.map(({ label }) => label);
    assert.equal(labels.length, 4);
    assert.match(signature.label, / const noexcept$/u);
    if (labelOffsets) {
      for (const label of labels) {
        assert.ok(Array.isArray(label) && label.every(Number.isInteger));
      }
      const [first, second, text, end] = labels as [number, number][];
      assert.ok(second[0] > first[1]);
      assert.equal(signature.label.slice(...first), 'int');
      assert.equal(signature.label.slice(...second), 'int');
      assert.match(signature.label.slice(...text), /^const char\s*\*\s*text = "😀"$/u);
      assert.equal(signature.label.slice(...end), 'int end = 0');
    } else {
      assert.deepEqual(labels.slice(0, 2), ['int', 'int']);
      assert.match(String(labels[2]), /^const char\s*\*\s*text = "😀"$/u);
      assert.equal(labels[3], 'int end = 0');
    }
  }
});

test('hover negotiates formats in client order and fences Markdown literals safely', async () => {
  const uri = 'file:///literal.cpp';
  const literal = '"```"';
  const source = `int main(){const char* text=${literal};return 0;}`;
  const start = source.indexOf(literal);
  for (const [contentFormat, expected] of [
    [['markdown', 'plaintext'], 'markdown'], [['plaintext', 'markdown'], 'plaintext'],
    [['unknown', 'markdown'], 'markdown'], [['unknown'], 'plaintext'],
  ] as const) {
    const server = await ready({ capabilities: { textDocument: { hover: { contentFormat } } } });
    open(server, uri, 'cpp', 1, source);
    const hover = hoverAt(server, uri, source, start + 2);
    assert.ok(hover);
    const { kind, value } = hover.contents;
    assert.equal(kind, expected);
    assert.match(value, /char\[4\]/u);
    if (expected === 'markdown') {
      assert.match(value, /^(`{4,})cpp\n[\s\S]*\n\1$/u);
    } else {
      assert.ok(!value.startsWith('```'), value);
    }
    assert.deepEqual(hover.range, textRange(source, start, literal.length));
  }
});

test('C standard library hover exposes a signature and UTF-16 range, but no fake definition', async () => {
  const server = await ready();
  const uri = 'file:///stdio.c';
  const source = '#include <stdio.h>\nint main(){puts("😀");printf("%d",7);return 0;}';
  open(server, uri, 'c', 1, source);
  const start = source.indexOf('printf');
  const hover = hoverAt(server, uri, source, start + 3);
  assert.ok(hover);
  assert.equal(plainDeclaration(hover), 'intprintf(constchar*format,...)');
  assert.deepEqual(hover.range, textRange(source, start, 6));
  assert.equal(definitionAt(server, uri, source, start), null);
});

test('class alias hover refreshes after a document change', async () => {
  const server = await ready();
  const uri = 'file:///alias.cpp';
  const source = '#include <vector>\nusing Values=std::vector<double>;void f(){Values items;}';
  open(server, uri, 'cpp', 1, source);
  const before = plainDeclaration(hoverAt(server, uri, source, source.lastIndexOf('Values') + 2));
  assert.match(before, /push_back\(doublevalue\)/u);
  const changed = source.replace('double', 'int');
  change(server, uri, 2, changed);
  const start = changed.lastIndexOf('Values');
  const hover = hoverAt(server, uri, changed, start + 2);
  assert.ok(hover);
  const after = plainDeclaration(hover);
  assert.match(after, /push_back\(intvalue\)/u);
  assert.doesNotMatch(after, /double/u);
  assert.deepEqual(hover.range, textRange(changed, start, 6));
});

test('definitions include UTF-16 locations of functions and shadowed bindings', async () => {
  const source = '#include <stdio.h>\r\nint helper(int value){/*😀中文*/ int local=value;{int value=local;local=value;}return local;}\r\nint main(){return helper(1);}';
  for (const language of ['c', 'cpp']) {
    const server = await ready();
    const uri = `file:///definition.${language}`;
    open(server, uri, language, 1, source);
    for (const [needle, offset, target, length] of [
      ['helper(1)', 2, 'helper(int', 6], ['local=value;}', 6, 'value=local', 5],
    ] as const) {
      assert.deepEqual(definitionAt(server, uri, source, source.indexOf(needle) + offset),
        location(uri, source, source.indexOf(target), length), `${language}: ${needle}`);
    }
    assert.equal(definitionAt(server, uri, source, source.indexOf('😀')), null);
  }
});

test('C++ definition follows the compiler-selected function in the enclosing namespace', async () => {
  const server = await ready();
  const uri = 'file:///namespace-definition.cpp';
  const source = `int f(){return 1;}
namespace N {
  int f(){return 2;}
  int g(){return f();}
  int h(){int (*f)() = &::f;return f();}
}
int main(){return N::g();}`;
  open(server, uri, 'cpp', 1, source);
  assert.deepEqual(definitionAt(server, uri, source, source.indexOf('return f()') + 'return '.length),
    location(uri, source, source.indexOf('int f()', source.indexOf('namespace N')) + 'int '.length, 1));
  assert.deepEqual(definitionAt(server, uri, source, source.lastIndexOf('return f()') + 'return '.length),
    location(uri, source, source.indexOf('(*f)') + '(*'.length, 1));
});

test('C definitions resolve names used inside array bounds', async () => {
  const server = await ready();
  const uri = 'file:///array-bound.c';
  const source = 'int f(){char bytes[4];int values[sizeof(bytes)+1u];return sizeof(values);}';
  open(server, uri, 'c', 1, source);
  assert.deepEqual(definitionAt(server, uri, source, source.lastIndexOf('bytes')),
    location(uri, source, source.indexOf('bytes'), 5));
  assert.equal(plainDeclaration(hoverAt(server, uri, source, source.lastIndexOf('values'))),
    'intvalues[sizeof(bytes)+1u]');
});

test('C symbols resolve inside deeply nested expressions and statements', async () => {
  const server = await ready();
  const uri = 'file:///nested.c';
  const bodies = [
    `return ${'('.repeat(140)}value${')'.repeat(140)};`,
    `${'if (1) '.repeat(140)}return value; return 0;`,
  ];
  for (const [version, body] of bodies.entries()) {
    const source = `int deep(int value) { ${body} }`;
    if (version === 0) open(server, uri, 'c', 1, source);
    else change(server, uri, version + 1, source);
    const reference = source.lastIndexOf('value');
    assert.deepEqual(definitionAt(server, uri, source, reference),
      location(uri, source, source.indexOf('value'), 5));
    assert.equal(plainDeclaration(hoverAt(server, uri, source, reference)), 'intvalue');
  }
});

test('recovered queries use current UTF-16 positions and discard invalid bindings', async () => {
  for (const language of ['c', 'cpp']) {
    const server = await ready();
    const uri = `file:///recovery.${language}`;
    const original = 'int main(){int value=1;return value;}';
    open(server, uri, language, 1, original);

    // Move both occurrences and introduce an error so a stale AST cannot supply either position.
    const incomplete = '// moved\r\nint main(){/*😀中文*/int value[2]={1,2};return value[0];\r\nint other=';
    const reply = change(server, uri, 3, incomplete);
    assert.equal(diagnostics(reply).length, 1);
    assert.equal(reply.messages[0].params?.version, 3);
    assert.deepEqual(change(server, uri, 2, original).messages, []);
    const reference = incomplete.lastIndexOf('value');
    assert.deepEqual(definitionAt(server, uri, incomplete, reference + 2),
      location(uri, incomplete, incomplete.indexOf('value'), 5), language);
    const hover = hoverAt(server, uri, incomplete, reference + 2);
    assert.ok(hover);
    assert.equal(plainDeclaration(hover), 'intvalue[2]');
    assert.deepEqual(hover.range, textRange(incomplete, reference, 5));

    // An invalid inner declaration must not resolve to the outer local or a stale binding.
    const broken = 'int main(){int value=1;{int value=;return value;}return value;}';
    assert.equal(diagnostics(change(server, uri, 4, broken)).length, 1);
    const discarded = broken.indexOf('return value') + 7;
    assert.equal(definitionAt(server, uri, broken, discarded), null);
    assert.equal(hoverAt(server, uri, broken, discarded), null);
    const outside = broken.lastIndexOf('value');
    assert.deepEqual(definitionAt(server, uri, broken, outside), location(uri, broken, broken.indexOf('value'), 5));
    assert.equal(plainDeclaration(hoverAt(server, uri, broken, outside)), 'intvalue');

    const repaired = 'int main(){int value=1;{int value=2;return value;}return value;}';
    assert.deepEqual(diagnostics(change(server, uri, 5, repaired)), []);
    const inner = repaired.indexOf('return value') + 7;
    assert.deepEqual(definitionAt(server, uri, repaired, inner), location(uri, repaired, repaired.indexOf('value=2'), 5));
    assert.equal(plainDeclaration(hoverAt(server, uri, repaired, inner)), 'intvalue');
  }
});

function referencesAt(server: Session, uri: string, source: string, index: number, includeDeclaration: boolean) {
  return query(server, 'textDocument/references', {
    textDocument: { uri }, position: textPosition(source, index), context: { includeDeclaration },
  });
}

test('references and highlights report the same UTF-16 occurrences, including redeclarations', async () => {
  const server = await ready();
  const uri = 'file:///references.cpp';
  const source = '// 中文😀\r\nint helper(int first);int helper(int second);\r\nint caller(){/*😀*/return helper(1);}\r\nint helper(int value){return helper(value);}';
  open(server, uri, 'cpp', 1, source);
  const locations = (needles: string[]) => needles.map((needle) => location(uri, source, source.indexOf(needle), 6));
  const all = locations(['helper(int first', 'helper(int second', 'helper(1)', 'helper(int value', 'helper(value)']);
  const index = source.indexOf('helper(1)') + 2;
  type Located = Pick<(typeof all)[number], 'range'>;
  const byLocation = ({ range: { start: a } }: Located, { range: { start: b } }: Located) =>
    a.line - b.line || a.character - b.character;
  const references = (includeDeclaration: boolean) =>
    referencesAt(server, uri, source, index, includeDeclaration)?.toSorted(byLocation);
  assert.deepEqual(references(true), all);
  assert.deepEqual(references(false), locations(['helper(1)', 'helper(value)']));
  const highlights = queryAt(server, 'textDocument/documentHighlight', uri, source, index);
  assert.deepEqual(highlights?.toSorted(byLocation),
    all.map(({ range }) => ({ range, kind: 1 })));
  assert.deepEqual(referencesAt(server, uri, source, source.indexOf('int'), true), []);
  assert.equal(referencesAt(server, 'file:///unopened.cpp', source, index, true), null);
});

test('references require an object context with a boolean includeDeclaration', async () => {
  const server = await ready();
  const uri = 'file:///reference-context.c';
  const source = 'int f(int value){return value;}';
  open(server, uri, 'c', 1, source);
  const base = { textDocument: { uri }, position: textPosition(source, source.indexOf('value')) };
  const invalid = [null, true, [], {}, { includeDeclaration: null }, { includeDeclaration: 'true' }];
  for (const params of [base, ...invalid.map((context) => ({ ...base, context }))]) {
    const reply = request(server, 'bad-context', 'textDocument/references', params);
    assert.equal(reply.messages[0].error?.code, -32602);
  }
  const reply = request(server, 'unopened-context', 'textDocument/references', {
    textDocument: { uri: 'file:///unopened.c' }, position: { line: 0, character: 0 },
  });
  assert.equal(reply.messages[0].error?.code, -32602);
});

const fullTokens = 'textDocument/semanticTokens/full';

function semanticTokens(server: Session, uri: string, types: string[]) {
  const result = query(server, fullTokens, { textDocument: { uri } });
  assert.ok(result);
  const { data } = result;
  assert.ok(Array.isArray(data));
  assert.equal(data.length % 5, 0);
  const tokens: [Position, number, string][] = [];
  let line = 0;
  let character = 0;
  for (let i = 0; i < data.length; i += 5) {
    const [deltaLine, deltaCharacter, length, kind, modifiers] = data.slice(i, i + 5);
    assert.ok([deltaLine, deltaCharacter, length, kind].every((n) => Number.isInteger(n) && n >= 0));
    assert.equal(modifiers, 0);
    line += deltaLine;
    character = (deltaLine === 0 ? character : 0) + deltaCharacter;
    tokens.push([{ line, character }, length, types[kind]]);
  }
  return tokens;
}

test('full semantic tokens encode UTF-16 deltas using the advertised legend', async () => {
  for (const language of ['c', 'cpp']) {
    const server = await createSession();
    const init = request<InitializeResult>(server, 0, 'initialize', { capabilities: {} });
    const provider = init.messages[0].result?.capabilities.semanticTokensProvider;
    assert.ok(provider);
    assert.ok(provider.full);
    const types = provider.legend.tokenTypes;
    notify(server, 'initialized', {});
    const uri = 'file:///semantic';
    const source = 'int f(int n){/* 😀 */int local=n;return local;}\r\nint g(){return f(2);}';
    open(server, uri, language, 1, source);
    const expected = ([
      ['f(', 'function', 1], ['n)', 'parameter', 1], ['local=', 'variable', 5],
      ['n;', 'parameter', 1], ['local;', 'variable', 5], ['g(', 'function', 1], ['f(2', 'function', 1],
    ] as const).map(([needle, kind, length]) => [textPosition(source, source.indexOf(needle)), length, kind] as const);
    assert.deepEqual(semanticTokens(server, uri, types), expected, language);

    change(server, uri, 2, 'int changed(){return 0;}');
    assert.deepEqual(semanticTokens(server, uri, types), [[{ line: 0, character: 4 }, 7, 'function']]);
    notify(server, 'textDocument/didClose', { textDocument: { uri } });
    assert.equal(query(server, fullTokens, { textDocument: { uri } }), null);
  }
});

test('semantic tokens reject invalid params', async () => {
  const server = await ready();
  for (const params of [null, {}, { textDocument: { uri: 3 } }]) {
    assert.equal(request(server, 1, fullTokens, params).messages[0].error?.code, -32602);
  }
});
