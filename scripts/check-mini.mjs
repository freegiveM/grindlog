// Exercise the actual native Page logic without a WeChat account or network.
import vm from 'node:vm';
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const sdkModule = { exports: {} };
vm.runInNewContext(readFileSync('miniprogram/lib/sdk.js', 'utf8'), {
  module: sdkModule,
  exports: sdkModule.exports,
  Uint8Array,
  Uint16Array,
  Int32Array,
  ArrayBuffer,
  DataView,
  TextEncoder,
  TextDecoder,
  console,
});
const { MobileStudy } = sdkModule.exports;
const builtin = JSON.parse(readFileSync('resources/study/core-v1.json', 'utf8'));
let persisted = null;
const study = new MobileStudy(
  {
    load: () => persisted,
    save: (s) => {
      persisted = structuredClone(s);
    },
  },
  async () => {
    throw new Error('offline');
  },
  async (n) => webcrypto.getRandomValues(new Uint8Array(n)),
  builtin,
);
let page,
  patches = 0,
  lastPatch = null,
  scrolled = 0;
vm.runInNewContext(readFileSync('miniprogram/pages/study/index.js', 'utf8'), {
  require: (id) =>
    id.endsWith('/build-info') ? { version: 'test', build: 'test' } : sdkModule.exports,
  getApp: () => ({ study, visual: { useBlur: false } }),
  Page: (p) => {
    page = p;
    p.setData = (d) => {
      Object.assign(p.data, d);
      patches++;
      lastPatch = d;
    };
  },
  wx: {
    pageScrollTo: () => {
      scrolled++;
    },
  },
  setInterval: () => 1,
  clearInterval() {},
  console,
});
page.onShow();
assert.equal(page.data.mode, 'learn');
assert.equal(page.data.fresh, 47);
assert.equal(page.data.current.choices.length, 0);
assert.ok(page.data.current.answerParagraphs.length > 1);
const before = patches;
page.refresh();
page.refresh();
page.refresh();
assert.equal(patches, before, 'Idle refresh must not send repeated card payloads');
page.reveal();
assert.equal(page.data.revealed, true);
assert.equal(page.data.explanationOpen, false);
assert.equal(page.data.current.explanation.length, 4);
page.toggleExplanation();
assert.equal(page.data.explanationOpen, true);
page.grade({ currentTarget: { dataset: { rating: 'good' } } });
assert.equal(page.data.fresh, 46);
assert.equal(page.data.explanationOpen, false);
assert.equal(persisted.progress.length, 1);
assert.equal(scrolled, 1);
page.tab({ currentTarget: { dataset: { mode: 'review' } } });
assert.equal(page.data.current, null);
assert.ok(page.data.nextDue);
page.otherMode();
assert.ok(page.data.current);
assert.ok(lastPatch);
page.onHide();
assert.equal(page.data.recovery, '');
assert.equal(page.data.code, '');
page.toggleSync();
await page.sync();
assert.match(page.data.syncError, /完整恢复码/);
assert.equal(page.data.error, '', 'Sync validation must not change the learning error');
page.input({ currentTarget: { dataset: { field: 'recovery' } }, detail: { value: 'bad' } });
assert.equal(page.data.syncError, '', 'Editing input clears stale validation feedback');
page.setData({ server: 'https://sync.example.com' });
await page.sync();
assert.match(page.data.syncError, /恢复码长度/);
assert.equal(page.data.recovery, 'bad', 'Invalid input stays available for correction');
page.tab({ currentTarget: { dataset: { mode: 'learn' } } });
assert.equal(page.data.syncError, '');
assert.equal(page.data.recovery, '');

let rejectSync;
page.store = {
  snapshot: () => study.snapshot(),
  status: () => ({ connected: true, unlocked: true, pending: 0 }),
  sync: () => new Promise((_, reject) => (rejectSync = reject)),
};
page.toggleSync();
const pendingSync = page.sync();
page.tab({ currentTarget: { dataset: { mode: 'learn' } } });
rejectSync(new Error('网络中断'));
await pendingSync;
assert.equal(page.data.syncOpen, false);
assert.equal(page.data.error, '', 'A late sync failure must not spill onto the learning page');
assert.equal(page.data.syncError, '网络中断');
page.store = study;
page.toggleSync();
assert.equal(page.data.syncError, '', 'Reopening sync clears obsolete errors');
page.onHide();
assert.equal(page.data.syncError, '');
const template = readFileSync('miniprogram/pages/study/index.wxml', 'utf8');
const [learning, syncScreen] = template.split('<view wx:else class="sync-screen">');
assert.ok(!learning.includes('{{syncError}}') && !learning.includes('{{syncMessage}}'));
assert.ok(syncScreen.includes('{{syncError}}') && !syncScreen.includes('{{error}}'));
console.log(
  'Mini Page checks passed: learning queues, isolated sync feedback, late network failure, input cleanup and zero idle bridge updates.',
);
