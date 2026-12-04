import { dirname, join, resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const host = execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: (.+)$/m)[1];
const [target = host, bundle = process.platform === 'win32' ? 'nsis' : 'dmg'] = process.argv.slice(2);
const staging = join(root, 'target', 'gpui-bundle');
const env = { ...process.env, CARGO_TARGET_DIR: staging };
execFileSync('cargo', ['build', '--locked', '--manifest-path', 'gpui/Cargo.toml', '--target', target,
  '--release', '--bin', 'collect-metadata-gpui'], { cwd: root, env, stdio: 'inherit' });
execFileSync(process.execPath, [join(root, 'node_modules', '@tauri-apps', 'cli', 'tauri.js'),
  'bundle', '--target', target, '--bundles', bundle, '--ci'],
  { cwd: join(root, 'gpui'), env, stdio: 'inherit' });
