// Node environment with a tiny preference store; no real updater or database.
import { beforeEach, describe, expect, it, vi } from 'vitest';
const mocks = vi.hoisted(() => ({ check: vi.fn(), ask: vi.fn(), invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-updater', () => ({ check: mocks.check }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ ask: mocks.ask }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('../../lib/desktop', () => ({ inTauri: true }));
beforeEach(() => {
  vi.resetModules();
  vi.clearAllMocks();
  const values = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
  });
});
describe('safe update sequence', () => {
  it('requires download verification, confirmation and successful backup before installation', async () => {
    const update = {
      version: '0.4.0',
      body: 'notes',
      close: vi.fn(),
      download: vi.fn().mockResolvedValue(undefined),
      install: vi.fn().mockResolvedValue(undefined),
    };
    mocks.check.mockResolvedValue(update);
    const store = await import('./store');
    await store.checkUpdate();
    await store.installUpdate();
    expect(update.install).not.toHaveBeenCalled();
    await store.downloadUpdate();
    mocks.ask.mockResolvedValue(false);
    await store.installUpdate();
    expect(mocks.invoke).not.toHaveBeenCalled();
    mocks.ask.mockResolvedValue(true);
    mocks.invoke.mockRejectedValueOnce(new Error('backup failed'));
    await store.installUpdate();
    expect(update.install).not.toHaveBeenCalled();
    mocks.invoke.mockResolvedValue(undefined);
    await store.installUpdate();
    expect(mocks.invoke).toHaveBeenCalledWith('prepare_update');
    expect(update.install).toHaveBeenCalledTimes(1);
  });
  it('does not install after a signature/download error and throttles background checks', async () => {
    const update = {
      version: '0.4.0',
      body: '',
      close: vi.fn(),
      download: vi.fn().mockRejectedValue(new Error('bad signature')),
      install: vi.fn(),
    };
    mocks.check.mockResolvedValue(update);
    const store = await import('./store');
    await store.checkUpdate(false);
    await store.checkUpdate(false);
    expect(mocks.check).toHaveBeenCalledTimes(1);
    await store.downloadUpdate();
    await store.installUpdate();
    expect(update.install).not.toHaveBeenCalled();
    store.setAutomatic(false);
    await store.checkUpdate(false);
    expect(mocks.check).toHaveBeenCalledTimes(1);
    await store.checkUpdate(true);
    expect(mocks.check).toHaveBeenCalledTimes(2);
  });
});
