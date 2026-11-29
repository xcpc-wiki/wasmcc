import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';

const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));
const headers = '#include <bits/stdc++.h>\n';

async function output(source: string, expected: string) {
  const compiled = compile(headers + source, 'cpp');
  assert.equal(compiled.ok, true, compiled.ok ? '' : JSON.stringify(compiled.diagnostic));
  const execution = await execute(compiled.bytes);
  assert.equal(execution.ok, true, execution.error ?? '');
  assert.equal(execution.exitCode, 0);
  assert.equal(execution.output, expected);
}

function rejects(source: string) {
  const compiled = compile(headers + source, 'cpp');
  assert.equal(compiled.ok, false, source);
  const { line, column } = compiled.diagnostic;
  assert.ok(line !== undefined && column !== undefined && line >= 1 && column >= 1);
}

test('qualified standard names and templates coexist with shadowing user names', async () => {
  await output(`struct vector{int value=17;};
    struct string{int value;string(int x):value(x){}};
    struct ostream{int operator<<(double value){return 19;}};
    int cout=3;
    namespace App{void run(){
      ::std::vector<::vector> values(2);
      ::std::optional<::vector> other;other=::vector();
      int a[3]={3,1,2};::std::sort(a,a+3);
      ::std::string word="ok";string own(13);ostream stream;
      ::std::cout<<word<<':'<<a[0]<<':'<<values[0].value<<':'<<values[1].value
        <<':'<<other.value().value<<':'<<own.value;
      printf(":%d:%d",cout<<1,stream<<1.5);
    }}
    int main(){App::run();}`, 'ok:1:17:17:17:13:6:19');
});

test('standard-only names are unavailable globally without an import', () => {
  for (const source of [
    'int main(){vector<int> values;return 0;}',
    'int main(){return max(2,3);}',
    'int main(){cout<<7;return 0;}',
    'int main(){function<int(int)> callback;return 0;}',
  ]) rejects(source);
});

test('qualified standard lookup never falls back to a user global', () => {
  rejects('int secret(){return 7;}int main(){return std::secret();}');
  rejects('struct Secret{int value;};int main(){std::Secret value;return 0;}');
});

test('global qualification bypasses namespace imports and local shadowing', async () => {
  await output(`using namespace std;
    int max(int a,int b){return 99;}
    namespace App{int max(int a,int b){return 77;}
      int run(){return ::max(1,2)+max(1,2)+::std::max(1,2);}
    }
    int main(){
      printf("%d:%d:",max(2,3),App::run());
      {int max=7;int cout=3;printf("%d:%d:%d",max,cout<<1,std::max(2,4));}
    }`, '99:178:7:6:4');
});

test('using declarations import complete overload sets at global and local scope', async () => {
  await output(`namespace Local{int run(){
      using std::vector;using std::max;
      vector<int> values{4};
      {using namespace std;cout<<max(values[0],7);}
      return max(values[0],5);
    }}
    using std::vector;using std::sort;using std::max;using std::cout;
    int main(){int local=Local::run();vector<int> values{4,1};sort(values.begin(),values.end());
      cout<<':'<<local<<':'<<values[0]<<':'<<max(2,3)<<':'<<max(1.25,2.5);
    }`, '7:5:1:3:2.5');
});

test('using imports do not leak out of their lexical scope or before declaration', () => {
  for (const source of [
    'int main(){{using namespace std;vector<int> good;}vector<int> bad;return 0;}',
    'int first(){using std::vector;vector<int> good;return 0;}int second(){vector<int> bad;return 0;}int main(){return 0;}',
    'int before(){vector<int> bad;return 0;}using namespace std;int main(){return 0;}',
    'namespace App{using namespace std;int f(){vector<int> values;return 0;}}int main(){vector<int> bad;return 0;}',
  ]) rejects(source);
});

