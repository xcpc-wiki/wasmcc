import test from 'node:test';
import assert from 'node:assert/strict';
import { compile, header, output, rejects, run } from './cpp-helpers.ts';

test('member initialization follows declaration order and copies own their arrays and vectors', async () => {
  await output(`struct Item{
      int a=4;int b=a+1;int data[3];vector<int>v;
      Item(int n=2):v(n,b),a(n+1){data[1]=2;}
    };
    Item globals[2];int main(){Item locals[2];globals[0].v[0]=9;
      cout<<globals[0].v[0]<<globals[1].v[0]<<locals[0].v[0]<<' ';
      Item copy=globals[0];copy.v[0]=7;copy.data[1]=8;
      cout<<globals[0].v[0]<<copy.v[0]<<' '<<globals[0].data[1]<<copy.data[1];}`, '944 97 28');
});
test('native friend operators, token pasting and converting constructors', async () => {
  await output(`#define OP(op) Number& operator op##=(Number b){x=x op b.x;return *this;}
    struct Number{int x;Number(int n=0):x(n){} OP(+) OP(*)
      friend Number operator+(Number a,Number b){return a+=b;}
      friend Number operator*(Number a,Number b){return a*=b;}};
    int main(){Number a=3;Number b=4;Number c=2+a*b;c+=1;cout<<c.x<<' '<<(true and not false)<<' '<<(3 xor 1);}`, '15 1 2');
});
test('single inheritance flattens fields and dispatches inherited methods', async () => {
  await output(`struct Base{int x=2;Base(int n=1):x(n){}int get(){return x;}
      void bump(){++x;}};
    struct Middle:public Base{int y;Middle(int n):Base(n),y(n+1){}int total(){return get()+y;}};
    struct Leaf:Middle{int z=8;Leaf(int n):Middle(n){}};
    int main(){Leaf a(4);cout<<a.x<<a.y<<a.z<<' '<<a.get()<<a.total()<<' ';
      Base b=a;b.bump();cout<<b.get()<<' ';Leaf c=a;c.x=9;cout<<a.x<<c.x;}`, '458 49 5 49');
});
test('derived classes construct dependent bases and inherit constructors from concrete bases', async () => {
  await output(`template<class T>struct Base{T value;Base(T x):value(x){}};
    template<class T>struct Child:Base<T>{Child(T x):Base<T>(x){}};
    struct Handler:Base<int>{using Base::Base;int (*step)(int);};
    int twice(int x){return x*2;}
    int main(){Child<int> c(7);Handler h(4);h.step=twice;cout<<c.value<<h.step(h.value);}`, '78');
});

