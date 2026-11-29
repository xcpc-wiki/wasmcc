import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';
import type { Language } from '../web/types.ts';

const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));
const headers = ['stdio', 'stdlib', 'string', 'ctype', 'assert', 'stddef', 'stdint']
  .map(name => `#include <${name}.h>\n`).join('');
const languages = ['c', 'cpp'] as const;

async function run(source: string, language: Language, input = '') {
  const compiled = compile(headers + source, language);
  assert.equal(compiled.ok, true, compiled.ok ? '' : JSON.stringify(compiled.diagnostic));
  return execute(compiled.bytes, input);
}

async function output(source: string, language: Language, expected: string, input = '') {
  const result = await run(source, language, input);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.exitCode, 0);
  assert.equal(result.output, expected);
}

test('C string functions preserve pointer results and write only the requested bytes', async () => {
  await output(`int main(){
    char text[6]="abc",copy[6],high[2]={255,0},low[2]={127,0};
    memset(copy,'X',sizeof(copy));
    char *same=strcpy(copy,text);
    same[1]='Z';
    char *returned=(char*)memcpy(&copy[2],"q",1);
    returned[0]='c';
    printf("%s:%u:%c:%d:%d",copy,(unsigned)strlen(copy),copy[4],strcmp(high,low)>0,
      strcmp(text,"abc"));
  }`, 'c', 'aZc:3:X:1:0');
});

test('C character classification preserves ASCII boundaries and EOF', async () => {
  await output(`int main(){
    printf("%d%d%d%d:%d%d%d%d:%d%d%d%d%d:%c%c:%d:%d",
      isdigit('0')!=0,isdigit('9')!=0,isdigit('/')!=0,isdigit(':')!=0,
      isalpha('A')!=0,isalpha('z')!=0,isalpha('@')!=0,isalpha('{')!=0,
      isspace(' ')!=0,isspace(9)!=0,isspace(13)!=0,isspace(8)!=0,isspace(14)!=0,
      tolower('Q'),toupper('q'),tolower(EOF),toupper(255));
  }`, 'c', '1100:1100:11100:qQ:-1:255');
});

test('C byte I/O counts complete elements', async () => {
  await output(`int main(){char buffer[5];memset(buffer,'X',sizeof(buffer));
    size_t zero=fread(buffer,0,4,stdin);
    size_t count=fread(buffer,2,2,stdin);
    size_t written=fwrite(buffer,1,2*count,stdout);
    size_t none=fwrite(buffer,0,8,stderr);
    printf("|%u:%u:%u:%u:%c:%d",(unsigned)zero,(unsigned)count,(unsigned)written,
      (unsigned)none,buffer[4],getchar()==EOF);
  }`, 'c', 'ab|0:1:2:0:X:1', 'abc');
});

test('C/C++ public integer typedefs retain signedness and width', async () => {
  const source = `int main(){
    size_t size=sizeof(double);int32_t small=-7;
    uint32_t bits=(uint32_t)-1;int64_t wide=(int64_t)2147483647*3;
    uint64_t unsigned_wide=(uint64_t)bits*3;
    printf("%u:%d:%u:%lld:%llu:%d:%d",(unsigned)size,small,bits,(long long)wide,(unsigned long long)unsigned_wide,
      (int)sizeof(int32_t),(int)sizeof(uint64_t));
  }`;
  for (const language of languages) {
    await output(source, language, '8:-7:4294967295:6442450941:12884901885:4:8');
  }
});

test('C macro expansions keep each cast and va_arg type independent', async () => {
  await output(`#include <stdarg.h>
    #define PICK(pointer) ((const int *)(pointer))[(int)1u]
    #define READ(ap, number, pointer) ((number) = va_arg(ap, int), (pointer) = va_arg(ap, const int *))
    void print_args(int count, ...) {
      va_list ap;
      va_start(ap, count);
      int number;
      const int *pointer;
      READ(ap, number, pointer);
      va_end(ap);
      printf("%d:%d", number, PICK(pointer));
    }
    int main() {
      int values[2] = {13, 21};
      print_args(2, 8, values);
    }`, 'c', '8:21');
});

