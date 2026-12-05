import { invoke } from '@tauri-apps/api/core';
import builtin from '../../resources/study/core-v1.json';
import { upgradeBuiltin } from '../features/study/builtin';
import {
  nextProgress,
  parsePack,
  validateProgress,
  validateFavorite,
  type Pack,
  type StudyRepository,
  type StudySnapshot,
} from '../features/study/model';

const STORAGE_KEY = 'grindlog.study.v1';

export function createStudyRepository(desktop: boolean): StudyRepository {
  if (desktop)
    return {
      snapshot: () => invoke('study_snapshot'),
      importPack: (text) => invoke('study_import', { text }),
      grade: (id, rating, expected) => invoke('study_grade', { id, rating, expected }),
      favorite: (id, active) => invoke('study_favorite', { id, active }),
    };
  const load = (): StudySnapshot => {
    const raw = localStorage.getItem(STORAGE_KEY);
    const state: StudySnapshot = raw ? JSON.parse(raw) : { packs: [builtin as Pack], progress: [] };
    if (!Array.isArray(state.packs) || !Array.isArray(state.progress))
      throw new Error('学习数据损坏，请先导出浏览器存储并恢复备份');
    state.packs.forEach((p) => parsePack(JSON.stringify(p)));
    state.progress.forEach(validateProgress);
    (state.favorites ?? []).forEach(validateFavorite);
    const upgraded = state.packs.map(upgradeBuiltin);
    if (JSON.stringify(upgraded) !== JSON.stringify(state.packs)) {
      state.packs = upgraded;
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
    }
    return state;
  };
  const save = (state: StudySnapshot) => localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  return {
    snapshot: async () => load(),
    favorite: async (id, active) => {
      const state = load();
      if (active && !state.packs.some((p) => p.cards.some((c) => `${p.id}/${c.id}` === id)))
        throw new Error('卡片不存在');
      const f = { id, active, updatedAt: Date.now() };
      validateFavorite(f);
      state.favorites = [...(state.favorites ?? []).filter((v) => v.id !== id), f];
      save(state);
      return f;
    },
    importPack: async (text) => {
      const pack = parsePack(text),
        state = load();
      state.packs = [...state.packs.filter((p) => p.id !== pack.id), pack];
      save(state);
      return pack;
    },
    grade: async (id, rating, expected) => {
      const state = load(),
        old = state.progress.find((p) => p.id === id);
      if ((old?.reviewedAt ?? null) !== expected) throw new Error('进度已更新，请刷新后重试');
      const exists = state.packs.some((p) => p.cards.some((c) => `${p.id}/${c.id}` === id));
      if (!exists) throw new Error('卡片不存在');
      const p = nextProgress(id, old, rating, Math.max(Date.now(), (old?.reviewedAt ?? 0) + 1));
      validateProgress(p);
      state.progress = [...state.progress.filter((p) => p.id !== id), p];
      save(state);
      return p;
    },
  };
}
