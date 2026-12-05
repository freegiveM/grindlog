// Exercise the real App lifecycle and crypto store with a suspended background timer.
import vm from 'node:vm';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const sdk = { exports: {} };
vm.runInNewContext(readFileSync('miniprogram/lib/sdk.js', 'utf8'), {
  module: sdk,
  exports: sdk.exports,
  Uint8Array,
  Uint16Array,
  Int32Array,
  ArrayBuffer,
  DataView,
  TextEncoder,
  TextDecoder,
});
const builtin = JSON.parse(readFileSync('resources/study/core-v1.json', 'utf8'));
const fixture = JSON.parse(readFileSync('resources/study/protocol-v1.fixture.json', 'utf8'));
let persisted = {
  packs: [builtin],
  progress: [],
  sync: {
    url: 'https://sync.example.com',
    deviceId: '00000000-0000-4000-8000-000000000001',
    vaultId: fixture.vault,
    token: 'test-only-device-token',
    cursor: 0,
    known: {},
    pending: {},
    clock: '',
  },
};
let now = 1000,
  nextTimer = 1;
const timers = new Map();
function createApp() {
  let app;
  vm.runInNewContext(readFileSync('miniprogram/app.js', 'utf8'), {
    require: (id) => (id === './lib/sdk' ? sdk.exports : builtin),
    App: (value) => (app = value),
    Date: { now: () => now },
    setTimeout: (fn, delay) => {
      const id = nextTimer++;
      timers.set(id, { fn, due: now + delay });
      return id;
    },
    clearTimeout: (id) => timers.delete(id),
    wx: {
      getSystemInfoSync: () => ({ benchmarkLevel: 10 }),
      getStorageSync: () => structuredClone(persisted),
      setStorageSync: (_, data) => {
        persisted = structuredClone(data);
      },
      request: () => {
        throw Error('Unexpected network');
      },
    },
  });
  app.onLaunch();
  assert.ok(app.study, app.startError);
  return app;
}
const app = createApp();
assert.equal(app.study.status().unlocked, false);
app.study.unlock(fixture.recovery);
app.onHide();
now += 30_000;
app.onShow();
assert.equal(app.study.status().unlocked, true, 'A brief background visit preserves the session');
assert.equal(timers.size, 0, 'Returning cancels the pending lock timer');

app.onHide();
now += 5 * 60_000;
// Deliberately do not fire timers: WeChat may suspend them in the background.
app.onShow();
assert.equal(
  app.study.status().unlocked,
  false,
  'An expired session locks before the page resumes',
);
app.study.unlock(fixture.recovery);
app.onHide();
const timer = timers.get(app.lockTimer);
now = timer.due;
timer.fn();
assert.equal(app.study.status().unlocked, false, 'A running background timer locks the session');
// Even if an in-flight connection creates keys after the timer, resume must lock them again.
app.study.unlock(fixture.recovery);
app.onShow();
assert.equal(app.study.status().unlocked, false);
app.study.unlock(fixture.recovery);
app.lockSync();
assert.equal(app.study.status().unlocked, false, 'Manual locking is immediate');
assert.ok(app.study.snapshot().packs[0].cards.length, 'Locking preserves offline cards');
app.study.unlock(fixture.recovery);
const restarted = createApp();
assert.equal(restarted.study.status().unlocked, false, 'Restarting never restores encryption keys');
assert.ok(
  !JSON.stringify(persisted).includes(fixture.recovery),
  'Recovery code is never persisted',
);
console.log(
  'Mini session checks passed: brief background, suspended timers, expiry, manual lock and cold restart.',
);