test('ambiguous namespace imports are rejected rather than chosen by order', () => {
  rejects('namespace A{int pick(){return 1;}}namespace B{int pick(){return 2;}}using namespace A;using namespace B;int main(){return pick();}');
  rejects('namespace A{struct Value{int x;};}namespace B{struct Value{int x;};}using namespace A;using namespace B;int main(){Value value;return 0;}');
});

test('std qualified templates closures tuple helpers and ADL preserve behavior', async () => {
  await output(`namespace App{struct Value{int value;};
      std::ostream& operator<<(std::ostream &out,const Value &value){return out<<value.value;}
    }
    int main(){
      std::function<int(int)> twice=[](int value){return value*2;};
      std::tuple<int,int,int> values(1,2,3);
      App::Value value;value.value=twice(std::get<2>(values));
      std::cout<<value<<':'<<std::fixed<<std::setprecision(1)<<1.25;
    }`, '6:1.2');
});

test('declaration-site lookup survives calls and implicit construction in other scopes', async () => {
  await output(`namespace First{int pick(){return 7;}}
    namespace Second{int pick(){return 99;}}
    using namespace First;
    int value(){return pick();}
    namespace App{
      int pick(){return 11;}
      struct Box{int number=pick();};
      using namespace Second;
      int run(){Box box;return value()+box.number;}
    }
    int main(){printf("%d",App::run());}`, '18');
});

test('namespace-only reexports participate in qualified and imported lookup', async () => {
  await output(`namespace Bridge{using namespace std;}
    namespace Client{using namespace Bridge;
      int run(){vector<int> values{4};return max(values[0],7);}
    }
    int main(){Bridge::vector<int> values{3};printf("%d:%d",Bridge::max(values[0],5),Client::run());}`, '5:7');
});

test('algorithm alone supplies list extrema with by-value results and comparators', async () => {
  const compiled = compile(`#include <algorithm>
    struct Item {
      int key, id;
      Item(int key=0,int id=0):key(key),id(id){}
      bool operator<(const Item &other) const {return key<other.key;}
    };
    int comparisons=0;
    struct Reverse {
      int local=0;
      bool operator()(const Item &a,const Item &b) {
        ++local;++comparisons;return a.key>b.key;
      }
    };
    int main(){
      auto values={Item(7,1),Item(7,2),Item(2,3)};
      auto largest=std::max(values);
      Reverse compare;
      auto reversedMax=std::max<Item>({Item(7,1),Item(2,3)},compare);
      auto reversedMin=std::min(values,compare);
      if(largest.id!=1 || reversedMax.id!=3 || reversedMin.id!=1 ||
         compare.local!=0 || comparisons!=3) return 1;
      largest.id=9;
      if(std::max(values).id!=1) return 2;
      int n=0;
      if(std::min({++n,++n,++n})!=1 || n!=3) return 3;
      return std::max<int>({3})!=3 || std::max<long long>({2,4ll})!=4 ||
             std::max(2,3)!=3 || std::min({9,5},[](int a,int b){return a>b;})!=9;
    }`, 'cpp');
  assert.equal(compiled.ok, true, compiled.ok ? '' : JSON.stringify(compiled.diagnostic));
  const execution = await execute(compiled.bytes);
  assert.equal(execution.ok, true, execution.error ?? '');
  assert.equal(execution.exitCode, 0);
});

test('list extrema use normal overload ranking, imports, and ADL', async () => {
  await output(`using std::max;
    int max(std::initializer_list<double> values){return 40+values.size();}
    int max(int a,int b){return 99;}
    namespace App {
      struct Value { int number; };
      int max(const std::initializer_list<Value> &values){return values.begin()->number;}
    }
    template<class T> T first(const std::initializer_list<T> &values){return *values.begin();}
    int main(){
      printf("%d:%d:%d:",max({1,5}),max({1.0,2.0}),max(1,2));
      std::initializer_list<App::Value> values{{7},{8}};
      printf("%d:%d",max(values),first({3,2}));
    }`, '5:42:99:7:3');
  rejects('int main(){return std::max({1,2.0});}');
  rejects('int main(){return std::min({});}');
});
