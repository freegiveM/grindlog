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
      overdueCount: (day) => invoke('overdue_count', { day }),
      carryOver: (day) => invoke('carry_over', { day }),
    },
    catalog: {
      lookup: (frontendId) => invoke('catalog_lookup', { frontendId }),
      search: (query, limit) => invoke('catalog_search', { query, limit }),
    },
    history: {
      month: (month) => invoke('history_month', { month }),
      search: (query) => invoke('history_search', { query }),
      related: (taskId) => invoke('history_related', { taskId }),
    },
    lists: {
      list: () => invoke('list_problem_lists'),
      items: (listId) => invoke('problem_list_items', { listId }),
      create: (input) => invoke('import_problem_list', { input }),
      remove: (id) => invoke('delete_problem_list', { id }),
    },
    galaxy: {
      nodes: (dim, windowDays) => invoke('galaxy_nodes', { dim, windowDays }),
      detail: (dim, key) => invoke('galaxy_detail', { dim, key }),
    },
    stats: {
      overview: () => invoke('stats_overview'),
      year: (year) => invoke('stats_year', { year }),
    },
    settings: {
      get: () => invoke('get_settings'),
      update: (patch) => invoke('update_settings', { patch }),
      info: () => invoke('app_info'),
      testReminder: () => invoke('test_reminder'),
      llmStatus: () => invoke('llm_status'),
    },
    data: {
      backups: () => invoke('list_backups'),
      backupNow: () => invoke('backup_now'),
      exportTo: (path) => invoke('export_data', { path }),
      exportCsv: (path) => invoke('export_csv', { path }),
      exportMarkdown: (path, from, to) => invoke('export_markdown', { path, from, to }),
      importFrom: (path) => invoke('import_data', { path }),
    },
    sync: {
      status: () => invoke('sync_status'),
      connect: (serverUrl, code, deviceName) =>
        invoke('sync_connect', { serverUrl, code, deviceName }),
      createKey: (passphrase) => invoke('sync_create_key', { passphrase }),
      unlock: (passphrase) => invoke('sync_unlock', { passphrase }),
      syncNow: () => invoke('sync_now'),
      addDevice: () => invoke('sync_add_device'),
      disable: () => invoke('sync_disable'),
    },
    reviews: {
      list: () => invoke('list_reviews'),
      schedule: (taskId, dueDay) => invoke('schedule_review', { taskId, dueDay }),
      reschedule: (id, dueDay) => invoke('reschedule_review', { id, dueDay }),
      complete: (id, nextDue) => invoke('complete_review', { id, nextDue }),
      remove: (id) => invoke('delete_review', { id }),
    },
  };
}
