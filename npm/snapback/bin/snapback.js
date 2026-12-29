#!/usr/bin/env node
'use strict';
const { spawnSync } = require('node:child_process');
const path = require('node:path');
const os = require('node:os');

const platform = `${process.platform}-${process.arch}`;
const name = `@yuwanch3/snapback-${platform}`;
const file = process.platform === 'win32' ? 'snapback.exe' : 'snapback';

let exe;
try {
  exe = path.join(path.dirname(require.resolve(`${name}/package.json`)), 'bin', file);
} catch {
  console.error(`Snapback: paket untuk ${platform} tidak terpasang (${name}).`);
  console.error('Pasang ulang: npm install -g @yuwanch3/snapback (tanpa --omit=optional).');
  process.exit(1);
}

// Ctrl+C ditangani oleh program Snapback, bukan oleh pembungkus ini.
process.on('SIGINT', () => {});

const result = spawnSync(exe, process.argv.slice(2), { stdio: 'inherit' });
if (result.error) {
  console.error(`Snapback gagal dijalankan: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status ?? 128 + (os.constants.signals[result.signal] ?? 0));
