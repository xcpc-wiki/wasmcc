import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';
import type { Language } from '../web/types.ts';

const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));
const headers = '#include <stdio.h>\n#include <stdarg.h>\n';

async function output(language: Language, source: string, expected: string, input = '') {
  const compiled = compile(headers + source, language);
  assert.equal(compiled.ok, true, compiled.ok ? '' : JSON.stringify(compiled.diagnostic));
  const result = await execute(compiled.bytes, input);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.output, expected);
  assert.equal(result.exitCode, 0);
}

const scanWrapper = `int scan_values(const char *format,...){
  va_list ap;
  va_start(ap,format);
  int count=vscanf(format,ap);
  va_end(ap);
  return count;
}`;

const languages = ['c', 'cpp'] as const;

test('C/C++ variadic calls preserve promotions, typed pointers and nested cursors', async () => {
  const source = `int inspect(int depth,...){
    va_list ap;
    va_start(ap,depth);
    if(depth==0){va_end(ap);return 0;}
    int first=va_arg(ap,int);
    double fraction=va_arg(ap,double);
    int *value=va_arg(ap,int*);
    const char *word=va_arg(ap,const char*);
    int child=inspect(depth-1,first,fraction,value,word,9);
    *value+=first+child;
    int last=va_arg(ap,int);
    va_end(ap);
    printf("%d:%.2f:%s:%d:%d\\n",depth,fraction,word,*value,last);
    return last;
  }
  int main(){
    char small=5;float fraction=1.25f;int value=7;const char *word="cat";
    inspect(0);
    inspect(2,small,fraction,&value,word,2);
  }`;
  for (const language of languages) {
    await output(language, source, '1:1.25:cat:12:9\n2:1.25:cat:26:2\n');
  }
});

test('C/C++ printf and vprintf use runtime formats and independent va_list copies', async () => {
  const source = `int repeat(const char *format,...){
    va_list ap,copy;
    va_start(ap,format);
    int prefix=va_arg(ap,int);
    va_copy(copy,ap);
    printf("%d:",prefix);
    int first=vprintf(format,ap);
    va_end(ap);
    putchar('|');
    int second=vprintf(format,copy);
    va_end(copy);
    return first+second;
  }
  int main(){
    const char *format;
    if(getchar()=='x')format="[%d:%.1f:%s]";
    else format="%d %.1f %s";
    int calls=0;
    printf(format,7,2.5,"ok",++calls);
    int count=repeat(format,3,7,2.5,"ok");
    printf(":%d:%d",count,calls);
  }`;
  for (const language of languages) {
    await output(language, source, '[7:2.5:ok]3:[7:2.5:ok]|[7:2.5:ok]:20:1', 'x');
  }
});

test('C/C++ scanf and vscanf preserve destinations and cursor state on partial input', async () => {
  const source = `${scanWrapper}
  int main(){
    const char *format;
    if(getchar()=='c')format="%d,%lf,%c";
    else format="%d %lf %c";
    int value=99,untouched=88;
    double fraction=0.0;
    char letters[3]={'L','?','R'};
    int count=scan_values(format,&value,&fraction,&letters[1]);
    int partial=scan_values("%d%d",&value,&untouched);
    if(getchar()=='!')format="%c";
    int next=scanf(format,&letters[0]);
    int eof=scan_values("%d",&value);
    printf("%d:%d:%.1f:%c%c%c:%d:%d:%d:%d",count,value,fraction,
      letters[0],letters[1],letters[2],partial,untouched,next,eof);
  }`;
  for (const language of languages) {
    await output(language, source, '3:4:1.5:AQR:1:88:1:-1', 'c7,1.5,Q4!A');
  }
});

test('C/C++ promote narrow variadic arguments while preserving long and long long widths', async () => {
  const source = `void inspect(int tag,...){
    va_list ap;
    va_start(ap,tag);
    int truth=va_arg(ap,int);
    double fraction=va_arg(ap,double);
    long wide=va_arg(ap,long);
    const char *word=va_arg(ap,const char*);
    long long exact=va_arg(ap,long long);
    int small=va_arg(ap,int);
    int big=va_arg(ap,int);
    va_end(ap);
    printf("%d:%.0f:%ld:%s:%lld:%d:%d",truth,fraction,wide,word,exact,small,big);
  }
  int main(){
    TRUTH_TYPE truth=1;
    float fraction=16777217.0f;
    long wide=-2147483647L;
    long long exact=9007199254740993LL;
    short small=-30000;
    unsigned short big=65000;
    const char *word="wide";
    inspect(0,truth,fraction,wide,word,exact,small,big);
    return 0;
  }`;
  for (const language of languages) {
    await output(language, source.replace('TRUTH_TYPE', language === 'cpp' ? 'bool' : '_Bool'),
      '1:16777216:-2147483647:wide:9007199254740993:-30000:65000');
  }
});

test('C++ va_arg evaluates an indexed va_list lvalue exactly once', async () => {
  await output('cpp', `void inspect(int tag,...){
    va_list cursors[2];
    va_start(cursors[0],tag);
    va_copy(cursors[1],cursors[0]);
    int index=0;
    int first=va_arg(cursors[index++],int);
    int copied=va_arg(cursors[index++],int);
    int next=va_arg(cursors[0],int);
    int copyNext=va_arg(cursors[1],int);
    va_end(cursors[0]);
    va_end(cursors[1]);
    printf("%d:%d:%d:%d:%d",index,first,copied,next,copyNext);
  }
  int main(){inspect(0,4,9);return 0;}`, '2:4:4:9:9');
});

test('C/C++ reject invalid variadic declarations, calls and cursor operations', () => {
  for (const language of languages) {
    for (const source of [
      'int inspect(const char *format,...){return 0;}int main(){inspect();}',
      'int inspect(const char *format,...){return 0;}int main(){inspect(42);}',
      'int bad(int n){va_list ap;va_start(ap,n);return 0;}',
      'int bad(int n,...){int ap;va_start(ap,n);return 0;}',
      'int bad(int n,...){va_list ap;va_start(ap,n);return va_arg(3,int);}',
      'int bad(int n,...){va_list ap;va_start(ap,n);va_copy(3,ap);return 0;}',
      'int bad(int n,...){va_end(0);return 0;}',
      'int bad(int n,...){va_list ap;va_start(ap,n);va_arg(ap,void);return 0;}',
    ]) {
      const result = compile(headers + source + (source.includes('int main') ? '' : '\nint main(){}'), language);
      assert.equal(result.ok, false, `${language}: ${source}`);
    }
  }
});

test('C++ cstdarg exposes qualified va_list for forwarding', async () => {
  await output('cpp', `#include <cstdarg>
  int forward(const char *format,...){
    std::va_list ap;
    va_start(ap,format);
    int count=vprintf(format,ap);
    va_end(ap);
    return count;
  }
  int main(){int count=forward("%d:%s",7,"ok");printf(":%d",count);return 0;}`, '7:ok:4');
});