test('constructor initializer resolution never discards an unknown target', () => {
  const result = compile(header + 'struct Item{int value;Item():missing(1){}};int main(){Item item;}', 'cpp');
  assert.equal(result.ok, false);
});
test('pointer-shaped class specialization wins over the primary template', async () => {
  await output(`template<class T>struct Holder{T data;Holder(T x):data(x){}int tag(){return 1;}};
    template<class T>struct Holder<T*>{T* data;Holder(T* x):data(x){}T read(){return *data;}int tag(){return 2;}};
    template<class T>struct Holder<T**>{T** data;Holder(T** x):data(x){}T read(){return **data;}int tag(){return 3;}};
    template<>struct Holder<double*>{double* data;Holder(double* x):data(x){}int tag(){return 4;}};
    int main(){int x=7;int*p=&x;double d=2;Holder<int>a(x);Holder<int*>b(&x);Holder<int**>c(&p);Holder<double*>e(&d);
      cout<<a.tag()<<b.tag()<<c.tag()<<e.tag()<<' '<<b.read()<<c.read();}`, '1234 77');
  rejects(`template<class T,class U>struct Choice{};
    template<class T>struct Choice<T,int>{};template<class U>struct Choice<int,U>{};
    int main(){Choice<int,int> x;}`, /特化匹配不唯一/);
});
test('derived copies honor base copying and nonvirtual base pointer dispatch', async () => {
  await output(`struct Base{int x;Base(int n):x(n){}Base(const Base&b):x(b.x+1){}
      Base&operator=(const Base&b){x=b.x+2;return *this;}
      int get(){return x;}int invoke(){return get();}};
    struct Child:Base{using Base::Base;int y=9;int get(){return 99;}};
    int read(Base*p){return p->get();}
    int main(){Child a(3);Child b=a;Child c(0);c=a;Base*p=&a;
      cout<<a.x<<b.x<<c.x<<' '<<p->get()<<' '<<p->x<<' '<<read(&a)
        <<' '<<a.get()<<' '<<a.invoke();}`, '345 3 3 3 99 3');
});
test('class trailing declarations and temporary list construction retain value semantics', async () => {
  await output(`struct Point{int x=7,y=8;} globals[2],one{7,8};
    template<class T>struct Box{T value;Box(T x):value(x){}};
    int main(){globals[1]=Point{2,3};auto p=Point{4,5};Point defaults;Box<int>b=Box<int>{9};
      cout<<globals[1].x<<p.y<<one.x<<b.value<<' '<<defaults.x<<defaults.y;}`, '2579 78');
});
test('delegating constructors initialize once and reject delegation cycles', async () => {
  await output(`int constructions=0;int next(){return ++constructions;}
    template<class T>struct Box{int serial=next();T value;Box(T n):value(n){}Box():Box(7){value+=2;}};
    struct Base{int x;Base(int n):x(n){}};
    struct Child:Base{int y=next();Child(int n):Base(n){}Child():Child(4){x++;}};
    int main(){Box<int>b;Child c;cout<<constructions<<' '<<b.serial<<b.value<<' '<<c.x<<c.y;}`, '2 19 52');
  rejects('struct X{X():X(1){}X(int n):X(){}};int main(){X x;}',/委托构造形成循环/);
  rejects('struct X{int x;X(int n):x(n){}X():X(1),x(2){}};int main(){X x;}',/不能同时初始化/);
});
test('inherited vectors distinguish brace elements from counts and pointer ranges', async () => {
  await output(`struct Poly:vector<int>{using vector::vector;
      int sum(){return accumulate(begin(),end(),0);}};
    int main(){Poly a{7},b{3,5};Poly count(3,5);int data[3]={2,4,6};
      Poly range{data+0,data+3};Poly copy=a;copy[0]=9;
      cout<<a.size()<<a[0]<<' '<<b.size()<<b[0]<<b[1]<<' '<<count.size()<<count[2]<<' ';
      cout<<range.size()<<range[2]<<':'<<range.sum()<<' '<<a[0]<<copy[0];}`, '17 235 35 36:12 79');
});
test('nested classes and member templates retain each outer template binding', async () => {
  await output(`template<class T,T Zero=T()>struct Box{
      struct Cell{T value;};Cell cell;Box(){cell.value=Zero;}
      template<class U>void add(const vector<U>& values){for(auto x:values)cell.value+=x;}
      T& get(){return cell.value;}
    };
    int main(){Box<int,0>a;vector<int> small{3,4};a.add(small);a.get()+=2;
      Box<long long,3>b;b.get()+=9007199254740983LL;b.add(small);
      cout<<a.get()<<' '<<b.get();}`, '9 9007199254740993');
});
test('member type aliases follow template specialization and dependent lookup', async () => {
  await output(`namespace App {
      template<class T> struct Trait {using type=T;};
      template<class T> struct Trait<T*> {typedef T type;};
      template<> struct Trait<int> {using type=long long;};
      template<class C> typename C::type twice(const C&, typename C::type n){
        using Result=typename C::type;
        Result value=n;
        return value+value;
      }
    }
    struct Derived:App::Trait<double>{};
    template<class C> struct Forward {using type=typename C::type;};
    int main(){
      using IntTrait=App::Trait<int>;
      IntTrait::type big=9007199254740993LL;
      App::Trait<double*>::type fraction=1.25;
      Forward<Derived>::type inherited=0.5;
      cout<<App::twice(IntTrait{},big)<<' '<<fraction+inherited;
    }`, '18014398509481986 1.75');
  rejects(`template<class T> struct Trait {using size_type=T;};
    template<> struct Trait<int> {};
    int main(){Trait<int>::size_type n=0;return n;}`, /size_type/);
  rejects(`template<class T> struct View {T* begin();};
    int main(){View<int>::iterator it;}`, /iterator/);
});
test('deep base chains resolve inherited types and pointer conversions', async () => {
  const classes = Array.from({ length: 130 }, (_, i) =>
    `struct Base${i + 1}:Base${i}{}; extern Base${i + 1}* ptr${i + 1};`).join('\n');
  await output(`struct Base0{using value_type=long long;}; ${classes}
    int main(){Base130* leaf=nullptr;Base0* root=leaf;
      Base130::value_type n=9007199254740993LL;cout<<n<<' '<<(root==nullptr);}`,
  '9007199254740993 1');
});
test('static class fields do not occupy instance layout or capture shadowing parameters', async () => {
  await output(`int P=100;
    struct A{inline static int P=7;int v;
      friend int read(A a){return P+a.v;}
      static int local(int P);int value();
    };
    int A::local(int P){return P;}
    int A::value(){return A::local(v);}
    int main(){A a{2};cout<<read(a)<<' '<<A::local(3)<<' '<<P<<' '<<sizeof(A)<<' '<<a.value();}`,
    '9 3 100 4 2');
});
test('destructors execute at block exit and reverse global completion order', async () => {
  await output(`struct A{int id;A(int x):id(x){}~A(){cout<<id;}};
    A first(8),second(9);
    int main(){A a(1);{A b(2);}cout<<3;}`, '23198');
});
test('program exit runs registered static destructors but does not unwind automatic objects', async () => {
  const source = `#include <cassert>
    struct A{int id;A(int x):id(x){}~A(){cout<<id;}};
    A first(8),second(9);
    void stop(){A local(2);static A persistent(7);exit(4);}
    int main(){A local(1);int mode=getchar();
      if(mode=='e'){void(*p)()=stop;p();cout<<"bad";}
      if(mode=='t')assert(0);
      return 5;
    }`;
  const normal = await run(source, 'r');
  assert.equal(normal.exitCode, 5);
  assert.equal(normal.output, '198');
  const exited = await run(source, 'e');
  assert.equal(exited.exitCode, 4);
  assert.equal(exited.output, '798');
  const trapped = await run(source, 't');
  assert.equal(trapped.issue?.type, 'wasmTrap');
  assert.equal(trapped.output, '');
});
test('defaulted special members copy normally and deleted exact overloads cannot fall back', async () => {
  await output(`struct X{int value=7;X()=default;X(const X&)=default;
      X&operator=(const X&)=default;};
    int main(){X a;X b=a;b.value=9;X c;c=b;
      cout<<a.value<<' '<<b.value<<' '<<c.value;}`, '7 9 9');
  const result = compile(header + 'struct X{X(int)=delete;X(double){}};int main(){X x(1);}', 'cpp');
  assert.equal(result.ok, false);
});
test('overload ranking prefers promotions in functions, methods, constructors and guides', async () => {
  await output(`int pick(double){return 9;} int pick(int){return 1;}
    struct Picker{
      int tag;
      Picker(double):tag(9){} Picker(int):tag(2){}
      int pick(double){return 9;} int pick(int){return 3;}
    };
    template<class T> struct Box{T value; Box(T n):value(n){}};
    Box(double) -> Box<double>;
    Box(int) -> Box<int>;
    int main(){char ch=1;bool flag=true;Picker p(ch);Box box(flag);
      cout<<pick(ch)<<p.tag<<p.pick(flag)<<' '<<box.value/2;}`, '123 0');
});

