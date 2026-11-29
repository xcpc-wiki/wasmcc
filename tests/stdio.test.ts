import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';
import type { Language } from '../web/types.ts';

const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));
const languages = ['c', 'cpp'] as const;

function program(source: string, language: Language = 'cpp') {
  const result = compile('#include <stdio.h>\n' + source, language);
  assert.equal(result.ok, true, result.ok ? '' : JSON.stringify(result.diagnostic));
  return result.bytes;
}

async function output(source: string, expected: string, input = '') {
  const result = await execute(program(source), input);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.output, expected);
}

const floatInput = () => program(`#include <string.h>
int main(){
  double value=7.0;
  int count=scanf("%lf",&value);
  unsigned long long bits;
  memcpy(&bits,&value,sizeof(bits));
  printf("%d %llu %d",count,bits,getchar());
}`);

function bits(value: number) {
  const data = new DataView(new ArrayBuffer(8));
  data.setFloat64(0, value, true);
  return data.getBigUint64(0, true);
}

async function scanned(bytes: Parameters<typeof execute>[0], input: string, value: number, next = -1, count = 1) {
  const result = await execute(bytes, input);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.output, `${count} ${bits(value)} ${next}`, input.slice(0, 100));
}

test('Wasm stdio formats binary64 extremes and decimal carries', async () => {
  await output(`int main(){
    printf("%.17e\\n%.17e\\n%.0f\\n",
      4.9406564584124654e-324,2.2250738585072014e-308,1.7976931348623157e308);
    printf("[%.1g][%.1g][%.0f][%.100f]",9.5,0.00009999,-0.1,0.0);
  }`, `${Number.MIN_VALUE.toExponential(17)}\n${(2 ** -1022).toExponential(17)}\n${BigInt(Number.MAX_VALUE)}\n[1e+01][0.0001][-0][0.${'0'.repeat(100)}]`);
});

test('floating output preserves exact digits, padding and exponent with large precision', async () => {
  const source = `int main(){
    double tiny=4.9406564584124654e-324;
    printf("[%.1500f][%01510.1500e][%.2147483647g]",tiny,-1.25,1.25);
  }`;
  const exact = (5n ** 1074n).toString().padStart(1074, '0');
  const zeros = '0'.repeat(1498);
  for (const language of languages) {
    const result = await execute(program(source, language));
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, `[0.${exact}${'0'.repeat(426)}][-0001.25${zeros}e+00][1.25]`);
  }
});

test('decimal scanf rounds across IEEE boundaries and preserves the input cursor', async () => {
  const bytes = floatInput();
  for (const input of [
    '0', '-0', '0.1', '9007199254740993',
    '4.9406564584124654e-324', '2.4703282292062327e-324', '2.4703282292062328e-324',
    '2.2250738585072014e-308', '1.7976931348623157e308',
  ]) await scanned(bytes, input, Number(input));

  const midpoint = '1.00000000000000011102230246251565404236316680908203125';
  await scanned(bytes, midpoint, 1);
  await scanned(bytes, midpoint + '0'.repeat(2000) + '1', 1 + Number.EPSILON);
  await scanned(bytes, '1.00000000000000011102230246251565404236316680908203124' + '9'.repeat(2000), 1);
  await scanned(bytes, '1' + '0'.repeat(3000) + 'e-3000', 1);
  await scanned(bytes, '9'.repeat(3000) + 'e-3000', 1);

  await scanned(bytes, 'x', 7, 120, 0);
  await scanned(bytes, '1.25X', 1.25, 88);
  await scanned(bytes, '', 7, -1, -1);
});

test('stdio shares its cursor across bounded strings, characters and integer widths', async () => {
  await output(`int main(){
    char text[4],c;
    int count=scanf("%2s%c",text,&c);
    printf("%d:%s:%c:%c",count,text,c,getchar());
  }`, '2:ab:c:d', 'abcd');
  await output(`int main(){
    unsigned int small;long long signedValue;unsigned long long wide;
    scanf("%u %lld %llu",&small,&signedValue,&wide);
    printf("%u %lld %llu %c",small,signedValue,wide,getchar());
  }`, '4294967295 -9223372036854775808 18446744073709551615 X', '4294967295 -9223372036854775808 18446744073709551615X');
});

test('stdio scans and prints hexadecimal integers with standard flags and widths', async () => {
  const source = `int main(){
    unsigned int first=0, second=0;
    unsigned long long wide=0;
    char tail='?';
    int read=scanf("%4x%2X%llx%c",&first,&second,&wide,&tail);
    printf("%d|%#08x|%#.0X|%#-8X|%llX|%c|%#0*.*x",read,first,0u,second,wide,tail,8,4,first);
  }`;
  for (const language of languages) {
    const result = await execute(program(source, language), '0x2aFF 0x123456789abcdefZ');
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, '4|0x00002a||0XFF    |123456789ABCDEF|Z|  0x002a');
  }
});

