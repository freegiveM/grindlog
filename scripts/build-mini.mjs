import { build } from 'esbuild';
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';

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
async function files(dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  const nested = await Promise.all(
    entries.map((e) => (e.isDirectory() ? files(`${dir}/${e.name}`) : [`${dir}/${e.name}`])),
  );
  return nested.flat();
}
const paths = [
  'miniprogram/app.js',
  'miniprogram/app.json',
  'miniprogram/app.wxss',
  'miniprogram/lib/sdk.js',
  'miniprogram/lib/builtin.js',
  ...(await files('miniprogram/pages')),
].sort();
const hash = createHash('sha256');
for (const path of paths)
  hash
    .update(path)
    .update('\0')
    .update(await readFile(path));
const { version } = JSON.parse(await readFile('package.json', 'utf8'));
const info = { version, build: hash.digest('hex').slice(0, 7) };
await writeFile('miniprogram/lib/build-info.js', `module.exports = ${JSON.stringify(info)};\n`);
console.log(
  `Mini program ${info.version} (${info.build}) built with ${builtin.cards.length} cards.`,
);
