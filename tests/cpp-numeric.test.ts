import test from 'node:test';
import assert from 'node:assert/strict';
import { output, run } from './cpp-helpers.ts';

test('C++ exact signed/unsigned 64-bit arithmetic, constants and floating output', async () => {
  await output(`int main(){long long x=9007199254740993LL;unsigned long long u=18446744073709551615ULL;cout<<x+2<<' '<<u<<' '<<u+1<<' '<<0x3f3f3f3f3f3f3f3f<<' '<<010<<' '<<fixed<<setprecision(2)<<abs(-1.25);}`, '9007199254740995 18446744073709551615 0 4557430888798830399 8 1.25');
  await output('int main(){cout<<100000.0;}', '100000');
});
test('C++ overloads distinguish wasm32 scalars from types with the same machine representation', async () => {
  await output(`int type(int) {return 1;}
    int type(long) {return 2;}
    int type(long unsigned int) {return 3;}
    int type(long long) {return 4;}
    int type(int short) {return 5;}
    int type(unsigned short) {return 6;}
    int type(float) {return 7;}
    int type(double) {return 8;}
    int promote(double) {return 9;}
    int promote(long) {return 0;}
    float increment(float value) {return value+1;}
    int main(){
      short a=-1;
      unsigned short b=65535;
      float (*call)(float)=increment;
      cout<<type(1)<<type(1L)<<type(1UL)<<type(1LL)<<type(a)<<type(b)
        <<type(1.f)<<type(1.)<<promote(1.f)<<' '
        <<type(a+b)<<type(-1L+1U)<<type(1L+1LL)<<type(1.f+1)<<' '
        <<sizeof(a)<<sizeof(1L)<<sizeof(1LL)<<sizeof(1.f)<<sizeof(1.)<<' '
        <<(call(16777216.f)==16777216.f)<<' '<<(short(3)==3);
    }`, '123456789 1347 24848 1 1');
});
test('math source routines and byte-copy utilities run natively', async () => {
  await output(`int main(){cout<<fixed<<setprecision(6)<<sqrt(2.0)<<' '<<log(2.0)<<' '<<exp(1.0)<<' '<<pow(2.0,-3.0)<<' '<<cos(0.0)<<' '<<sin(0.0)<<' '<<acos(0.0)<<' ';char a[8]="abc";char b[8];memcpy(b,a,4);cout<<strlen(b)<<strcmp(a,b)<<' '<<__builtin_popcount(15);}`, '1.414214 0.693147 2.718282 0.125000 1.000000 0.000000 1.570796 30 4');
});
test('128-bit arithmetic and output preserve signed and unsigned values', async () => {
  await output(`using i128=__int128_t;
    i128 gcdmul(i128 a,i128 b){return a*b+a/b+a%b;}
    void print(i128 x){if(x>=10)print(x/10);putchar((int)(x%10)+'0');}
    int main(){i128 a=9007199254740993LL,b=2;print(gcdmul(a,b));cout<<' ';print((i128(1)<<100)|(i128(7)<<64)|9);}`, '22517998136852483 1267650600357356610012670066697');
  await output(`using i128=__int128_t;using u128=unsigned __int128;
    int main(){i128 n=-(i128(1)<<100)+7;u128 u=(u128(1)<<127)+(u128(1)<<64)+9;
      cout<<n<<' '<<n/3<<' '<<n%3<<' '<<(n>>100)<<' ';
      cout<<u<<' '<<u/3<<' '<<u%3<<' '<<(u>>64)<<' '<<(bool)u<<' '<<sizeof(u);}`,
    '-1267650600228229401496703205369 -422550200076076467165567735123 0 -1 170141183460469231750134047789593657353 56713727820156410583378015929864552451 0 9223372036854775809 1 16');
});
test('128-bit arithmetic agrees with exact integers across word boundaries', async () => {
  const word = (1n << 64n) - 1n;
  const make = (n: bigint) => `((U(${n >> 64n}ULL) << 64) | U(${n & word}ULL))`;
  const lines = [], expected = [];
  let state = 123456789n;
  const rand = () => {
    state = BigInt.asUintN(128, state * 6364136223846793005n + 1442695040888963407n);
    return state;
  };
  for (let i = 0; i < 8; i++) {
    const a = rand(), b = rand() || 1n;
    lines.push(`{U a=${make(a)},b=${make(b)};cout<<a+b<<' '<<a-b<<' '<<a*b<<' '<<a/b<<' '<<a%b<<' ';}`);
    expected.push(BigInt.asUintN(128, a + b), BigInt.asUintN(128, a - b),
      BigInt.asUintN(128, a * b), a / b, a % b);

    const x = a >> 48n, y = (b >> 82n) || 1n;
    lines.push(`{I a=-I(${make(x)}),b=I(${make(y)});cout<<a+b<<' '<<a-b<<' '<<a*b<<' '<<a/b<<' '<<a%b<<' ';}`);
    expected.push(-x + y, -x - y, -x * y, -x / y, -x % y);
  }
  const r = await run(`using I=__int128_t;using U=__uint128_t;int main(){${lines.join('')}}`);
  assert.equal(r.ok,true,r.error ?? '');assert.equal(r.output,expected.join(' ')+' ');
  await output(`using I=__int128_t;using U=__uint128_t;int main(){
    I a=-7;U b=(U)a;cout<<b<<' '<<(I)b<<' '<<(a<b)<<' ';
    I n=(I(1)<<100)+5;I copy=n;vector<I>v{n};v[0]+=3;n+=7;
    cout<<copy<<' '<<v[0]<<' ';int x=0;x=copy;x+=copy;putchar(copy%10+48);
    cout<<' '<<x<<' '<<(bool)(I(1)<<100)<<' '<<(bool)I(0)<<' '<<max(copy,v[0]);}`,
    '340282366920938463463374607431768211449 -7 0 1267650600228229401496703205381 1267650600228229401496703205384 1 10 1 0 1267650600228229401496703205384');
});
test('wide integer boundary shifts and the signed minimum', async () => {
  const n=(1n<<100n)+(1n<<63n)+7n;
  const shifts=[0,1,31,32,63,64,65,100,127];
  const expected=shifts.flatMap(k=>[BigInt.asUintN(128,n<<BigInt(k)),n>>BigInt(k),(-n)>>BigInt(k)]).join(' ')+' ';
  const r=await run(`using I=__int128_t;using U=__uint128_t;int main(){I n=(I(1)<<100)+(I(1)<<63)+7;
    ${shifts.map(k=>`cout<<(U(n)<<${k})<<' '<<(n>>${k})<<' '<<((-n)>>${k})<<' ';`).join('')}}`);
  assert.equal(r.ok,true,r.error ?? '');assert.equal(r.output,expected);
  await output(`int main(){__int128_t half=__int128_t(1)<<126;__int128_t m=-half-half;
    __uint128_t largest=~__uint128_t(0);
    cout<<m<<' '<<m/2<<' '<<m%3<<' '<<(+m==m)<<' '<<largest/3;}`,
    `-170141183460469231731687303715884105728 -85070591730234615865843651857942052864 -2 1 ${((1n << 128n) - 1n) / 3n}`);
});
