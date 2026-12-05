import { check, type Update } from '@tauri-apps/plugin-updater';
import { ask } from '@tauri-apps/plugin-dialog';
import { invoke } from '@tauri-apps/api/core';
import { useSyncExternalStore } from 'react';
import { inTauri } from '../../lib/desktop';

type Stage =
  'idle' | 'checking' | 'available' | 'downloading' | 'ready' | 'installing' | 'current' | 'error';
export interface UpdateState {
  stage: Stage;
  version: string;
  notes: string;
  percent: number | null;
  error: string;
  checkedAt: number | null;
  automatic: boolean;
}
const AUTO_KEY = 'grindlog.updates.auto';
const CHECK_KEY = 'grindlog.updates.last-check';
const INTERVAL = 12 * 60 * 60 * 1000;
function readPreference(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
let state: UpdateState = {
  stage: 'idle',
  version: '',
  notes: '',
  percent: null,
  error: '',
  checkedAt: null,
  automatic: readPreference(AUTO_KEY) !== 'off',
};
let candidate: Update | null = null;
let active = false;
const listeners = new Set<() => void>();
const publish = (patch: Partial<UpdateState>) => {
  state = { ...state, ...patch };
  listeners.forEach((fn) => fn());
};
const safeStore = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* Updates remain usable when preference storage is full. */
  }
};
export const useUpdateState = () =>
  useSyncExternalStore(
    (fn) => {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    () => state,
  );
export function setAutomatic(automatic: boolean) {
  safeStore(AUTO_KEY, automatic ? 'on' : 'off');
  publish({ automatic });
}

export async function checkUpdate(manual = true) {
  if (!inTauri || active || ['downloading', 'ready', 'installing'].includes(state.stage)) return;
  if (
    !manual &&
    (!state.automatic || Date.now() - Number(readPreference(CHECK_KEY) || 0) < INTERVAL)
  )
    return;
  active = true;
  publish({ stage: 'checking', error: '' });
  try {
    const update = await check({ timeout: 15000 });
    if (candidate) await candidate.close().catch(() => {});
    candidate = update;
    const checkedAt = Date.now();
    safeStore(CHECK_KEY, String(checkedAt));
    publish({
      stage: update ? 'available' : 'current',
      version: update?.version ?? '',
      notes: update?.body ?? '',
      checkedAt,
    });
  } catch {
    // Throttle automatic retries too; manual checks remain available.
    safeStore(CHECK_KEY, String(Date.now()));
    publish({
      stage: candidate ? 'available' : 'error',
      error: manual ? '暂时无法检查更新，请稍后重试；当前版本和本地数据可继续使用。' : '',
    });
  } finally {
    active = false;
  }
}

export async function downloadUpdate() {
  if (!candidate || active || state.stage !== 'available') return;
  active = true;
  publish({ stage: 'downloading', percent: null, error: '' });
  let bytes = 0,
    total = 0;
  try {
    await candidate.download(
      (event) => {
        if (event.event === 'Started') {
          bytes = 0;
          total = event.data.contentLength ?? 0;
        }
        if (event.event === 'Progress') bytes += event.data.chunkLength;
        publish({ percent: total ? Math.min(100, Math.round((bytes / total) * 100)) : null });
      },
      { timeout: 120000 },
    );
    publish({ stage: 'ready', percent: 100 });
  } catch {
    publish({
      stage: 'available',
      percent: null,
      error: '下载或签名校验失败，未安装更新。可以稍后重试。',
    });
  } finally {
    active = false;
  }
}

export async function installUpdate() {
  if (!candidate || active || state.stage !== 'ready') return;
  active = true;
  try {
    const confirmed = await ask(
      '请先保存正在编辑的内容。安装前会备份数据库并退出应用，完成后重新打开；尚未联网同步的数据仍保存在本机。',
      {
        title: `安装 Grindlog ${state.version}`,
        okLabel: '备份并安装',
        cancelLabel: '稍后',
        kind: 'info',
      },
    );
    if (!confirmed) return;
    publish({ stage: 'installing', error: '' });
    await invoke('prepare_update');
    await candidate.install({ restartAfterInstall: true });
  } catch {
    publish({
      stage: 'ready',
      error: '备份或安装未完成，更新已暂停。请重试或使用正式安装包覆盖升级。',
    });
  } finally {
    active = false;
  }
}

/** One lightweight startup check; interval resumes on app focus, with no polling thread. */
export function startUpdateChecks() {
  if (!inTauri) return () => {};
  const timer = setTimeout(() => void checkUpdate(false), 8000);
  const focus = () => void checkUpdate(false);
  window.addEventListener('focus', focus);
  return () => {
    clearTimeout(timer);
    window.removeEventListener('focus', focus);
  };
}
