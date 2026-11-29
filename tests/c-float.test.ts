import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';

const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));

async function output(source: string, expected: string, input = '') {
  const compiled = compile('#include <stdio.h>\n' + source, 'c');
  assert.equal(compiled.ok, true, compiled.ok ? '' : JSON.stringify(compiled.diagnostic));
  const result = await execute(compiled.bytes, input);
  assert.equal(result.ok, true, result.error ?? '');
  assert.equal(result.output, expected);
  assert.equal(result.exitCode, 0);
}

function rejects(source: string) {
  const result = compile('#include <stdio.h>\n' + source, 'c');
  assert.equal(result.ok, false, source);
  const { line, column } = result.diagnostic;
  assert.ok(line !== undefined && column !== undefined && line >= 1 && column >= 1, source);
}

test('C decimal floating literals do not reclassify hexadecimal or octal integers', async () => {
  await output(`int main(){
    printf("%.2f %.2f %.2f %.2f %.2f %.2f %.2f ",
      .5,2.,1e+2,25E-2,1.25f,.75F,2.e-1f);
    printf("%d %d %d %d %d",0xff,0x1e,0XFE,010,0xdead);
    return 0;
  }`, '0.50 2.00 100.00 0.25 1.25 0.75 0.20 255 30 254 8 57005');
});

test('C rounds at binary32 operations and uses Wasm32 integer widths and promotions', async () => {
  await output(`int main(){
    float f=16777216.0f;
    short unsigned narrow[3]={17,65535,19};
    short int signed_narrow=-30000;
    unsigned short former=narrow[1]++;
    float updated=++f;
    printf("%u %u %u %u %u %d %d %d %d %d %d",
      sizeof(short),sizeof(long),sizeof(long long),sizeof(float),sizeof(double),
      former==65535,narrow[1]==0,narrow[0]+narrow[2],signed_narrow+1,
      updated==16777216.0f,(16777216.0f+1)-16777216.0f==0);
    printf(" %d %d %d %d", -1L<1U, -1LL<4294967295UL,
      16777217.0f==16777216.0, 16777217.0==16777216.0f);
  }`, '2 4 8 4 8 1 1 36 -29999 1 1 0 1 1 0');
});

test('C mixed arithmetic, comparisons and stores apply numeric conversions', async () => {
  await output(`int main(){
    double d=5.5;
    int i=-3.75;
    printf("%.2f %.2f %.2f %.2f %d ",d+2,2-d,d*2,d/2,i);
    int q=5;
    q+=.75;printf("%d ",q);
    q*=1.5;printf("%d ",q);
    q/=2.0;printf("%d ",q);
    q-=.5;printf("%d ",q);
    d=2;d+=.5;d*=3;d-=1;d/=2;
    int integer;
    double assigned=(integer=3.75);
    printf("%.2f %d %.2f\\n",d,integer,assigned);
    printf("%d %d %d %d %d %d %d %d",2<2.5,2.5>2,2.0==2,2!=2.5,
      2.5<=2,2>=2.5,-.5<0,0==-.0);
    return 0;
  }`, '7.50 -3.50 11.00 2.75 -3 5 7 3 2 3.25 3 3.00\n1 1 1 1 0 0 1 1');
});

test('C function parameters and returns convert across forward definitions and recursion', async () => {
  await output(`double blend(float a,int n){return a+n*.5;}
    int truncate(double value){return value;}
    float accumulate(int n,float value){
      if(n==0)return value;
      return accumulate(n-1,value+.5);
    }
    double whole(){return 7;}
    double later(int n);
    int main(){
      printf("%.2f %.2f %d %.2f %.2f",later(3),blend(1,3.9),
        truncate(-3.75),accumulate(4,.25),whole());
      return 0;
    }
    double later(int n){return blend(n,1);}
  `, '3.50 2.50 -3 2.25 7.00');
});

test('C floating conditions and logical operators use nonzero truth and short circuit', async () => {
  await output(`int main(){
    int calls=0;
    printf("%d ",0.0&&++calls);
    printf("%d ",-.5||++calls);
    printf("%d ",.5&&++calls);
    printf("%d ",0.0||++calls);
    printf("%d %d %d ",calls,!-.5,!-0.0);
    int branches=0;
    if(.25)branches++;
    if(-0.0)branches+=100;
    double x=1.5;
    while(x){branches++;x-=.5;}
    for(double y=1.0;y;y-=.5)branches++;
    printf("%d",branches);
    return 0;
  }`, '0 1 1 1 2 0 1 6');
});

