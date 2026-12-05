import {
  parsePack,
  validateProgress,
  validateFavorite,
  type Favorite,
  nextProgress,
  type Pack,
  type Progress,
  type Rating,
  type StudySnapshot,
} from './model';
import { recoveryKey, rowCrypto, type RowBody } from './crypto';
import { upgradeBuiltin } from './builtin';

export interface MobileSync {
  url: string;
  deviceId: string;
  vaultId: string;
  token: string;
  cursor: number;
  known: Record<string, { version: string; seq: number }>;
  pending: Record<string, RowBody>;
  clock: string;
}
export interface MobileState extends StudySnapshot {
  sync?: MobileSync;
}
export interface Storage {
  load(): MobileState | null;
  save(state: MobileState): void;
}
export type Request = <T>(
  url: string,
  method: 'GET' | 'POST',
  token?: string,
  body?: unknown,
) => Promise<T>;
type Page = { rows: { rid: string; seq: number; ct: string }[]; next: number; more: boolean };
const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));
const rowId = (entity: string, key: string) => `${entity}/${key}`;

/** The mini program only writes study entities; other desktop records stay untouched. */
export class MobileStudy {
  private state: MobileState;
  private keys: ReturnType<typeof rowCrypto> | null = null;
  private syncing = false;
  private lockAfterSync = false;
  private needsVerification = true;
  constructor(
    private storage: Storage,
    private request: Request,
    private random: (n: number) => Promise<Uint8Array>,
    builtin: Pack,
  ) {
    this.state = storage.load() ?? { packs: [builtin], progress: [] };
    this.state.packs.forEach((p) => parsePack(JSON.stringify(p)));
    this.state.progress.forEach(validateProgress);
    (this.state.favorites ?? []).forEach(validateFavorite);
    const upgraded = this.state.packs.map(upgradeBuiltin);
    if (JSON.stringify(upgraded) !== JSON.stringify(this.state.packs)) {
      const next = clone(this.state);
      next.packs = upgraded;
      for (let i = 0; i < upgraded.length; i++) {
        if (JSON.stringify(upgraded[i]) !== JSON.stringify(this.state.packs[i]))
          this.queue(next, 'study_pack', upgraded[i].id, upgraded[i], Date.now());
      }
      this.commit(next);
    }
  }
  snapshot() {
    return clone({
      packs: this.state.packs,
      progress: this.state.progress,
      favorites: this.state.favorites ?? [],
    });
  }
  status() {
    return {
      connected: !!this.state.sync,
      unlocked: !!this.keys,
      pending: Object.keys(this.state.sync?.pending ?? {}).length,
      serverUrl: this.state.sync?.url ?? '',
    };
  }
  private commit(next: MobileState) {
    this.storage.save(next);
    this.state = next;
  }
  private tick(s: MobileSync, now: number, known = '') {
    const floor = [s.clock, known].sort()[1] || '';
    let ms = Math.max(now, Number(floor.slice(0, 13)) || 0);
    let count = ms === Number(floor.slice(0, 13)) ? Number(floor.slice(14, 18)) + 1 : 0;
    if (count > 9999) {
      ms++;
      count = 0;
    }
    s.clock = `${String(ms).padStart(13, '0')}.${String(count).padStart(4, '0')}.${s.deviceId.replace(/-/g, '').slice(0, 8).toLowerCase()}`;
    return s.clock;
  }
  private queue(state: MobileState, entity: string, id: string, data: unknown, now: number) {
    const s = state.sync;
    if (!s) return;
    const key = rowId(entity, id);
    const version = this.tick(s, now, s.known[key]?.version);
    s.pending[key] = { entity, key: id, version, deleted: false, data };
  }
  grade(id: string, rating: Rating) {
    if (this.syncing) throw new Error('正在同步，请稍后评分');
    if (!this.state.packs.some((p) => p.cards.some((c) => `${p.id}/${c.id}` === id)))
      throw new Error('卡片不存在');
    const next = clone(this.state),
      old = next.progress.find((p) => p.id === id);
    const p = nextProgress(id, old, rating, Math.max(Date.now(), (old?.reviewedAt ?? 0) + 1));
    validateProgress(p);
    next.progress = [...next.progress.filter((v) => v.id !== id), p];
    this.queue(next, 'study_progress', id, p, p.reviewedAt);
    this.commit(next);
    return p;
  }
  favorite(id: string, active: boolean) {
    if (this.syncing) throw new Error('正在同步，请稍后操作');
    if (active && !this.state.packs.some((p) => p.cards.some((c) => `${p.id}/${c.id}` === id)))
      throw new Error('卡片不存在');
    const next = clone(this.state),
      f: Favorite = { id, active, updatedAt: Date.now() };
    validateFavorite(f);
    next.favorites = [...(next.favorites ?? []).filter((v) => v.id !== id), f];
    this.queue(next, 'study_favorite', id, f, f.updatedAt);
    this.commit(next);
    return f;
  }
  importPack(text: string) {
    if (this.syncing) throw new Error('正在同步，请稍后导入');
    const p = parsePack(text),
      next = clone(this.state);
    next.packs = [...next.packs.filter((v) => v.id !== p.id), p];
    this.queue(next, 'study_pack', p.id, p, Date.now());
    this.commit(next);
    return p;
  }
  async connect(url: string, code: string, recovery: string) {
    if (this.state.sync || this.syncing) throw new Error('已有连接，请先关闭同步');
    url = url.trim().replace(/\/$/, '');
    if (!/^https:\/\/[a-z0-9.-]+(?::\d{1,5})?$/i.test(url))
      throw new Error('请输入 HTTPS 服务器地址，不要包含路径');
    const vk = recoveryKey(recovery);
    try {
      const enrolled = await this.request<{
        device_id: string;
        vault_id: string;
        token: string;
        key_envelope: unknown;
      }>(`${url}/v1/enroll`, 'POST', undefined, {
        code: code.trim(),
        device_name: 'Grindlog mini program',
      });
      if (!enrolled.key_envelope) throw new Error('请先在桌面端完成第一台设备的同步设置');
      if (
        !/^[a-f0-9-]{36}$/i.test(enrolled.device_id) ||
        typeof enrolled.vault_id !== 'string' ||
        typeof enrolled.token !== 'string'
      )
        throw new Error('服务器返回的设备信息无效');
      const next = clone(this.state);
      next.sync = {
        url,
        deviceId: enrolled.device_id,
        vaultId: enrolled.vault_id,
        token: enrolled.token,
        cursor: 0,
        known: {},
        pending: {},
        clock: '',
      };
      for (const p of next.packs) this.queue(next, 'study_pack', p.id, p, 0);
      for (const p of next.progress) this.queue(next, 'study_progress', p.id, p, 0);
      for (const f of next.favorites ?? []) this.queue(next, 'study_favorite', f.id, f, 0);
      this.commit(next);
      this.keys = rowCrypto(vk, enrolled.vault_id);
      this.needsVerification = true;
    } finally {
      vk.fill(0);
    }
  }
  unlock(recovery: string) {
    if (!this.state.sync) throw new Error('尚未连接同步');
    const vk = recoveryKey(recovery);
    this.keys?.destroy();
    this.keys = rowCrypto(vk, this.state.sync.vaultId);
    this.needsVerification = true;
    vk.fill(0);
  }
  lock() {
    if (this.syncing) {
      this.lockAfterSync = true;
      return;
    }
    this.keys?.destroy();
    this.keys = null;
  }
  disconnect() {
    if (this.syncing) throw new Error('正在同步，请稍后断开');
    const next = clone(this.state);
    delete next.sync;
    this.commit(next);
    this.lock();
  }
  private apply(state: MobileState, row: RowBody, seq: number) {
    if (row.version > state.sync!.clock) state.sync!.clock = row.version;
    if (!['study_pack', 'study_progress', 'study_favorite'].includes(row.entity)) return;
    const s = state.sync!,
      id = rowId(row.entity, row.key),
      known = s.known[id];
    if (known && known.version >= row.version) {
      known.seq = Math.max(seq, known.seq);
      return;
    }
    if (s.pending[id] && s.pending[id].version > row.version) {
      s.known[id] = { version: row.version, seq };
      return;
    }
    if (row.entity === 'study_pack') {
      const p = row.deleted ? null : parsePack(JSON.stringify(row.data));
      if (p && p.id !== row.key) throw new Error('知识包标识不一致');
      state.packs = state.packs.filter((p) => p.id !== row.key);
      if (p) state.packs.push(p);
    } else if (row.entity === 'study_favorite') {
      const f = row.deleted ? null : (row.data as Favorite);
      if (f) {
        validateFavorite(f);
        if (f.id !== row.key) throw new Error('收藏标识不一致');
      }
      state.favorites = (state.favorites ?? []).filter((v) => v.id !== row.key);
      if (f) state.favorites.push(f);
    } else {
      const p = row.deleted ? null : (row.data as Progress);
      if (p) {
        validateProgress(p);
        if (p.id !== row.key) throw new Error('进度标识不一致');
      }
      state.progress = state.progress.filter((p) => p.id !== row.key);
      if (p) state.progress.push(p);
    }
    delete s.pending[id];
    s.known[id] = { version: row.version, seq };
  }
  async sync() {
    if (this.syncing) throw new Error('同步已在进行中');
    if (!this.keys || !this.state.sync) throw new Error('请先连接并用恢复码解锁');
    this.syncing = true;
    // Keep the current key instance alive while requests are in flight, even if onHide locks the UI.
    const keys = this.keys;
    try {
      if (this.needsVerification) {
        const s = this.state.sync!;
        const page = await this.request<Page>(`${s.url}/v1/pull?since=0&limit=1`, 'GET', s.token);
        if (!page.rows?.length) throw new Error('请先在桌面端完成一次立即同步，再连接小程序');
        try {
          keys.open(page.rows[0].rid, page.rows[0].ct);
        } catch {
          throw new Error('恢复码与此同步库不匹配，请检查后重新输入');
        }
        this.needsVerification = false;
      }
      let pulled = 0,
        pushed = 0;
      const pull = async () => {
        for (let pageNo = 0; pageNo < 100; pageNo++) {
          const s = this.state.sync!;
          const page = await this.request<Page>(
            `${s.url}/v1/pull?since=${s.cursor}&limit=500`,
            'GET',
            s.token,
          );
          if (
            !Array.isArray(page.rows) ||
            page.rows.length > 500 ||
            !Number.isSafeInteger(page.next) ||
            page.next < s.cursor ||
            (page.more && page.next === s.cursor)
          )
            throw new Error('同步分页无效');
          const next = clone(this.state);
          for (const row of page.rows) {
            if (!Number.isSafeInteger(row.seq) || row.seq <= 0) throw new Error('同步序号无效');
            this.apply(next, keys.open(row.rid, row.ct), row.seq);
          }
          next.sync!.cursor = page.next;
          this.commit(next);
          pulled += page.rows.length;
          if (!page.more) return;
        }
        throw new Error('数据量较大，请再次同步以继续');
      };
      for (let round = 0; round < 10; round++) {
        await pull();
        const s = this.state.sync!;
        const entries = Object.entries(s.pending).slice(0, 50);
        if (!entries.length) return { pulled, pushed };
        const rows: { rid: string; ct: string; base_seq: number }[] = [];
        for (const [id, body] of entries) {
          rows.push({ ...keys.seal(body, await this.random(24)), base_seq: s.known[id]?.seq ?? 0 });
        }
        const response = await this.request<{
          results: { status: string; rid: string; seq?: number }[];
        }>(`${s.url}/v1/push`, 'POST', s.token, { rows });
        if (!Array.isArray(response.results) || response.results.length !== rows.length)
          throw new Error('同步确认无效');
        const next = clone(this.state);
        for (let i = 0; i < entries.length; i++) {
          const result = response.results.find((r) => r.rid === rows[i].rid);
          if (!result || !['stored', 'conflict'].includes(result.status))
            throw new Error('同步确认无效');
          if (result.status === 'stored') {
            if (!Number.isSafeInteger(result.seq) || result.seq! <= 0)
              throw new Error('同步确认序号无效');
            const [id, body] = entries[i];
            next.sync!.known[id] = { version: body.version, seq: result.seq! };
            delete next.sync!.pending[id];
            pushed++;
          }
        }
        this.commit(next);
      }
      await pull();
      if (Object.keys(this.state.sync!.pending).length)
        throw new Error('尚有变更待上传，请再次同步');
      return { pulled, pushed };
    } catch (e) {
      this.lockAfterSync = true;
      throw e;
    } finally {
      this.syncing = false;
      if (this.lockAfterSync) {
        this.lockAfterSync = false;
        this.lock();
      }
    }
  }
}

export { studyQueue, KIND_LABELS, nextProgress } from './model';

export { libraryStatistics } from './statistics';
