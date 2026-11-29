import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createCompiler, execute } from '../web/runtime.ts';
import type { Language } from '../web/types.ts';

const compile = await createCompiler(await readFile(new URL('../web/public/compiler.wasm', import.meta.url)));
const headers = '#include <stdio.h>\n#include "math.h"\n';
const languages = ['c', 'cpp'] as const;

async function run(source: string, language: Language, input = '') {
  const compiled = compile(headers + source, language);
  assert.equal(compiled.ok, true, compiled.ok ? '' : JSON.stringify(compiled.diagnostic));
  const execution = await execute(compiled.bytes, input);
  assert.equal(execution.ok, true, execution.error ?? '');
  assert.equal(execution.exitCode, 0);
  return execution.output;
}

test('shared math functions match numeric reference values', async () => {
  const actual = await run(`int main(){
    printf("%.17g %.17g %.17g %.17g %.17g %.17g %.17g %.17g %.17g %.17g %.17g %.17g %.17g %.17g",
      sqrt(2),(double)sqrtl(4.0),floor(-1.25),ceil(1.25),round(-2.5),fabs(-1.25),
      log(2),exp(1),pow(2,-3),cos(0),sin(0),acos(0),log10(100),log2(8));
  }`, 'c');
  const values = actual.split(' ').map(Number);
  const expected = [Math.SQRT2,2,-2,2,-3,1.25,Math.LN2,Math.E,0.125,1,0,Math.PI/2,2,3];
  assert.equal(values.length, expected.length);
  for (let i = 0; i < expected.length; ++i) {
    assert.ok(Math.abs(values[i] - expected[i]) <= 1e-12 * Math.max(1, Math.abs(expected[i])), `${i}: ${values[i]} versus ${expected[i]}`);
  }
});

test('C/C++ math calls convert arguments and results without repeating side effects', async () => {
  const source = `double evaluate(double value){return sqrt(value)+pow(2,-2);}
    int main(){
      double input=0;scanf("%lf",&input);
      int x=1,y=1;
      double values[2]={evaluate(input),pow(++x,++y)};
      int whole=sqrt(20);
      printf("%.2f:%.2f:%d:%d:%d",values[0]+0.5,values[1]/2,whole,x,y);
    }`;
  for (const language of languages) {
    assert.equal(await run(source, language, '16'), '4.75:2.00:4:2:2', language);
  }
});

test('C math primitives preserve or clear the sign of zero', async () => {
  const actual = await run(`int main(){
    printf("%g:%g",sqrt(-0.0),fabs(-0.0));
  }`, 'c');
  assert.equal(actual, '-0:0');
});

test('C/C++ math declarations reject invalid calls', () => {
  for (const language of languages) {
    for (const expression of ['sqrt()', 'pow(2,3,4)', 'sqrt("x")', 'pow(2,nothing())']) {
      const compiled = compile(headers + `void nothing(){}int main(){${expression};}`, language);
      assert.equal(compiled.ok, false, `${language}: ${expression}`);
    }
  }
});

test('C++ cmath functions work through typed pointers', async () => {
  const actual = await run(`#include <cmath>
    double apply(double (*fn)(double),double value){return fn(value);}
    int main(){
      double (*root)(double)=std::sqrt;
      double (*power)(double,double)=std::pow;
      printf("%.1f:%.1f:%.1f",apply(root,9),power(2,3),(double)std::sqrtl(16));
      return 0;
    }`, 'cpp');
  assert.equal(actual, '3.0:8.0:4.0');
});

test('C++ user math names remain separate from the shared global and std interfaces', async () => {
  const actual = await run(`#include <cmath>
    namespace User{double sqrt(double value){return value+90;}}
    struct Local{double pow(double value){return value+20;}};
    int main(){Local value;
      printf("%.0f:%.0f:%.0f:%.0f",::sqrt(9),std::sqrt(16),User::sqrt(9),value.pow(2));
      return 0;
    }`, 'cpp');
  assert.equal(actual, '3:4:99:22');
});
