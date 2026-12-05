import { build } from 'esbuild';
import { mkdir, readFile, writeFile } from 'node:fs/promises';

await mkdir('miniprogram/lib', { recursive: true });
await build({
  entryPoints: ['src/features/study/mobile.ts'],
  outfile: 'miniprogram/lib/sdk.js',
  bundle: true,
  platform: 'browser',
  format: 'cjs',
  target: 'es2018',
  minify: true,
});
const builtin = JSON.parse(await readFile('resources/study/core-v1.json', 'utf8'));
await writeFile('miniprogram/lib/builtin.js', `module.exports = ${JSON.stringify(builtin)};\n`);
console.log(`Mini program SDK built with ${builtin.cards.length} cards.`);
