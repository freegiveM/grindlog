import { invoke } from '@tauri-apps/api/core';

import type { Repository } from './types';

/** Delegates to the Rust commands registered in `src-tauri/src/lib.rs`. */
export function createTauriRepository(): Repository {
  return {
    today: () => invoke('today'),
    tasks: {
      list: (day) => invoke('list_tasks', { day }),
      add: (input) => invoke('add_task', { input }),
      update: (id, edit) => invoke('update_task', { id, edit }),
      setStatus: (id, status) => invoke('set_task_status', { id, status }),
      remove: (id) => invoke('delete_task', { id }),
    },
  };
}
