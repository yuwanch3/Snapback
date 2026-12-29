// Pemakaian: node npm/build.mjs <folder-aset-rilis> <versi>
import { execFileSync } from 'node:child_process';
import { chmodSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const [assets, version] = process.argv.slice(2);
if (!assets || !version) throw new Error('butuh: <folder-aset> <versi>');
const root = path.dirname(fileURLToPath(import.meta.url));
const dist = path.join(root, 'dist');
const targets = [
  ['win32', 'x64', 'windows-x64', 'zip'],
  ['win32', 'arm64', 'windows-arm64', 'zip'],
  ['linux', 'x64', 'linux-x64', 'tar.gz'],
  ['darwin', 'arm64', 'macos-arm64', 'tar.gz'],
  ['darwin', 'x64', 'macos-x64', 'tar.gz'],
];
// ONLY=linux-x64 untuk uji lokal
const only = process.env.ONLY;
const selected = targets.filter(([o, c]) => !only || only === `${o}-${c}`);

rmSync(dist, { recursive: true, force: true });
const optional = {};
for (const [osName, cpu, asset, ext] of selected) {
  const name = `@yuwanch3/snapback-${osName}-${cpu}`;
  const dir = path.join(dist, `${osName}-${cpu}`);
  const bin = path.join(dir, 'bin');
  mkdirSync(bin, { recursive: true });
  const archive = path.resolve(assets, `snapback-cli-${asset}.${ext}`);
  if (ext === 'zip') execFileSync('unzip', ['-q', archive, '-d', bin]);
  else execFileSync('tar', ['-xzf', archive, '-C', bin]);
  if (osName !== 'win32') for (const f of ['snapback', 'snapbackd']) chmodSync(path.join(bin, f), 0o755);
  writeFileSync(path.join(dir, 'package.json'), JSON.stringify({
    name, version, license: 'MIT',
    description: `Snapback binary for ${osName}-${cpu}`,
    repository: { type: 'git', url: 'git+https://github.com/yuwanch3/Snapback.git' },
    os: [osName], cpu: [cpu], files: ['bin'],
  }, null, 2) + '\n');
  optional[name] = version;
}
const main = path.join(dist, 'main');
cpSync(path.join(root, 'snapback'), main, { recursive: true });
const pkg = JSON.parse(readFileSync(path.join(main, 'package.json'), 'utf8'));
pkg.version = version;
pkg.optionalDependencies = optional;
writeFileSync(path.join(main, 'package.json'), JSON.stringify(pkg, null, 2) + '\n');
console.log('siap di', dist);
