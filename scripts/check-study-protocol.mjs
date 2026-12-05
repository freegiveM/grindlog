import { build } from 'esbuild';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { spawnSync } from 'node:child_process';

await mkdir('tmp/protocol-interop', { recursive: true });
const modulePath = resolve('tmp/protocol-interop/crypto.cjs');
await build({
  entryPoints: ['src/features/study/crypto.ts'],
  outfile: modulePath,
  bundle: true,
  platform: 'node',
  format: 'cjs',
});
const { recoveryKey, rowCrypto } = createRequire(import.meta.url)(modulePath);
const fixture = JSON.parse(await readFile('resources/study/protocol-v1.fixture.json', 'utf8'));
const keys = rowCrypto(recoveryKey(fixture.recovery), fixture.vault);
const sealed = keys.seal(fixture.body, new Uint8Array(24).fill(9));
const path = resolve('tmp/protocol-interop/javascript.fixture.json');
await writeFile(path, JSON.stringify({ ...sealed, body: fixture.body }));
const result = spawnSync(
  'cargo',
  [
    'run',
    '--quiet',
    '--manifest-path',
    'sync/Cargo.toml',
    '-p',
    'grindlog-sync-proto',
    '--example',
    'study_fixture',
    path,
  ],
  { stdio: 'inherit' },
);
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
