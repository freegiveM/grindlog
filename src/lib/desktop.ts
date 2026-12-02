import { listen } from '@tauri-apps/api/event';

/** Running inside the Tauri desktop shell (not the browser preview). */
export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Mirrors `QUICK_ENTRY_EVENT` in `src-tauri/src/desktop.rs`. */
const QUICK_ENTRY_EVENT = 'grindlog://quick-entry';

/** Fires when the tray menu or the global shortcut asks for quick entry. */
export function onQuickEntry(handler: () => void): () => void {
  if (!inTauri) return () => {};
  const unlisten = listen(QUICK_ENTRY_EVENT, handler);
  return () => {
    void unlisten.then((stop) => stop());
  };
}
