import test from 'node:test';
import assert from 'node:assert/strict';
import { execute } from '../web/runtime.ts';
import { compile, header, output, run } from './cpp-helpers.ts';

test('printf pads 64-bit integers and floats without losing signs or precision', async () => {
  await output(`int main(){
    printf("[%022lld][%022llu][%08.2f][%-08.2f][%08.2e]",
      -9007199254740993LL,18446744073709551615ULL,-1.25,1.25,1.25);
  }`, '[-000009007199254740993][0018446744073709551615][-0001.25][1.25    ][1.25e+00]');
});
test('floating negation preserves signed zero in arithmetic and padded output', async () => {
  await output(`int main(){
    double zero=0.0, negative=-zero;
    printf("[%08.2f][%-8.2f][%d][%d]",negative,negative,
      (int)(__builtin_f64_bits(negative)>>63),(int)(__builtin_f64_bits(-negative)>>63));
  }`, '[-0000.00][-0.00   ][1][0]');
});
test('stream formatting survives calls and resets on each Wasm instance', async () => {
  const result = compile(header + `void configure(int digits){cout<<fixed<<setprecision(digits);}
    void print(){cout<<1.25;}
    int main(){cout<<1.25<<' ';configure(3);print();cout<<' '<<2.0;
      cout<<setprecision(1);cout<<' ';print();}`, 'cpp');
  assert.equal(result.ok, true, result.ok ? '' : JSON.stringify(result.diagnostic));
  for (let i = 0; i < 2; i++) {
    const execution = await execute(result.bytes);
    assert.equal(execution.ok, true, execution.error ?? '');
    assert.equal(execution.output, '1.25 1.250 2.000 1.2');
  }
});
test('runtime precision and insertion operands evaluate once in output order', async () => {
  const result = compile(header + `int calls=0;
    int precision(){cout<<'P';++calls;return 3;}
    double value(){cout<<'V';cout<<setprecision(1);return 2.25;}
    int main(){int digits=101;cin>>digits;
      cout<<'A'<<fixed<<setprecision(precision())<<1.25<<' '<<value()<<' '<<calls<<endl;
      cout<<setprecision(digits++)<<1.0<<' '<<digits;}`, 'cpp');
  assert.equal(result.ok, true, result.ok ? '' : JSON.stringify(result.diagnostic));
  const prefix = 'AP1.250 V2.2 1\n';
  for (const digits of [101, 1500]) {
    const execution = await execute(result.bytes, String(digits));
    assert.equal(execution.ok, true, execution.error ?? '');
    assert.equal(execution.output, `${prefix}1.${'0'.repeat(digits)} ${digits + 1}`);
    assert.equal(execution.exitCode, 0);
  }
});
test('fixed scientific and defaultfloat transitions retain runtime precision', async () => {
  await output(`int main(){int digits=3;cout<<fixed<<setprecision(digits)<<12.5<<' ';
      cout<<scientific;cout<<12.5<<' ';cout<<defaultfloat<<12.5<<' '<<12345.0<<' '<<0.000012345;
      cout<<' '<<scientific<<setprecision(2)<<1.25;
      cout<<' '<<fixed<<setprecision(0)<<2.25<<' '<<defaultfloat<<12.5;}`,
    '12.500 1.250e+01 12.5 1.23e+04 1.23e-05 1.25e+00 2 1e+01');
});
test('stdout and stderr keep their destination and formatting through a redirecting manipulator', async () => {
  const result = await run(`struct Sample{double value;};
    ostream& operator<<(ostream& out,const Sample& item){out<<item.value;return out;}
    ostream& mark(ostream& out){out<<'!'<<Sample{3.5}<<':';return cerr;}
    int main(){cout<<fixed<<setprecision(2)<<Sample{1.25}<<' ';
      cerr<<Sample{1.25}<<' '<<scientific<<setprecision(1)<<Sample{2.5}<<' ';
      ostream& out=cout;ostream& (*finish)(ostream&)=mark;
      out<<Sample{2.5}<<finish<<Sample{1.5}<<endl;
      cout<<Sample{2.5}<<' ';cerr<<Sample{2.5}<<' '<<123LL<<' '<<__int128_t(42)<<' '<<"end";}`);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.output, '1.25 2.50!3.50:2.50 ');
  assert.equal(result.stderr, '1.25 2.5e+00 1.5e+00\n2.5e+00 123 42 end');
});
test('string extraction, sorting and copying survive later input exhaustion', async () => {
  await output(`int main(){
    string s;cin>>s;sort(s.begin(),s.end());string t=s;t[0]='z';s.push_back('!');
    int sum=0,x;while(cin>>x)sum+=x;
    cout<<s<<' '<<t.substr(0,2)<<' '<<s.find('b')<<' '<<sum;
  }`, 'abc! zb 1 6', 'cba 1 2 3');
});

test('stream insertion and extraction use the actual float, short and long types', async () => {
  await output(`int main(){
    short small;unsigned short count;long total;unsigned long bits;
    float single;double wide;unsigned char mark;
    cin>>small>>count>>total>>bits>>single>>wide>>mark;
    cout<<small<<' '<<count<<' '<<total<<' '<<bits<<' '
      <<fixed<<setprecision(0)<<single<<' '<<wide<<' '<<mark;
  }`, '-32000 65000 -2147483647 4294967295 16777216 16777217 Z',
  '-32000 65000 -2147483647 4294967295 16777217 16777217 Z');
});