test('overloads with opposing per-argument advantages are ambiguous', async () => {
  const source = 'int pick(bool,double,double){return 1;} int pick(double,bool,bool){return 2;}';
  rejects(`${source}int main(){return pick(true,true,true);}`, /函数调用不唯一/);
  rejects(`struct Picker{
      int pick(bool,double,double){return 1;} int pick(double,bool,bool){return 2;}
    };int main(){Picker p;return p.pick(true,true,true);}`, /函数调用不唯一/);
  rejects(`struct Picker{Picker(bool,double,double){} Picker(double,bool,bool){}};
    int main(){Picker p(true,true,true);}`, /函数调用不唯一/);
  rejects(`template<class T> struct Box{Box(T,T,T){}};
    Box(bool,double,double) -> Box<double>;
    Box(double,bool,bool) -> Box<bool>;
    int main(){Box box(true,true,true);}`, /推导指引.*不唯一/);
  await output(`${source}int pick(bool,bool,bool){return 3;}
    int main(){cout<<pick(true,true,true);}`, '3');
});

test('nested inline members use physical size and alignment, with ordinary object pointers', async () => {
  await output(`struct Cell{long long value;int rest[3];};
    struct Branch{char first;Cell cell;char last;};
    struct Packet{char first;Branch branches[2];char last;};
    Cell& select(Branch* p){return (++p)->cell;}
    int main(){Packet p{};Branch* branches=p.branches;Cell* cell=&select(branches);
      cell->value=23;(*cell).rest[2]=17;
      for(auto& branch:p.branches)branch.cell.value+=1;
      cout<<sizeof(Cell)<<' '<<sizeof(Branch)<<' '<<sizeof(Packet)<<' '
        <<sizeof(p.branches)<<' '<<(&p.branches[1]-branches)<<' '
        <<(cell==&p.branches[1].cell)<<' '<<p.branches[1].cell.value<<' '
        <<p.branches[1].cell.rest[2];}`, '24 40 96 80 1 1 24 17');
});

