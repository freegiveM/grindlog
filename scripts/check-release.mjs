import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const pkg = JSON.parse(readFileSync('package.json', 'utf8'));
const config = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
const cargo = readFileSync('src-tauri/Cargo.toml', 'utf8').match(/^version\s*=\s*"([^"]+)"/m)?.[1];
assert.match(pkg.version, /^\d+\.\d+\.\d+$/);
assert.equal(config.version, pkg.version);
assert.equal(cargo, pkg.version);
const tag = process.argv[process.argv.indexOf('--tag') + 1];
if (process.argv.includes('--tag'))
  assert.equal(tag, `v${pkg.version}`, 'Release tag must match all package versions');
assert.equal(config.bundle.createUpdaterArtifacts, true);
assert.ok(config.plugins.updater.pubkey.length > 50);
assert.deepEqual(config.plugins.updater.endpoints, [
  'https://github.com/freegiveM/grindlog/releases/latest/download/latest.json',
]);
assert.equal(config.identifier, 'com.freegivem.grindlog');
console.log(`Release configuration consistent: ${pkg.version}`);