test('integer extraction distinguishes conversion failure from EOF', async () => {
  const result = compile(header + `int &destination(int &value, int &calls){++calls;return value;}
    int main(){
      bool flag=false;
      int first=0, value=7, later=9, calls=0;
      istream& in=cin>>flag>>first;
      in>>value>>destination(later,calls);
      int next=getchar();
      cout<<flag<<':'<<first<<':'<<value<<':'<<later<<':'<<calls<<':'<<!in<<':';
      if(next==EOF)cout<<"EOF";else cout<<char(next);
    }`, 'cpp');
  assert.equal(result.ok, true, result.ok ? '' : JSON.stringify(result.diagnostic));
  for (const [suffix, expected] of [
    ['x 42', '0:9:1:1:x'],
    ['+x', '0:9:1:1:x'],
    ['-', '0:9:1:1:EOF'],
    ['\t\r\n', '7:9:1:1:EOF'],
    ['2147483648!', '2147483647:9:1:1:!'],
    ['-184467440737095516161!', '-2147483648:9:1:1:!'],
    ['+2147483647 42!', '2147483647:42:1:0:!'],
    ['-2147483648 42!', '-2147483648:42:1:0:!'],
  ]) {
    const execution = await execute(result.bytes, `1 3 ${suffix}`);
    assert.equal(execution.ok, true, execution.error ?? '');
    assert.equal(execution.output, `1:3:${expected}`, suffix);
    assert.equal(execution.exitCode, 0);
  }
});
test('C++ header limits, tuple ordering and user stream operators execute in Wasm', async () => {
  await output(`struct X{int value;};istream&operator>>(istream&is,X&x){is>>x.value;return is;}
    ostream&operator<<(ostream&os,const X&x){os<<x.value;return os;}
    int main(){X x;cin>>x;cout<<x<<' '<<numeric_limits<int>::max()<<' '<<numeric_limits<unsigned long long>::max()<<' ';
      priority_queue<tuple<int,int,int>,vector<tuple<int,int,int>>,greater<tuple<int,int,int>>>q;
      q.emplace(3,1,2);q.emplace(2,9,8);auto[a,b,c]=q.top();cout<<a<<b<<c;}`, '7 2147483647 18446744073709551615 298', '7');
});
test('numeric_limits follows the Wasm32 scalar representations', async () => {
  await output(`int main(){
    cout<<numeric_limits<short>::min()<<' '<<numeric_limits<unsigned short>::max()<<' '
      <<numeric_limits<long>::min()<<' '<<numeric_limits<unsigned long>::max()<<' '
      <<(numeric_limits<float>::max()==3.4028234663852886e38f)<<' '
      <<(numeric_limits<float>::min()==1.1754943508222875e-38f);
  }`, '-32768 65535 -2147483648 4294967295 1 1');
});
test('cin reads signed and unsigned 128-bit decimal limits in the header', async () => {
  await output(`int main(){__int128_t a;__uint128_t b;cin>>a>>b;cout<<a<<' '<<b;}`, '-170141183460469231731687303715884105728 340282366920938463463374607431768211455', '-170141183460469231731687303715884105728 340282366920938463463374607431768211455\n');
  await output(`int main(){__int128_t a;int n=0;while(cin>>a){++n;cout<<a<<' ';}cout<<n;}`, '0 123456789012345678901234567890 2', '0 +123456789012345678901234567890');
});
test('formatted C++ readers leave their first delimiter for getchar', async () => {
  await output(`int main(){
    string word;
    __int128_t signedValue;
    __uint128_t unsignedValue;
    cin>>word;
    int space=getchar();
    cin>>signedValue;
    int comma=getchar();
    cin>>unsignedValue;
    int bang=getchar();
    cout<<word<<':'<<space<<':'<<signedValue<<char(comma)<<unsignedValue<<char(bang);
  }`, 'word:9:-42,17!', ' word\t-42,+17!');
});
test('failed 128-bit extraction leaves the first nonnumeric byte unread', async () => {
  await output(`int main(){
    __int128_t value=42;
    cin>>value;
    cout<<!cin<<':'<<value<<':'<<char(getchar());
  }`, '1:42:x', ' +x');
});
test('long double C formats and floating suffixes execute through Wasm stdio', async () => {
  await output(`int main(){long double x;scanf("%Lf",&x);printf("%.2Lf",x+0.25L);}`, '1.75', '1.5');
});
test('stream and printf floating output use nearest-even decimal rounding', async () => {
  await output(`int main(){
    cout<<fixed<<setprecision(0)<<2.5<<' '<<3.5<<' '<<-2.5<<' ';
    cout<<setprecision(2)<<1.125<<' '<<1.375<<' '<<2.675<<' ';
    cout<<scientific<<setprecision(0)<<2.5<<' ';
    cout<<defaultfloat<<setprecision(1)<<2.5<<' ';
    printf("%.0f %.2f",2.5,1.125);
  }`, '2 4 -2 1.12 1.38 2.67 2e+00 2 2 1.12');
});
