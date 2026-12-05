import vm from 'node:vm';
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const mod = { exports: {} };
vm.runInNewContext(readFileSync('miniprogram/lib/sdk.js', 'utf8'), {
  module: mod,
  exports: mod.exports,
  Uint8Array,
  Uint16Array,
  Int32Array,
  ArrayBuffer,
  DataView,
  TextEncoder,
  TextDecoder,
  console,
});
const builtin = JSON.parse(readFileSync('resources/study/core-v1.json', 'utf8'));
let saved = null,
  page;
const store = new mod.exports.MobileStudy(
  { load: () => saved, save: (s) => (saved = structuredClone(s)) },
  async () => {
    throw Error('unexpected network');
  },
  async (n) => new Uint8Array(n),
  builtin,
);
vm.runInNewContext(readFileSync('miniprogram/pages/library/index.js', 'utf8'), {
  require: () => mod.exports,
  getApp: () => ({ study: store }),
  Page: (p) => {
    page = p;
    p.setData = (d) => Object.assign(p.data, d);
  },
  wx: {},
  console,
});
page.onShow();
assert.equal(page.data.stats.totalCards, 47);
store.favorite(`${builtin.id}/${builtin.cards[0].id}`, true);
page.refresh();
assert.equal(page.data.favorites.length, 1);
page.remove({ currentTarget: { dataset: { id: page.data.favorites[0].key } } });
assert.equal(page.data.favorites.length, 0);
page.setData({ title: '自建题库', category: '新分类', question: '问题', answer: '答案' });
page.save();
assert.equal(page.data.stats.totalCards, 48);
assert.equal(page.data.stats.totalPacks, 2);
assert.ok(page.data.stats.categories.some((c) => c.category === '新分类'));
const before = JSON.stringify(saved);
page.setData({ question: '', answer: '' });
page.save();
assert.equal(JSON.stringify(saved), before);
assert.ok(page.data.error);
console.log(
  'Mini library checks passed: counts, favorites, manual creation, categories and rejected empty save.',
);
