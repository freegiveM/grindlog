import { listen } from '@tauri-apps/api/event';

/** Running inside the Tauri desktop shell (not the browser preview). */
export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Mirrors `QUICK_ENTRY_EVENT` in `src-tauri/src/desktop.rs`. */
const QUICK_ENTRY_EVENT = 'grindlog://quick-entry';

/** Mirrors `INSIGHTS_UPDATED_EVENT` in `src-tauri/src/worker.rs`. */
const INSIGHTS_UPDATED_EVENT = 'insights://updated';

/** Fires after the background worker finished jobs; refresh derived views silently. */
export function onInsightsUpdated(handler: () => void): () => void {
  if (!inTauri) return () => {};
  const unlisten = listen(INSIGHTS_UPDATED_EVENT, handler);
  return () => {
    void unlisten.then((stop) => stop());
  };
}

/** Fires when the tray menu or the global shortcut asks for quick entry. */
export function onQuickEntry(handler: () => void): () => void {
  if (!inTauri) return () => {};
  const unlisten = listen(QUICK_ENTRY_EVENT, handler);
  return () => {
    void unlisten.then((stop) => stop());
  };
}

/** Mirrors the event names in `src-tauri/src/sync/scheduler.rs`. */
const SYNC_UPDATED_EVENT = 'sync://updated';
const SYNC_STATUS_EVENT = 'sync://status';

/** Fires after a sync pulled remote changes; refresh visible data silently. */
export function onSyncUpdated(handler: () => void): () => void {
  if (!inTauri) return () => {};
  const unlisten = listen(SYNC_UPDATED_EVENT, handler);
  return () => {
    void unlisten.then((stop) => stop());
  };
}

/** Fires when the sync stage, last run, error or pending count changed. */
export function onSyncStatus(handler: () => void): () => void {
  if (!inTauri) return () => {};
  const unlisten = listen(SYNC_STATUS_EVENT, handler);
  return () => {
    void unlisten.then((stop) => stop());
  };
}
