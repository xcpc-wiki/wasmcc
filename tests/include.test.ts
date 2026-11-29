import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';
import type { Language } from '../web/types.ts';

const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));

async function run(source: string, language: Language, input = '') {
  const result = compile(source, language);
  assert.equal(result.ok, true, `${language}: ${result.ok ? undefined : JSON.stringify(result.diagnostic)}`);
  return execute(result.bytes, input);
}

const languages = ['c', 'cpp'] as const;

test('macro-expanded includes share declarations and preserve logical file and line', async () => {
  for (const language of languages) {
    const execution = await run(`#define API <stdio.h>
#include API
#include <math.h>
#include API
#line 42 "generated.${language}"
int main(){printf("%s:%d:%.0f",__FILE__,__LINE__,sqrt(81));return 0;}`, language);
    assert.equal(execution.ok, true, execution.error ?? '');
    assert.equal(execution.output, `generated.${language}:42:9`);
    assert.equal(execution.exitCode, 0);
  }
});

test('macro calls rescan across replacement boundaries while preserving recursion suppression', async () => {
  const source = `int FORWARD(int x) { return x + 20; }
int LOOP(int x) { return x + 10; }
#define INC(x) ((x) + 1)
#define APPLY INC
#define OPEN APPLY(
#define OPEN_CALL() OPEN
#define LOOP(x) (LOOP(0) + (x))
#define FORWARD(x) x
int main() {
  if (APPLY(3) != 4 || OPEN_CALL() 4) != 5 || APPLY(APPLY(5)) != 7) return 1;
  if (FORWARD(APPLY)(3) != 4 || FORWARD(LOOP(2)) != 12 || FORWARD(FORWARD)(3) != 23) return 2;
  return 0;
}`;
  for (const language of languages) {
    const result = await run(source, language);
    assert.equal(result.exitCode, 0, result.error ?? '');
  }
});

test('macro rescan leaves stringification and token-pasting operands unexpanded', async () => {
  const source = `#define INC(x) ((x) + 1)
#define CAT(a, b) a ## b
#define APPLY CAT(IN, C)
#define SPELL(x) #x
#define VALUE 3
#define ID_VALUE 7
#define MIX(x) (ID_ ## x + (x))
#define PLUS_TAIL(a, b) (1 + a ## b)
int main() {
  const char *spelling = SPELL(VALUE);
  if (APPLY(7) != 8 || spelling[0] != 'V' || MIX(VALUE) != 10) return 1;
  if (CAT(1 + ID_, VALUE + 2) != 10 || PLUS_TAIL(, VALUE) != 4) return 2;
  return 0;
}`;
  for (const language of languages) {
    const result = await run(source, language);
    assert.equal(result.exitCode, 0, result.error ?? '');
  }
});

test('source prototypes and GCC line markers share normal native binding', async () => {
  const source = '# 1 "manual.h" 1\nint puts(const char *text);\n# 55 "caller.c" 2\nint main(){puts(__FILE__);return __LINE__-55;}';
  for (const language of languages) {
    const execution = await run(source, language);
    assert.equal(execution.ok, true, execution.error ?? '');
    assert.equal(execution.output, 'caller.c\n');
    assert.equal(execution.exitCode, 0);
  }
});

test('mapped diagnostics retain physical editor anchors', () => {
  for (const language of languages) {
    const result = compile('#include <math.h>\n#line 80 "generated-source"\nint main(){return unknown_value;}', language);
    assert.equal(result.ok, false);
    assert.equal(result.diagnostic.line, 3);
    assert.match(result.diagnostic.message, /^generated-source:80:/);
    const header = compile('#define double invalid_type\n#include <math.h>\nint main(){return 0;}', language);
    assert.equal(header.ok, false);
    assert.equal(header.diagnostic.line, 2);
    assert.match(header.diagnostic.message, /^math\.h:/);
  }
});

test('canonical cstdio exposes byte I/O aliases and variadic forwarding', async () => {
  const execution = await run(`#include <cstdio>
    #include <cstdarg>
    int forward(const char *format,...){
      std::va_list arguments;va_start(arguments,format);
      int count=std::vprintf(format,arguments);va_end(arguments);return count;
    }
    int main(){
      int value;std::scanf("%d",&value);
      int count=forward("%d:",value*2);
      int (*write)(int)=std::putchar;
      write(std::getchar());std::puts("!");
      std::printf("%d",count);
    }`, 'cpp', '21Z');
  assert.equal(execution.ok, true, execution.error ?? '');
  assert.equal(execution.output, '42:Z!\n3');
});

test('C++ C-header aliases coexist with canonical names and preserve overloads', async () => {
  const headers = [
    'stdio.h', 'cstdio', 'cstdlib', 'stdlib.h', 'string.h', 'cstring',
    'math.h', 'cmath', 'cctype', 'ctype.h', 'assert.h', 'cassert',
    'limits.h', 'climits', 'stdint.h', 'cstdint',
  ].map(name => `#include <${name}>\n`).join('');
  const execution = await run(headers + `int main(){
    char text[4]="abc";memset(text+1,'z',1);assert(isalpha(text[0]));
    printf("%d %d %d %c %lld %.2f ",std::abs(-5),(int)sqrt(9.0),(int)strlen(text),
      toupper(text[1]),std::abs(-9007199254740993LL),std::abs(-1.25));
    putchar_unlocked(getchar_unlocked());std::exit(7);puts("unreachable");
  }`, 'cpp', 'X');
  assert.equal(execution.ok, true, execution.error ?? '');
  assert.equal(execution.output, '5 3 3 Z 9007199254740993 1.25 X');
  assert.equal(execution.exitCode, 7);
});

test('standalone canonical headers supply their own declarations and behavior', async () => {
  const cases: [name: string, body: string, expected: string][] = [
    ['optional', `int main(){
      std::optional<int>a;a=7;std::optional<int>b=a;a.reset();a=9;
      printf("%d %d ",a.value(),b.value());b.reset();printf("%d",b.has_value());
    }`, '9 7 0'],
    ['span', `int main(){
      int a[3]={1,2,3};std::span<int> s(a,3);
      auto tail=std::span(s.begin()+1,s.end());tail[0]+=5;
      printf("%d %d %d",a[1],(int)s.size(),(int)tail.size());
    }`, '7 3 2'],
    ['bit', 'int main(){printf("%u%u%u",std::bit_ceil(0u),std::bit_ceil(1u),std::bit_ceil(5u));}', '118'],
    ['iterator', 'int main(){int a[3]={4,5,6};int *p=a;std::advance(p,2);printf("%d %d",*p,(int)std::distance(a,p));}', '6 2'],
    ['initializer_list', `int total(std::initializer_list<int> values){
      int sum=0;for(auto value:values)sum+=value;return sum;
    }int main(){printf("%d",total({2,3,4}));}`, '9'],
    ['cctype', `int main(){printf("%d %c",std::isdigit('7')!=0,std::tolower('Q'));}`, '1 q'],
  ];
  for (const [name, body, expected] of cases) {
    const execution = await run(`#include <${name}>\n#include <cstdio>\n${body}`, 'cpp');
    assert.equal(execution.ok, true, `${name}: ${execution.error}`);
    assert.equal(execution.output, expected, name);
  }
});

test('canonical cassert traps without discarding earlier output', async () => {
  const execution = await run('#include <cassert>\n#include <cstdio>\nint main(){puts("before");assert(0);puts("after");}', 'cpp');
  assert.equal(execution.ok, false);
  assert.equal(execution.output, 'before\n');
  assert.equal(execution.stderr, "main.cpp:3: Assertion '0' failed.\n");
});