test('C/C++ header declarations enforce parameter and return types', () => {
  for (const language of languages) {
    for (const body of [
      'strlen(3);', 'strcmp("x");', 'memcpy((void*)0,7,1);',
      'int value=assert(1);', 'int value=exit(0);', 'abs("x");',
    ]) {
      const result = compile(headers + `int main(){${body}}`, language);
      assert.equal(result.ok, false, `${language}: ${body}`);
    }
  }
});

test('C/C++ exit unwinds scalar and void frames without executing later statements', async () => {
  const source = `double leaf(){printf("leaf");exit(7);return 3.5;}
    long long middle(){leaf();printf("bad");return 3;}
    void outer(){middle();printf("bad");}
    int main(){printf("start ");outer();printf("bad");return 0;}`;
  for (const language of languages) {
    const result = await run(source, language);
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, 'start leaf');
    assert.equal(result.exitCode, 7);
  }
});

test('C/C++ assert is a void expression and tests scalar truth without narrowing', async () => {
  for (const language of languages) {
    await output(`int main(){
      int calls=0;int anchor=0;int *pointer=&anchor;
      assert(++calls == 1);
      (assert(4294967296LL), assert(0.25));
      assert(pointer);
      (void)++calls;
      printf("%d",calls);return 0;
    }`, language, '2');
  }
});

test('C/C++ assert reports the unexpanded expression and logical location before trapping', async () => {
  for (const language of languages) {
    const result = await run(`#define LIMIT 2
#line 42 "check.${language}"
int main(){printf("before\\n");assert(LIMIT == strlen(")"));printf("after");return 0;}`, language);
    assert.equal(result.ok, false);
    assert.equal(result.output, 'before\n');
    assert.equal(result.stderr, `check.${language}:42: Assertion 'LIMIT == strlen ( ")" )' failed.\n`);
  }
});

test('C/C++ reincluding the assertion header resets assert according to NDEBUG', async () => {
  for (const language of languages) {
    const header = language === 'c' ? 'assert.h' : 'cassert';
    await output(`#define NDEBUG
#include <${header}>
int disabled(){int count=0;assert(++count);assert(undeclared());return count;}
#undef NDEBUG
#include <${header}>
int enabled(){int count=0;assert(++count);return count;}
#define NDEBUG
#include <${header}>
int main(){int count=0;assert(++count);printf("%d:%d:%d",disabled(),enabled(),count);return 0;}`,
    language, '0:1:0');
  }
});

test('C++ checked access reports assertions even under NDEBUG without leaking assert', async () => {
  const cases = [
    ['vector', 'value.at(-1)'],
    ['deque', 'value.at(0)'],
    ['optional', 'value.value()'],
  ];
  for (const [header, call] of cases) {
    const compiled = compile(`#define NDEBUG
#include <${header}>
#ifdef assert
#error Container headers must not define assert
#endif
int main(){std::${header}<int> value;return ${call};}`, 'cpp');
    assert.equal(compiled.ok, true, compiled.ok ? '' : JSON.stringify(compiled.diagnostic));
    const result = await execute(compiled.bytes, '');
    assert.equal(result.ok, false);
    assert.match(result.stderr, /\bAssertion\b/);
  }
});

test('C++ standard library functions work through typed pointers', async () => {
  await output(`#include <cstring>
    #include <cstdlib>
    #include <cstdint>
    #include <cstddef>
    int main(){
      void *(*copy)(void*,const void*,std::size_t)=std::memcpy;
      char *(*text)(char*,const char*)=std::strcpy;
      char buffer[4];copy(&buffer[0],"abc",4);char *same=text(buffer,"xy");
      std::int64_t wide=std::int64_t(2147483647)*3;
      printf("%d:%s:%lld:%d:%.2f",same==buffer,buffer,(long long)wide,
        std::abs(-7),std::abs(-1.25));return 0;
    }`, 'cpp', '1:xy:6442450941:7:1.25');
});

test('C++ user namespace C names do not get intercepted by native declarations', async () => {
  await output(`#include <cstring>
    #include <cctype>
    namespace User{int strlen(int value){return value+10;}}
    struct Local{int isdigit(int value){return value+20;}};
    int main(){Local value;printf("%d:%d:%u:%c",User::strlen(2),value.isdigit(3),
      std::strlen("abc"),std::tolower('Q'));return 0;}`, 'cpp', '12:23:3:q');
});