test('defaulted copy and assignment construct or assign inline elements exactly once', async () => {
  await output(`int made=0,copied=0,assigned=0,used=0;int order[15];
    struct Part{
      int id;Part* self;
      Part(int n):id(n),self(this){++made;}
      Part(const Part& p):id(p.id),self(this){++copied;}
      Part&operator=(const Part& p){id=p.id;++assigned;return *this;}
      ~Part(){order[used++]=id;}
    };
    struct Bundle{
      Part head;Part parts[2][2];
      Bundle(int n):parts{{{n+1},{n+2}},{{n+3},{n+4}}},head(Part(n)){}
      Bundle(const Bundle&)=default;
      Bundle&operator=(const Bundle&)=default;
      ~Bundle()=default;
    };
    int main(){
      {Bundle a(1);Bundle b=a;Bundle c(6);
        Part* p=&c.parts[0][0];c=b;p->id=8;
        cout<<made<<' '<<copied<<' '<<assigned<<' '<<used<<' '
          <<(p==&c.parts[0][0])<<(c.head.self==&c.head)<<(b.parts[1][1].self==&b.parts[1][1])
          <<' '<<a.parts[0][0].id<<b.parts[0][0].id<<c.parts[0][0].id<<' ';}
      for(int i=0;i<used;++i)cout<<order[i];
    }`, '10 5 5 0 111 228 543815432154321');
});

test('braces construct noncopyable inline objects and array elements in their final locations', async () => {
  await output(`struct Part{int id;Part* self;Part(int n):id(n),self(this){}
      Part(const Part&)=delete;};
    struct Direct{Part parts[2];Part tail;
      Direct():parts{Part(3),Part{4}},tail{Part(5)}{}};
    struct Aggregate{Part parts[2];Part tail;};
    int main(){Direct d;Aggregate a{{{6},{7}},{8}};
      cout<<d.parts[0].id<<d.parts[1].id<<d.tail.id
        <<a.parts[0].id<<a.parts[1].id<<a.tail.id<<' '
        <<(d.parts[1].self==&d.parts[1])<<(d.tail.self==&d.tail)
        <<(a.parts[1].self==&a.parts[1])<<(a.tail.self==&a.tail);}`, '345678 1111');
});

test('object pointers share their representation for native arrays and container storage', async () => {
  await output(`struct Item{long long value;int tag;};Item global[2];
    int main(){Item local[2];static Item saved[2];vector<Item> items(2);
      Item* a=global;Item* b=local;Item* c=saved;Item* d=items.data();
      a[1].tag=2;(b+1)->tag=3;c[1].tag=5;d[1].tag=7;
      cout<<global[1].tag<<local[1].tag<<saved[1].tag<<items[1].tag<<' '
        <<(&global[1]==a+1)<<(&local[1]==b+1)<<(&saved[1]==c+1)<<(&items[1]==d+1);}`, '2357 1111');
});