test('C floating updates return old or new values and evaluate indexed destinations once', async () => {
  await output(`int main(){
    double x=1.25;
    double first=x++;
    double second=++x;
    double third=x--;
    double fourth=--x;
    printf("%.2f %.2f %.2f %.2f %.2f ",first,second,third,fourth,x);
    float a[3]={1.25,2.5,3.75};
    int i=0;
    a[i++]+=.5;
    double old=a[i++]++;
    double current=--a[i++];
    printf("%d %.2f %.2f %.2f %.2f %.2f ",i,old,current,a[0],a[1],a[2]);
    a[0]=(a[1]=6.5);
    printf("%.2f %.2f",a[0],a[1]);
    return 0;
  }`, '1.25 3.25 3.25 1.25 1.25 3 2.50 2.75 1.75 3.50 2.75 6.50 6.50');
});

test('C floating arrays zero initialize, convert element stores and retain recursive frames', async () => {
  await output(`double sum(int n){
    double a[2]={n+.25};
    if(n==0)return a[0]+a[1];
    double child=sum(n-1);
    return child+a[0]+a[1];
  }
  int main(){
    double a[3]={1};
    int b[2]={2.75,-3.75};
    a[1]=b[0]+.5;
    a[2]=a[1]*2;
    printf("%.2f %.2f %.2f %d %d %.2f",a[0],a[1],a[2],b[0],b[1],sum(3));
    return 0;
  }`, '1.00 2.50 5.00 2 -3 7.00');
});

test('C scanf preserves neighboring float and double destinations', async () => {
  await output(`int main(){
    float f[3]={11.25,22.5,33.75};
    double d[3]={44.25,55.5,66.75};
    float scalar=0;
    double wide=0;
    int count=scanf("%f %lf %f %lf",&f[1],&d[1],&scalar,&wide);
    int i=0;
    int next=scanf("%f",&f[i++]);
    printf("%d %d %d %.2f %.2f %.2f %.2f %.2f %.2f %.2f %.2f",
      count,next,i,f[0],f[1],f[2],d[0],d[1],d[2],scalar,wide);
    return 0;
  }`, '4 1 1 6.25 1.50 33.75 44.25 -2.25 66.75 4.50 8.75', '1.5 -2.25 4.5 8.75 6.25');
});

test('C signed zero survives unary negation, assignment, calls and array storage', async () => {
  await output(`float identity(double value){return value;}
    int main(){
      double zero=0.0;
      float negative=identity(-zero);
      double a[1]={negative};
      printf("%g %g %d %d",a[0],-a[0],a[0]==0,!a[0]);
      return 0;
    }
  `, '-0 0 1 1');
});

test('C scalar casts convert values and sizeof inspects types without evaluating expressions', async () => {
  await output(`double touch(){puts("must not run");return 1.5;}
    int main(){
      int i=0;
      float a[3]={1,2,3};
      int b[2]={4,5};
      printf("%d %.2f %.2f %d ",(int)-3.75,(float)3/2,(double)3/2,(int)(1.75+1.75));
      printf("%d %d %d %d %d ",
        sizeof a[i++]==sizeof a[0],sizeof(touch())==sizeof(double),
        sizeof(i=9)==sizeof(int),sizeof(1/0)==sizeof(int),sizeof((int)a[0])==sizeof(int));
      printf("%d %.2f",i,a[0]);
      return 0;
    }
  `, '-3 1.50 1.50 3 1 1 1 1 1 0 1.00');
});

test('C rejects malformed floating literals with source diagnostics', () => {
  for (const literal of ['1e', '.5e+', '1.2.3', '1.0ff', '2.5foo', '0x1.2']) {
    rejects(`int main(){\n  double value=${literal};\n  return 0;\n}`);
  }
});

test('C rejects floating operands in integer-only operators and array indices', () => {
  for (const expression of [
    '1.5%2', '2%1.5', '1.5&2', '2|1.5', '1.5^2', '1.5<<2', '2>>1.5', '~1.5',
    '1.5f%2', '2>>1.5f', '~1.5f',
  ]) {
    rejects(`int main(){double value=${expression};return 0;}`);
  }
  for (const operator of ['%=', '&=', '|=', '^=', '<<=', '>>=']) {
    rejects(`int main(){double value=3.5;value${operator}2;return 0;}`);
    rejects(`int main(){int value=3;value${operator}1.5;return 0;}`);
  }
  rejects('int main(){double a[2]={1,2};printf("%f",a[.5]);return 0;}');
  rejects('int main(){int a[2]={1,2};a[1.0]=3;return 0;}');
});

test('C floating function returns do not permit a floating main entrypoint', () => {
  rejects('float main(){return 0.0f;}');
});