test('short, char and long format lengths do not overwrite neighboring objects', async () => {
  const source = `int main(){
    signed char tiny[3]={11,0,13};
    unsigned short middle[3]={21,0,23};
    short small=0;long wide[3]={31,0,33};
    unsigned long hex=0;long long exact=0;
    int count=scanf("%hhd %hx %hd %ld %lx %lld",
      &tiny[1],&middle[1],&small,&wide[1],&hex,&exact);
    printf("%d:%hhd,%hhd,%hhd:%hu,%hx,%hu:%hd:%ld,%ld,%ld:%lx:%lld",
      count,tiny[0],tiny[1],tiny[2],middle[0],middle[1],middle[2],small,
      wide[0],wide[1],wide[2],hex,exact);
  }`;
  for (const language of languages) {
    const result = await execute(program(source, language), '-123 fffe -31234 -2147483648 fffffffe 9007199254740993');
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, '6:11,-123,13:21,fffe,23:-31234:31,-2147483648,33:fffffffe:9007199254740993');
  }
});

test('scanf rounds binary32 directly instead of double rounding through binary64', async () => {
  const source = `int main(){
    float above=0, tie=0;
    double wide=0;
    int count=scanf("%f %f %lf",&above,&tie,&wide);
    printf("%d:%d:%d:%d",count,
      above==1.00000011920928955078125, tie==1, wide>1);
  }`;
  const midpoint = '1.000000059604644775390625';
  for (const language of languages) {
    const result = await execute(program(source, language), `${midpoint}0001 ${midpoint} ${midpoint}`);
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, '3:1:1:1');
  }
});

test('byte I/O reports an incompatible stream without terminating', async () => {
  const source = `int main(){
    char byte='x';
    size_t written=fwrite(&byte,1,1,stdin);
    size_t read=fread(&byte,1,1,stdout);
    printf("%u:%u:%c:%c",written,read,byte,getchar());
  }`;
  for (const language of languages) {
    const result = await execute(program(source, language), 'y');
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, '0:0:x:y');
  }
});

test('formatted and bulk writes retain the selected output stream', async () => {
  const source = `int forward(int stream,const char *format,...){
    va_list args;va_start(args,format);int count=vfprintf(stream,format,args);va_end(args);return count;
  }
  int main(){
    printf("before:");
    int count=forward(stderr,"[%04d:%.1f]",7,2.5);
    fwrite("err",1,3,stderr);
    fprintf(stdout,"%d",count);
    fprintf(stderr,":%s","end");
  }`;
  for (const language of languages) {
    const result = await execute(program(source, language));
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, 'before:10');
    assert.equal(result.stderr, '[0007:2.5]err:end');
  }
});

test('stdio preserves raw byte counts instead of decoding strings inside the host', async () => {
  await output(`int main(){
    char raw[2]={(char)255,0};
    int first=printf("%.1s","中");printf(":%d ",first);
    int second=printf("%s",raw);printf(":%d",second);
  }`, '�:1 �:1');
});

test('fwrite appends a bulk write larger than 64 KiB to stdout', async () => {
  const input = 'abcdefghij'.repeat(7000);
  await output(`int main(){
    char data[70000];
    size_t count=fread(data,2,35000,stdin);
    puts("before");
    unsigned int written=fwrite(data,2,count,stdout);
    printf(":%u",written);
  }`, `before\n${input}:35000`, input);
});

test('C/C++ stdio converts fixed parameters and preserves the shared input cursor', async () => {
  const source = `int main(){
    char text[3]="ok",word[3];char *pointer=text;
    int count=printf("%d:%s ",7,pointer);
    int first=putchar(65.75);
    int second=putchar_unlocked(322);
    int ordinary=getchar();
    int unlocked=getchar_unlocked();
    int value;double fraction;
    int scanned=scanf("%d %lf %2s",&value,&fraction,word);
    int next=getchar();
    int eof=scanf("%d",&value);
    int unlocked_eof=getchar_unlocked();
    printf(":%d:%d:%d:%d:%d:%d:%d:%.1f:%s:%d:%d:%d",count,first,second,ordinary,
      unlocked,scanned,value,fraction,word,next,eof,unlocked_eof);
  }`;
  for (const language of languages) {
    const result = await execute(program(source, language), 'XY7 1.5 hi!');
    assert.equal(result.ok, true, result.error ?? '');
    assert.equal(result.output, '7:ok AB:5:65:66:88:89:3:7:1.5:hi:33:-1:-1', language);
    assert.equal(result.exitCode, 0);
  }
});

test('C/C++ stdio rejects wrong arity or incompatible fixed arguments', () => {
  for (const language of languages) {
    for (const call of [
      'getchar(1)', 'putchar()', 'putchar(65,66)', 'puts(42)', 'putchar("x")',
      'printf()', 'printf(42)', 'scanf(42)', 'vprintf("%d")', 'vscanf("%d",0)',
    ]) {
      const result = compile(`#include <stdio.h>\nint main(){${call};}`, language);
      assert.equal(result.ok, false, `${language}: ${call}`);
    }
  }
});

test('C++ namespace and class members do not conflict with global stdio names', async () => {
  await output(`namespace User{int printf(int value){return value+2;}}
    struct Printer{
      int puts(int value){return value+1;}
      static int getchar(){return 8;}
    };
    int main(){Printer printer;
      printf("%d %d %d",User::printf(4),printer.puts(4),Printer::getchar());
    }`, '6 5 8');
});

test('C++ stdio function pointers retain native unlocked input and output', async () => {
  await output(`int main(){
    int (*read)()=getchar_unlocked;
    int (*write)(int)=putchar_unlocked;
    int value=read();
    int written=write(value);
    printf("[%d]",written);
    return 0;
  }`, 'A[65]', 'A');
});
