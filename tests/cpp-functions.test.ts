import test from 'node:test';
import assert from 'node:assert/strict';
import { compile, output, rejects, run } from './cpp-helpers.ts';

test('the C++ entry point must return int', async () => {
  for (const source of [
    'double main(){return 0.5;}',
    'unsigned int main(){return 0;}',
    'int *main(){return nullptr;}',
    'auto main(){return 0;}',
  ]) rejects(source, /需要定义 int main/);
  assert.equal((await run('using Status=int; Status main(){return 23;}')).exitCode, 23);
});

test('function templates deduce types and honor explicit specializations and nested calls', async () => {
  await output(`template<class T>T twice(T x){return x+x;}
    template<>int twice<int>(int x){return x*3;}
    template<class T>T add(T a,T b){return twice<T>(a)+b;}
    int main(){cout<<twice(4)<<' '<<twice(1.25)<<' '<<add<long long>(2147483647,1)
      <<' '<<max<long long>(2147483647,1)+1;}`, '12 2.5 4294967295 2147483648');
});
test('function template specializations can call themselves recursively', async () => {
  await output(`template<class T> int count(T n){return n ? 1+count(n-1) : 0;}
    int main(){cout<<count(3);}`, '3');
});
test('lambda captures, generic comparators and statically bound recursive function', async () => {
  await output(`int main(){int x=7;auto value=[x]()mutable{return ++x;};auto ref=[&x](int n){x+=n;return x;};
    cout<<value()<<value()<<' '<<ref(2)<<' '<<x<<' ';
    vector<int>v{1,3,2};sort(v.begin(),v.end(),[](auto a,auto b){return a>b;});for(int a:v)cout<<a;
    function<int(int)> fact=[&](int n){return n<2?1:n*fact(n-1);};cout<<' '<<fact(6);}`, '89 9 9 321 720');
});
test('nested template deduction, defaults, CTAD and iterator aliases', async () => {
  await output(`template<class T,class Compare=less<T>>auto choose(const vector<T>&v){return Compare()(v[0],v[1]);}
    template<class C> typename C::value_type front(C& values){
      typename C::iterator it=values.begin();return *it;
    }
    template<class T>T total(T*first,T*last){T sum=0;while(first!=last)sum+=*first++;return sum;}
    int main(){vector a(2,vector<int>(3,7));a[1][2]=9;
      pair p(4,5);cout<<a[0][2]<<a[1][2]<<p.second<<' ';
      vector<int>v{2,3};vector<int>::iterator it=v.begin();cout<<*it<<choose(v)<<choose<int,greater<int>>(v)<<' ';
      using ll=long long;cout<<ll(100000)*100000<<' '<<total(v.data(),v.data()+v.size())<<' ';
      vector<pair<int,int>> nested{{7,9}};
      vector<pair<int,int>>::iterator first=nested.begin();
      cout<<first->first<<front(nested).second;}`, '795 210 10000000000 5 79');
});
test('deduction guides choose container ranges and can change the inferred type', async () => {
  await output(`namespace Local {
      template<class T> struct Box {T value; Box(T n):value(n){}};
      Box(int) -> Box<long long>;
      template<class T> Box(T) -> Box<T>;
    }
    int main(){
      int values[]={4,6,8};
      std::vector range(values,values+3);
      std::deque queue(values,values+2);
      std::span view(values,3);
      auto reverse=std::vector(range.rbegin(),range.rend());
      std::vector copy(range);
      Local::Box promoted(3);
      auto exact=Local::Box(1.5);
      promoted.value*=3000000000LL;
      cout<<range.size()<<queue[1]<<view[2]<<reverse[0]<<copy[0]
          <<' '<<promoted.value<<' '<<exact.value;
    }`, '36884 9000000000 1.5');
  rejects(`template<class T> struct Box {Box(int){}};
    int main(){Box a(1);}
    Box(int)->Box<int>;`, /没有匹配的推导指引/);
});
test('ordinary overloads, array structured bindings and inferred global arrays', async () => {
  await output(`int global[]={2,3};char text[]="abc";
    int pick(int x){return x+1;}long long pick(long long x){return x+2;}
    int pick(int*values,int i){return values[i];}
    int main(){array<int,3>a{4,5,6};auto [x,y,z]=a;auto &[u,v,w]=a;v=9;
      cout<<x<<y<<z<<a[1]<<' '<<pick(3)<<pick(3LL)<<pick(global,1)<<' '<<strlen(text);}`, '4569 453 3');
  rejects('int main(){int a[0]={1};}', /支持/);
  rejects('int main(){int a[-1]={1};}', /支持/);
});
test('member overloads preserve concrete return types in auto variables', async () => {
  const picker = 'struct Picker{int pick(int n=0){return n;}double pick(double n=0){return n+0.5;}};';
  await output(`${picker}int main(){Picker p;auto whole=p.pick(3);auto fraction=p.pick(2.0);cout<<whole<<' '<<fraction;}`, '3 2.5');
});
test('closure array value captures copy elements and closure copies remain independent', async () => {
  await output(`int main(){vector<int>a[2];a[0].push_back(3);a[1].push_back(4);int plain[2]={1,2};
    auto f=[a,plain]()mutable{a[0][0]++;return a[0][0]+a[1][0]+plain[1];};auto g=f;
    auto ref=[&plain](){return plain[1];};a[1][0]=9;plain[1]=7;
    cout<<f()<<' '<<f()<<' '<<g()<<' '<<a[0][0]<<a[1][0]<<' '<<ref();}`, '10 11 10 39 7');
});
test('auto function returns own closure value and rejects inconsistent return types', async () => {
  await output(`auto make(int n){return [n](int x){return n+x;};}int main(){auto f=make(3);cout<<f(4);}`, '7');
  rejects('auto f(int n){if(n)return 1;return 1.5;}int main(){cout<<f(1);}', /返回类型不一致/);
});
test('function pointers are native table values, can be selected, stored and passed', async () => {
  await output(`int add(int a,int b){return a+b;}int sub(int a,int b){return a-b;}
    int apply(int (*f)(int,int),int a,int b){return (*f)(a,b);}
    using Fn=int(*)(int,int);int (*callback)(int)=nullptr;
    int fact(int n){return n<2?1:n*callback(n-1);}
    int main(){int(*p)(int,int)=&sub;cout<<p(7,2)<<apply(add,3,4)<<' ';
      Fn q=true?add:sub;Fn selected=q;cout<<selected(8,2)<<' ';q=sub;cout<<q(4,3)<<' ';
      vector<Fn>v{add,sub};cout<<v[0](4,3)<<v[1](4,3)<<' ';
      cout<<(callback==nullptr);callback=fact;cout<<(callback!=nullptr)<<' '<<callback(6);}`, '57 10 1 71 11 720');
  await output(`long long f(long long x){return x+9007199254740993LL;}
    double g(double x){return x*1.5;}void show(int x){cout<<x;}
    int pick(int x){return x+1;}double pick(double x){return x+0.5;}
    int& bump(int& x){++x;return x;}using Ref=int&(*)(int&);
    int main(){auto p=f;double(*q)(double)=g;void(*v)(int)=show;
      double(*o)(double)=nullptr;o=pick;
      int x=3;Ref ref=bump;ref(x)=9;
      cout<<p(2)<<' '<<q(2.0)<<' ';v(7);cout<<' '<<o(1.0)<<' '<<x;}`, '9007199254740995 3 7 1.5 9');
  const stopped=await run(`int leaf(int x){cout<<x;exit(4);return 0;}int main(){int(*p)(int)=leaf;p(7);cout<<"bad";}`);
  assert.equal(stopped.ok,true,stopped.error ?? '');assert.equal(stopped.exitCode,4);assert.equal(stopped.output,'7');
});
test('template aliases instantiate types without leaking template state into main', async () => {
  await output(`template<class T>using V=vector<T>;
    template<class T,class U=T>using P=pair<T,U>;
    template<class T>struct Grid{V<T>items;Grid(int n):items(n,T(3)){}T get(){return items[1];}};
    int main(){V<int>v{2,5};P<int>p{3,7};Grid<int>g(2);auto a=V<int>(2,8);cout<<v[1]<<p.second<<g.get()<<a[0];}`, '5738');
});
test('lambda initialization runs once and nested captures preserve aliases', async () => {
  await output(`int main(){int n=0;auto f=[initial=++n,&alias=n](int k){
      auto g=[&](int extra){alias+=extra;return initial*10+alias;};return g(k);
    };int first=f(3),second=f(1);cout<<n<<' '<<first<<' '<<second;}`, '5 14 15');
});
test('namespace array references and default template bounds retain their shape', async () => {
  await output(`namespace Grid{
      using Matrix=long long[2][3];Matrix matrix,&alias=matrix;
      int start=0;int row=start;
      void write(long long value){alias[row++][2]=value;}
      template<class T>long long read(const T& values,int n){return values[n][2];}
    }
    template<int N=1<<2>struct Box{int data[N];Box(){data[N-1]=N;}};
    int main(){int alias=4;Grid::write(alias);Grid::write(9007199254740993LL);Box<> b;
      cout<<Grid::read(Grid::matrix,0)<<' '<<Grid::read(Grid::matrix,1)<<' '<<Grid::row<<' '<<b.data[3];}`,
    '4 9007199254740993 2 4');
});
test('stored capturing callbacks return independent class values after calls complete', async () => {
  await output(`struct Poly:vector<int>{using vector::vector;};
    struct Cache{function<Poly(int)>create;Poly get(int n){return create(n);}};
    int main(){int offset=3;Cache cache;
      cache.create=[&](int n){Poly p(n,offset);p[n-1]+=n;return p;};
      auto a=cache.get(2);offset=7;auto b=cache.get(3);
      cout<<a[0]<<a[1]<<' '<<b[0]<<b[2];}`, '35 710');
});
test('template bodies cannot see using directives from the call site', () => {
  const result = compile(`namespace caller { int hidden() { return 1; } }
template<class T> int invalid(T value) { return hidden(); }
int main() { using namespace caller; return invalid(0); }`, 'cpp');
  assert.equal(result.ok, false);
  assert.equal(result.diagnostic.line, 2);
  assert.match(result.diagnostic.message, /hidden/);
});
test('member call diagnostics distinguish lookup from overload failure', () => {
  for (const [declarations, call, owner, missing] of [
    ['#include <vector>', 'std::vector<int> vec; vec.func();', 'std::vector<int>', true],
    ['#include <vector>', 'std::vector<int> vec; auto ptr = &vec; ptr->func();', 'std::vector<int>', true],
    ['struct Item {};', 'Item item; item.func<int>();', 'Item', true],
    ['#include <vector>', 'std::vector<int> vec; vec.size(1);', 'std::vector<int>::size', false],
  ] as const) {
    const result = compile(`${declarations}\nint main() { ${call} }`, 'cpp');
    assert.equal(result.ok, false, call);
    const { line, message } = result.diagnostic;
    assert.equal(line, 2, call);
    assert.match(message, missing ? /has no member function/ : /No matching member/);
    if (missing) assert.match(message, /`func/);
    assert.ok(message.includes(owner), message);
  }
});

test('reference overloads distinguish lvalues, const lvalues, and rvalues', async () => {
  await output(`int pick(int &x);
    int pick(int &x){return x+10;}
    int pick(const int &x){return x+20;}
    int pick(int &&x){x+=2;return x+30;}
    int through(int &&x){return pick(x);}
    int &&as_rvalue(int &x){return static_cast<int &&>(x);}
    using RvalueCallback=int(*)(int&&);
    int main(){
      int x=2,y=7;const int fixed=3;int &&named=4;RvalueCallback callback=pick;
      cout<<pick(x)<<' '<<pick(fixed)<<' '<<callback(4)<<' '<<pick(named)<<' '<<through(5);
      int &&alias=as_rvalue(x);alias=8;
      cout<<' '<<pick(as_rvalue(y))<<' '<<x<<' '<<y;
    }`, '12 23 36 14 15 39 8 9');
  rejects('void f(int &x){} int main(){f(1);}', /没有匹配的函数/);
  rejects('void f(int &x){} int main(){const int x=1;f(x);}', /没有匹配的函数/);
  rejects('void f(int &&x){} int main(){int &&x=1;f(x);}', /没有匹配的函数/);
  rejects('int main(){int x=1;int &&ref=x;}', /不能将.*转换为/);
});

test('qualification is retained independently at every pointer level and through aliases', async () => {
  await output(`using ReadOnly=int const;using Address=int*;
    int main(){
      int first=1,second=2;
      Address const fixed=&first;
      *fixed+=4;
      ReadOnly *cursor=fixed;
      cursor=&second;
      const auto &view=*cursor;
      auto copy=view;
      ++copy;
      int &alias=*fixed;
      ++alias;
      const char *word="ok";
      cout<<first<<' '<<*cursor<<' '<<copy<<' '<<strlen(word);
    }`, '6 2 3 2');
  for (const statement of [
    'const int x=1; x=2;',
    'int x=1; const int &view=x; view+=2;',
    'int x=1; int *const pointer=&x; ++pointer;',
    'int x=1; const int *pointer=&x; (*pointer)++;',
    'const int values[]={1,2}; values[0]=3;',
  ]) rejects(`int main(){${statement}}`, /需要可写的左值/);
  rejects('struct Box {int value;Box(int n):value(n){}}; int main(){const Box box(1);box.value=2;}', /需要可写的左值/);
  rejects('int main(){const int x=1; int *pointer=&x;}', /不能将.*转换为/);
  rejects('int main(){const int x=1; int y=0; int *pointer=&y; pointer=&x;}', /不能将.*转换为/);
  rejects('int main(){int x=1; int *pointer=&x; const int **alias=&pointer;}', /不能将.*转换为/);
});

test('forwarding references collapse without treating named references as rvalues', async () => {
  await output(`template<class T> int choose(T &value){return 1;}
    template<class T> int choose(T &&value){return 2;}
    int pick(int &value){return 3;}
    int pick(int &&value){return 4;}
    template<class T> int forward_one(T &&value){return pick(static_cast<T &&>(value));}
    int main(){int value=1;auto &&alias=value;alias=9;
      cout<<choose(value)<<choose(1)<<forward_one(value)<<forward_one(1)<<' '<<value;
    }`, '1234 9');
  rejects('int main(){const int x=1; int *p=static_cast<int*>(&x);}', /不能将.*转换为/);
});
