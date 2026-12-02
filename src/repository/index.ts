import { createMockRepository } from './mock';
import { createTauriRepository } from './tauri';
import type { Repository } from './types';

export type * from './types';

const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Rust backend inside the desktop app; in-memory mock for `pnpm dev` in a browser. */
export const repo: Repository = inTauri ? createTauriRepository() : createMockRepository();
