import test from 'node:test';
import { output } from './cpp-helpers.ts';

test('vectors grow, copy independently and retain element references', async () => {
  await output(`int main(){
    vector<int>a{3,1,2};a.reserve(8);a.push_back(4);
    vector<int>b=a;int i=0;b[i++]=9;
    sort(a.begin(),a.end());for(auto &x:a)x+=1;a.resize(6,7);
    cout<<a.size()<<' '<<b[0]<<' '<<i<<' ';
    for(auto x:a)cout<<x;
    b=a;b[0]=0;cout<<' '<<b.size()<<a[0];
  }`, '6 9 1 234577 62');
});
test('array, pair, tuple, structured bindings and reference arguments', async () => {
  await output(`void bump(int &x){x+=3;}int main(){array<int,3> a{1,2,3};vector<pair<int,int>> p{{1,2},{3,4}};for(auto &[x,y]:p){bump(x);y+=x;}auto [u,v]=p[0];v=99;cout<<u<<' '<<p[0].second<<' '<<get<1>(make_tuple(3,7))<<' '<<a[2];}`, '4 6 7 3');
});
test('vector ranges support duplicate bounds, erase, insertion and permutations', async () => {
  await output(`int main(){
    vector<int>a{3,1,4,5};fill(a.begin()+2,a.end(),2);sort(a.begin(),a.end());
    auto it=a.begin();it+=1;
    cout<<*it<<' '<<lower_bound(a.begin(),a.end(),2)-a.begin()<<' '
      <<upper_bound(a.begin(),a.end(),2)-a.begin()<<' '<<count(a.begin(),a.end(),2)
      <<' '<<binary_search(a.begin(),a.end(),3)<<binary_search(a.begin(),a.end(),4)<<' ';
    a.erase(unique(a.begin(),a.end()),a.end());
    next_permutation(a.begin(),a.end());for(auto x:a)cout<<x;
    prev_permutation(a.begin(),a.end());a.insert(a.begin()+1,9);
    cout<<' ';for(auto x:a)cout<<x;
    reverse(a.begin(),a.end());cout<<' ';for(auto x:a)cout<<x;
  }`, '2 1 3 2 10 132 1923 3291');
});
test('container adapters remove values in priority, FIFO and LIFO order', async () => {
  await output(`int main(){
    priority_queue<int> high;priority_queue<int,vector<int>,greater<int>> low;
    queue<int> fifo;stack<int> lifo;
    for(int n:{9,2,5}){high.push(n);low.push(n);fifo.push(n);lifo.push(n);}
    cout<<high.top()<<low.top()<<fifo.front()<<lifo.top()<<' ';
    high.pop();low.pop();fifo.pop();lifo.pop();
    cout<<high.top()<<low.top()<<fifo.front()<<lifo.top();
  }`, '9295 5522');
});
test('fixed array ranges support byte initialization and typed algorithms', async () => {
  await output(`int main(){
    long long a[2][2];memset(a,0x3f,sizeof(a));cout<<a[1][1]<<' ';
    int values[3]={3,1,2};sort(values,values+3);fill_n(values,1,7);
    for(int i=0;i<3;++i)cout<<values[i];
  }`, '4557430888798830399 723');
});
test('numeric helpers operate on values and typed iterator ranges', async () => {
  await output(`int main(){
    vector<int>v(3);iota(v.begin(),v.end(),2);
    int sum=accumulate(v.begin(),v.end(),0);
    cout<<sum<<' '<<is_sorted(v.begin(),v.end())<<' ';
    swap(v[0],v[2]);cout<<v[0]<<v[2]<<' '<<gcd(sum,v[1])<<' '<<lcm(sum,v[0]);
  }`, '9 1 42 3 36');
});
test('container initializers convert nested element types and preserve unique keys', async () => {
  await output(`int main(){
    vector<pair<double,int>>v{{1,2.5}};cout<<fixed<<setprecision(1)<<v[0].first<<' '<<v[0].second<<' ';
    map<string,int>m{{"b",3},{"a",1}};auto r=m.insert(make_pair(string("a"),9));
    m["z"]+=3;m["z"]+=2;
    cout<<r.second<<' ';for(auto &[k,value]:m)cout<<k<<value;
    set<int>s{2,1,2};auto [it,ok]=s.insert(3);cout<<' '<<s.size()<<*it<<ok<<' ';
    s.erase(2);for(auto x:s)cout<<x;cout<<s.count(2);
  }`, '1.0 2 0 a1b3z5 331 130');
});
test('braced arguments, initializer-list ranges and vector range insertion', async () => {
  await output(`void print(vector<int> v){for(int x:v)cout<<x;}int main(){
    print({1,2,3});vector<int>a{4,7};int x[]={5,6};
    a.insert(a.begin()+1,x,x+2);a.insert(a.end(),2,8);
    vector<int>b(a.begin()+1,a.end()-1);for(int y:b)cout<<y;
  }`, '1235678');
});
test('tuple values, emplacement and initializer-list lifetime', async () => {
  await output(`void take(vector<array<int,3>>v){cout<<v[0][1];}int main(){
    vector<pair<int,int>>p;p.emplace_back(2,7);cout<<p[0].first<<p[0].second<<' ';
    tuple<int,string,int>t{1,"abc",3};auto [a,b,c]=t;b[0]='z';cout<<a<<b<<c<<' '<<get<1>(t)<<' ';
    auto [d,e,f,g,h,i,j,k]=std::make_tuple(4,5,6,7,8,9,10,9007199254740993LL);
    cout<<d+e+f+g+h+i+j<<' '<<k<<' ';
    vector<array<int,3>>v;v.push_back({4,5,6});take({{7,8,9}});cout<<v[0][2]<<' ';
    auto list={2,3,5};for(int x:list)cout<<x;for(int x:{7,8})cout<<x;}`, '27 1zbc3 abc 49 9007199254740993 86 23578');
});
test('tuple deduction and indexed access work across arities', async () => {
  await output(`template<class T> T first(const std::tuple<T, int>& value){return std::get<0>(value);}
    int main(){
      std::tuple single(1);
      auto two=std::make_tuple(2LL,20);
      auto four=std::make_tuple(1,2,3,4);
      auto five=std::make_tuple(1,2,3,4,5);
      auto six=std::make_tuple(1,2,3,4,5,6);
      auto seven=std::make_tuple(1,2,3,4,5,6,7);
      cout<<std::get<0>(single)<<first(two)<<std::get<3>(four)<<std::get<4>(five)
          <<std::get<5>(six)<<std::get<6>(seven)<<' '<<(four<std::make_tuple(1,2,3,9))
          <<(four==std::make_tuple(1,2,3,4));
    }`, '124567 11');
});
test('multiset, unordered containers and deque support their removal contracts', async () => {
  await output(`int main(){multiset<int>s{3,1,3,2};cout<<s.count(3)<<s.erase(3)<<s.size()<<' ';
    unordered_map<int,int>m;m[5]=9;m[2]=7;cout<<m.count(5)<<m[2]<<' ';
    unordered_set<int>u{2,2,1};u.erase(2);cout<<u.size()<<' ';
    deque<int>d{2,3};d.push_front(1);d.push_back(4);d.pop_front();d.pop_back();cout<<d.front()<<d.back();
  }`, '222 17 1 23');
});
test('reverse iterators retain references and support postfix and sorting', async () => {
  await output(`int main(){
    vector<int>v{3,1,2};auto it=v.rbegin();*it=7;cout<<*it++<<*it<<' ';
    for(auto p=v.rbegin();p!=v.rend();++p)cout<<*p;
    sort(v.rbegin(),v.rend());cout<<' ';for(int x:v)cout<<x;
  }`, '71 713 731');
});
test('stream and stdio input accept character array rows and offset buffers', async () => {
  await output(`int main(){char a[2][8];cin>>a[0]>>a[1];char s[16];scanf("%s",s+1);
    printf("%c%c %s",a[0][1],a[1][2],s+1);}`, 'br hello', 'abc world hello');
});
test('rotate returns the relocated position in its range', async () => {
  await output(`int main(){vector<int>v{1,2,3,4,5};auto it=rotate(v.begin(),v.begin()+2,v.end());
    for(int x:v)cout<<x;cout<<' '<<it-v.begin();}`, '34512 3');
});
test('Wasm memory growth preserves large globals, recursive frames and containers', async () => {
  await output(`int data[20000000];int recurse(int n){return n?recurse(n-1)+1:data[19999999];}
    int main(){int local=3;vector<int>a{5,7};data[19999999]=9;
      a.reserve(20000000);a.push_back(11);
      cout<<data[0]<<' '<<recurse(4)<<' '<<local<<' '<<a[0]<<a[1]<<a[2];}`, '0 13 3 5711');
});
test('destroyed container storage is reusable beyond cumulative heap capacity', async () => {
  await output(`int main(){int sum=0;for(int i=0;i<200;++i){
      vector<int>v;v.reserve(2000000);v.push_back(i);v.push_back(i+1);
      sum+=v[0]+v[1];
    }cout<<sum;}`, '40000');
});
