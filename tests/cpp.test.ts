// These regression cases exercise the native backend and C++ source library.
import test from 'node:test';
import assert from 'node:assert/strict';
import { compile, output, rejects } from './cpp-helpers.ts';

test('range and do/for continue targets execute their steps', async () => {
  await output(`int main(){vector<int> a{1,2,3,4};int sum=0;for(auto &x:a){if(x==2)continue;if(x==4)break;x+=10;sum+=x;}int i=0;do{++i;if(i==2)continue;sum+=i;}while(i<3);for(int j=0;j<3;j++){if(j==1)continue;sum+=j;}cout<<sum;}`, '30');
});
test('macros, globals, default parameters, local aliases and multidimensional arrays', async () => {
  await output(`#define TIMES(x) ((x)*2)\nconst int N=3;int a[N][2];extern int bias;int bias=5;int f(int x,int y=bias){return x+y;}int main(){using row=array<int,2>;vector<row>v(2);int n=0;cin>>n;a[1][1]=TIMES(n);cout<<f(a[1][1])<<' '<<v[1][0];}`, '13 0', '4');
});
test('invalid calls, assignments and base types are rejected', () => {
  rejects('int main(){missing();}', /未定义函数/);
  rejects('int main(){1=2;}', /赋值左侧/);
  rejects('struct X:Y{int n;};int main(){X x;}', /类型/);
});
test('macro changes affect following source only, constants inside array types', async () => {
  await output(`#define VALUE 3\nint a=VALUE;\n#undef VALUE\n#define VALUE 5\nint b=VALUE;\nconstexpr int N=2+1;int main(){array<int,N>v{1,2,3};cout<<a<<b<<v.size();}`, '353');
});
test('C++ array bounds use the same integer literal values as expressions', async () => {
  await output(`int main(){
    char hex[0x1fU], octal[010];
    cout<<sizeof(hex)<<':'<<sizeof(octal);
  }`, '31:8');
});
test('C++ array bounds and if constexpr use typed constant expressions', async () => {
  await output(`const int nativeExtent=sizeof(int);
    int global[nativeExtent];
    int main(){
      const unsigned int n=sizeof(global)/sizeof(int);
      char local[-1<1u ? 1 : n];
      if constexpr (sizeof(local)==4) cout<<sizeof(local);
    }`, '4');
  rejects('int main(){int a[1.5];}', /支持|常量/);
  rejects('int n=3; int a[n]; int main(){}', /常量/);
});
test('C++ diagnostics retain original lines', () => {
  rejects('int main(){++1;}', /自增自减/);
  const invalid=compile('#include<bits/stdc++.h>\n\nint main(){\nmissing=1;\n}', 'cpp');assert.equal(invalid.ok,false);assert.equal(invalid.diagnostic.line,4);
});

test('typed storage, conversions and compound operations preserve scalar semantics', async () => {
  await output(`long long g=9007199254740993LL;double d=0.5;
    int main(){vector<long long>v(3,g);v[1]+=2;sort(v.begin(),v.end());
      int i=1;i+=0.75;i*=1.5;bool b=d;bool c=4294967296LL;char a=65;
      cout<<v[2]<<' '<<i<<' '<<b<<c<<' '<<a; ++a; cout<<a<<' '<<~0LL<<' ';
      vector<double>f{1.25,3.5};f[0]+=0.5;cout<<accumulate(f.begin(),f.end(),0.0);}`, '9007199254740995 1 11 AB -1 5.25');
  await output(`int main(){long long n;double d;char c;cin>>n>>d>>c;cout<<n+1<<' '<<d*2<<' '<<c;}`,
    '9007199254740994 2.5 z', '9007199254740993 1.25 z');
});

test('numeric reference conversions and conditional assignment precedence', async () => {
  await output(`long long size(const long long& n){return n;}int root[4]={0,0,1,2};
    int find(int x){return root[x]==x?x:root[x]=find(root[x]);}
    int main(){cout<<find(3)<<root[3]<<' '<<size(2)<<' ';map<int,int>m;m[1]=9;long long k=1;cout<<m.count(k);}`, '00 2 1');
});

test('conditional expressions preserve pointer types, lvalues and lazy branches', async () => {
  await output(`int calls=0;
    bool choose(bool value){++calls;return value;}
    int main(){
      int a=3,b=5;int *p=&a;int *q=&a;
      (choose(false)?p:q)=&b;
      auto selected=choose(true)?q:nullptr;
      auto empty=choose(false)?q:0;
      cout<<*selected<<' '<<*p<<' '<<(empty==nullptr)<<' '<<calls<<' ';
      (true?a:b)=9;cout<<a<<' '<<b<<' ';
      int values[2]={7,9};void* address=values;
      auto merged=choose(true)?values:address;
      cout<<*(int*)merged<<' ';
      string text="no";cout<<(choose(false)?text:"yes");
    }`, '5 3 1 3 9 5 7 yes');
  rejects('int main(){int value;return true ? &value : 1;}', /分支类型.*不兼容/);
  rejects('void f(){} int main(){return true ? f() : 1;}', /分支类型.*不兼容/);
});

