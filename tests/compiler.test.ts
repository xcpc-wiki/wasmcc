import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';
import { examples } from '../web/examples.ts';
import type { Language } from '../web/types.ts';
const compilerWasm = await readFile(new URL('../web/public/compiler.wasm', import.meta.url));
const compile = await createCompiler(compilerWasm);
async function run(source: string, input = '', options?: Parameters<typeof execute>[2], language: Language = 'c') {
  const result = compile('#include <stdio.h>\n#include <stdlib.h>\n' + source, language);
  assert.equal(result.ok, true, result.ok ? '' : result.diagnostic.message);
  return execute(result.bytes, input, options);
}
async function output(source: string, expected: string, input = '', language: Language = 'c') {
  const result = await run(source, input, undefined, language);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.output, expected);
  assert.equal(result.exitCode, 0);
}
function rejects(source: string, message?: RegExp) {
  const result = compile('#include <stdio.h>\n' + source, 'c', 'zh-CN');
  assert.equal(result.ok, false, 'should be a compile error');
  if (message) assert.match(result.diagnostic.message, message);
  const { line, column } = result.diagnostic;
  assert.ok(line !== undefined && column !== undefined && line >= 1 && column >= 1);
}

test('the C and C++ demo examples compile to real Wasm and run', async () => {
  const expected = { c: 'sum = 15\n', cpp: '1 3 5 8 9 \n' };
  for (const language of ['c', 'cpp'] as const) {
    const { source, input } = examples[language];
    const result = compile(source, language);
    assert.equal(result.ok, true, result.ok ? language : `${language}: ${JSON.stringify(result.diagnostic)}`);
    const execution = await execute(result.bytes, input);
    assert.equal(execution.ok, true, `${language}: ${execution.error}`);
    assert.equal(execution.exitCode, 0, language);
    assert.equal(execution.output, expected[language], language);
  }
});
test('integer precedence, comparisons, bit operations, characters', async () => {
  await output(String.raw`int main(void) {
    printf("%d %d %d %d %d %d %d %d %d %d\n", 2+3*4, (2+3)*4, -9/2, -9%2, 4<5, 3>=4, 1<<4, 16>>2, ~0, 6^3);
    printf("%c %%", 'A'); return 0;
  }`, '14 20 -4 -1 1 0 16 4 -1 5\nA %');
});
test('printf field widths preserve signs, alignment, precision and byte counts', async () => {
  await output(String.raw`int main() {
    int n=printf("[%03d][%5d][%05d][%-05d][%2d]",7,7,-7,7,123);
    printf(" %d\n",n);
    printf("[%5.3d][%05.3d][%.0d][%5.0d][%05u]\n",7,-7,0,0,(unsigned)7);
    n=printf("[%5s][%-5.2s][%3c][%-3c][%4s]", "hi","hello",'A','B',"中");
    printf(" %d",n);
    return 0;
  }`, '[007][    7][-0007][7    ][123] 31\n[  007][ -007][][     ][00007]\n[   hi][he   ][  A][B  ][ 中] 30');
});
test('C conditional obeys precedence and evaluates only the selected arm', async () => {
  await output(String.raw`int main(void) {
    int a=0, b=0;
    a = 1 || 0 ? b=3, b+4 : (b=9);
    printf("%d %d %d %d\n", a, b, 0 ? 3 : 1 ? 5 : 6, 1 ? 3 : 1 ? 5 : 6);
    int c = 0 ? b=8 : (b=11), d = (c+=1, c*2);
    printf("%d %d %d\n", b, c, d);
    printf("%.1f %lld %u %d", 1 ? 3 : 2.5, 0 ? (unsigned int)1 : (long long)8,
           1 ? -1 : (unsigned int)0, (int)sizeof(1 ? (char)1 : (char)2));
    return 0;
  }`, '7 3 5 3\n11 12 24\n3.0 8 4294967295 4');
});
test('C conditional combines pointer, array, string, null and void arms', async () => {
  await output(String.raw`void mark(int value) { printf("%d", value); }
  int main(void) {
    int n=7, a[2]={3,5};
    const int *c=&n;
    int *p=0 ? a : &n;
    const int *q=1 ? a : c;
    int *r=1 ? &n : (1 ? 0 : 3);
    int *z=0 ? a : (long)0;
    void *v=&n;
    const void *mixed=1 ? v : c;
    char word[3]="ok";
    char *s=0 ? word : "hi";
    printf("%d %d %d %d %s %d %d\n", *p, q[0], *r, z ? 1 : 0, s,
           *(int*)mixed, (1 ? &n : (void*)0)[0]);
    1 ? mark(1) : mark(2);
    0 ? mark(3) : (mark(4), mark(5));
    return 0;
  }`, '7 3 7 0 hi 7 7\n145');
});
test('C conditional rejects incompatible arms and is never an lvalue', () => {
  rejects('int main(){int n; double d; 1 ? &n : &d;}', /条件运算符.*不兼容/);
  rejects('int main(){int n; 1 ? &n : 3;}', /条件运算符.*不兼容/);
  rejects('int main(){int n, zero=0; 1 ? &n : zero;}', /条件运算符.*不兼容/);
  rejects('void f(){} int main(){1 ? 1 : f();}', /条件运算符.*不兼容/);
  rejects('int main(){1 ? 1 : missing;}', /尚未声明/);
  rejects('int main(){int a,b; (1 ? a : b)=3;}', /赋值或取地址/);
  rejects('int main(){int a,b; 1 ? a : b=3;}', /赋值或取地址/);
  rejects('int main(){int a,b; &(1 ? a : b);}', /赋值或取地址/);
  rejects('int main(){const int a=1; int b=2; *(1 ? &a : &b)=3;}', /必须可写/);
});
test('block scopes and function parameter scopes', async () => {
  await output('int twice(int n){return n*2;} int main(){int n=3;{int n=7;printf("%d ",twice(n));}printf("%d",n);return 0;}', '14 3');
  rejects('int f(int n){int n;return n;}int main(){return 0;}', /重复声明/);
  rejects('int main(){for(int i=0;i<3;i++){}printf("%d",i);return 0;}', /尚未声明/);
});
test('C declarations expanded by the same macro keep their individual types', async () => {
  await output(`#define DECLS int value = 3; int *pointer = &value;
    int main(){DECLS *pointer=7;printf("%d",value);}`, '7');
});
test('array initialization, updates, compound assignment, nested loops', async () => {
  await output('int main(){int a[3]={2,3};a[2]=4;int i=0;printf("%d ",a[i++]++);a[0]+=7;printf("%d %d %d %d",i,a[0],a[1],a[2]);return 0;}', '2 1 10 3 4');
});
test('C and C++ preserve array stride when forming a one-past pointer', async () => {
  const source = `int main(){
    int values[3]={2,4,6};
    int i=3;
    int *end=&values[i++];
    printf("%d:%d:%d",i,end == &values[0] + 3,*(1LL + values));
  }`;
  for (const language of ['c', 'cpp'] as const) {
    await output(source, '4:1:4', '', language);
  }
});
test('C pointer arithmetic and comparisons preserve type and element stride', async () => {
  await output(`int main(){
    double values[3]={2,4,6};
    double *p=1LL+values;
    const double *end=values+3;
    void *address=p;
    *(p-1)=5;
    printf("%.0f:%d:%d:%d:%d:%d:%d:%d",values[0],end-p,p-end,
      p<end,end>=p,address==p,p!=0UL,(1-1)==p);
    double *old=p++;
    p-=2;
    printf(":%.0f:%.0f",*old,*p);
  }`, '5:2:-2:1:1:1:1:0:4:5');
  rejects('int main(){int a[2]; a + 1.0;}', /指针操作数/);
  rejects('int main(){int a[2]; char b[2]; a-b;}', /指针操作数/);
  rejects('int main(){int a[2]; void *p=a; a<p;}', /指针操作数/);
  rejects('int main(){int a[2]; int zero=0; a==zero;}', /指针操作数/);
  rejects('int main(){const int a[2]={0}; *(a+1)=1;}', /必须可写/);
});
test('C local array bounds accept unsigned constants and integer constant expressions', async () => {
  await output(`int main(){
    int values[10000 * 2]={3};
    char bytes[20000u]="a";
    int counts[sizeof(bytes) / sizeof(int)]={2};
    int selected[-1 < sizeof(int) ? 1 : 4]={1, 2, 3, 5};
    int wide[4294967298ULL - 4294967296ULL]={6, 7};
    int empty[9]={};
    values[19999]=4;
    bytes[19999]='z';
    printf("%u:%d:%d:%c%c:%u:%d:%d:%d:%d",sizeof(values),values[0]+values[19999],values[19998],
      bytes[0],bytes[19999],sizeof(counts),counts[0],selected[3],wide[1],empty[8]);
  }`, '80000:7:0:az:20000:2:5:7:0');
});
test('continue in for runs the step, break targets the nearest loop', async () => {
  await output(`int main(){
    int sum=0;
    for(int i=0;i<6;i++){if(i==2)continue;for(int j=0;j<4;j++){if(j==2)break;sum+=i;}}
    int i=0, trace=0;
    while(i<5){i++;if(i==3)continue;trace=trace*10+i;}
    printf("%d %d",sum,trace);
  }`, '26 1245');
});
test('recursive calls retain independent local arrays', async () => {
  await output('int f(int n){int a[2]={n,n+1};if(n==0)return a[1];return f(n-1)+a[0];}int main(){printf("%d",f(5));return 0;}', '16');
});
test('C file objects reconcile tentative and extern declarations and retain shared storage', async () => {
  await output(`
    int count;
    extern int count;
    int count;
    static int values[3] = {4, -2};
    extern int values[3];
    extern int shared[];
    extern int type_only;
    int update(void) { ++count; return values[1] += shared[1]; }
    int shared[2];
    extern int shared[] = {6, 9};
    int inferred[] = {8, 13};
    int tentative[];
    char word[] = "wasm";
    char exact[sizeof(inferred) / sizeof(int)] = {"ok"};
    int main(void) {
      printf("%d:%d:%d:%d:", count, values[2], tentative[0], sizeof(type_only) == sizeof(int));
      printf("%d:", update());
      printf("%d:", update());
      { int count = 5; printf("%d:", count); }
      printf("%d:%u:%u:%s:%c%c", count, sizeof(shared), sizeof(inferred), word, exact[0], exact[1]);
    }`, '0:0:0:1:7:16:5:2:8:8:wasm:ok');
});
test('C file-scope constants, relocations, and aligned slots survive heap use', async () => {
  const source = `#include <stdio.h>
    char before = '!';
    static long long wide = 4294967296LL + 7;
    double real = (1.5 + 3) / 2;
    float single = (16777216.0f + 1) - 16777216.0f;
    unsigned short small = 65537u;
    extern int target;
    int *alias = &target, target = {12};
    int values[3] = {1 << 2, 9}, *middle = 1 + values;
    int *other = &values[sizeof(char)];
    int *nothing = (void *)0;
    const char *text = "Wasm" + 1;
    int main(void) {
      int *heap = (int *)__builtin_allocate(3 * sizeof(int));
      if (!heap) return 1;
      heap[0] = 51;
      *alias += 3;
      printf("%c:%lld:%.2f:%.1f:%u:%d:%d:%d:%d:%s:%u:%u:%d",
        before, wide, real, single, (unsigned int)small, target, *middle, *other,
        nothing == 0, text, (unsigned int)&wide % 8, (unsigned int)&real % 8, heap[0]);
      __builtin_deallocate(heap);
    }`;
  const result = compile(source, 'c');
  assert.equal(result.ok, true, result.ok ? '' : result.diagnostic.message);
  for (const stackBytes of [32 * 1024, 96 * 1024 + 3]) {
    const execution = await execute(result.bytes, '', { stackBytes });
    assert.equal(execution.ok, true, execution.error ?? '');
    assert.equal(execution.output, '!:4294967303:2.25:0.0:1:15:9:9:1:asm:0:0:51');
    assert.equal(execution.exitCode, 0);
  }
});
test('C file initializers execute once per Wasm instance, not per main call', async () => {
  const result = compile('static int count = 41; int main(void) { return ++count; }', 'c');
  assert.equal(result.ok, true, result.ok ? '' : result.diagnostic.message);
  const { instance } = await WebAssembly.instantiate(result.bytes);
  const { initialize, main } = instance.exports as {
    initialize: (stackBytes: number) => void;
    main: () => number;
  };
  initialize(65536);
  assert.equal(main(), 42);
  assert.equal(main(), 43);
});
test('C file scope diagnoses undefined, out-of-order, and conflicting objects', () => {
  rejects('int main(){return later;} int later;', /尚未声明/);
  rejects('extern int object; int main(){return object;}', /未定义/);
  rejects('int *p=&later; int later; int main(){}', /尚未声明/);
  rejects('int x=1; int x=2; int main(){}', /重复定义/);
  rejects('static int x; int x; int main(){}', /链接属性冲突/);
  rejects('extern int x[2]; int x[3]; int main(){}', /类型不一致/);
  rejects('extern int x; double x; int main(){}', /类型不一致/);
  rejects('int value; int value(void); int main(){}', /顶层声明冲突/);
  rejects('extern int a[]; int f(){return sizeof a;} int a[2]; int main(){}', /完整的数组类型/);
  rejects('int a[]={sizeof a}; int main(){}', /完整的数组类型/);
  rejects('static int a[]; int main(){}', /完整类型/);
  rejects('const int x=3; int y=x; int main(){}', /常量表达式/);
  rejects('const int x=3; int main(){x=4;}', /必须可写/);
  rejects('int f(void){return 1;} int x=f(); int main(){}', /常量表达式/);
  rejects('int x=4 / (2-2); int main(){}', /常量表达式/);
  rejects('int a[2]={1,2,3}; int main(){}', /元素过多/);
});
test('the same program runs with different startup stack sizes', async () => {
  const program = compile(`#include <stdio.h>
    #include <string.h>
    void large(int needed){
      if(!needed) return;
      char bytes[9 * 1024 * 1024];
      memset(bytes, 'a', sizeof(bytes));
      bytes[sizeof(bytes) - 1] = 'z';
      printf("%c%c\\n", bytes[0], bytes[sizeof(bytes) - 1]);
    }
    int main(){
      int input=getchar();
      large(input == 'l');
      if(input != 'l') puts("small");
      return 0;
    }`, 'c');
  assert.equal(program.ok, true, program.ok ? '' : program.diagnostic.message);
  const runs = [
    { input: 's', stackBytes: 64 * 1024, expected: 'small\n' },
    { input: 'l', stackBytes: 12 * 1024 * 1024, expected: 'az\n' },
  ];
  for (const { input, stackBytes, expected } of runs) {
    const result = await execute(program.bytes, input, { stackBytes });
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, expected);
    assert.equal(result.exitCode, 0);
  }
});
test('mutually exclusive blocks share stack space without overwriting live locals', async () => {
  const source = `int main(){
    int mode=getchar();
    char outer[1024]={0};
    outer[0]='o';
    if(mode=='a'){
      char left[48000]={0};
      left[0]='a'; left[47999]='z';
      printf("%c%c",left[0],left[47999]);
    }else{
      char right[48000]={0};
      right[0]='b'; right[47999]='z';
      printf("%c%c",right[0],right[47999]);
    }
    putchar(outer[0]);
    return 0;
  }`;
  for (const input of ['a', 'b']) {
    const result = await run(source, input, { stackBytes: 64 * 1024 });
    assert.equal(result.exitCode, 0, result.error ?? '');
    assert.equal(result.output, input + 'zo');
  }
});
test('void functions have no Wasm result and support early return', async () => {
  await output('void show(int a){if(a==0)return;printf("%d",a);}void done(){puts("!");}int main(){show(0);show(4);done();return 0;}', '4!\n');
  for (const source of [
    'void f(){return 1;}int main(){return 0;}',
    'int main(){return;}',
    'void f(){}int main(){int n=f();return 0;}',
  ]) {
    assert.equal(compile(source, 'c').ok, false);
  }
});
test('scanf distinguishes successful matching, input mismatch and EOF', async () => {
  const program = compile(`#include <stdio.h>
    int main(){
      int a=99,b=88;char c='?';
      int n=scanf("%d,%d %c",&a,&b,&c);
      printf("%d %d %d %c",n,a,b,c);
    }`, 'c');
  assert.equal(program.ok, true, program.ok ? '' : program.diagnostic.message);
  for (const [input, expected] of [
    ['-12,7 X', '3 -12 7 X'],
    ['wrong', '0 99 88 ?'],
    ['', '-1 99 88 ?'],
  ]) {
    const result = await execute(program.bytes, input);
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, expected, JSON.stringify(input));
  }
});
test('UTF-8 strings, comments, adjacent strings, escaped quotes', async () => {
  await output('#include <stdio.h>\n/* comment */ int main(){// comment\n puts("你好" "，世界");printf("\\\"%d\\\"",7);return 0;}', '你好，世界\n"7"');
});
test('English and Chinese diagnostics retain source positions', () => {
  const source = 'int main(){\n    missing = 1;\n}';
  for (const [result, message] of [
    [compile(source, 'c', 'en'), /Variable `missing` has not been declared/],
    [compile(source, 'c', 'zh-CN'), /变量 `missing` 尚未声明/],
    [compile(source, 'c', 'en'), /Variable `missing` has not been declared/],
  ] as const) {
    assert.equal(result.ok, false);
    assert.equal(result.diagnostic.line, 2);
    assert.equal(result.diagnostic.column, 5);
    assert.match(result.diagnostic.message, message);
  }
});
test('syntax and semantic errors fail at compile time', () => {
  rejects('int main(){int x=;}', /表达式/);
  rejects('int main(){puts("a\nb");}', /结束引号/);
  rejects('int main(){int x=1 return 0;}', /需要 `;`/);
  rejects('int main(){', /缺少/);
  rejects('int main(){unknown();return 0;}', /未定义函数/);
  rejects('int f(int a){return a;}int main(){f();return 0;}');
  rejects('int main(){break;}', /循环内/);
  rejects('int main(){continue;}', /循环内/);
  rejects('int main(){int a[2]={1,2,3};}', /元素过多/);
  rejects('int main(){int a[2];a=3;}', /数组/);
  rejects('int main(){} trailing', /顶层/);
});
test('execution collects more than 64 KiB of output after main', async () => {
  const line = '0123456789abcdefghijklmnopqrstuvwxyz';
  const result = await run(`int main(){for(int i=0;i<2048;++i)puts("${line}");return 17;}`);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.exitCode, 17);
  assert.equal(result.output, `${line}\n`.repeat(2048));
});
test('invalid language requests leave previously returned Wasm intact', async () => {
  const prefix = '#include <stdio.h>\n';
  const first = compile(prefix + 'int main(){puts("first");}', 'c');
  const invalidLanguages: unknown[] = [undefined, 'rust', 0];
  for (const language of invalidLanguages) {
    const result = compile('int main(){return 0;}', language as Language, 'zh-CN');
    assert.equal(result.ok, false);
    assert.equal(result.diagnostic.line, 1);
    assert.equal(result.diagnostic.column, 1);
    assert.match(result.diagnostic.message, /未知编译语言/);
  }
  const next = compile(prefix + 'int main(){puts("different module");puts("second line");}', 'c');
  for (const [result, expected] of [[next, 'different module\nsecond line\n'], [first, 'first\n']] as const) {
    assert.equal(result.ok, true, result.ok ? '' : result.diagnostic.message);
    const execution = await execute(result.bytes);
    assert.equal(execution.ok, true, execution.error ?? '');
    assert.equal(execution.output, expected);
  }
});
test('raw compiler ABI replaces an invalid language diagnostic on retry', async () => {
  // The TypeScript adapter rejects invalid language IDs before calling Wasm.
  const { instance } = await WebAssembly.instantiate(compilerWasm);
  const { memory, allocate, release, compile, output_ptr, output_len } = instance.exports as {
    memory: WebAssembly.Memory;
    allocate: (length: number) => number;
    release: (pointer: number, length: number) => void;
    compile: (pointer: number, length: number, language: number) => number;
    output_ptr: () => number;
    output_len: () => number;
  };
  const source = new TextEncoder().encode('int main(){return 0;}');
  const pointer = allocate(source.length);
  const output = () => new Uint8Array(memory.buffer, output_ptr(), output_len());
  try {
    new Uint8Array(memory.buffer, pointer, source.length).set(source);
    assert.equal(compile(pointer, source.length, 2), 1);
    const diagnostic = JSON.parse(new TextDecoder().decode(output()));
    assert.match(diagnostic.message, /Unknown compilation language/);
    assert.equal(compile(pointer, source.length, 0), 0);
    assert.equal(WebAssembly.validate(output()), true);
  } finally {
    release(pointer, source.length);
  }
});
test('compilation rejects incomplete bodies that symbol queries can recover', () => {
  for (const [source, language] of [
    ['/* 😀 */ int main(void) {\n float value = .5f;\n double output = (double)value;\n sizeof(value++);\n', 'c'],
    ['int main(){const int *value=nullptr;value;return 0;', 'cpp'],
  ] as const) {
    const result = compile(source, language);
    assert.equal(result.ok, false, language);
  }
});
