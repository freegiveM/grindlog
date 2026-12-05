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
  require: () => sdkModule.exports,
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
console.log(
  'Mini Page checks passed: separate queues, grading, text blocks, restart-safe data, zero idle bridge updates.',
);