test('conditional void branches are lazy and condition temporaries survive the branch', async () => {
  await output(`int state=0;
    struct Guard {
      Guard(){state=1;}
      ~Guard(){state=2;}
      operator bool(){return true;}
    };
    void inspect(){cout<<state;}
    void unexpected(){cout<<"unexpected";}
    int main(){
      (Guard{}) ? inspect() : unexpected();
      false ? unexpected() : inspect();
      cout<<state;
    }`, '122');
});

test('comparison and logical expressions deduce bool return types', async () => {
  await output(`auto positive(int x){if(x==0)return false;return x>0;}int main(){
    auto f=[](int x){if(x<0)return false;return !x||x>2;};
    cout<<positive(3)<<f(0)<<' '<<sizeof(1<2)<<sizeof(!1)<<sizeof(true?false:true);}`, '11 111');
});

test('comments are removed before directives and preserve diagnostics and literals', async () => {
  await output(`/*
#include "not-a-real-header.hpp"
#define VALUE 9
*/
#define VALUE 3 /* comment */
int main(){cout<<VALUE<<" /*not a comment*/ //text";}`, '3 /*not a comment*/ //text');
  const r=compile('#include<bits/stdc++.h>\n/*\n#define X 1\n*/\nint main(){missing=1;}', 'cpp', 'zh-CN');
  assert.equal(r.ok,false);assert.equal(r.diagnostic.line,5);assert.match(r.diagnostic.message,/未定义变量/);
  rejects('int main(){return 0;} /* unfinished', /注释缺少/);
});

test('static locals persist per declaration and template instance with one initialization', async () => {
  await output(`int initialized=0;int initial(int n){initialized++;return n;}
    const long long wide=4294967298LL;
    int global[wide-4294967296LL][2]={7,8,9,10};
    int counter(int n){static int x=initial(n);return ++x;}
    template<class T>int typed(){static int x=0;return ++x;}
    int scoped(){static int x=0;int a=++x;{static int x=10;a+=++x;}return a;}
    int objects(){static vector<int>v{2};static int a[wide-4294967296LL][2]={1,2,3,4};
      auto f=[=](){return ++a[1][1];};return ++v[0]+f();}
    struct Edge{int to;}edges[8];void add(int n){static int count=0;edges[++count].to=n;}
    int main(){cout<<counter(5)<<' '<<counter(99)<<' '<<initialized<<' ';
      cout<<typed<int>()<<typed<int>()<<typed<double>()<<' '<<scoped()<<' '<<scoped()<<' ';
      cout<<objects()<<' '<<objects()<<' ';add(3);add(4);
      cout<<edges[1].to<<edges[2].to<<' '<<global[1][0]<<global[1][1];}`,
    '6 7 1 121 12 14 8 10 34 910');
});

test('assignment and comma expressions retain their lvalue and evaluate once', async () => {
  await output(`int main(){int a[2]={3,9},i=0;(a[i++]+=4)%=5;(i,a[1])=8;cout<<a[0]<<a[1]<<i;}`, '281');
});

test('switch evaluates its selector once, falls through and continues the enclosing loop', async () => {
  await output(`int calls=0;int next(){return calls++;}
    int main(){int sum=0;for(int i=0;i<5;++i){
      switch(next()){
        case 0:sum+=1;
        case 1:sum+=10;break;
        default:sum+=100;break;
        case 2 ... 3:continue;
      }
      sum+=1000;
    }cout<<calls<<' '<<sum;}`, '5 3121');
});

test('large automatic arrays retain explicit and zero initialization across calls', async () => {
  await output(`long long calculate(int n){
      long long a[100010]={3};a[100009]=n;
      int empty[9]{};
      int scalar{};
      long long total=a[0]+a[99999]+a[100009]+empty[8]+scalar;
      empty[8]=n;
      scalar=n;
      return total;
    }
    int main(){cout<<calculate(7)<<' '<<calculate(9);}`, '10 12');
});

test('C++ sizeof uses an unsigned result and does not decay string literals', async () => {
  await output(`int main(){
    int value;
    cout<<(-1<sizeof(int))<<':'<<(-1<sizeof value)<<':'<<sizeof("ab" "cde");
  }`, '0:0:6');
});

test('C++ class layout aligns members and keeps empty objects nonzero', async () => {
  await output(`struct Empty {};
    struct Record { char first; double value; char last; };
    int main(){
      Record record;
      record.first='a'; record.value=42; record.last='z';
      cout<<sizeof(Record)<<':'<<(sizeof(Empty)>0)<<':'<<record.first<<record.value<<record.last;
    }`, '24:1:a42z');
});

test('automatic and static variables have naturally aligned addresses', async () => {
  await output(`char lead='a'; double global=2;
    int main(){
      char local='b'; double value=3;
      static char text[3]={'a','b','c'};
      static double saved=4;
      cout<<((unsigned int)&global%8u)<<((unsigned int)&value%8u)
          <<((unsigned int)&saved%8u)<<':'<<lead<<local<<text[2]<<':'<<global+value+saved;
    }`, '000:abc:9');
});

