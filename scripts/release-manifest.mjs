import { readFileSync, readdirSync, mkdirSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
const pkg = JSON.parse(readFileSync('package.json', 'utf8'));
const repo = process.env.GITHUB_REPOSITORY || 'freegiveM/grindlog';
assert.equal(repo, 'freegiveM/grindlog');
const dir = 'src-tauri/target/release/bundle/nsis';
const files = readdirSync(dir).filter((n) => n.endsWith('.exe') && n.includes(`_${pkg.version}_`));
assert.equal(files.length, 1, 'Exactly one current-version installer is required');
const file = files[0],
  signature = readFileSync(`${dir}/${file}.sig`, 'utf8').trim();
assert.ok(signature.length > 50);
const changelog = readFileSync('CHANGELOG.md', 'utf8');
const marker = `## [${pkg.version}]`;
assert.ok(changelog.includes(marker), 'Missing version notes');
const notes = changelog
  .split(marker)[1]
  .split(/\n## \[/)[0]
  .replace(/^.*\n/, '')
  .trim();
const manifest = {
  version: pkg.version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': {
      signature,
      url: `https://github.com/${repo}/releases/download/v${pkg.version}/${encodeURIComponent(file)}`,
    },
  },
};
mkdirSync('release', { recursive: true });
writeFileSync('release/latest.json', JSON.stringify(manifest, null, 2) + '\n');
writeFileSync('release/notes.md', notes + '\n');
writeFileSync(
  'release/SHA256SUMS',
  createHash('sha256')
    .update(readFileSync(`${dir}/${file}`))
    .digest('hex') + `  ${file}\n`,
);
console.log(`Manifest ready for v${pkg.version}`);
