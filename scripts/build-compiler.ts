import { execFileSync } from 'node:child_process';
import { copyFileSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
const root = fileURLToPath(new URL('../', import.meta.url));
const compiler = resolve(root, 'compiler');
const target = resolve(compiler, process.env.CARGO_TARGET_DIR || 'target');
for (const [name, features] of [['compiler', []], ['language-server', ['--features', 'lsp']]] as const) {
  execFileSync('cargo', ['build', '--lib', '--target', 'wasm32-unknown-unknown', '--release', ...features], { cwd: compiler, stdio: 'inherit' });
  const output = resolve(root, `web/public/${name}.wasm`);
  copyFileSync(resolve(target, 'wasm32-unknown-unknown/release/wasm_cc.wasm'), output);
  console.log(`${name}: ${(statSync(output).size / 1024).toFixed(1)} KB`);
}
